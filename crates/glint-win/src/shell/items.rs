//! Several items of the shell in one array, as its handlers for more than one item take them.

use super::device;
use super::id_list::{IdList, InFolder};
use super::open::folder_of;
use crate::error::{CallError, Named};
use std::path::PathBuf;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{IShellItemArray, SHCreateShellItemArrayFromIDLists};
use windows::core::{AgileReference, HSTRING};

/// Why the shell's items couldn't be had for paths.
#[derive(Debug, thiserror::Error)]
pub enum ItemsError {
    /// The shell can't find an item at the path.
    #[error("the shell can't find {}", .0.display())]
    NotFound(PathBuf),
    /// The shell couldn't make the array of items.
    #[error(transparent)]
    Call(#[from] CallError),
}

/// Items of the shell in one array.
#[derive(Clone, Debug)]
pub struct ShellItems {
    array: IShellItemArray,
    folder: Option<HSTRING>,
}

impl ShellItems {
    /// The items at `paths`, by their ID lists down from their drives.
    ///
    /// # Errors
    ///
    /// When the shell can't find one of the items, or can't make the array.
    pub fn from_paths(paths: &[PathBuf]) -> Result<Self, ItemsError> {
        let id_lists = id_lists(paths)?;
        let list: Vec<*const ITEMIDLIST> = id_lists.iter().map(IdList::as_ptr).collect();
        // SAFETY: valid ID lists, alive until the call returns. The array keeps copies of its own.
        let array = unsafe { SHCreateShellItemArrayFromIDLists(&list) }.named("SHCreateShellItemArrayFromIDLists")?;
        Ok(Self {
            array,
            folder: paths.first().and_then(|first| folder_of(first)),
        })
    }

    /// The items for other threads too.
    ///
    /// # Errors
    ///
    /// When COM can't hand the array from one apartment to another.
    pub fn shared(&self) -> Result<SharedItems, CallError> {
        Ok(SharedItems {
            array: AgileReference::new(&self.array).named("RoGetAgileReference")?,
            folder: self.folder.clone(),
        })
    }

    /// The array as windows-rs takes it.
    pub(crate) fn get(&self) -> &IShellItemArray {
        &self.array
    }

