//! Windows' Open and Save As dialogs with the look from before Vista, as the window that stands in for one uses it. Such
//! a dialog is given whole paths, which it takes in any folder.

use super::answer::{
    Boxed, Dialog, Outcome, Stands, Use, enter, heard_out, now, outcome, put, renamed, replaces, save_as, used,
};
use super::{LOOK_EVERY, Said, leave};
use glint_model::file_dialog::{Answer, written};
use glint_model::paths::into_text;
use glint_win::CallError;
use glint_win::file_dialog::{Group, OldDialog, Question, hides_extensions};
use glint_win::shell::ShellItem;
use glint_win::window::Hwnd;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a dialog has to say what it asks for, once it is laid out. It says so by the time it is seen.
const TOLD_WITHIN: Duration = Duration::from_millis(600);
/// How long it has to go to a folder that was typed into it, which took it 130 ms at most here.
const GOES_WITHIN: Duration = Duration::from_secs(2);
/// The most files that are given by their whole paths: the dialog looks each of them up from the desktop down, which
/// takes it a second for four hundred. In the folder it shows, the names of two thousand take it a quarter of a second.
const MOST_BY_PATH: usize = 20;

/// Whether Glint stands in for the dialog box at `window`, which is laid out as an Open or Save As dialog of the older
/// look: it does once that one says, in Windows' own words, whether it opens or saves. One whose program wrote something
/// else there is left to Windows. Windows has its words in a dialog before it shows it, so one that is seen, answers
/// and says something else is not waited for: nobody sees it meanwhile.
pub(super) fn is_told(window: Hwnd) -> bool {
    /// How often a dialog that is seen is read before it is taken to say something else. Its program can be too busy to
    /// answer the first time.
    const READ: u32 = 3;
    /// How long it has to say that it answers at all.
    const ANSWERS_WITHIN: Duration = Duration::from_millis(50);
    let since = Instant::now();
    let mut read = 0;
    loop {
        if OldDialog::at(window).is_some() {
            return true;
        }
        if window.is_visible() && window.answers_within(ANSWERS_WITHIN) {
            read += 1;
        }
        if read == READ || !window.is_window() || since.elapsed() > TOLD_WITHIN {
            return false;
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

impl Boxed for OldDialog {
    fn window(&self) -> Hwnd {
        Self::window(self)
    }

    fn name(&self) -> Result<OsString, CallError> {
        Self::name(self)
    }

    fn set_name(&self, name: &OsStr) -> Result<(), CallError> {
        Self::set_name(self, name)
    }

    fn accept(&self) -> Result<(), CallError> {
        Self::accept(self)
    }

    fn question(&self) -> Option<Question> {
        Self::question(self)
    }

    fn shows(&self, folder: &Path) -> bool {
        self.folder().as_deref() == Some(folder)
    }
}

impl Dialog for OldDialog {
    fn give(&self, answer: &Answer) -> Result<Outcome, CallError> {
        // Windows tells what is in the box that asks whether to replace a file through COM.
        glint_win::com::mta();
        match answer {
            Answer::Files(files) => open(self, files),
            // It asks for no folder.
            Answer::Folder(_) => Ok(Outcome::Stays),
            Answer::Save(save) => save_as(self, save, hides_extensions()),
            Answer::Address(address) => enter(self, OsStr::new(address), false),
        }
    }

    fn replace(&self, yes: bool) -> Result<Outcome, CallError> {
        replaces(self, yes)
    }

    fn heard_out(&self) -> Outcome {
        heard_out(self)
    }

    fn choose_kind(&self, index: usize, name: &str) -> Result<String, CallError> {
        put(self, OsStr::new(name))?;
        OldDialog::choose_kind(self, index)?;
        renamed(self, name)
    }

    fn stands(&self) -> Option<Stands> {
        // Windows says what the folders it shows are called through COM.
        glint_win::com::mta();
        self.window().is_window().then(|| Stands {
            name: into_text(self.name().unwrap_or_default()),
            folder: self.folder(),
        })
    }

    fn controls(&self) -> Vec<Group> {
        OldDialog::controls(self)
    }

    fn uses(&self, control: &Use, name: Option<&str>) -> Result<String, CallError> {
        used(self, control, name)
    }

    fn cancel(&self) {
        // It fails only for a dialog that has gone.
        if OldDialog::cancel(self).is_ok() {
            outcome(self, false);
        }
    }

    fn leave(&self) {
        leave(self.window());
    }

    fn say(&self, said: &Said) {
        said.say();
    }
}

/// Gives the dialog the files to open: by their whole paths, or, where they are many and in one folder, by their names
/// once it shows that folder.
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
fn open(dialog: &OldDialog, files: &[PathBuf]) -> Result<Outcome, CallError> {
    if files.len() > MOST_BY_PATH
        && let Some(folder) = files.first().and_then(|file| file.parent())
        && files.iter().all(|file| file.parent() == Some(folder))
    {
        if goes_to(dialog, folder)? {
            let names: Vec<PathBuf> = files
                .iter()
                .filter_map(|file| file.file_name())
                .map(PathBuf::from)
                .collect();
            return enter(dialog, &written(&names), false);
        }
        // It closed, or says something of the folder.
        if let Some(instead) = now(dialog, false) {
            return Ok(instead);
        }
    }
    enter(dialog, &written(files), false)
}

/// Takes the dialog to `folder`, typed into its box, unless it is there. Whether it shows it then: its box is empty
/// again, and its list of places says what the folder is called.
///
/// # Errors
///
/// When the dialog has gone, or its program doesn't answer.
pub(super) fn goes_to(dialog: &OldDialog, folder: &Path) -> Result<bool, CallError> {
    // Windows says what a folder is called through COM.
    glint_win::com::mta();
    if dialog.shows(folder) {
        return Ok(true);
    }
    let Some(called) = ShellItem::from_path(folder).ok().and_then(|folder| folder.name()) else {
        return Ok(false);
    };
    dialog.set_name(folder.as_os_str())?;
    dialog.accept()?;
    let since = Instant::now();
    loop {
        if dialog.name()?.is_empty() && dialog.place() == called {
            return Ok(true);
        }
        if now(dialog, false).is_some() || since.elapsed() > GOES_WITHIN {
            return Ok(false);
        }
        std::thread::sleep(LOOK_EVERY);
    }
}
