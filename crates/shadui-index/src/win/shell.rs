//! The shell's known folders, and programs it runs elevated.

use super::{Handle, os_error, wide};
use crate::num;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    KF_FLAG_DEFAULT, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, SHGetKnownFolderPath,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{GUID, PCWSTR};

/// Why a program couldn't be run elevated.
#[derive(Debug, thiserror::Error)]
pub enum ElevateError {
    /// The UAC prompt was declined.
    #[error("{}", crate::CANCELLED)]
    Cancelled,
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Runs `exe args` elevated, with the UAC prompt shown over `owner`, waits for it to finish and returns its exit
/// code.
///
/// # Errors
///
/// `Cancelled` when the prompt is declined, and `Io` when `exe` can't be started or its exit code can't be read.
pub(crate) fn run_elevated(exe: &Path, args: &OsStr, owner: Option<isize>) -> Result<u32, ElevateError> {
    let verb = wide("runas");
    let file = wide(exe);
    let params = wide(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: num::size_u32::<SHELLEXECUTEINFOW>(),
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: HWND(owner.unwrap_or(0) as *mut _),
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: `info` has its size set and points to `verb`, `file` and `params`, NUL-terminated strings that outlive
    // the call.
    if let Err(e) = unsafe { ShellExecuteExW(&raw mut info) } {
        return Err(if e.code() == ERROR_CANCELLED.to_hresult() {
            ElevateError::Cancelled
        } else {
            os_error(e).into()
        });
    }
    // SAFETY: `ShellExecuteExW` gave this handle to the caller to close, as `SEE_MASK_NOCLOSEPROCESS` asks, and nothing
    // else owns or closes it.
    let process = unsafe { Handle::from_raw(info.hProcess) };
    let mut code = 0;
    // SAFETY: `process` keeps the handle open until it drops, after this; `code` is a local the call writes.
    unsafe {
        WaitForSingleObject(process.raw(), INFINITE);
        GetExitCodeProcess(process.raw(), &raw mut code).map_err(os_error)?;
    }
    Ok(code)
}

/// The path of the known folder `id`.
///
/// # Errors
///
/// Any error from Windows for the folder, such as an `id` it doesn't know, and one when its path isn't readable.
pub(crate) fn known_folder(id: &GUID) -> io::Result<PathBuf> {
    // SAFETY: `id` is a live reference, and no token is passed.
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.map_err(os_error)?;
    // SAFETY: on success the path is a NUL-terminated string Windows allocated, not freed yet.
    let result = unsafe { path.to_string() }
        .map(PathBuf::from)
        .map_err(|_| io::Error::other("unreadable folder path"));
    // SAFETY: the path is the string `SHGetKnownFolderPath` allocated; it was copied above and is freed once, with
    // `CoTaskMemFree`, as the call documents.
    unsafe { CoTaskMemFree(Some(path.0 as *const _)) };
    result
}
