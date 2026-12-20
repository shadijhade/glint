//! Windows' own dialogs for tests: one thread shows them on a desktop that nobody sees, as a program does, and another
//! uses them, as Glint uses another program's.

use super::FileDialog;
use crate::desktop::leave_the_screen;
use crate::dialogs::{Pick, Picker};
use crate::window::each_top_level;
use std::ops::ControlFlow;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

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
/// # Panics
///
/// When no dialog comes, or either of the two panics.
pub fn used<T: Send>(program: impl FnOnce() -> T + Send, user: impl FnOnce(FileDialog) + Send) -> T {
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
                // A test that fails closes its dialog, whose program waits for that.
                if let Err(failed) = catch_unwind(AssertUnwindSafe(|| user(dialog))) {
                    let _ = dialog.cancel();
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
