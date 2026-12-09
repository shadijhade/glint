//! Opening a folder in a File Explorer window with items in it selected.
//!
//! The calling thread should be in a COM apartment, as the shell's calls need one.

use crate::error::{CallError, Named};
use crate::shell::IdList;
use std::path::{Path, PathBuf};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{ILFindLastID, SHOpenFolderAndSelectItems};

/// Why File Explorer didn't show a folder.
#[derive(Debug, thiserror::Error)]
pub enum SelectError {
    /// The shell can't parse the folder's path.
    #[error("the shell doesn't know the folder")]
    UnknownFolder,
    /// File Explorer couldn't open the folder or select the items.
    #[error(transparent)]
    Call(#[from] CallError),
}

/// Opens `folder` in a File Explorer window, or brings forward one that shows it, with `items` selected in it. Items
/// the shell can't find are left out, and with none the folder opens alone. File Explorer may take a moment to answer.
///
/// # Errors
///
/// [`SelectError::UnknownFolder`] when the shell can't parse `folder`, and [`SelectError::Call`] when File Explorer
/// can't open it.
pub fn open_and_select(folder: &Path, items: &[PathBuf]) -> Result<(), SelectError> {
    let folder = IdList::parse(folder).map_err(|_| SelectError::UnknownFolder)?;
    let items: Vec<IdList> = items.iter().filter_map(|item| IdList::parse(item).ok()).collect();
    if items.is_empty() {
        // SAFETY: the folder's ID list lives until the call returns.
        unsafe { SHOpenFolderAndSelectItems(folder.as_ptr(), None, 0) }.named("SHOpenFolderAndSelectItems")?;
        return Ok(());
    }
    let children: Vec<*const ITEMIDLIST> = items
        .iter()
        // SAFETY: a valid ID list. Its last ID, which names the item in its folder, lies inside it.
        .map(|item| unsafe { ILFindLastID(item.as_ptr()) }.cast_const())
        .collect();
    // SAFETY: the folder's ID list lives until the call returns, and so does `items`, which the children point into.
    unsafe { SHOpenFolderAndSelectItems(folder.as_ptr(), Some(&children), 0) }.named("SHOpenFolderAndSelectItems")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;

    #[test]
    fn a_folder_the_shell_cannot_parse_opens_nothing() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let nowhere = Path::new(r"C:\no-such-folder-here\at-all");
        assert!(matches!(
            open_and_select(nowhere, &[nowhere.join("a.txt")]),
            Err(SelectError::UnknownFolder)
        ));
    }
}
