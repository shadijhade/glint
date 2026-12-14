//! A clipboard that isn't the user's, for tests.
//!
//! Each window station has a clipboard of its own. A process can leave the user's station for another one, but all its
//! threads go along, so a test that needs a clipboard runs in a process of its own.

use std::fs::OpenOptions;
use std::process::Command;
use windows::Win32::Foundation::GENERIC_ALL;
use windows::Win32::System::StationsAndDesktops::{
    CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS, SetProcessWindowStation, SetThreadDesktop,
};
use windows::core::w;

/// Set for the process that a test runs in on its own.
const ALONE: &str = "GLINT_TEST_CLIPBOARD";

/// What that process ends with once its test has passed. It ends with another code when the test fails, or when no test
/// has the name.
const PASSED: i32 = 40;

/// Runs `body`, all there is to the test called `test` (`module::tests::name`), in a process of its own, whose
/// clipboard isn't the user's. It may hold what an earlier test left there.
///
/// # Panics
///
/// When `body` does, or Windows won't start the process or give it a clipboard.
pub fn with_own_clipboard(test: &str, body: impl FnOnce()) {
    if std::env::var_os(ALONE).is_some() {
        // Windows gives all the processes of a sign-in the same station, so they take turns. A turn ends with its
        // process.
        let turns = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(std::env::temp_dir().join("glint-test-clipboard"))
            .expect("the file that says whose turn it is");
        turns.lock().expect("a turn");
        leave_the_users_station();
        body();
        std::process::exit(PASSED);
    }
    let alone = Command::new(std::env::current_exe().expect("this program"))
        .args(["--exact", test, "--nocapture"])
        .env(ALONE, "1")
        .output()
        .expect("the test starts on its own");
    assert_eq!(
        alone.status.code(),
        Some(PASSED),
        "{}{}",
        String::from_utf8_lossy(&alone.stdout),
        String::from_utf8_lossy(&alone.stderr)
    );
}

/// Moves this process and the calling thread to a window station that isn't the user's, for as long as the process runs.
///
/// # Panics
///
/// When Windows refuses the station, its desktop or the move.
fn leave_the_users_station() {
    // SAFETY: no name, for which Windows makes or opens a station apart from the user's, and no security attributes.
    let station = unsafe { CreateWindowStationW(None, 0, GENERIC_ALL.0, None) }.expect("a window station");
    // SAFETY: a station just opened, whose handle is never closed.
    unsafe { SetProcessWindowStation(station) }.expect("the process moves to the station");
    // SAFETY: a literal for a name, and no device, mode or security attributes.
    let desktop = unsafe {
        CreateDesktopW(
            w!("GlintTest"),
            None,
            None,
            DESKTOP_CONTROL_FLAGS(0),
            GENERIC_ALL.0,
            None,
        )
    }
    .expect("a desktop on the station");
    // SAFETY: a desktop just opened, whose handle is never closed.
    unsafe { SetThreadDesktop(desktop) }.expect("the thread moves to the desktop");
}
