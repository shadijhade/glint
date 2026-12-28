//! Files dropped on a window of our own: a drop target that hands each of OLE's calls about a drag to a
//! [`DropHandler`], and puts the handler's words on the dragged picture ("Move to Documents") as File Explorer does.
//!
//! OLE calls the target on the thread that registered it and waits for each answer, so a handler answers at once.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use super::{Hwnd, Point};
use crate::clipboard::{Format, Promised, copy_of, dropped, global_copy};
use crate::com::OnThread;
use crate::error::{CallError, Named};
use crate::shell::device;
use crate::shell::drag::DropEffect;
use std::cell::{Cell, RefCell};
use std::mem::{ManuallyDrop, size_of};
use std::path::PathBuf;
use windows::Win32::Foundation::{HGLOBAL, POINT, POINTL};
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    CF_HDROP, DROPEFFECT, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, RegisterDragDrop,
    ReleaseStgMedium, RevokeDragDrop,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::{
    CLSID_DragDropHelper, DROPDESCRIPTION, DROPIMAGE_COPY, DROPIMAGE_INVALID, DROPIMAGE_LINK, DROPIMAGE_MOVE,
    DROPIMAGE_NONE, DROPIMAGETYPE, HDROP, IDropTargetHelper,
};
use windows::core::{Owned, Ref, create_instance, implement};

/// The bits of the right button and the modifier keys in the key state OLE passes (the windows crate leaves `MK_ALT`
/// out).
const MK_RBUTTON: u32 = 0x02;
const MK_SHIFT: u32 = 0x04;
const MK_CONTROL: u32 = 0x08;
const MK_ALT: u32 = 0x20;

/// The shell's name of the format in which a source asks for an effect (`CFSTR_PREFERREDDROPEFFECT`).
pub(crate) const PREFERRED_DROP_EFFECT: &str = "Preferred DropEffect";

/// The shell's names of the formats put on what is dragged (`CFSTR_DROPDESCRIPTION`, `CFSTR_PERFORMEDDROPEFFECT` and
/// `CFSTR_LOGICALPERFORMEDDROPEFFECT`).
const DROP_DESCRIPTION: &str = "DropDescription";
const PERFORMED_DROP_EFFECT: &str = "Performed DropEffect";
const LOGICAL_PERFORMED_DROP_EFFECT: &str = "Logical Performed DropEffect";

/// The modifier keys held during a drag.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Keys {
    /// Shift.
    pub shift: bool,
    /// Ctrl.
    pub control: bool,
    /// Alt.
    pub alt: bool,
}

/// One of OLE's calls about a drag over the window: where the pointer is, what is held, and what the source allows and
/// asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Drag {
    /// The pointer, on the screen.
    pub at: Point,
    /// The modifier keys held.
    pub keys: Keys,
    /// Whether the right button drags. File Explorer asks with a menu what such a drop does.
    pub right_button: bool,
    /// What the source lets a drop do.
    pub allowed: DropEffect,
    /// What the source asks a drop to do while no key says. [`DropEffect::NONE`] when it doesn't ask.
    pub preferred: DropEffect,
}

/// The icon beside the words on the dragged picture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DropIcon {
    /// The source's own picture and words (`DROPIMAGE_INVALID`).
    #[default]
    Source,
    /// Nothing can be dropped here.
    None,
    /// The items are copied.
    Copy,
    /// The items are moved.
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
    /// The icon beside the words.
    pub icon: DropIcon,
    /// The words, with `%1` standing for `insert`. Windows shows the first 259 UTF-16 units of each.
    pub message: String,
    /// What `%1` stands for, such as a folder's name.
    pub insert: String,
}

/// What a drop would do now, and what the dragged picture says about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reply {
    /// What a drop would do.
    pub effect: DropEffect,
    /// What the dragged picture says.
    pub description: Description,
}

