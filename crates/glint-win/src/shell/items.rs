//! Several items of the shell in one array, as its handlers for more than one item take them.

use super::IdList;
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
        let id_lists = paths
            .iter()
            .map(|path| IdList::from_path(path).ok_or_else(|| ItemsError::NotFound(path.clone())))
            .collect::<Result<Vec<_>, _>>()?;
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
