//! The calls into Windows behind this module's operations.

use super::{Clip, ClipboardFiles, Done, Error, FileOp, Performed};
use glint_model::cut::after_prefix;
use glint_model::num::{nearest_f32, saturating_u8, size_u32};
use std::collections::HashSet;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::{
    COLORREF, ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_NO_ASSOCIATION, ERROR_PATH_NOT_FOUND,
    GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, POINT, SIZE,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, HBITMAP, HGDIOBJ,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, IDataObject, IPersistFile, STGM_READ,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_HDROP, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, IDropSource};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, DROPFILES, DSH_ALLOWDROPDESCRIPTIONTEXT, DragQueryFileW, FILEOPERATION_FLAGS, FOF_ALLOWUNDO,
    FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_RENAMEONCOLLISION, FOF_WANTNUKEWARNING, FOFX_RECYCLEONDELETE,
    FileOperation, HDROP, IDragSourceHelper2, IFileOperation, IFileOperationProgressSink,
    IFileOperationProgressSink_Impl, ILCreateFromPathW, ILFree, IShellItem, IShellItemImageFactory, IShellLinkW,
    OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OAIF_REGISTER_EXT, OPENASINFO, SEE_MASK_FLAG_NO_UI, SEE_MASK_INVOKEIDLIST,
    SEE_MASK_NOASYNC, SHARD_PATHW, SHAddToRecentDocs, SHCreateItemFromParsingName, SHCreateShellItemArrayFromIDLists,
    SHDRAGIMAGE, SHDoDragDrop, SHELLEXECUTEINFOW, SHOP_FILEPATH, SHObjectProperties, SHOpenWithDialog, SIGDN,
    SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIIGBF_ICONONLY, SIIGBF_INCACHEONLY, ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetSystemMetrics, GetWindowThreadProcessId, IsWindowVisible, SM_SWAPBUTTON, SW_SHOWNORMAL,
    SetForegroundWindow,
};
use windows::core::{BOOL, ComObject, GUID, HRESULT, HSTRING, Interface, PCWSTR, Ref, w};

/// HRESULT for "cancelled" from the copy engine's progress dialog.
const COPYENGINE_E_USER_CANCELLED: i32 = 0x8027_0000_u32.cast_signed();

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
    std::thread::spawn(move || {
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

fn hwnd(owner: isize) -> HWND {
    HWND(owner as *mut _)
}

/// Runs `f` on a fresh single-threaded COM apartment, which the shell's dialogs need.
///
/// # Errors
///
/// When COM can't be initialized on the thread, or `f` panics.
pub fn in_sta<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Error> {
    // SAFETY: COM is initialized on this new thread and, once that has succeeded, uninitialized on it after `f`,
    // which is all else the thread does.
    std::thread::spawn(move || unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).ok()?;
        let result = f();
        CoUninitialize();
        Ok(result)
    })
    .join()
    .map_err(|_| Error::Panicked)?
}

/// The shell item for `path`.
///
/// # Safety
/// Must be called on a thread where COM is initialized.
///
/// # Errors
///
/// `Error::Item` when Windows can't make an item of `path` (it isn't there, say).
unsafe fn item(path: &str) -> Result<IShellItem, Error> {
    // SAFETY: the path is a NUL-terminated HSTRING that lives through the call.
    unsafe {
        SHCreateItemFromParsingName(&HSTRING::from(path), None::<&IBindCtx>).map_err(|e| Error::Item {
            path: path.into(),
            error: e.into(),
        })
    }
}

fn parent_is(path: &str, dir: &str) -> bool {
    Path::new(path).parent().is_some_and(|p| {
        p.to_string_lossy()
            .trim_end_matches('\\')
            .eq_ignore_ascii_case(dir.trim_end_matches('\\'))
    })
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
    let leaving: Vec<&str> = match &op {
        FileOp::Move { sources, .. } => sources.iter().map(String::as_str).collect(),
        FileOp::MoveBack { items } => items.iter().map(|back| back.path.as_str()).collect(),
        _ => Vec::new(),
    };
    let own: Vec<(String, glint_model::marks::Marks)> = leaving
        .into_iter()
        .filter(|path| Path::new(path).is_dir())
        .map(|path| (path.to_string(), crate::marks::carry::taken(path)))
        .filter(|(_, marks)| !marks.is_empty())
        .collect();
    // The folders inside a moved folder lose theirs the same way, but only when the move leaves the volume (on one
    // it is a rename and costs nothing here): read now, for afterwards the source is gone.
    let going: Vec<(&str, &str)> = match &op {
        FileOp::Move { sources, dest } => sources.iter().map(|s| (s.as_str(), dest.as_str())).collect(),
        FileOp::MoveBack { items } => items
            .iter()
            .map(|back| (back.path.as_str(), back.folder.as_str()))
            .collect(),
        _ => Vec::new(),
    };
    let inside = super::inner::read_before_move(&going, &super::inner::same_volume, &crate::marks::carry::taken);
    // SAFETY: `perform`'s contract: this is `in_sta`'s thread, a single-threaded apartment, and `owner` is the
    // caller's window or zero.
    let performed = in_sta(move || unsafe { perform(owner, op) })??;
    if let Some(moved) = moved {
        let pairs: Vec<(String, String)> = performed
            .items
            .iter()
            .filter_map(|done| Some((done.from.clone(), done.to.clone()?)))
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
            let roots: Vec<&Path> = pairs.iter().map(|(from, _)| Path::new(from)).collect();
            super::inner::read_inside(&roots, &crate::marks::carry::taken)
        };
        super::inner::give_inside(
            &pairs,
            &inside,
            &crate::marks::carry::taken,
            &crate::marks::carry::given,
        );
    }
    Ok(performed)
}

/// Hears from the copy engine what became of each item: where the copy, the moved or renamed
/// item or the Recycle Bin entry ended up (after "Keep both" or a "- Copy" name, too).
#[expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]
mod track {
    use super::Done;
    use std::sync::Mutex;
    use windows::Win32::UI::Shell::IFileOperationProgressSink;
    use windows::core::implement;

    #[implement(IFileOperationProgressSink)]
    #[derive(Default)]
    pub(super) struct Track {
        pub(super) done: Mutex<Vec<Done>>,
    }
}
use track::{Track, Track_Impl};

