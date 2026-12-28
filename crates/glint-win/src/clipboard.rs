//! The clipboard: opening it, its formats, the data in them, files as File Explorer puts them there, and its sequence
//! number. What is on a phone, which has no path that others know, goes there as the shell's items.
//!
//! What is read from the clipboard is copied before the call returns, so no handle to its data outlives the call
//! that got it.

use crate::error::{CallError, Named};
use crate::message::{AppMessage, Procedure, Window};
use crate::shell::drag::{DataObject, DropEffect};
use crate::shell::{ShellItems, device};
use crate::window::Hwnd;
use crate::window::drop::{PREFERRED_DROP_EFFECT, preferred, put_number};
use glint_num::size_u32;
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, POINT};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
    OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{OleGetClipboard, OleSetClipboard};
use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP};
use windows::core::{HSTRING, Owned};

mod promised;
pub use promised::{Later, PROMISED, Promised, PromisedFile, has_promised_files};
#[cfg(any(test, feature = "test-support"))]
pub mod testing;

/// The class of the window that a [`Clipboard`] is open for.
const CLASS: &str = "GlintClipboard";

/// The shell's name of the format that lists its items (`CFSTR_SHELLIDLIST`).
const ITEMS: &str = "Shell IDList Array";

/// A clipboard format, standard or registered by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Format(pub(crate) u32);

impl Format {
    /// A device-independent bitmap (`CF_DIB`).
    pub const DIB: Self = Self(8);
    /// Text in UTF-16 (`CF_UNICODETEXT`).
    pub const UNICODE_TEXT: Self = Self(13);
    /// Files, as File Explorer copies them (`CF_HDROP`).
    pub const FILES: Self = Self(15);
    /// A device-independent bitmap with a version 5 header (`CF_DIBV5`).
    pub const DIBV5: Self = Self(17);

    /// The format registered under `name`, by which other programs know it too.
    ///
    /// # Errors
    ///
    /// When Windows can't register the name.
    pub fn registered(name: &str) -> Result<Self, CallError> {
        // SAFETY: the name lives until the call returns.
        match unsafe { RegisterClipboardFormatW(&HSTRING::from(name)) } {
            0 => Err(CallError::last("RegisterClipboardFormatW")),
            format => Ok(Self(format)),
        }
    }

    /// Whether the clipboard holds data in this format. The clipboard needn't be open.
    #[must_use]
    pub fn is_available(self) -> bool {
        // SAFETY: a number only.
        unsafe { IsClipboardFormatAvailable(self.0) }.is_ok()
    }
}

/// Why the clipboard couldn't be opened.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// Something has it open: another program, or another part of this one.
    #[error("the clipboard is open already")]
    Busy(#[source] CallError),
    /// Windows wouldn't make the window to open it for.
    #[error(transparent)]
    Window(CallError),
}

/// Why data couldn't be put on the clipboard.
#[derive(Debug, thiserror::Error)]
pub enum PutError {
    /// Windows wouldn't lock the memory block for the data, to fill it.
    #[error("the memory block for the clipboard's data couldn't be locked")]
    Lock,
    /// The memory block couldn't be had, or the clipboard wouldn't take it.
    #[error(transparent)]
    Call(#[from] CallError),
}

/// Why the data in a format couldn't be read from the clipboard.
#[derive(Debug, thiserror::Error)]
pub enum ReadError {
    /// The clipboard gave no data in the format, as when it holds none.
    #[error(transparent)]
    Call(#[from] CallError),
    /// Windows wouldn't lock the data's memory block, to read it.
    #[error("the memory block of the clipboard's data couldn't be locked")]
    Lock,
}

/// The window that a [`Clipboard`] is open for. It does nothing, and it stays when a program asks it to close, as the
/// clipboard would close with it.
struct Holder;

impl Procedure for Holder {
    fn handle(_: Hwnd, _: AppMessage, _: usize, _: isize) -> Option<isize> {
        None
    }

