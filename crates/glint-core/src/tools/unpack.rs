//! Taking a tool's files out of its checked download, which is a zip, a tarball, 7-Zip's self-extractor or the
//! program itself.

use super::Error;
use super::download::MAX_DOWNLOAD;
use super::replace::fresh_folder;
use crate::archive;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

/// Takes only the files named, `(member, name)`, out of a checked release zip, into a fresh folder that
/// then replaces the old one.
///
/// # Errors
///
/// When the zip can't be read, lacks one of `files`, or a file can't be written.
pub(crate) fn unpack(zip: &Path, files: &[(&str, &str)], into: &Path) -> Result<(), Error> {
    let mut archive = zip::ZipArchive::new(File::open(zip)?)?;
    fresh_folder(into, |fresh| {
        for (member, name) in files {
            // A folder (named with a "/" at its end): all of it, as it is below its name.
            if let Some(folder) = member.strip_suffix('/') {
                unpack_folder(&mut archive, folder, fresh)?;
                continue;
            }
            let wanted = member.replace('\\', "/");
            let index = (0..archive.len())
                .find(|&i| {
                    archive
                        .name_for_index(i)
                        .and_then(Result::ok)
                        .is_some_and(|n| n.eq_ignore_ascii_case(&wanted))
                })
                .ok_or_else(|| Error::NotInDownload(member.to_string()))?;
            let mut entry = archive.by_index(index)?;
            let mut out = File::create(fresh.join(name))?;
            io::copy(&mut (&mut entry).take(MAX_DOWNLOAD), &mut out)?;
        }
        Ok(())
    })
}

/// Everything below `folder` in a zip, into `fresh\<folder's name>`, kept inside it (names that would
/// leave it are refused).
///
/// # Errors
///
/// When the zip can't be read, lacks the folder, or a file can't be written.
fn unpack_folder<R: Read + std::io::Seek>(
    archive: &mut zip::ZipArchive<R>,
    folder: &str,
    fresh: &Path,
) -> Result<(), Error> {
    let prefix = format!("{}/", folder.replace('\\', "/").trim_end_matches('/'));
    let leaf = prefix
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or("files")
        .to_string();
    let depth = prefix.matches('/').count();
    let mut found = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Ok(name) = entry.name().map(|n| n.replace('\\', "/")) else {
            continue;
        };
        let Some(rest) = name.strip_prefix(&prefix) else {
            continue;
        };
        if rest.is_empty() {
            continue;
        }
        let Some(inside) = entry.enclosed_name() else { continue };
        let relative: PathBuf = inside.components().skip(depth).collect();
        let target = fresh.join(&leaf).join(relative);
        if entry.is_dir() {
            fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target)?;
        io::copy(&mut (&mut entry).take(MAX_DOWNLOAD), &mut out)?;
        found += 1;
    }
    if found == 0 {
        return Err(Error::NotInDownload(folder.into()));
    }
    Ok(())
}

/// The files named, `(member, name)`, out of a checked 7z self-extractor (7-Zip's own installer): the 7z
/// archive after its program, read with Glint's own 7z reader. Nothing in it runs.
///
/// # Errors
///
/// When the installer can't be read, holds no 7z archive, lacks one of `files`, or a file is too big or can't be
/// written.
pub(super) fn unpack_sfx(exe: &Path, files: &[(&str, &str)], into: &Path) -> Result<(), Error> {
    let bytes = fs::read(exe)?;
    // The signature's bytes also appear in the self-extractor's own code (it looks for them): the
    // archive is at the first place they start one that opens.
    let mut reader = bytes
        .windows(6)
        .enumerate()
        .filter(|(_, w)| *w == b"7z\xBC\xAF\x27\x1C")
        .find_map(|(start, _)| {
            sevenz_rust2::ArchiveReader::new(
                std::io::Cursor::new(bytes[start..].to_vec()),
                sevenz_rust2::Password::empty(),
            )
            .ok()
        })
        .ok_or(Error::NoArchive)?;
    fresh_folder(into, |fresh| {
        for (member, name) in files {
            let data = reader
                .read_file(member)
                .map_err(|_| Error::NotInDownload(member.to_string()))?;
            if data.len() as u64 > MAX_DOWNLOAD {
                return Err(Error::FileTooBig(member.to_string()));
            }
            fs::write(fresh.join(name), data)?;
        }
        Ok(())
    })
}

/// Takes only the files named, `(member, name)`, out of a checked release tarball (.tar.gz), into a fresh
/// folder that then replaces the old one.
///
/// # Errors
///
/// When the tarball can't be read, lacks one of `files`, or a file can't be written.
pub(super) fn unpack_tarball(tarball: &Path, files: &[(&str, &str)], into: &Path) -> Result<(), Error> {
    fresh_folder(into, |fresh| {
        for (member, name) in files {
            let bytes = archive::tar_gz_member(tarball, member, MAX_DOWNLOAD)?;
            fs::write(fresh.join(name), bytes)?;
        }
        Ok(())
    })
}

/// Puts a checked download that's the program itself in place, in a fresh folder that then replaces the old one.
///
/// # Errors
///
/// When the program can't be copied or the fresh folder can't replace `into`.
pub(super) fn place(download: &Path, into: &Path, exe: &str) -> Result<(), Error> {
    fresh_folder(into, |fresh| {
        fs::copy(download, fresh.join(format!("{exe}.exe")))?;
        Ok(())
    })
}

#[cfg(test)]
mod sfx_probe {
    /// 7-Zip's installer (SFX names it) unpacked as Settings → Tools does: 7z.exe and 7z.dll out of it.
    #[test]
    #[ignore = "needs SFX, the path of 7-Zip's installer"]
    fn unpacks_seven_zips_installer() {
        let path = std::path::PathBuf::from(std::env::var("SFX").unwrap());
        let into = std::env::temp_dir().join(format!("glint-sfx-{}", std::process::id()));
        super::unpack_sfx(&path, &[("7z.exe", "7z.exe"), ("7z.dll", "7z.dll")], &into).unwrap();
        let dll = std::fs::metadata(into.join("7z.dll")).unwrap().len();
        let exe = std::fs::metadata(into.join("7z.exe")).unwrap().len();
        println!("7z.exe {exe} bytes, 7z.dll {dll} bytes");
        assert!(exe > 100_000 && dll > 1_000_000);
        let _ = std::fs::remove_dir_all(&into);
    }
}