/// What a window does with what is dragged over it. The target calls it on the thread that registered it, one call at
/// a time.
pub trait DropHandler {
    /// Something came over the window, carrying `files` (empty when it carries none). Files that the program has yet to
    /// make, as a picture in a web page, have no path: they are given by their names alone. What is on a phone has a path
    /// of [`device`]'s.
    fn enter(&self, files: Vec<PathBuf>, drag: Drag) -> Reply;

    /// The pointer moved over the window, or the keys changed.
    fn over(&self, drag: Drag) -> Reply;

    /// The drag left the window, or was cancelled.
    fn leave(&self);

    /// It was dropped, carrying `files`: what the drop does. A move is one the handler makes itself, so the source is
    /// told not to delete what it moved, as File Explorer tells it. Files without a path come from `promised`, in this call
    /// or as [`Promised::later`] says.
    fn dropped(&self, files: Vec<PathBuf>, promised: Option<Promised>, drag: Drag) -> DropEffect;
}

/// A drop target registered on a window, taken off the window when dropped.
#[derive(Debug)]
pub struct DropTarget {
    window: Hwnd,
    // Ours, so the target lives as long as this value even when OLE lets go of its own reference.
    _target: IDropTarget,
}

impl DropTarget {
    /// Makes `handler` the drop target of `window`, a window of this thread, in place of the target it had.
    /// The shell's picture of what is dragged goes with the drag when the shell can draw it. OLE must be
    /// initialized on this thread.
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
            preferred: Cell::new(DropEffect::NONE),
            right_button: Cell::new(false),
        }),
    }
    .into()
}

/// The drop target OLE calls while something is dragged over the window.
#[implement(IDropTarget, Agile = false)]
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
    /// What its source asks a drop to do.
    preferred: Cell<DropEffect>,
    /// Whether the right button drags it: a drop comes once the button is up, so its own key state doesn't say.
    right_button: Cell<bool>,
}

impl State {
    /// One of OLE's calls, as the handler gets it.
    fn drag(&self, pt: POINTL, keys: MODIFIERKEYS_FLAGS, allowed: DROPEFFECT) -> Drag {
        Drag {
            at: Point { x: pt.x, y: pt.y },
            keys: keys_of(keys),
            right_button: self.right_button.get(),
            allowed: DropEffect::from_ole(allowed),
            preferred: self.preferred.get(),
        }
    }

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