impl Track {
    fn note(&self, item: &Ref<IShellItem>, hr: HRESULT, created: &Ref<IShellItem>, name: SIGDN) {
        if hr.is_err() {
            return;
        }
        if let Some(from) = item.as_ref().and_then(|i| display(i, SIGDN_FILESYSPATH)) {
            self.done.lock().unwrap_or_else(PoisonError::into_inner).push(Done {
                from,
                to: created.as_ref().and_then(|i| display(i, name)),
            });
        }
    }
}

impl IFileOperationProgressSink_Impl for Track_Impl {
    fn StartOperations(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn FinishOperations(&self, _: HRESULT) -> windows::core::Result<()> {
        Ok(())
    }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostRenameItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: &PCWSTR,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.note(&item, hr, &created, SIGDN_FILESYSPATH);
        Ok(())
    }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostMoveItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.note(&item, hr, &created, SIGDN_FILESYSPATH);
        Ok(())
    }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostCopyItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        self.note(&item, hr, &created, SIGDN_FILESYSPATH);
        Ok(())
    }
    fn PreDeleteItem(&self, _: u32, _: Ref<IShellItem>) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostDeleteItem(
        &self,
        _: u32,
        item: Ref<IShellItem>,
        hr: HRESULT,
        created: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        // A recycled item lives on in the Recycle Bin, which only its shell name reaches.
        self.note(&item, hr, &created, SIGDN_DESKTOPABSOLUTEPARSING);
        Ok(())
    }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<IShellItem>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn UpdateProgress(&self, _: u32, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResetTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn PauseTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
    fn ResumeTimer(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

fn display(item: &IShellItem, name: SIGDN) -> Option<String> {
    // SAFETY: `item` is a live interface; the name it returns is a NUL-terminated string Windows allocated, copied
    // and then freed once with `CoTaskMemFree`.
    unsafe {
        let text = item.GetDisplayName(name).ok()?;
        let owned = text.to_string().ok();
        CoTaskMemFree(Some(text.0 as *const _));
        owned
    }
}

/// A recycled item is `$R…` in the Recycle Bin's folder, with its original path and deletion time
/// in `$I…` next to it: once the `$R` file is back, that record goes too, as Restore does.
fn forget_recycled(recycled: &str) {
    let path = Path::new(recycled);
    let in_bin = recycled.to_ascii_lowercase().contains("\\$recycle.bin\\");
    if let (true, Some(name)) = (
        in_bin,
        path.file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("$R")),
    ) {
        let _ = std::fs::remove_file(path.with_file_name(format!("$I{name}")));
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
                    if restoring && !Path::new(&back.folder).exists() {
                        std::fs::create_dir_all(&back.folder).map_err(|error| Error::Folder {
                            path: back.folder.clone(),
                            error,
                        })?;
                    }
                    fo.MoveItem(
                        &item(&back.path)?,
                        &item(&back.folder)?,
                        &HSTRING::from(back.name.as_str()),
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
                        &HSTRING::from(each.name.as_str()),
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
                let sources: Vec<String> = sources.into_iter().filter(|s| !parent_is(s, &dest)).collect();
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
        let cookie = fo.Advise(&track.to_interface::<IFileOperationProgressSink>())?;
        // The items asked for: the engine reports what's inside folders too.
        let asked: Vec<String> = match &op {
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
        let key = |p: &str| p.trim_end_matches('\\').to_ascii_lowercase();
        let wanted: std::collections::HashSet<String> = asked.iter().map(|a| key(a)).collect();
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

/// Opens the clipboard, once: this runs on the UI thread, which never sleeps. While another app holds it the
/// caller tries again a moment later, off the UI thread (`on_main_clipboard`).
///
/// # Safety
/// `owner` must be zero or a window handle. When this succeeds the clipboard is open, and the caller has to close
/// it (`CloseClipboard`).
///
/// # Errors
///
/// `Error::ClipboardBusy` when another app holds the clipboard.
unsafe fn open_clipboard(owner: isize) -> Result<(), Error> {
    // SAFETY: `owner` is zero or a live window, as OpenClipboard asks.
    unsafe { OpenClipboard(Some(hwnd(owner))).map_err(|_| Error::ClipboardBusy) }
}

/// Hands a copy of `bytes` to the clipboard, which owns the memory once `SetClipboardData` succeeds.
///
/// # Safety
/// The clipboard must be open, by this thread (`open_clipboard`).
///
/// # Errors
///
/// `Error::OutOfMemory` when the block can't be made, or the error from the clipboard taking it.
unsafe fn put(format: u32, bytes: &[u8]) -> Result<(), Error> {
    // SAFETY: the clipboard is open, which is the caller's part; the block is allocated here with room for
    // `bytes`, locked while it is filled, and freed here unless the clipboard takes it.
    unsafe {
        let handle = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let ptr = GlobalLock(handle).cast::<u8>();
        if ptr.is_null() {
            let _ = GlobalFree(Some(handle));
            return Err(Error::OutOfMemory);
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(handle);
        if let Err(e) = SetClipboardData(format, Some(HANDLE(handle.0))) {
            let _ = GlobalFree(Some(handle));
            return Err(e.into());
        }
        Ok(())
    }
}

/// Puts the files `paths` on the clipboard, as cut when `cut` is set, the way Explorer does.
///
/// # Errors
///
/// When the clipboard is busy or can't be written, or memory runs out.
pub fn set_clipboard_files(owner: isize, paths: &[PathBuf], cut: bool) -> Result<(), Error> {
    // CF_HDROP is a DROPFILES header followed by double-NUL-terminated UTF-16 paths.
    let header = DROPFILES {
        pFiles: size_u32::<DROPFILES>(),
        pt: POINT::default(),
        fNC: false.into(),
        fWide: true.into(),
    };
    let mut data =
        // SAFETY: `header` is a live `DROPFILES`: five 32-bit fields with no padding between them, read as its own
        // bytes.
        unsafe { std::slice::from_raw_parts((&raw const header).cast::<u8>(), size_of::<DROPFILES>()) }
            .to_vec();
    for path in paths {
        for unit in path.as_os_str().encode_wide().chain(Some(0)) {
            data.extend(unit.to_le_bytes());
        }
    }
    data.extend([0, 0]);
    // Explorer reads "Preferred DropEffect" to tell cut (move) from copy.
    let effect = if cut {
        DROPEFFECT_MOVE.0
    } else {
        DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0
    };
    // SAFETY: the format's name is a NUL-terminated literal; the clipboard is opened before `put` is called (a
    // failure to open returns first) and closed after, whatever `put` answers.
    unsafe {
        let drop_effect = RegisterClipboardFormatW(w!("Preferred DropEffect"));
        open_clipboard(owner)?;
        let result = EmptyClipboard()
            .map_err(Error::from)
            .and_then(|()| put(u32::from(CF_HDROP.0), &data))
            .and_then(|()| put(drop_effect, &effect.to_le_bytes()));
        let _ = CloseClipboard();
        result
    }
}

/// The files on the clipboard, and whether they were cut; None when it holds none.
///
/// # Errors
///
/// When the clipboard is busy or can't be read.
pub fn clipboard_files(owner: isize) -> Result<Option<ClipboardFiles>, Error> {
    // SAFETY: the clipboard is opened before `read_clipboard_files` is called (a failure to open returns first) and
    // closed after it.
    unsafe {
        if IsClipboardFormatAvailable(u32::from(CF_HDROP.0)).is_err() {
            return Ok(None);
        }
        open_clipboard(owner)?;
        let result = read_clipboard_files();
        let _ = CloseClipboard();
        result.map(Some)
    }
}

const CF_UNICODETEXT: u32 = 13;
const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;

/// The clipboard's text (it's open), up to its NUL and never past its memory block, whatever it holds.
///
/// # Safety
/// The clipboard must be open, by this thread, until this returns.
unsafe fn unicode_text() -> Option<String> {
    // SAFETY: the clipboard is open, which is the caller's part, so the handle stays valid; the block is read up
    // to its own size and unlocked again.
    unsafe {
        let handle = GetClipboardData(CF_UNICODETEXT).ok().filter(|h| !h.is_invalid())?;
        let global = HGLOBAL(handle.0);
        let ptr = GlobalLock(global) as *const u16;
        let units = if ptr.is_null() {
            &[][..]
        } else {
            std::slice::from_raw_parts(ptr, GlobalSize(global) / 2)
        };
        let text = String::from_utf16_lossy(&units[..units.iter().position(|&u| u == 0).unwrap_or(units.len())]);
        let _ = GlobalUnlock(global);
        Some(text)
    }
}

/// All of a clipboard format's memory block (the clipboard is open).
///
/// # Safety
/// The clipboard must be open, by this thread, until this returns.
unsafe fn global_bytes(format: u32) -> Option<Vec<u8>> {
    // SAFETY: the clipboard is open, which is the caller's part, so the handle stays valid; the block is read up
    // to its own size and unlocked again.
    unsafe {
        let handle = GetClipboardData(format).ok().filter(|h| !h.is_invalid())?;
        let global = HGLOBAL(handle.0);
        let ptr = GlobalLock(global) as *const u8;
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr, GlobalSize(global)).to_vec();
        let _ = GlobalUnlock(global);
        Some(bytes)
    }
}

/// What's on the clipboard to paste as a file when it holds no files: a "PNG" first (what browsers
/// and the Snipping Tool add to a picture), then text (Excel's cells come with a picture of
/// themselves), then a bitmap (a screenshot).
///
/// # Errors
///
/// When the clipboard is busy or can't be read.
pub fn clipboard_content(owner: isize) -> Result<Option<Clip>, Error> {
    // SAFETY: the format's name is a NUL-terminated literal; the clipboard is opened before `read_clip` is called
    // (a failure to open returns first) and closed after it.
    unsafe {
        let png = RegisterClipboardFormatW(w!("PNG"));
        let has = |format: u32| IsClipboardFormatAvailable(format).is_ok();
        if has(u32::from(CF_HDROP.0)) || ![png, CF_UNICODETEXT, CF_DIBV5, CF_DIB].into_iter().any(has) {
            return Ok(None);
        }
        open_clipboard(owner)?;
        let clip = read_clip(png);
        let _ = CloseClipboard();
        Ok(clip)
    }
}

/// What the clipboard holds that can be pasted as a file: a PNG, text, or a bitmap.
///
/// # Safety
/// The clipboard must be open, by this thread, until this returns.
unsafe fn read_clip(png: u32) -> Option<Clip> {
    // SAFETY: the clipboard is open, which is the caller's part; that is all the format checks and `global_bytes`
    // need.
    unsafe {
        let has = |format: u32| IsClipboardFormatAvailable(format).is_ok();
        if has(png) {
            // Its memory block can be bigger than the PNG: up to the end of its last chunk.
            if let Some(mut bytes) = global_bytes(png).filter(|b| b.starts_with(b"\x89PNG\r\n\x1a\n")) {
                if let Some(end) = bytes.windows(4).rposition(|w| w == b"IEND") {
                    bytes.truncate((end + 8).min(bytes.len()));
                }
                return Some(Clip::Png(bytes));
            }
        }
        if has(CF_UNICODETEXT)
            && let Some(text) = unicode_text().filter(|t| !t.trim().is_empty())
        {
            return Some(Clip::Text(text));
        }
        [CF_DIBV5, CF_DIB]
            .into_iter()
            .filter(|&f| has(f))
            .find_map(|f| global_bytes(f))
            .map(Clip::Bitmap)
    }
}

/// The files on the clipboard, and whether they were cut.
///
/// # Safety
/// The clipboard must be open, by this thread, until this returns.
///
/// # Errors
///
/// When the clipboard's file list can't be read.
unsafe fn read_clipboard_files() -> Result<ClipboardFiles, Error> {
    // SAFETY: the clipboard is open, which is the caller's part; each buffer is as long as DragQueryFileW said the
    // path is, plus its NUL.
    unsafe {
        let drop = HDROP(GetClipboardData(u32::from(CF_HDROP.0))?.0);
        let count = DragQueryFileW(drop, u32::MAX, None);
        let mut paths = Vec::with_capacity(count as usize);
        for i in 0..count {
            let mut buf = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
            let len = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
            paths.push(String::from_utf16_lossy(&buf[..len]));
        }
        let effect = match GetClipboardData(RegisterClipboardFormatW(w!("Preferred DropEffect"))) {
            Ok(handle) if !handle.is_invalid() => {
                let global = HGLOBAL(handle.0);
                let ptr = GlobalLock(global) as *const u32;
                // A block too short for the number it should hold says nothing.
                let effect = if ptr.is_null() || GlobalSize(global) < size_of::<u32>() {
                    0
                } else {
                    ptr.read_unaligned()
                };
                let _ = GlobalUnlock(global);
                effect
            }
            _ => DROPEFFECT_COPY.0,
        };
        Ok(ClipboardFiles {
            paths,
            cut: effect & DROPEFFECT_MOVE.0 != 0 && effect & DROPEFFECT_COPY.0 == 0,
        })
    }
}

/// Empties the clipboard.
///
/// # Errors
///
/// When the clipboard is busy or can't be emptied.
pub fn clear_clipboard(owner: isize) -> Result<(), Error> {
    // SAFETY: the clipboard is opened before it is emptied (a failure to open returns first) and closed after.
    unsafe {
        open_clipboard(owner)?;
        let result = EmptyClipboard();
        let _ = CloseClipboard();
        Ok(result?)
    }
}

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
pub fn open_item(owner: isize, path: PathBuf) -> Result<Option<String>, Error> {
    // SAFETY: this is `in_sta`'s thread, a single-threaded apartment, as `shortcut_folder`, the shell's verbs and
    // `pick_app` need. `info` has its size set and points to `file`, a NUL-terminated `HSTRING` that outlives both
    // calls it is given to.
    in_sta(move || unsafe {
        if path.to_string_lossy().to_ascii_lowercase().ends_with(".lnk")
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
unsafe fn shortcut_folder(path: &Path) -> Option<String> {
    // SAFETY: COM calls on this thread's apartment, on a link made here; `target` is a local buffer and GetPath is
    // given its length.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>()
            .ok()?
            .Load(&HSTRING::from(path.as_os_str()), STGM_READ)
            .ok()?;
        let mut target = vec![0u16; 32_768];
        link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
        let target = String::from_utf16_lossy(&target[..target.iter().position(|&c| c == 0)?]);
        (!target.is_empty() && crate::fsx::stat(Path::new(&target)).is_some_and(|e| e.dir)).then_some(target)
    }
}

/// Runs on the UI thread (OLE is initialized there and the drag loop needs it).
///
/// # Errors
///
/// When the shell items or the drag data can't be made, or the drag fails.
pub fn start_drag(owner: isize, paths: &[PathBuf], copy_only: bool) -> Result<String, Error> {
    // SAFETY: this is the UI thread, where OLE is initialized, as `attach_drag_image` and the drag loop need. Each
    // ID list comes from `ILCreateFromPathW` and is freed once below, after the data object made from them (which
    // keeps its own copies) is done with; none that is null is used.
    unsafe {
        // The drag drops wherever the pointer is once the button is up, so if it was released while
        // this request was on its way, don't start: that would drop at once, under the pointer.
        let primary = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        if GetAsyncKeyState(i32::from(primary.0)) >= 0 {
            return Ok("released".into());
        }
        let pidls: Vec<*mut ITEMIDLIST> = paths
            .iter()
            .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str())))
            .collect();
        let dragged = (|| {
            if pidls.iter().any(|p| p.is_null()) {
                return Err(Error::ItemsNotFound);
            }
            let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|&p| p.cast_const()).collect();
            // The shell's data object carries every format Explorer offers (file list, shell IDs…).
            let data: IDataObject = SHCreateShellItemArrayFromIDLists(&list)
                .and_then(|items| items.BindToHandler(None::<&IBindCtx>, &BHID_DataObject))?;
            attach_drag_image(&data, paths);
            let allowed = if copy_only {
                DROPEFFECT_COPY
            } else {
                DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK
            };
            let effect = SHDoDragDrop(Some(hwnd(owner)), &data, None::<&IDropSource>, allowed)?;
            Ok(if effect.0 & DROPEFFECT_MOVE.0 != 0 {
                "move"
            } else if effect.0 & DROPEFFECT_COPY.0 != 0 {
                "copy"
            } else if effect.0 & DROPEFFECT_LINK.0 != 0 {
                "link"
            } else {
                "none"
            }
            .to_string())
        })();
        for pidl in pidls.into_iter().filter(|p| !p.is_null()) {
            ILFree(Some(pidl.cast_const()));
        }
        dragged
    }
}

/// Attaches a Windows 11-style translucent drag preview card (the first item's cached thumbnail
/// or icon, a stacked card behind it when dragging several items, and a count badge) plus
/// `DSH_ALLOWDROPDESCRIPTIONTEXT` so targets show "Move to Desktop", "Copy to Documents", etc.
///
/// # Safety
/// Must be called on the thread `data` was made on, with COM initialized there.
unsafe fn attach_drag_image(data: &IDataObject, paths: &[PathBuf]) {
    // SAFETY: COM calls on a live data object and a helper made here; the bitmap is the helper's once it takes it,
    // and deleted here when it doesn't.
    unsafe {
        const CLSID_DRAG_DROP_HELPER: GUID = GUID::from_u128(0x4657278a_411b_11d2_839a_00c04fd918d0);
        let Some(first) = paths.first() else { return };
        let Ok(helper) = CoCreateInstance::<_, IDragSourceHelper2>(&CLSID_DRAG_DROP_HELPER, None, CLSCTX_INPROC_SERVER)
        else {
            return;
        };
        let _ = helper.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32);
        if let Some(drag_img) = make_drag_bitmap(first, paths.len())
            && helper.InitializeFromBitmap(&raw const drag_img, data).is_err()
        {
            let _ = DeleteObject(HGDIOBJ(drag_img.hbmpDragImage.0));
        }
    }
}

/// Reads an HBITMAP's top-down 32-bit BGRA pixels (up to 64×64) for the drag card.
///
/// # Safety
/// `bitmap` must be a bitmap that stays valid for the call.
unsafe fn bitmap_bgra(bitmap: HBITMAP) -> Option<(usize, usize, Vec<u8>)> {
    // SAFETY: `bitmap` is a live bitmap of the caller's; `bgra` has room for the `w` by `h` 32-bit pixels `info`
    // asks GetDIBits for.
    unsafe {
        let mut bm = BITMAP::default();
        if GetObjectW(
            HGDIOBJ(bitmap.0),
            size_u32::<BITMAP>().cast_signed(),
            Some((&raw mut bm).cast()),
        ) == 0
        {
            return None;
        }
        let (width, height) = (bm.bmWidth.unsigned_abs(), bm.bmHeight.unsigned_abs());
        if width == 0 || height == 0 || width > 256 || height > 256 {
            return None;
        }
        let (w, h) = (width as usize, height as usize);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_u32::<BITMAPINFOHEADER>(),
                biWidth: width.cast_signed(),
                biHeight: -height.cast_signed(),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; w * h * 4];
        let dc = CreateCompatibleDC(None);
        let got = GetDIBits(
            dc,
            bitmap,
            0,
            height,
            Some(bgra.as_mut_ptr().cast()),
            &raw mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteDC(dc);
        if got == 0 {
            return None;
        }
        // Opaque thumbnails (like JPEGs) come with alpha 0 everywhere: premultiply / make opaque.
        if bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
            for p in bgra.as_chunks_mut::<4>().0 {
                p[3] = 255;
            }
        } else if bgra
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[0] > p[3] || p[1] > p[3] || p[2] > p[3])
        {
            for p in bgra.as_chunks_mut::<4>().0 {
                let a = u32::from(p[3]);
                p[0] = ((u32::from(p[0]) * a + 127) / 255).to_le_bytes()[0];
                p[1] = ((u32::from(p[1]) * a + 127) / 255).to_le_bytes()[0];
                p[2] = ((u32::from(p[2]) * a + 127) / 255).to_le_bytes()[0];
            }
        }
        Some((w, h, bgra))
    }
}

