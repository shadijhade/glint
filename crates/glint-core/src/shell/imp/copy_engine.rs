//! File operations done by Windows' copy engine, with its own progress and questions, and the marks carried to where
//! the items went.

use super::super::{Done, Error, FileOp, Performed, inner};
use super::track::Track;
use super::{hwnd, in_sta};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::{ERROR_CANCELLED, HWND, LPARAM};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, IBindCtx};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_RENAMEONCOLLISION,
    FOF_WANTNUKEWARNING, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IFileOperationProgressSink, IShellItem,
    SHCreateItemFromParsingName,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowThreadProcessId, IsWindowVisible, SetForegroundWindow,
};
use windows::core::{BOOL, ComObject, HSTRING, PCWSTR};

/// HRESULT for "cancelled" from the copy engine's progress dialog.
const COPYENGINE_E_USER_CANCELLED: i32 = 0x8027_0000u32.cast_signed();

/// Visible top-level windows of this process.
fn visible_windows() -> HashSet<isize> {
    /// What `EnumWindows` calls for each top-level window: the visible ones of this process are kept.
    ///
    /// # Safety
    /// `state` must be the address of a `(u32, HashSet<isize>)` that is alive and that nothing else uses while this
    /// runs.
    unsafe extern "system" fn collect(window: HWND, state: LPARAM) -> BOOL {
        // SAFETY: this function's contract: `state` is the pair `visible_windows` lends for the enumeration.
        let (pid, found) = unsafe { &mut *(state.0 as *mut (u32, HashSet<isize>)) };
        let mut owner = 0;
        // SAFETY: the window handle goes by value, and `owner` is a local the call writes.
        unsafe { GetWindowThreadProcessId(window, Some(&raw mut owner)) };
        // SAFETY: the call takes a window handle by value; one whose window is gone answers false.
        if owner == *pid && unsafe { IsWindowVisible(window) }.as_bool() {
            found.insert(window.0 as isize);
        }
        true.into()
    }
    let mut state = (std::process::id(), HashSet::new());
    // SAFETY: `state` outlives the call, and `collect` runs only during it, on this thread: the pointer it gets is
    // the only use of `state` meanwhile.
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&raw mut state as isize));
    }
    state.1
}

/// The copy engine shows its progress, "Replace or Skip Files" and confirmation dialogs from a
/// thread of its own, unowned, so they can open behind our window. While `done` is false, bring each new
/// one to the front like Explorer's (if we're not the foreground app, Windows flashes it instead).
/// Waits on a Condvar first so quick operations (<100 ms) finish with zero sleep and no `EnumWindows` call.
fn raise_new_dialogs(done: Arc<(Mutex<bool>, Condvar)>) -> std::thread::JoinHandle<()> {
    let ours = visible_windows();
    crate::named_thread("shell-dialogs", move || {
        let (lock, wake) = &*done;
        let mut shown = ours.clone();
        let mut finished = lock.lock().unwrap_or_else(PoisonError::into_inner);
        while !*finished {
            let (guard, _) = wake
                .wait_timeout(finished, Duration::from_millis(100))
                .unwrap_or_else(PoisonError::into_inner);
            finished = guard;
            if *finished {
                break;
            }
            drop(finished);
            let now = visible_windows();
            for &window in now.difference(&shown) {
                // SAFETY: the handle goes by value; one whose window is gone makes the call fail.
                unsafe {
                    let _ = SetForegroundWindow(HWND(window as *mut _));
                }
            }
            // A dialog that closes and opens again (the next conflict) is raised again.
            shown = now.union(&ours).copied().collect();
            finished = lock.lock().unwrap_or_else(PoisonError::into_inner);
        }
    })
}

