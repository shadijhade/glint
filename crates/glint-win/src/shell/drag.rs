//! Dragging the shell's items out of a window, with a picture under the pointer, and dropping them on another item.

use super::ShellItems;
use crate::error::{CallError, Named};
use crate::gdi::Surface;
use crate::window::Hwnd;
use std::ops::BitOr;
use windows::Win32::Foundation::{COLORREF, E_NOTIMPL, POINT, POINTL, SIZE};
use windows::Win32::System::Com::{IBindCtx, IDataObject};
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropSource, IDropTarget,
};
use windows::Win32::System::SystemServices::MK_LBUTTON;
use windows::Win32::UI::Shell::{
    BHID_DataObject, BHID_SFUIObject, DSH_ALLOWDROPDESCRIPTIONTEXT, IDragSourceHelper2, SHDRAGIMAGE, SHDoDragDrop,
};
use windows::core::{GUID, create_instance};

/// The shell's drag-and-drop helper (`CLSID_DragDropHelper`).
const CLSID_DRAG_DROP_HELPER: GUID = GUID::from_u128(0x4657278a_411b_11d2_839a_00c04fd918d0);

/// OLE's bits for the effects a drop can have.
const EFFECTS: u32 = DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | DROPEFFECT_LINK.0;

/// What a drop may do with the dragged items, or what it did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropEffect(DROPEFFECT);

impl DropEffect {
    /// Nothing, as when the drag was cancelled.
    pub const NONE: Self = Self(DROPEFFECT_NONE);
    /// The items are copied.
    pub const COPY: Self = Self(DROPEFFECT_COPY);
    /// The items are moved.
    pub const MOVE: Self = Self(DROPEFFECT_MOVE);
    /// Shortcuts to the items are made.
    pub const LINK: Self = Self(DROPEFFECT_LINK);

    /// Whether `self` has all of `other`.
    #[must_use]
    pub fn contains(self, other: Self) -> bool {
        self.0.0 & other.0.0 == other.0.0
    }

    /// The effects in OLE's `bits`. The other bits, such as scrolling, are left out.
    pub(crate) fn from_ole(bits: DROPEFFECT) -> Self {
        Self(DROPEFFECT(bits.0 & EFFECTS))
    }

    /// OLE's bits for the effects.
    pub(crate) fn to_ole(self) -> DROPEFFECT {
        DROPEFFECT(self.0.0 & EFFECTS)
    }
}

impl BitOr for DropEffect {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// A square picture to show under the pointer during a drag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DragPicture {
    /// The length of each side, in pixels.
    pub side: u16,
    /// Each pixel as blue, green, red and alpha, the colors premultiplied by the alpha, row by row from the top. Pixels
    /// past the square are left out, and missing ones are clear.
    pub pixels: Vec<u8>,
    /// Where the pointer is on the picture, from its top left corner.
    pub pointer: (i32, i32),
}

/// The data of items to drag, in every format File Explorer offers for them (files, shell IDs and more).
#[derive(Clone, Debug)]
pub struct DataObject(IDataObject);

impl DataObject {
    /// The data of `items`, as the shell makes it.
    ///
    /// # Errors
    ///
    /// When the shell can't make it.
    pub fn of(items: &ShellItems) -> Result<Self, CallError> {
        // SAFETY: a method of a live array, with no bind context and the id of a handler.
        unsafe { items.get().BindToHandler(None::<&IBindCtx>, &BHID_DataObject) }
            .map(Self)
            .named("IShellItemArray::BindToHandler")
    }

    /// The data as windows-rs takes it.
    pub(super) fn get(&self) -> &IDataObject {
        &self.0
    }

    /// Has the shell's drag-and-drop helper show `picture` under the pointer while the data is dragged, with the
    /// target's description of the drop ("Move to Documents") beside it. Without the helper the drag shows no picture.
    pub fn show_picture(&self, picture: &DragPicture) {
        let Ok(helper) = create_instance::<IDragSourceHelper2>(&CLSID_DRAG_DROP_HELPER) else {
            return;
        };
        // A helper that won't show descriptions still shows the picture.
        // SAFETY: a method of the helper, with flags by value.
        let _ = unsafe { helper.SetFlags(DSH_ALLOWDROPDESCRIPTIONTEXT.0 as u32) };
        let Ok(mut surface) = Surface::new(picture.side) else {
            return;
        };
        for (to, from) in surface.pixels_mut().iter_mut().zip(&picture.pixels) {
            *to = *from;
        }
        let side = i32::from(picture.side);
        let image = SHDRAGIMAGE {
            sizeDragImage: SIZE { cx: side, cy: side },
            ptOffset: POINT {
                x: picture.pointer.0,
                y: picture.pointer.1,
            },
            hbmpDragImage: surface.bitmap(),
            crColorKey: COLORREF(0xFF00_FF00),
        };
        // SAFETY: a method of the helper, given a picture whose bitmap is alive and the live data object.
        if unsafe { helper.InitializeFromBitmap(&raw const image, &self.0) }.is_ok() {
            // The helper owns the bitmap now.
            let _ = surface.into_bitmap();
        }
    }