    /// Forgets what was dragged, the words put on it, and how it was dragged.
    fn forget(&self) {
        self.data.replace(None);
        self.said.replace(None);
        self.preferred.set(DropEffect::NONE);
        self.right_button.set(false);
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
        let (files, _) = data.map(carried).unwrap_or_default();
        *state.data.borrow_mut() = data.cloned();
        state.preferred.set(data.map_or(DropEffect::NONE, preferred));
        state.right_button.set(keys.0 & MK_RBUTTON != 0);
        let reply = state.handler.enter(files, state.drag(*pt, keys, allowed));
        state.describe(&reply.description);
        let chosen = reply.effect.to_ole();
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
        state.right_button.set(keys.0 & MK_RBUTTON != 0);
        let reply = state.handler.over(state.drag(*pt, keys, allowed));
        state.describe(&reply.description);
        let chosen = reply.effect.to_ole();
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
        let (files, promised) = data.map(carried).unwrap_or_default();
        let done = state.handler.dropped(files, promised, state.drag(*pt, keys, allowed));
        let chosen = done.to_ole();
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
                put_number(data, PERFORMED_DROP_EFFECT, DROPEFFECT_NONE.0);
                put_number(data, LOGICAL_PERFORMED_DROP_EFFECT, DROPEFFECT_MOVE.0);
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

/// The modifier keys in OLE's key state. The mouse buttons in it are left out.
fn keys_of(state: MODIFIERKEYS_FLAGS) -> Keys {
    Keys {
        shift: state.0 & MK_SHIFT != 0,
        control: state.0 & MK_CONTROL != 0,
        alt: state.0 & MK_ALT != 0,
    }
}

/// The files that `data` carries: by their paths, those on a phone among them ([`device`]), or by their names and with
/// what makes them when they have none yet.
fn carried(data: &IDataObject) -> (Vec<PathBuf>, Option<Promised>) {
    let mut paths = files(data);
    if paths.is_empty() {
        paths = device::paths_in(data);
    }
    if !paths.is_empty() {
        return (paths, None);
    }
    let promised = Promised::of(data.clone());
    let names = promised.names();
    let any = !names.is_empty();
    (names, any.then_some(promised))
}

/// The files `data` carries (`CF_HDROP`), as paths. Empty when it carries none, or hands them over in anything but
/// global memory.
fn files(data: &IDataObject) -> Vec<PathBuf> {
    let format = in_memory(CF_HDROP.0);
    // SAFETY: a method of a live data object, given a format that lives until the call returns.
    let Ok(mut medium) = (unsafe { data.GetData(&raw const format) }) else {
        return Vec::new();
    };
    let paths = global_block(&medium).map_or_else(Vec::new, |block| {
        // SAFETY: `global_block` checked that the medium is global memory and holds a block, the one GetData handed
        // out for `CF_HDROP`, which stays valid until the medium is released below.
        unsafe { dropped(HDROP(block.0)) }
    });
    // SAFETY: the medium GetData handed out, released once.
    unsafe { ReleaseStgMedium(&raw mut medium) };
    paths
}

/// What the source of `data` asks a drop to do. [`DropEffect::NONE`] when it doesn't say.
pub(crate) fn preferred(data: &IDataObject) -> DropEffect {
    number(data, PREFERRED_DROP_EFFECT).map_or(DropEffect::NONE, |bits| DropEffect::from_ole(DROPEFFECT(bits)))
}

/// The number `data` holds in the format registered as `name`.
fn number(data: &IDataObject, name: &str) -> Option<u32> {
    read(data, name)?.first_chunk().copied().map(u32::from_ne_bytes)
}

/// What `data` holds in the format registered as `name`. `None` when it has nothing there, or hands it over in anything
/// but global memory.
pub(crate) fn read(data: &IDataObject, name: &str) -> Option<Vec<u8>> {
    let format = in_memory(u16::try_from(Format::registered(name).ok()?.0).ok()?);
    // SAFETY: a method of a live data object, given a format that lives until the call returns.
    let mut medium = unsafe { data.GetData(&raw const format) }.ok()?;
    let bytes = global_block(&medium).and_then(|block| {
        // SAFETY: `global_block` checked that the medium is global memory and holds a block, which stays valid until the
        // medium is released below.
        unsafe { copy_of(block) }
    });
    // SAFETY: the medium GetData handed out, released once.
    unsafe { ReleaseStgMedium(&raw mut medium) };
    bytes
}

/// The memory block of a medium in global memory. `None` for a medium without one, or of another kind: a data object
/// may answer with a stream or a file whatever kind it was asked for.
pub(crate) fn global_block(medium: &STGMEDIUM) -> Option<HGLOBAL> {
    if medium.tymed != TYMED_HGLOBAL.0 as u32 {
        return None;
    }
    // SAFETY: the medium is global memory, checked above, so `hGlobal` is the member of the union that is set.
    let block = unsafe { medium.u.hGlobal };
    (!block.is_invalid()).then_some(block)
}

/// Format `format` of data in global memory, for its whole content.
pub(crate) fn in_memory(format: u16) -> FORMATETC {
    FORMATETC {
        cfFormat: format,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

/// Hands `data` `bytes` in the format registered as `name`. The data object keeps the memory once it takes it.
fn put(data: &IDataObject, name: &str, bytes: &[u8]) {
    // Registered formats are numbered 0xC000 to 0xFFFF.
    let Some(id) = Format::registered(name)
        .ok()
        .and_then(|format| u16::try_from(format.0).ok())
    else {
        return;
    };
    let Ok(block) = global_copy(bytes) else {
        return;
    };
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
pub(crate) fn put_number(data: &IDataObject, name: &str, value: u32) {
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
    put(data, DROP_DESCRIPTION, bytes);
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use crate::clipboard::files_block;
    use crate::clipboard::testing::dragged;
    use crate::message::{AppMessage, Procedure, Window};
    use crate::shell::ShellItems;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt as _;
    use std::path::Path;
    use std::rc::Rc;
    use windows::Win32::Foundation::{DRAGDROP_E_NOTREGISTERED, E_NOTIMPL, E_OUTOFMEMORY};
    use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
    use windows::Win32::System::Com::{
        IAdviseSink, IAgileObject, IBindCtx, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, TYMED_GDI,
    };
    use windows::Win32::System::Ole::{DROPEFFECT_COPY, OleInitialize};
    use windows::Win32::UI::Shell::{
        BHID_DataObject, CFSTR_DROPDESCRIPTION, CFSTR_LOGICALPERFORMEDDROPEFFECT, CFSTR_PERFORMEDDROPEFFECT,
        CFSTR_PREFERREDDROPEFFECT,
    };
    use windows::core::{BOOL, HRESULT, Interface};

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
        /// What came with the drop, for files without a path.
        promised: Rc<RefCell<Option<Promised>>>,
    }

    impl Recorder {
        fn new(effect: DropEffect, description: Description) -> Self {
            Self {
                calls: Rc::default(),
                reply: Rc::new(RefCell::new(Reply { effect, description })),
                promised: Rc::default(),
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

        fn dropped(&self, files: Vec<PathBuf>, promised: Option<Promised>, drag: Drag) -> DropEffect {
            self.promised.replace(promised);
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

    /// The icon and the words of the description on `data`.
    fn words_on(data: &IDataObject) -> Option<(i32, String)> {
        let bytes = read(data, DROP_DESCRIPTION)?;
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
    fn the_drop_target_is_not_agile() {
        // It answers only on the thread that registered it (`OnThread`), so OLE must marshal calls to
        // it rather than call it from another apartment.
        let target = target(
            Hwnd::from_raw(0x7FFF_0000),
            Box::new(Recorder::new(DropEffect::COPY, copy_to_docs())),
            None,
        );
        assert!(
            target.cast::<IAgileObject>().is_err(),
            "the target answers no IAgileObject"
        );
    }

    #[test]
    fn keys_come_from_oles_bits() {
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
    }

    #[test]
    fn a_drag_reaches_the_handler_and_its_words_go_on_what_is_dragged() {
        let scratch = Scratch::new("words", &"dragged.txt".into());
        let data = data_object(&scratch.file);
        let handler = Recorder::new(DropEffect::COPY, copy_to_docs());
        let target = target(Hwnd::from_raw(0), Box::new(handler.clone()), None);
        let mut effect = all().to_ole();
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
                right_button: false,
                allowed: all(),
                preferred: DropEffect::NONE,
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
        effect = all().to_ole();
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
        let mut effect = all().to_ole();
        // SAFETY: called as OLE calls it, with a live data object and a valid pointer to the effects.
        unsafe { target.Drop(&data, MODIFIERKEYS_FLAGS(0), at, &raw mut effect) }.expect("Drop");
        assert_eq!(effect, DROPEFFECT_COPY, "a copy is said as it is");
        assert_eq!(number(&data, PERFORMED_DROP_EFFECT), None);
        let calls = handler.take();
        let [Call::Dropped(files, _)] = calls.as_slice() else {
            panic!("unexpected calls: {calls:?}")
        };
        assert!(
            matches!(files.as_slice(), [only] if same(only, &scratch.file)),
            "{files:?}"
        );

        handler.reply.borrow_mut().effect = DropEffect::MOVE;
        effect = all().to_ole();
        // SAFETY: as above.
        unsafe { target.Drop(&data, MODIFIERKEYS_FLAGS(MK_SHIFT), at, &raw mut effect) }.expect("Drop");
        assert_eq!(effect, DROPEFFECT_NONE, "the source deletes nothing");
        assert_eq!(number(&data, PERFORMED_DROP_EFFECT), Some(DROPEFFECT_NONE.0));
        assert_eq!(number(&data, LOGICAL_PERFORMED_DROP_EFFECT), Some(DROPEFFECT_MOVE.0));
    }

    #[test]
    fn the_format_names_are_the_shells() {
        let shells = [
            CFSTR_DROPDESCRIPTION,
            CFSTR_PREFERREDDROPEFFECT,
            CFSTR_PERFORMEDDROPEFFECT,
            CFSTR_LOGICALPERFORMEDDROPEFFECT,
        ]
        // SAFETY: the shell's constant names, which end in a NUL.
        .map(|name| unsafe { name.to_string() }.ok());
        let ours = [
            DROP_DESCRIPTION,
            PREFERRED_DROP_EFFECT,
            PERFORMED_DROP_EFFECT,
            LOGICAL_PERFORMED_DROP_EFFECT,
        ];
        assert_eq!(shells, ours.map(|name| Some(name.to_owned())));
    }

    #[test]
    fn what_the_source_asks_for_and_the_button_that_drags_are_told_until_the_drop() {
        let scratch = Scratch::new("asked", &"asked.txt".into());
        let data = data_object(&scratch.file);
        put_number(&data, PREFERRED_DROP_EFFECT, DROPEFFECT_COPY.0);
        let handler = Recorder::new(DropEffect::COPY, Description::default());
        let target = target(Hwnd::from_raw(0), Box::new(handler.clone()), None);
        let (right, up) = (MODIFIERKEYS_FLAGS(MK_RBUTTON), MODIFIERKEYS_FLAGS(0));
        let mut effect = all().to_ole();
        // SAFETY: called as OLE calls it, with a live data object and a valid pointer to the effects.
        unsafe { target.DragEnter(&data, right, POINTL::default(), &raw mut effect) }.expect("DragEnter");
        effect = all().to_ole();
        // SAFETY: as above.
        unsafe { target.DragOver(right, POINTL::default(), &raw mut effect) }.expect("DragOver");
        effect = all().to_ole();
        // The button is up by the time of the drop.
        // SAFETY: as above.
        unsafe { target.Drop(&data, up, POINTL::default(), &raw mut effect) }.expect("Drop");
        let calls = handler.take();
        let [Call::Enter(_, entered), Call::Over(over), Call::Dropped(_, dropped)] = calls.as_slice() else {
            panic!("unexpected calls: {calls:?}")
        };
        for drag in [entered, over, dropped] {
            assert_eq!((drag.preferred, drag.right_button), (DropEffect::COPY, true));
        }
        // The next drag, with the left button and a source that asks for nothing, starts anew.
        let plain = data_object(&scratch.file);
        effect = all().to_ole();
        // SAFETY: as above.
        unsafe { target.DragEnter(&plain, up, POINTL::default(), &raw mut effect) }.expect("DragEnter");
        assert!(
            matches!(handler.take().as_slice(), [Call::Enter(_, drag)] if drag.preferred == DropEffect::NONE && !drag.right_button)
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
        let mut effect = all().to_ole();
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
        let mut effect = all().to_ole();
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

    #[test]
    fn files_without_a_path_reach_the_handler_by_their_names_with_what_makes_them() {
        crate::com::ole().expect("OLE on this thread");
        let (data, _) = dragged(
            &[("Trip", None), ("Trip\\a.txt", Some(b"one")), ("b.txt", Some(b"two"))],
            false,
        );
        let handler = Recorder::new(DropEffect::COPY, copy_to_docs());
        let target = target(Hwnd::from_raw(0), Box::new(handler.clone()), None);
        let mut effect = all().to_ole();
        // SAFETY: called as OLE calls it, with a live data object and a valid pointer to the effects.
        unsafe {
            target
                .DragEnter(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &raw mut effect)
                .expect("DragEnter");
            target
                .Drop(&data, MODIFIERKEYS_FLAGS(0), POINTL::default(), &raw mut effect)
                .expect("Drop");
        }
        let names = ["Trip", "b.txt"].map(PathBuf::from);
        assert!(
            matches!(handler.take().as_slice(), [Call::Enter(over, _), Call::Dropped(dropped, _)]
                if *over == names && *dropped == names)
        );
        let promised = handler.promised.take().expect("what makes them");
        let mut text = String::new();
        let mut file = promised.open(2).expect("the last of them");
        std::io::Read::read_to_string(&mut file, &mut text).expect("its text");
        assert_eq!(text, "two");
        assert_eq!(effect, DROPEFFECT_COPY, "the program keeps what it has");
    }

    /// A data object that answers with a medium of kind `tymed` whose handle is a `CF_HDROP` block of `files`, or no
    /// block for `None`.
    #[implement(IDataObject)]
    struct Answering {
        tymed: u32,
        files: Option<Vec<PathBuf>>,
    }

    impl IDataObject_Impl for Answering_Impl {
        fn GetData(&self, _: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
            let Some(files) = &self.files else {
                return Ok(STGMEDIUM {
                    tymed: self.tymed,
                    u: STGMEDIUM_0 {
                        hGlobal: HGLOBAL::default(),
                    },
                    pUnkForRelease: ManuallyDrop::new(None),
                });
            };
            let block = global_copy(&files_block(files)).map_err(|_| windows::core::Error::from(E_OUTOFMEMORY))?;
            // The stream frees the block when ReleaseStgMedium releases it, whatever the medium's kind.
            // SAFETY: a movable block, which nothing else frees once the stream has it.
            let owner = unsafe { CreateStreamOnHGlobal(*block, true) }?;
            Ok(STGMEDIUM {
                tymed: self.tymed,
                u: STGMEDIUM_0 {
                    hGlobal: Owned::into_raw(block),
                },
                pUnkForRelease: ManuallyDrop::new(Some(owner.into())),
            })
        }

        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn QueryGetData(&self, _: *const FORMATETC) -> HRESULT {
            E_NOTIMPL
        }

        fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
            E_NOTIMPL
        }

        fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumFormatEtc(&self, _: u32) -> windows::core::Result<IEnumFORMATETC> {
            Err(E_NOTIMPL.into())
        }

        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> windows::core::Result<u32> {
            Err(E_NOTIMPL.into())
        }

        fn DUnadvise(&self, _: u32) -> windows::core::Result<()> {
            Err(E_NOTIMPL.into())
        }

        fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> {
            Err(E_NOTIMPL.into())
        }
    }

    #[test]
    fn files_are_read_only_from_a_block_in_global_memory() {
        let paths = vec![PathBuf::from(r"C:\Studio\dropped.txt")];
        let global: IDataObject = Answering {
            tymed: TYMED_HGLOBAL.0 as u32,
            files: Some(paths.clone()),
        }
        .into();
        assert_eq!(files(&global), paths);
        // The same block in a medium that says it is GDI, which a reader that skipped the kind would list.
        let other: IDataObject = Answering {
            tymed: TYMED_GDI.0 as u32,
            files: Some(paths),
        }
        .into();
        assert_eq!(files(&other), Vec::<PathBuf>::new());
        let empty: IDataObject = Answering {
            tymed: TYMED_HGLOBAL.0 as u32,
            files: None,
        }
        .into();
        assert_eq!(files(&empty), Vec::<PathBuf>::new());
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
