//! The desktop: its wallpaper, and whether what is inside windows animates.

use crate::error::{CallError, Named};
use crate::text::wide;
use std::path::Path;
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::BOOL;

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

/// Whether Windows' "Animation effects" setting is on, which asks programs to animate what is inside their windows.
///
/// # Errors
///
/// When Windows can't say.
pub fn animation_effects() -> Result<bool, CallError> {
    let mut on = BOOL(1);
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL through the pointer, which points at `on`.
    unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .named("SystemParametersInfoW")?;
    Ok(on.as_bool())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_says_whether_animation_effects_are_on() {
        assert!(animation_effects().is_ok());
    }
}