/// Builds a 96×96 premultiplied ARGB DIB section for `SHDRAGIMAGE`. Uses `SIIGBF_INCACHEONLY`
/// first and falls back to `SIIGBF_ICONONLY` so it never blocks the UI thread.
///
/// # Safety
/// Must be called on a thread where COM is initialized. The bitmap in what it returns is the caller's, to hand to a
/// drag helper or to delete.
unsafe fn make_drag_bitmap(first: &Path, count: usize) -> Option<SHDRAGIMAGE> {
    const SIDE: i32 = 96;
    // SAFETY: shell and GDI calls on objects made here, each handed its own live locals.
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(first.as_os_str()), None::<&IBindCtx>).ok()?;
        let ask = SIZE { cx: 56, cy: 56 };
        let hbmp = factory
            .GetImage(ask, SIIGBF_INCACHEONLY)
            .or_else(|_| factory.GetImage(ask, SIIGBF_ICONONLY))
            .ok()?;
        let extracted = bitmap_bgra(hbmp);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        let (iw, ih, icon) = extracted?;

        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_u32::<BITMAPINFOHEADER>(),
                biWidth: SIDE,
                biHeight: -SIDE,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let dc = CreateCompatibleDC(None);
        let dib = CreateDIBSection(Some(dc), &raw const info, DIB_RGB_COLORS, &raw mut bits, None, 0).ok();
        let _ = DeleteDC(dc);
        let dib = dib?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(dib.0));
            return None;
        }
        let side = SIDE.cast_unsigned() as usize;
        let canvas = std::slice::from_raw_parts_mut(bits.cast::<u8>(), side * side * 4);
        draw_drag_card(canvas, side, &icon, iw, ih, count);

        Some(SHDRAGIMAGE {
            sizeDragImage: SIZE { cx: SIDE, cy: SIDE },
            ptOffset: POINT { x: 44, y: 52 },
            hbmpDragImage: dib,
            crColorKey: COLORREF(0xFF00_FF00),
        })
    }
}

