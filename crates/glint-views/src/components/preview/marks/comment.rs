//! The box with the items' comment, and how what is typed in it stands to what the files have.

use crate::kit::TextareaState;
use crate::kit::prelude::*;
use crate::t;
use glint_model::marks::{COMMENT_CAP, Change, tidy_comment};

/// What became of the comment sent last.
#[derive(Debug, PartialEq, Eq)]
enum Sent {
    /// None was sent, or there is nothing left to say about it.
    Nothing,
    /// It is on its way.
    OnItsWay(String),
    /// Every item took it, a moment ago.
    Saved,
    /// Some item didn't take it.
    Refused(String),
}

/// Why what is typed is sent now.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sending {
    /// The person asks for it, also for what was refused before.
    Asked,
    /// The keyboard left the box.
    Left,
    /// The box goes to other items, or away, and what is typed with it. A comment that is too long is sent as well: its
    /// refusal says that it wasn't saved.
    Last,
}

/// How what is in the box stands to what the files have.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Standing {
    /// It is what they have, or will have in a moment.
    Same,
    /// It isn't what they have, and wasn't sent.
    Typed,
    /// It is longer than they can have.
    TooLong,
    /// It was sent, and some item didn't take it.
    Refused,
    /// It was sent, and they have it since a moment ago.
    Saved,
}

/// The comment's box. What a person types in it is never replaced by what the files have: not while it is on its way
/// to them, and not after they refused it.
pub(super) struct Comment {
    input: Entity<TextareaState>,
    /// What the items have, as last read: what Escape puts back, and what is “unchanged”.
    given: String,
    sent: Sent,
    /// Counts the comments sent, so that an answer is told from one to an earlier comment.
    turn: u64,
}

impl Comment {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 6)
                .placeholder(t!("Add a comment"))
        });
        Self {
            input,
            given: String::new(),
            sent: Sent::Nothing,
            turn: 0,
        }
    }

    pub(super) fn input(&self) -> &Entity<TextareaState> {
        &self.input
    }

    pub(super) fn has_keyboard(&self, window: &Window, cx: &App) -> bool {
        self.input.read(cx).focus_handle(cx).is_focused(window)
    }

    /// Takes the comment the items have, as just read, or that they have `several`. It shows unless something else is
    /// typed.
    pub(super) fn give(&mut self, comment: Option<&str>, several: bool, window: &mut Window, cx: &mut App) {
        let held = self.input.read(cx).value();
        // While one is on its way, what was read may still be what it replaces.
        let typed = matches!(self.sent, Sent::OnItsWay(_)) || !self.is_theirs(&held);
        self.given = comment.unwrap_or_default().to_string();
        // The caret stays where it is in a comment that is the same.
        let fill = !typed && !self.is_theirs(&held);
        self.input.update(cx, |input, cx| {
            let placeholder = if several {
                t!("Several comments")
            } else {
                t!("Add a comment")
            };
            input.set_placeholder(placeholder, window, cx);
            if fill {
                input.set_value(self.given.clone(), window, cx);
            }
        });
    }

    /// What the items' comment is to become and the turn to answer with ([`Self::answered`]), when there is something
    /// to send. It counts as sent from here on.
    pub(super) fn send(&mut self, why: Sending, cx: &App) -> Option<(u64, Change)> {
        let typed = match self.standing(cx) {
            Standing::Same | Standing::Saved => false,
            Standing::Typed => true,
            Standing::TooLong => why == Sending::Last,
            Standing::Refused => why == Sending::Asked,
        };
        if !typed {
            return None;
        }
        let text = self.input.read(cx).value().to_string();
        self.turn += 1;
        self.sent = Sent::OnItsWay(text.clone());
        Some((self.turn, Change::Comment((!text.trim().is_empty()).then_some(text))))
    }

    /// The comment sent as `turn` was `taken` by every item, or not. An answer that comes after another was sent, or
    /// after the box went to other items, says nothing about it anymore.
    pub(super) fn answered(&mut self, turn: u64, taken: bool) {
        if turn != self.turn {
            return;
        }
        if let Sent::OnItsWay(text) = std::mem::replace(&mut self.sent, Sent::Nothing) {
            self.sent = if taken {
                self.given = tidy_comment(&text);
                Sent::Saved
            } else {
                Sent::Refused(text)
            };
        }
    }

    /// Has nothing more to say of a comment that was saved.
    pub(super) fn forget_saved(&mut self) {
        if self.sent == Sent::Saved {
            self.sent = Sent::Nothing;
        }
    }

    /// Escape: what the items have is back in the box, or what they will have once it gets there.
    pub(super) fn put_back(&mut self, window: &mut Window, cx: &mut App) {
        let text = match &self.sent {
            Sent::OnItsWay(text) => text.clone(),
            Sent::Nothing | Sent::Saved | Sent::Refused(_) => self.given.clone(),
        };
        self.input.update(cx, |input, cx| input.set_value(text, window, cx));
    }

    /// The box goes to other items: whatever it holds is the last ones', for the next ones' comment to replace.
    pub(super) fn leave_items(&mut self, cx: &App) {
        self.given = self.input.read(cx).value().to_string();
        self.sent = Sent::Nothing;
        self.turn += 1;
    }

    /// Whether `text` is what the items have. What saving would tidy in it makes no difference.
    fn is_theirs(&self, text: &str) -> bool {
        text == self.given || (text.len() <= COMMENT_CAP && tidy_comment(text) == self.given)
    }

    pub(super) fn standing(&self, cx: &App) -> Standing {
        let held = self.input.read(cx).value();
        match &self.sent {
            Sent::OnItsWay(text) if held.as_ref() == text => return Standing::Same,
            Sent::Refused(text) if held.as_ref() == text => return Standing::Refused,
            Sent::Saved if self.is_theirs(&held) => return Standing::Saved,
            // The box has something else by now, so what was sent says nothing about it.
            _ => {}
        }
        if !matches!(self.sent, Sent::OnItsWay(_)) && self.is_theirs(&held) {
            Standing::Same
        } else if held.len() > COMMENT_CAP {
            Standing::TooLong
        } else {
            Standing::Typed
        }
    }
}
