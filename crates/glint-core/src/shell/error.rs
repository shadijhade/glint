//! The errors of this module's operations.

use super::Back;
use crate::host::async_runtime::JoinError;
use crate::remote::smb::Refusal;
use crate::{fsx, host, said};
use glint_model::custom::MOST_RUNS;
use glint_model::english;
use glint_model::paths::into_text;
use glint_win::CallError;
use glint_win::clipboard::{OpenError, PutError};
use glint_win::shell::ItemsError;
use std::io;
use std::path::PathBuf;
use windows::core::HRESULT;

/// The code and the message of an error from Windows. A `windows::core::Error` can also hold a COM object, which must
/// not outlive the COM apartment it comes from. [`in_sta`](super::in_sta) returns errors after it has closed its
/// apartment.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct WindowsError {
    /// The `HRESULT` Windows answered with.
    pub code: HRESULT,
    /// Windows' text for the code, in the user's language.
    pub message: String,
}

impl From<windows::core::Error> for WindowsError {
    fn from(e: windows::core::Error) -> Self {
        Self {
            code: e.code(),
            message: e.message(),
        }
    }
}

impl From<CallError> for WindowsError {
    fn from(e: CallError) -> Self {
        windows::core::Error::from(e).into()
    }
}

/// Why an operation in this module failed. The window shows the text, Glint's words in the interface's language and
/// Windows' as it gives them.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The operation would write into a Previous versions folder.
    #[error("{}", said(english!("Previous versions are read-only: copy what you need out of them"), &[]))]
    ReadOnlyShadowCopy,
    /// Windows couldn't find an item or the folder it goes to.
    #[error("{path}: {error}")]
    Item {
        /// The item's path.
        path: String,
        /// What Windows answered.
        error: WindowsError,
    },
    /// Windows reads the path as another item's, as it drops the dots and spaces that end a name. Holds that name.
    #[error("{}", said(english!("The name “{name}” ends in a dot or a space. Windows can't copy, move or delete such an item: rename it first."), &[("name", .0.as_str())]))]
    LooseEnding(String),
    /// The folder an item goes back to was gone and couldn't be made again.
    #[error("{path}: {error}")]
    Folder {
        /// The folder's path.
        path: String,
        /// Why it couldn't be made.
        error: io::Error,
    },
    /// Another app has the clipboard open.
    #[error("{}", said(english!("Another app is using the clipboard. Try again."), &[]))]
    ClipboardBusy,
    /// An image was too big to read into memory.
    #[error("{}", said(english!("Out of memory"), &[]))]
    OutOfMemory,
    /// Windows couldn't open the Properties window for the item.
    #[error("{}", said(english!("Windows couldn't show the properties"), &[]))]
    NoProperties,
    /// Windows refused to open the item because of its permissions.
    #[error("{}", said(english!("Windows doesn't let your account open it."), &[]))]
    AccessDenied,
    /// The item to open is gone.
    #[error("{}", said(english!("It isn't there anymore."), &[]))]
    NotFound,
    /// No item was given, or the shell couldn't find some of them.
    #[error("{}", said(english!("Some of these items no longer exist"), &[]))]
    ItemsNotFound,
    /// The terminal app couldn't be started.
    #[error("{}", said(english!("Couldn't open a terminal: {error}"), &[("error", &.0.to_string())]))]
    Terminal(io::Error),
    /// A command from the right-click menu that runs for each item was chosen on more than it can run for.
    #[error("{}", said(english!("It runs once for each item, for up to {count} at a time. Select fewer."), &[("count", &MOST_RUNS.to_string())]))]
    TooManyRuns,
    /// The items' paths are longer than the command line of the program they were for can be.
    #[error("{}", said(english!("There are too many items for one command line. Select fewer."), &[]))]
    LongCommandLine,
    /// A command from the right-click menu that Command Prompt would run was chosen in a network folder, where it can't
    /// start, and has nothing in it that says where its items are.
    #[error("{}", said(english!("Command Prompt can't start in a network folder. Put {token} in the command, as in “{example}”."), &[("token", "{folder}"), ("example", "cmd.exe /K pushd {folder}")]))]
    PromptInNetworkFolder,
    /// A command from the right-click menu would run in Command Prompt with command extensions off, where a name's
    /// `%` can't be kept from starting a variable.
    #[error("{}", said(english!("Command Prompt with /E:OFF can't keep a name with a % in it whole. Take /E:OFF out of the command."), &[]))]
    PromptNeedsExtensions,
    /// The program of a command from the right-click menu isn't there. Holds it as the command names it.
    #[error("{}", said(english!("Windows can't find the program {name}"), &[("name", .0.as_str())]))]
    NoProgram(String),
    /// The program of a command from the right-click menu couldn't be started.
    #[error("{}", said(english!("Couldn't start {name}: {error}"), &[("name", name.as_str()), ("error", &crate::fsx::words(error))]))]
    Program {
        /// The program, as the command names it.
        name: String,
        /// Why Windows couldn't start it.
        error: io::Error,
    },
    /// The path doesn't start with a drive letter.
    #[error("{}", said(english!("Only a drive with a letter can be ejected"), &[]))]
    NotADrive,
    /// Glint's own program is on the drive, which Windows can't eject while it runs.
    #[error("{}", said(english!("Glint is running from this drive. Quit Glint, then eject the drive in File Explorer."), &[]))]
    RunsFromHere,
    /// The drive was still there after Windows ejected it.
    #[error("{}", said(english!("Windows didn't eject it: something on it may still be open"), &[]))]
    NotEjected,
    /// Something on a USB disk, or on another partition of it, is open.
    #[error("{}", said(english!("Something on this disk is still open. Close the files and programs that use it, then try again."), &[]))]
    DiskInUse,
    /// The program or service of this name wouldn't let a USB disk go.
    #[error("{}", said(english!("{name} is still using this disk. Close it, then try again."), &[("name", .0.as_str())]))]
    DiskKeptBy(String),
    /// Windows doesn't let this account take a USB disk out.
    #[error("{}", said(english!("Windows doesn't let this account eject the disk"), &[]))]
    EjectNotAllowed,
    /// Windows couldn't take a USB disk out, for a reason nothing can be done about from here.
    #[error("{}", said(english!("Windows couldn't make the disk safe to take out: {error}"), &[("error", &crate::fsx::words(.0))]))]
    DiskStays(#[source] io::Error),
    /// Whether a cloud file stays on this PC couldn't be read or changed.
    #[error("“{}”: {error}", glint_model::paths::into_text(.path))]
    CloudPin {
        /// The file's path.
        path: PathBuf,
        /// What Windows answered, a file that isn't there included.
        #[source]
        error: WindowsError,
    },
    /// The thread that rotates the image panicked.
    #[error("{}", said(english!("Image rotation failed"), &[]))]
    RotationPanicked,
    /// The photo's orientation couldn't be read, so turning it would lose the one it has.
    #[error("{}", said(english!("The photo's orientation couldn't be read"), &[]))]
    NoOrientation,
    /// What [`in_sta`](super::in_sta) ran panicked.
    #[error("{}", said(english!("The operation failed unexpectedly"), &[]))]
    Panicked,
    /// A Windows call failed.
    #[error(transparent)]
    Windows(WindowsError),
    /// A path couldn't be resolved or used.
    #[error(transparent)]
    Fsx(#[from] fsx::Error),
    /// A file couldn't be read or written.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// The UI thread can't be reached.
    #[error(transparent)]
    Host(#[from] host::Error),
    /// The UI thread didn't run what it was given: the window closed first.
    #[error("{}", said(english!("The window closed before it could do this"), &[]))]
    NoAnswer(#[from] tokio::sync::oneshot::error::RecvError),
    /// Windows couldn't sign in to a share.
    #[error(transparent)]
    Share(#[from] Refusal),
    /// An item in a shadow copy has no name to copy it under.
    #[error("{}", said(english!("{path} has no name"), &[("path", .0.as_str())]))]
    NoName(String),
    /// An item couldn't be copied out of a shadow copy.
    #[error(
        "{}",
        said(english!("Couldn't copy {name}: {error}"), &[("name", name.as_str()), ("error", &crate::fsx::words(error))])
    )]
    CopyOut {
        /// The item's name.
        name: String,
        /// Why it couldn't be copied.
        error: io::Error,
    },
    /// These items are too big for the Recycle Bin, and are where they were.
    #[error("{}", said(english!("Too big for the Recycle Bin"), &[]))]
    TooBig(Vec<PathBuf>),
    /// The names of these items are taken where they go back to, and they are still in the Recycle Bin.
    #[error("{}", said(english!("“{name}” is there already."), &[("name", &first_name(.0))]))]
    Taken(Vec<Back>),
    /// Another item in the folder has the name that one was to be renamed to.
    #[error("{}", said(english!("“{name}” is there already."), &[("name", .0.as_str())]))]
    NameTaken(String),
    /// An operation on several items stopped after some were done. What was done is kept.
    #[error("{error}")]
    Incomplete {
        /// The items done before it stopped.
        done: Vec<super::Done>,
        /// Why it stopped.
        error: Box<Error>,
    },
}

impl Error {
    /// The items that were too big for the Recycle Bin, when that is why it failed.
    #[must_use]
    pub fn too_big(&self) -> Option<&[PathBuf]> {
        match self {
            Self::TooBig(paths) => Some(paths),
            Self::Incomplete { error, .. } => error.too_big(),
            _ => None,
        }
    }

    /// The items whose names were taken, when that is why they couldn't be restored.
    #[must_use]
    pub fn taken(&self) -> Option<&[Back]> {
        match self {
            Self::Taken(items) => Some(items),
            Self::Incomplete { error, .. } => error.taken(),
            _ => None,
        }
    }

    /// `error`, keeping the items an operation did before it failed: as it is when none were done.
    pub(crate) fn incomplete(mut done: Vec<super::Done>, error: Error) -> Self {
        match error {
            error if done.is_empty() => error,
            // A part of the operation had done some of its items too.
            Self::Incomplete { done: more, error } => {
                done.extend(more);
                Self::Incomplete { done, error }
            }
            error => Self::Incomplete {
                done,
                error: Box::new(error),
            },
        }
    }
}

/// The name of the first of `items`.
fn first_name(items: &[Back]) -> String {
    items.first().map(|item| into_text(&item.name)).unwrap_or_default()
}

impl From<windows::core::Error> for Error {
    fn from(e: windows::core::Error) -> Self {
        Self::Windows(e.into())
    }
}

impl From<CallError> for Error {
    fn from(e: CallError) -> Self {
        Self::Windows(e.into())
    }
}

impl From<OpenError> for Error {
    fn from(e: OpenError) -> Self {
        match e {
            OpenError::Busy(_) => Self::ClipboardBusy,
            OpenError::Window(e) => e.into(),
        }
    }
}

impl From<PutError> for Error {
    fn from(e: PutError) -> Self {
        match e {
            PutError::Lock => Self::OutOfMemory,
            PutError::Call(e) => e.into(),
        }
    }
}

impl From<ItemsError> for Error {
    fn from(e: ItemsError) -> Self {
        match e {
            ItemsError::NotFound(_) => Self::ItemsNotFound,
            ItemsError::Call(e) => e.into(),
        }
    }
}