/// The shell item for `path`.
///
/// # Safety
/// Must be called on a thread where COM is initialized.
///
/// # Errors
///
/// `Error::Item` when Windows can't make an item of `path` (it isn't there, say).
unsafe fn item(path: &Path) -> Result<IShellItem, Error> {
    // SAFETY: the path is a NUL-terminated HSTRING that lives through the call.
    unsafe {
        SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>).map_err(|e| Error::Item {
            path: path.display().to_string(),
            error: e.into(),
        })
    }
}

/// A path's bytes without its trailing backslashes, to compare paths in memory.
fn trimmed(path: &Path) -> &[u8] {
    let mut bytes = path.as_os_str().as_encoded_bytes();
    while let Some(rest) = bytes.strip_suffix(b"\\") {
        bytes = rest;
    }
    bytes
}

/// Whether `path` is in `dir`, with the folder's name in any ASCII case.
fn parent_is(path: &Path, dir: &Path) -> bool {
    path.parent()
        .is_some_and(|parent| trimmed(parent).eq_ignore_ascii_case(trimmed(dir)))
}

/// Does the operation `op` with Windows' copy engine on a thread of its own, and carries the marks kept apart from the
/// files to where the items went.
///
/// # Errors
///
/// When an item can't be found, a folder can't be made, or the copy engine fails.
pub fn file_op(owner: isize, op: FileOp) -> Result<Performed, Error> {
    // Marks kept beside the files or on this PC, and not in them, go where the items went (marks::carry). An
    // item in the Recycle Bin keeps its line where it was, for when it comes back.
    let moved = match &op {
        FileOp::Copy { .. } | FileOp::CopyInto { .. } => Some(false),
        FileOp::Move { .. } | FileOp::Rename { .. } | FileOp::MoveBack { .. } => Some(true),
        FileOp::Delete { .. } | FileOp::Restore { .. } | FileOp::Purge { .. } => None,
    };
    // A folder's own marks are in its own streams, and a move to another drive leaves those behind (Windows
    // makes the folder anew there): read before it goes, given to it where it went.
    // Marks know a path as text.
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let leaving: Vec<&Path> = match &op {
        FileOp::Move { sources, .. } => sources.iter().map(PathBuf::as_path).collect(),
        FileOp::MoveBack { items } => items.iter().map(|back| back.path.as_path()).collect(),
        _ => Vec::new(),
    };
    let own: Vec<(String, glint_model::marks::Marks)> = leaving
        .into_iter()
        .filter(|path| path.is_dir())
        .map(|path| {
            let path = text(path);
            let marks = crate::marks::carry::taken(&path);
            (path, marks)
        })
        .filter(|(_, marks)| !marks.is_empty())
        .collect();
    // The folders inside a moved folder lose theirs the same way, but only when the move leaves the volume (on one
    // it is a rename and costs nothing here): read now, for afterwards the source is gone.
    let going: Vec<(&Path, &Path)> = match &op {
        FileOp::Move { sources, dest } => sources.iter().map(|s| (s.as_path(), dest.as_path())).collect(),
        FileOp::MoveBack { items } => items
            .iter()
            .map(|back| (back.path.as_path(), back.folder.as_path()))
            .collect(),
        _ => Vec::new(),
    };
    let inside = inner::read_before_move(&going, &inner::same_volume, &crate::marks::carry::taken);
    // SAFETY: `perform`'s contract: this is `in_sta`'s thread, a single-threaded apartment, and `owner` is the
    // caller's window or zero.
    let performed = in_sta(move || unsafe { perform(owner, op) })??;
    if let Some(moved) = moved {
        let pairs: Vec<(String, String)> = performed
            .items
            .iter()
            .filter_map(|done| Some((text(&done.from), text(done.to.as_deref()?))))
            .collect();
        crate::marks::carry::carry(&pairs, moved);
        for (from, marks) in &own {
            let to = pairs
                .iter()
                .find(|(source, _)| source.eq_ignore_ascii_case(from))
                .map(|(_, to)| to);
            // Only where it has none now: a folder that kept its streams, or one it was merged into, keeps its own.
            if let Some(to) = to.filter(|to| crate::marks::carry::taken(to).is_empty()) {
                crate::marks::carry::given(to, marks);
            }
        }
        // A copy: the folders inside the originals, still there, give theirs to the copies' folders.
        let inside = if moved {
            inside
        } else {
            let roots: Vec<&Path> = performed
                .items
                .iter()
                .filter(|done| done.to.is_some())
                .map(|done| done.from.as_path())
                .collect();
            inner::read_inside(&roots, &crate::marks::carry::taken)
        };
        inner::give_inside(
            &pairs,
            &inside,
            &crate::marks::carry::taken,
            &crate::marks::carry::given,
        );
    }
    Ok(performed)
}

