//! Items opened as File Explorer opens them, with a picked app, or as administrator. Also an item's Properties and
//! Share windows, and a terminal in a folder.

use super::super::Error;
use super::{context_verb, hwnd, in_sta};
use glint_model::cut::after_prefix;
use glint_model::num::size_u32;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_NO_ASSOCIATION, ERROR_PATH_NOT_FOUND,
};
use windows::Win32::System::Com::{IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::{
    IShellLinkW, OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OAIF_REGISTER_EXT, OPENASINFO, SEE_MASK_FLAG_NO_UI,
    SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC, SHARD_PATHW, SHAddToRecentDocs, SHELLEXECUTEINFOW, SHOP_FILEPATH,
    SHObjectProperties, SHOpenWithDialog, ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, Interface, PCWSTR, create_instance};

/// Shows the Properties dialog of `path`.
///
/// # Errors
///
/// `Error::NoProperties` when Windows can't show it.
pub fn show_properties(owner: isize, path: &str) -> Result<(), Error> {
    let shown =
        // SAFETY: the path is a NUL-terminated `HSTRING` that lives until the call returns; the owner window goes
        // by value.
        unsafe { SHObjectProperties(Some(hwnd(owner)), SHOP_FILEPATH, &HSTRING::from(path), PCWSTR::null()) };
    if shown.as_bool() {
        Ok(())
    } else {
        Err(Error::NoProperties)
    }
}

/// Shows the app picker for `path`.
///
/// # Errors
///
/// When the thread for the dialog can't be made or the dialog fails.
pub fn open_with(owner: isize, path: PathBuf) -> Result<(), Error> {
    // SAFETY: `pick_app`'s contract: this is `in_sta`'s thread, a single-threaded apartment, and `owner` is the
    // caller's window or zero.
    in_sta(move || unsafe { pick_app(owner, &path) })?
}

/// The app picker, which opens the file with what's picked (and can make it the default).
///
/// # Safety
/// Must be called on a thread in a single-threaded COM apartment (`in_sta`); `owner` must be zero or a window
/// handle.
///
/// # Errors
///
/// When Windows can't show the picker.
unsafe fn pick_app(owner: isize, path: &Path) -> Result<(), Error> {
    // SAFETY: `file` outlives the dialog that reads it, and `owner` is zero or a window of the caller's.
    unsafe {
        let file = HSTRING::from(path.as_os_str());
        let info = OPENASINFO {
            pcszFile: PCWSTR(file.as_ptr()),
            pcszClass: PCWSTR::null(),
            oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_EXEC,
        };
        match SHOpenWithDialog(Some(hwnd(owner)), &raw const info) {
            Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => Err(e.into()),
            _ => Ok(()),
        }
    }
}

/// Opens `path` as a double-click in File Explorer does, and gives the folder of a shortcut to a folder.
///
/// # Errors
///
/// When the thread for it can't be made, or Windows can't open the file.
pub fn open_item(owner: isize, path: PathBuf) -> Result<Option<PathBuf>, Error> {
    // SAFETY: this is `in_sta`'s thread, a single-threaded apartment, as `shortcut_folder`, the shell's verbs and
    // `pick_app` need. `info` has its size set and points to `file`, a NUL-terminated `HSTRING` that outlives both
    // calls it is given to.
    in_sta(move || unsafe {
        if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("lnk"))
            && let Some(folder) = shortcut_folder(&path)
        {
            return Ok(Some(folder));
        }
        let file = HSTRING::from(path.as_os_str());
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_u32::<SHELLEXECUTEINFOW>(),
            // The item's default action, as File Explorer runs it; what goes wrong comes back here.
            fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            hwnd: hwnd(owner),
            lpFile: PCWSTR(file.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        match ShellExecuteExW(&raw mut info) {
            Ok(()) => {
                // In Windows' recent items, as File Explorer puts what it opens (Windows leaves it out
                // when it's set not to keep them); not a copy Glint extracted or downloaded to open.
                if !crate::archive::extract::is_ours(&path) {
                    SHAddToRecentDocs(SHARD_PATHW.0 as u32, Some(file.as_ptr().cast()));
                }
                Ok(None)
            }
            // Declined, such as an administrator approval.
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
            Err(e) if e.code() == ERROR_NO_ASSOCIATION.to_hresult() => pick_app(owner, &path).map(|()| None),
            Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => Err(Error::AccessDenied),
            Err(e)
                if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() || e.code() == ERROR_PATH_NOT_FOUND.to_hresult() =>
            {
                Err(Error::NotFound)
            }
            Err(e) => Err(e.into()),
        }
    })?
}

/// Runs `path` as administrator, from its own folder.
///
/// # Errors
///
/// When the thread for it can't be made, or Windows can't start it (declining the approval isn't an error).
pub fn run_as_admin(owner: isize, path: PathBuf) -> Result<(), Error> {
    // SAFETY: this is `in_sta`'s thread. `info` has its size set and points to a NUL-terminated literal and to
    // `file` and `folder`, NUL-terminated `HSTRING`s that outlive the call.
    in_sta(move || unsafe {
        let file = HSTRING::from(path.as_os_str());
        let folder = HSTRING::from(path.parent().map(Path::as_os_str).unwrap_or_default());
        let mut info = SHELLEXECUTEINFOW {
            cbSize: size_u32::<SHELLEXECUTEINFOW>(),
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            hwnd: hwnd(owner),
            lpVerb: windows::core::w!("runas"),
            lpFile: PCWSTR(file.as_ptr()),
            lpDirectory: PCWSTR(folder.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        match ShellExecuteExW(&raw mut info) {
            // Declined at Windows' approval prompt.
            Err(e) if e.code() != ERROR_CANCELLED.to_hresult() => Err(e.into()),
            _ => Ok(()),
        }
    })?
}

/// Where a shortcut points, when that's a folder (not a file, nor a place such as This PC).
///
/// # Safety
/// Must be called on a thread where COM is initialized.
unsafe fn shortcut_folder(path: &Path) -> Option<PathBuf> {
    // SAFETY: COM calls on this thread's apartment, on a link made here; `target` is a local buffer and GetPath is
    // given its length.
    unsafe {
        let link: IShellLinkW = create_instance(&ShellLink).ok()?;
        link.cast::<IPersistFile>()
            .ok()?
            .Load(&HSTRING::from(path.as_os_str()), STGM_READ)
            .ok()?;
        let mut target = vec![0u16; 32_768];
        link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
        target.truncate(target.iter().position(|&c| c == 0)?);
        let target = PathBuf::from(OsString::from_wide(&target));
        (!target.as_os_str().is_empty() && crate::fsx::stat(&target).is_some_and(|e| e.dir)).then_some(target)
    }
}

/// Opens Windows Terminal in `path`, or a Command Prompt where it isn't installed.
///
/// # Errors
///
/// When neither can be started.
pub fn open_terminal(path: &Path) -> Result<(), Error> {
    const CREATE_NEW_CONSOLE: u32 = 0x10;
    let text: &str = &path.to_string_lossy();
    // WSL2 path (`\\wsl.localhost\Ubuntu\...`): launch the Linux distribution directly at that folder.
    if let Some(rest) = after_prefix(text, r"\\wsl.localhost\").or_else(|| after_prefix(text, r"\\wsl$\")) {
        let distro = rest.split('\\').next().unwrap_or_default();
        if !distro.is_empty() {
            if Command::new("wt.exe")
                .args(["-d", text, "wsl.exe", "-d", distro])
                .spawn()
                .is_ok()
            {
                return Ok(());
            }
            if Command::new("wsl.exe")
                .args(["-d", distro, "--cd", text])
                .creation_flags(CREATE_NEW_CONSOLE)
                .spawn()
                .is_ok()
            {
                return Ok(());
            }
        }
    }
    if Command::new("wt.exe").arg("-d").arg(path).spawn().is_ok() {
        return Ok(());
    }
    Command::new("cmd.exe")
        .current_dir(path)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map(|_| ())
        .map_err(Error::Terminal)
}

/// Shows the Windows Share flyout for `paths`.
///
/// # Errors
///
/// When the Share verb can't be found or run.
pub fn windows_share(owner: isize, paths: &[PathBuf]) -> Result<(), Error> {
    // SAFETY: `context_verb`'s contract is the caller's here: Share is asked for from the UI thread, where COM is
    // initialized; `owner` is its window or zero.
    unsafe { context_verb(owner, paths, c"Windows.ModernShare", false) }
}