/// A straight (blue, green, red, alpha) colour.
type Bgra = (u8, u8, u8, u8);

/// Over-blends `color` onto the pixel at (`x`, `y`) of a `side` wide premultiplied BGRA buffer; a
/// pixel outside it, or one with no alpha, is left alone.
fn blend(canvas: &mut [u8], side: usize, x: usize, y: usize, color: Bgra) {
    let (blue, green, red, alpha) = color;
    if x >= side || y >= side || alpha == 0 {
        return;
    }
    let idx = (y * side + x) * 4;
    let inv = 255 - u32::from(alpha);
    // Source is straight (blue, green, red, alpha); convert to premultiplied and over-blend.
    let sb = (u32::from(blue) * u32::from(alpha) + 127) / 255;
    let sg = (u32::from(green) * u32::from(alpha) + 127) / 255;
    let sr = (u32::from(red) * u32::from(alpha) + 127) / 255;
    canvas[idx] = (sb + (u32::from(canvas[idx]) * inv + 127) / 255).min(255) as u8;
    canvas[idx + 1] = (sg + (u32::from(canvas[idx + 1]) * inv + 127) / 255).min(255) as u8;
    canvas[idx + 2] = (sr + (u32::from(canvas[idx + 2]) * inv + 127) / 255).min(255) as u8;
    canvas[idx + 3] = (u32::from(alpha) + (u32::from(canvas[idx + 3]) * inv + 127) / 255).min(255) as u8;
}

