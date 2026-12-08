//! Showing items in File Explorer with them selected.
//!
//! It runs on one of core's blocking threads, never on the UI thread, because the shell may take a moment to
//! answer and it sets COM up for itself.

use super::errors::RevealError;
use super::nav::same_item;
use glint_model::paths::parent_path;
use glint_win::com::Sta;
use glint_win::shell_windows::{self, SelectError};
use std::path::{Path, PathBuf};

/// The folder that holds `path`, by the rules of [`parent_path`] when `path` is valid Unicode and by
/// [`Path::parent`] when it holds an unpaired surrogate.
fn folder_of(path: &Path) -> PathBuf {
    match path.to_str() {
        Some(text) => PathBuf::from(parent_path(text)),
        None => path.parent().map(Path::to_path_buf).unwrap_or_default(),
    }
}

/// The items grouped by the folder they are in, in the order the folders first appear: one File Explorer window can
/// select items of one folder only.
pub(super) fn by_folder(paths: &[PathBuf]) -> Vec<(PathBuf, Vec<PathBuf>)> {
    let mut groups: Vec<(PathBuf, Vec<PathBuf>)> = Vec::new();
    for path in paths {
        let folder = folder_of(path);
        match groups.iter_mut().find(|(known, _)| same_item(known, &folder)) {
            Some((_, items)) => {
                if !items.iter().any(|item| same_item(item, path)) {
                    items.push(path.clone());
                }
            }
            None => groups.push((folder, vec![path.clone()])),
        }
    }
    groups
}

/// Shows the items in File Explorer, selected: one window for each folder they are in.
///
/// # Errors
///
/// [`RevealError::UnknownFolder`] when Windows doesn't know one of the folders, and [`RevealError::NotShown`] when
/// File Explorer can't open it and select the items.
pub(super) fn reveal(paths: &[PathBuf]) -> Result<(), RevealError> {
    if paths.is_empty() {
        return Ok(());
    }
    // A thread already in the multithreaded apartment stays in it.
    let _apartment = Sta::enter().ok();
    let mut failure = None;
    for (folder, items) in by_folder(paths) {
        let shown = shell_windows::open_and_select(&folder, &items).map_err(|error| match error {
            SelectError::UnknownFolder => RevealError::UnknownFolder(folder.clone()),
            SelectError::Call(error) => RevealError::NotShown(error.into()),
        });
        if let Err(error) = shown {
            failure.get_or_insert(error);
        }
    }
    failure.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::path_with_unit;

    fn paths(all: &[&str]) -> Vec<PathBuf> {
        all.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn items_are_grouped_by_their_folder_in_the_order_the_folders_appear() {
        let groups = by_folder(&paths(&[
            "C:\\a\\one.txt",
            "C:\\b\\تقرير.pdf",
            "c:\\A\\two.txt",
            "C:\\a\\one.txt",
        ]));
        assert_eq!(
            groups,
            vec![
                (PathBuf::from("C:\\a"), paths(&["C:\\a\\one.txt", "c:\\A\\two.txt"])),
                (PathBuf::from("C:\\b"), paths(&["C:\\b\\تقرير.pdf"])),
            ]
        );
        assert_eq!(by_folder(&[]), []);
    }

    #[test]
    fn names_with_an_unpaired_surrogate_are_grouped_unit_by_unit_and_kept_as_they_are() {
        let folder = path_with_unit("C:\\dir", 0xDC00, "x");
        let inside = folder.join("a.txt");
        let file = path_with_unit("C:\\a\\", 0xD800, "b.txt");
        let plain = PathBuf::from("C:\\a\\c.txt");
        let groups = by_folder(&[inside.clone(), file.clone(), inside.clone(), plain.clone()]);
        assert_eq!(
            groups,
            vec![(folder, vec![inside]), (PathBuf::from("C:\\a"), vec![file, plain])]
        );
    }
}
