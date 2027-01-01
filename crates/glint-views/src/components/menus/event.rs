//! What the menus tell the window when an item is chosen whose work belongs to another part of the app.
//!
//! Each variant names what was chosen and for which paths. What is for all that is selected has it as a shared list:
//! a menu has a row for each such command, and a copy for each row is a copy of every path selected. The host
//! ([`MenuHost`](super::MenuHost)) emits them; the workspace subscribes and hands each to its part. Everything that is a file operation the workspace already has
//! (Copy, Cut, Paste, Delete, Rename, Undo, Properties, Copy path) is a dispatched action instead, and navigation is
//! done by the menus themselves.

use crate::dialogs::batch_rename::Item;
use crate::explorer::{JobKind, QuarterTurn};
pub use glint_model::archives::CompressFormat;
use glint_model::custom::Target;
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use gpui_kit::SharedString;
use std::path::PathBuf;
use std::sync::Arc;

/// Which way a cloud file is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudPin {
    /// Always keep on this device.
    Keep,
    /// Free up space.
    Free,
    /// No longer always kept (back to automatic).
    Auto,
}

/// What a menu asked the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuEvent {
    /// "Restore": these entries go back where they were deleted from.
    Restore { paths: Arc<[PathBuf]> },
    /// "Empty the Recycle Bin"; the window confirms.
    EmptyRecycleBin,

    /// "Paste into folder" / "Paste" on a folder that isn't the one shown (`paste(folder)`).
    PasteInto { folder: PathBuf },
    /// "Paste into each selected folder".
    PasteIntoEach { folders: Vec<PathBuf> },
    /// "Paste with the copy queue".
    PasteQueued { folder: PathBuf },
    /// "Add to basket" (Ctrl+Shift+B): these items join what the basket holds.
    BasketAdd { paths: Arc<[String]> },
    /// The basket's "Move here": what it holds moves into the folder shown.
    BasketMove,
    /// The basket's "Copy here".
    BasketCopy,
    /// The basket's "Zip": what it holds into one zip file.
    BasketZip,
    /// The basket's "Batch rename".
    BasketRename,
    /// The basket's "Empty the basket".
    BasketEmpty,
    /// An item taken out of the basket.
    BasketRemove { path: String },
    /// "Paste as link": what is on the clipboard linked into the folder (junction, hardlink or shortcut).
    PasteAsLink { folder: PathBuf },
    /// "Extract here".
    ExtractHere { path: PathBuf },
    /// "Mount" a disk image.
    Mount { path: PathBuf },
    /// "Open with its app" on an archive, also when it is inside another archive.
    OpenWithItsApp { path: PathBuf, extract_first: bool },
    /// "Open with `<editor>`"; `extract_first` for a file in an archive or on a remote.
    OpenWithEditor {
        path: PathBuf,
        editor: PathBuf,
        extract_first: bool,
    },
    /// "Open with…" on a file in an archive: extract it, then show Windows' picker.
    OpenWithPicker { path: PathBuf },
    /// "Previous versions…" of a file, or "Previous versions of this folder".
    PreviousVersions { path: String },
    /// "Open in new window".
    OpenInNewWindow { folder: Location },
    /// "Open file location": the folder the item is in, with it selected.
    OpenFileLocation { path: PathBuf },
    /// "Remove from Recent".
    ForgetRecent { paths: Arc<[String]> },
    /// "Show in File Explorer".
    RevealInFileExplorer { paths: Arc<[PathBuf]> },
    /// "Show the archive in File Explorer": the archive file on disk.
    RevealArchive { archive: PathBuf },
    /// "Search here" on a folder: it opens, with the search box ready (names, and inside the files).
    SearchText { folder: String },

    /// "Copy to the other pane" / "Move to the other pane".
    CopyToOtherPane { paths: Arc<[PathBuf]>, kind: JobKind },
    /// "Compare…" two files: left then right as the panes have them.
    Compare { left: String, right: String },

    /// "Edit tags…".
    EditTags { paths: Arc<[String]> },
    /// One of the labels' dots pressed, or none.
    SetLabel {
        paths: Arc<[String]>,
        label: Option<String>,
    },
    /// "Comment…": Edit comment….
    EditComment { paths: Arc<[String]> },
    /// "Copy marks": the item's marks, as text.
    CopyMarks { path: String },
    /// "Paste marks": the copied marks given to the items.
    PasteMarks { paths: Arc<[String]> },
    /// "Clear marks": no label, no tags, no comment.
    ClearMarks { paths: Arc<[String]> },
    /// "Import marks…": from this file, or one asked for.
    ImportMarks { source: Option<String> },
    /// "Export marks…": everything marked below this folder.
    ExportMarks { folder: String },

    /// "Folder icon…" of a folder.
    FolderIcon { folder: PathBuf },
    /// "Folder sizes".
    FolderSizes,
    /// "Disk usage" of a folder that isn't the one open: it opens, as the map of what fills it.
    DiskUsage { folder: Location },
    /// "New > Text document".
    NewTextDocument,
    /// "New > `<kind>`": the kind's extension with its dot.
    NewOfKind { ext: String },
    /// "Rename items in this folder…": batch rename with every row of the folder.
    BatchRenameFolder,
    /// "Rename as" a saved pattern: the items renamed in one press, `{now}` standing for when the menu opened. The
    /// items are the menu's own, as its rows were named by them: the folder on screen may not list them (a side
    /// column's, the disk usage map's).
    RenameAs {
        items: Arc<[Item]>,
        pattern: String,
        now: i64,
    },
    /// One of New's quick folders: a folder of this name made in the open folder.
    NewFolderNamed { name: String },
    /// "Put in a new folder": these items go into a folder made beside them.
    PutInNewFolder { items: Arc<[FileEntry]> },
    /// "Take everything out of" this folder: what is in it goes up one level, and the empty folder goes.
    TakeOut { folder: FileEntry },
    /// "Edit quick renames…" and "Edit quick folders…": Settings, at the quick names.
    EditQuickNames,
    /// "Choose what this menu has…", in a menu whose rows are all hidden: Settings, at the list of them.
    EditMenuRows,
    /// "Compress to" a format.
    Compress {
        paths: Arc<[String]>,
        format: CompressFormat,
    },
    /// "Compress to > With a password…".
    CompressWithPassword { paths: Arc<[String]> },
    /// "Set as desktop background".
    SetWallpaper { path: PathBuf },
    /// "Set as Glint's wallpaper": these pictures, and no others, behind Glint's own window.
    SetOwnWallpaper { paths: Arc<[PathBuf]> },
    /// "Rotate right" / "Rotate left".
    Rotate { paths: Arc<[PathBuf]>, turn: QuarterTurn },
    /// "Always keep on this device" / "Free up space".
    CloudPin { paths: Arc<[PathBuf]>, state: CloudPin },

    /// "File X-Ray".
    XRay { path: String },
    /// "Check files in this folder": every file the checksum file at `path` lists, checked in the background.
    CheckSums { path: String },
    /// "Recent changes" in a folder.
    Timeline { folder: String },
    /// "Time Machine scrubber" in a folder (shadow copies, journal).
    OpenTimeMachine { folder: String },
    /// "Moved and deleted here".
    History { folder: String },

    /// "Clean up…".
    Cleanup { folder: String },
    /// "Share…": Windows' own Share flyout, for these files.
    Share { paths: Arc<[String]> },

    /// "Edit the connection…".
    EditConnection { id: String },
    /// "Remove the connection…".
    RemoveConnection { id: String },

    /// "Unblock": takes Windows' "downloaded" mark off these files.
    Unblock { paths: Arc<[PathBuf]> },
    /// "Copy picture": the picture itself, to the clipboard.
    CopyPicture { path: PathBuf },
    /// "Copy the text in it": the text Windows reads in a picture, to the clipboard.
    CopyTextIn { path: String },
    /// "Choose a folder…" under "Move or copy to": asks where these items go.
    ChooseSendTo { paths: Arc<[PathBuf]>, kind: JobKind },
    /// A command the person added to the menus, by its id in Settings. The rows of one menu share what they run on.
    CustomCommand { id: String, targets: Arc<[Target]> },
    /// The command called `label` of the plugin in the folder called `plugin`, whose row says `title`.
    PluginCommand {
        plugin: String,
        label: String,
        title: SharedString,
        targets: Arc<[Target]>,
    },
}