/// Draws the rounded rectangle `(x0, y0, width, height)` with corner radius `rad`, `fill` inside and `border`
/// at its edge, anti-aliased.
fn rounded_rect(
    canvas: &mut [u8],
    side: usize,
    (x0, y0, width, height): (usize, usize, usize, usize),
    rad: f32,
    fill: Bgra,
    border: Bgra,
) {
    for y in y0..y0 + height {
        for x in x0..x0 + width {
            let lx = nearest_f32(x - x0) + 0.5;
            let ly = nearest_f32(y - y0) + 0.5;
            let dx = (lx - rad).max(0.0).max(lx - (nearest_f32(width) - rad));
            let dy = (ly - rad).max(0.0).max(ly - (nearest_f32(height) - rad));
            let dist = (dx * dx + dy * dy).sqrt() - rad;
            if dist <= 0.5 {
                let edge_cov = (0.5 - dist).clamp(0.0, 1.0);
                let inner = (dist + 1.0).clamp(0.0, 1.0);
                let blue = saturating_u8(f32::from(fill.0) * (1.0 - inner) + f32::from(border.0) * inner);
                let green = saturating_u8(f32::from(fill.1) * (1.0 - inner) + f32::from(border.1) * inner);
                let red = saturating_u8(f32::from(fill.2) * (1.0 - inner) + f32::from(border.2) * inner);
                let alpha = saturating_u8((f32::from(fill.3) * (1.0 - inner) + f32::from(border.3) * inner) * edge_cov);
                blend(canvas, side, x, y, (blue, green, red, alpha));
            }
        }
    }
}

