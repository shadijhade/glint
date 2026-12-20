//! The answer: read from the name box or taken from the list, given to the program's dialog, and what comes of it.
//!
//! The dialog belongs to another program, which can be busy or say something of its own first, so everything asked of it
//! is asked on another thread.

use super::kinds::Pick;
use super::{AnswerBar, AnswerBarEvent, Done};
use crate::core_bridge;
use crate::explorer::{NavOptions, TabId};
use crate::kit::prelude::*;
use crate::t;
use glint_core::crash;
use glint_core::file_dialog::{self, Outcome, Stands, Use};
use glint_model::entries::FileEntry;
use glint_model::file_dialog::{Answer, Asks, Refused, SaveAs, Typed, Wants};
use glint_model::location::Location;
use glint_win::CallError;
use glint_win::file_dialog::Group;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long the dialog may take before the strip says that it waits.
const LONG: Duration = Duration::from_millis(400);

/// Something the dialog is told beside its answer. One waits for the other, as each can change the name.
#[derive(Clone, Debug)]
pub(super) enum Aside {
    /// The dialog's kind of file of this number was chosen.
    Kind(usize),
    /// One of its program's controls was used.
    Use(Use),
}

/// The name a dialog made of the one it was given, and its program's controls after that.
type Told = Result<(String, Vec<Group>), CallError>;

/// Where the answer stands.
pub(super) enum Step {
    /// It is being named.
    Naming,
    /// The dialog is told something beside the answer ([`Aside`]). The main button, `pressed` meanwhile, takes the name
    /// that comes of it.
    Aside { pressed: bool },
    /// The answer is on its way.
    Giving {
        /// It takes longer than a moment.
        long: bool,
    },
    /// The program says something in a window of its own, and waits for the person.
    Hears,
    /// A file of the name is there, and the person is asked whether to replace it.
    Replaces(Box<Replaces>),
    /// The dialog is done with, and the window waits for what still copies in it ([`AnswerBar::wait_to_close`]).
    Closing,
}

/// The file that saving would replace.
pub(super) struct Replaces {
    pub(super) save: SaveAs,
    /// Its whole path.
    pub(super) path: PathBuf,
    /// The file as a row, once it is known.
    pub(super) file: Option<FileEntry>,
}

impl AnswerBar {
    /// Answers with what is named or selected, as the main button does.
    pub fn press(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.step {
            Step::Naming => {}
            Step::Aside { pressed } => {
                *pressed = true;
                return;
            }
            _ => return,
        }
        if !self.can_answer(cx) {
            return;
        }
        let text = self.naming.text().to_owned();
        if self.naming.is_of_rows() || text.trim().is_empty() {
            self.take_selected(window, cx);
            return;
        }
        let (wants, folder) = (self.asked.wants, self.folder(cx));
        let kind = self.kinds.of_names(wants).clone();
        let reading = move || {
            let asks = Asks {
                wants,
                folder: folder.as_deref(),
                kind: &kind,
            };
            file_dialog::read(&asks, &text)
        };
        self.ask(Step::Giving { long: false }, reading, Self::understood, window, cx);
    }

    /// Whether there is something for the main button to take.
    pub(super) fn can_answer(&self, cx: &App) -> bool {
        if self.naming.is_too_many() {
            return false;
        }
        let named = !self.naming.text().trim().is_empty();
        named
            || match self.asked.wants {
                Wants::Open { .. } => self.naming.has_selected(),
                Wants::Folder => self.naming.has_selected() || self.folder(cx).is_some(),
                Wants::Save => false,
            }
    }

