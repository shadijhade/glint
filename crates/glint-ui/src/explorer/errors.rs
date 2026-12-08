//! Why a call through the [`Source`](super::Source) failed, with one type for each kind of call. Each holds the
//! error glint-core gave, and only the notice that shows it turns it into text.

use glint_core::cancel::Cancellable as _;
use glint_core::host::async_runtime::JoinError;
use glint_core::shell::WindowsError;
use glint_core::{archive, fsx, newmenu, queue, shell, versions};
use std::io;
use std::path::PathBuf;

/// Why Windows' shell failed to copy, move, rename, delete or restore items, or to empty the Recycle Bin.
#[derive(Debug, thiserror::Error)]
pub enum FileOpError {
    /// Windows' dialogs belong to a window, and Glint had none yet.
    #[error("Glint has no window to ask from")]
    NoWindow,
    #[error(transparent)]
    Shell(#[from] shell::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why the clipboard wasn't read, written or emptied, or what it holds wasn't pasted as a file.
#[derive(Debug, thiserror::Error)]
pub enum ClipboardError {
    /// Windows opens the clipboard for a window, and Glint had none yet.
    #[error("Glint has no window to reach the clipboard from")]
    NoWindow,
    #[error(transparent)]
    Shell(#[from] shell::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why the copy queue didn't take a job.
#[derive(Debug, thiserror::Error)]
pub enum QueueError {
    #[error(transparent)]
    Queue(#[from] queue::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why a new folder or empty file wasn't made.
#[derive(Debug, thiserror::Error)]
pub enum CreateError {
    #[error(transparent)]
    Disk(#[from] fsx::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why the New menu's kinds weren't read, or a file of one of them wasn't made.
#[derive(Debug, thiserror::Error)]
pub enum NewMenuError {
    #[error(transparent)]
    NewMenu(#[from] newmenu::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why Windows didn't open an item as a double-click in File Explorer would.
#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    /// Windows opens an item from a window, and Glint had none yet.
    #[error("Glint has no window to open it from")]
    NoWindow,
    #[error(transparent)]
    Shell(#[from] shell::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why a file didn't open with its app, an app picked in Windows' Open with dialog, or an editor.
#[derive(Debug, thiserror::Error)]
pub enum OpenWithError {
    #[error(transparent)]
    Open(#[from] OpenError),
    /// Windows' Open with dialog belongs to a window, and Glint had none yet.
    #[error("Glint has no window to ask from")]
    NoWindow,
    #[error(transparent)]
    Shell(#[from] shell::Error),
    /// The editor didn't start.
    #[error(transparent)]
    Editor(io::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why File Explorer didn't show items selected.
#[derive(Debug, thiserror::Error)]
pub enum RevealError {
    /// Windows doesn't know the folder the items are in.
    #[error("Windows doesn't know the folder “{}”", .0.display())]
    UnknownFolder(PathBuf),
    /// File Explorer didn't open the folder and select the items.
    #[error(transparent)]
    NotShown(WindowsError),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why files weren't extracted from an archive or downloaded from a remote connection, an archive wasn't made, or a
/// staging folder wasn't deleted.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    /// The work was stopped, or newer work replaced it, and nothing is shown.
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Archive(archive::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// A stopped job comes back from core as one of its errors, and becomes [`ArchiveError::Cancelled`].
impl From<archive::Error> for ArchiveError {
    fn from(error: archive::Error) -> Self {
        if error.is_cancelled() {
            Self::Cancelled
        } else {
            Self::Archive(error)
        }
    }
}

/// Why a disc or disk image wasn't mounted.
#[derive(Debug, thiserror::Error)]
pub enum MountError {
    /// Windows mounts an image from a window, and Glint had none yet.
    #[error("Glint has no window to mount from")]
    NoWindow,
    #[error(transparent)]
    Shell(#[from] shell::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why a previous version of a file wasn't copied out to open.
#[derive(Debug, thiserror::Error)]
pub enum VersionError {
    #[error(transparent)]
    Version(#[from] versions::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}
