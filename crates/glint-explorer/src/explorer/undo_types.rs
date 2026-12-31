//! Undo's types: the steps Ctrl+Z can take back and Ctrl+Y do again, what does either, and what runs the steps that
//! aren't Windows' file engine.

use super::errors::UndoError;
use super::ops_types::{Confirmation, Deleting, FileOp, MoveItem, Taken};
use glint_core::marks::apply::TakenBack;
use glint_core::thumbs::folder_icon;
use glint_model::entries::child_path;
use glint_model::location::Moves;
use glint_model::marks::{Label, Marks, Outcome};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// One step Ctrl+Z can take back (`UndoStep`); ids are never reused. A step that Ctrl+Y does again keeps its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UndoId(pub u64);

/// What an Undo step takes back, for the sentences that name the step ("Undid the move of 3 items").
/// A name is the last part of a path, for display only, and a count is of items unless the variant says files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoWhat {
    /// A copy of this many items, by Windows' file engine or the copy queue.
    Copy(usize),
    /// A move of this many items, by Windows' file engine or the copy queue.
    Move(usize),
    /// The copies Sync made of this many items.
    Sync(usize),
    /// This many items restored from the Recycle Bin.
    Restore(usize),
    /// This many items moved to the Recycle Bin.
    Delete(usize),
    /// An item renamed to this name.
    Rename(String),
    /// A picture or text from the clipboard, pasted as the file of this name.
    Paste(String),
    /// The new folder of this name.
    NewFolder(String),
    /// The new file of this name: an empty one, or one of a kind that Windows' New menu makes.
    NewFile(String),
    /// The link, shortcut or clone of this name that Paste as link or a link drop made.
    Link(String),
    /// What Extract here took out of the archive of this name.
    Extract(String),
    /// The archive of this name that Compress made.
    Compress(String),
    /// This many files converted to UTF-8.
    ConvertToUtf8(usize),
    /// A batch rename of this many items.
    BatchRename(usize),
    /// A change to the label of this many items.
    Label(usize),
    /// A change to the tags of this many items.
    Tags(usize),
    /// A change to the comment of this many items.
    Comment(usize),
    /// A change to all the marks of this many items at once, such as Paste marks or Clear marks.
    Marks(usize),
    /// Another icon for the folder of this name, or none.
    FolderIcon(String),
    /// An import of marks onto this many items, with the labels it changed.
    Import(usize),
    /// An import that changed only Settings' labels.
    ImportLabels,
    /// What a plugin did with files, once the person had agreed to it.
    Plugin {
        /// The plugin's name.
        name: String,
        /// How many items it was done with.
        count: usize,
    },
}

/// A step before the one that Ctrl+Z takes back next ([`Explorer::earlier_steps`](super::Explorer::earlier_steps)).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EarlierStep {
    /// What [`Explorer::undo`](super::Explorer::undo) knows it by.
    pub id: UndoId,
    /// What it did.
    pub what: UndoWhat,
    /// When, in Unix milliseconds.
    pub at: i64,
    /// The name of its first item. None for one that isn't about files.
    pub first: Option<String>,
}

impl UndoWhat {
    /// The same for `left` items fewer, which stayed as they were, after something was done. At least one, as a move of the
    /// queue counts its items, and what stayed is counted by the files and folders in them.
    pub(super) fn without(mut self, left: usize) -> Self {
        match &mut self {
            UndoWhat::Copy(count)
            | UndoWhat::Move(count)
            | UndoWhat::Sync(count)
            | UndoWhat::Restore(count)
            | UndoWhat::Delete(count)
            | UndoWhat::ConvertToUtf8(count)
            | UndoWhat::BatchRename(count)
            | UndoWhat::Label(count)
            | UndoWhat::Tags(count)
            | UndoWhat::Comment(count)
            | UndoWhat::Marks(count)
            | UndoWhat::Import(count)
            | UndoWhat::Plugin { count, .. } => *count = count.saturating_sub(left).max(1),
            // The others are of one item.
            _ => {}
        }
        self
    }
}

/// One name change of a batch rename: the item at `from` is to be called `to` (a path in the same folder).
/// The same pairs glint-core's `batch_rename` takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BatchPair {
    /// The item's full path now.
    pub from: String,
    /// The full path the item gets, in the same folder.
    pub to: String,
}

