//! What goes wrong with servers, in words for the person.

use glint_plugin::fault::Fault;
use glint_plugin::say;

/// What something comes to that a server is asked for.
pub type Came<T = ()> = Result<T, Wrong>;

/// Why it came to nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    /// A server has answered, and didn't do what it was asked for.
    No(No),
    /// A server doesn't answer, or not any more.
    Gone(String),
    /// The server shows a key that nobody has agreed to yet, or another one than before.
    UnknownKey(UnknownKey),
    /// Nothing that a server has to do with: something is filled in wrongly, the person has stopped it, or Glint didn't let
    /// the plugin do it.
    Here(Fault),
}

/// What a server says when it doesn't do something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct No {
    /// Why it didn't, for the person.
    pub why: String,
    /// The same for the code.
    pub code: Code,
}

/// By what the code knows why a server didn't do something.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Code {
    /// It knows nothing of it.
    None,
    /// The code of SFTP.
    Sftp(u32),
    /// What a service says that speaks S3.
    S3 {
        /// The status of its answer.
        status: u64,
        /// What it calls that: `NoSuchKey`. It is empty where a gateway answers.
        code: String,
        /// The region that it wants a signature for, when it was one for another.
        region: Option<String>,
    },
}

/// The key that a server shows, and that the person hasn't agreed to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownKey {
    /// Its fingerprint: `SHA256:…`.
    pub key: String,
    /// Whether they have agreed to another one before, or `ssh` knows one.
    pub is_changed: bool,
}

impl Wrong {
    /// Something that the person reads.
    pub fn said(why: impl Into<String>) -> Self {
        Self::Here(Fault::said(why))
    }

    /// A server didn't do it, and says nothing more that the code could use.
    pub fn no(why: impl Into<String>) -> Self {
        Self::No(No {
            why: why.into(),
            code: Code::None,
        })
    }

    /// Whether the person has stopped it.
    #[must_use]
    pub fn is_stop(&self) -> bool {
        *self == Self::Here(Fault::Stopped)
    }

    /// The same, when it came in place of an answer: whatever Glint says of the connection means that the server is gone.
    #[must_use]
    pub fn in_place_of_an_answer(self) -> Self {
        match self {
            Self::Here(Fault::Said(why)) => Self::Gone(why),
            other => other,
        }
    }

    /// Why something failed, for a list of all that did.
    ///
    /// # Errors
    ///
    /// The fault itself, when it is one in the code, or the person has stopped it.
    pub fn reason(self) -> Came<String> {
        match self {
            Self::No(No { why, .. }) | Self::Gone(why) | Self::Here(Fault::Said(why)) => Ok(why),
            Self::UnknownKey(key) => Ok(key.reason()),
            Self::Here(Fault::Refused(_)) => Ok(say!(
                "Glint doesn't let a plugin write files of this type, as they can be programs"
            )),
            other @ Self::Here(_) => Err(other),
        }
    }
}

impl UnknownKey {
    fn reason(&self) -> String {
        if self.is_changed {
            say!("The server shows another key than before")
        } else {
            say!("This PC doesn't know the server yet")
        }
    }
}

impl From<Fault> for Wrong {
    fn from(fault: Fault) -> Self {
        Self::Here(fault)
    }
}

impl From<Wrong> for Fault {
    fn from(wrong: Wrong) -> Self {
        match wrong {
            Wrong::No(No { why, .. }) | Wrong::Gone(why) => Self::Said(why),
            Wrong::UnknownKey(key) => Self::Said(key.reason()),
            Wrong::Here(fault) => fault,
        }
    }
}

/// Nothing is there.
#[must_use]
pub fn missing() -> String {
    say!("There is no such file or folder on the server")
}

/// The person may not do that there.
#[must_use]
pub fn forbidden() -> String {
    say!("The server doesn't allow you to do that")
}

/// A name has something else already.
#[must_use]
pub fn taken() -> String {
    say!("There is something with this name already")
}

/// The server has no room.
#[must_use]
pub fn full() -> String {
    say!("There is no room left on the server")
}
