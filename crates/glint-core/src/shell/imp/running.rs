//! The open window of a program, brought forward instead of starting the program again.

use glint_win::shell::Shortcut;
use glint_win::window::{Hwnd, Show, of_program};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a minimized window has to answer before it is taken to hang: restoring it waits for its program.
const ANSWER: Duration = Duration::from_millis(500);

/// Brings the window of the program at `file`, or of the one it is a shortcut to, to the front, and gives whether there was
/// one that came. COM must be initialized on this thread.
pub(crate) fn show_running(file: &Path) -> bool {
    let program = program_of(file);
    program
        .and_then(|program| of_program(&program))
        .is_some_and(come_forward)
}

/// The program that opening `file` starts with nothing to say to it. `None` for a shortcut that has something to say, as
/// the window there is may be of something else, and for Glint's own program, which sees to its windows itself. COM must
/// be initialized on this thread.
fn program_of(file: &Path) -> Option<PathBuf> {
    let has = |path: &Path, extension: &str| path.extension().is_some_and(|had| had.eq_ignore_ascii_case(extension));
    let program = if has(file, "lnk") {
        let link = Shortcut::new().ok()?;
        link.load(file).ok()?;
        if !link.arguments()?.is_empty() {
            return None;
        }
        PathBuf::from(link.target()?)
    } else {
        file.to_path_buf()
    };
    let real = |path: &Path| std::fs::canonicalize(path).ok();
    let ours = || std::env::current_exe().is_ok_and(|own| real(&own) == real(&program));
    (has(&program, "exe") && !ours()).then_some(program)
}

/// Brings `window` to the front, or the dialog box it waits for. False when it stays minimized, as one of a program that
/// hangs does, and one of a program that runs as administrator.
fn come_forward(window: Hwnd) -> bool {
    if window.is_minimized() {
        if !window.answers_within(ANSWER) {
            return false;
        }
        window.show(Show::Restored);
        if window.is_minimized() {
            return false;
        }
    }
    window.last_in_front().bring_to_front();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_win::com::Sta;

    #[test]
    fn a_program_and_a_shortcut_that_says_nothing_to_it_have_a_window_to_look_for() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let scratch = crate::testing::Scratch::new("running");
        let folder = scratch.path();
        let program = folder.join("Paint.EXE");
        std::fs::write(&program, "").unwrap();
        let link = |name: &str, target: &Path, arguments: &str| {
            let (made, path) = (Shortcut::new().unwrap(), folder.join(name));
            made.set_target(target).unwrap();
            made.set_arguments(arguments).unwrap();
            made.save(&path).unwrap();
            path
        };
        let of = |file: &Path| program_of(file).map(|found| std::fs::canonicalize(found).unwrap());
        let paint = Some(std::fs::canonicalize(&program).unwrap());
        assert_eq!(of(&program), paint);
        assert_eq!(of(&link("Paint.lnk", &program, "")), paint);
        assert_eq!(of(&link("A profile.lnk", &program, "--profile 2")), None);
        assert_eq!(of(&link("A folder.lnk", folder, "")), None);
        assert_eq!(of(&folder.join("gone.lnk")), None);
        assert_eq!(of(Path::new(r"D:\Docs\plan.docx")), None);
        // Another copy of Glint brings the first one's window forward.
        assert_eq!(of(&std::env::current_exe().unwrap()), None);
        // It has no window.
        assert!(!show_running(&program));
    }
}
