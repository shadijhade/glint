//! What Windows asks in the tile of another program's operation, while Glint's window asks it in the operation's card.
//!
//! Windows' window is hidden meanwhile. A question that nobody sees in Glint's window either would leave the program stuck,
//! so Windows' window asks it after all when Glint's doesn't come soon, has gone or hangs, and when it is Windows' that
//! doesn't take the answer ([`Open::is_lost`]).

use super::watching;
use crate::shell::progress::{self, Asked, What};
use glint_model::paths::into_text;
use glint_win::operation_window::{Answer, Question, Tiles};
use glint_win::window::Hwnd;
use std::time::{Duration, Instant};

/// How long Glint's window has to come. Where this is the first operation it has to be made, which a busy PC takes its time
/// for.
const HERE_WITHIN: Duration = Duration::from_secs(2);
/// How long Windows' window has to take an answer.
const TAKEN_WITHIN: Duration = Duration::from_secs(1);

/// Glint's window `ours` asks from now on what has the number `question` among the questions about other programs'
/// operations.
pub fn is_asked_in(question: u64, ours: Hwnd) {
    let operations = progress::operations();
    let is_open = |number: u64| {
        operations.iter().any(|one| match &one.what {
            What::Theirs(theirs) => theirs.question.as_ref().is_some_and(|asked| asked.id == number),
            What::Own(_) => false,
        })
    };
    let mut watch = watching();
    // No thread takes what was said of one that has been answered.
    watch.asked_in.retain(|(of, _)| is_open(*of));
    if is_open(question) {
        watch.asked_in.push((question, ours));
    }
}

/// A question that Glint's window asks.
pub(super) struct Open {
    /// What Glint's window is told of it.
    pub(super) asked: Asked,
    /// What Windows' window says.
    pub(super) said: Question,
    since: Instant,
    /// Glint's window, once it asks this.
    asked_in: Option<Hwnd>,
    /// Since when Windows' window hasn't taken an answer.
    refused: Option<Instant>,
}

impl Open {
    pub(super) fn new(said: Question) -> Self {
        let text = |text: &std::ffi::OsStr| into_text(text).trim().to_owned();
        let asked = Asked {
            id: progress::next_id(),
            text: text(&said.text),
            item: text(&said.item),
            details: text(&said.details).lines().map(|line| line.trim().to_owned()).collect(),
            is_folder: said.is_folder,
            answers: said.answers.clone(),
            for_all: said.for_all,
        };
        Self {
            asked,
            said,
            since: Instant::now(),
            asked_in: None,
            refused: None,
        }
    }

    /// Gives an answer, for all that the same is asked about where that is set, to Windows' window `window`, which has it
    /// in the tile of the operation with `bar`. True once that has taken it.
    pub(super) fn give(&mut self, tiles: &Tiles, window: Hwnd, bar: Hwnd, answer: (Answer, bool)) -> bool {
        let is_taken = tiles.answer(window, bar, &self.said, answer).unwrap_or(false);
        if !is_taken {
            self.refused.get_or_insert_with(Instant::now);
        }
        is_taken
    }

    /// Whether nobody can answer it, so that Windows' window has to ask.
    pub(super) fn is_lost(&mut self) -> bool {
        let number = self.asked.id;
        let mut watch = watching();
        if let Some((_, ours)) = watch.asked_in.extract_if(.., |(of, _)| *of == number).last() {
            self.asked_in = Some(ours);
        }
        drop(watch);
        let is_nowhere = match self.asked_in {
            Some(ours) => !ours.is_visible() || ours.is_hung(),
            None => self.since.elapsed() >= HERE_WITHIN,
        };
        is_nowhere || self.refused.is_some_and(|since| since.elapsed() >= TAKEN_WITHIN)
    }
}
