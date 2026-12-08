//! New folders and empty files, numbered like File Explorer's when the name is taken.

use super::Error;
use crate::host::async_runtime::spawn_blocking;
use std::io;
use std::path::Path;

/// Creates a folder or an empty file in `parent`, numbering the name like Explorer ("New folder (2)") if it's taken.
///
/// # Errors
///
/// Any error from [`create_numbered`], or from the task that runs it.
pub async fn create_entry(parent: String, name: String, dir: bool) -> Result<String, Error> {
    spawn_blocking(move || create_numbered(&parent, &name, dir)).await?
}

/// What [`create_entry`] does, for Compress (a zip) and Extract here (a folder) too.
///
/// # Errors
///
/// When `name` isn't a valid name ([`Error::BadName`]), `parent` is a read-only archive, no free name is left, or
/// Windows can't create it.
pub fn create_numbered(parent: &str, name: &str, dir: bool) -> Result<String, Error> {
    if name.is_empty() || name.contains(['\\', '/', ':']) || name == "." || name == ".." {
        return Err(Error::BadName);
    }
    if crate::archive::is_read_only(parent) {
        return Err(Error::ReadOnlyArchive);
    }
    for n in 1..10_000 {
        let path = Path::new(parent).join(numbered(name, dir, n));
        let created = if dir {
            std::fs::create_dir(&path)
        } else {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map(|_| ())
        };
        match created {
            Ok(()) => return Ok(path.to_string_lossy().into_owned()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::NoFreeName)
}

/// `name`, or its `n`th form: "name (2).txt" (a folder's whole name is its stem).
pub(crate) fn numbered(name: &str, dir: bool, n: u32) -> String {
    if n == 1 {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if !dir && dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    format!("{stem} ({n}){ext}")
}