    fn closes(_: Hwnd) -> bool {
        false
    }
}

/// The clipboard, open for the calling thread until dropped.
///
/// Windows gives what a program reads in memory blocks that all its threads share, and frees them when one of the
/// threads empties or fills the clipboard. Opening it can be enough. Two threads can have the clipboard open at once
/// when both opened it for no window, so one could free what the other is reading.
///
/// This opens it for a window of its own. Until it is closed, Windows refuses to open it for anything else, on this
/// thread or another, and code has to open the clipboard before it may empty or fill it. Only dropping this closes it,
/// as nothing else destroys the window.
#[derive(Debug)]
pub struct Clipboard {
    /// Kept only to be destroyed on drop, once the clipboard is closed.
    _window: Window,
}

impl Clipboard {
    /// Opens the clipboard, without waiting for whatever has it open.
    ///
    /// # Errors
    ///
    /// [`OpenError::Busy`] while another program has the clipboard open, or this one does, the calling thread included.
    /// [`OpenError::Window`] when Windows won't make the window to open it for.
    pub fn open() -> Result<Self, OpenError> {
        let window = Window::message_only::<Holder>(CLASS, "").map_err(OpenError::Window)?;
        // SAFETY: a window this thread just made, the only argument.
        unsafe { OpenClipboard(Some(window.handle().get())) }
            .named("OpenClipboard")
            .map_err(OpenError::Busy)?;
        Ok(Self { _window: window })
    }

    /// Empties the clipboard. It has no owner once this is dropped, and needs none: Windows asks an owner only for data
    /// it has promised, and [`put`](Self::put) hands its data over.
    ///
    /// # Errors
    ///
    /// When Windows won't empty it.
    pub fn empty(&mut self) -> Result<(), CallError> {
        // SAFETY: no arguments. Nothing is reading the data it frees: only this has the clipboard open, and it keeps no
        // handle to the data (see the module's notes).
        unsafe { EmptyClipboard() }.named("EmptyClipboard")
    }

    /// Puts a copy of `bytes` on the clipboard in `format`.
    ///
    /// # Errors
    ///
    /// When the memory for the copy can't be had, or the clipboard won't take it.
    pub fn put(&mut self, format: Format, bytes: &[u8]) -> Result<(), PutError> {
        let block = global_copy(bytes)?;
        // SAFETY: the block is a movable one, which the clipboard owns once the call succeeds. Nothing is reading the
        // data it replaces, as in `empty`.
        unsafe { SetClipboardData(format.0, Some(HANDLE(block.0))) }.named("SetClipboardData")?;
        // The clipboard owns the block now.
        let _ = Owned::into_raw(block);
        Ok(())
    }

    /// Puts `paths` on the clipboard as files, as File Explorer does when it copies them.
    ///
    /// # Errors
    ///
    /// When the memory for them can't be had, or the clipboard won't take them.
    pub fn put_files(&mut self, paths: &[PathBuf]) -> Result<(), PutError> {
        self.put(Format::FILES, &files_block(paths))
    }

    /// A copy of the data in `format`, all of its memory block.
    ///
    /// # Errors
    ///
    /// When the clipboard gives no data in `format`, or Windows won't lock the data's memory block.
    pub fn bytes(&self, format: Format) -> Result<Vec<u8>, ReadError> {
        // SAFETY: a number only.
        let handle = unsafe { GetClipboardData(format.0) }.named("GetClipboardData")?;
        // SAFETY: Windows keeps the block until the program opens, empties or fills the clipboard again. Nothing else
        // does while this has it open, and this thread doesn't before the block is copied.
        unsafe { copy_of(HGLOBAL(handle.0)) }.ok_or(ReadError::Lock)
    }

    /// The clipboard's text, as `CF_UNICODETEXT` holds it, up to its NUL and never past its block. An unpaired
    /// surrogate in it becomes U+FFFD.
    ///
    /// # Errors
    ///
    /// When the clipboard gives no text, or Windows won't lock the text's memory block.
    pub fn text(&self) -> Result<String, ReadError> {
        self.bytes(Format::UNICODE_TEXT).map(|bytes| text(&bytes))
    }

