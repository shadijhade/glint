//! The open window of a program, as the taskbar finds it for a click on the program's button.

use super::{Hwnd, each_top_level};
use crate::process::image_path;
use std::fs::canonicalize;
use std::ops::ControlFlow;
use std::path::Path;

/// The window of the program at `program` that was in front last, of those with a button on the taskbar. `None` when it
/// has none, or isn't there.
#[must_use]
pub fn of_program(program: &Path) -> Option<Hwnd> {
    let name = program.file_name()?;
    // Windows gives a process's program by the path it really has, past links and mapped folders.
    let program = canonicalize(program).ok()?;
    let runs_it = |window: Hwnd| {
        image_path(window.process_id()).is_some_and(|image| {
            // By the name first: most windows are another program's, whose file isn't worth asking a disk for.
            (image.file_name().is_some_and(|image| image.eq_ignore_ascii_case(name))
                || image.file_name() == program.file_name())
                && canonicalize(image).is_ok_and(|image| image == program)
        })
    };
    let mut found = None;
    each_top_level(|window| {
        if window.is_on_taskbar() && runs_it(window) {
            found = Some(window);
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::leave_the_screen;
    use crate::window::Show;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::w;

    /// A window of this process's, not shown yet.
    fn window(style: WINDOW_EX_STYLE, owner: Option<Hwnd>) -> Hwnd {
        // SAFETY: a window of a system class, with static strings and no creation data. Windows checks the owner.
        let made = unsafe {
            CreateWindowExW(
                style,
                w!("STATIC"),
                w!("A window"),
                WS_OVERLAPPEDWINDOW,
                0,
                0,
                100,
                100,
                owner.map(Hwnd::get),
                None,
                None,
                None,
            )
        };
        made.expect("Windows makes a window").into()
    }

    #[test]
    fn a_programs_window_is_the_one_in_front_that_the_taskbar_has_a_button_for() {
        // On a desktop that nobody sees, where no other test has a window.
        let looked = std::thread::spawn(|| {
            leave_the_screen();
            let program = std::env::current_exe().expect("the test's own program");
            let first = window(WINDOW_EX_STYLE::default(), None);
            assert_eq!(of_program(&program), None, "it isn't shown");
            first.show(Show::Behind);
            assert_eq!(of_program(&program), Some(first));
            let tool = window(WS_EX_TOOLWINDOW, None);
            let dialog = window(WINDOW_EX_STYLE::default(), Some(first));
            for above in [tool, dialog] {
                above.show(Show::Normal);
                assert_eq!(of_program(&program), Some(first));
            }
            let second = window(WINDOW_EX_STYLE::default(), None);
            second.show(Show::Normal);
            assert_eq!(of_program(&program), Some(second), "the highest one");
            // Of another program, and of one that isn't there.
            assert_eq!(of_program(Path::new(r"C:\Windows\explorer.exe")), None);
            assert_eq!(of_program(&program.with_file_name("no such.exe")), None);
            for window in [second, dialog, tool, first] {
                // SAFETY: a window that this thread made.
                unsafe { DestroyWindow(window.get()) }.expect("the window goes");
            }
        });
        looked.join().expect("the test's thread finishes");
    }
}
