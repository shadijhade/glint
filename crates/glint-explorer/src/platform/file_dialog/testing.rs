//! A program's dialog that a test makes up, for the views that answer one.

use glint_core::file_dialog::{Asked, Dialog, Outcome, Said, Stands, Use};
use glint_model::file_dialog::{Answer, FileKind, Label, Wants};
use glint_win::CallError;
use glint_win::file_dialog::Group;
use glint_win::window::Hwnd;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

/// Something that was asked of a [`FakeDialog`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// It was given this answer.
    Give(Answer),
    /// Whether to replace the file was answered.
    Replace(bool),
    /// What it said was waited for.
    HeardOut,
    /// This kind was chosen with this name in its box.
    ChooseKind(usize, String),
    /// One of its program's controls was used.
    Use(Use),
    /// It was closed without an answer.
    Cancel,
    /// It was left to Windows.
    Leave,
    /// The main Glint was told this.
    Say(Said),
}

/// A dialog that keeps what is asked of it, and answers as the test says.
#[derive(Default)]
pub struct FakeDialog {
    calls: Mutex<Vec<Call>>,
    outcomes: Mutex<VecDeque<Outcome>>,
    stands: Mutex<Option<Stands>>,
    controls: Mutex<Vec<Group>>,
    renames: Mutex<Option<String>>,
}

/// What `lock` holds, also after a test that failed with it.
fn held<T>(lock: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FakeDialog {
    /// What comes of the next answers, one after the other. After the last one each closes it.
    pub fn then(&self, outcomes: impl IntoIterator<Item = Outcome>) {
        held(&self.outcomes).extend(outcomes);
    }

    /// Where it stands from now on: at a name in a folder, or gone.
    pub fn set_stands(&self, stands: Option<Stands>) {
        *held(&self.stands) = stands;
    }

    /// The controls of its program.
    pub fn set_controls(&self, controls: Vec<Group>) {
        *held(&self.controls) = controls;
    }

    /// What its program makes of the name whenever one of its controls is used.
    pub fn set_renames(&self, name: &str) {
        *held(&self.renames) = Some(name.to_owned());
    }

    /// What was asked of it so far, taken out.
    #[must_use]
    pub fn calls(&self) -> Vec<Call> {
        std::mem::take(&mut held(&self.calls))
    }

    fn call(&self, call: Call) {
        held(&self.calls).push(call);
    }

    fn outcome(&self) -> Outcome {
        held(&self.outcomes).pop_front().unwrap_or(Outcome::Closed)
    }
}

impl Dialog for FakeDialog {
    fn give(&self, answer: &Answer) -> Result<Outcome, CallError> {
        self.call(Call::Give(answer.clone()));
        Ok(self.outcome())
    }

    fn replace(&self, yes: bool) -> Result<Outcome, CallError> {
        self.call(Call::Replace(yes));
        Ok(if yes { self.outcome() } else { Outcome::Stays })
    }

    fn heard_out(&self) -> Outcome {
        self.call(Call::HeardOut);
        self.outcome()
    }

    /// As a program does that puts the kind's extension on the name: `report.txt` becomes `report.kind1`.
    fn choose_kind(&self, index: usize, name: &str) -> Result<String, CallError> {
        self.call(Call::ChooseKind(index, name.to_owned()));
        let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
        Ok(if stem.is_empty() {
            String::new()
        } else {
            format!("{stem}.kind{index}")
        })
    }

    fn stands(&self) -> Option<Stands> {
        held(&self.stands).clone()
    }

    fn controls(&self) -> Vec<Group> {
        held(&self.controls).clone()
    }

    fn uses(&self, control: &Use, name: Option<&str>) -> Result<String, CallError> {
        self.call(Call::Use(control.clone()));
        Ok(held(&self.renames)
            .clone()
            .or_else(|| name.map(str::to_owned))
            .unwrap_or_default())
    }

    fn cancel(&self) {
        self.call(Call::Cancel);
    }

    fn leave(&self) {
        self.call(Call::Leave);
    }

    fn say(&self, said: &Said) {
        self.call(Call::Say(said.clone()));
    }
}

/// What a program asks for with `dialog`: `report.txt` in `C:\a`, as text or a picture. A test changes the rest.
#[must_use]
pub fn asked_with(dialog: &Arc<FakeDialog>, wants: Wants) -> Asked {
    let (title, button, name) = match wants {
        Wants::Open { .. } => ("Open", "&Open", ""),
        Wants::Folder => ("Select Folder", "Select Folder", ""),
        Wants::Save => ("Save As", "&Save", "report.txt"),
    };
    let folder = PathBuf::from("C:\\a");
    dialog.set_stands(Some(Stands {
        name: name.into(),
        folder: Some(folder.clone()),
    }));
    let kinds = match wants {
        Wants::Folder => Vec::new(),
        Wants::Open { .. } | Wants::Save => vec![
            FileKind::read("Text Documents (*.txt)"),
            FileKind::read("Pictures (*.png;*.jpg)"),
        ],
    };
    Asked {
        dialog: dialog.clone(),
        window: Hwnd::from_raw(0),
        wants,
        title: title.into(),
        button: Label::read(button),
        name: name.into(),
        kind: (!kinds.is_empty()).then_some(0),
        kinds,
        folder: Some(folder),
        program: Some("C:\\Apps\\Paint.exe".into()),
        program_title: "Paint".into(),
        controls: Vec::new(),
    }
}