    /// The files on the clipboard, with every unit of their names.
    ///
    /// # Errors
    ///
    /// When the clipboard gives no files.
    pub fn files(&self) -> Result<Vec<PathBuf>, CallError> {
        // SAFETY: a number only.
        let handle = unsafe { GetClipboardData(Format::FILES.0) }.named("GetClipboardData")?;
        // SAFETY: a `CF_HDROP` block, which stays until the paths are read, as in `bytes`.
        Ok(unsafe { dropped(HDROP(handle.0)) })
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // A failure leaves nothing to undo: the clipboard closes with its window, which goes next.
        // SAFETY: no arguments. The clipboard is open for this alone, so nothing else loses it.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Puts `items` on the clipboard in every format that File Explorer offers for them, and asks what pastes them for
/// `paste`. It is how what is on a phone is copied ([`device`]), as no list of paths names it. The calling thread hands
/// it over whenever a program asks for it, until something else is copied: it must have OLE ([`crate::com::ole`]) and
/// go on handling its messages.
///
/// # Errors
///
/// When the shell can't make the data, or the clipboard can't be written, as while another program has it open
/// (`CLIPBRD_E_CANT_OPEN`).
pub fn put_items(items: &ShellItems, paste: DropEffect) -> Result<(), CallError> {
    let data = DataObject::of(items)?;
    put_number(data.get(), PREFERRED_DROP_EFFECT, paste.to_ole().0);
    // SAFETY: a live data object. On a thread without OLE the call only fails.
    unsafe { OleSetClipboard(data.get()) }.named("OleSetClipboard")
}

/// Whether the clipboard holds items of the shell. It needn't be open.
#[must_use]
pub fn has_items() -> bool {
    Format::registered(ITEMS).is_ok_and(Format::is_available)
}

/// The paths of what is on the clipboard when all of it is on phones or cameras ([`device`]), and what the program that
/// put it there asks a paste to do. `None` when there is anything else. The calling thread must have OLE
/// ([`crate::com::ole`]).
///
/// # Errors
///
/// When the clipboard can't be read, as while another program has it open.
pub fn on_devices() -> Result<Option<(Vec<PathBuf>, DropEffect)>, CallError> {
    if !has_items() {
        return Ok(None);
    }
    // SAFETY: no arguments. On a thread without OLE it only fails.
    let data = unsafe { OleGetClipboard() }.named("OleGetClipboard")?;
    let paths = device::paths_in(&data);
    Ok((!paths.is_empty()).then(|| (paths, preferred(&data))))
}

/// The clipboard's sequence number in this window station, which changes whenever what the clipboard holds does. Zero
/// when the process may not read the clipboard.
#[must_use]
pub fn clipboard_sequence() -> u32 {
    // SAFETY: no arguments.
    unsafe { GetClipboardSequenceNumber() }
}

/// The UTF-16 text in little-endian `bytes`, up to its first NUL. A last odd byte is left out, and an unpaired surrogate
/// becomes U+FFFD: an app copied this as text, and files come whole from `files`.
fn text(bytes: &[u8]) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair));
    char::decode_utf16(units.take_while(|&unit| unit != 0))
        .map(|char| char.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

/// A copy of all the bytes of a memory block. `None` when Windows won't lock it.
///
/// # Safety
///
/// `block` must be a live memory block that nothing frees while this runs.
pub(crate) unsafe fn copy_of(block: HGLOBAL) -> Option<Vec<u8>> {
    // SAFETY: the caller vouches for the block.
    let at = unsafe { GlobalLock(block) }.cast::<u8>().cast_const();
    if at.is_null() {
        return None;
    }
    // SAFETY: the block is locked at `at`, and holds as many bytes as `GlobalSize` says.
    let bytes = unsafe { std::slice::from_raw_parts(at, GlobalSize(block)) }.to_vec();
    // GlobalUnlock reports an error once the block is no longer locked, which is the aim.
    // SAFETY: balances the lock above, whose pointer isn't used again.
    let _ = unsafe { GlobalUnlock(block) };
    Some(bytes)
}

/// A movable memory block that holds a copy of `bytes`, as the clipboard takes data. Freed when dropped.
///
/// # Errors
///
/// When the block can't be had, or Windows won't lock it to fill it.
pub(crate) fn global_copy(bytes: &[u8]) -> Result<Owned<HGLOBAL>, PutError> {
    // SAFETY: GlobalAlloc takes a size and flags only, and the block it makes is this function's alone to free.
    let block = unsafe { Owned::new(GlobalAlloc(GMEM_MOVEABLE, bytes.len()).named("GlobalAlloc")?) };
    // SAFETY: the block was just made, and nothing else has it.
    let at = unsafe { GlobalLock(*block) }.cast::<u8>();
    if at.is_null() {
        return Err(PutError::Lock);
    }
    // SAFETY: the block holds at least `bytes.len()` bytes, locked at `at`, and `bytes` is elsewhere.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len()) };
    // GlobalUnlock reports an error once the block is no longer locked, which is the aim.
    // SAFETY: balances the lock above, whose pointer isn't used again.
    let _ = unsafe { GlobalUnlock(*block) };
    Ok(block)
}

/// Files as `CF_HDROP` carries them: a `DROPFILES` header, then each path in UTF-16 ending in a NUL, then one more
/// NUL.
pub(crate) fn files_block(paths: &[PathBuf]) -> Vec<u8> {
    let header = DROPFILES {
        pFiles: size_u32::<DROPFILES>(),
        pt: POINT::default(),
        fNC: false.into(),
        fWide: true.into(),
    };
    let mut block = [
        header.pFiles.to_le_bytes(),
        header.pt.x.to_le_bytes(),
        header.pt.y.to_le_bytes(),
        header.fNC.0.to_le_bytes(),
        header.fWide.0.to_le_bytes(),
    ]
    .concat();
    for path in paths {
        for unit in path.as_os_str().encode_wide().chain(Some(0)) {
            block.extend(unit.to_le_bytes());
        }
    }
    block.extend([0, 0]);
    block
}

/// The paths in a `CF_HDROP` block, with every unit of their names.
///
/// # Safety
///
/// `block` must be a live `CF_HDROP` block that nothing frees while this runs.
pub(crate) unsafe fn dropped(block: HDROP) -> Vec<PathBuf> {
    // SAFETY: the caller vouches for the block, and each buffer is as long as DragQueryFileW says the path is, plus
    // its NUL.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{find_message_only, send_close};

    /// Opens the clipboard for no window, as GPUI does to read it or put text there, and closes it again. Whether
    /// Windows let it.
    fn opens_for_no_window() -> bool {
        // SAFETY: no window, the only argument. Nothing in this process is reading the clipboard's data.
        let opened = unsafe { OpenClipboard(None) }.is_ok();
        if opened {
            // SAFETY: no arguments. This thread just opened the clipboard.
            let _ = unsafe { CloseClipboard() };
        }
        opened
    }

    /// Windows would let another thread in if this one had opened the clipboard for no window, and then free the data
    /// that this one was reading.
    #[test]
    fn nothing_else_in_the_program_opens_the_clipboard_meanwhile() {
        testing::with_own_clipboard(
            "clipboard::tests::nothing_else_in_the_program_opens_the_clipboard_meanwhile",
            || {
                let clipboard = Clipboard::open().expect("nothing has the clipboard open");
                let tries = || [opens_for_no_window(), Clipboard::open().is_ok()];
                let elsewhere = std::thread::spawn(tries).join().expect("the other thread ends");
                assert_eq!(elsewhere, [false, false], "another thread");
                assert_eq!(tries(), [false, false], "this thread");
                drop(clipboard);
                assert_eq!(tries(), [true, true], "once it is closed");
            },
        );
    }

    #[test]
    fn the_clipboard_stays_open_when_a_program_closes_its_window() {
        testing::with_own_clipboard(
            "clipboard::tests::the_clipboard_stays_open_when_a_program_closes_its_window",
            || {
                let clipboard = Clipboard::open().expect("nothing has the clipboard open");
                send_close(find_message_only(CLASS, "").expect("the window it is open for"));
                assert!(!opens_for_no_window());
                drop(clipboard);
                assert_eq!(find_message_only(CLASS, ""), None, "its window goes with it");
            },
        );
    }

    #[test]
    fn files_keep_names_that_are_not_unicode() {
        let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let paths = vec![
            PathBuf::from(OsString::from_wide(
                &[units(r"C:\a"), vec![0xD800], units("b.txt")].concat(),
            )),
            PathBuf::from(OsString::from_wide(
                &[units(r"C:\dir"), vec![0xDC00], units("x")].concat(),
            )),
            PathBuf::from(r"C:\plain.txt"),
        ];
        let block = global_copy(&files_block(&paths)).expect("a block for the files");
        // SAFETY: the block holds a `CF_HDROP` block, and `Owned` frees it only after the read.
        let read = unsafe { dropped(HDROP(block.0)) };
        assert_eq!(read, paths);
    }

    #[test]
    fn what_is_on_a_phone_is_copied_and_found_by_its_paths() {
        testing::with_own_clipboard(
            "clipboard::tests::what_is_on_a_phone_is_copied_and_found_by_its_paths",
            || {
                crate::com::ole().expect("OLE on the thread");
                let folder = std::env::temp_dir().join(format!("glint-win-copied-{}", std::process::id()));
                std::fs::create_dir_all(folder.join("Storage")).expect("a scratch folder");
                for name in ["a.jpg", "b.jpg"] {
                    std::fs::write(folder.join("Storage").join(name), "x").expect("a file");
                }
                let phone = device::stage::StagedDevice::plug_in("Nokia 3310", &folder);
                let paths = ["a.jpg", "b.jpg"].map(|name| phone.path().join("Storage").join(name));
                let items = ShellItems::from_paths(&paths).expect("the phone's items");
                put_items(&items, DropEffect::MOVE).expect("the clipboard takes them");
                assert!(has_items());
                let read = on_devices().expect("the clipboard");

                // What is on the disk isn't on a phone.
                let items = ShellItems::from_paths(&[std::env::temp_dir()]).expect("the folder's item");
                put_items(&items, DropEffect::COPY).expect("the clipboard takes it");
                let other = on_devices().expect("the clipboard");
                // The data goes before the thread's OLE does.
                drop(Clipboard::open().and_then(|mut open| open.empty().map_err(OpenError::Window)));
                let _ = std::fs::remove_dir_all(&folder);
                assert_eq!(read, Some((paths.to_vec(), DropEffect::MOVE)));
                assert_eq!(other, None);
            },
        );
    }

    #[test]
    fn a_block_is_copied_whole() {
        let bytes = [1, 2, 3, 0, 5];
        let block = global_copy(&bytes).expect("a block for the bytes");
        // SAFETY: `Owned` frees the block only after the read.
        let copy = unsafe { copy_of(*block) }.expect("the block locks");
        assert_eq!(copy.get(..bytes.len()), Some(&bytes[..]));
    }

    #[test]
    fn the_files_header_is_a_whole_dropfiles() {
        let block = files_block(&[]);
        assert_eq!(block.len(), size_of::<DROPFILES>() + 2);
        assert_eq!(block.first_chunk::<4>(), Some(&20_u32.to_le_bytes()));
    }

    #[test]
    fn text_ends_at_its_nul_and_keeps_to_its_block() {
        let bytes: Vec<u8> = [0x0068_u16, 0x0069, 0, 0x0078]
            .iter()
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        assert_eq!(text(&bytes), "hi");
        assert_eq!(text(&bytes[..3]), "h", "a last odd byte is left out");
        assert_eq!(text(&[0x00, 0xD8, 0x41, 0x00]), "\u{FFFD}A");
        assert_eq!(text(&[]), "");
    }

    #[test]
    fn the_clipboard_sequence_only_goes_up() {
        let first = clipboard_sequence();
        assert!(clipboard_sequence() >= first);
    }

    #[test]
    fn a_name_registers_once() {
        let first = Format::registered("Preferred DropEffect").expect("a registered format");
        assert_eq!(Format::registered("Preferred DropEffect").ok(), Some(first));
        assert!(first.0 >= 0xC000, "registered formats are numbered from 0xC000");
    }
}
