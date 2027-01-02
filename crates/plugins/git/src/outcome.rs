//! What came of something that Git was to do, as a page says it.

use glint_plugin::page::{Block, ui};

/// How it went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// It is done.
    Good,
    /// It isn't, and nothing is wrong with that.
    Info,
    /// It couldn't be done.
    Bad,
}

/// What came of something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// What the person reads.
    pub note: String,
    /// How it went.
    pub tone: Tone,
    /// What Git and its hooks said, when that has the reason.
    pub said: Option<String>,
}

impl Outcome {
    /// It is done.
    #[must_use]
    pub fn good(note: String) -> Self {
        Self {
            note,
            tone: Tone::Good,
            said: None,
        }
    }

    /// It isn't done, for a reason that is no fault.
    #[must_use]
    pub fn info(note: String) -> Self {
        Self {
            tone: Tone::Info,
            ..Self::good(note)
        }
    }

    /// It couldn't be done.
    #[must_use]
    pub fn bad(note: String) -> Self {
        Self {
            tone: Tone::Bad,
            ..Self::good(note)
        }
    }

    /// Git said this to it.
    #[must_use]
    pub fn said(self, said: impl Into<Option<String>>) -> Self {
        Self {
            said: said.into(),
            ..self
        }
    }

    /// Whether it is done.
    #[must_use]
    pub fn is_good(&self) -> bool {
        self.tone == Tone::Good
    }

    /// As a page says it.
    #[must_use]
    pub fn shown(&self) -> Block {
        let tone = match self.tone {
            Tone::Good => "good",
            Tone::Info => "info",
            Tone::Bad => "bad",
        };
        let said = self.said.as_ref().map(|said| ui::code(said, ""));
        vec![ui::note_in(&self.note, tone), said.into()].into()
    }
}