/// Draws the `iw` × `ih` straight BGRA `icon`, centered inside the main card (10..78, 14..82).
fn draw_card_icon(canvas: &mut [u8], side: usize, icon: &[u8], iw: usize, ih: usize) {
    let ox = 10 + (68usize.saturating_sub(iw)) / 2;
    let oy = 14 + (68usize.saturating_sub(ih)) / 2;
    for y in 0..ih.min(68) {
        for x in 0..iw.min(68) {
            let s = (y * iw + x) * 4;
            let sa = u32::from(icon[s + 3]);
            if sa == 0 {
                continue;
            }
            let dx = ox + x;
            let dy = oy + y;
            if dx >= side || dy >= side {
                continue;
            }
            let d = (dy * side + dx) * 4;
            // Slightly translucent (92% opacity) so the drag ghost feels weightless.
            let sa = (sa * 235 + 127) / 255;
            let sb = (u32::from(icon[s]) * 235 + 127) / 255;
            let sg = (u32::from(icon[s + 1]) * 235 + 127) / 255;
            let sr = (u32::from(icon[s + 2]) * 235 + 127) / 255;
            let inv = 255 - sa;
            canvas[d] = (sb + (u32::from(canvas[d]) * inv + 127) / 255).min(255) as u8;
            canvas[d + 1] = (sg + (u32::from(canvas[d + 1]) * inv + 127) / 255).min(255) as u8;
            canvas[d + 2] = (sr + (u32::from(canvas[d + 2]) * inv + 127) / 255).min(255) as u8;
            canvas[d + 3] = (sa + (u32::from(canvas[d + 3]) * inv + 127) / 255).min(255) as u8;
        }
    }
}

/// Draws the pill with the number of items (99+ past 99) in the bottom-right corner of the card.
fn draw_count_pill(canvas: &mut [u8], side: usize, count: usize) {
    let label = if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    };
    let chars: Vec<char> = label.chars().collect();
    let text_w = chars.len() * 6 - 1;
    let pill_w = (text_w + 10).max(20);
    let pill_h = 17;
    let px = (78 + 8usize).saturating_sub(pill_w);
    let py = 82 - pill_h + 6;
    // Glint pink accent (#db2777 -> BGR: 119, 39, 219).
    rounded_rect(
        canvas,
        side,
        (px, py, pill_w, pill_h),
        8.5,
        (119, 39, 219, 248),
        (255, 255, 255, 220),
    );
    let tx = px + (pill_w - text_w) / 2;
    let ty = py + (pill_h - 7) / 2;
    for (i, ch) in chars.into_iter().enumerate() {
        let glyph = digit_glyph(ch);
        for (row, &bits) in glyph.iter().enumerate() {
            for col in 0..5 {
                if (bits >> (4 - col)) & 1 != 0 {
                    blend(canvas, side, tx + i * 6 + col, ty + row, (255, 255, 255, 255));
                }
            }
        }
    }
}

/// Draws the translucent rounded drag card, optional stacked back-card, centered icon/thumbnail,
/// and multi-item count pill into a `side × side` premultiplied BGRA buffer.
pub(super) fn draw_drag_card(canvas: &mut [u8], side: usize, icon: &[u8], iw: usize, ih: usize, count: usize) {
    // Back stacked card when dragging multiple items.
    if count > 1 {
        rounded_rect(
            canvas,
            side,
            (18, 8, 68, 68),
            10.0,
            (42, 42, 46, 175),
            (120, 120, 130, 195),
        );
    }
    // Main translucent card.
    rounded_rect(
        canvas,
        side,
        (10, 14, 68, 68),
        10.0,
        (32, 32, 36, 215),
        (110, 110, 120, 225),
    );
    draw_card_icon(canvas, side, icon, iw, ih);
    // Count pill badge in the bottom-right corner when dragging multiple items.
    if count > 1 {
        draw_count_pill(canvas, side, count);
    }
}

fn digit_glyph(ch: char) -> [u8; 7] {
    match ch {
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111],
        '3' => [0b01110, 0b10001, 0b00001, 0b00110, 0b00001, 0b10001, 0b01110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        '+' => [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000],
        _ => [0; 7],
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

/// Runs one of the shell's own verbs on `paths` (in one folder) as their right-click menu does:
/// Share and Eject aren't in the registry, so `ShellExecute` can't find them. With `wait`, it returns
/// once the verb has done its work.
///
/// # Safety
/// Must be called on a thread where COM is initialized, in a single-threaded apartment when the verb shows a
/// window; `owner` must be zero or a window handle.
///
/// # Errors
///
/// When the items or the verb can't be found, or the verb fails.
unsafe fn context_verb(owner: isize, paths: &[PathBuf], verb: &std::ffi::CStr, wait: bool) -> Result<(), Error> {
    // SAFETY: COM calls on this thread's apartment; the ID lists made here are freed before this returns, and
    // `verb` is NUL-terminated.
    unsafe {
        use windows::Win32::UI::Shell::{BHID_SFUIObject, CMF_NORMAL, CMINVOKECOMMANDINFO, IContextMenu};
        use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu, DestroyMenu, SW_SHOWNORMAL};
        use windows::core::PCSTR;

        let pidls: Vec<*mut ITEMIDLIST> = paths
            .iter()
            .map(|p| ILCreateFromPathW(&HSTRING::from(p.as_os_str())))
            .collect();
        let result = (|| -> Result<(), Error> {
            if pidls.is_empty() || pidls.iter().any(|p| p.is_null()) {
                return Err(Error::ItemsNotFound);
            }
            let list: Vec<*const ITEMIDLIST> = pidls.iter().map(|&p| p.cast_const()).collect();
            let menu: IContextMenu = SHCreateShellItemArrayFromIDLists(&list)
                .and_then(|items| items.BindToHandler(None::<&IBindCtx>, &BHID_SFUIObject))?;
            let popup = CreatePopupMenu()?;
            let _ = menu.QueryContextMenu(popup, 0, 1, 0x7FFF, CMF_NORMAL);
            let info = CMINVOKECOMMANDINFO {
                cbSize: size_u32::<CMINVOKECOMMANDINFO>(),
                // CMIC_MASK_NOASYNC, the same bit as SEE_MASK_NOASYNC.
                fMask: if wait { SEE_MASK_NOASYNC } else { 0 },
                hwnd: HWND(owner as _),
                lpVerb: PCSTR(verb.as_ptr().cast()),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            let invoked = menu.InvokeCommand(&raw const info);
            let _ = DestroyMenu(popup);
            Ok(invoked?)
        })();
        for pidl in pidls {
            if !pidl.is_null() {
                ILFree(Some(pidl.cast_const()));
            }
        }
        result
    }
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

/// Ejects a drive as its right-click menu's Eject does: a USB drive is made safe to remove, a
/// disc image unmounted, a disc drive opened. Windows tells why it can't (a file on it is still
/// open) in a message of its own; this waits for the drive, or its disc, to go.
///
/// # Errors
///
/// When the drive can't be ejected: Windows says why (a file on it is open, say).
pub fn eject_drive(owner: isize, path: &Path) -> Result<(), Error> {
    use windows::Win32::Storage::FileSystem::{GetLogicalDrives, GetVolumeInformationW};

    let path = path.to_string_lossy();
    let letter = path
        .as_bytes()
        .first()
        .copied()
        .filter(|l| l.is_ascii_alphabetic() && path.as_bytes().get(1) == Some(&b':'));
    let letter = letter.ok_or(Error::NotADrive)?.to_ascii_uppercase();
    let root = format!("{}:\\", letter as char);
    let item = PathBuf::from(root.clone());
    // SAFETY: `context_verb`'s contract: this is `in_sta`'s thread, a single-threaded apartment, and `owner` is the
    // caller's window or zero.
    in_sta(move || unsafe { context_verb(owner, &[item], c"eject", true) })??;
    let bit = 1u32 << (letter - b'A');
    let wide = HSTRING::from(root.as_str());
    for _ in 0..50 {
        // SAFETY: the call takes nothing and returns a bit mask.
        let there = unsafe { GetLogicalDrives() } & bit != 0
            // SAFETY: `wide` is a NUL-terminated `HSTRING` that outlives the call, and nothing is asked back.
            && unsafe { GetVolumeInformationW(&wide, None, None, None, None, None) }.is_ok();
        if !there {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(Error::NotEjected)
}

/// Whether Windows' own Mount is what opening `path` (a disc or disk image) does, rather than
/// another app the user chose for it (7-Zip, a disc burner…).
pub fn mounts_by_default(path: &Path) -> bool {
    use windows::Win32::UI::Shell::{ASSOCF_NONE, ASSOCSTR_PROGID, AssocQueryStringW};
    use windows::core::PWSTR;

    let Some(ext) = path.extension() else {
        return false;
    };
    let ext = HSTRING::from(format!(".{}", ext.to_string_lossy()));
    let mut buf = [0u16; 128];
    let mut len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
    // SAFETY: `ext` is a NUL-terminated `HSTRING` that outlives the call; `buf` is 128 units long and `len` says
    // so.
    if unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            ASSOCSTR_PROGID,
            &ext,
            PCWSTR::null(),
            Some(PWSTR(buf.as_mut_ptr())),
            &raw mut len,
        )
    }
    .is_err()
    {
        return false;
    }
    let progid = String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1).min(buf.len())]);
    ["Windows.IsoFile", "Windows.VhdFile"]
        .iter()
        .any(|own| progid.eq_ignore_ascii_case(own))
}