    /// Drags the data out of `owner` until it is dropped, the drop target choosing among `allowed`. What the target
    /// did is [`DropEffect::NONE`] when the drag was cancelled.
    ///
    /// # Errors
    ///
    /// When the drag fails.
    pub fn drag(&self, owner: Option<Hwnd>, allowed: DropEffect) -> Result<DropEffect, CallError> {
        // SAFETY: Windows checks the handle, the data object is alive, and with no drop source the shell uses its own.
        unsafe { SHDoDragDrop(owner.map(Hwnd::get), &self.0, None::<&IDropSource>, allowed.0) }
            .map(DropEffect)
            .named("SHDoDragDrop")
    }

    /// Drops the data on `target`, as File Explorer does: a program, or a shortcut to one, opens the files. The thread
    /// needs OLE ([`com::ole`](crate::com::ole)), and has to go on handling its messages after it, as what takes the
    /// files may still use it.
    ///
    /// # Errors
    ///
    /// When `target` takes no files, or fails to.
    pub fn drop_on(&self, target: &ShellItems) -> Result<(), CallError> {
        // SAFETY: a method of a live array, with no bind context and the id of a handler.
        let target: IDropTarget = unsafe { target.get().BindToHandler(None::<&IBindCtx>, &BHID_SFUIObject) }
            .named("IShellItemArray::BindToHandler")?;
        let (keys, at) = (MK_LBUTTON, POINTL::default());
        let mut effect = DROPEFFECT(EFFECTS);
        // SAFETY: a method of a live target, given the live data object and an effect that lives until it returns.
        unsafe { target.DragEnter(&self.0, keys, at, &raw mut effect) }.named("IDropTarget::DragEnter")?;
        if effect == DROPEFFECT_NONE {
            // SAFETY: a method of the live target, which the drag is over.
            let _ = unsafe { target.DragLeave() };
            return Err(E_NOTIMPL.into()).named("IDropTarget::DragEnter");
        }
        effect = DROPEFFECT(EFFECTS);
        // SAFETY: as for `DragEnter`.
        unsafe { target.Drop(&self.0, keys, at, &raw mut effect) }.named("IDropTarget::Drop")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{com, desktop, message};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};
    use windows::Win32::System::Ole::DROPEFFECT_SCROLL;

    /// A script takes files as a program does, and can say which it got.
    #[test]
    fn a_script_starts_with_the_files_dropped_on_it() {
        let folder = std::env::temp_dir().join(format!("glint-win-drop-on-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("a scratch folder");
        let (script, got) = (folder.join("take it.cmd"), folder.join("got.txt"));
        let lines = "@>\"%~dp0new.txt\" echo \"%~nx1\" \"%~nx2\"\r\n@ren \"%~dp0new.txt\" got.txt\r\n";
        std::fs::write(&script, lines).expect("the script");
        let files = [folder.join("a & b.txt"), folder.join("c.txt")];
        for file in &files {
            std::fs::write(file, "x").expect("a file");
        }
        let (dropped, plain) = (files.to_vec(), vec![files[0].clone()]);
        let answers = std::thread::spawn(move || {
            // The script's console opens where nobody sees it.
            let _unseen = desktop::leave_the_screen();
            com::ole().expect("OLE starts");
            let items = |paths: &[PathBuf]| ShellItems::from_paths(paths).expect("the shell finds them");
            let data = DataObject::of(&items(&dropped)).expect("their data");
            let refused = data.drop_on(&items(&plain));
            let taken = data.drop_on(&items(&[script]));
            let since = Instant::now();
            while !got.exists() && since.elapsed() < Duration::from_secs(20) {
                message::pump();
                std::thread::sleep(Duration::from_millis(20));
            }
            (refused.is_err(), taken, std::fs::read_to_string(&got))
        });
        let (refused, taken, got) = answers.join().expect("the thread ends");
        let _ = std::fs::remove_dir_all(&folder);
        assert!(refused, "a text file takes nothing");
        taken.expect("the script takes them");
        let got = got.expect("the script ran");
        assert!(got.contains("\"a & b.txt\"") && got.contains("\"c.txt\""), "{got}");
    }

    #[test]
    fn effects_combine_and_are_found_in_a_combination() {
        let any = DropEffect::COPY | DropEffect::MOVE | DropEffect::LINK;
        assert_eq!(any.0, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK);
        assert!(any.contains(DropEffect::MOVE) && any.contains(DropEffect::COPY | DropEffect::LINK));
        assert!(!DropEffect::COPY.contains(DropEffect::MOVE));
        assert!(!DropEffect::NONE.contains(DropEffect::COPY));
    }

    #[test]
    fn oles_bits_become_effects_and_back() {
        let ole = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
        let any = DropEffect::COPY | DropEffect::MOVE | DropEffect::LINK;
        assert_eq!(
            DropEffect::from_ole(ole | DROPEFFECT_SCROLL),
            any,
            "scrolling isn't an effect"
        );
        assert_eq!(any.to_ole(), ole);
        assert_eq!(DropEffect::from_ole(DROPEFFECT_MOVE), DropEffect::MOVE);
        assert_eq!(DropEffect::NONE.to_ole(), DROPEFFECT_NONE);
    }
}
