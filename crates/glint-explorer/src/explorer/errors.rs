//! Why a call through the [`Source`](super::Source) failed, with one type for each kind of call. Each holds the
//! error glint-core gave, and turns into text only where it is shown.

use glint_core::SearchError;
use glint_core::cancel::{CANCELLED, Cancellable as _};
use glint_core::host::async_runtime::JoinError;
use glint_core::marks::apply::TakeBackError;
use glint_core::shell::WindowsError;
use glint_core::thumbs::folder_icon;
use glint_core::{access, archive, batch_rename, find, fsx, links, newmenu, queue, shell, sizes, versions};
use std::io;
use std::path::PathBuf;

/// Turns a glint-core error into the type's `Cancelled` when it says the work was stopped, and holds any other in
/// `$variant`.
macro_rules! from_cancellable {
    ($name:ident::$variant:ident($core:ty)) => {
        impl From<$core> for $name {
            fn from(error: $core) -> Self {
                if error.is_cancelled() {
                    Self::Cancelled
                } else {
                    Self::$variant(error)
                }
            }
        }
    };
}

/// Why Windows' shell failed to copy, move, rename, delete or restore items, or to empty the Recycle Bin.
#[derive(Debug, thiserror::Error)]
pub enum FileOpError {
    /// Windows' dialogs belong to a window, and Glint had none yet.
    #[error("{}", crate::t!("Glint has no window to ask from"))]
    NoWindow,
    #[error(transparent)]
    Shell(#[from] shell::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why a step couldn't be taken back, or done again.
#[derive(Debug, thiserror::Error)]
pub enum UndoError {
    #[error(transparent)]
    File(#[from] FileOpError),
    #[error(transparent)]
    Rename(#[from] batch_rename::Error),
    #[error(transparent)]
    Links(#[from] links::Error),
    /// A folder that was made for others couldn't be removed.
    #[error(transparent)]
    Folders(#[from] fsx::Error),
    /// A folder didn't get the look that it had.
    #[error(transparent)]
    FolderIcon(#[from] folder_icon::Error),
    /// One item couldn't be taken back or done again; `reason` is core's words.
    // For translators: an item that Undo or Redo couldn't change, then why, as in "a.jpg: Access is denied."
    #[error("{}", crate::t!("{name}: {reason}", name = .name, reason = .reason))]
    Item { name: String, reason: String },
    /// An import couldn't be taken back at all.
    #[error(transparent)]
    TakeBack(#[from] TakeBackError),
    /// Taking back an import left `items` items as they were, as their marks may have been set since it; `name` is the
    /// first one's.
    #[error("{}", left_as_they_are(.name, *.items))]
    SetSince { name: String, items: usize },
    /// The item was written to since the undo, or another one has its name now. Settings' labels are one too.
    // For translators: why Redo (Ctrl+Y) did nothing. The name is a file's or a folder's, or the word "Labels".
    #[error("{}", crate::t!("“{name}” was changed or replaced since the undo", name = .name))]
    Changed { name: String },
    /// The item that the undo recycled was deleted for good or restored since.
    // For translators: why Redo (Ctrl+Y) did nothing. The name is a file's or a folder's.
    #[error("{}", crate::t!("“{name}” isn't in the Recycle Bin any more", name = .name))]
    NotInBin { name: String },
    /// Something has the place that the item goes to.
    #[error("{}", crate::t!("“{name}” is there already.", name = .name))]
    PlaceTaken { name: String },
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// The settings that a labels step puts back belong to a window that has closed.
    #[error("{}", crate::t!("Glint's window has closed"))]
    WindowClosed,
}

/// What [`UndoError::SetSince`] says: the items a take back left as they were, by the first one's name or by count.
fn left_as_they_are(name: &str, items: usize) -> String {
    let said = if items == 1 {
        crate::t!(
            "Left “{name}” as it is, as its marks may have changed since the import",
            name = name
        )
    } else {
        crate::t!(
            "Left {what} as they are, as their marks may have changed since the import",
            what = glint_model::format::plural(items, "item")
        )
    };
    said.to_string()
}

/// Why the clipboard wasn't read, written or emptied, or what it holds wasn't pasted as a file.
#[derive(Debug, thiserror::Error)]
pub enum ClipboardError {
    /// Windows opens the clipboard for a window, and Glint had none yet.
    #[error("{}", crate::t!("Glint has no window to reach the clipboard from"))]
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
    #[error("{}", crate::t!("Glint has no window to open it from"))]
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
    #[error("{}", crate::t!("Glint has no window to ask from"))]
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
    #[error("{}", crate::t!("Windows doesn't know the folder “{path}”", path = .0.display()))]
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
    #[error("{}", CANCELLED)]
    Cancelled,
    #[error(transparent)]
    Archive(archive::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

from_cancellable!(ArchiveError::Archive(archive::Error));

/// Why a disc or disk image wasn't mounted.
#[derive(Debug, thiserror::Error)]
pub enum MountError {
    /// Windows mounts an image from a window, and Glint had none yet.
    #[error("{}", crate::t!("Glint has no window to mount from"))]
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

/// Why a typed location wasn't found.
#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    /// Reading the archive the location is in was stopped, and nothing is shown.
    #[error("{}", CANCELLED)]
    Cancelled,
    #[error(transparent)]
    Disk(fsx::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

from_cancellable!(ResolveError::Disk(fsx::Error));

/// Why this account didn't get access to a folder Windows keeps closed.
#[derive(Debug, thiserror::Error)]
pub enum AccessError {
    /// The approval Windows asked for was declined, and nothing is shown.
    #[error("{}", CANCELLED)]
    Cancelled,
    /// Windows asks for approval from a window, and Glint had none yet.
    #[error("{}", crate::t!("Glint has no window to ask from"))]
    NoWindow,
    #[error(transparent)]
    Access(access::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

from_cancellable!(AccessError::Access(access::Error));

/// Why a drive wasn't ejected.
#[derive(Debug, thiserror::Error)]
pub enum EjectError {
    /// Windows ejects a drive from a window, and Glint had none yet.
    #[error("{}", crate::t!("Glint has no window to eject from"))]
    NoWindow,
    #[error(transparent)]
    Shell(#[from] shell::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why Windows' shell didn't take items out of Recent, set the desktop background, turn a picture or change where
/// cloud files are kept.
#[derive(Debug, thiserror::Error)]
pub enum ShellError {
    #[error(transparent)]
    Shell(#[from] shell::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why a search by name was refused, didn't start, or stopped partway.
#[derive(Debug, thiserror::Error)]
pub enum FindError {
    /// Core's search isn't set up yet.
    #[error("{}", crate::t!("Glint's search isn't ready yet"))]
    NotReady,
    /// Core refused the search, or it failed as it ran.
    #[error(transparent)]
    Find(#[from] find::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why a search inside files didn't start.
#[derive(Debug, thiserror::Error)]
pub enum InsideError {
    /// A newer search replaced it, or it was stopped as it started, and nothing is shown.
    #[error("{}", CANCELLED)]
    Cancelled,
    /// Core sends what a search finds to a window, and Glint had none yet.
    #[error("{}", crate::t!("Glint's window isn't open"))]
    NoWindow,
    /// Core's search isn't set up yet.
    #[error("{}", crate::t!("Glint's search isn't ready yet"))]
    NotReady,
    /// Core couldn't start it: the folder isn't there, ripgrep is missing or wouldn't start, or the words aren't a
    /// pattern it takes.
    #[error(transparent)]
    Search(SearchError),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

from_cancellable!(InsideError::Search(SearchError));

/// Why a folder's subfolders weren't measured.
#[derive(Debug, thiserror::Error)]
pub enum SizesError {
    /// Stop, or a newer measurement in the same tab, came first, and nothing is shown.
    #[error("{}", CANCELLED)]
    Cancelled,
    /// Core's measuring isn't set up yet.
    #[error("{}", crate::t!("Glint's folder sizes aren't ready yet"))]
    NotReady,
    #[error(transparent)]
    Sizes(sizes::Error),
    /// The call on core's runtime gave no answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

from_cancellable!(SizesError::Sizes(sizes::Error));

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::i18n::{Language, speaking};

    /// Glint's own words in these errors are said in the interface's language where they are shown. They were
    /// English whatever the language.
    #[test]
    fn glints_words_in_these_errors_are_said_in_the_interfaces_language() {
        let marks = || UndoError::Item {
            name: "a.jpg".into(),
            reason: "read-only".into(),
        };
        let gone = || RevealError::UnknownFolder(PathBuf::from(r"C:\Gone"));
        let said = speaking(Language::Pseudo, || {
            [
                FileOpError::NoWindow.to_string(),
                marks().to_string(),
                UndoError::Changed { name: "a.jpg".into() }.to_string(),
                UndoError::NotInBin { name: "a.jpg".into() }.to_string(),
                UndoError::PlaceTaken { name: "a.jpg".into() }.to_string(),
                ClipboardError::NoWindow.to_string(),
                OpenError::NoWindow.to_string(),
                OpenWithError::NoWindow.to_string(),
                gone().to_string(),
                MountError::NoWindow.to_string(),
                AccessError::NoWindow.to_string(),
                EjectError::NoWindow.to_string(),
                SizesError::NotReady.to_string(),
            ]
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
        assert_eq!(said[1], "[a.jpg: read-only ·]");
        assert!(said[8].contains(r"“C:\Gone”"), "{}", said[8]);
        let english = speaking(Language::En, || [marks().to_string(), gone().to_string()]);
        assert_eq!(
            english,
            ["a.jpg: read-only", r"Windows doesn't know the folder “C:\Gone”"]
        );
    }
}