/// Mounts a disc or disk image and returns its drive (`"F:\"`), if one shows up. A disc image is
/// attached read-only the way File Explorer's Mount does it (no administrator needed), without the
/// File Explorer window Mount opens; a VHD goes through Windows' own Mount, which asks for one.
///
/// # Errors
///
/// When the image can't be attached or Windows can't mount it.
pub fn mount_disk_image(owner: isize, path: &Path) -> Result<Option<String>, Error> {
    use windows::Win32::Storage::FileSystem::GetLogicalDrives;

    // SAFETY: the call takes nothing and returns a bit mask.
    let before = unsafe { GetLogicalDrives() };
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "iso" || ext == "img" {
        attach_disc_image(path)?;
    } else {
        let item = path.to_path_buf();
        // SAFETY: `context_verb`'s contract: this is `in_sta`'s thread, a single-threaded apartment, and `owner` is
        // the caller's window or zero.
        in_sta(move || unsafe { context_verb(owner, &[item], c"mount", true) })??;
    }
    for _ in 0..40 {
        // SAFETY: the call takes nothing and returns a bit mask.
        let added = unsafe { GetLogicalDrives() } & !before;
        if added != 0 && added.trailing_zeros() < 26 {
            return Ok(Some(format!(
                "{}:\\",
                char::from(b'A' + added.trailing_zeros().to_le_bytes()[0])
            )));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(None)
}

/// Attaches an ISO (or a CD .img) read-only, for good: it stays mounted until it's ejected.
///
/// # Errors
///
/// When the disk can't be opened or attached.
fn attach_disc_image(path: &Path) -> Result<(), Error> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::Vhd::{
        ATTACH_VIRTUAL_DISK_FLAG_PERMANENT_LIFETIME, ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY,
        ATTACH_VIRTUAL_DISK_PARAMETERS, ATTACH_VIRTUAL_DISK_VERSION_1, AttachVirtualDisk, OPEN_VIRTUAL_DISK_FLAG_NONE,
        OpenVirtualDisk, VIRTUAL_DISK_ACCESS_READ, VIRTUAL_STORAGE_TYPE, VIRTUAL_STORAGE_TYPE_DEVICE_ISO,
        VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
    };

    let storage = VIRTUAL_STORAGE_TYPE {
        DeviceId: VIRTUAL_STORAGE_TYPE_DEVICE_ISO,
        VendorId: VIRTUAL_STORAGE_TYPE_VENDOR_MICROSOFT,
    };
    let mut disk = HANDLE::default();
    // SAFETY: `storage` is a local, the path a NUL-terminated `HSTRING` that lives until the call returns, and
    // `disk` a local the call writes.
    unsafe {
        OpenVirtualDisk(
            &raw const storage,
            &HSTRING::from(path.as_os_str()),
            VIRTUAL_DISK_ACCESS_READ,
            OPEN_VIRTUAL_DISK_FLAG_NONE,
            None,
            &raw mut disk,
        )
    }
    .ok()?;
    let parameters = ATTACH_VIRTUAL_DISK_PARAMETERS {
        Version: ATTACH_VIRTUAL_DISK_VERSION_1,
        ..Default::default()
    };
    let flags = ATTACH_VIRTUAL_DISK_FLAG_READ_ONLY | ATTACH_VIRTUAL_DISK_FLAG_PERMANENT_LIFETIME;
    // SAFETY: `disk` was just opened by `OpenVirtualDisk`; `parameters` is a local with its version set, and no
    // security descriptor or `OVERLAPPED` is passed.
    let attached = unsafe { AttachVirtualDisk(disk, None, flags, 0, Some(&raw const parameters), None) }.ok();
    // SAFETY: `disk` was opened above and is closed once, here (the disk stays attached: it was asked to outlive
    // the handle).
    let _ = unsafe { CloseHandle(disk) };
    Ok(attached?)
}

/// Sets the cloud files `paths` to stay on this device ("keep"), to free their space ("free"), or to leave that to
/// Windows (anything else).
///
/// # Errors
///
/// `Error::CloudFileNotFound` for a path that isn't there, and `CloudPin` when its attributes can't be set.
pub fn set_cloud_pin(paths: &[PathBuf], state: &str) -> Result<(), Error> {
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW, INVALID_FILE_ATTRIBUTES, SetFileAttributesW,
    };

    const FILE_ATTRIBUTE_PINNED: u32 = 0x0008_0000;
    const FILE_ATTRIBUTE_UNPINNED: u32 = 0x0010_0000;
    let (set, clear) = match state {
        "keep" => (FILE_ATTRIBUTE_PINNED, FILE_ATTRIBUTE_UNPINNED),
        "free" => (FILE_ATTRIBUTE_UNPINNED, FILE_ATTRIBUTE_PINNED),
        _ => (0, FILE_ATTRIBUTE_PINNED | FILE_ATTRIBUTE_UNPINNED),
    };
    for path in paths {
        let wide = crate::fsx::wide(path);
        // SAFETY: `wide` is NUL-terminated (`fsx::wide`) and outlives both calls.
        unsafe {
            let cur = GetFileAttributesW(PCWSTR(wide.as_ptr()));
            if cur == INVALID_FILE_ATTRIBUTES {
                return Err(Error::CloudFileNotFound(path.to_string_lossy().into_owned()));
            }
            SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES((cur | set) & !clear)).map_err(
                |e| Error::CloudPin {
                    path: path.to_string_lossy().into_owned(),
                    error: e.into(),
                },
            )?;
        }
    }
    Ok(())
}

