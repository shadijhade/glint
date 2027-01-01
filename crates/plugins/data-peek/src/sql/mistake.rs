//! What can be wrong with a question.

use glint_plugin::fault::Fault;

/// What is wrong in a question, and where: `at` counts bytes from its beginning.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mistake {
    /// Where it is.
    pub at: usize,
    /// What it is, for the person.
    pub words: String,
}

impl Mistake {
    /// Something is wrong there.
    #[must_use]
    pub fn new(at: usize, words: String) -> Self {
        Self { at, words }
    }
}

/// Why a question can't be answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    /// It makes no sense.
    Mistake(Mistake),
    /// It does, but something else goes wrong.
    Fault(Fault),
}

/// What comes of a question or a part of it once it is understood.
pub type Understood<T = ()> = Result<T, Wrong>;

/// What comes of reading a question or a part of it.
pub type Read<T = ()> = Result<T, Mistake>;

impl From<Mistake> for Wrong {
    fn from(mistake: Mistake) -> Self {
        Self::Mistake(mistake)
    }
}

impl From<Fault> for Wrong {
    fn from(fault: Fault) -> Self {
        Self::Fault(fault)
    }
}

impl From<Wrong> for Fault {
    /// The same without the place.
    fn from(wrong: Wrong) -> Self {
        match wrong {
            Wrong::Mistake(mistake) => Self::said(mistake.words),
            Wrong::Fault(fault) => fault,
        }
    }
}
