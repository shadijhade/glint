//! The Recycle Bin of every drive: what it holds, emptying it as File Explorer does, and its icon on the desktop.

use crate::com::Sta;
use crate::error::{CallError, Named};
use crate::shell::display_name;
use crate::window::Hwnd;
use glint_num::size_u32;
use std::path::PathBuf;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_RecycleBinFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT, SHEmptyRecycleBinW,
    SHGetKnownFolderItem, SHQUERYRBINFO, SHQueryRecycleBinW, SIGDN_FILESYSPATH,
};
use windows::core::{PCWSTR, s, w};

/// The `$R` path of each item in the Recycle Bin, as the shell lists them, on every drive and where a folder such as
/// Documents is kept elsewhere. An item without a path in the file system is left out.
///
/// # Errors
///
/// When the shell can't list the Recycle Bin, as on a thread without COM.
pub fn items() -> Result<Vec<PathBuf>, CallError> {
    // SAFETY: the folder's ID goes by reference and lives through the call, and no access token is passed.
    let bin: IShellItem = unsafe { SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None) }
        .named("SHGetKnownFolderItem")?;
    // SAFETY: a method of the item, with no bind context and the handler's ID by reference.
    let items: IEnumShellItems =
        unsafe { bin.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems) }.named("IShellItem::BindToHandler")?;
    let mut paths = Vec::new();
    loop {
        let mut batch: [Option<IShellItem>; 32] = Default::default();
        let mut fetched = 0u32;
        // SAFETY: `batch` goes as a slice, so `Next` fills no more than it holds, and `fetched` is a local it writes.
        unsafe { items.Next(&mut batch, Some(&raw mut fetched)) }.named("IEnumShellItems::Next")?;
        if fetched == 0 {
            break;
        }
        for item in batch.iter().take(fetched as usize).flatten() {
            if let Some(path) = display_name(item, SIGDN_FILESYSPATH) {
                paths.push(PathBuf::from(path));
            }
        }
    }
    Ok(paths)
}

/// How many items the Recycle Bin holds. `None` when Windows can't say.
#[must_use]
pub fn item_count() -> Option<i64> {
    let mut info = SHQUERYRBINFO {
        cbSize: size_u32::<SHQUERYRBINFO>(),
        ..Default::default()
    };
    // SAFETY: a null root means every drive, and `info` is a local with its size set, as the call asks.
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &raw mut info) }.ok()?;
    Some(info.i64NumItems)
}

/// Empties the Recycle Bin: Windows asks first, in a dialog `owner` owns, and then shows its progress.
///
/// # Errors
///
/// When the bin isn't emptied, as when the person says no, and also when it was empty already.
pub fn empty(owner: Option<Hwnd>) -> Result<(), CallError> {
    // SAFETY: the owner goes by value (a window that is gone leaves the dialog without one), a null root means every
    // drive, and no flags are passed.
    unsafe { SHEmptyRecycleBinW(owner.map(Hwnd::get), PCWSTR::null(), 0) }.named("SHEmptyRecycleBinW")
}

/// Has the desktop's icon show again whether the bin is empty. Windows doesn't see to it for what another program
/// recycles or restores, be it with Windows' own copy engine, and `SHChangeNotify` doesn't do it either.
pub fn update_icon() {
    type Found = unsafe extern "system" fn() -> isize;
    // The shell asks for an apartment. A thread in the multithreaded one can't enter this one, and needn't.
    let _apartment = Sta::enter();
    // Microsoft doesn't document the function, so it is looked up rather than linked: without it the icon is late.
    // SAFETY: two literals for names. shell32.dll, which this file's other calls link, is there for the process's life.
    let found = unsafe {
        GetModuleHandleW(w!("shell32.dll"))
            .ok()
            .and_then(|shell| GetProcAddress(shell, s!("SHUpdateRecycleBinIcon")))
    };
    if let Some(update) = found {
        // SAFETY: shell32.dll has `void SHUpdateRecycleBinIcon(void)`, which takes nothing and returns nothing.
        unsafe { std::mem::transmute::<Found, unsafe extern "system" fn()>(update)() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bin_says_how_many_items_it_holds() {
        // Without one of its own the thread would share another's, and crash when that one ends during the call.
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        assert!(item_count().is_some_and(|count| count >= 0));
    }
}
