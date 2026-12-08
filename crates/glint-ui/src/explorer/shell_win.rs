//! Showing items in File Explorer with them selected.
//!
//! It runs on one of core's blocking threads, never on the UI thread, because the shell may take a moment to
//! answer and it sets COM up for itself.

use super::errors::RevealError;
use super::nav::same_item;
use glint_model::paths::parent_path;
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
    use windows::Win32::System::Com::IBindCtx;
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{ILFindLastID, ILFree, SHOpenFolderAndSelectItems, SHParseDisplayName};
    use windows::core::HSTRING;

    /// A path as an item ID list the shell allocated; freed with `ILFree`.
    struct Pidl(*mut ITEMIDLIST);

    impl Pidl {
        fn of(path: &Path) -> Option<Pidl> {
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            // SAFETY: parsing a path into an item ID list, which the shell allocates; it is freed on drop.
            unsafe { SHParseDisplayName(&HSTRING::from(path), None::<&IBindCtx>, &raw mut pidl, 0, None) }
                .ok()
                .filter(|()| !pidl.is_null())
                .map(|()| Pidl(pidl))
        }
    }

    impl Drop for Pidl {
        fn drop(&mut self) {
            // SAFETY: the list was allocated by the shell in `of` and is freed only here.
            unsafe { ILFree(Some(self.0.cast_const())) };
        }
    }

    if paths.is_empty() {
        return Ok(());
    }
    let _apartment = windows::core::init_sta();
    let mut failure = None;
    for (folder, items) in by_folder(paths) {
        let shown = (|| -> Result<(), RevealError> {
            let folder = Pidl::of(&folder).ok_or_else(|| RevealError::UnknownFolder(folder.clone()))?;
            let items: Vec<Pidl> = items.iter().filter_map(|item| Pidl::of(item)).collect();
            if items.is_empty() {
                // Nothing in it by those names any more: the folder alone.
                // SAFETY: the folder's list is valid for the call.
                return unsafe { SHOpenFolderAndSelectItems(folder.0, None, 0) }
                    .map_err(|error| RevealError::NotShown(error.into()));
            }
            // SAFETY: each item's last ID is a child of the folder, valid while its owner (`items`) lives.
            let children: Vec<*const ITEMIDLIST> = items
                .iter()
                .map(|item| unsafe { ILFindLastID(item.0).cast_const() })
                .collect();
            // SAFETY: the folder's list and the children are valid for the call.
            unsafe { SHOpenFolderAndSelectItems(folder.0, Some(&children), 0) }
                .map_err(|error| RevealError::NotShown(error.into()))
        })();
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
