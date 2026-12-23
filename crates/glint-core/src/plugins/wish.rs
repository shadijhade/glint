//! What a plugin's code wants that only the window can give: something to ask the person, or that it has to do with its
//! own look.

use glint_model::plugins::look::{LookAnswer, LookAsk};
use std::path::PathBuf;
use tokio::sync::oneshot;

/// Something to ask the person. When this is dropped without an answer, they don't want it.
#[derive(Debug)]
pub enum Wish {
    /// A folder or a file, which the plugin has from then on.
    Pick {
        /// Which of the two.
        what: Picks,
        /// What it is for, in the plugin's words.
        title: Option<String>,
        /// The one that they picked, or `None` when they don't want to.
        answer: Reply<Option<PathBuf>>,
    },
    /// To reach a server from now on.
    Server {
        /// Its address: `https://files.example.com:8443`.
        address: String,
        /// Whether they let it.
        answer: Reply<bool>,
    },
    /// To open a page in the browser that isn't on a server which the plugin may reach. What it knows can be in the
    /// address.
    Visit {
        /// That address, whole.
        address: String,
        /// Whether they want it opened.
        answer: Reply<bool>,
    },
    /// To have something done with files.
    Plan {
        /// What it is all for, in the plugin's words.
        title: String,
        /// What is to be done, one after another.
        steps: Vec<Step>,
        /// The numbers of the steps that were done.
        answer: Reply<Vec<usize>>,
    },
}

/// What the person can pick for a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picks {
    /// A folder.
    Folder,
    /// A file with one of these extensions, each in lower case and without the dot. Without any, it can be every file.
    File(Vec<String>),
}

/// One thing that a plugin wants done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// The item that it is done with.
    pub path: PathBuf,
    /// Whether that is a folder.
    pub is_folder: bool,
    /// What becomes of it.
    pub what: Deed,
}

/// What becomes of an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Deed {
    /// It goes to the recycle bin.
    Recycle,
    /// It gets this name.
    Rename(String),
    /// It goes to this folder.
    Move(PathBuf),
    /// Another one like it goes to this folder.
    Copy(PathBuf),
}

/// Something that a plugin's code asks of the look. Without an answer, that is over for it.
#[derive(Debug)]
pub struct AskedLook {
    /// What it is.
    pub ask: LookAsk,
    /// What there is to say to it, or why it can't be done, in words for the person.
    pub answer: Reply<Result<LookAnswer, String>>,
}

/// Whoever waits for an answer.
#[derive(Debug)]
pub struct Reply<T>(oneshot::Sender<T>);

impl<T> Reply<T> {
    /// What a question is answered with, and the answer. That is `None` when this is dropped without one.
    pub fn new() -> (Self, impl Future<Output = Option<T>>) {
        let (sends, answer) = oneshot::channel();
        (Self(sends), async move { answer.await.ok() })
    }

    /// This is the answer.
    pub fn give(self, answer: T) {
        // Nobody may wait for it any more.
        let _ = self.0.send(answer);
    }
}
