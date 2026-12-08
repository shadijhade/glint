//! Files dropped on a window of our own: a drop target that hands each of OLE's calls about a drag to a
//! [`DropHandler`], and puts the handler's words on the dragged picture ("Move to Documents") as File Explorer does.
//!
//! OLE calls the target on the thread that registered it and waits for each answer, so a handler answers at once.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use super::{Hwnd, Point};
use crate::com::OnThread;
use crate::error::{CallError, Named};
use crate::shell::drag::DropEffect;
use std::cell::RefCell;
use std::ffi::OsString;
use std::mem::{ManuallyDrop, size_of};
use std::os::windows::ffi::OsStringExt as _;
use std::path::PathBuf;
use windows::Win32::Foundation::{POINT, POINTL};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropTarget,
    IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    CFSTR_DROPDESCRIPTION, CFSTR_LOGICALPERFORMEDDROPEFFECT, CFSTR_PERFORMEDDROPEFFECT, CLSID_DragDropHelper,
    DROPDESCRIPTION, DROPIMAGE_COPY, DROPIMAGE_INVALID, DROPIMAGE_LINK, DROPIMAGE_MOVE, DROPIMAGE_NONE, DROPIMAGETYPE,
    DragQueryFileW, HDROP, IDropTargetHelper,
};
use windows::core::{Owned, PCWSTR, Ref, create_instance, implement};

/// Modifier-key bits in the key state OLE passes (the windows crate leaves `MK_ALT` out).
const MK_SHIFT: u32 = 0x04;
const MK_CONTROL: u32 = 0x08;
const MK_ALT: u32 = 0x20;

/// The modifier keys held during a drag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
}

/// One of OLE's calls about a drag over the window: where the pointer is, the keys held and what the source allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drag {
    /// The pointer, on the screen.
    pub at: Point,
    pub keys: Keys,
    /// What the source lets a drop do.
    pub allowed: DropEffect,
}

/// The icon beside the words on the dragged picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DropIcon {
    /// The source's own picture and words (`DROPIMAGE_INVALID`).
    #[default]
    Source,
    /// Nothing can be dropped here.
    None,
    Copy,
    Move,
    /// A shortcut is made.
    Link,
}

impl DropIcon {
    fn image(self) -> DROPIMAGETYPE {
        match self {
            Self::Source => DROPIMAGE_INVALID,
            Self::None => DROPIMAGE_NONE,
            Self::Copy => DROPIMAGE_COPY,
            Self::Move => DROPIMAGE_MOVE,
            Self::Link => DROPIMAGE_LINK,
        }
    }
}

/// What the dragged picture says a drop does: words beside an icon.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Description {
    pub icon: DropIcon,
    /// The words, with `%1` standing for `insert`. Windows shows the first 259 UTF-16 units of each.
    pub message: String,
    /// What `%1` stands for, such as a folder's name.
    pub insert: String,
}

/// What a drop would do now, and what the dragged picture says about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    pub effect: DropEffect,
    pub description: Description,
}

/// What a window does with what is dragged over it. The target calls it on the thread that registered it, one call at
/// a time.
pub trait DropHandler {
    /// Something came over the window, carrying `files` (empty when it carries none).
    fn enter(&self, files: Vec<PathBuf>, drag: Drag) -> Reply;

    /// The pointer moved over the window, or the keys changed.
    fn over(&self, drag: Drag) -> Reply;

    /// The drag left the window, or was cancelled.
    fn leave(&self);

    /// It was dropped, carrying `files`: what the drop does. A move is one the handler makes itself, so the source is
    /// told not to delete what it moved, as File Explorer tells it.
    fn dropped(&self, files: Vec<PathBuf>, drag: Drag) -> DropEffect;
}

/// A drop target registered on a window, taken off the window when dropped.
#[derive(Debug)]
pub struct DropTarget {
    window: Hwnd,
    // Ours, so the target lives as long as this value even when OLE lets go of its own reference.
    _target: IDropTarget,
}