/// A recycled item is `$R…` in the Recycle Bin's folder, with its original path and deletion time
/// in `$I…` next to it: once the `$R` file is back, that record goes too, as Restore does.
fn forget_recycled(recycled: &Path) {
    let in_bin = recycled
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("$recycle.bin"));
    if let Some(record) = crate::recycle::record_of(recycled).filter(|_| in_bin) {
        crate::fsx::tidy(std::fs::remove_file(record));
    }
}

/// Queues what `op` does on `fo`, and says whether there is anything to do (moving files into the
/// folder they're in is nothing).
///
/// # Safety
/// Must be called on a thread in a single-threaded COM apartment, with an engine made on it.
///
/// # Errors
///
/// When an item can't be found, a folder can't be made, or the copy engine refuses an item.
unsafe fn queue(fo: &IFileOperation, op: FileOp) -> Result<bool, Error> {
    // SAFETY: COM calls on this thread's apartment, on the engine the caller made.
    unsafe {
        let restoring = matches!(op, FileOp::Restore { .. });
        let sink = None::<&IFileOperationProgressSink>;
        let none = FILEOPERATION_FLAGS(0);
        match op {
            FileOp::MoveBack { items } | FileOp::Restore { items } => {
                fo.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR)?;
                for back in &items {
                    // As File Explorer restores: into the folder it was deleted from, made again if it's gone.
                    if restoring && !back.folder.exists() {
                        std::fs::create_dir_all(&back.folder).map_err(|error| Error::Folder {
                            path: back.folder.display().to_string(),
                            error,
                        })?;
                    }
                    fo.MoveItem(
                        &item(&back.path)?,
                        &item(&back.folder)?,
                        &HSTRING::from(&back.name),
                        sink,
                    )?;
                }
            }
            FileOp::Purge { paths } => {
                fo.SetOperationFlags(FOF_NOCONFIRMATION)?;
                for path in &paths {
                    fo.DeleteItem(&item(path)?, sink)?;
                }
            }
            FileOp::CopyInto { items } => {
                fo.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR)?;
                for each in &items {
                    fo.CopyItem(
                        &item(&each.path)?,
                        &item(&each.folder)?,
                        &HSTRING::from(&each.name),
                        sink,
                    )?;
                }
            }
            FileOp::Copy { sources, dest } => {
                // Pasting into the folder the files came from makes "name - Copy" duplicates, like Explorer.
                let duplicate = sources.iter().all(|s| parent_is(s, &dest));
                let rename = if duplicate { FOF_RENAMEONCOLLISION } else { none };
                fo.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | rename)?;
                let folder = item(&dest)?;
                for source in &sources {
                    fo.CopyItem(&item(source)?, &folder, PCWSTR::null(), sink)?;
                }
            }
            FileOp::Move { sources, dest } => {
                let sources: Vec<PathBuf> = sources.into_iter().filter(|s| !parent_is(s, &dest)).collect();
                if sources.is_empty() {
                    return Ok(false);
                }
                fo.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR)?;
                let folder = item(&dest)?;
                for source in &sources {
                    fo.MoveItem(&item(source)?, &folder, PCWSTR::null(), sink)?;
                }
            }
            FileOp::Delete {
                paths,
                permanent,
                confirm,
            } => {
                // Like Explorer: recycle without asking, but warn if something can't be recycled.
                let flags = match (permanent, confirm) {
                    (true, _) => none,
                    (false, true) => FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE,
                    (false, false) => FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING,
                };
                fo.SetOperationFlags(flags)?;
                for path in &paths {
                    fo.DeleteItem(&item(path)?, sink)?;
                }
            }
            FileOp::Rename { path, name } => {
                fo.SetOperationFlags(FOF_ALLOWUNDO)?;
                fo.RenameItem(&item(&path)?, &HSTRING::from(name), sink)?;
            }
        }
        Ok(true)
    }
}

