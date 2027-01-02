//! What a program is here, and what winget and Scoop both do with one.

use crate::about::About;
use crate::terminal::{Ended, Hears};
use crate::{scoop, winget};
use glint_plugin::fault::Fault;
use glint_plugin::say;
use std::future::poll_fn;
use std::pin::pin;
use std::task::Poll;

/// Why winget or Scoop didn't say or do something.
#[derive(Debug, Clone, PartialEq)]
pub enum Wrong {
    /// It isn't on this PC, or Windows doesn't start it: how Glint says that.
    NotStarted(String),
    /// winget's sources have these terms, and nothing comes from them before the person agreed.
    WantsAgreement(String),
    /// All else.
    Here(Fault),
}

/// What came of asking winget or Scoop.
pub type Came<T = ()> = Result<T, Wrong>;

impl From<Fault> for Wrong {
    fn from(fault: Fault) -> Self {
        Self::Here(fault)
    }
}

impl From<Wrong> for Fault {
    fn from(wrong: Wrong) -> Self {
        match wrong {
            Wrong::NotStarted(why) => Self::Said(why),
            Wrong::WantsAgreement(_) => Self::Said(say!(
                "The sources of winget have terms. It says nothing before you agree to them"
            )),
            Wrong::Here(fault) => fault,
        }
    }
}

impl Wrong {
    /// What to tell the person, where that is for them. The plugin itself is at fault otherwise, or nobody waits any more.
    pub fn for_person(self) -> Result<String, Fault> {
        match Fault::from(self) {
            Fault::Said(why) => Ok(why),
            fault => Err(fault),
        }
    }
}

/// What both come to, or why one of them failed: the first that does. Nobody waits for the other one then.
pub async fn both<A, B>(one: impl Future<Output = Came<A>>, other: impl Future<Output = Came<B>>) -> Came<(A, B)> {
    let (mut one, mut other) = (pin!(one), pin!(other));
    let (mut first, mut second) = (None, None);
    poll_fn(move |context| {
        if first.is_none()
            && let Poll::Ready(came) = one.as_mut().poll(context)
        {
            first = Some(came?);
        }
        if second.is_none()
            && let Poll::Ready(came) = other.as_mut().poll(context)
        {
            second = Some(came?);
        }
        match (first.take(), second.take()) {
            (Some(first), Some(second)) => Poll::Ready(Ok((first, second))),
            not_yet => {
                (first, second) = not_yet;
                Poll::Pending
            }
        }
    })
    .await
}

/// A program, as winget or Scoop has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// Who has it.
    pub manager: Manager,
    /// What it is called there.
    pub id: String,
    /// What people call it.
    pub name: String,
    /// The version on this PC, or the one that can be installed. It is empty when nobody knows it.
    pub version: String,
    /// winget's source or Scoop's bucket. It is empty when that isn't said.
    pub source: String,
    /// The version that it can be updated to.
    pub newer: Option<String>,
    /// Whether it brings its updates itself, so that nobody has to do this here.
    pub updates_itself: bool,
    /// Whether Scoop has it for all who use this PC, and not for this person alone.
    pub is_for_all: bool,
    /// Whether winget has more than one version of it on this PC.
    pub is_twice: bool,
}

impl Program {
    /// One of which only this is known.
    #[must_use]
    pub fn new(manager: Manager, id: &str, name: &str, version: &str, source: &str) -> Self {
        Self {
            manager,
            id: id.to_owned(),
            name: name.to_owned(),
            version: version.to_owned(),
            source: source.to_owned(),
            newer: None,
            updates_itself: false,
            is_for_all: false,
            is_twice: false,
        }
    }

    /// Whether it came here in another way. winget has only the name for it that Windows has.
    #[must_use]
    pub fn is_elsewhere(&self) -> bool {
        self.id.starts_with("ARP\\") || self.id.starts_with("MSIX\\")
    }

    /// What tells a program from all others.
    #[must_use]
    pub fn key(&self) -> String {
        format!("{} {}", self.manager.id(), self.id)
    }

    /// Whether `other` is the same program, maybe in another version.
    #[must_use]
    pub fn is(&self, other: &Self) -> bool {
        self.manager == other.manager && self.id == other.id
    }
}

/// What a manager says of this PC.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Known {
    /// What is there. Those with a `newer` version can be updated.
    pub programs: Vec<Program>,
    /// Why newer versions can be missing, if they can.
    pub doubt: String,
    /// Whether it writes so little of long names that nobody could use them. The programs with those are missing.
    pub is_cut: bool,
    /// What went wrong, when it could say only a part of what it knows.
    pub trouble: String,
}

/// What came of an update, an installation or a removal.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Outcome {
    /// Whether it is done.
    pub is_done: bool,
    /// What else there is to say: why it failed, or what the person still has to do.
    pub text: String,
    /// Whether the program has terms that the person has to agree to first. They are among what was written.
    pub has_terms: bool,
}

/// winget or Scoop: what it knows, and what it can be told to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    /// The one that comes with Windows.
    Winget,
    /// The one that keeps programs in a folder of the person's.
    Scoop,
}

impl Manager {
    /// How the plugin keeps it.
    const fn id(self) -> &'static str {
        match self {
            Self::Winget => "winget",
            Self::Scoop => "scoop",
        }
    }

    /// What it is called on a page.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Winget => "winget",
            Self::Scoop => "Scoop",
        }
    }

    /// What is on this PC.
    pub async fn look(self) -> Came<Known> {
        match self {
            Self::Winget => winget::look().await,
            Self::Scoop => scoop::look().await,
        }
    }

    /// Looks for programs that can be installed.
    pub async fn find(self, words: &str) -> Came<Vec<Program>> {
        match self {
            Self::Winget => winget::find(words).await,
            Self::Scoop => scoop::find(words).await,
        }
    }

    /// Runs it with such arguments, for what is called `name`. `heard` gets each line that it writes.
    pub async fn does(self, args: Vec<String>, heard: Hears<'_>, name: &str) -> Came<(Outcome, Ended)> {
        match self {
            Self::Winget => winget::does(args, heard).await,
            Self::Scoop => scoop::does(args, heard, name).await,
        }
    }
}

impl Program {
    /// What is known of it.
    pub async fn about(&self) -> Came<About> {
        match self.manager {
            Manager::Winget => winget::about(self).await,
            Manager::Scoop => scoop::about(self).await,
        }
    }

    /// The arguments that have its manager update it.
    #[must_use]
    pub fn update(&self) -> Vec<String> {
        match self.manager {
            Manager::Winget => winget::update(self),
            Manager::Scoop => scoop::update(self),
        }
    }

    /// The same for its installation.
    #[must_use]
    pub fn install(&self) -> Vec<String> {
        match self.manager {
            Manager::Winget => winget::install(self),
            Manager::Scoop => scoop::install(self),
        }
    }

    /// The same for its removal.
    #[must_use]
    pub fn remove(&self) -> Vec<String> {
        match self.manager {
            Manager::Winget => winget::remove(self),
            Manager::Scoop => scoop::remove(self),
        }
    }
}
