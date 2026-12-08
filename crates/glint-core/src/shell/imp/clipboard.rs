//! Files put on the clipboard and read from it as Explorer does, and a picture or text on it to paste as a file.

use super::super::{Clip, ClipboardFiles, Error};
use super::hwnd;
use glint_model::num::size_u32;
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, POINT};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{CF_HDROP, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE};
use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP};
use windows::core::{Owned, w};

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
        let handle = Owned::new(GlobalAlloc(GMEM_MOVEABLE, bytes.len())?);
        let ptr = GlobalLock(*handle).cast::<u8>();
        if ptr.is_null() {
            return Err(Error::OutOfMemory);
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
        let _ = GlobalUnlock(*handle);
        if let Err(e) = SetClipboardData(format, Some(HANDLE(handle.0))) {
            return Err(e.into());
        }
        // The clipboard owns the block now.
        let _ = Owned::into_raw(handle);
        Ok(())
    }
}

/// The files `paths` as the clipboard carries them (`CF_HDROP`): a `DROPFILES` header followed by double-NUL-terminated
/// UTF-16 paths.
pub(in crate::shell) fn drop_files(paths: &[PathBuf]) -> Vec<u8> {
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
    data
}

/// The paths in a `CF_HDROP` block, with every unit of their names.
///
/// # Safety
/// `block` must be a live `CF_HDROP` block.
pub(in crate::shell) unsafe fn dropped(block: HDROP) -> Vec<PathBuf> {
    // SAFETY: the block is live, which is the caller's part; each buffer is as long as DragQueryFileW said the path
    // is, plus its NUL.
    unsafe {
        let count = DragQueryFileW(block, u32::MAX, None);
        (0..count)
            .map(|i| {
                let mut units = vec![0u16; DragQueryFileW(block, i, None) as usize + 1];
                let len = DragQueryFileW(block, i, Some(&mut units)) as usize;
                units.truncate(len);
                PathBuf::from(OsString::from_wide(&units))
            })
            .collect()
    }
}

/// Puts the files `paths` on the clipboard, as cut when `cut` is set, the way Explorer does.
///
/// # Errors
///
/// When the clipboard is busy or can't be written, or memory runs out.
pub fn set_clipboard_files(owner: isize, paths: &[PathBuf], cut: bool) -> Result<(), Error> {
    let data = drop_files(paths);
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
    // SAFETY: the clipboard is open, which is the caller's part, so the blocks it gives are live until it closes, and
    // the drop effect is read only from a block that holds one.
    unsafe {
        let paths = dropped(HDROP(GetClipboardData(u32::from(CF_HDROP.0))?.0));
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