impl DropTarget {
    /// Makes `handler` the drop target of `window`, a window of this thread, in place of the target it had. The shell's
    /// picture of what is dragged goes with the drag when the shell can draw it. OLE must be initialized on this thread.
    ///
    /// # Errors
    ///
    /// When Windows won't register the target on the window.
    pub fn register(window: Hwnd, handler: impl DropHandler + 'static) -> Result<Self, CallError> {
        // Without the shell's picture the drag still works.
        let helper = create_instance::<IDropTargetHelper>(&CLSID_DragDropHelper).ok();
        let target = target(window, Box::new(handler), helper);
        // SAFETY: Windows checks the handle. A window without a target makes the call fail, harmlessly.
        let _ = unsafe { RevokeDragDrop(window.get()) };
        // SAFETY: Windows checks the handle, and the target is a live COM object, which OLE takes a reference to.
        unsafe { RegisterDragDrop(window.get(), &target) }.named("RegisterDragDrop")?;
        Ok(Self {
            window,
            _target: target,
        })
    }
}

impl Drop for DropTarget {
    fn drop(&mut self) {
        // SAFETY: Windows checks the handle. A window that has gone makes the call fail, harmlessly.
        let _ = unsafe { RevokeDragDrop(self.window.get()) };
    }
}

/// The COM object that hands OLE's calls about drags over `window` to `handler`, with `helper` drawing the picture.
fn target(window: Hwnd, handler: Box<dyn DropHandler>, helper: Option<IDropTargetHelper>) -> IDropTarget {
    Target {
        state: OnThread::new(State {
            window,
            handler,
            helper,
            data: RefCell::new(None),
            said: RefCell::new(None),
        }),
    }
    .into()
}

/// The drop target OLE calls while something is dragged over the window.
#[implement(IDropTarget)]
struct Target {
    /// What the target keeps, used only on the thread that registered it, which OLE calls it on.
    state: OnThread<State>,
}

/// What the drop target keeps.
struct State {
    /// The window it is registered on.
    window: Hwnd,
    handler: Box<dyn DropHandler>,
    /// The shell's picture of what is dragged.
    helper: Option<IDropTargetHelper>,
    /// What is being dragged, while it is over the window: the words go on it.
    data: RefCell<Option<IDataObject>>,
    /// The words last put on it.
    said: RefCell<Option<Description>>,
}

impl State {
    /// Puts `description` on what is dragged, when it changed.
    fn describe(&self, description: &Description) {
        let data = self.data.borrow();
        let Some(data) = data.as_ref() else { return };
        if self.said.borrow().as_ref() == Some(description) {
            return;
        }
        put_words(data, description);
        *self.said.borrow_mut() = Some(description.clone());
    }

    /// Forgets what was dragged and the words put on it.
    fn forget(&self) {
        self.data.replace(None);
        self.said.replace(None);
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let state = self.state.get()?;
        state.forget();
        // SAFETY: OLE passes a valid pointer to the effects the source allows.
        let allowed = unsafe { *effect };
        let data = data.as_ref();
        let files = data.map(files).unwrap_or_default();
        *state.data.borrow_mut() = data.cloned();
        let reply = state.handler.enter(files, drag(*pt, keys, allowed));
        state.describe(&reply.description);
        let chosen = to_ole(reply.effect);
        // SAFETY: as above, the pointer is valid for the call.
        unsafe { *effect = chosen };
        if let (Some(helper), Some(data)) = (&state.helper, data) {
            let at = POINT { x: pt.x, y: pt.y };
            // SAFETY: Windows checks the handle, the point lives until the call returns, and the data object is the
            // drag's. A failure only means no picture.
            let _ = unsafe { helper.DragEnter(state.window.get(), data, &raw const at, chosen) };
        }
        Ok(())
    }

    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let state = self.state.get()?;
        // SAFETY: OLE passes a valid pointer to the effects the source allows.
        let allowed = unsafe { *effect };
        let reply = state.handler.over(drag(*pt, keys, allowed));
        state.describe(&reply.description);
        let chosen = to_ole(reply.effect);
        // SAFETY: as above, the pointer is valid for the call.
        unsafe { *effect = chosen };
        if let Some(helper) = &state.helper {
            let at = POINT { x: pt.x, y: pt.y };
            // SAFETY: the point lives until the call returns. A failure only means no picture.
            let _ = unsafe { helper.DragOver(&raw const at, chosen) };
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        let state = self.state.get()?;
        if let Some(helper) = &state.helper {
            // SAFETY: no arguments. A failure only means the picture stays.
            let _ = unsafe { helper.DragLeave() };
        }
        // Past the window, the source's own words again.
        if let Some(data) = state.data.borrow().as_ref() {
            put_words(data, &Description::default());
        }
        state.handler.leave();
        state.forget();
        Ok(())
    }

