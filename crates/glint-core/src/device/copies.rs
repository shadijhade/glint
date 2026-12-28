//! Copies of a device's files on this PC, for the previews and for the programs that open them: neither can read a file
//! where it is.

use super::turns::{For, turns};
use super::{io_error, transfer};
use crate::archive::extract::{self, Extraction};
use crate::archive::{ExtractPurpose, Failure, Refused, Staged, clean_name};
use crate::fsx::lowercase;
use crate::shell::in_sta;
use glint_model::paths::into_text;
use glint_win::CallError;
use glint_win::shell::ShellItem;
use glint_win::shell::device::{self, DeviceItem};
use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The most that is copied to preview a file: a phone gives some 30 MB a second.
const PREVIEW_BUDGET: u64 = 64 << 20;

/// How much the copies for previews may take on the disk before the oldest go.
const KEPT: u64 = 1 << 30;

/// The copies made, the latest last.
static COPIES: Mutex<Vec<Copy>> = Mutex::new(Vec::new());

/// A copy of a file on a device.
struct Copy {
    /// What it is a copy of, by [`version_of`].
    of: Version,
    /// Where it is, in a folder of its own.
    file: PathBuf,
    /// Whether a program was given it, which may have it open.
    given: bool,
}

/// A file on a device as it is now: its path in lower case, its size and its date.
type Version = (OsString, u64, Option<i64>);

fn version_of(path: &Path, item: &DeviceItem) -> Version {
    (lowercase(path.as_os_str()), item.size, item.modified)
}

fn copies() -> MutexGuard<'static, Vec<Copy>> {
    COPIES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A copy of the file at `path`, on a device, made once and used again for as long as the file stays as it is. It is
/// read-only, since what is changed in it doesn't go back to the device.
///
/// # Errors
///
/// When the file isn't there, is too big to preview, doesn't fit on this PC or can't be read, or the person stops
/// Windows' copy of a file to open.
pub(crate) fn copy_of(path: &str, purpose: ExtractPurpose) -> Result<String, Failure> {
    let path = PathBuf::from(path);
    let copied = in_sta(move || copied(&path, purpose));
    copied
        .unwrap_or_else(|error| Err(io::Error::other(error).into()))
        .map(into_text)
}

/// [`copy_of`], on a thread of its own.
///
/// # Errors
///
/// The same as [`copy_of`]'s.
fn copied(path: &Path, purpose: ExtractPurpose) -> Result<PathBuf, Failure> {
    let to_open = purpose == ExtractPurpose::Open;
    let item = device::item(path).map_err(|error| refused(path, error))?;
    if item.is_folder {
        return Err(Failure::NotAFolder);
    }
    if !to_open && item.size > PREVIEW_BUDGET {
        return Err(Failure::TooBig {
            size: item.size,
            refused: Refused::OnDevice,
        });
    }
    let version = version_of(path, &item);
    if let Some(copy) = copies()
        .iter_mut()
        .find(|copy| copy.of == version && copy.file.exists())
    {
        copy.given |= to_open;
        return Ok(copy.file.clone());
    }
    let folder = extract::new_folder(Extraction::Open)?;
    let made = extract::check_space(&folder, item.size, extract::SPACE_MARGIN).and_then(|()| {
        if to_open {
            let copy = brought(path, &folder)?;
            extract::make_read_only(&copy)?;
            return Ok(copy);
        }
        let file = folder.join(name_on_disk(&item.name));
        let _turn = turns([path], For::Preview);
        let mut contents = contents_of(path)?;
        let as_it_is = extract::Entry {
            modified: item.modified.unwrap_or_default(),
            read_only: true,
            ..extract::Entry::default()
        };
        extract::write_entry(&mut contents, &file, as_it_is, &mut |_| true)?;
        Ok(file)
    });
    if made.is_err() {
        extract::remove_tree(&folder);
    }
    let file = made?;
    keep(Copy {
        of: version,
        file: file.clone(),
        given: to_open,
    });
    Ok(file)
}

/// Copies the files `paths`, on a device, into `folder` for a program that is handed them.
///
/// # Errors
///
/// When one isn't there or can't be read, or the person stops Windows' copy.
pub(crate) fn stage(paths: &[String], folder: &Path) -> Result<Staged, Failure> {
    let (files, into): (Vec<_>, _) = (paths.iter().map(PathBuf::from).collect(), folder.to_owned());
    let copied = in_sta(move || {
        let copies = files.iter().map(|file| brought(file, &into).map(into_text));
        copies.collect::<Result<Vec<_>, _>>()
    });
    Ok(Staged {
        folder: into_text(folder),
        paths: copied.unwrap_or_else(|error| Err(io::Error::other(error).into()))?,
        ..Staged::default()
    })
}

/// Copies the file at `path`, on a device, into `folder` on this PC, and gives where it is there. Windows shows how far it
/// is with a big one, and lets the person stop it.
///
/// # Errors
///
/// When the file isn't there or can't be read, or the person stops it.
fn brought(path: &Path, folder: &Path) -> Result<PathBuf, Failure> {
    let name = name_on_disk(path.file_name().unwrap_or_default());
    let copy = transfer::bring(path, folder, name.as_ref()).map_err(|error| refused(path, error))?;
    let copy = copy.ok_or(Failure::Cancelled)?;
    // By the path of `folder`, which can have an 8.3 name where Windows has the long one: Glint knows its own copies by it.
    Ok(folder.join(copy.file_name().unwrap_or_default()))
}

/// The name on a disk for a file called `name` on a device, where a name can have characters that Windows forbids.
fn name_on_disk(name: &OsStr) -> String {
    clean_name(&into_text(name)).unwrap_or_else(|| "_".to_owned())
}

/// Keeps `copy`, and deletes the oldest copies for previews once they take more than [`KEPT`].
fn keep(copy: Copy) {
    let mut copies = copies();
    copies.push(copy);
    let mut left: u64 = copies.iter().filter(|copy| !copy.given).map(|copy| copy.of.1).sum();
    let last = copies.len() - 1;
    let mut at = 0;
    copies.retain(|copy| {
        let stays = copy.given || left <= KEPT || at == last;
        at += 1;
        if !stays {
            left -= copy.of.1;
            if let Some(folder) = copy.file.parent() {
                extract::remove_tree(folder);
            }
        }
        stays
    });
}

/// The first `limit` bytes of the file at `path`, on a device, and whether there are more, for its preview as text.
///
/// # Errors
///
/// When the file isn't there or can't be read.
pub(crate) fn head_of(path: &str, limit: usize) -> Result<(Vec<u8>, bool), Failure> {
    let path = PathBuf::from(path);
    let read = in_sta(move || {
        let _turn = turns([path.as_path()], For::Preview);
        let mut bytes = Vec::new();
        contents_of(&path)?.take(limit as u64 + 1).read_to_end(&mut bytes)?;
        let goes_on = bytes.len() > limit;
        bytes.truncate(limit);
        Ok((bytes, goes_on))
    });
    read.unwrap_or_else(|error| Err(io::Error::other(error).into()))
}

/// What is in the file at `path`, on a device.
///
/// # Errors
///
/// When the file isn't there, or the device doesn't give it.
fn contents_of(path: &Path) -> Result<impl Read, Failure> {
    ShellItem::from_path(path)
        .and_then(|item| item.contents())
        .map_err(|error| refused(path, error))
}

/// Windows' `error` about the file at `path`, on a device.
fn refused(path: &Path, error: CallError) -> Failure {
    io_error(path, error).into()
}
