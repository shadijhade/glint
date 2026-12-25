//! Windows' own dialogs for tests: one thread shows them on a desktop that nobody sees, as a program does, and another
//! uses them, as Glint uses another program's.

use super::{FileDialog, press_button};
use crate::desktop::leave_the_screen;
use crate::dialogs::{Pick, Picker};
use crate::window::each_top_level;
use std::ops::ControlFlow;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK};

/// How long a dialog has to come, to change or to go: far more than it takes on a busy PC.
const SOON: Duration = Duration::from_secs(20);

/// Waits until `there` gives something.
///
/// # Panics
///
/// When it takes too long. `what` says what did.
pub fn wait<T>(what: &str, mut there: impl FnMut() -> Option<T>) -> T {
    let since = Instant::now();
    loop {
        if let Some(found) = there() {
            return found;
        }
        assert!(since.elapsed() < SOON, "{what} takes too long");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The folder of a test, with two files and a folder in it, deleted when this is dropped.
#[derive(Debug)]
pub struct Folder(pub PathBuf);

impl Folder {
    /// Makes it, with `name` and this process in its own name.
    ///
    /// # Panics
    ///
    /// When it can't be made.
    #[must_use]
    pub fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("glint-file-dialog-{name}-{}", std::process::id()));
        std::fs::create_dir_all(path.join("in it")).expect("a folder of the test's");
        for file in ["one.txt", "two, too.txt"] {
            std::fs::write(path.join(file), file).expect("a file of the test's");
        }
        // Windows writes some of the names in a path as it finds them on the disk.
        let found = std::fs::canonicalize(&path).ok().and_then(|found| {
            let found = found.to_str()?;
            Some(PathBuf::from(found.strip_prefix(r"\\?\").unwrap_or(found)))
        });
        Self(found.unwrap_or(path))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Has `program` show a dialog on a desktop that nobody sees, and `user` use it from another thread. Gives what
/// `program` does.
///
/// The tests take turns at it: dialogs that are open side by side slow each other down, until one takes longer to answer
/// than Glint waits for it.
///
/// # Panics
///
/// When no dialog comes, or either of the two panics.
pub fn used<T: Send>(program: impl FnOnce() -> T + Send, user: impl FnOnce(FileDialog) + Send) -> T {
    static TURNS: Mutex<()> = Mutex::new(());
    let _turn = TURNS.lock().unwrap_or_else(PoisonError::into_inner);
    std::thread::scope(|threads| {
        let program = threads.spawn(|| {
            let unseen = leave_the_screen();
            threads.spawn(move || {
                unseen.join();
                let dialog = wait("the dialog", || {
                    let mut found = None;
                    each_top_level(|window| {
                        found = FileDialog::at(window);
                        match found {
                            Some(_) => ControlFlow::Break(()),
                            None => ControlFlow::Continue(()),
                        }
                    });
                    found
                });
                // It answers nothing while it goes to its first folder.
                wait("its folder", || dialog.address().filter(|address| !address.is_empty()));
                wait("its first answer", || dialog.name().ok());
                // A test that fails closes its dialog, whose program waits for that.
                if let Err(failed) = catch_unwind(AssertUnwindSafe(|| user(dialog))) {
                    close(&dialog);
                    resume_unwind(failed);
                }
            });
            program()
        });
        match program.join() {
            Ok(done) => done,
            Err(failed) => resume_unwind(failed),
        }
    })
}

/// Closes `dialog` without an answer, and first what it says in a box in front of it, which keeps it from closing.
fn close(dialog: &FileDialog) {
    let since = Instant::now();
    while dialog.window().is_window() && since.elapsed() < SOON {
        // These fail only for a window that has gone. A box that only says something may have no Cancel.
        if let Some(said) = dialog.question() {
            let _ = press_button(said.window(), IDCANCEL.0);
            let _ = press_button(said.window(), IDOK.0);
        }
        let _ = dialog.cancel();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// How `dialog` shows a name, told by the one its program gave it, which has an extension and is still in its box:
/// without the extension on a PC that hides those of the types it knows, as Windows does unless told not to.
///
/// # Panics
///
/// When the dialog has gone, or its program doesn't answer.
pub fn shown_by(dialog: &FileDialog) -> impl Fn(&str) -> String + use<> {
    let given = dialog.name().expect("the name its program gave");
    let hides = Path::new(&given).extension().is_none();
    move |name| {
        let stem = Path::new(name).file_stem().filter(|_| hides);
        stem.and_then(|stem| stem.to_str()).unwrap_or(name).to_owned()
    }
}

/// Shows the dialog for `pick` in `folder`, titled "A test of Glint", has `user` use it, and gives what it answered its
/// program.
///
/// # Panics
///
/// As [`used`], and when Windows can't show the dialog.
pub fn answered(pick: Pick<'_>, folder: &Path, user: impl FnOnce(FileDialog) + Send) -> Vec<PathBuf> {
    let picker = Picker {
        pick,
        title: Some("A test of Glint"),
        folder: Some(folder),
        owner: None,
    };
    used(|| picker.show().expect("Windows shows the dialog"), user)
}
