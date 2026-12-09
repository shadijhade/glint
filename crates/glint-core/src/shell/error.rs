//! The errors of this module's operations.

use crate::host::async_runtime::JoinError;
use crate::remote::smb::Refusal;
use crate::{fsx, host};
use glint_win::CallError;
use glint_win::clipboard::PutError;
use glint_win::shell::ItemsError;
use std::io;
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

/// Why an operation in this module failed. The window shows the text.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The operation would write into a Previous versions folder.
    #[error("Previous versions are read-only: copy what you need out of them")]
    ReadOnlyShadowCopy,
    /// Windows couldn't find an item or the folder it goes to.
    #[error("{path}: {error}")]
    Item {
        /// The item's path.
        path: String,
        /// What Windows answered.
        error: WindowsError,
    },
    /// The folder of an item to restore couldn't be made again.
    #[error("{path}: {error}")]
    Folder {
        /// The folder's path.
        path: String,
        /// Why it couldn't be made.
        error: io::Error,
    },
    /// Another app has the clipboard open.
    #[error("Another app is using the clipboard. Try again.")]
    ClipboardBusy,
    /// An image was too big to read into memory.
    #[error("Out of memory")]
    OutOfMemory,
    /// Windows couldn't open the Properties window for the item.
    #[error("Windows couldn't show the properties")]
    NoProperties,
    /// Windows refused to open the item because of its permissions.
    #[error("Windows doesn't let your account open it.")]
    AccessDenied,
    /// The item to open is gone.
    #[error("It isn't there anymore.")]
    NotFound,
    /// No item was given, or the shell couldn't find some of them.
    #[error("Some of these items no longer exist")]
    ItemsNotFound,
    /// The terminal app couldn't be started.
    #[error("Couldn't open a terminal: {0}")]
    Terminal(io::Error),
    /// The path doesn't start with a drive letter.
    #[error("Only a drive with a letter can be ejected")]
    NotADrive,
    /// The drive was still there after Windows ejected it.
    #[error("Windows didn't eject it: something on it may still be open")]
    NotEjected,
    /// The cloud file is gone. Holds its path.
    #[error("Can't find “{0}”")]
    CloudFileNotFound(String),
    /// Whether a cloud file stays on this PC couldn't be changed.
    #[error("“{path}”: {error}")]
    CloudPin {
        /// The file's path.
        path: String,
        /// What Windows answered.
        error: WindowsError,
    },
    /// The thread that rotates the image panicked.
    #[error("Image rotation failed")]
    RotationPanicked,
    /// What [`in_sta`](super::in_sta) ran panicked.
    #[error("The operation failed unexpectedly")]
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
    /// The UI thread didn't run what it was given.
    #[error(transparent)]
    NoAnswer(#[from] tokio::sync::oneshot::error::RecvError),
    /// Windows couldn't sign in to a share.
    #[error(transparent)]
    Share(#[from] Refusal),
    /// An item in a shadow copy has no name to copy it under.
    #[error("{0} has no name")]
    NoName(String),
    /// An item couldn't be copied out of a shadow copy.
    #[error("Couldn't copy {name}: {error}")]
    CopyOut {
        /// The item's name.
        name: String,
        /// Why it couldn't be copied.
        error: io::Error,
    },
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
