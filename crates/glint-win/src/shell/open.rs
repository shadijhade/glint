//! Opening items as File Explorer does: by their default action, with their "open" verb, as administrator, or with an
//! app the user picks.
//! Also an item's Properties window, and Windows' recent items.
//!
//! COM should be initialized on the calling thread first, as a single-threaded apartment for the verbs and windows
//! that need one.

use crate::abi::size_u32;
use crate::error::{CallError, Named};
use crate::window::Hwnd;
use std::ffi::OsStr;
use std::path::Path;
use windows::Win32::UI::Shell::{
    OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OAIF_REGISTER_EXT, OPENASINFO, SEE_MASK_FLAG_NO_UI, SEE_MASK_INVOKEIDLIST,
    SEE_MASK_NOASYNC, SHARD_PATHW, SHAddToRecentDocs, SHELLEXECUTEINFOW, SHOP_FILEPATH, SHObjectProperties,
    SHOpenWithDialog, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

/// Runs `path`'s default action, as a double-click in File Explorer does, and returns once it has started. Windows
/// shows no message of its own when it fails.
///
/// # Errors
///
/// When Windows can't run it, such as `ERROR_NO_ASSOCIATION` when no app opens the file, or `ERROR_CANCELLED` when
/// the user declines an approval.
pub fn by_default(owner: Option<Hwnd>, path: &Path) -> Result<(), CallError> {
    let file = HSTRING::from(path.as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_u32::<SHELLEXECUTEINFOW>(),
        // The item's default action, as File Explorer runs it; what goes wrong comes back here.
        fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: owner.map(Hwnd::get).unwrap_or_default(),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` has its size set and points to `file`, a NUL-terminated `HSTRING` that outlives the call.
    unsafe { ShellExecuteExW(&raw mut info) }.named("ShellExecuteExW")
}

/// Opens `place` with its "open" verb and returns once it has started. That verb stays File Explorer's for folders and
/// for shell places such as `shell:Libraries` or a `search-ms:` query, even when another app opens folders by default.
/// Windows tells the user itself when it can't open the place.
///
/// # Errors
///
/// When Windows can't open it.
pub fn with_open_verb(place: &OsStr) -> Result<(), CallError> {
    let file = HSTRING::from(place);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_u32::<SHELLEXECUTEINFOW>(),
        // Finished before it returns, since the calling process may end right after.
        fMask: SEE_MASK_NOASYNC,
        lpVerb: w!("open"),
        lpFile: PCWSTR(file.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` has its size set and points to a NUL-terminated literal and to `file`, a NUL-terminated `HSTRING`
    // that outlives the call.
    unsafe { ShellExecuteExW(&raw mut info) }.named("ShellExecuteExW")
}

/// Runs `path` as administrator, from `folder`, once the user approves, and returns once it has started. Windows
/// shows no message of its own when it fails.
///
/// # Errors
///
/// When Windows can't start it, or `ERROR_CANCELLED` when the user declines.
pub fn as_admin(owner: Option<Hwnd>, path: &Path, folder: &Path) -> Result<(), CallError> {
    let file = HSTRING::from(path.as_os_str());
    let folder = HSTRING::from(folder.as_os_str());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_u32::<SHELLEXECUTEINFOW>(),
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        hwnd: owner.map(Hwnd::get).unwrap_or_default(),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: PCWSTR(folder.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` has its size set and points to a NUL-terminated literal and to `file` and `folder`,
    // NUL-terminated `HSTRING`s that outlive the call.
    unsafe { ShellExecuteExW(&raw mut info) }.named("ShellExecuteExW")
}

/// Shows the app picker for `path`, which opens the file with the app picked and can make that app the default.
///
/// # Errors
///
/// When Windows can't show the picker, or `ERROR_CANCELLED` when the user closes it.
pub fn with_picked_app(owner: Option<Hwnd>, path: &Path) -> Result<(), CallError> {
    let file = HSTRING::from(path.as_os_str());
    let info = OPENASINFO {
        pcszFile: PCWSTR(file.as_ptr()),
        pcszClass: PCWSTR::null(),
        oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_EXEC,
    };
    // SAFETY: `info` points to `file`, a NUL-terminated `HSTRING` that outlives the call.
    unsafe { SHOpenWithDialog(owner.map(Hwnd::get), &raw const info) }.named("SHOpenWithDialog")
}

/// Shows the Properties window of `path`, and returns whether Windows could.
#[must_use]
pub fn properties(owner: Option<Hwnd>, path: &Path) -> bool {
    let file = HSTRING::from(path.as_os_str());
    // SAFETY: `file` is a NUL-terminated `HSTRING` that outlives the call, and no page is named.
    unsafe { SHObjectProperties(owner.map(Hwnd::get), SHOP_FILEPATH, &file, PCWSTR::null()) }.as_bool()
}

/// Puts `path` in Windows' recent items, as File Explorer does with what it opens. Windows leaves it out when it is
/// set not to keep them.
pub fn add_to_recent(path: &Path) {
    let file = HSTRING::from(path.as_os_str());
    // SAFETY: with `SHARD_PATHW` the item is a NUL-terminated UTF-16 path, which `file` is, and it outlives the call.
    unsafe { SHAddToRecentDocs(SHARD_PATHW.0.cast_unsigned(), Some(file.as_ptr().cast())) };
}
