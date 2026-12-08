//! Why a call through the [`Source`](super::Source) failed, with one type for each kind of call. Each holds the
//! error glint-core gave, and only the notice that shows it turns it into text.

use glint_core::host::async_runtime::JoinError;
use glint_core::{fsx, newmenu, queue, shell};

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
