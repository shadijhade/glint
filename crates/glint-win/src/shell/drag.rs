//! Dragging the shell's items out of a window, with a picture under the pointer.

use super::ShellItems;
use crate::error::{CallError, Named};
use crate::gdi::Surface;
use crate::window::Hwnd;
use std::ops::BitOr;
use windows::Win32::Foundation::{COLORREF, POINT, SIZE};
use windows::Win32::System::Com::{IBindCtx, IDataObject};
use windows::Win32::System::Ole::{
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE, IDropSource,
};
use windows::Win32::UI::Shell::{
    BHID_DataObject, DSH_ALLOWDROPDESCRIPTIONTEXT, IDragSourceHelper2, SHDRAGIMAGE, SHDoDragDrop,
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Ole::DROPEFFECT_SCROLL;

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
