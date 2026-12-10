//! The plain types of the file operations part: what Windows' file engine is asked and answers, Undo's steps, and the
//! things the model tells the workspace while it works (notices, questions, the "busy" toast).
//!
//! Nothing here touches GPUI or the disk. The wording each notice has is given in its doc (English, `{x}` marking what
//! goes in): the workspace says it with `t!`. `{what}` is always `plural(count, "item")` ("1 item", "3 items"), and a
//! name is the last part of a path (`base_name`, which keeps the whole path for a drive).

use super::errors::UndoError;
use super::types::TabId;
use glint_model::marks::{Label, Marks};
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deleting {
    /// To the Recycle Bin (Delete).
    ToRecycleBin,
    /// Gone for good (Shift+Delete).
    ForGood,
}

/// What a drop does with the items dropped on a folder ([`Explorer::drop_files`](super::Explorer::drop_files)), as
/// the keys held at the drop decide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropAction {
    /// A plain drop: copies them in.
    Copy,
    /// Shift: moves them in.
    Move,
    /// Alt or Ctrl+Shift: links them in.
    Link,
}

/// How files are on the clipboard, which decides what a paste does with them
/// ([`Explorer::copy_to_clipboard`](super::Explorer::copy_to_clipboard)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardMode {
    /// Copied with Ctrl+C, so a paste copies them.
    Copy,
    /// Cut with Ctrl+X, so a paste moves them.
    Cut,
}

/// What New makes ([`Explorer::new_item`](super::Explorer::new_item)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewItem {
    /// A folder.
    Folder,
    /// An empty file.
    File,
}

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
    /// To the Recycle Bin, or for good when `permanent`; `confirm` lets Windows ask first.
    Delete {
        /// Paths of the items to delete.
        paths: Vec<PathBuf>,
        /// Delete for good instead of moving to the Recycle Bin.
        permanent: bool,
        /// Let Windows show its confirmation prompt before it deletes.
        confirm: bool,
    },
    /// Gives one item a new name in its own folder.
    Rename {
        /// Path of the item to rename.
        path: PathBuf,
        /// The new name, without a folder.
        name: OsString,
    },
    /// Undoing a move: each item back into its folder as its name.
    MoveBack {
        /// The items to put back, each with the folder and name it goes to.
        items: Vec<MoveItem>,
    },
    /// Undoing a delete, or Restore in the Recycle Bin: its items back where they were, into their folder made
    /// again if it's gone.
    Restore {
        /// The items to put back, each with the folder and name it goes to.
        items: Vec<MoveItem>,
    },
    /// Delete for good in the Recycle Bin: its items by their paths there (asked first, by their names).
    Purge {
        /// Paths of the Recycle Bin entries (`$R` paths) to delete for good.
        paths: Vec<PathBuf>,
    },
    /// Sync in compare panes: each item copied into its folder as its name.
    CopyInto {
        /// The items to copy, each with the folder and name its copy gets.
        items: Vec<MoveItem>,
    },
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Performed {
    /// False when the person cancelled in one of Windows' dialogs; what was done before stays done.
    pub completed: bool,
    /// One result per item asked for, in the order asked.
    pub items: Vec<ItemResult>,
    /// The items copied or moved whose marks didn't come along. They stay where they were.
    pub uncarried: Vec<glint_core::marks::carry::Uncarried>,
}

/// Files copied or cut, here or in File Explorer, as the clipboard holds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardFiles {
    /// Paths of the files on the clipboard.
    pub paths: Vec<PathBuf>,
    /// Whether they were copied or cut.
    pub mode: ClipboardMode,
}

/// A kind of file Windows' New menu makes (a Word document, a zip…).
pub use glint_core::newmenu::NewKind;

/// What the copy queue is asked to do.
pub use glint_core::queue::JobKind;

/// One step Ctrl+Z can take back (`UndoStep`); ids are never reused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UndoId(pub u64);

/// One name change of a batch rename: the item at `from` is to be called `to` (a path in the same folder).
/// The same pairs glint-core's `batch_rename` takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchPair {
    /// The item's full path now.
    pub from: String,
    /// The full path the item gets, in the same folder.
    pub to: String,
}

