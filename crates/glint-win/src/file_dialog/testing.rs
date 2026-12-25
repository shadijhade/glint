//! Windows' own dialogs for tests: one thread shows them on a desktop that nobody sees, as a program does, and another
//! uses them, as Glint uses another program's.

use super::{FileDialog, Question, TreeDialog, press_button};
use crate::desktop::leave_the_screen;
use crate::dialogs::{Pick, Picker};
use crate::shell::IdList;
use crate::window::{Hwnd, each_top_level};
use std::ops::ControlFlow;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::UI::Shell::{
    BIF_EDITBOX, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, FOLDERID_ComputerFolder, SHBrowseForFolderW,
    SHGetKnownFolderIDList,
};
use windows::Win32::UI::WindowsAndMessaging::{IDCANCEL, IDOK};
use windows::core::{HSTRING, PCWSTR, PWSTR};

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

/// A dialog of Windows' that a test shows and uses.
pub(super) trait Staged: Copy + Send {
    /// The dialog at `window`, once it is one.
    fn at(window: Hwnd) -> Option<Self>;

    /// Waits until it answers what a test asks of it.
    fn settle(&self);

    fn window(&self) -> Hwnd;

    /// What is in front of it.
    fn question(&self) -> Option<Question>;
}

impl Staged for FileDialog {
    fn at(window: Hwnd) -> Option<Self> {
        Self::at(window)
    }

    fn settle(&self) {
        // It answers nothing while it goes to its first folder.
        wait("its folder", || self.address().filter(|address| !address.is_empty()));
        wait("its first answer", || self.name().ok());
    }

    fn window(&self) -> Hwnd {
        Self::window(self)
    }

    fn question(&self) -> Option<Question> {
        Self::question(self)
    }
}

impl Staged for TreeDialog {
    fn at(window: Hwnd) -> Option<Self> {
        Self::at(window)
    }

    fn settle(&self) {}

    fn window(&self) -> Hwnd {
        Self::window(self)
    }

    fn question(&self) -> Option<Question> {
        Self::question(self)
    }
}

/// The tests take turns at their dialogs: ones that are open side by side slow each other down, until one takes longer
/// to answer than Glint waits for it.
static TURNS: Mutex<()> = Mutex::new(());

/// Has `program` show a dialog on a desktop that nobody sees, and `user` use it from another thread. Gives what
/// `program` does.
fn staged<D: Staged, T: Send>(program: impl FnOnce() -> T + Send, user: impl FnOnce(D) + Send) -> T {
    let _turn = TURNS.lock().unwrap_or_else(PoisonError::into_inner);
    std::thread::scope(|threads| {
        let program = threads.spawn(|| {
            let unseen = leave_the_screen();
            threads.spawn(move || {
                unseen.join();
                let dialog = wait("the dialog", || {
                    let mut found = None;
                    each_top_level(|window| {
                        found = D::at(window);
                        match found {
                            Some(_) => ControlFlow::Break(()),
                            None => ControlFlow::Continue(()),
                        }
                    });
                    found
                });
                dialog.settle();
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

/// Has `program` show an Open, Save As or folder dialog on a desktop that nobody sees, and `user` use it from another
/// thread. Gives what `program` does.
///
/// # Panics
///
/// When no dialog comes, or either of the two panics.
pub fn used<T: Send>(program: impl FnOnce() -> T + Send, user: impl FnOnce(FileDialog) + Send) -> T {
    staged(program, user)
}

/// Closes `dialog` without an answer, and first what it says in a box in front of it, which keeps it from closing.
fn close(dialog: &impl Staged) {
    let since = Instant::now();
    while dialog.window().is_window() && since.elapsed() < SOON {
        // These fail only for a window that has gone. A box that only says something may have no Cancel.
        if let Some(said) = dialog.question() {
            let _ = press_button(said.window(), IDCANCEL.0);
            let _ = press_button(said.window(), IDOK.0);
        }
        let _ = press_button(dialog.window(), IDCANCEL.0);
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

/// Where the tree of a [`Browse`] begins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum From<'a> {
    /// At the desktop, as it does where a program says nothing.
    #[default]
    Desktop,
    /// At This PC.
    ThisPc,
    /// At this folder.
    Folder(&'a Path),
}

/// The Browse For Folder dialog that a program asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Browse<'a> {
    /// It is of the newer make, which can be made larger and has a button for a new folder.
    pub newer: bool,
    /// It shows the box that a folder is named in.
    pub with_box: bool,
    /// Where its tree begins.
    pub from: From<'a>,
}

impl Browse<'_> {
    /// Shows the dialog, with "A test of Glint" over its tree, has `user` use it, and gives the folder it answered its
    /// program with. `None` when it was cancelled.
    ///
    /// # Panics
    ///
    /// When no dialog comes, or `user` panics.
    pub fn answered(self, user: impl FnOnce(TreeDialog) + Send) -> Option<PathBuf> {
        self.shown(user)
    }

    /// [`Self::answered`], where `user` finds the dialog as something else than what Glint takes it for.
    pub(super) fn shown<D: Staged>(self, user: impl FnOnce(D) + Send) -> Option<PathBuf> {
        staged(|| self.show(), user)
    }

    /// Shows the dialog, as a program does, and waits for its answer.
    ///
    /// # Panics
    ///
    /// When Windows can't show it.
    fn show(self) -> Option<PathBuf> {
        // A dialog of the newer make needs OLE on its thread.
        crate::com::ole().expect("OLE");
        let root = match self.from {
            From::Desktop => None,
            From::ThisPc => {
                // SAFETY: a known folder's id, no flags and no token. The call gives an ID list for the caller to free.
                let this_pc = unsafe { SHGetKnownFolderIDList(&FOLDERID_ComputerFolder, 0, None) }.expect("This PC");
                // SAFETY: the ID list that the call above allocated.
                Some(unsafe { IdList::from_raw(this_pc) }.expect("its ID list"))
            }
            From::Folder(folder) => Some(IdList::from_path(folder).expect("the folder's ID list")),
        };
        let words = HSTRING::from("A test of Glint");
        let mut name = [0u16; 260];
        let mut flags = BIF_RETURNONLYFSDIRS;
        if self.newer {
            flags |= BIF_NEWDIALOGSTYLE;
        }
        if self.with_box {
            flags |= BIF_EDITBOX;
        }
        let asked = BROWSEINFOW {
            hwndOwner: HWND::default(),
            pidlRoot: root
                .as_ref()
                .map_or(std::ptr::null_mut(), |root| root.as_ptr().cast_mut()),
            pszDisplayName: PWSTR(name.as_mut_ptr()),
            lpszTitle: PCWSTR(words.as_ptr()),
            ulFlags: flags,
            lpfn: None,
            lParam: LPARAM(0),
            iImage: 0,
        };
        // SAFETY: what `asked` points to lives until the call returns: the root, which the dialog only reads, the words
        // and room for a name of `MAX_PATH` units. It gives null, or an ID list for the caller to free.
        let chosen = unsafe { IdList::from_raw(SHBrowseForFolderW(&raw const asked)) }?;
        chosen.path()
    }
}
