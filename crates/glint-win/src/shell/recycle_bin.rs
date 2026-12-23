//! The Recycle Bin of every drive: what it holds, emptying it as File Explorer does, and its icon on the desktop.

use crate::com::Sta;
use crate::error::{CallError, Named};
use crate::shell::paths_in;
use crate::window::Hwnd;
use glint_num::size_u32;
use std::path::PathBuf;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Shell::{
    FOLDERID_RecycleBinFolder, IShellItem, KF_FLAG_DEFAULT, SHERB_NOCONFIRMATION, SHEmptyRecycleBinW,
    SHGetKnownFolderItem, SHQUERYRBINFO, SHQueryRecycleBinW,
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
    paths_in(&bin)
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

/// Empties the Recycle Bin without asking: the caller has asked already, in Glint's own dialog (#84). Windows shows its
/// progress in a window `owner` owns.
///
/// # Errors
///
/// When the bin isn't emptied, as when the person cancels it while it runs, and also when it was empty already.
pub fn empty(owner: Option<Hwnd>) -> Result<(), CallError> {
    // SAFETY: the owner goes by value (a window that is gone leaves the progress without one), a null root means every
    // drive, and the flag is a number.
    unsafe { SHEmptyRecycleBinW(owner.map(Hwnd::get), PCWSTR::null(), SHERB_NOCONFIRMATION) }
        .named("SHEmptyRecycleBinW")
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
