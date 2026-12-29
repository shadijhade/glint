//! Files put on the clipboard and read from it as Explorer does, and a picture or text on it to paste as a file.

use super::super::{Clip, ClipboardFiles, ClipboardMode, Error};
use super::in_sta;
use glint_model::aware::{self, copied_hash, copied_path};
use glint_win::CallError;
use glint_win::clipboard::{self, Clipboard, Format, PROMISED, ReadError};
use glint_win::shell::ShellItems;
use glint_win::shell::device::is_on_device;
use glint_win::shell::drag::DropEffect;
use std::path::PathBuf;
use windows::Win32::Foundation::CLIPBRD_E_CANT_OPEN;
use windows::Win32::System::Ole::{DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE};

/// The format Explorer reads to tell cut (move) from copy.
const PREFERRED_DROP_EFFECT: &str = "Preferred DropEffect";

/// Puts the files `paths` on the clipboard, copied or cut as `mode` says, the way Explorer does. The calling thread must
/// have OLE and go on handling its messages, as it hands over those on a phone when they are pasted.
///
/// # Errors
///
/// When the clipboard is busy or can't be written, memory runs out, or an item on a phone isn't there.
pub(crate) fn set_clipboard_files(paths: &[PathBuf], mode: ClipboardMode) -> Result<(), Error> {
    if paths.iter().any(|path| is_on_device(path)) {
        let effect = match mode {
            ClipboardMode::Cut => DropEffect::MOVE,
            ClipboardMode::Copy => DropEffect::COPY,
        };
        return clipboard::put_items(&ShellItems::from_paths(paths)?, effect).map_err(or_busy);
    }
    let effect = match mode {
        ClipboardMode::Cut => DROPEFFECT_MOVE.0,
        ClipboardMode::Copy => DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0,
    };
    let drop_effect = Format::registered(PREFERRED_DROP_EFFECT);
    let mut clipboard = Clipboard::open()?;
    clipboard.empty()?;
    clipboard.put_files(paths)?;
    clipboard.put(drop_effect?, &effect.to_le_bytes())?;
    Ok(())
}

/// The files on the clipboard, and whether they were cut; None when it holds none.
///
/// # Errors
///
/// When the clipboard is busy or can't be read.
pub(crate) fn clipboard_files() -> Result<Option<ClipboardFiles>, Error> {
    if !Format::FILES.is_available() {
        return Ok(None);
    }
    let clipboard = Clipboard::open()?;
    read_clipboard_files(&clipboard).map(Some)
}

/// The files on the clipboard that are on a phone or a camera, and whether they were cut; None when it holds others or
/// none. The program that put them there is asked for them, so it is waited for.
///
/// # Errors
///
/// When the clipboard is busy or can't be read.
pub(crate) fn clipboard_files_on_devices() -> Result<Option<ClipboardFiles>, Error> {
    in_sta(|| {
        glint_win::com::ole()?;
        let found = clipboard::on_devices().map_err(or_busy)?;
        Ok(found.map(|(paths, effect)| ClipboardFiles {
            paths,
            mode: if effect.contains(DropEffect::MOVE) && !effect.contains(DropEffect::COPY) {
                ClipboardMode::Cut
            } else {
                ClipboardMode::Copy
            },
        }))
    })?
}

/// `error` of a call for the clipboard, told apart when another program has it open.
fn or_busy(error: CallError) -> Error {
    if error.code() == CLIPBRD_E_CANT_OPEN {
        Error::ClipboardBusy
    } else {
        error.into()
    }
}

/// The files on the clipboard, copied or cut; none when it holds none. Unlike [`clipboard_files`], this opens the
/// clipboard before it asks for files: a program that fills it empties it first, and until that program is done and
/// closes it, there seem to be none.
///
/// # Errors
///
/// When the clipboard is busy or can't be read.
pub(crate) fn clipboard_paths() -> Result<Vec<PathBuf>, Error> {
    let clipboard = Clipboard::open()?;
    if !Format::FILES.is_available() {
        return Ok(Vec::new());
    }
    Ok(clipboard.files()?)
}

/// What's on the clipboard to paste as a file when it holds no files: a "PNG" first (what browsers
/// and the Snipping Tool add to a picture), then text (Excel's cells come with a picture of
/// themselves), then a bitmap (a screenshot).
///
/// # Errors
///
/// When the clipboard is busy or can't be read.
pub(crate) fn clipboard_content() -> Result<Option<Clip>, Error> {
    // A name Windows can't register is one no data on the clipboard has.
    let png = Format::registered("PNG").ok();
    let kinds = [png, Some(Format::UNICODE_TEXT), Some(Format::DIBV5), Some(Format::DIB)];
    if Format::FILES.is_available() || !kinds.into_iter().flatten().any(Format::is_available) {
        return Ok(None);
    }
    let clipboard = Clipboard::open()?;
    Ok(read_clip(&clipboard, png))
}

