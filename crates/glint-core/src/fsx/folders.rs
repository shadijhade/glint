//! A folder's own last-write time, what it holds counted, and its folders for the sidebar's tree, each without a
//! listing.

use super::network::shares_at;
use super::paths::normalize_exact;
use super::sort::sort_entries;
use super::win::{self, has_subfolder};
use super::{Entry, Error};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_win::text::exact_path;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// A folder's own last-write time, in ms: every add, delete and rename in it changes it. Prefetched
/// listings are used only while it's as it was when they were read.
///
/// # Errors
///
/// When `path` can't be resolved or its folder can't be read.
pub fn folder_stamp(path: &str) -> Result<f64, Error> {
    let modified = folder_modified(path)?;
    Ok(modified
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0))
}

/// A folder's own last-write time, as the file system gave it.
///
/// # Errors
///
/// When `path` can't be resolved or its folder can't be read.
pub fn folder_modified(path: &str) -> Result<std::time::SystemTime, Error> {
    Ok(std::fs::metadata(exact_path(Path::new(&normalize_exact(path)?)))?.modified()?)
}

/// What a folder holds, counted: its folders, its files and their bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirCounts {
    /// The folders directly inside.
    pub folders: usize,
    /// The files directly inside.
    pub files: usize,
    /// The size of those files, in bytes.
    pub bytes: u64,
}

impl DirCounts {
    /// Counts one item. A folder adds to `folders`, and a file adds to `files` and its `size` to `bytes`.
    pub fn add(&mut self, dir: bool, size: u64) {
        if dir {
            self.folders += 1;
        } else {
            self.files += 1;
            self.bytes = self.bytes.saturating_add(size);
        }
    }
}

/// Counts what a folder holds (the preview of a selected folder) when it's a folder on disk that can be read: as
/// it's read, neither sorted nor packed into a listing. `None` for anything else (an archive, a remote, a place,
/// one Windows keeps closed), which the caller lists and counts.
///
/// # Errors
///
/// When the task that counts fails.
pub async fn count_dir(path: String) -> Result<Option<DirCounts>, JoinError> {
    spawn_blocking(move || {
        let dir = normalize_exact(&path).ok()?;
        win::count_dir_raw(Path::new(&dir)).ok()
    })
    .await
}

/// A folder in the sidebar's tree: its name, and whether it has folders of its own (None: not looked at,
/// or too much in it to tell quickly).
#[derive(Debug)]
pub struct Subfolder {
    /// The folder's name.
    pub name: OsString,
    /// Whether it has folders of its own. None when it wasn't looked at in time.
    pub children: Option<bool>,
}

/// The folders in `path` for the sidebar's tree, in the list's order (hidden and system ones only when
/// asked), each with whether it has folders of its own: told within a fifth of a second for the first
/// ones, as File Explorer's tree does. For a server on its own, what it shares.
///
/// # Errors
///
/// When `path` can't be resolved or its folders can't be listed, or from the task that lists them.
pub async fn list_subfolders(path: String, hidden: bool) -> Result<Vec<Subfolder>, Error> {
    spawn_blocking(move || {
        let path = normalize_exact(&path)?;
        if let Some(shared) = shares_at(&path, hidden, &[]) {
            // Looking in each might ask the server for a sign-in, or keep the tree waiting.
            let unread = |share: Entry| Subfolder {
                name: share.name,
                children: None,
            };
            return Ok(shared?.into_iter().map(unread).collect());
        }
        // On a share reached by another name of its server, its folders are read there (the names are the same).
        let path = PathBuf::from(crate::remote::smb::ensure(&path)?.unwrap_or(path));
        let mut entries = win::read_subdirs(&path, hidden).map_err(Error::Folder)?;
        sort_entries(&mut entries);
        let until = Instant::now() + std::time::Duration::from_millis(200);
        Ok(entries
            .into_iter()
            .map(|e| {
                let children = (Instant::now() < until)
                    .then(|| has_subfolder(&path.join(&e.name), hidden))
                    .flatten();
                Subfolder { name: e.name, children }
            })
            .collect())
    })
    .await?
}
