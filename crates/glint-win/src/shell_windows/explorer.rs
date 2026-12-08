//! Opening folders in File Explorer's windows, with items in them selected.
//!
//! The calling thread should be in a COM apartment, as the shell's calls need one.

use crate::error::{CallError, Named};
use crate::shell::IdList;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{ILFindLastID, SHOpenFolderAndSelectItems, SHParseDisplayName};
use windows::core::HSTRING;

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
    let folder = parsed(folder).ok_or(SelectError::UnknownFolder)?;
    let items: Vec<IdList> = items.iter().filter_map(|item| parsed(item)).collect();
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

/// The ID list of `path` as `SHParseDisplayName` gives it, under the known folder it is in. `None` when the shell can't
/// parse it.
fn parsed(path: &Path) -> Option<IdList> {
    let mut pidl = std::ptr::null_mut();
    // SAFETY: the name is a NUL-terminated string that outlives the call, and `pidl` is a local the call fills.
    unsafe {
        SHParseDisplayName(
            &HSTRING::from(path.as_os_str()),
            None::<&IBindCtx>,
            &raw mut pidl,
            0,
            None,
        )
    }
    .ok()?;
    // SAFETY: SHParseDisplayName allocated the ID list with CoTaskMemAlloc, and nothing else frees it.
    unsafe { IdList::from_raw(pidl) }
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