/// What takes a step back, as data. What takes back an undo, and so does the step again, is one too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoAction {
    /// To the Recycle Bin without asking: taking back a copy, a new item, a paste (a copy is recycled rather
    /// than deleted for good).
    Recycle(Vec<PathBuf>),
    /// A folder that items came out of goes to the Recycle Bin, but only while nothing is in it: what didn't come out, and
    /// what was put there since, keeps its folder. [`UndoAction::BringBack`] takes it back.
    RecycleIfEmpty(PathBuf),
    /// A move taken back.
    MoveBack(Vec<MoveItem>),
    /// A deletion taken back (or a restore, which recycles).
    Restore(Vec<MoveItem>),
    /// An emptied folder comes back for the items that go into it next. It isn't missed where it can't, as their
    /// [`UndoAction::MoveBack`] makes the folder again.
    BringBack {
        /// The folder's path.
        folder: PathBuf,
        /// Where it is in the Recycle Bin: nothing when it never left, or was deleted for good.
        from: Vec<MoveItem>,
    },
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
    /// Folders made for others to go to taken away again, as far as they are empty, each after those in it: they are
    /// here the other way round. Not Windows' file engine, which would recycle what else is in them.
    RemoveFolders(Vec<PathBuf>),
    /// Several actions taken back as one step with one Ctrl+Z: undone last-recorded first (a run that
    /// replaced files records `[Restore(replaced), Recycle(made)]`: what was made is recycled, then the
    /// originals come back).
    Sequence(Vec<UndoAction>),
    /// Marks changed: each item gets back the marks it had, through glint-core's `marks_put`.
    /// Not a file operation of Windows' file engine.
    Marks(Vec<(String, Marks)>),
    /// A folder given another icon gets the one that it had, through glint-core's `folder_icon`. Not a file operation of
    /// Windows' file engine.
    FolderIcon(folder_icon::Change),
    /// An import's marks taken back through its journal, by glint-core's `import_take_back`: each item gets its marks
    /// before back while it still holds what the import gave it. Not a file operation of Windows' file engine.
    Import(PathBuf),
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
    /// The same, for a folder with nothing in it (see [`UndoAction::RecycleIfEmpty`]).
    RecycleIfEmpty(PathBuf),
    /// The same, where a failure doesn't stop what comes next (see [`UndoAction::BringBack`]).
    BringBack {
        /// The folder's path.
        folder: PathBuf,
        /// Where it is in the Recycle Bin.
        from: Vec<MoveItem>,
    },
    /// Through glint-core's batch renamer.
    RenameBatch(Vec<BatchPair>),
    /// Through glint-core's `undo_links`.
    RemoveLinks(Vec<PathBuf>),
    /// Through glint-core's `plugins::remove_made`.
    RemoveFolders(Vec<PathBuf>),
    /// Through glint-core's `marks_put`.
    Marks(Vec<(String, Marks)>),
    /// Through glint-core's `folder_icon`.
    FolderIcon(folder_icon::Change),
    /// Through glint-core's `import_take_back`, with the import's journal.
    Import(PathBuf),
    /// In the interface: Settings' labels (see [`UndoAction::Labels`]).
    Labels {
        /// Settings' labels as they were before the import.
        before: Vec<Label>,
        /// Settings' labels as the import left them.
        made: Vec<Label>,
    },
}

impl UndoAction {
    /// What gives the item at `to` the name it had at `from` again.
    #[must_use]
    pub(super) fn renamed(from: &Path, to: &Path) -> Self {
        UndoAction::Rename {
            path: to.to_path_buf(),
            name: from.file_name().unwrap_or_default().to_os_string(),
        }
    }

    /// Everything that taking it back runs, in the order it runs (a `Sequence` runs its last action first).
    pub fn runs(&self) -> Vec<UndoRun> {
        match self {
            UndoAction::Sequence(actions) => actions.iter().rev().flat_map(UndoAction::runs).collect(),
            UndoAction::RecycleIfEmpty(folder) => vec![UndoRun::RecycleIfEmpty(folder.clone())],
            UndoAction::BringBack { folder, from } => vec![UndoRun::BringBack {
                folder: folder.clone(),
                from: from.clone(),
            }],
            UndoAction::RenameBatch(pairs) => vec![UndoRun::RenameBatch(pairs.clone())],
            UndoAction::RemoveLinks(paths) => vec![UndoRun::RemoveLinks(paths.clone())],
            UndoAction::RemoveFolders(folders) => vec![UndoRun::RemoveFolders(folders.clone())],
            UndoAction::Marks(items) => vec![UndoRun::Marks(items.clone())],
            UndoAction::FolderIcon(change) => vec![UndoRun::FolderIcon(change.clone())],
            UndoAction::Import(journal) => vec![UndoRun::Import(journal.clone())],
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
            | UndoAction::RecycleIfEmpty(_)
            | UndoAction::BringBack { .. }
            | UndoAction::RenameBatch(_)
            | UndoAction::RemoveLinks(_)
            | UndoAction::RemoveFolders(_)
            | UndoAction::Marks(_)
            | UndoAction::FolderIcon(_)
            | UndoAction::Import(_)
            | UndoAction::Labels { .. } => None,
            UndoAction::Recycle(paths) => Some(FileOp::Delete {
                paths: paths.clone(),
                how: Deleting::ToRecycleBin,
                confirm: Confirmation::Skip,
            }),
            UndoAction::MoveBack(items) => Some(FileOp::MoveBack { items: items.clone() }),
            UndoAction::Restore(items) => Some(FileOp::Restore {
                items: items.clone(),
                taken: Taken::Ask,
            }),
            UndoAction::Rename { path, name } => Some(FileOp::Rename {
                path: path.clone(),
                name: name.clone(),
            }),
        }
    }

