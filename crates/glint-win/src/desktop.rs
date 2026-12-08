//! The desktop: its wallpaper.

use crate::error::{CallError, Named};
use crate::text::wide;
use std::path::Path;
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
};

/// Sets the picture at `path` as the desktop wallpaper, kept for later sign-ins and announced to other apps.
///
/// # Errors
///
/// When Windows doesn't take it.
pub fn set_wallpaper(path: &Path) -> Result<(), CallError> {
    let wide: Vec<u16> = wide(path);
    // SAFETY: `wide` ends in a NUL and outlives the call, which only reads it for this action (the `*mut` is the
    // parameter's type).
    unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr().cast_mut().cast()),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    }
    .named("SystemParametersInfoW")
}
