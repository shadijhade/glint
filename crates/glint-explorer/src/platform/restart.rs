//! Glint starting again by itself, as it does when its data has gone to another folder (`glint_core::data_folder`).
//!
//! The run that ends starts the program as the last thing it does, and says which process it is. The new one waits for
//! that to be gone: until then the saved state, the data folder and the name that a launch looks for are the old one's.

use glint_model::cut::after_prefix;
use glint_win::process::Process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The option that names the run which started this one, by its process id.
const AFTER: &str = "--after=";

/// How long that run is waited for. It is on its way out, and writes what there is to save.
const PATIENCE: Duration = Duration::from_secs(30);

/// Whether this run starts Glint again once it is over. Process-wide, as it is the process that ends.
static ASKED: AtomicBool = AtomicBool::new(false);

/// Has this run start Glint again once it is over. Whoever says so quits it.
pub fn ask() {
    ASKED.store(true, Ordering::Relaxed);
}

/// Whether this run starts Glint again once it is over.
#[must_use]
pub fn is_asked() -> bool {
    ASKED.load(Ordering::Relaxed)
}

/// Whether Glint was to start again after this run, which it isn't from then on: a test's run has no other after it.
#[cfg(any(test, feature = "test-support"))]
pub fn take_asked() -> bool {
    ASKED.swap(false, Ordering::Relaxed)
}

/// Starts Glint again if somebody asked for it: the last thing that a run does.
pub fn start_if_asked() {
    if !is_asked() {
        return;
    }
    let started = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .arg(format!("{AFTER}{}", std::process::id()))
            .spawn()
    });
    if let Err(error) = started {
        glint_core::crash::note(format_args!("couldn't start Glint again: {error}"));
    }
}

/// Waits until the run is over that started this one, if one did.
pub(super) fn wait_for_the_last(args: impl IntoIterator<Item = String>) {
    let Some(last) = args.into_iter().find_map(|arg| after_prefix(&arg, AFTER)?.parse().ok()) else {
        return;
    };
    // One that can't be opened has ended.
    if let Ok(last) = Process::open_to_wait(last) {
        // One that hangs is asked as any other running Glint is, by what comes next.
        let _ = last.wait(PATIENCE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    #[test]
    fn the_run_that_started_this_one_is_waited_for_and_no_other() {
        let mut last = Command::new("cmd")
            .args(["/c", "ping -n 2 127.0.0.1 >nul"])
            .stdout(Stdio::null())
            .spawn()
            .expect("cmd starts");
        let named = format!("{AFTER}{}", last.id());
        let start = Instant::now();
        wait_for_the_last(["--tray".into(), r"C:\Docs".into(), "--after=soon".into()]);
        assert!(start.elapsed() < Duration::from_millis(500), "nothing to wait for");
        assert!(matches!(last.try_wait(), Ok(None)), "it still runs");
        wait_for_the_last(["--tray".into(), named.clone()]);
        assert!(matches!(last.try_wait(), Ok(Some(_))), "it is over");
        // It is gone by now, as it is when the program was slow to start.
        wait_for_the_last([named]);
    }
}
