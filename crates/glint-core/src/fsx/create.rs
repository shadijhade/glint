//! New folders and empty files, numbered like File Explorer's when the name is taken.

use super::Error;
use crate::host::async_runtime::spawn_blocking;
use glint_model::paths::{into_text, is_device_path, server_alone};
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

/// What [`create_entry`] makes, which also decides how a name that is taken is numbered ([`create_numbered`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewItem {
    /// A folder.
    Folder,
    /// An empty file.
    File,
}

/// Creates a folder or an empty file in `parent`, as `item` says, numbering the name like Explorer ("New folder (2)")
/// if it's taken.
///
/// # Errors
///
/// Any error from [`create_numbered`], or from the task that runs it.
pub async fn create_entry(parent: String, name: String, item: NewItem) -> Result<String, Error> {
    spawn_blocking(move || create_numbered(&parent, &name, item)).await?
}

/// What [`create_entry`] does, for Compress (a zip) and Extract here (a folder) too.
///
/// # Errors
///
/// When `name` isn't a valid name ([`Error::BadName`]), `parent` is a read-only archive or a server's list of shares, no
/// free name is left, or Windows can't create it.
pub fn create_numbered(parent: &str, name: &str, item: NewItem) -> Result<String, Error> {
    // Made of text, so the text loses nothing.
    create_numbered_in(Path::new(parent), OsStr::new(name), item).map(into_text)
}

/// [`create_numbered`] with every unit of `parent` and `name` kept: the path made.
///
/// # Errors
///
/// The same as [`create_numbered`]'s.
pub(crate) fn create_numbered_in(parent: &Path, name: &OsStr, item: NewItem) -> Result<PathBuf, Error> {
    let separator = |unit: u16| [u16::from(b'\\'), u16::from(b'/'), u16::from(b':')].contains(&unit);
    if name.is_empty() || name.encode_wide().any(separator) || name == "." || name == ".." {
        return Err(Error::BadName);
    }
    // A path inside an archive is text, and so is a server's.
    let text = into_text(parent);
    if crate::archive::is_read_only(&text) {
        return Err(Error::ReadOnlyArchive);
    }
    if let Some(server) = server_alone(&text) {
        return Err(Error::OnlyOnServer(server.to_owned()));
    }
    if is_device_path(&text) {
        return crate::device::create_numbered(parent, name, item, Vec::new());
    }
    for n in 1..10_000 {
        let path = parent.join(numbered(name, item, n));
        let created = match item {
            NewItem::Folder => std::fs::create_dir(&path),
            NewItem::File => std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map(|_| ()),
        };
        match created {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::NoFreeName)
}

/// `name`, or its `n`th form for `item`: "notes (2).txt" for a file, and "v1.2 (2)" for a folder, whose whole
/// name is its stem. Every unit of `name` is kept.
pub(crate) fn numbered(name: impl AsRef<OsStr>, item: NewItem, n: u32) -> OsString {
    let name = name.as_ref();
    if n == 1 {
        return name.to_os_string();
    }
    let number = format!(" ({n})");
    match item {
        NewItem::File => before_extension(name, &number),
        NewItem::Folder => {
            let mut whole = name.to_os_string();
            whole.push(number);
            whole
        }
    }
}

/// `name` with `text` before its extension, or at its end when it has none. A name's first character never starts
/// an extension. Every unit of `name` is kept.
pub(crate) fn before_extension(name: &OsStr, text: &str) -> OsString {
    let units: Vec<u16> = name.encode_wide().collect();
    let dot = units
        .iter()
        .rposition(|&unit| unit == u16::from(b'.'))
        .filter(|&dot| dot > 0);
    let (stem, ext) = units.split_at(dot.unwrap_or(units.len()));
    let mut out = OsString::from_wide(stem);
    out.push(text);
    out.push(OsString::from_wide(ext));
    out
}
