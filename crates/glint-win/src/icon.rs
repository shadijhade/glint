//! Icons that Windows loads once and shares.

use crate::error::{CallError, Named};
use std::ffi::c_void;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, LR_SHARED, LoadIconW, LoadImageW,
    SM_CXSMICON, SM_CYSMICON,
};
use windows::core::PCWSTR;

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
}
