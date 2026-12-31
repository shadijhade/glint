//! The desktop: its wallpaper, whether what is inside windows animates, and whether a screen reader reads them out.

use crate::error::{CallError, Named};
use crate::registry;
use crate::text::wide;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt as _;
use std::path::{Path, PathBuf};
use windows::Win32::UI::WindowsAndMessaging::{
    SPI_GETCLIENTAREAANIMATION, SPI_GETSCREENREADER, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE,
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

/// Whether a screen reader has said that it runs, as Narrator, NVDA and JAWS do.
#[must_use]
pub fn has_screen_reader() -> bool {
    let mut on = BOOL(0);
    // SAFETY: SPI_GETSCREENREADER writes one BOOL through the pointer, which points at `on`.
    let answered = unsafe {
        SystemParametersInfoW(
            SPI_GETSCREENREADER,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    answered.is_ok() && on.as_bool()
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
    fn name(self) -> OsString {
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

/// Runs `test`, one of this program's tests that run only when asked for, in a process of its own that is started on
/// a desktop that nobody sees: what it shows is there, whichever of its threads does, and so is what the processes show
/// that it starts. For such a process Windows reads a window there as it reads one on the screen. For a thread that only
/// moved there ([`leave_the_screen`]) it reads the tree in a dialog through an older interface, which says other things.
///
/// # Panics
///
/// When the process can't be started, takes too long, or its test fails: with what it printed.
#[cfg(any(test, feature = "test-support"))]
pub fn unseen(test: &str) {
    use crate::job_objects::Job;
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{
        CREATE_NO_WINDOW, CreateProcessW, GetExitCodeProcess, PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOW,
        WaitForSingleObject,
    };
    use windows::core::{PCWSTR, PWSTR};

    /// How long the process has, in milliseconds: its test shows a dozen dialogs or two.
    const WITHIN: u32 = 120_000;
    /// How many there were: tests run side by side.
    static RUNS: AtomicUsize = AtomicUsize::new(0);
    let mut desktop = wide(leave_the_screen().name());
    let printed = std::env::temp_dir().join(format!(
        "glint-unseen-printed-{}-{}",
        std::process::id(),
        RUNS.fetch_add(1, Ordering::Relaxed)
    ));
    let file = std::fs::File::create(&printed).expect("a file for what the process prints");
    let prints = HANDLE(file.as_raw_handle());
    // SAFETY: the handle of the file made above, which is open until the process has ended.
    unsafe { SetHandleInformation(prints, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT) }.expect("a handle to pass on");
    let program = std::env::current_exe().expect("the tests' own program");
    let mut line = wide(format!("\"{}\" --exact --ignored {test}", program.display()));
    let startup = STARTUPINFOW {
        cb: glint_num::size_u32::<STARTUPINFOW>(),
        lpDesktop: PWSTR(desktop.as_mut_ptr()),
        dwFlags: STARTF_USESTDHANDLES,
        hStdOutput: prints,
        hStdError: prints,
        ..Default::default()
    };
    let mut started = PROCESS_INFORMATION::default();
    // SAFETY: the command line and the desktop's name are buffers of their own that end in a zero, `startup` has its
    // size set and `started` is a local that the call fills; all outlive the call. The process gets those handles of
    // this one that can be passed on, which is how it prints into the file.
    unsafe {
        CreateProcessW(
            PCWSTR::null(),
            Some(PWSTR(line.as_mut_ptr())),
            None,
            None,
            true,
            CREATE_NO_WINDOW,
            None,
            PCWSTR::null(),
            &raw const startup,
            &raw mut started,
        )
    }
    .expect("the process starts");
    // SAFETY: the call above gave this caller both handles, which nothing else owns or closes.
    let (_thread, process) = unsafe {
        (
            OwnedHandle::from_raw_handle(started.hThread.0),
            OwnedHandle::from_raw_handle(started.hProcess.0),
        )
    };
    // One that takes too long is ended with the processes it started, whose dialogs would keep them for good.
    let job = Job::ending().expect("a job");
    job.assign(&process).expect("the process is put in the job");
    let running = HANDLE(process.as_raw_handle());
    // SAFETY: the handle of the process started above, which is open.
    let ended = unsafe { WaitForSingleObject(running, WITHIN) } == WAIT_OBJECT_0;
    let mut code = u32::MAX;
    // SAFETY: the same handle, and a number that the call fills. It stays as it is where Windows can't say, which is
    // no zero either.
    let _ = unsafe { GetExitCodeProcess(running, &raw mut code) };
    drop(job);
    drop(file);
    let said = std::fs::read(&printed).unwrap_or_default();
    // It fails only where the file was never made.
    let _ = std::fs::remove_file(&printed);
    let said = String::from_utf8_lossy(&said);
    assert!(ended, "{test} takes too long in its process:\n{said}");
    assert!(code == 0, "{test} failed in its process ({code}):\n{said}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_says_whether_animation_effects_are_on() {
        assert!(animation_effects().is_ok());
    }
}
