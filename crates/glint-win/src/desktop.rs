//! The desktop: its wallpaper, and whether what is inside windows animates.

use crate::error::{CallError, Named};
use crate::registry;
use crate::text::wide;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};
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

/// The picture that is the desktop wallpaper, if there is one.
#[must_use]
pub fn wallpaper() -> Option<PathBuf> {
    let value = registry::get(r"Control Panel\Desktop", "WallPaper")?;
    let (units, _) = value.data.as_chunks::<2>();
    let units = units.iter().map(|&unit| u16::from_le_bytes(unit));
    let path: Vec<u16> = units.take_while(|&unit| unit != 0).collect();
    (!path.is_empty()).then(|| OsString::from_wide(&path).into())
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

/// Whether Windows asks programs to show things that are seen through: its "Transparency effects" setting is on, and no
/// contrast theme is.
#[must_use]
pub fn transparency_effects() -> bool {
    /// The bit of the flags that says that a contrast theme is on (`HCF_HIGHCONTRASTON`).
    const CONTRAST_ON: u32 = 1;
    let personal = registry::get(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "EnableTransparency",
    );
    let is_off = personal.is_some_and(|value| value.data.iter().all(|&byte| byte == 0));
    let contrast = registry::get(r"Control Panel\Accessibility\HighContrast", "Flags").is_some_and(|value| {
        let (units, _) = value.data.as_chunks::<2>();
        let units: Vec<u16> = units.iter().map(|&unit| u16::from_le_bytes(unit)).collect();
        let flags = String::from_utf16(&units).unwrap_or_default();
        let flags = flags.trim_end_matches('\0').parse::<u32>();
        flags.is_ok_and(|flags| flags & CONTRAST_ON != 0)
    });
    !is_off && !contrast
}

/// A desktop that nobody sees ([`leave_the_screen`]).
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug)]
pub struct Unseen(isize);

#[cfg(any(test, feature = "test-support"))]
impl Unseen {
    /// Moves the calling thread to the desktop too. The thread has no window yet, and stays there until it ends.
    ///
    /// # Panics
    ///
    /// When Windows refuses the move.
    pub fn join(self) {
        use windows::Win32::System::StationsAndDesktops::{HDESK, SetThreadDesktop};
        // SAFETY: a desktop that `leave_the_screen` opened, whose handle is never closed.
        unsafe { SetThreadDesktop(HDESK(self.0 as *mut _)) }.expect("the thread moves to the desktop");
    }

    /// What the desktop is called, for a process that is to be started on it.
    ///
    /// # Panics
    ///
    /// When Windows can't say.
    #[cfg(test)]
    pub(crate) fn name(self) -> OsString {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::StationsAndDesktops::{GetUserObjectInformationW, UOI_NAME};

        let mut name = [0_u16; 128];
        // SAFETY: a desktop that `leave_the_screen` opened, and room for a name of the size given, in bytes, which the
        // call fills.
        unsafe {
            GetUserObjectInformationW(
                HANDLE(self.0 as *mut _),
                UOI_NAME,
                Some(name.as_mut_ptr().cast()),
                glint_num::size_u32::<[u16; 128]>(),
                None,
            )
        }
        .expect("what the desktop is called");
        let units = name.iter().take_while(|&&unit| unit != 0).count();
        OsString::from_wide(&name[..units])
    }
}

/// Moves the calling thread to a desktop of its own, for a test that shows windows or menus: nobody sees them there, and
/// no pointer is over them. The thread has no window yet, and stays there until it ends. Another thread of the test can
/// [`join`](Unseen::join) it there.
///
/// # Panics
///
/// When Windows refuses the desktop or the move.
#[cfg(any(test, feature = "test-support"))]
pub fn leave_the_screen() -> Unseen {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows::Win32::Foundation::GENERIC_ALL;
    use windows::Win32::System::StationsAndDesktops::{CreateDesktopW, DESKTOP_CONTROL_FLAGS};
    use windows::core::HSTRING;

    /// How many there were: a desktop that another thread is just leaving can't be opened, so each has its own name.
    static DESKTOPS: AtomicUsize = AtomicUsize::new(0);
    let name = format!(
        "GlintTest{}-{}",
        std::process::id(),
        DESKTOPS.fetch_add(1, Ordering::Relaxed)
    );
    // SAFETY: a name that lives until the call returns, and no device, mode or security attributes.
    let desktop = unsafe {
        CreateDesktopW(
            &HSTRING::from(name),
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            GENERIC_ALL.0,
            None,
        )
    }
    .expect("a desktop");
    let desktop = Unseen(desktop.0 as isize);
    desktop.join();
    desktop
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_says_whether_animation_effects_are_on() {
        assert!(animation_effects().is_ok());
    }
}
