//! Opening items as File Explorer does: by their default action, in File Explorer itself, as administrator, or with an
//! app the user picks.
//! Also starting a program with parameters, the Properties window of an item or of several, and Windows' recent items.
//!
//! COM should be initialized on the calling thread first, as a single-threaded apartment for the verbs and windows
//! that need one.

use super::device::is_on_device;
use super::drag::DataObject;
use super::id_list::IdList;
use super::item::ShellItem;
use crate::error::{CallError, Named};
use crate::window::Hwnd;
use glint_num::size_u32;
use std::ffi::OsStr;
use std::path::Path;
use windows::Win32::System::SystemServices::{SFGAO_FILESYSTEM, SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Shell::{
    OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OAIF_REGISTER_EXT, OPENASINFO, SEE_MASK_CLASSNAME, SEE_MASK_FLAG_NO_UI,
    SEE_MASK_IDLIST, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC, SHARD_PATHW, SHAddToRecentDocs, SHELLEXECUTEINFOW,
    SHMultiFileProperties, SHOP_FILEPATH, SHObjectProperties, SHOpenWithDialog, ShellExecuteExW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{SW_SHOW, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

/// An item to start, in the text that `ShellExecuteExW` reads.
struct Start {
    file: HSTRING,
    folder: Option<HSTRING>,
}

impl Start {
    /// `path`, started in the folder that it is in.
    fn of(path: &Path) -> Self {
        Self {
            file: HSTRING::from(path.as_os_str()),
            folder: folder_of(path),
        }
    }

    /// What `ShellExecuteExW` is given to start the item for `owner`, with `mask` besides. It points to the text in
    /// `self`.
    fn info(&self, owner: Option<Hwnd>, mask: u32) -> SHELLEXECUTEINFOW {
        SHELLEXECUTEINFOW {
            cbSize: size_u32::<SHELLEXECUTEINFOW>(),
            // Started before the call returns, and what goes wrong comes back from it.
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI | mask,
            hwnd: owner.map(Hwnd::get).unwrap_or_default(),
            lpFile: PCWSTR(self.file.as_ptr()),
            lpDirectory: pointer_to(self.folder.as_ref()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        }
    }
}

/// The folder that `path` is in, where what opens it starts, as from File Explorer. Without it a script would start in
/// this process's own folder and find nothing that lies beside it. None for what is in no folder, as a drive.
pub(super) fn folder_of(path: &Path) -> Option<HSTRING> {
    path.parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .map(|folder| HSTRING::from(folder.as_os_str()))
}

/// `folder` as the shell's calls take it, null when there is none. With an empty text the menu's commands fail.
pub(super) fn pointer_to(folder: Option<&HSTRING>) -> PCWSTR {
    folder.map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr()))
}

/// Runs `path`'s default action in the folder that it is in, as a double-click in File Explorer does, and returns once
/// it has started. Windows shows no message of its own when it fails.
///
/// # Errors
///
/// When Windows can't run it, such as `ERROR_NO_ASSOCIATION` when no app opens the file, or `ERROR_CANCELLED` when
/// the user declines an approval.
pub fn by_default(owner: Option<Hwnd>, path: &Path) -> Result<(), CallError> {
    let start = Start::of(path);
    // The item's default action, as File Explorer runs it.
    let mut info = start.info(owner, SEE_MASK_INVOKEIDLIST);
    // SAFETY: `info` has its size set and points to the NUL-terminated `HSTRING`s of `start`, which outlives the call.
    unsafe { ShellExecuteExW(&raw mut info) }.named("ShellExecuteExW")
}

/// Opens `place` in File Explorer, with its "open" verb, and returns once it has started: a folder, whatever else opens
/// folders on this PC, and shell places such as `shell:Libraries` or a `search-ms:` query, whose verb is File Explorer's. A
/// folder on a phone or a camera ([`super::device`]) opens too. Windows tells the user itself when it can't open the place.
///
/// # Errors
///
/// When Windows can't open it.
pub fn in_explorer(place: &OsStr) -> Result<(), CallError> {
    let file = HSTRING::from(place);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_u32::<SHELLEXECUTEINFOW>(),
        // Finished before it returns, since the calling process may end right after.
        fMask: SEE_MASK_NOASYNC,
        lpVerb: w!("open"),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // Windows has no text for what is on a device.
    let ids = if is_on_device(Path::new(place)) {
        Some(IdList::of(ShellItem::from_path(Path::new(place))?.get())?)
    } else {
        None
    };
    if let Some(ids) = &ids {
        info.fMask |= SEE_MASK_IDLIST;
        info.lpIDList = ids.as_ptr().cast_mut().cast();
    } else {
        info.lpFile = PCWSTR(file.as_ptr());
    }
    if is_plain_folder(place) {
        // The class of everything that has something in it, whose "open" is File Explorer's. Folders on the disk are of one of
        // their own as well, where programs put theirs, Glint among them.
        info.fMask |= SEE_MASK_CLASSNAME;
        info.lpClass = w!("Folder");
    }
    // SAFETY: `info` has its size set and points to NUL-terminated literals, and to `file`, a NUL-terminated `HSTRING`, or
    // to `ids`, a valid ID list that the call only reads. Both outlive the call.
    unsafe { ShellExecuteExW(&raw mut info) }.named("ShellExecuteExW")
}

/// Whether `place` is a folder on a disk, by its path or a name such as `shell:Downloads`: no drive or share, no place that
/// only the shell has, and no archive, which the shell takes for a folder.
fn is_plain_folder(place: &OsStr) -> bool {
    let Ok(item) = ShellItem::from_path(Path::new(place)) else {
        return false;
    };
    // SAFETY: the item is alive, and the call only reads it.
    let is_folder = unsafe { item.get().GetAttributes(SFGAO_FILESYSTEM | SFGAO_FOLDER | SFGAO_STREAM) }
        .is_ok_and(|has| has == SFGAO_FILESYSTEM | SFGAO_FOLDER);
    is_folder && item.file_system_path().is_some_and(|path| path.parent().is_some())
}

/// Runs `path` as administrator, in the folder that it is in, once the user approves, and returns once it has started.
/// Windows shows no message of its own when it fails.
///
/// # Errors
///
/// When Windows can't start it, or `ERROR_CANCELLED` when the user declines.
pub fn as_admin(owner: Option<Hwnd>, path: &Path) -> Result<(), CallError> {
    let start = Start::of(path);
    let mut info = SHELLEXECUTEINFOW {
        lpVerb: w!("runas"),
        ..start.info(owner, 0)
    };
    // SAFETY: `info` has its size set and points to a NUL-terminated literal and to the NUL-terminated `HSTRING`s of
    // `start`, which outlives the call.
    unsafe { ShellExecuteExW(&raw mut info) }.named("ShellExecuteExW")
}

/// Why [`program`] didn't start a program, from `ShellExecuteW`'s answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ProgramError {
    /// The program, or a folder on its path, isn't there (`SE_ERR_FNF` or `SE_ERR_PNF`).
    #[error("the program isn't there")]
    NotFound,
    /// Windows denied access (`SE_ERR_ACCESSDENIED`), as when the user declines the administrator prompt.
    #[error("access to the program was denied")]
    AccessDenied,
    /// Another failure, with `ShellExecuteW`'s answer, which is 32 or less.
    #[error("the program didn't start (code {0})")]
    Other(isize),
}

/// Starts the program at `path` with `parameters` through `ShellExecuteW`, with the "open" verb and `SW_SHOW`, and
/// returns once Windows has started it. Windows shows the administrator prompt first when the program needs elevation.
///
/// # Errors
///
/// When Windows doesn't start it.
pub fn program(path: &Path, parameters: &OsStr) -> Result<(), ProgramError> {
    let file = HSTRING::from(path.as_os_str());
    let parameters = HSTRING::from(parameters);
    // SAFETY: the verb is a NUL-terminated literal, and `file` and `parameters` are NUL-terminated `HSTRING`s that
    // outlive the call. No window and no folder are passed.
    let answer = unsafe { ShellExecuteW(None, w!("open"), &file, &parameters, PCWSTR::null(), SW_SHOW) };
    started(answer.0 as isize)
}

/// Converts `answer`, the value that `ShellExecuteW` returns, which is above 32 when the program started and an error
/// code otherwise.
///
/// # Errors
///
/// When `answer` is 32 or less.
fn started(answer: isize) -> Result<(), ProgramError> {
    match answer {
        33.. => Ok(()),
        2 | 3 => Err(ProgramError::NotFound),
        5 => Err(ProgramError::AccessDenied),
        code => Err(ProgramError::Other(code)),
    }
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

/// Shows the one Properties window that several items share: their number, their size together and what they have in
/// common. Windows ties it to no other window.
///
/// # Errors
///
/// When Windows can't show it.
pub fn shared_properties(items: &DataObject) -> Result<(), CallError> {
    // SAFETY: the data object is alive, Windows takes a reference of its own for as long as it shows the window, and
    // there are no flags.
    unsafe { SHMultiFileProperties(items.get(), 0) }.named("SHMultiFileProperties")
}

/// Puts `path` in Windows' recent items, as File Explorer does with what it opens. Windows leaves it out when it is
/// set not to keep them.
pub fn add_to_recent(path: &Path) {
    let file = HSTRING::from(path.as_os_str());
    // SAFETY: with `SHARD_PATHW` the item is a NUL-terminated UTF-16 path, which `file` is, and it outlives the call.
    unsafe { SHAddToRecentDocs(SHARD_PATHW.0.cast_unsigned(), Some(file.as_ptr().cast())) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;

    #[test]
    fn an_item_starts_in_the_folder_it_is_in() {
        let given = |path: &str| {
            let start = Start::of(Path::new(path));
            let info = start.info(None, SEE_MASK_INVOKEIDLIST);
            // SAFETY: the two point to the NUL-terminated text of `start`, or to none, for which nothing is read.
            unsafe {
                let folder = (!info.lpDirectory.is_null()).then(|| info.lpDirectory.to_hstring());
                (info.lpFile.to_hstring(), folder)
            }
        };
        for (path, folder) in [
            (r"C:\Demo\my tools\build.cmd", r"C:\Demo\my tools"),
            (r"C:\build.cmd", r"C:\"),
            (r"\\nas\tools\build.cmd", r"\\nas\tools\"),
        ] {
            assert_eq!(given(path), (path.into(), Some(folder.into())));
        }
        assert_eq!(given(r"C:\"), (r"C:\".into(), None), "a drive is in no folder");
    }

    #[test]
    fn a_folder_on_the_disk_is_told_from_other_places() {
        std::thread::spawn(|| {
            let _apartment = Sta::enter().expect("a new thread enters an apartment");
            let folder = std::env::temp_dir().join(format!("glint-win-plain-folder-{}", std::process::id()));
            std::fs::create_dir_all(&folder).expect("it is made");
            let archive = folder.join("a.zip");
            // The end of an archive with nothing in it.
            std::fs::write(&archive, [&b"PK\x05\x06"[..], &[0; 18]].concat()).expect("it is written");
            for place in [folder.as_os_str(), OsStr::new("shell:Windows")] {
                assert!(is_plain_folder(place), "{}", place.display());
            }
            let gone = folder.join("gone");
            for place in [archive.as_os_str(), gone.as_os_str()] {
                assert!(!is_plain_folder(place), "{}", place.display());
            }
            for place in [
                "C:\\",
                "shell:Libraries",
                "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
                "https://glint.example/",
            ] {
                assert!(!is_plain_folder(OsStr::new(place)), "{place}");
            }
            std::fs::remove_dir_all(&folder).expect("it is removed");
        })
        .join()
        .expect("the thread finishes");
    }

    #[test]
    fn an_answer_above_32_is_a_start_and_any_other_a_failure() {
        assert_eq!(started(42), Ok(()));
        assert_eq!(started(33), Ok(()));
        assert_eq!(started(2), Err(ProgramError::NotFound));
        assert_eq!(started(3), Err(ProgramError::NotFound));
        assert_eq!(started(5), Err(ProgramError::AccessDenied));
        // Out of memory, SE_ERR_NOASSOC and SE_ERR_DLLNOTFOUND.
        assert_eq!(started(0), Err(ProgramError::Other(0)));
        assert_eq!(started(31), Err(ProgramError::Other(31)));
        assert_eq!(started(32), Err(ProgramError::Other(32)));
    }

    #[test]
    fn a_program_that_isnt_there_is_not_found() {
        std::thread::spawn(|| {
            let _apartment = Sta::enter().expect("a new thread enters an apartment");
            let missing = std::env::temp_dir()
                .join(format!("glint-win-no-such-folder-{}", std::process::id()))
                .join("setup.exe");
            assert_eq!(program(&missing, OsStr::new("/S")), Err(ProgramError::NotFound));
        })
        .join()
        .expect("the thread finishes");
    }
}