    fn Drop(
        &self,
        data: Ref<IDataObject>,
        keys: MODIFIERKEYS_FLAGS,
        pt: &POINTL,
        effect: *mut DROPEFFECT,
    ) -> windows::core::Result<()> {
        let state = self.state.get()?;
        // SAFETY: OLE passes a valid pointer to the effects the source allows.
        let allowed = unsafe { *effect };
        let data = data.as_ref();
        let files = data.map(files).unwrap_or_default();
        let done = state.handler.dropped(files, drag(*pt, keys, allowed));
        let chosen = to_ole(done);
        if let (Some(helper), Some(data)) = (&state.helper, data) {
            let at = POINT { x: pt.x, y: pt.y };
            // SAFETY: the point lives until the call returns and the data object is the drag's. A failure only means
            // the picture lingers.
            let _ = unsafe { helper.Drop(data, &raw const at, chosen) };
        }
        // The handler moved the files itself (an optimized move, in Windows' words): the source is told not to delete
        // them afterwards, as File Explorer tells it.
        let result = if done == DropEffect::MOVE {
            if let Some(data) = data {
                put_number(data, CFSTR_PERFORMEDDROPEFFECT, DROPEFFECT_NONE.0);
                put_number(data, CFSTR_LOGICALPERFORMEDDROPEFFECT, DROPEFFECT_MOVE.0);
            }
            DROPEFFECT_NONE
        } else {
            chosen
        };
        // SAFETY: as above, the pointer is valid for the call.
        unsafe { *effect = result };
        state.forget();
        Ok(())
    }
}

/// One of OLE's calls, as the handler gets it.
fn drag(pt: POINTL, keys: MODIFIERKEYS_FLAGS, allowed: DROPEFFECT) -> Drag {
    Drag {
        at: Point { x: pt.x, y: pt.y },
        keys: keys_of(keys),
        allowed: from_ole(allowed),
    }
}

/// The modifier keys in OLE's key state. The mouse buttons in it are left out.
fn keys_of(state: MODIFIERKEYS_FLAGS) -> Keys {
    Keys {
        shift: state.0 & MK_SHIFT != 0,
        control: state.0 & MK_CONTROL != 0,
        alt: state.0 & MK_ALT != 0,
    }
}

/// Each effect with OLE's bit for it.
const EFFECTS: [(DropEffect, DROPEFFECT); 3] = [
    (DropEffect::COPY, DROPEFFECT_COPY),
    (DropEffect::MOVE, DROPEFFECT_MOVE),
    (DropEffect::LINK, DROPEFFECT_LINK),
];

/// The effects in OLE's `bits`. The rest, such as scrolling, are left out.
fn from_ole(bits: DROPEFFECT) -> DropEffect {
    EFFECTS
        .iter()
        .filter(|(_, bit)| bits.0 & bit.0 != 0)
        .fold(DropEffect::NONE, |all, &(effect, _)| all | effect)
}

/// OLE's bits for `effect`.
fn to_ole(effect: DropEffect) -> DROPEFFECT {
    EFFECTS
        .iter()
        .filter(|&&(each, _)| effect.contains(each))
        .fold(DROPEFFECT_NONE, |all, &(_, bit)| all | bit)
}

/// The files `data` carries (`CF_HDROP`), as paths. Empty when it carries none.
fn files(data: &IDataObject) -> Vec<PathBuf> {
    let format = in_memory(CF_HDROP.0);
    // SAFETY: a method of a live data object, given a format that lives until the call returns.
    let Ok(mut medium) = (unsafe { data.GetData(&raw const format) }) else {
        return Vec::new();
    };
    // SAFETY: a CF_HDROP medium holds its block in `hGlobal`, an HDROP that stays valid until the medium is released
    // below.
    let paths = unsafe { dropped(HDROP(medium.u.hGlobal.0)) };
    // SAFETY: the medium GetData handed out, released once.
    unsafe { ReleaseStgMedium(&raw mut medium) };
    paths
}

