//! Icons that Windows loads once and shares, and icons drawn here, which are destroyed when dropped.

use crate::error::{CallError, Named};
use crate::gdi::{Coverage, Surface};
use std::ffi::c_void;
use windows::Win32::Graphics::Gdi::CreateBitmap;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, GetSystemMetrics, HICON, ICONINFO, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED,
    LoadIconW, LoadImageW, SM_CXSMICON, SM_CYSMICON,
};
use windows::core::{Owned, PCWSTR};

/// An icon that Windows loads once and keeps for the rest of the run, so it is never destroyed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SharedIcon(isize);

impl SharedIcon {
    /// Icon resource `id` of this program's file, at the size of a small icon.
    ///
    /// # Errors
    ///
    /// When the file has no such icon.
    pub fn small_resource(id: u16) -> Result<Self, CallError> {
        // SAFETY: no arguments. The handle of the program's own module is never released.
        let module = unsafe { GetModuleHandleW(None) }.named("GetModuleHandleW")?;
        // SAFETY: the resource's id stands in for its name, as Windows allows (MAKEINTRESOURCE). With LR_SHARED,
        // Windows keeps the icon, which is never destroyed.
        let icon = unsafe {
            LoadImageW(
                Some(module.into()),
                PCWSTR(std::ptr::without_provenance(usize::from(id))),
                IMAGE_ICON,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_DEFAULTCOLOR | LR_SHARED,
            )
        }
        .named("LoadImageW")?;
        Ok(Self(icon.0 as isize))
    }

    /// Windows' stock icon for a program.
    ///
    /// # Errors
    ///
    /// When Windows won't load it.
    pub fn application() -> Result<Self, CallError> {
        // SAFETY: a stock icon, which Windows shares and never needs released.
        let icon = unsafe { LoadIconW(None, IDI_APPLICATION) }.named("LoadIconW")?;
        Ok(Self(icon.0 as isize))
    }

    /// The icon as windows-rs takes it.
    pub(crate) fn get(self) -> HICON {
        HICON(self.0 as *mut c_void)
    }
}

/// An icon made here, destroyed when dropped.
#[derive(Debug)]
pub struct Icon(Owned<HICON>);

impl Icon {
    /// An icon of one color, `color` (0xRRGGBB), as opaque in each pixel as `coverage` says.
    ///
    /// # Errors
    ///
    /// When GDI can't make the icon or its bitmaps.
    pub fn tinted(coverage: &Coverage, color: u32) -> Result<Self, CallError> {
        let [blue, green, red, _] = color.to_le_bytes();
        let size = i32::from(coverage.size());
        let mut colors = Surface::new(coverage.size())?;
        for (pixel, &alpha) in colors
            .pixels_mut()
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(coverage.alpha())
        {
            *pixel = [blue, green, red, alpha];
        }
        // SAFETY: plain values. Without bits the mask's pixels are undefined, and an icon with an alpha channel doesn't
        // read them.
        let mask = unsafe { CreateBitmap(size, size, 1, 1, None) };
        if mask.is_invalid() {
            return Err(CallError::last("CreateBitmap"));
        }
        // SAFETY: a bitmap just made, which nothing else owns or deletes.
        let mask = unsafe { Owned::new(mask) };
        let info = ICONINFO {
            fIcon: true.into(),
            hbmMask: *mask,
            hbmColor: colors.bitmap(),
            ..Default::default()
        };
        // SAFETY: the record and both bitmaps are alive for the call, which copies the bitmaps.
        let icon = unsafe { CreateIconIndirect(&raw const info) }.named("CreateIconIndirect")?;
        // SAFETY: an icon just made, which nothing else owns or destroys.
        Ok(Self(unsafe { Owned::new(icon) }))
    }

    /// The icon as windows-rs takes it.
    pub(crate) fn get(&self) -> HICON {
        *self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stock_icon_loads_and_a_missing_resource_does_not() {
        let stock = SharedIcon::application().expect("Windows' stock icon");
        assert_eq!(SharedIcon::application().ok(), Some(stock), "shared, so loaded once");
        // A test program has no icon resources.
        assert!(SharedIcon::small_resource(1).is_err());
    }

    #[test]
    fn a_glyph_becomes_an_icon_of_its_size() {
        let coverage = crate::gdi::tests::square(16);
        let icon = Icon::tinted(&coverage, 0x0012_3456).expect("an icon");
        assert!(!icon.get().is_invalid());
    }
}
