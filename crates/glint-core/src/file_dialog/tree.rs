//! Windows' Browse For Folder dialog, the tree of folders from before Vista, as the window that stands in for it uses it.
//! It has no name, no kinds of file and no folder that it shows: it takes one folder, typed into its box.

use super::answer::{Dialog, Outcome, Stands, Use};
use super::{LOOK_EVERY, Said, leave};
use glint_model::file_dialog::Answer;
use glint_win::CallError;
use glint_win::file_dialog::{Group, Question, TreeDialog};
use glint_win::window::Hwnd;
use std::ffi::OsString;
use std::time::{Duration, Instant};

/// How long a dialog has to close or to say something, once its button is pressed, before it is taken to stay.
const SETTLED_WITHIN: Duration = Duration::from_millis(1500);
/// How long its tree has to show where it begins, once the dialog is seen: one of the newer make fills it a moment
/// after that.
const TREE_WITHIN: Duration = Duration::from_millis(600);
/// How often the tree is looked at meanwhile, which takes Windows a fortieth of a second each time.
const TREE_EVERY: Duration = Duration::from_millis(30);

/// Whether the Browse For Folder dialog at `window` asks for a folder that is found by its path: one from anywhere, or
/// from the drives of this PC. One whose tree begins below those asks for something in that place alone, and is left to
/// Windows.
pub(super) fn takes_paths(window: Hwnd) -> bool {
    let since = Instant::now();
    loop {
        // One that isn't seen yet can't be read, and its program can be too busy to answer the first time.
        let seen = TreeDialog::at(window);
        if let Some(dialog) = seen {
            if dialog.root().ok().flatten().is_some() {
                return true;
            }
            // A tree that is seen to begin somewhere else is not waited for: nobody sees the dialog meanwhile.
            if dialog.begins_elsewhere().unwrap_or(false) {
                return false;
            }
        }
        if !window.is_window() || since.elapsed() > TREE_WITHIN {
            return false;
        }
        // Whether it is seen yet costs next to nothing to ask, so that is asked often.
        std::thread::sleep(if seen.is_some() { TREE_EVERY } else { LOOK_EVERY });
    }
}

impl Dialog for TreeDialog {
    fn give(&self, answer: &Answer) -> Result<Outcome, CallError> {
        // It takes a folder and nothing else, and no folder that it couldn't find.
        let Answer::Folder(folder) = answer else {
            return Ok(Outcome::Stays);
        };
        if !self.set_folder(folder)? {
            return Ok(Outcome::Stays);
        }
        self.accept()?;
        Ok(outcome(self))
    }

    fn replace(&self, _: bool) -> Result<Outcome, CallError> {
        // It asks no such thing.
        Ok(Outcome::Stays)
    }

    fn heard_out(&self) -> Outcome {
        while self.question().is_some() {
            // A person reads it, so this waits long and needn't be quick.
            std::thread::sleep(Duration::from_millis(50));
        }
        outcome(self)
    }

    fn choose_kind(&self, _: usize, name: &str) -> Result<String, CallError> {
        Ok(name.to_owned())
    }

    fn stands(&self) -> Option<Stands> {
        self.window().is_window().then(Stands::default)
    }

    fn controls(&self) -> Vec<Group> {
        let words = self.words().map(|words| Group {
            name: OsString::new(),
            controls: vec![words],
        });
        words.into_iter().collect()
    }

    fn uses(&self, _: &Use, name: Option<&str>) -> Result<String, CallError> {
        // Its program has nothing in it that could be used.
        Ok(name.unwrap_or_default().to_owned())
    }

    fn cancel(&self) {
        // It fails only for a dialog that has gone.
        if TreeDialog::cancel(self).is_ok() {
            outcome(self);
        }
    }

    fn leave(&self) {
        leave(self.window());
    }

    fn say(&self, said: &Said) {
        said.say();
    }
}

/// Waits for what the dialog does once one of its buttons was pressed.
fn outcome(dialog: &TreeDialog) -> Outcome {
    let since = Instant::now();
    loop {
        // One that has its answer goes from the screen first, and its window after that.
        if !dialog.window().is_visible() {
            return Outcome::Closed;
        }
        if dialog.question().is_some_and(Question::is_shown) {
            return Outcome::Says;
        }
        if since.elapsed() > SETTLED_WITHIN {
            return Outcome::Stays;
        }
        std::thread::sleep(LOOK_EVERY);
    }
}
