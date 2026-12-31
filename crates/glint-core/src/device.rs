//! Phones, cameras and players, to which Windows gives no drive letter ([`glint_win::shell::device`]): their folders
//! listed as any others, copies of their files on this PC to preview and to open, and what is copied, moved, renamed and
//! deleted on them.
//!
//! One that hangs can keep a call for minutes, so each job is done on a thread of its own and holds up no other. It is
//! also the single-threaded apartment that Windows' extension for devices wants.

mod copies;
mod transfer;
mod turns;

use crate::archive::extract::{self, Extraction};
use crate::fsx::{self, Entry, ListError, Listing, NewItem, Resolved, lowercase, ms_since, numbered, sort_entries};
use crate::shell::in_sta;
pub(crate) use copies::{copy_of, head_of, stage};
use glint_model::aware::path::bare;
use glint_model::entries::attr;
use glint_model::paths::into_text;
use glint_win::CallError;
use glint_win::shell::device::{self, DeviceItem};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;
pub(crate) use transfer::file_op;
use turns::{For, turns};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM,
};

/// The folder at `path`, on a device, as it is listed. A locked phone lists nothing.
///
/// # Errors
///
/// When the folder or the device isn't there, or the device doesn't list it.
pub(crate) fn listing(path: &str, started: Instant) -> Result<Listing, ListError> {
    let items = ask(path, device::list).map_err(|error| ListError::of_io(path, &error))?;
    let mut entries: Vec<Entry> = items.into_iter().map(entry).collect();
    sort_entries(&mut entries);
    Ok(Listing::Folder {
        path: path.to_owned(),
        entries,
        elapsed: ms_since(started),
        from_index: false,
        archive: None,
    })
}

/// `item` as a listing has it.
fn entry(item: DeviceItem) -> Entry {
    // The other attributes mean nothing on a device, and Glint's own marks are among their bits.
    let kept = FILE_ATTRIBUTE_READONLY | FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM;
    let dir = if item.is_folder { FILE_ATTRIBUTE_DIRECTORY.0 } else { 0 };
    Entry {
        name: item.name,
        path: None,
        dir: item.is_folder,
        size: item.size,
        modified: item.modified.unwrap_or_default(),
        attrs: item.attributes & kept.0 | dir | attr::ON_DEVICE,
        ..Entry::default()
    }
}

/// What is at `path`, on a device, for [`fsx::resolve_path`].
///
/// # Errors
///
/// When nothing is there, or the device isn't.
pub(crate) fn resolve(path: String) -> Result<Resolved, fsx::Error> {
    match ask(&path, device::item) {
        Ok(item) => Ok(Resolved {
            path,
            dir: item.is_folder,
        }),
        Err(_) => Err(fsx::Error::NotFound(path)),
    }
}

/// The path of what File Explorer writes as `text` ([`device::is_from_explorer`]), such as `This PC\Pixel 8\DCIM`. None
/// for any other text.
///
/// # Errors
///
/// When no device has it.
pub(crate) fn from_explorer(text: &str) -> Option<Result<String, fsx::Error>> {
    let text = bare(text);
    if !device::is_from_explorer(text) {
        return None;
    }
    let written = text.to_owned();
    let found = in_sta(move || device::from_explorer(&written).ok());
    let path = found.ok().flatten().map(into_text);
    Some(path.ok_or_else(|| fsx::Error::NotFound(text.to_owned())))
}

/// What Windows says of the devices, for a report of what is wrong.
pub(crate) fn told() -> String {
    match in_sta(device::counts) {
        Ok(Ok((plugged_in, listed))) => {
            let plugged_in = plugged_in.map_or_else(|| "?".to_owned(), |count| count.to_string());
            format!("{plugged_in} plugged in, {listed} on This PC")
        }
        Ok(Err(error)) => error.to_string(),
        Err(error) => error.to_string(),
    }
}

/// Makes a folder, or a file with `contents` in it, in the folder `parent`, on a device, as [`fsx::create_numbered`] makes
/// one on a disk.
///
/// # Errors
///
/// When the device doesn't list the folder or make the item, or no free name is left.
pub(crate) fn create_numbered(
    parent: &Path,
    name: &OsStr,
    item: NewItem,
    contents: Vec<u8>,
) -> Result<PathBuf, fsx::Error> {
    let (parent, name) = (parent.to_owned(), name.to_owned());
    let created = in_sta(move || {
        let failed = |error| fsx::Error::Folder(io_error(&parent, error));
        // A device takes a second folder of the same name without a word.
        let taken: HashSet<OsString> = device::list(&parent)
            .map_err(failed)?
            .iter()
            .map(|item| lowercase(&item.name))
            .collect();
        let name = (1..10_000)
            .map(|n| numbered(&name, item, n))
            .find(|name| !taken.contains(&lowercase(name)))
            .ok_or(fsx::Error::NoFreeName)?;
        match item {
            NewItem::Folder => transfer::new_folder(&parent, &name).map_err(failed)?,
            NewItem::File => {
                let folder = extract::new_folder(Extraction::Copy)?;
                let file = folder.join("new");
                let sent = std::fs::write(&file, contents)
                    .map_err(fsx::Error::File)
                    .and_then(|()| transfer::send(&file, &parent, &name).map_err(failed));
                extract::remove_tree(&folder);
                sent?;
            }
        }
        let made = parent.join(name);
        // Where the device wouldn't, Windows has said so.
        device::item(&made).map_err(failed)?;
        Ok(made)
    });
    created.unwrap_or_else(|error| Err(fsx::Error::Folder(io::Error::other(error))))
}

/// What `make` makes, the thumbnail of a file on the device that `path` is on. None while files are copied there: the
/// device wouldn't give it.
pub(crate) fn thumbnail<T>(path: &Path, make: impl FnOnce() -> T) -> Option<T> {
    let _turn = turns([path], For::Thumbnail)?;
    Some(make())
}

/// What `work` says of what is at `path`, on a device.
///
/// # Errors
///
/// Why Windows couldn't do it, as [`io_error`] has it.
fn ask<T: Send + 'static>(
    path: &str,
    work: impl FnOnce(&Path) -> Result<T, CallError> + Send + 'static,
) -> io::Result<T> {
    let path = PathBuf::from(path);
    let done = in_sta(move || work(&path).map_err(|error| io_error(&path, error)));
    done.unwrap_or_else(|error| Err(io::Error::other(error)))
}

/// Windows' `error` about what is at `path`, on a device: that it isn't there, when the device was taken away.
fn io_error(path: &Path, error: CallError) -> io::Error {
    let is_there = |devices: Vec<PathBuf>| devices.iter().any(|device| name_of(device) == name_of(path));
    let error = windows::core::Error::from(error);
    let code = if device::devices().is_ok_and(is_there) {
        WIN32_ERROR::from_error(&error)
    } else {
        Some(ERROR_FILE_NOT_FOUND)
    };
    // As the code that `io::Error` knows the meaning of, where it has one.
    code.map_or_else(
        || error.into(),
        |code| io::Error::from_raw_os_error(code.0.cast_signed()),
    )
}

/// The name of the device that `path` is on, in lower case.
fn name_of(path: &Path) -> Option<OsString> {
    path.components().nth(1).map(|name| lowercase(name.as_os_str()))
}

#[cfg(test)]
mod tests;