/// What the clipboard holds that can be pasted as a file: a PNG, text, or a bitmap.
fn read_clip(clipboard: &Clipboard, png: Option<Format>) -> Option<Clip> {
    if let Some(png) = png.filter(|png| png.is_available()) {
        // Its memory block can be bigger than the PNG: up to the end of its last chunk.
        if let Some(mut bytes) = clipboard
            .bytes(png)
            .ok()
            .filter(|b| b.starts_with(b"\x89PNG\r\n\x1a\n"))
        {
            if let Some(end) = bytes.windows(4).rposition(|w| w == b"IEND") {
                bytes.truncate((end + 8).min(bytes.len()));
            }
            return Some(Clip::Png(bytes));
        }
    }
    if Format::UNICODE_TEXT.is_available()
        && let Some(text) = clipboard.text().ok().filter(|t| !t.trim().is_empty())
    {
        return Some(Clip::Text(text));
    }
    [Format::DIBV5, Format::DIB]
        .into_iter()
        .filter(|&f| f.is_available())
        .find_map(|f| clipboard.bytes(f).ok())
        .map(Clip::Bitmap)
}

/// What [`clipboard_content`] would find, without reading a picture.
///
/// # Errors
///
/// When the clipboard is busy.
pub(crate) fn clipboard_kind() -> Result<aware::Clip, Error> {
    let text = if Format::UNICODE_TEXT.is_available() {
        Clipboard::open()?.text().ok()
    } else {
        None
    };
    Ok(kind_of(Format::is_available, text.as_deref()))
}

/// What a paste makes a file of when the clipboard `has` these formats and this `text`, in the order of [`read_clip`].
/// Files without a path come first: Outlook puts text beside them. Nothing when there are others: it pastes those. Whether
/// anything is at a path isn't looked at.
pub(crate) fn kind_of(has: impl Fn(Format) -> bool, text: Option<&str>) -> aware::Clip {
    if has(Format::FILES) {
        aware::Clip::Empty
    } else if Format::registered(PROMISED).is_ok_and(&has) {
        aware::Clip::Promised
    } else if Format::registered("PNG").is_ok_and(&has) {
        aware::Clip::Picture
    } else if let Some(text) = text.filter(|text| !text.trim().is_empty()) {
        match copied_path(text) {
            Some(path) => aware::Clip::Path(path.to_string()),
            None if crate::fsx::shown_on_this_pc(text) => {
                let path = text.trim_matches(|c: char| c == '"' || c.is_whitespace());
                aware::Clip::Path(path.to_string())
            }
            None => aware::Clip::Text(copied_hash(text)),
        }
    } else if has(Format::DIBV5) || has(Format::DIB) {
        aware::Clip::Picture
    } else {
        aware::Clip::Empty
    }
}

/// The files on the clipboard, and whether they were copied or cut.
///
/// # Errors
///
/// When the clipboard's file list can't be read.
fn read_clipboard_files(clipboard: &Clipboard) -> Result<ClipboardFiles, Error> {
    let paths = clipboard.files()?;
    let drop_effect = Format::registered(PREFERRED_DROP_EFFECT).ok();
    let effect = match drop_effect.map(|format| clipboard.bytes(format)) {
        // A block too short for the number it should hold says nothing, and neither does one that can't be read.
        Some(Ok(bytes)) => bytes.first_chunk::<4>().copied().map_or(0, u32::from_le_bytes),
        Some(Err(ReadError::Lock)) => 0,
        Some(Err(ReadError::Call(_))) | None => DROPEFFECT_COPY.0,
    };
    // Explorer reads a move that isn't also a copy as cut.
    let cut = effect & DROPEFFECT_MOVE.0 != 0 && effect & DROPEFFECT_COPY.0 == 0;
    Ok(ClipboardFiles {
        paths,
        mode: if cut { ClipboardMode::Cut } else { ClipboardMode::Copy },
    })
}

/// Empties the clipboard.
///
/// # Errors
///
/// When the clipboard is busy or can't be emptied.
pub(crate) fn clear_clipboard() -> Result<(), Error> {
    Ok(Clipboard::open()?.empty()?)
}
