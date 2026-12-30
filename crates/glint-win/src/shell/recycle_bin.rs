//! The Recycle Bin of every drive: what it holds, emptying it as File Explorer does, and its icon on the desktop.

use crate::com::Sta;
use crate::error::{CallError, Named};
use crate::shell::paths_in;
use crate::text::wide_path;
use crate::window::Hwnd;
use glint_num::size_u32;
use std::path::{Path, PathBuf};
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

/// How much there is in a Recycle Bin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    /// The items that were deleted: a folder is one, with everything in it.
    pub items: u64,
    /// The size of them all.
    pub bytes: u64,
}

/// What the Recycle Bin of the drive at `root` holds, such as `C:\`, or without one that of every drive. `None` when
/// Windows can't say, as for a drive that has no bin.
#[must_use]
pub fn held(root: Option<&Path>) -> Option<Held> {
    let mut info = SHQUERYRBINFO {
        cbSize: size_u32::<SHQUERYRBINFO>(),
        ..Default::default()
    };
    let root = root.map(wide_path);
    let at = root.as_ref().map_or(PCWSTR::null(), |root| PCWSTR(root.as_ptr()));
    // SAFETY: `at` is null, which means every drive, or ends in a zero and outlives the call. `info` is a local with its
    // size set, as the call asks.
    unsafe { SHQueryRecycleBinW(at, &raw mut info) }.ok()?;
    Some(Held {
        items: u64::try_from(info.i64NumItems).ok()?,
        bytes: u64::try_from(info.i64Size).ok()?,
    })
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
    use crate::volumes::DriveLetters;

    #[test]
    fn the_bin_says_what_it_holds_and_a_drive_that_is_not_there_has_none() {
        // Without one of its own the thread would share another's, and crash when that one ends during the call.
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        assert!(held(None).is_some());
        let gone = ('A'..='Z').find(|&letter| !DriveLetters::now().contains(letter));
        let gone = gone.map(|letter| PathBuf::from(format!("{letter}:\\")));
        assert_eq!(gone.and_then(|root| held(Some(&root))), None);
    }
}