/// What takes a step back, as data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoAction {
    /// To the Recycle Bin without asking: taking back a copy, a new item, a paste (a copy is recycled rather
    /// than deleted for good).
    Recycle(Vec<PathBuf>),
    /// A move taken back.
    MoveBack(Vec<MoveItem>),
    /// A deletion taken back (or a restore, which recycles).
    Restore(Vec<MoveItem>),
    /// A rename taken back: the item at `path` gets `name` again.
    Rename {
        /// Path of the item to rename.
        path: PathBuf,
        /// The name the item gets back, without a folder.
        name: OsString,
    },
    /// A batch rename taken back (Batch rename's, and Cleanup's "give the real extension"): these are the pairs that
    /// put every name back (`to` being the name the item has now), run by glint-core's all-or-nothing renamer, which
    /// can swap names that a plain rename cannot. Not a file operation of Windows' file engine: see
    /// [`UndoAction::runs`].
    RenameBatch(Vec<BatchPair>),
    /// Links made by Paste as link taken away again: only the links go, never what they point to (junctions are
    /// removed as links, see `glint_core::links`). Not Windows' file engine: it would recycle, and a junction in
    /// the Recycle Bin is not a promise Glint can keep.
    RemoveLinks(Vec<PathBuf>),
    /// Several actions taken back as one step, one Ctrl+Z and one label: undone last-recorded first (a run that
    /// replaced files records `[Restore(replaced), Recycle(made)]`: what was made is recycled, then the
    /// originals come back).
    Sequence(Vec<UndoAction>),
    /// Marks changed: each item gets back the marks it had, through glint-core's `marks_put`.
    /// Not a file operation of Windows' file engine.
    Marks(Vec<(String, Marks)>),
    /// An import's labels taken back: Settings' labels become `before`, but only while
    /// they are still `made` (what the import left them as); the person's own changes since are never undone.
    /// Run in the interface, not a file operation.
    Labels {
        /// Settings' labels as they were before the import.
        before: Vec<Label>,
        /// Settings' labels as the import left them.
        made: Vec<Label>,
    },
}

/// One piece of work that taking a step back is made of, in the order it runs (see [`UndoAction::runs`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoRun {
    /// Through Windows' file engine.
    File(FileOp),
    /// Through glint-core's batch renamer.
    RenameBatch(Vec<BatchPair>),
    /// Through glint-core's `undo_links`.
    RemoveLinks(Vec<PathBuf>),
    /// Through glint-core's `marks_put`.
    Marks(Vec<(String, Marks)>),
    /// In the interface: Settings' labels (see [`UndoAction::Labels`]).
    Labels {
        /// Settings' labels as they were before the import.
        before: Vec<Label>,
        /// Settings' labels as the import left them.
        made: Vec<Label>,
    },
}

impl UndoAction {
    /// Everything that taking it back runs, in the order it runs (a `Sequence` runs its last action first).
    pub fn runs(&self) -> Vec<UndoRun> {
        match self {
            UndoAction::Sequence(actions) => actions.iter().rev().flat_map(UndoAction::runs).collect(),
            UndoAction::RenameBatch(pairs) => vec![UndoRun::RenameBatch(pairs.clone())],
            UndoAction::RemoveLinks(paths) => vec![UndoRun::RemoveLinks(paths.clone())],
            UndoAction::Marks(items) => vec![UndoRun::Marks(items.clone())],
            UndoAction::Labels { before, made } => vec![UndoRun::Labels {
                before: before.clone(),
                made: made.clone(),
            }],
            single => single.op().map(UndoRun::File).into_iter().collect(),
        }
    }

    /// The file operations among [`UndoAction::runs`], in the order they run (a `Sequence` runs its last action
    /// first). A batch rename is not one: it has none.
    #[cfg(test)]
    #[must_use]
    pub fn ops(&self) -> Vec<FileOp> {
        self.runs()
            .into_iter()
            .filter_map(|run| match run {
                UndoRun::File(op) => Some(op),
                _ => None,
            })
            .collect()
    }