    /// Answers with the rows that are selected, or goes into the folder that is when files are opened. A folder dialog
    /// without one takes the folder shown.
    fn take_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.asked.wants {
            // The explorer gives the files back, the ones in an archive as copies.
            Wants::Open { .. } => self.explorer.update(cx, |explorer, cx| explorer.open_selection(0, cx)),
            Wants::Folder => {
                let shown = self.folder(cx).map(PathBuf::from);
                let chosen = match (self.first_selected(cx), shown) {
                    (Some(_), None) if self.is_read_only(cx) => None,
                    (selected, shown) => selected.or(shown),
                };
                match chosen {
                    Some(folder) => self.give(Answer::Folder(folder), window, cx),
                    None => self.refuse(&Refused::NotHere, window, cx),
                }
            }
            Wants::Save => {
                if let Some(file) = self.first_selected(cx) {
                    self.save_over(file, window, cx);
                }
            }
        }
    }

    /// Answers with `files`, which were opened in the list.
    pub(super) fn choose(&mut self, files: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.step, Step::Naming) {
            return;
        }
        match self.asked.wants {
            Wants::Open { several } => {
                if files.len() == 1 || (several && !files.is_empty()) {
                    self.give(Answer::Files(files), window, cx);
                }
            }
            Wants::Save => {
                if let Some(file) = files.into_iter().next() {
                    self.save_over(file, window, cx);
                }
            }
            Wants::Folder => {}
        }
    }

    /// Saves over a file of the list, once the person says so.
    fn save_over(&mut self, file: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        // What an archive's file is opened as is a copy of it.
        if self.is_read_only(cx) {
            self.refuse(&Refused::NotHere, window, cx);
            return;
        }
        let save = SaveAs {
            taken: Some(file.clone()),
            path: file,
            exactly: true,
        };
        self.give(Answer::Save(save), window, cx);
    }

    /// Whether the list shows the inside of an archive or a previous version, which no program can use by its path.
    fn is_read_only(&self, cx: &App) -> bool {
        let explorer = self.explorer.read(cx);
        explorer.archive_of(None::<TabId>).is_some()
            || explorer.current_location().is_folder_path() && self.folder(cx).is_none()
    }

    /// What the text in the name box turned out to mean.
    fn understood(&mut self, typed: Typed, window: &mut Window, cx: &mut Context<Self>) {
        self.back_to_naming(window, cx);
        match typed {
            Typed::Nothing => {}
            Typed::GoTo(folder) => {
                self.forget_typed(window, cx);
                self.go_to(folder, cx);
            }
            Typed::Answer(answer) => self.give(answer, window, cx),
            Typed::Only(kind) => {
                self.kinds.type_one(kind, self.saves(), window, cx);
                self.list_kind(cx);
                self.forget_typed(window, cx);
            }
            Typed::Refused(refused) => self.refuse(&refused, window, cx),
        }
    }

    fn go_to(&self, folder: PathBuf, cx: &mut Context<Self>) {
        self.explorer.update(cx, |explorer, cx| {
            explorer.navigate(Location::from_path(folder), NavOptions::default(), cx);
        });
    }

    /// Gives the dialog its answer, after what was typed into the fields that its program put in it.
    fn give(&mut self, answer: Answer, window: &mut Window, cx: &mut Context<Self>) {
        self.given = Some(answer.clone());
        let dialog = self.asked.dialog.clone();
        let typed = self.controls.typed(cx);
        let giving = move || {
            for field in &typed {
                dialog.uses(field, None)?;
            }
            dialog.give(&answer)
        };
        self.ask(Step::Giving { long: false }, giving, Self::came, window, cx);
    }

    /// What came of the answer.
    fn came(&mut self, outcome: Result<Outcome, CallError>, window: &mut Window, cx: &mut Context<Self>) {
        match outcome {
            Ok(Outcome::Closed) => cx.emit(AnswerBarEvent::Done(self.ended())),
            Ok(Outcome::Replaces) => self.ask_to_replace(window, cx),
            Ok(Outcome::Says) => {
                let dialog = self.asked.dialog.clone();
                self.ask(Step::Hears, move || Ok(dialog.heard_out()), Self::came, window, cx);
            }
            Ok(Outcome::Stays) => {
                let dialog = self.asked.dialog.clone();
                let standing = move || dialog.stands();
                self.ask(Step::Giving { long: false }, standing, Self::stays, window, cx);
            }
            Err(error) => {
                crash::note(format_args!("the dialog of {}: {error}", self.asked.program_title));
                self.back_to_naming(window, cx);
                self.say_wrong(t!("{program} doesn't answer", program = self.program()), cx);
            }
        }
    }

    /// The dialog has an answer and is still there: its program didn't take it, or it went to another folder first.
    fn stays(&mut self, stands: Option<Stands>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(stands) = stands else {
            cx.emit(AnswerBarEvent::Done(self.ended()));
            return;
        };
        self.back_to_naming(window, cx);
        let was_in = std::mem::replace(&mut self.dialog_in, stands.folder);
        let meant = self.given.as_ref().and_then(Answer::folder);
        let went = self.dialog_in.as_deref();
        match went.filter(|went| Some(*went) != was_in.as_deref() && Some(*went) != meant) {
            Some(elsewhere) => self.go_to(elsewhere.to_path_buf(), cx),
            None => self.say_wrong(t!("{program} didn't take it", program = self.program()), cx),
        }
    }

    /// Asks the person whether to replace the file that is there, in the place of the name.
    fn ask_to_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Answer::Save(save)) = self.given.clone() else {
            return;
        };
        let path = save.taken.clone().unwrap_or_else(|| save.path.clone());
        let listed = self
            .explorer
            .read(cx)
            .active_tab()
            .and_then(|tab| tab.rows.get(tab.rows.position_of(&path)?).cloned());
        if listed.is_some() {
            self.select(Some(&path), cx);
        } else {
            let wanted = path.clone();
            let reading = cx.background_spawn(async move { core_bridge::entry_at(&wanted) });
            cx.spawn(async move |this, cx| {
                let file = reading.await;
                this.update(cx, |this, cx| {
                    if let Step::Replaces(replaces) = &mut this.step {
                        replaces.file = file;
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
        self.step = Step::Replaces(Box::new(Replaces {
            save,
            path,
            file: listed,
        }));
        self.no.focus(window, cx);
    }

    /// Replaces the file that is there.
    pub(super) fn replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dialog = self.asked.dialog.clone();
        let answering = move || dialog.replace(true);
        self.ask(Step::Giving { long: false }, answering, Self::came, window, cx);
    }

    /// Leaves the file that is there as it is, and goes back to the name.
    pub(super) fn keep_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.given = None;
        let dialog = self.asked.dialog.clone();
        let answering = move || dialog.replace(false);
        let back = |this: &mut Self, _, window: &mut Window, cx: &mut Context<Self>| {
            this.back_to_naming(window, cx);
            if this.no.is_focused(window) || window.focused(cx).is_none() {
                this.focus_name(window, cx);
            }
        };
        self.ask(Step::Giving { long: false }, answering, back, window, cx);
    }

    /// Keeps the file that is there, and saves beside it under the next name that is free.
    pub(super) fn keep_both(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Step::Replaces(replaces) = &self.step else {
            return;
        };
        let (exactly, path) = (replaces.save.exactly, replaces.path.clone());
        let dialog = self.asked.dialog.clone();
        let answering = move || {
            dialog.replace(false)?;
            Ok(file_dialog::beside(&path))
        };
        let then = move |this: &mut Self, free: Result<_, _>, window: &mut Window, cx: &mut Context<Self>| {
            this.back_to_naming(window, cx);
            match free {
                Ok(Some(path)) => {
                    let save = SaveAs {
                        path,
                        exactly,
                        taken: None,
                    };
                    this.give(Answer::Save(save), window, cx);
                }
                Ok(None) => this.focus_name(window, cx),
                Err(error) => this.came(Err(error), window, cx),
            }
        };
        self.ask(Step::Giving { long: false }, answering, then, window, cx);
    }

    /// Another kind of file was chosen. The program hears of it, as it may have controls that go with it, and puts the
    /// kind's extension on the name of a file to save.
    pub(super) fn choose_kind(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        self.kinds.choose(pick);
        self.list_kind(cx);
        match pick {
            Pick::Kind(index) => self.tell(Aside::Kind(index), window, cx),
            Pick::Every => cx.notify(),
        }
    }

    /// Tells the dialog something beside its answer, once it is done with what it was told before.
    pub(super) fn tell(&mut self, aside: Aside, window: &mut Window, cx: &mut Context<Self>) {
        self.asides.push_back(aside);
        if matches!(self.step, Step::Naming) {
            self.back_to_naming(window, cx);
        }
    }

    /// The answer is being named again, once the dialog was told what waits.
    fn back_to_naming(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.step = Step::Naming;
        if let Some(aside) = self.asides.pop_front() {
            self.tell_now(aside, false, window, cx);
        }
    }

    /// Tells the dialog `aside`. It gives the name it makes of the one in the box, and its program's controls as they
    /// are then. With the main button `pressed`, that is the answer.
    fn tell_now(&mut self, aside: Aside, pressed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.name_for_program(window, cx);
        let before = self.naming.text().to_owned();
        let dialog = self.asked.dialog.clone();
        let telling = move || {
            let name = match aside {
                Aside::Kind(index) => dialog.choose_kind(index, name.as_deref().unwrap_or_default())?,
                Aside::Use(control) => dialog.uses(&control, name.as_deref())?,
            };
            Ok((name, dialog.controls()))
        };
        let then = move |this: &mut Self, told: Told, window: &mut Window, cx: &mut Context<Self>| {
            let pressed = matches!(this.step, Step::Aside { pressed: true });
            let (name, controls) = match told {
                Ok(told) => told,
                Err(error) => {
                    this.came(Err(error), window, cx);
                    return;
                }
            };
            // What was typed meanwhile stays.
            if this.saves() && name != before && this.naming.text() == before {
                this.naming.renamed(&name, window, cx);
                this.follow(window, cx);
            }
            this.controls.show(controls, window, cx);
            this.step = Step::Naming;
            if let Some(next) = this.asides.pop_front() {
                this.tell_now(next, pressed, window, cx);
            } else if pressed {
                this.press(window, cx);
            }
        };
        self.ask(Step::Aside { pressed }, telling, then, window, cx);
    }

    /// The name of the file to save as it is in the box now, for the program to change. `None` in another dialog, whose
    /// box the program has no say in.
    fn name_for_program(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        if !self.saves() {
            return None;
        }
        // A file that is selected only lends its name.
        if self.naming.is_of_rows() {
            self.forget_typed(window, cx);
        }
        Some(self.naming.text().to_owned())
    }

    /// Takes `step` while `work` asks the dialog or the disk on another thread, and does `then` with what came of it.
    fn ask<T: Send + 'static>(
        &mut self,
        step: Step,
        work: impl FnOnce() -> T + Send + 'static,
        then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step = step;
        let working = cx.background_spawn(async move { work() });
        // Dropped once the work is done: it only says that the wait is a long one.
        let waiting = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LONG).await;
            this.update(cx, |this: &mut Self, cx| {
                if let Step::Giving { long } = &mut this.step {
                    *long = true;
                    cx.notify();
                }
            })
            .ok();
        });
        cx.spawn_in(window, async move |this, cx| {
            let done = working.await;
            drop(waiting);
            this.update_in(cx, |this, window, cx| {
                // Nothing that comes later counts once the dialog is done with.
                if !matches!(this.step, Step::Closing) {
                    then(this, done, window, cx);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Escape: back to the name from the question, and otherwise nothing is chosen.
    pub fn give_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.step, Step::Replaces(_)) {
            self.keep_file(window, cx);
        } else {
            cx.emit(AnswerBarEvent::Done(Done::Cancelled));
        }
    }

    /// Where the file of the question is: its folder's name.
    pub(super) fn folder_name(path: &Path) -> String {
        path.parent()
            .map(|folder| Location::from_path(folder).base_name().into_owned())
            .unwrap_or_default()
    }
}
