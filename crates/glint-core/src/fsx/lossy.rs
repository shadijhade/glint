//! Paths from sources that write U+FFFD in place of each unpaired surrogate (ripgrep's output, pasted text, the
//! service's history answers, state saved as text), matched back to the names on the disk.

use super::win::{read_dir, stat};
use glint_model::paths::into_text;
use std::ffi::OsString;
use std::io;
use std::path::{Component, Path, PathBuf};

/// The paths on the disk that `path` can stand for, when U+FFFD in it may replace an unpaired surrogate.
///
/// A path that exists as given is the only answer, so a name that holds a real U+FFFD is never looked up. Otherwise
/// each name with U+FFFD is matched by its text against its folder's listing, and the rest of the path is kept as
/// given. Names that differ only in an unpaired surrogate all match, so several paths can come back, sorted. None
/// come back when a name matches nothing or its folder can't be listed.
#[must_use]
pub fn real_paths(path: &Path) -> Vec<PathBuf> {
    if stat(path).is_some() {
        return vec![path.to_path_buf()];
    }
    all_real_paths(path)
}

/// Every path on the disk that `path` can stand for, even when `path` exists as given: each name with U+FFFD is
/// matched by its text against its folder's listing, so a name that holds a real U+FFFD is told from a lost
/// surrogate (unlike [`real_paths`], for a caller that must not take the first for the other).
#[must_use]
pub(crate) fn all_real_paths(path: &Path) -> Vec<PathBuf> {
    resolve(path, |folder| {
        Ok(read_dir(folder)?.into_iter().map(|entry| entry.name).collect())
    })
}

/// [`real_paths`] for a path that doesn't exist as given, with `list` giving the names in a folder. Only the folders
/// of names with U+FFFD are listed, and none after a name that matches nothing.
pub(super) fn resolve(path: &Path, mut list: impl FnMut(&Path) -> io::Result<Vec<OsString>>) -> Vec<PathBuf> {
    let mut found = vec![PathBuf::new()];
    for component in path.components() {
        let lossy = match component {
            Component::Normal(name) => name.to_str().filter(|text| text.contains(char::REPLACEMENT_CHARACTER)),
            _ => None,
        };
        let Some(lossy) = lossy else {
            for path in &mut found {
                path.push(component);
            }
            continue;
        };
        found = found
            .iter()
            .flat_map(|folder| {
                list(folder)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|name| into_text(name) == lossy)
                    .map(|name| folder.join(name))
            })
            .collect();
        if found.is_empty() {
            break;
        }
    }
    found.sort();
    found
}