    /// The file operation that does a single action: `None` for a batch rename, for example, and for a `Sequence`
    /// (which has several).
    #[must_use]
    pub fn op(&self) -> Option<FileOp> {
        match self {
            UndoAction::Sequence(_)
            | UndoAction::RenameBatch(_)
            | UndoAction::RemoveLinks(_)
            | UndoAction::Marks(_)
            | UndoAction::Labels { .. } => None,
            UndoAction::Recycle(paths) => Some(FileOp::Delete {
                paths: paths.clone(),
                permanent: false,
                confirm: false,
            }),
            UndoAction::MoveBack(items) => Some(FileOp::MoveBack { items: items.clone() }),
            UndoAction::Restore(items) => Some(FileOp::Restore { items: items.clone() }),
            UndoAction::Rename { path, name } => Some(FileOp::Rename {
                path: path.clone(),
                name: name.clone(),
            }),
        }
    }

    /// The folders a batch rename in this action touches, each once (the explorer reads them again after
    /// taking it back).
    #[must_use]
    pub fn renamed_folders(&self) -> Vec<String> {
        fn walk(action: &UndoAction, add: &mut dyn FnMut(&str)) {
            match action {
                UndoAction::RenameBatch(pairs) => pairs.iter().for_each(|pair| add(&pair.from)),
                UndoAction::Sequence(actions) => actions.iter().for_each(|a| walk(a, add)),
                _ => {}
            }
        }
        let mut folders: Vec<String> = Vec::new();
        let mut add = |path: &str| {
            let folder = glint_model::paths::parent_path(path);
            if !folders.iter().any(|known| known.eq_ignore_ascii_case(&folder)) {
                folders.push(folder);
            }
        };
        walk(self, &mut add);
        folders
    }
}

/// A future the explorer awaits on the UI thread while an undo runs.
pub type UndoFut<T> = std::pin::Pin<Box<dyn Future<Output = T>>>;

/// Where the undo steps that are not Windows' file engine get done: glint-core in the app, a fake in tests
/// (install one with `Explorer::set_undo_runner`).
pub trait UndoRunner: Send + Sync {
    /// Renames every pair or none (glint-core's `batch_rename`).
    fn rename_batch(&self, pairs: Vec<BatchPair>) -> UndoFut<Result<(), UndoError>>;
    /// Removes links Paste as link made, and only the links (`glint_core::links::undo_links`).
    fn remove_links(&self, paths: Vec<PathBuf>) -> UndoFut<Result<(), UndoError>>;
    /// Puts these marks back on these items (glint-core's `marks_put`).
    fn put_marks(&self, items: Vec<(String, Marks)>) -> UndoFut<Result<(), UndoError>>;
}

/// An [`UndoRunner`] for tests: it writes down what it was asked and answers as told.
#[cfg(any(test, feature = "test-support"))]
#[derive(Default)]
pub struct FakeUndoRunner {
    /// Every batch it was asked to rename, in order.
    pub batches: std::sync::Mutex<Vec<Vec<BatchPair>>>,
    /// Every set of links it was asked to remove, in order.
    pub links: std::sync::Mutex<Vec<Vec<PathBuf>>>,
    /// Every set of marks it was asked to put back, in order.
    pub marks: std::sync::Mutex<Vec<Vec<(String, Marks)>>>,
    /// What the next call says, once: it fails with this.
    pub fail: std::sync::Mutex<Option<UndoError>>,
}

#[cfg(any(test, feature = "test-support"))]
impl FakeUndoRunner {
    /// A fake that does everything, installed for the app `cx`.
    pub fn install(cx: &mut gpui_kit::App) -> std::sync::Arc<FakeUndoRunner> {
        let fake = std::sync::Arc::new(FakeUndoRunner::default());
        super::Explorer::set_undo_runner(cx, fake.clone());
        fake
    }

    /// The batches asked for, in order.
    pub fn renamed(&self) -> Vec<Vec<BatchPair>> {
        self.batches.lock().map(|b| b.clone()).unwrap_or_default()
    }

    /// The links asked to be removed, in order.
    pub fn links_removed(&self) -> Vec<Vec<PathBuf>> {
        self.links.lock().map(|l| l.clone()).unwrap_or_default()
    }

    /// The marks asked to be put back, in order.
    pub fn marks_put(&self) -> Vec<Vec<(String, Marks)>> {
        self.marks.lock().map(|m| m.clone()).unwrap_or_default()
    }

    fn failure(&self) -> Option<UndoError> {
        self.fail.lock().ok().and_then(|mut f| f.take())
    }
}