/// Does one file operation with the shell's own copy engine, its progress and its questions.
///
/// # Safety
/// Must be called on a thread in a single-threaded COM apartment (`in_sta`); `owner` must be zero or a window
/// handle.
///
/// # Errors
///
/// When an item can't be found, a folder can't be made, or the copy engine fails or refuses an item. Declining a
/// question isn't an error: the result says it wasn't completed.
unsafe fn perform(owner: isize, op: FileOp) -> Result<Performed, Error> {
    // SAFETY: COM calls on this thread's apartment, on interfaces made here; `owner` is zero or a window of the
    // caller's.
    unsafe {
        // Either way, what's left of an item in the Recycle Bin is its `$I` record, which goes too.
        let restoring = matches!(op, FileOp::Restore { .. });
        let purging = matches!(op, FileOp::Purge { .. });
        let fo: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        if owner != 0 {
            fo.SetOwnerWindow(hwnd(owner))?;
        }
        let track = ComObject::new(Track::default());
        let cookie = fo.Advise(&*track.as_interface::<IFileOperationProgressSink>())?;
        // The items asked for: the engine reports what's inside folders too.
        let asked: Vec<PathBuf> = match &op {
            FileOp::Copy { sources, .. } | FileOp::Move { sources, .. } => sources.clone(),
            FileOp::Delete { paths, .. } | FileOp::Purge { paths } => paths.clone(),
            FileOp::Rename { path, .. } => vec![path.clone()],
            FileOp::MoveBack { items } | FileOp::Restore { items } | FileOp::CopyInto { items } => {
                items.iter().map(|b| b.path.clone()).collect()
            }
        };
        if !queue(&fo, op)? {
            let _ = fo.Unadvise(cookie);
            return Ok(Performed {
                completed: true,
                items: Vec::new(),
            });
        }
        let done = Arc::new((Mutex::new(false), Condvar::new()));
        let raiser = raise_new_dialogs(done.clone());
        let performed = fo.PerformOperations();
        *done.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
        done.1.notify_one();
        let _ = raiser.join();
        let _ = fo.Unadvise(cookie);
        let completed = match performed {
            Ok(()) => !fo.GetAnyOperationsAborted().is_ok_and(windows_core::BOOL::as_bool),
            Err(e) if e.code() == ERROR_CANCELLED.to_hresult() || e.code().0 == COPYENGINE_E_USER_CANCELLED => false,
            Err(e) => return Err(e.into()),
        };
        // The items asked for as a set (same path in any ASCII case, with or without a trailing backslash): the
        // engine reports every item inside the folders too, and a big delete compared each with every one asked.
        let key = |path: &Path| trimmed(path).to_ascii_lowercase();
        let wanted: std::collections::HashSet<Vec<u8>> = asked.iter().map(|a| key(a)).collect();
        let items: Vec<Done> = std::mem::take(&mut *track.done.lock().unwrap_or_else(PoisonError::into_inner))
            .into_iter()
            .filter(|d| wanted.contains(&key(&d.from)))
            .collect();
        if restoring {
            items
                .iter()
                .filter(|d| d.to.is_some())
                .for_each(|d| forget_recycled(&d.from));
        } else if purging {
            for d in &items {
                forget_recycled(&d.from);
            }
        }
        Ok(Performed { completed, items })
    }
}
