//! The plain types of the file operations part: what Windows' file engine is asked and answers, and the things the
//! model tells the workspace while it works (notices, questions, the "busy" toast). Undo's are in `undo_types.rs`.
//!
//! Nothing here touches GPUI or the disk. The wording each notice has is given in its doc (English, `{x}` marking what
//! goes in): the workspace says it with `t!`. `{what}` is always `plural(count, "item")` ("1 item", "3 items"), and a
//! name is the last part of a path (`base_name`, which keeps the whole path for a drive).

use super::types::TabId;
use super::undo_types::{UndoId, UndoWhat};
use glint_win::shell::device::is_on_device;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// One item to put somewhere under a name (`{ path, folder, name }`): Undo's way back for a move or a delete,
/// Restore's, and Sync's copies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveItem {
    /// Where the item is now (a Recycle Bin entry's `$R` path, the moved item's path…).
    pub path: PathBuf,
    /// The folder it goes into (made again if it's gone).
    pub folder: PathBuf,
    /// The name it gets there.
    pub name: OsString,
}

impl MoveItem {
    /// The way back for an item that went from `from` to `to`: into the folder of `from`, under the name it had
    /// there. `None` for a path with no folder above it (a drive).
    #[must_use]
    pub fn back(from: &Path, to: PathBuf) -> Option<Self> {
        Some(MoveItem {
            path: to,
            folder: from.parent()?.to_path_buf(),
            name: from.file_name()?.to_os_string(),
        })
    }
}

/// Which item Tab or Shift+Tab in the rename box goes on to, in the order the list shows
/// ([`Explorer::step_rename_in`](super::Explorer::step_rename_in)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameStep {
    /// Tab: the next item.
    Next,
    /// Shift+Tab: the item before.
    Previous,
}

/// Where Delete sends items ([`Explorer::delete_paths`](super::Explorer::delete_paths)).
pub use glint_core::shell::Deleting;

/// Whether Windows asks before it deletes items ([`FileOp::Delete`]).
pub use glint_core::shell::Confirmation;

/// What to do with an item to restore whose name is taken ([`FileOp::Restore`]).
pub use glint_core::shell::Taken;

/// What a drop does with the items dropped on a folder ([`Explorer::drop_files`](super::Explorer::drop_files)), as
/// the drives they are on and the keys held at the drop decide
/// ([`effect_for`](crate::platform::dragdrop::effect_for)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropAction {
    /// Copies them in.
    Copy,
    /// Moves them in.
    Move,
    /// Links them in.
    Link,
    /// Copies them in once the program that they are dragged out of has made them: they have no path yet.
    Fetch,
}

/// How files are on the clipboard ([`Explorer::copy_to_clipboard`](super::Explorer::copy_to_clipboard)).
pub use glint_core::shell::ClipboardMode;

/// What New makes ([`Explorer::new_item`](super::Explorer::new_item)).
pub use glint_core::fsx::NewItem;

/// A copy, move, rename, delete or restore through Windows' own file engine (progress, conflicts, Recycle Bin,
/// permission prompts).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileOp {
    /// Copies each of `sources` into the folder `dest`.
    Copy {
        /// Paths of the items to copy.
        sources: Vec<PathBuf>,
        /// The folder the copies go into.
        dest: PathBuf,
    },
    /// Moves each of `sources` into the folder `dest`.
    Move {
        /// Paths of the items to move.
        sources: Vec<PathBuf>,
        /// The folder the items go into.
        dest: PathBuf,
    },
    /// To the Recycle Bin or for good, as `how` says.
    Delete {
        /// Paths of the items to delete.
        paths: Vec<PathBuf>,
        /// To the Recycle Bin or for good.
        how: Deleting,
        /// Whether it is asked about first: by Glint for the Recycle Bin, by Windows for good.
        confirm: Confirmation,
    },
    /// Gives one item a new name in its own folder.
    Rename {
        /// Path of the item to rename.
        path: PathBuf,
        /// The new name, without a folder.
        name: OsString,
    },
    /// Undoing a move: each item back into its folder, made again if it's gone, as its name.
    MoveBack {
        /// The items to put back, each with the folder and name it goes to.
        items: Vec<MoveItem>,
    },
    /// Undoing a delete, or Restore in the Recycle Bin: its items back where they were, into their folder made
    /// again if it's gone.
    Restore {
        /// The items to put back, each with the folder and name it goes to.
        items: Vec<MoveItem>,
        /// What to do with one whose name is taken there.
        taken: Taken,
    },
    /// Delete for good in the Recycle Bin: its items by their paths there (asked first, by their names).
    Purge {
        /// Paths of the Recycle Bin entries (`$R` paths) to delete for good.
        paths: Vec<PathBuf>,
    },
    /// Each item copied into its folder as its name.
    CopyInto {
        /// The items to copy, each with the folder and name its copy gets.
        items: Vec<MoveItem>,
        /// What asks for it.
        by: CopyingInto,
    },
}