#[cfg(any(test, feature = "test-support"))]
impl UndoRunner for FakeUndoRunner {
    fn rename_batch(&self, pairs: Vec<BatchPair>) -> UndoFut<Result<(), UndoError>> {
        if let Ok(mut asked) = self.batches.lock() {
            asked.push(pairs);
        }
        let answer = self.failure().map_or(Ok(()), Err);
        Box::pin(async move { answer })
    }

    fn remove_links(&self, paths: Vec<PathBuf>) -> UndoFut<Result<(), UndoError>> {
        if let Ok(mut asked) = self.links.lock() {
            asked.push(paths);
        }
        let answer = self.failure().map_or(Ok(()), Err);
        Box::pin(async move { answer })
    }

    fn put_marks(&self, items: Vec<(String, Marks)>) -> UndoFut<Result<(), UndoError>> {
        if let Ok(mut asked) = self.marks.lock() {
            asked.push(items);
        }
        let answer = self.failure().map_or(Ok(()), Err);
        Box::pin(async move { answer })
    }
}

/// What the slow-work toast says (`busy(label, …)`): shown only when the work takes longer than half a second.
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
    /// `Undoing the {label}…`
    Undoing(String),
}

/// The slow-work toast comes and goes (`busy`). The workspace shows a loading notice with the words of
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
    /// `Archives are read-only: open a folder in the other pane to copy into`
    ReadOnly,
    /// `Windows keeps the other pane's folder closed: open another one there to copy into`
    Closed,
    /// `Open a folder in the other pane first`
    NoFolder,
}

/// What failed, for the error toasts (`toast.error(title, { description: String(e) })`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failing {
    /// `Couldn't {move|copy} {what}`
    CopyOrMove {
        /// True for a move, false for a copy.
        moving: bool,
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
    /// `Copied {what} to “{dest name}”`. A drop that has no undo (`undo: None`) says the same without a button.
    Copied {
        /// How many items were copied.
        count: usize,
        /// The folder they were copied into.
        dest: PathBuf,
        /// The step that takes the copy back, or `None` when it can't be undone.
        undo: Option<UndoId>,
    },
    /// The same, `Synced {what}` (Sync's copies land in subfolders, out of sight).
    Synced {
        /// How many items were copied.
        count: usize,
        /// The step that takes the copies back.
        undo: UndoId,
    },
    /// The same, `Moved {what} to “{dest name}”`.
    Moved {
        /// How many items were moved.
        count: usize,
        /// The folder they went into.
        dest: PathBuf,
        /// The step that moves them back.
        undo: UndoId,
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
    /// Takes away the toast that offered Undo (`toast.dismiss("undo")`): it has done its job.
    DismissUndo,
    /// Success, id "undone": `Undid the {label}`.
    Undid {
        /// What the step was called (for example `move`).
        label: String,
    },
    /// Error, id "undone", with `message` as the description: `Couldn't undo the {label}`.
    UndoFailed {
        /// What the step was called.
        label: String,
        /// Why it failed, as the description.
        message: String,
    },
    /// Info, id "undone": `Nothing to undo`.
    NothingToUndo,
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
}

/// Items in the Recycle Bin to delete for good, once asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PurgeAsk {
    /// The tab the Recycle Bin is shown in.
    pub tab: TabId,
    /// Their paths in the bin.
    pub paths: Vec<PathBuf>,
    /// Their names as they were (the bin's paths say `$R…`).
    pub names: Vec<String>,
    /// The item to select afterwards, like Explorer does.
    pub next: Option<PathBuf>,
}

/// Work on files in an archive or on a remote connection, which
/// [`Explorer::run_archive_job`](super::Explorer::run_archive_job) does: they have to be extracted (staged) first, then
/// the step named here is done on the staged copies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveJob {
    /// Copy to the other pane's folder: extract `paths`, then `Explorer::copy_staged(staged,
    /// target_tab, target_path)`, then remove the staged copies.
    CopyTo {
        /// Paths inside the archive or connection to copy.
        paths: Vec<String>,
        /// The tab whose folder receives the copies.
        target_tab: TabId,
        /// The folder the copies go into.
        target: PathBuf,
    },
    /// Copy to the clipboard: extract `paths`, then `Explorer::copied_staged(staged)`.
    ToClipboard {
        /// Paths inside the archive or connection to put on the clipboard.
        paths: Vec<String>,
    },
}
