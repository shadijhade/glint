//! A process of Glint's own that gives other programs' windows back when Glint ends while it hides them. It runs only
//! while there is such a window. Glint writes down in its input which windows it holds. That input ends with Glint, whether
//! someone closes it, it crashes or it is stopped from outside, and the process then gives back what is left.

use super::{MARK, give_back, see_to};
use crate::crash;
use glint_win::window::{Hwnd, Show};
use std::io::{self, BufRead, Write as _};
use std::os::windows::process::CommandExt as _;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The command line that makes this program the guard.
const ARGUMENTS: &[&str] = if cfg!(test) {
    &["--exact", "--ignored", "operation_window::tests::the_guard"]
} else {
    &["--give-back"]
};

/// The process, and the windows that Glint holds.
struct Guard {
    /// What the process reads, while there is one.
    input: Option<ChildStdin>,
    held: Vec<Hwnd>,
}

static GUARD: Mutex<Guard> = Mutex::new(Guard {
    input: None,
    held: Vec::new(),
});

fn guard() -> MutexGuard<'static, Guard> {
    GUARD.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Guard {
    /// Tells the process that Glint holds `window` from now on, or no longer. False without a process that listens.
    fn tell(&mut self, holds: bool, window: Hwnd) -> bool {
        let Some(input) = &mut self.input else { return false };
        let told = writeln!(input, "{}{:x}", if holds { '+' } else { '-' }, window.raw()).is_ok();
        if !told {
            self.input = None;
        }
        told
    }
}

/// Has the process give `window` back if Glint ends, and starts it for the first. False when it can't be started: nothing
/// is to be hidden then.
pub(super) fn hold(window: Hwnd) -> bool {
    let mut guard = guard();
    if !guard.held.contains(&window) {
        guard.held.push(window);
    }
    if guard.tell(true, window) {
        return true;
    }
    // There was none, or someone has stopped it.
    guard.input = match start() {
        Ok(mut child) => child.stdin.take(),
        Err(error) => {
            crash::note(format_args!("couldn't start what gives windows back: {error}"));
            None
        }
    };
    let held = guard.held.clone();
    let told = held.into_iter().all(|window| guard.tell(true, window));
    if !told {
        guard.held.retain(|one| *one != window);
    }
    told
}

/// Glint doesn't hold `window` any more. After the last one the process ends.
pub(super) fn let_go(window: Hwnd) {
    let mut guard = guard();
    guard.held.retain(|one| *one != window);
    guard.tell(false, window);
    if guard.held.is_empty() {
        guard.input = None;
    }
}

/// Starts the process. It isn't put in one of the jobs that end Glint's helpers with Glint, as it is there for afterwards.
///
/// # Errors
///
/// When this program can't be found or started.
fn start() -> io::Result<Child> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    Command::new(std::env::current_exe()?)
        .args(ARGUMENTS)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
}

/// Is the guard, if this program was started as that: its exit code once Glint has ended or needs it no more.
pub(crate) fn worker() -> Option<i32> {
    if std::env::args_os().nth(1)? != *ARGUMENTS.first()? {
        return None;
    }
    watch_over(io::stdin().lock());
    Some(0)
}

/// Reads from `input` which windows Glint holds, until it ends, and gives back those that are left.
pub(super) fn watch_over(input: impl BufRead) {
    // Without the mark it has gone, or was given back, and another window may have its handle.
    let held = left_in(input).into_iter().filter(|window| window.mark(MARK).is_some());
    let given: Vec<Hwnd> = held.inspect(|window| give_back(*window, Show::Behind)).collect();
    see_to(&given);
}

/// The windows that are held at the end of `input`.
fn left_in(input: impl BufRead) -> Vec<Hwnd> {
    let mut held = Vec::new();
    for line in input.lines().map_while(Result::ok) {
        let Some((what, window)) = line.split_at_checked(1) else {
            continue;
        };
        let Ok(window) = isize::from_str_radix(window, 16).map(Hwnd::from_raw) else {
            continue;
        };
        held.retain(|one| *one != window);
        if what == "+" {
            held.push(window);
        }
    }
    held
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_held_at_the_end_is_what_was_not_let_go_of() {
        let held = |input: &str| -> Vec<isize> { left_in(input.as_bytes()).into_iter().map(Hwnd::raw).collect() };
        assert_eq!(held(""), [] as [isize; 0]);
        assert_eq!(held("+1f0\n+2a\n+1f0\n"), [0x2A, 0x1F0]);
        assert_eq!(held("+1f0\n+2a\n-1f0\n"), [0x2A]);
        assert_eq!(held("+1f0\n-1f0\n"), [] as [isize; 0]);
        // Glint ended while it wrote.
        assert_eq!(held("+1f0\n+"), [0x1F0]);
        assert_eq!(held("\nx\n+zz\n+2a"), [0x2A]);
    }
}