/// The paths in `drop`.
///
/// # Safety
///
/// `drop` must stay a valid HDROP until this returns.
unsafe fn dropped(drop: HDROP) -> Vec<PathBuf> {
    // SAFETY: the caller vouches for `drop`, and with no buffer the call counts the paths.
    let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
    (0..count)
        .map(|i| {
            // SAFETY: as above, and with no buffer the call gives the path's length, its zero left out.
            let len = unsafe { DragQueryFileW(drop, i, None) } as usize;
            let mut path = vec![0u16; len + 1];
            // SAFETY: as above, and the call writes at most the buffer's length, its zero included.
            unsafe { DragQueryFileW(drop, i, Some(&mut path)) };
            PathBuf::from(OsString::from_wide(&path[..len]))
        })
        .collect()
}

/// Format `format` of data in global memory, for its whole content.
fn in_memory(format: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: format,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

/// Hands `data` `bytes` in the format registered as `name`. The data object keeps the memory once it takes it.
fn put(data: &IDataObject, name: PCWSTR, bytes: &[u8]) {
    // SAFETY: one of the shell's constant names. Registered formats are numbered 0xC000 to 0xFFFF, and 0 is a failure.
    let Ok(id @ 1..) = u16::try_from(unsafe { RegisterClipboardFormatW(name) }) else {
        return;
    };
    // SAFETY: no pointers. The block is owned below.
    let Ok(block) = (unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }) else {
        return;
    };
    // SAFETY: a block just allocated, which nothing else owns or frees.
    let block = unsafe { Owned::new(block) };
    // SAFETY: a block of ours. Locking it gives its memory, or null.
    let at = unsafe { GlobalLock(*block) };
    if at.is_null() {
        return;
    }
    // SAFETY: the locked block holds `bytes.len()` bytes, and nothing else touches it.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast::<u8>(), bytes.len()) };
    // SAFETY: a block this locked. The result says whether it is still locked, not whether the call worked.
    let _ = unsafe { GlobalUnlock(*block) };
    let format = in_memory(id);
    let medium = STGMEDIUM {
        tymed: TYMED_HGLOBAL.0 as u32,
        u: STGMEDIUM_0 { hGlobal: *block },
        pUnkForRelease: ManuallyDrop::new(None),
    };
    // SAFETY: a method of a live data object, given a format and a medium that live until the call returns. With `true`
    // the data object takes the block when the call works.
    if unsafe { data.SetData(&raw const format, &raw const medium, true) }.is_ok() {
        let _ = Owned::into_raw(block);
    }
}

/// Hands `data` one number in the format registered as `name`.
fn put_number(data: &IDataObject, name: PCWSTR, value: u32) {
    put(data, name, &value.to_ne_bytes());
}