/// Sets `path` as the desktop wallpaper.
///
/// # Errors
///
/// When Windows doesn't take it.
pub fn set_desktop_wallpaper(path: &Path) -> Result<(), Error> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `wide` ends in a NUL and outlives the call, which only reads it for this action (the `*mut` is the
    // parameter's type).
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr() as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )?;
    }
    Ok(())
}

/// Turns a picture a quarter in place. A JPEG turns by its EXIF orientation, which Windows,
/// browsers and photo apps follow, so its pixels aren't encoded again (each time loses quality);
/// the others (PNG, BMP, TIFF) are lossless, and their pixels turn.
///
/// # Errors
///
/// When the picture can't be opened, decoded, turned or written back.
pub fn rotate_image(path: &Path, clockwise: bool) -> Result<(), Error> {
    use windows::Foundation::{PropertyType, PropertyValue};
    use windows::Graphics::Imaging::{
        BitmapDecoder, BitmapEncoder, BitmapPropertySet, BitmapRotation, BitmapTypedValue,
    };
    use windows::Storage::Streams::{DataReader, InMemoryRandomAccessStream};
    use windows::Storage::{FileAccessMode, StorageFile};
    use windows::Win32::System::Com::COINIT_MULTITHREADED;

    let bytes = std::thread::scope(|scope| {
        scope
            .spawn(|| -> Result<Vec<u8>, Error> {
                // SAFETY: the call takes no pointer of ours: it puts this thread, made for this work, in the
                // multithreaded apartment the calls below need.
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                }
                let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_os_str()))?.join()?;
                let in_stream = file.OpenAsync(FileAccessMode::Read)?.join()?;
                let decoder = BitmapDecoder::CreateAsync(&in_stream)?.join()?;
                let out_stream = InMemoryRandomAccessStream::new()?;
                let encoder = BitmapEncoder::CreateForTranscodingAsync(&out_stream, &decoder)?.join()?;
                if decoder.DecoderInformation()?.CodecId()? == BitmapDecoder::JpegDecoderId()? {
                    let next = turn(orientation(path), clockwise);
                    let turned = BitmapPropertySet::new()?;
                    turned.Insert(
                        &HSTRING::from("System.Photo.Orientation"),
                        &BitmapTypedValue::Create(&PropertyValue::CreateUInt16(next)?, PropertyType::UInt16)?,
                    )?;
                    encoder.BitmapProperties()?.SetPropertiesAsync(&turned)?.join()?;
                } else {
                    encoder.BitmapTransform()?.SetRotation(if clockwise {
                        BitmapRotation::Clockwise90Degrees
                    } else {
                        BitmapRotation::Clockwise270Degrees
                    })?;
                }
                encoder.FlushAsync()?.join()?;
                drop(in_stream);
                drop(file);
                let size = u32::try_from(out_stream.Size()?).map_err(|_| Error::OutOfMemory)?;
                let reader = DataReader::CreateDataReader(&out_stream.GetInputStreamAt(0)?)?;
                reader.LoadAsync(size)?.join()?;
                let mut buf = vec![0u8; size as usize];
                reader.ReadBytes(&mut buf)?;
                Ok(buf)
            })
            .join()
            .map_err(|_| Error::RotationPanicked)
    })??;
    Ok(crate::replace_contents(path, &bytes)?)
}

/// A photo's EXIF orientation, as Windows' property system reads it: 1 (as taken) when it has none.
fn orientation(path: &Path) -> u16 {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::UI::Shell::PropertiesSystem::{GPS_DEFAULT, IPropertyStore, SHGetPropertyStoreFromParsingName};
    const PKEY_PHOTO_ORIENTATION: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x14b81da1_0135_4d31_96d9_6cbfc9671a99),
        pid: 274,
    };
    // SAFETY: the path is a NUL-terminated `HSTRING` that lives until the call returns; this runs on
    // `rotate_image`'s thread, where COM is initialized (elsewhere the call fails).
    unsafe {
        SHGetPropertyStoreFromParsingName::<_, _, IPropertyStore>(
            &HSTRING::from(path.as_os_str()),
            None::<&IBindCtx>,
            GPS_DEFAULT,
        )
    }
    // SAFETY: `store` is the live interface just made, on this thread, and the key is a constant.
    .and_then(|store| unsafe { store.GetValue(&PKEY_PHOTO_ORIENTATION) })
    .and_then(|value| u16::try_from(&value))
    .unwrap_or(1)
}

/// An EXIF orientation (1–4 turned, 5–8 mirrored and turned) after another quarter turn.
pub(super) fn turn(orientation: u16, clockwise: bool) -> u16 {
    const CLOCKWISE: [u16; 8] = [6, 7, 8, 5, 2, 3, 4, 1];
    const BACK: [u16; 8] = [8, 5, 6, 7, 4, 1, 2, 3];
    let from = if (1..=8).contains(&orientation) { orientation } else { 1 };
    (if clockwise { CLOCKWISE } else { BACK })[from as usize - 1]
}