/// What copies items into folders of their own ([`FileOp::CopyInto`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyingInto {
    /// Sync in compare panes. What comes out of a previous version takes the place of what has its name.
    Sync,
    /// A paste into each of the selected folders.
    Paste,
}

impl FileOp {
    /// The items it is asked to do something with.
    pub(super) fn asked(&self) -> Vec<&Path> {
        match self {
            FileOp::Copy { sources: paths, .. }
            | FileOp::Move { sources: paths, .. }
            | FileOp::Delete { paths, .. }
            | FileOp::Purge { paths } => paths.iter().map(PathBuf::as_path).collect(),
            FileOp::Rename { path, .. } => vec![path],
            FileOp::MoveBack { items } | FileOp::Restore { items, .. } | FileOp::CopyInto { items, .. } => {
                items.iter().map(|item| item.path.as_path()).collect()
            }
        }
    }

    /// Whether it changes what is on a phone, a camera or a player.
    pub(super) fn changes_a_device(&self) -> bool {
        let (takes, into) = match self {
            FileOp::Copy { dest, .. } => (false, is_on_device(dest)),
            FileOp::Move { dest, .. } => (true, is_on_device(dest)),
            FileOp::CopyInto { items, .. } => (false, items.iter().any(|item| is_on_device(&item.folder))),
            FileOp::MoveBack { items } | FileOp::Restore { items, .. } => {
                (true, items.iter().any(|item| is_on_device(&item.folder)))
            }
            FileOp::Delete { .. } | FileOp::Purge { .. } | FileOp::Rename { .. } => (true, false),
        };
        into || takes && self.asked().into_iter().any(is_on_device)
    }
}

/// What became of one item asked for (`Performed.items`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemResult {
    /// Path of the item that was asked for.
    pub from: PathBuf,
    /// Where it is now (the copy, the item moved or renamed, its Recycle Bin entry); `None` when it's gone for
    /// good or was skipped.
    pub to: Option<PathBuf>,
}

/// What a file operation came to (`Performed`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Performed {
    /// False when the person cancelled in one of Windows' dialogs or skipped an item there, as one that is in use;
    /// what was done stays done.
    pub completed: bool,
    /// Whether they cancelled all of it, which leaves the rest of the items where they were. A skipped item doesn't.
    pub cancelled: bool,
    /// What became of each item asked for, and of what went to the Recycle Bin with one (the files of a web page) or
    /// for one (what had the name of an item restored). For a folder that was copied, moved or restored into one of its
    /// name, it is what went in, one by one: from where it was, or from the folder's path in the Recycle Bin. Windows
    /// says nothing of an item that was in use.
    pub items: Vec<ItemResult>,
    /// The items copied or moved whose marks didn't come along. They stay where they were.
    pub uncarried: Vec<glint_core::marks::carry::Uncarried>,
}

/// An item that an operation left somewhere: where it was, and where it is now.
pub(super) type Went<'a> = (&'a Path, &'a Path);

impl Performed {
    /// The items that are neither gone for good nor skipped.
    pub(super) fn went(&self) -> Vec<Went<'_>> {
        self.items
            .iter()
            .filter_map(|item| Some((item.from.as_path(), item.to.as_deref()?)))
            .collect()
    }
}

/// Files copied or cut, here or in File Explorer, as the clipboard holds them.
pub use glint_core::shell::ClipboardFiles;

/// A kind of file Windows' New menu makes (a Word document, a zip…).
pub use glint_core::newmenu::NewKind;

/// What the copy queue is asked to do.
pub use glint_core::queue::JobKind;

/// What the slow-work toast says, shown only when the work takes longer than half a second.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Working {
    /// `Copying {what}…`
    Copying(usize),
    /// `Moving {what}…`
    Moving(usize),
    /// `Deleting {what}…`
    Deleting(usize),
    /// `Restoring {what}…`
    Restoring(usize),
    /// `Undoing the move of 3 items…`, worded from what the step was; `Undoing…` while it waits for its turn, as those
    /// before it decide which step that is.
    Undoing(Option<UndoWhat>),
    /// `Redoing…`
    Redoing,
}

