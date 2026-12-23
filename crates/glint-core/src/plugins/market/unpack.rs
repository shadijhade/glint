//! Taking a plugin out of its zip. The marketplace makes these zips itself and refuses all that is refused here, so none
//! of it is to be seen. It is refused once more, as the marketplace could make a mistake.

use super::Error;
use crate::plugins::MOST_FILES;
use glint_model::file_dialog::can_name_a_file;
use std::fs::{self, File};
use std::io::{self, Cursor, Read as _};
use std::path::{Path, PathBuf};
use zip::ZipArchive;

/// The most bytes that a plugin of the marketplace has.
const MOST_BYTES: u64 = 128 << 20;

/// Takes everything out of `zip` into the folder at `into`, which is there and empty.
///
/// # Errors
///
/// When the zip can't be read, has something in it that no plugin can have, or a file can't be written.
pub(super) fn unpack(zip: Vec<u8>, into: &Path) -> Result<(), Error> {
    unpack_most(zip, into, MOST_BYTES)
}

/// [`unpack`] for no more than `most` bytes.
///
/// # Errors
///
/// As [`unpack`].
fn unpack_most(zip: Vec<u8>, into: &Path, most: u64) -> Result<(), Error> {
    let mut archive = ZipArchive::new(Cursor::new(zip))?;
    if archive.len() > MOST_FILES {
        return Err(Error::TooMuch);
    }
    let mut left = most;
    for at in 0..archive.len() {
        let mut entry = archive.by_index(at)?;
        let name = entry.name()?.into_owned();
        let not_unpacked = || Error::NotUnpacked(name.clone());
        if entry.is_symlink() || entry.encrypted() {
            return Err(not_unpacked());
        }
        let path = into.join(inside(&name).ok_or_else(not_unpacked)?);
        if entry.is_dir() {
            fs::create_dir_all(path)?;
            continue;
        }
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        // Two names that are one to Windows would be one file, whose contents are those of the last.
        let mut file = match File::create_new(&path) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => return Err(not_unpacked()),
            made => made?,
        };
        let written = io::copy(&mut entry.by_ref().take(left + 1), &mut file)?;
        left = left.checked_sub(written).ok_or(Error::TooMuch)?;
    }
    Ok(())
}

/// Where the entry called `name` goes in the plugin's folder. `None` when Windows wouldn't put it there under that name.
fn inside(name: &str) -> Option<PathBuf> {
    let is_plain = |part: &str| can_name_a_file(part) && !part.ends_with(['.', ' ']) && part != "..";
    let name = name.strip_suffix('/').unwrap_or(name);
    let mut parts = name.split('/');
    parts.clone().all(is_plain).then(|| parts.by_ref().collect())
}

#[cfg(test)]
mod tests {
    use super::super::tests::zip_of;
    use super::*;
    use crate::testing::Scratch;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    /// What is wrong in a zip with these files.
    fn fault(name: &str, files: &[(&str, &str)]) -> String {
        let scratch = Scratch::new(&format!("market-unpack-{name}"));
        match unpack(zip_of(files), scratch.path()) {
            Err(Error::NotUnpacked(name)) => name,
            other => panic!("{files:?}: {other:?}"),
        }
    }

    #[test]
    fn a_plugin_comes_out_as_it_went_in() {
        let scratch = Scratch::new("market-unpack");
        let zip = zip_of(&[("plugin.json", "{}"), ("lib/deep/a.js", "a"), ("lib/b.js", "b")]);
        unpack(zip, scratch.path()).unwrap();
        let read = |path: &str| fs::read_to_string(scratch.path().join(path)).unwrap();
        assert_eq!(read("plugin.json"), "{}");
        assert_eq!(read("lib/deep/a.js"), "a");
        assert_eq!(read("lib/b.js"), "b");
    }

    #[test]
    fn a_name_that_leads_elsewhere_ends_it() {
        for name in ["../up.js", "a/../../up.js", "C:/a.js", "a.js:stream", "nul"] {
            assert_eq!(fault("names", &[("plugin.json", "{}"), (name, "x")]), name);
        }
        for name in [
            "",
            "/",
            "/a.js",
            "//a.js",
            "C:a.js",
            "a\\b.js",
            "com1.js",
            "a/aux.txt",
            "a.js.",
            "a /b.js",
            "a//b.js",
            "..",
            "a/./b.js",
            "a/..",
            "a\0b",
        ] {
            assert_eq!(inside(name), None, "{name:?}");
        }
        assert_eq!(inside("lib/a b.js"), Some(Path::new("lib").join("a b.js")));
        assert_eq!(inside("lib/"), Some("lib".into()));
    }

    #[test]
    fn two_names_that_windows_takes_for_one_end_it() {
        assert_eq!(fault("twice", &[("Main.js", "a"), ("main.js", "b")]), "main.js");
    }

    #[test]
    fn a_link_ends_it() {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.add_symlink("link", "C:/Windows", SimpleFileOptions::default())
            .unwrap();
        let zip = zip.finish().unwrap().into_inner();
        let scratch = Scratch::new("market-unpack-link");
        let ended = unpack(zip, scratch.path());
        assert!(
            matches!(&ended, Err(Error::NotUnpacked(name)) if name == "link"),
            "{ended:?}"
        );
    }

    #[test]
    fn a_zip_of_more_than_there_is_room_for_ends() {
        let scratch = Scratch::new("market-unpack-much");
        let zip = || zip_of(&[("a.txt", &"a".repeat(600)), ("b.txt", &"b".repeat(600))]);
        assert!(matches!(unpack_most(zip(), scratch.path(), 1_199), Err(Error::TooMuch)));
        let whole = Scratch::new("market-unpack-just");
        unpack_most(zip(), whole.path(), 1_200).unwrap();
    }

    #[test]
    fn what_is_no_zip_says_so() {
        let scratch = Scratch::new("market-unpack-none");
        let ended = unpack(b"<html>".to_vec(), scratch.path());
        assert!(matches!(ended, Err(Error::Zip(_))), "{ended:?}");
    }
}
