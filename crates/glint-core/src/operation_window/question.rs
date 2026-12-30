//! Glint's window in the place of the dialog box in which Windows asks before another program deletes files.
//!
//! The dialog box stays the real one. It shows nothing and keeps the keyboard, so Enter, Esc, Tab, the letters of its buttons
//! and a screen reader do in it what they always do. Glint's window stands over it. It shows what the dialog box says and
//! which of its buttons has the keyboard ([`Question`]), and what is pressed there is pressed in the dialog box ([`answer`]).
//!
//! A dialog box that shows nothing with nothing in its place would leave the program stuck. So it is seen again when
//! Glint's window doesn't come soon ([`stands_in`]), and when Glint ends, as the other windows are.

use super::{InHand, MARK, claim, give_back, guard, program_of, watching};
use crate::crash;
use crate::host::{AppHandle, Event};
use glint_model::paths::into_text;
use glint_win::delete_question::{self, About, Answer, Said};
use glint_win::window::{Hwnd, Show};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long Glint's window has to come. Windows' dialog box is seen again after that.
const HERE_WITHIN: Duration = Duration::from_millis(700);
/// How often it is looked at which button has the keyboard, and whether the question has been answered.
const LOOK_EVERY: Duration = Duration::from_millis(30);

/// A question that Glint asks instead of Windows, all of it in Windows' words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// Windows' dialog box, which nobody sees.
    pub window: Hwnd,
    /// The program that asks, and what it calls itself.
    pub program: Option<PathBuf>,
    /// See [`program`](Self::program).
    pub called: String,
    /// What is to be deleted.
    pub about: About,
    /// Such as "Delete File".
    pub title: String,
    /// Such as "Are you sure you want to permanently delete this file?".
    pub text: String,
    /// What the one item is called. Empty for several.
    pub item: String,
    /// What Windows knows of it, such as "Size: 195 KB".
    pub details: Vec<String>,
    /// What is on the button for [`Answer::Yes`], with a `&` before its key.
    pub yes: String,
    /// The same for [`Answer::No`].
    pub no: String,
    /// The button that Enter and the space bar press.
    pub keyboard_on: Option<Answer>,
}

/// What Glint's window tells the thread that stays with a question.
enum Told {
    /// This window is in the place of the dialog box.
    Here(Hwnd),
    Pressed(Answer),
}

/// The questions that are asked now. Several programs can ask at once.
static OPEN: Mutex<Vec<(Question, Sender<Told>)>> = Mutex::new(Vec::new());

fn open() -> MutexGuard<'static, Vec<(Question, Sender<Told>)>> {
    OPEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Glint's window `ours` stands in the place of the dialog box `question` from now on. It is kept right above it.
pub fn stands_in(question: Hwnd, ours: Hwnd) {
    tell(question, Told::Here(ours));
}

/// Someone has pressed the button of `answer` in the place of the dialog box `question`.
pub fn answer(question: Hwnd, answer: Answer) {
    tell(question, Told::Pressed(answer));
}

fn tell(question: Hwnd, told: Told) {
    if let Some((_, to)) = open().iter().find(|(one, _)| one.window == question) {
        // It fails only for a question that has just been answered.
        let _ = to.send(told);
    }
}

/// Has a thread stay with the dialog box `window`, which asks before a delete of `about`, unless one does.
pub(super) fn take(window: Hwnd, about: About) {
    let Some(turn) = InHand::take(window) else { return };
    crate::spawn_or_note("delete-question", move || stay_with(turn.0, about));
}

/// Stays with `window` until the question is answered, Glint's window is late, or [`super::set_on`] says so.
fn stay_with(window: Hwnd, about: About) {
    let Some(app) = watching().app.clone() else { return };
    let Some(_only) = claim(window) else { return };
    let Some(_unseen) = Unseen::take(window) else { return };
    let Ok(said) = delete_question::read(window) else {
        return;
    };
    let (to, hear) = channel();
    follow(&Asked::new(app, question(window, about, said), to), &hear);
}

/// Has the dialog box do what Glint's window says, and Glint's window show what the dialog box does, until either has gone.
fn follow(asked: &Asked, hear: &Receiver<Told>) {
    let window = asked.window;
    let since = Instant::now();
    let mut ours = None;
    let mut came = false;
    while watching().on {
        // Windows says that it comes a moment before it does.
        let is_there = window.is_visible();
        came |= is_there;
        if came && !is_there || !window.is_window() {
            return;
        }
        match ours {
            // The program's window comes to the front together with its dialog box. What is right under that gets the mouse
            // as well as what is above, and is all that Windows gives to a program that isn't in front.
            Some(ours) if is_there && !Hwnd::is_next_to(ours, window) => Hwnd::put_above(ours, window),
            None if since.elapsed() >= HERE_WITHIN => {
                crash::note(format_args!(
                    "Glint's window for a delete question took too long, so Windows' is seen"
                ));
                return;
            }
            Some(_) | None => {}
        }
        asked.has_keyboard_on(delete_question::keyboard_on(window));
        match hear.recv_timeout(LOOK_EVERY) {
            Ok(Told::Here(window)) => ours = Some(window),
            // It fails only for one that has gone, which the next look finds.
            Ok(Told::Pressed(answer)) => drop(delete_question::give(window, answer)),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

fn question(window: Hwnd, about: About, said: Said) -> Question {
    let (program, called) = program_of(window);
    let text = |text| into_text(text).trim().to_owned();
    Question {
        window,
        program,
        called,
        about,
        title: text(said.title),
        text: text(said.text),
        item: text(said.item),
        details: text(said.details).lines().map(|line| line.trim().to_owned()).collect(),
        yes: text(said.yes),
        no: text(said.no),
        keyboard_on: delete_question::keyboard_on(window),
    }
}

/// A question that Glint's window asks for as long as this is kept.
struct Asked {
    app: AppHandle,
    window: Hwnd,
}

impl Asked {
    fn new(app: AppHandle, question: Question, to: Sender<Told>) -> Self {
        let window = question.window;
        open().push((question, to));
        let asked = Self { app, window };
        asked.emit();
        asked
    }

    fn has_keyboard_on(&self, button: Option<Answer>) {
        let is_new = open().iter_mut().any(|(question, _)| {
            question.window == self.window && std::mem::replace(&mut question.keyboard_on, button) != button
        });
        if is_new {
            self.emit();
        }
    }

    fn emit(&self) {
        let all = open().iter().map(|(question, _)| question.clone()).collect();
        self.app.emit(Event::DeleteQuestions(all));
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        open().retain(|(question, _)| question.window != self.window);
        self.emit();
    }
}

/// A dialog box that shows nothing. When this is dropped it is seen again, if it is still there.
struct Unseen(Hwnd);

impl Unseen {
    /// None when Windows doesn't let Glint do that, as with a program that has more rights.
    fn take(window: Hwnd) -> Option<Self> {
        window.set_mark(MARK, Some(std::process::id() as usize)).ok()?;
        let unseen = Self(window);
        // First, as it is about to be shown. The guard takes a moment to start.
        let is_faded = window.set_faded(true).is_ok();
        (is_faded && guard::hold(window)).then_some(unseen)
    }
}

impl Drop for Unseen {
    fn drop(&mut self) {
        give_back(self.0, Show::AsItWas);
        guard::let_go(self.0);
    }
}