/// The slow-work toast comes and goes. The workspace shows a loading notice with the words of
/// [`Working`] on `Shown` and takes it away on `Ended`, and drives the taskbar button: indeterminate on
/// `Shown`, none once `Ended` says `idle` (nothing else is running).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BusyEvent {
    /// The toast is to appear, because the work has taken longer than half a second.
    Shown {
        /// Identifies the operation, and the same id comes back in its `Ended`.
        id: u64,
        /// What the toast says.
        what: Working,
    },
    /// `was_shown`: a `Shown` for this id was sent, so its toast is to go. `idle`: no operation is running now.
    Ended {
        /// Identifies the operation, as in `Shown`.
        id: u64,
        /// True when a `Shown` for this id was sent, so its toast is to go.
        was_shown: bool,
        /// True when no operation is running now.
        idle: bool,
    },
}

/// Why a copy into the other pane can't happen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtherPane {
    /// `Files can't go into the archive in the other pane: open a folder there first`
    ReadOnly,
    /// `Windows keeps the other pane's folder closed: open another one there to copy into`
    Closed,
    /// `Open a folder in the other pane first`
    NoFolder,
    /// `Already in the other pane's folder: open another one there first`
    Same,
}

/// What failed, for the title of the error notice that says why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failing {
    /// `Couldn't {move|copy} {what}`
    CopyOrMove {
        /// Whether it was a copy or a move.
        kind: JobKind,
        /// How many items were asked for.
        count: usize,
    },
    /// `Couldn't delete`
    Delete,
    /// `Couldn't delete {what}` (a drop on the Recycle Bin)
    DeleteItems {
        /// How many items were dropped.
        count: usize,
    },
    /// `Couldn't restore`
    Restore,
    /// `Couldn't rename “{name}”`
    Rename {
        /// The item's name before the rename.
        name: String,
    },
    /// `Couldn't create a {folder|file}`
    Create(NewItem),
    /// `Couldn't make a new {kind}` (the New menu's kind name)
    MakeNew {
        /// The New menu's name for the kind.
        kind: String,
    },
    /// `Couldn't empty the Recycle Bin`
    EmptyBin,
    /// `Couldn't queue the {move|copy}`
    Queue(JobKind),
    /// `Couldn't use the clipboard`
    Clipboard,
    /// `Couldn't read the clipboard`
    ReadClipboard,
    /// `Couldn't paste`
    Paste,
    /// `Couldn't paste as a link`
    Link,
    /// `Couldn't link {what}` (a drop with Alt or Ctrl+Shift)
    LinkItems {
        /// How many items weren't linked.
        count: usize,
    },
}