    /// How many items it holds. A move that merged one folder holds each file that was in it.
    pub(super) fn items(&self) -> usize {
        match self {
            UndoAction::Recycle(paths) | UndoAction::RemoveLinks(paths) | UndoAction::RemoveFolders(paths) => {
                paths.len()
            }
            UndoAction::MoveBack(items) | UndoAction::Restore(items) => items.len(),
            UndoAction::RenameBatch(pairs) => pairs.len(),
            UndoAction::Marks(items) => items.len(),
            UndoAction::Sequence(actions) => actions.iter().map(UndoAction::items).sum(),
            _ => 1,
        }
    }

    /// The paths that it has to do with: where its items are, and where they go.
    pub(super) fn paths(&self) -> Vec<PathBuf> {
        let place = |item: &MoveItem| child_path(&item.folder, &item.name);
        match self {
            UndoAction::Recycle(paths) | UndoAction::RemoveLinks(paths) | UndoAction::RemoveFolders(paths) => {
                paths.clone()
            }
            UndoAction::RecycleIfEmpty(folder) | UndoAction::BringBack { folder, .. } => vec![folder.clone()],
            UndoAction::MoveBack(items) => items.iter().flat_map(|item| [item.path.clone(), place(item)]).collect(),
            // No other step has to do with an item in the Recycle Bin.
            UndoAction::Restore(items) => items.iter().map(place).collect(),
            UndoAction::Rename { path, name } => vec![path.clone(), path.with_file_name(name)],
            UndoAction::RenameBatch(pairs) => {
                let both = |pair: &BatchPair| [PathBuf::from(&pair.from), PathBuf::from(&pair.to)];
                pairs.iter().flat_map(both).collect()
            }
            UndoAction::Marks(items) => items.iter().map(|(path, _)| PathBuf::from(path)).collect(),
            UndoAction::FolderIcon(change) => vec![change.folder().to_path_buf()],
            UndoAction::Sequence(actions) => actions.iter().flat_map(UndoAction::paths).collect(),
            UndoAction::Import(_) | UndoAction::Labels { .. } => Vec::new(),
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

    /// What was renamed and moved, for this to take it back: in the order it was done.
    pub(super) fn moved(&self) -> Vec<Moves> {
        match self {
            UndoAction::MoveBack(items) => {
                let moved = items.iter().map(|item| (item.folder.join(&item.name), &item.path));
                vec![moved.collect()]
            }
            UndoAction::Rename { path, name } => vec![Moves::from_iter([(path.with_file_name(name), path)])],
            UndoAction::RenameBatch(pairs) => vec![pairs.iter().map(|pair| (&pair.to, &pair.from)).collect()],
            UndoAction::Sequence(actions) => actions.iter().flat_map(UndoAction::moved).collect(),
            _ => Vec::new(),
        }
    }

    /// The one item that is as it was once this has run: brought back from the Recycle Bin, or with the marks or
    /// the icon it had.
    /// None for several items, and for an action that takes something away.
    #[must_use]
    pub(super) fn brings_back(&self) -> Option<PathBuf> {
        match self {
            UndoAction::Restore(items) if items.len() == 1 => items.first().map(|item| item.folder.join(&item.name)),
            UndoAction::Marks(items) if items.len() == 1 => items.first().map(|(path, _)| path.into()),
            UndoAction::FolderIcon(change) => Some(change.folder().to_path_buf()),
            // One file in place of another, its conversion for example: the one made goes, and the one before comes back.
            UndoAction::Sequence(actions) => match actions.as_slice() {
                [before, UndoAction::Recycle(made)] if made.len() == 1 => before.brings_back(),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether taking it back takes back the import whose journal is at `journal`.
    #[must_use]
    pub fn takes_back_import(&self, journal: &Path) -> bool {
        match self {
            UndoAction::Import(path) => path == journal,
            UndoAction::Sequence(actions) => actions.iter().any(|action| action.takes_back_import(journal)),
            _ => false,
        }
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
    /// Removes folders made for a plan, as far as they are empty (glint-core's `plugins::remove_made`).
    fn remove_folders(&self, folders: Vec<PathBuf>) -> UndoFut<Result<(), UndoError>>;
    /// Puts these marks back on these items (glint-core's `marks_put`), saying what became of each and which marks it
    /// had before.
    fn put_marks(&self, items: Vec<(String, Marks)>) -> UndoFut<Result<Vec<Outcome>, UndoError>>;
    /// Gives a folder the icon back that it had before this change, and says what does the change again (glint-core's
    /// `folder_icon::take_back`).
    fn take_back_icon(&self, change: folder_icon::Change) -> UndoFut<Result<folder_icon::Change, UndoError>>;
    /// Takes back the import with this journal (glint-core's `import_take_back`), saying what became of its items.
    fn take_back_import(&self, journal: PathBuf) -> UndoFut<Result<TakenBack, UndoError>>;
}

/// An [`UndoRunner`] for tests: it writes down what it was asked and answers as told.
#[cfg(any(test, feature = "test-support"))]
#[derive(Default)]
pub struct FakeUndoRunner {
    /// Every batch it was asked to rename, in order.
    pub batches: std::sync::Mutex<Vec<Vec<BatchPair>>>,
    /// Every set of links it was asked to remove, in order.
    pub links: std::sync::Mutex<Vec<Vec<PathBuf>>>,
    /// Every set of folders it was asked to remove, in order.
    pub folders: std::sync::Mutex<Vec<Vec<PathBuf>>>,
    /// Every set of marks it was asked to put back, in order.
    pub marks: std::sync::Mutex<Vec<Vec<(String, Marks)>>>,
    /// Every import journal it was asked to take back, in order.
    pub imports: std::sync::Mutex<Vec<PathBuf>>,
    /// What taking back an import says it did (by default, nothing).
    pub taken_back: std::sync::Mutex<TakenBack>,
    /// What the next call says, once: it fails with this.
    pub fail: std::sync::Mutex<Option<UndoError>>,
    /// The path of an item that takes no marks.
    pub refused: std::sync::Mutex<Option<String>>,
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

    /// The folders asked to be removed, in order.
    pub fn folders_removed(&self) -> Vec<Vec<PathBuf>> {
        self.folders.lock().map(|f| f.clone()).unwrap_or_default()
    }

    /// The marks asked to be put back, in order.
    pub fn marks_put(&self) -> Vec<Vec<(String, Marks)>> {
        self.marks.lock().map(|m| m.clone()).unwrap_or_default()
    }

    /// The import journals asked to be taken back, in order.
    pub fn imports_taken_back(&self) -> Vec<PathBuf> {
        self.imports.lock().map(|i| i.clone()).unwrap_or_default()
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

    fn remove_folders(&self, folders: Vec<PathBuf>) -> UndoFut<Result<(), UndoError>> {
        if let Ok(mut asked) = self.folders.lock() {
            asked.push(folders);
        }
        let answer = self.failure().map_or(Ok(()), Err);
        Box::pin(async move { answer })
    }

    fn put_marks(&self, items: Vec<(String, Marks)>) -> UndoFut<Result<Vec<Outcome>, UndoError>> {
        let mut outcomes = Vec::new();
        if let (Ok(mut asked), Ok(refused)) = (self.marks.lock(), self.refused.lock()) {
            // An item has the marks that it was given last.
            let given = |path: &str| asked.iter().rev().flatten().find(|(of, _)| of == path);
            outcomes.extend(items.iter().map(|(path, marks)| Outcome {
                path: path.clone(),
                before: given(path).map(|(_, marks)| marks.clone()).unwrap_or_default(),
                after: if refused.as_ref() == Some(path) {
                    Err(glint_model::marks::NotMarked::Drive)
                } else {
                    Ok((marks.clone(), glint_model::marks::Home::Stream))
                },
            }));
            asked.push(items);
        }
        let answer = self.failure().map_or(Ok(outcomes), Err);
        Box::pin(async move { answer })
    }

    /// The folder is a test's own, so this is done.
    fn take_back_icon(&self, change: folder_icon::Change) -> UndoFut<Result<folder_icon::Change, UndoError>> {
        let answer = match self.failure() {
            Some(error) => Err(error),
            None => folder_icon::take_back(change).map_err(UndoError::from),
        };
        Box::pin(async move { answer })
    }

    fn take_back_import(&self, journal: PathBuf) -> UndoFut<Result<TakenBack, UndoError>> {
        if let Ok(mut asked) = self.imports.lock() {
            asked.push(journal);
        }
        let taken = self.taken_back.lock().map(|t| t.clone()).unwrap_or_default();
        let answer = self.failure().map_or(Ok(taken), Err);
        Box::pin(async move { answer })
    }
}