/// Puts `words` on what is dragged, for the dragged picture.
fn put_words(data: &IDataObject, words: &Description) {
    // The struct is packed, so its texts are made apart and then put in whole.
    let text = |text: &str| {
        let mut out = [0u16; 260];
        for (slot, unit) in out.iter_mut().zip(text.encode_utf16().take(259)) {
            *slot = unit;
        }
        out
    };
    let description = DROPDESCRIPTION {
        r#type: words.icon.image(),
        szMessage: text(&words.message),
        szInsert: text(&words.insert),
    };
    // SAFETY: the description is a plain struct of numbers, read as its own bytes while it lives.
    let bytes =
        unsafe { std::slice::from_raw_parts((&raw const description).cast::<u8>(), size_of::<DROPDESCRIPTION>()) };
    put(data, CFSTR_DROPDESCRIPTION, bytes);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{AppMessage, Procedure, Window};
    use crate::shell::ShellItems;
    use std::path::Path;
    use std::rc::Rc;
    use windows::Win32::Foundation::DRAGDROP_E_NOTREGISTERED;
    use windows::Win32::System::Com::IBindCtx;
    use windows::Win32::System::Memory::GlobalSize;
    use windows::Win32::System::Ole::{DROPEFFECT_SCROLL, OleInitialize};
    use windows::Win32::UI::Shell::BHID_DataObject;

    /// A call the handler got.
    #[derive(Debug, PartialEq)]
    enum Call {
        Enter(Vec<PathBuf>, Drag),
        Over(Drag),
        Leave,
        Dropped(Vec<PathBuf>, Drag),
    }

    /// A handler that keeps its calls and gives the reply it is told to.
    #[derive(Clone)]
    struct Recorder {
        calls: Rc<RefCell<Vec<Call>>>,
        reply: Rc<RefCell<Reply>>,
    }

    impl Recorder {
        fn new(effect: DropEffect, description: Description) -> Self {
            Self {
                calls: Rc::default(),
                reply: Rc::new(RefCell::new(Reply { effect, description })),
            }
        }

        fn take(&self) -> Vec<Call> {
            std::mem::take(&mut *self.calls.borrow_mut())
        }
    }

    impl DropHandler for Recorder {
        fn enter(&self, files: Vec<PathBuf>, drag: Drag) -> Reply {
            self.calls.borrow_mut().push(Call::Enter(files, drag));
            self.reply.borrow().clone()
        }

        fn over(&self, drag: Drag) -> Reply {
            self.calls.borrow_mut().push(Call::Over(drag));
            self.reply.borrow().clone()
        }

        fn leave(&self) {
            self.calls.borrow_mut().push(Call::Leave);
        }

        fn dropped(&self, files: Vec<PathBuf>, drag: Drag) -> DropEffect {
            self.calls.borrow_mut().push(Call::Dropped(files, drag));
            self.reply.borrow().effect
        }
    }

    /// A file of its own in the temporary folder, removed with its folder at the end of the test.
    struct Scratch {
        folder: PathBuf,
        file: PathBuf,
    }

    impl Scratch {
        fn new(test: &str, name: &OsString) -> Self {
            let folder = std::env::temp_dir().join(format!("glint-win-drop-{test}-{}", std::process::id()));
            std::fs::create_dir_all(&folder).expect("a scratch folder");
            let file = folder.join(name);
            std::fs::write(&file, "x").expect("a scratch file");
            Self { folder, file }
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    /// The shell's data object for `path`, as File Explorer hands one over when dragging. OLE stays initialized on the
    /// test's thread until the thread ends.
    fn data_object(path: &Path) -> IDataObject {
        // SAFETY: no pointers.
        let _ = unsafe { OleInitialize(None) };
        let items = ShellItems::from_paths(&[path.to_path_buf()]).expect("the shell finds the file");
        // SAFETY: a method of a live array, with no bind context and the id of a handler.
        unsafe {
            items
                .get()
                .BindToHandler::<_, IDataObject>(None::<&IBindCtx>, &BHID_DataObject)
        }
        .expect("the shell's data object")
    }

    /// What `data` holds in the format registered as `name`.
    fn read(data: &IDataObject, name: PCWSTR) -> Option<Vec<u8>> {
        // SAFETY: one of the shell's constant names.
        let format = in_memory(u16::try_from(unsafe { RegisterClipboardFormatW(name) }).ok()?);
        // SAFETY: a method of a live data object, given a format that lives until the call returns.
        let mut medium = unsafe { data.GetData(&raw const format) }.ok()?;
        // SAFETY: the medium holds its block in `hGlobal` until it is released below, and the block is read within its
        // size while it is locked.
        let bytes = unsafe {
            let block = medium.u.hGlobal;
            let at = GlobalLock(block).cast::<u8>();
            let bytes = (!at.is_null()).then(|| std::slice::from_raw_parts(at, GlobalSize(block)).to_vec());
            let _ = GlobalUnlock(block);
            bytes
        };
        // SAFETY: the medium GetData handed out, released once.
        unsafe { ReleaseStgMedium(&raw mut medium) };
        bytes
    }

    /// The icon and the words of the description on `data`.
    fn words_on(data: &IDataObject) -> Option<(i32, String)> {
        let bytes = read(data, CFSTR_DROPDESCRIPTION)?;
        let kind = i32::from_ne_bytes(bytes.get(..4)?.try_into().ok()?);
        let message: Vec<u16> = bytes
            .get(4..4 + 2 * 260)?
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&unit| u16::from_ne_bytes(unit))
            .take_while(|&unit| unit != 0)
            .collect();
        Some((kind, String::from_utf16_lossy(&message)))
    }

    /// The number on `data` in the format registered as `name`.
    fn number_on(data: &IDataObject, name: PCWSTR) -> Option<u32> {
        Some(u32::from_ne_bytes(read(data, name)?.get(..4)?.try_into().ok()?))
    }

    /// Whether `a` and `b` are the same file. Temporary folders can have 8.3 paths, and the shell names the long ones.
    fn same(a: &Path, b: &Path) -> bool {
        std::fs::canonicalize(a).is_ok_and(|a| std::fs::canonicalize(b).is_ok_and(|b| a == b))
    }

    fn all() -> DropEffect {
        DropEffect::COPY | DropEffect::MOVE | DropEffect::LINK
    }

    fn copy_to_docs() -> Description {
        Description {
            icon: DropIcon::Copy,
            message: "Copy to %1".into(),
            insert: "Docs".into(),
        }
    }

    #[test]
    fn keys_and_effects_come_from_oles_bits() {
        assert_eq!(
            keys_of(MODIFIERKEYS_FLAGS(MK_SHIFT | MK_ALT | 0x01)),
            Keys {
                shift: true,
                control: false,
                alt: true
            }
        );
        assert_eq!(
            keys_of(MODIFIERKEYS_FLAGS(MK_CONTROL)),
            Keys {
                control: true,
                ..Keys::default()
            }
        );
        let ole = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
        assert_eq!(from_ole(ole | DROPEFFECT_SCROLL), all(), "scrolling isn't an effect");
        assert_eq!(to_ole(all()), ole);
        assert_eq!(from_ole(DROPEFFECT_MOVE), DropEffect::MOVE);
        assert_eq!(to_ole(DropEffect::NONE), DROPEFFECT_NONE);
    }

    #[test]
    fn a_drag_reaches_the_handler_and_its_words_go_on_what_is_dragged() {
        let scratch = Scratch::new("words", &"dragged.txt".into());
        let data = data_object(&scratch.file);
        let handler = Recorder::new(DropEffect::COPY, copy_to_docs());
        let target = target(Hwnd::from_raw(0), Box::new(handler.clone()), None);
        let mut effect = to_ole(all());
        let at = POINTL { x: 20, y: 30 };
        // SAFETY: called as OLE calls it, with a live data object and a valid pointer to the effects.
        unsafe { target.DragEnter(&data, MODIFIERKEYS_FLAGS(MK_SHIFT), at, &raw mut effect) }.expect("DragEnter");
        assert_eq!(effect, DROPEFFECT_COPY);
        let calls = handler.take();
        let [Call::Enter(files, drag)] = calls.as_slice() else {
            panic!("unexpected calls: {calls:?}")
        };
        assert!(
            matches!(files.as_slice(), [only] if same(only, &scratch.file)),
            "{files:?}"
        );
        assert_eq!(
            *drag,
            Drag {
                at: Point { x: 20, y: 30 },
                keys: Keys {
                    shift: true,
                    ..Keys::default()
                },
                allowed: all(),
            }
        );
        assert_eq!(words_on(&data), Some((DROPIMAGE_COPY.0, "Copy to %1".into())));

        *handler.reply.borrow_mut() = Reply {
            effect: DropEffect::MOVE,
            description: Description {
                icon: DropIcon::Move,
                message: "Move to %1".into(),
                insert: "Docs".into(),
            },
        };
        effect = to_ole(all());
        // SAFETY: as above.
        unsafe { target.DragOver(MODIFIERKEYS_FLAGS(0), POINTL { x: 40, y: 30 }, &raw mut effect) }.expect("DragOver");
        assert_eq!(effect, DROPEFFECT_MOVE);
        let moved = Point { x: 40, y: 30 };
        assert!(matches!(handler.take().as_slice(), [Call::Over(drag)] if drag.at == moved));
        assert_eq!(words_on(&data), Some((DROPIMAGE_MOVE.0, "Move to %1".into())));

        // SAFETY: as above.
        unsafe { target.DragLeave() }.expect("DragLeave");
        assert_eq!(handler.take(), [Call::Leave]);
        assert_eq!(
            words_on(&data),
            Some((DROPIMAGE_INVALID.0, String::new())),
            "past the window, the source's own words again"
        );
    }

    #[test]
    fn a_move_tells_the_source_not_to_delete_what_moved() {
        let scratch = Scratch::new("move", &"moved.txt".into());
        let data = data_object(&scratch.file);
        let handler = Recorder::new(DropEffect::COPY, copy_to_docs());
        let target = target(Hwnd::from_raw(0), Box::new(handler.clone()), None);
        let at = POINTL { x: 5, y: 6 };
        let mut effect = to_ole(all());
        // SAFETY: called as OLE calls it, with a live data object and a valid pointer to the effects.
        unsafe { target.Drop(&data, MODIFIERKEYS_FLAGS(0), at, &raw mut effect) }.expect("Drop");
        assert_eq!(effect, DROPEFFECT_COPY, "a copy is said as it is");
        assert_eq!(number_on(&data, CFSTR_PERFORMEDDROPEFFECT), None);
        let calls = handler.take();
        let [Call::Dropped(files, _)] = calls.as_slice() else {
            panic!("unexpected calls: {calls:?}")
        };
        assert!(
            matches!(files.as_slice(), [only] if same(only, &scratch.file)),
            "{files:?}"
        );

        handler.reply.borrow_mut().effect = DropEffect::MOVE;
        effect = to_ole(all());
        // SAFETY: as above.
        unsafe { target.Drop(&data, MODIFIERKEYS_FLAGS(MK_SHIFT), at, &raw mut effect) }.expect("Drop");
        assert_eq!(effect, DROPEFFECT_NONE, "the source deletes nothing");
        assert_eq!(number_on(&data, CFSTR_PERFORMEDDROPEFFECT), Some(DROPEFFECT_NONE.0));
        assert_eq!(
            number_on(&data, CFSTR_LOGICALPERFORMEDDROPEFFECT),
            Some(DROPEFFECT_MOVE.0)
        );
    }

    #[test]
    fn a_name_with_an_unpaired_surrogate_arrives_as_it_is() {
        let name: Vec<u16> = "glint-drop-"
            .encode_utf16()
            .chain([0xD800])
            .chain(".txt".encode_utf16())
            .collect();
        let scratch = Scratch::new("surrogate", &OsString::from_wide(&name));
        let data = data_object(&scratch.file);
        let handler = Recorder::new(DropEffect::COPY, Description::default());
        let target = target(Hwnd::from_raw(0), Box::new(handler.clone()), None);
        let mut effect = to_ole(all());
        // SAFETY: called as OLE calls it, with a live data object and a valid pointer to the effects.
        unsafe { target.DragEnter(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &raw mut effect) }
            .expect("DragEnter");
        let calls = handler.take();
        let [Call::Enter(files, _)] = calls.as_slice() else {
            panic!("unexpected calls: {calls:?}")
        };
        // The folder can be named in its 8.3 form, so only the names are compared.
        assert!(
            matches!(files.as_slice(), [only] if only.file_name() == scratch.file.file_name()),
            "{files:?}"
        );
    }

    #[test]
    fn a_drag_without_data_reaches_the_handler_without_files() {
        let handler = Recorder::new(DropEffect::NONE, Description::default());
        let target = target(Hwnd::from_raw(0), Box::new(handler.clone()), None);
        let mut effect = to_ole(all());
        // SAFETY: called as OLE may call it, with no data object and a valid pointer to the effects.
        unsafe {
            target.DragEnter(
                None::<&IDataObject>,
                MODIFIERKEYS_FLAGS(0),
                POINTL::default(),
                &raw mut effect,
            )
        }
        .expect("DragEnter");
        assert_eq!(effect, DROPEFFECT_NONE);
        assert!(matches!(handler.take().as_slice(), [Call::Enter(files, _)] if files.is_empty()));
    }

    /// Takes no messages of its own.
    struct Quiet;

    impl Procedure for Quiet {
        fn handle(_: Hwnd, _: AppMessage, _: usize, _: isize) -> Option<isize> {
            None
        }
    }

    #[test]
    fn a_target_registers_on_a_window_and_comes_off_when_dropped() {
        // SAFETY: no pointers. OLE stays initialized on this test's thread until it ends.
        let _ = unsafe { OleInitialize(None) };
        let window = Window::hidden::<Quiet>("GlintWinTestDrop", "drop").expect("a hidden window");
        let registered = DropTarget::register(window.handle(), Recorder::new(DropEffect::NONE, Description::default()))
            .expect("the target registers");
        drop(registered);
        // SAFETY: Windows checks the handle.
        let revoked = unsafe { RevokeDragDrop(window.handle().get()) };
        assert_eq!(revoked.err().map(|error| error.code()), Some(DRAGDROP_E_NOTREGISTERED));
        assert!(
            DropTarget::register(
                Hwnd::from_raw(0x7FFF_0000),
                Recorder::new(DropEffect::NONE, Description::default())
            )
            .is_err()
        );
    }
}