/// What the file operations tell the person. Carried by [`ExplorerEvent::Operation`](super::ExplorerEvent):
/// the workspace turns each into a notification with `t!`, the wording in the docs. (They are not variants of
/// [`Notice`](super::Notice) so that the match over it in startup.rs keeps compiling; fold them in when wiring
/// if you like.) Paths are carried whole; the notice shows their `base_name`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpNotice {
    /// Success, 8 s, id "undo", with an Undo button that calls `Explorer::undo(Some(undo))`:
    /// `Copied {what} to “{dest name}”`.
    Copied {
        /// How many items were copied.
        count: usize,
        /// The folder they were copied into.
        dest: PathBuf,
        /// The step that takes the copies back. None on a phone, which has no Recycle Bin for them.
        undo: Option<UndoId>,
    },
    /// The same of a copy or move that was stopped, `Stopped copying {what} to “{dest name}”`: Undo takes back what it had
    /// made or moved.
    Stopped {
        /// What was stopped.
        kind: JobKind,
        /// How many items were to go.
        count: usize,
        /// The folder they were to go into.
        dest: PathBuf,
        /// The step that takes back what went. None on a phone, as for a copy.
        undo: Option<UndoId>,
    },
    /// The same of a queued copy or move that didn't go for some of the items, `Copied {done} of {total} items to
    /// “{dest name}”`.
    Partly {
        /// What was done, and with how many of them.
        did: (JobKind, usize),
        /// How many items there were.
        of: usize,
        /// The folder they went into.
        dest: PathBuf,
        /// The step that takes back what was done.
        undo: UndoId,
    },
    /// The same, `Synced {what}` (Sync's copies land in subfolders, out of sight).
    Synced {
        /// How many items were copied.
        count: usize,
        /// The step that takes the copies back.
        undo: UndoId,
    },
    /// The same, `Made {n} copies in the selected folders` (a paste into each of them).
    CopiedIntoEach {
        /// How many copies were made, in all the folders together.
        count: usize,
        /// The step that takes the copies back. None when a folder is on a phone.
        undo: Option<UndoId>,
    },
    /// The same, `Moved {what} to “{dest name}”`.
    Moved {
        /// How many items were moved.
        count: usize,
        /// The folder they went into.
        dest: PathBuf,
        /// The step that moves them back. None when they came from a phone or went to one.
        undo: Option<UndoId>,
    },
    /// The same, `Renamed to “{name of to}”`.
    Renamed {
        /// The item's path under its new name.
        to: PathBuf,
        /// The step that restores the old name.
        undo: UndoId,
    },
    /// The same, `Moved {what} to the Recycle Bin`.
    Recycled {
        /// How many items went to the Recycle Bin.
        count: usize,
        /// The step that restores them.
        undo: UndoId,
    },
    /// The same, `Restored {what}`.
    Restored {
        /// How many items were restored.
        count: usize,
        /// The step that recycles them again.
        undo: UndoId,
    },
    /// The same, titled `Done again`: `Moved 3 items`, worded from what the step was. Takes the place of the notice
    /// that said the step was undone.
    Redid {
        /// What the step was.
        what: UndoWhat,
        /// The step, which can be taken back again.
        undo: UndoId,
    },
    /// Takes away the toast that offered Undo, which has done its job.
    DismissUndo,
    /// Success, id "undone": `Undid the move of 3 items`, worded from what the step was.
    Undid {
        /// What the step was.
        what: UndoWhat,
    },
    /// Error, id "undone", with `message` as the description: `Couldn't undo the move of 3 items`, and Try again.
    UndoFailed {
        /// What the step was.
        what: UndoWhat,
        /// Why it failed, as the description.
        message: String,
        /// The step, while it can be tried again.
        again: Option<UndoId>,
    },
    /// Info, id "undone": `Nothing to undo`.
    NothingToUndo,
    /// Error, id "undone", with `message` as the description: `Couldn't redo`. It comes after [`Redid`](Self::Redid)
    /// when a part of the step was done.
    RedoFailed {
        /// Why it failed, as the description.
        message: String,
    },
    /// Info, id "undone": `Nothing to redo`.
    NothingToRedo,
    /// Success, 1.5 s: `{Cut|Copied} {what}` (to the clipboard).
    OnClipboard {
        /// How many items were put on the clipboard.
        count: usize,
        /// Whether they were copied or cut.
        mode: ClipboardMode,
    },
    /// Success, id "emptied": `Emptied the Recycle Bin`.
    EmptiedBin,
    /// Info with a description: `There are no files on the clipboard` / `Copy or cut some first (Ctrl+C, Ctrl+X).`
    NoFilesOnClipboard,
    /// Info with a description: `Nothing to paste` / `Copy files, a picture or text first, here or in another app.`
    NothingToPaste,
    /// Success: `Pasted “{name of made}” into “{dest name}”` (a picture or text pasted as a file into a folder
    /// that isn't on screen).
    PastedInto {
        /// The file that the paste made.
        made: PathBuf,
        /// The folder it was made in.
        dest: PathBuf,
    },
    /// Success: `Linked {what} into “{dest}”` (Paste as link). `undo` is offered when exactly one link was made:
    /// each link is its own Ctrl+Z step.
    Linked {
        /// How many links were made.
        count: usize,
        /// The folder they were made in.
        dest: PathBuf,
        /// The step that removes the link, offered only when exactly one link was made.
        undo: Option<UndoId>,
    },
    /// Success when `added` is more than none (`Added {what} to the basket`), info when everything was in it
    /// already or cannot be gathered (`Nothing new to add to the basket`). `total` is what it holds now.
    Basketed {
        /// How many items were new to the basket.
        added: usize,
        /// How many items the basket holds now.
        total: usize,
    },
    /// Info with a description: `Your {kind} app is making it` / `It shows here once it's made.`
    AppIsMakingIt {
        /// The New menu's name for the kind the app is making.
        kind: String,
    },
    /// Error: `A name can't contain any of these characters: \ / : * ? " < > |`
    InvalidName,
    /// Info: why a copy into the other pane can't happen.
    OtherPane(OtherPane),
    /// Error with `detail` as the description (up to three `{name}: {error}` lines): `{what} didn't {move|copy}`
    /// (`plural(not_done, "item")`). A warning when every item went and only marks stayed behind: `The marks of
    /// {what} didn't come along` (`plural(marks_left, "item")`).
    QueueErrors {
        /// Whether the jobs were moves or copies.
        kind: JobKind,
        /// How many items didn't go.
        not_done: usize,
        /// How many items went without their marks.
        marks_left: usize,
        /// Up to three `{name}: {error}` lines, one per item, those that didn't go first.
        detail: String,
    },
    /// Error with `message` as the description.
    Failed {
        /// What failed, which gives the title.
        what: Failing,
        /// Why it failed, as the description.
        message: String,
    },
}