    /// The folder that the first item is in, if it is in one.
    pub(super) fn folder(&self) -> Option<&HSTRING> {
        self.folder.as_ref()
    }
}

/// The ID lists of `paths` down from their drives. The folder of items that follow each other is looked up once.
///
/// # Errors
///
/// When the shell can't find one of the items.
fn id_lists(paths: &[PathBuf]) -> Result<Vec<IdList>, ItemsError> {
    let mut lists: Vec<IdList> = Vec::with_capacity(paths.len());
    let (mut folder, mut before) = (None, None);
    for path in paths {
        let parent = path.parent();
        if parent.is_none() || parent != before {
            folder = None;
        } else if folder.is_none() {
            folder = lists.last().and_then(InFolder::of);
        }
        before = parent;
        // A phone answers for each item by its name slower than its folder's list does, which its whole path is read by.
        let named = folder
            .as_ref()
            .filter(|_| !device::is_on_device(path))
            .zip(path.file_name())
            .and_then(|(folder, name)| folder.item(name));
        // What the folder doesn't find is asked for by its whole path, which has the last word.
        let list = named.or_else(|| IdList::from_path(path));
        lists.push(list.ok_or_else(|| ItemsError::NotFound(path.clone()))?);
    }
    Ok(lists)
}

/// Items of the shell that any thread may ask for.
#[derive(Clone, Debug)]
pub struct SharedItems {
    array: AgileReference<IShellItemArray>,
    folder: Option<HSTRING>,
}

impl SharedItems {
    /// The items for the calling thread, which must be in an apartment.
    ///
    /// # Errors
    ///
    /// When the array can't be had in that apartment.
    pub fn get(&self) -> Result<ShellItems, CallError> {
        Ok(ShellItems {
            array: self.array.resolve().named("IAgileReference::Resolve")?,
            folder: self.folder.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::{Sta, mta};

    #[test]
    fn the_items_are_had_only_when_the_shell_finds_each() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        let items = ShellItems::from_paths(&[windows.clone(), windows.join("System32")]).expect("two items");
        // SAFETY: a method of a live array.
        assert_eq!(unsafe { items.get().GetCount() }.ok(), Some(2));

        let missing = windows.join("no-such-item-here");
        let error = ShellItems::from_paths(&[windows, missing.clone()]).expect_err("one item is missing");
        assert!(matches!(error, ItemsError::NotFound(path) if path == missing));
    }

    /// The ID lists are what other apps know the items by, so however an item was looked up, it has the one that its
    /// whole path gives.
    #[test]
    fn items_of_one_folder_have_the_id_lists_that_their_paths_give() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let scratch = std::env::temp_dir().join(format!("glint-win-items-{}", std::process::id()));
        let (one, two) = (scratch.join("one"), scratch.join("two, too"));
        std::fs::create_dir_all(one.join("a folder")).expect("a scratch folder");
        std::fs::create_dir_all(&two).expect("a scratch folder");
        let names = [
            "a.txt",
            "with  spaces in it.txt",
            " first",
            "100% & more;.md",
            "صور العائلة.jpg",
            "写真.png",
            "🌍",
            "a",
        ];
        for path in [&one, &two]
            .iter()
            .flat_map(|folder| names.map(|name| folder.join(name)))
        {
            std::fs::write(path, "x").expect("a file");
        }
        // Only a path that Windows takes as it is makes these.
        let whole = |path: &std::path::Path| PathBuf::from(format!(r"\\?\{}", path.display()));
        let ends = ["dots...", "a space ", "a."].map(|name| two.join(name));
        for path in &ends {
            std::fs::write(whole(path), "x").expect("a file");
        }

        let mut paths: Vec<PathBuf> = names.iter().map(|name| one.join(name)).collect();
        paths.push(one.join("a folder"));
        paths.extend(names.iter().flat_map(|name| [two.join(name), one.join(name)]));
        paths.extend([r"C:\", r"C:\"].map(PathBuf::from));
        // The shell has two lists for the folders in the profile.
        let profile = PathBuf::from(std::env::var_os("USERPROFILE").expect("USERPROFILE is set"));
        let own = ["AppData", "Documents", "Downloads", "Desktop"].map(|name| profile.join(name));
        paths.extend(own.into_iter().filter(|path| path.exists()));

        let lists = id_lists(&paths);
        let by_path: Vec<_> = paths.iter().map(|path| IdList::from_path(path)).collect();
        let gone = one.join("gone.txt");
        let missing = id_lists(&[one.join("a"), one.join("a.txt"), gone.clone()]).err();
        // Windows' shell doesn't find those, or finds another item in their place: either way it is as it was.
        let ended = ends.map(|path| {
            let by_folder = id_lists(&[two.join("a.txt"), path.clone()]).ok();
            match (by_folder.as_deref(), IdList::from_path(&path)) {
                (Some([_, list]), Some(by_path)) => list.same(&by_path),
                (list, by_path) => list.is_none() && by_path.is_none(),
            }
        });
        let _ = std::fs::remove_dir_all(whole(&scratch));

        let lists = lists.expect("the shell finds each");
        assert_eq!(lists.len(), paths.len());
        for ((path, list), by_path) in paths.iter().zip(&lists).zip(by_path) {
            let by_path = by_path.expect("the shell finds it by its path");
            assert!(list.same(&by_path), "{path:?}");
        }
        assert!(matches!(missing, Some(ItemsError::NotFound(path)) if path == gone));
        assert_eq!(ended, [true; 3]);
    }

    #[test]
    fn shared_items_are_the_same_on_another_thread() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let windows = PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"));
        let items = ShellItems::from_paths(&[windows.clone(), windows]).expect("two items");
        let shared = items.shared().expect("the items for any thread");
        let there = std::thread::spawn(move || {
            mta();
            let items = shared.get().expect("the items");
            // SAFETY: a method of a live array.
            let count = unsafe { items.get().GetCount() }.ok();
            (count, items.folder().is_some())
        });
        assert_eq!(
            there.join().expect("the thread ends"),
            (Some(2), items.folder().is_some())
        );
    }
}