/// A question asked before acting. The workspace asks it (a dialog) and, if the answer is yes, calls the method named
/// in the doc.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// `Delete {what} for good? {It|They} can't be restored afterwards.` Title `Delete for good`, buttons
    /// `Delete` and `Cancel`. `what` is `“{name}”` for one item, else `plural(count, "item")`; It for one.
    /// On yes call [`Explorer::confirm_purge`](super::Explorer::confirm_purge) with it.
    Purge(PurgeAsk),
    /// The same question about items that were too big to recycle. Title `Too big for the Recycle Bin`.
    TooBig(PurgeAsk),
    /// What to do with these items, whose names are taken where they go back to from the Recycle Bin: `“{name}” is
    /// there already. If you replace it, the one there goes to the Recycle Bin.` Title `Restore`, buttons `Skip it`,
    /// `Keep both` and `Replace it`. For the last two call [`Explorer::restore_items`](super::Explorer::restore_items)
    /// with them.
    Taken(Vec<MoveItem>),
    /// `Move {what} to the Recycle Bin?` Title `Move to the Recycle Bin`, buttons `Move` and `Cancel`. `what` is as
    /// for [`Ask::Purge`]. What asked waits for the answer: on yes call [`Yes::say`], and dropping it is no.
    Recycle(RecycleAsk),
}

/// Items to move to the Recycle Bin, once asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecycleAsk {
    /// The first one's name.
    pub name: String,
    /// How many there are.
    pub count: usize,
    /// Says yes.
    pub yes: Yes,
}

/// Says yes to a question whose asker waits. Once every copy of it is dropped, the answer is no.
#[derive(Clone, Debug)]
pub struct Yes(async_channel::Sender<()>);

impl Yes {
    /// One to hand out with a question, and what hears it: an error there is a no.
    pub(super) fn new() -> (Self, async_channel::Receiver<()>) {
        let (yes, heard) = async_channel::bounded(1);
        (Self(yes), heard)
    }

    /// The answer is yes.
    pub fn say(&self) {
        // It was said already, or nobody waits for it any more.
        self.0.try_send(()).ok();
    }
}

impl PartialEq for Yes {
    fn eq(&self, other: &Self) -> bool {
        self.0.same_channel(&other.0)
    }
}

impl Eq for Yes {}

/// Items to delete for good, once asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurgeAsk {
    /// The tab they are shown in.
    pub tab: TabId,
    /// Their paths, which are in the Recycle Bin for those there.
    pub paths: Vec<PathBuf>,
    /// Their names, as they were for those in the bin (its paths say `$R…`).
    pub names: Vec<String>,
    /// The item to select afterwards, like Explorer does.
    pub next: Option<PathBuf>,
}

/// The folder that items are sent to by its name ([`Explorer::send_to`](super::Explorer::send_to)).
#[derive(Clone, Debug)]
pub enum Destination {
    /// This one.
    Folder(PathBuf),
    /// The one that somebody typed: a whole path, `~`, `%APPDATA%`.
    Typed(String),
}

/// Work on files in an archive or on a remote connection, which
/// [`Explorer::run_archive_job`](super::Explorer::run_archive_job) does: they have to be extracted (staged) first, then
/// the step named here is done on the staged copies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveJob {
    /// Copy to the other pane's folder: extract `paths`, then `Explorer::copy_staged(staged,
    /// target_tab, target_path)`, then remove the staged copies. Without a tab it ends as
    /// [`Explorer::drop_files`](super::Explorer::drop_files) does.
    CopyTo {
        /// Paths inside the archive or connection to copy.
        paths: Vec<String>,
        /// The tab whose folder receives the copies, where one is to show them.
        target_tab: Option<TabId>,
        /// The folder the copies go into.
        target: PathBuf,
    },
    /// Copy to the clipboard: extract `paths`, then `Explorer::copied_staged(staged)`.
    ToClipboard {
        /// Paths inside the archive or connection to put on the clipboard.
        paths: Vec<String>,
    },
}
