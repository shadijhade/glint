//! What a test sets up and reads back for file operations, and the fake disk those operations change.

use super::{BIN_STORE, FakeDisk, State, empty_folder, key, sorted};
use crate::explorer::nav::same_item;
use crate::explorer::ops::{gone_along, in_folder};
use crate::explorer::ops_types::{
    ClipboardFiles, ClipboardMode, Confirmation, CopyingInto, Deleting, FileOp, ItemResult, JobKind, MoveItem, NewItem,
    NewKind, Performed, Taken,
};
use glint_core::batch_rename::RenamePair;
use glint_core::marks::carry::{NotCarried, Uncarried};
use glint_core::plugins::{Change, Deed, Step};
use glint_core::shell::{Done, Mover};
use glint_model::cut::Cut;
use glint_model::entries::{FileEntry, RawEntry, attr, with_details};
use glint_model::marks::NotMarked;
use glint_model::paths::{RECYCLE_BIN, into_text, name_there, parent_path, split_extension};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

impl FakeDisk {
    /// Puts files on the clipboard, copied or cut, as another app would.
    pub fn set_clipboard(&self, paths: &[impl AsRef<Path>], mode: ClipboardMode) {
        self.state.borrow_mut().clipboard = Some(ClipboardFiles {
            paths: paths.iter().map(|path| path.as_ref().to_path_buf()).collect(),
            mode,
        });
    }

    /// The files on the clipboard.
    #[must_use]
    pub fn clipboard(&self) -> Option<ClipboardFiles> {
        self.state.borrow().clipboard.clone()
    }

    /// What Paste as link was asked for: the sources and the folder, each time.
    #[must_use]
    pub fn linked(&self) -> Vec<(Vec<PathBuf>, PathBuf)> {
        self.state.borrow().linked.clone()
    }

    /// Makes Paste as link make this kind of link of every file from now on.
    pub fn set_link_kind(&self, kind: glint_core::links::Kind) {
        self.state.borrow_mut().link_kind = Some(kind);
    }

    /// Files are on the clipboard that have no path, by their names, as Outlook puts attachments there.
    pub fn promise_files(&self, names: &[&str]) {
        self.state.borrow_mut().promised = names.iter().map(|name| (*name).to_string()).collect();
    }

    /// A picture or text is on the clipboard: pasting with no files makes a file with this name.
    pub fn set_paste_file(&self, name: Option<&str>) {
        self.state.borrow_mut().paste_file = name.map(str::to_string);
    }

    /// The kinds the New menu has.
    pub fn set_new_kinds(&self, kinds: Vec<NewKind>) {
        self.state.borrow_mut().new_kinds = kinds;
    }

    /// The next New menu file isn't made within the few seconds the app is given.
    pub fn set_new_pending(&self, pending: bool) {
        self.state.borrow_mut().answers.new_pending = pending;
    }

    /// The next use of the clipboard fails with this message (another program holds it).
    pub fn fail_clipboard(&self, message: &str) {
        self.state.borrow_mut().clipboard_fail = Some(message.to_string());
    }

    /// The next file operation fails with this message.
    pub fn fail_next(&self, message: &str) {
        self.state.borrow_mut().fail = Some(message.to_string());
    }

    /// An item of more than `bytes` is too big for the Recycle Bin.
    pub fn set_bin_limit(&self, bytes: u64) {
        self.state.borrow_mut().answers.bin_limit = Some(bytes);
    }

    /// Another program has the item at `path` open from now on: no operation moves, renames or deletes it.
    pub fn set_in_use(&self, path: &str) {
        self.state.borrow_mut().answers.in_use = Some(path.into());
    }

    /// What is in `folder` is on a drive that was taken out, until this is called with None.
    pub fn set_away(&self, folder: Option<&str>) {
        self.state.borrow_mut().answers.away = folder.map(PathBuf::from);
    }

    /// The next file operation leaves these marks behind.
    pub fn leave_marks(&self, uncarried: Vec<Uncarried>) {
        self.state.borrow_mut().answers.uncarried = uncarried;
    }

    /// The disk has no Recycle Bin, as on a share: what is recycled is gone for good, once the person has said yes to
    /// Windows.
    pub fn without_a_bin(&self) {
        self.state.borrow_mut().answers.no_bin = true;
    }

    /// The next file operation is cancelled by the person in one of Windows' dialogs: nothing is done and it
    /// says it did not complete.
    pub fn cancel_next(&self) {
        self.state.borrow_mut().answers.cancel = true;
    }

    /// The marks of the item at `source` don't go along with it in the next file operation.
    pub fn leave_marks_next(&self, source: &str) {
        self.state.borrow_mut().answers.uncarried.push(Uncarried {
            source: source.to_string(),
            destination: String::new(),
            why: NotCarried::Refused(NotMarked::Drive),
        });
    }

    /// Holds file operations back until the returned sender sends (or is dropped): slow work.
    #[must_use]
    pub fn hold_ops(&self) -> async_channel::Sender<()> {
        let (gate, wait) = async_channel::bounded(1);
        self.state.borrow_mut().op_gate = Some(wait);
        gate
    }

    /// The copy queue refuses the next job with `error`.
    pub fn fail_queue(&self, error: glint_core::queue::Error) {
        self.state.borrow_mut().queue_error = Some(error);
    }

    /// Every file operation asked for, in order.
    #[must_use]
    pub fn ops(&self) -> Vec<FileOp> {
        self.state.borrow().ops.clone()
    }

    /// Who was to move the items of each of [`Self::ops`].
    #[must_use]
    pub fn movers(&self) -> Vec<Mover> {
        self.state.borrow().movers.clone()
    }

    /// Every job added to the copy queue: kind, sources, destination, verify.
    #[must_use]
    pub fn queued(&self) -> Vec<(JobKind, Vec<PathBuf>, PathBuf, bool)> {
        self.state.borrow().queued.clone()
    }

    /// The names in a folder as listed (sorted as the engine sorts them, hidden ones included).
    #[must_use]
    pub fn names(&self, path: &str) -> Vec<String> {
        self.state
            .borrow()
            .folders
            .get(&key(path))
            .map(|f| f.entries.iter().map(|e| e.name.clone()).collect())
            .unwrap_or_default()
    }

    /// Whether something is at `path`.
    #[must_use]
    pub fn exists(&self, path: &str) -> bool {
        entry_of(&self.state.borrow(), path).is_some()
    }

    /// The names in the Recycle Bin.
    #[must_use]
    pub fn bin_names(&self) -> Vec<String> {
        self.names(RECYCLE_BIN)
    }
}

pub(super) fn entry_of(state: &State, path: impl AsRef<Path>) -> Option<FileEntry> {
    let path = path.as_ref();
    if is_away(state, path) {
        return None;
    }
    // A share is in its server, which is no folder to `Path`.
    let folder = path
        .parent()
        .map_or_else(|| PathBuf::from(parent_path(&into_text(path))), Path::to_path_buf);
    state
        .folders
        .get(&key(&folder))?
        .entries
        .iter()
        .find(|e| same_item(&e.path, path))
        .cloned()
}

/// Whether `path` is in a folder that doesn't answer.
pub(super) fn is_away(state: &State, path: &Path) -> bool {
    let away = state.answers.away.as_ref();
    away.is_some_and(|away| path.starts_with(away))
}

/// The last part of the entry's path: its name with every unit (a recycled item's path is its `$R` copy).
pub(super) fn own_name(entry: &FileEntry) -> &OsStr {
    name_there(&entry.path).unwrap_or_default()
}

pub(super) fn taken(state: &State, folder: &Path, name: &OsStr) -> bool {
    state
        .folders
        .get(&key(folder))
        .is_some_and(|f| f.entries.iter().any(|e| own_name(e).eq_ignore_ascii_case(name)))
}

/// Puts a copy of `source` (and everything below it, for a folder) into `folder` under `name`. A folder becomes one with
/// a folder that has the name there, and is a new one with another date on another drive.
pub(super) fn copy_tree(state: &mut State, source: &FileEntry, folder: &Path, name: &OsStr) -> PathBuf {
    let anew = source.dir && source.path.components().next() != folder.components().next();
    let made = with_details(
        RawEntry {
            name: name.to_os_string(),
            dir: source.dir,
            size: source.size,
            modified: source.modified + i64::from(anew),
            attrs: source.attrs & !(attr::RECYCLED | attr::IN_ARCHIVE),
            ..Default::default()
        },
        folder,
    );
    let path = made.path.clone();
    let target = state.folders.entry(key(folder)).or_insert_with(empty_folder);
    target.entries.retain(|e| !same_item(&e.path, &path));
    target.entries.push(made);
    target.entries = sorted(std::mem::take(&mut target.entries));
    target.stamp += 1.0;
    if source.dir {
        let children = state
            .folders
            .get(&key(&source.path))
            .map(|f| f.entries.clone())
            .unwrap_or_default();
        state.folders.entry(key(&path)).or_insert_with(empty_folder);
        for child in children {
            copy_tree(state, &child, &path, own_name(&child));
        }
    }
    path
}

/// Whether another program has the item at `path` open. The person skips it in Windows' dialog, and Windows then
/// doesn't tell of it.
fn in_use(state: &State, path: &Path) -> bool {
    state.answers.in_use.as_ref().is_some_and(|open| same_item(open, path))
}

/// Takes the item at `path` off the disk, and everything below it.
pub(super) fn remove_tree(state: &mut State, path: &Path) {
    if let Some(folder) = path.parent().and_then(|parent| state.folders.get_mut(&key(parent))) {
        folder.entries.retain(|e| !same_item(&e.path, path));
        folder.stamp += 1.0;
    }
    let own = key(path);
    let below = format!("{own}\\");
    state.folders.retain(|k, _| *k != own && !k.starts_with(&below));
}

/// "name (2).ext", the way Explorer numbers a name that is taken, and "v1.2 (2)" for a folder, whose whole name is
/// its stem.
pub(super) fn numbered(name: &str, item: NewItem, n: u32) -> String {
    if n == 1 {
        return name.to_string();
    }
    match (item, name.rfind('.')) {
        (NewItem::File, Some(dot)) if dot > 0 => format!("{} ({n}){}", name.cut(..dot), name.cut(dot..)),
        _ => format!("{name} ({n})"),
    }
}

/// Makes a file or folder in `folder`, as `item` says, under the first free numbered name.
///
/// # Errors
///
/// When `folder` isn't on the fake disk, or no free name is found.
pub(super) fn make_numbered(
    state: &mut State,
    folder: impl AsRef<Path>,
    name: &str,
    item: NewItem,
) -> Result<PathBuf, DiskError> {
    let folder = folder.as_ref();
    if !state.folders.contains_key(&key(folder)) {
        return Err(DiskError::NoFolder);
    }
    let dir = item == NewItem::Folder;
    let free = (1..10_000)
        .map(|n| numbered(name, item, n))
        .find(|candidate| !taken(state, folder, OsStr::new(candidate)))
        .ok_or(DiskError::NoFreeName)?;
    let made = with_details(
        RawEntry {
            name: free.into(),
            dir,
            attrs: if dir { attr::DIRECTORY } else { 0 },
            modified: 100,
            ..Default::default()
        },
        folder,
    );
    let path = made.path.clone();
    let target = state.folders.entry(key(folder)).or_insert_with(empty_folder);
    target.entries.push(made);
    target.entries = sorted(std::mem::take(&mut target.entries));
    target.stamp += 1.0;
    if dir {
        state.folders.insert(key(&path), empty_folder());
    }
    Ok(path)
}

/// Does what Windows' file engine would, on the fake disk. A name that's taken is skipped (Windows would ask).
///
/// # Errors
///
/// The message a test set to fail the next operation, or when an item to copy, move, delete or rename isn't on the fake
/// disk, or a rename's name is taken.
pub(super) fn apply(state: &mut State, op: &FileOp) -> Result<Performed, DiskError> {
    if let Some(message) = state.fail.take() {
        return Err(DiskError::Told(message));
    }
    if std::mem::take(&mut state.answers.cancel) {
        return Ok(Performed::default());
    }
    let items = match op {
        FileOp::Copy { sources, dest } => transfer(state, sources, dest, JobKind::Copy)?,
        FileOp::Move { sources, dest } => {
            // What is in a folder goes with it, as core has it.
            let along = gone_along(sources, dest);
            let going: Vec<PathBuf> = sources.iter().filter(|source| !along(source)).cloned().collect();
            transfer(state, &going, dest, JobKind::Move)?
        }
        FileOp::Delete { paths, how, .. } => delete(state, paths, *how)?,
        FileOp::Rename { path, name } => rename(state, path, name)?,
        FileOp::MoveBack { items } => place_back(state, items, Placing::Move)?,
        FileOp::Restore { items, taken } => restore(state, items, *taken)?,
        FileOp::CopyInto { items, .. } => place_back(state, items, Placing::Copy)?,
        FileOp::Purge { paths } => purge(state, paths),
    };
    let for_good = matches!(
        op,
        FileOp::Purge { .. }
            | FileOp::Delete {
                how: Deleting::ForGood,
                ..
            }
    );
    let told = |path: &Path| items.iter().any(|item| item.from == path && item.to.is_some());
    // Of a folder that went into one of its name, only what was in it is told.
    let went = |path: &&Path| told(path) || entry_of(state, path).is_none();
    Ok(Performed {
        completed: for_good || op.asked().iter().all(went),
        cancelled: false,
        items,
        uncarried: std::mem::take(&mut state.answers.uncarried),
    })
}

/// What does the `step` of a plan, and the change that is made of what it did.
pub(super) fn as_operation(step: Step) -> (FileOp, fn(Vec<Done>) -> Change) {
    let path = step.path;
    let into = |folder| MoveItem {
        name: path.file_name().unwrap_or_default().to_os_string(),
        path: path.clone(),
        folder,
    };
    match step.what {
        Deed::Recycle => {
            let op = FileOp::Delete {
                paths: vec![path],
                how: Deleting::ToRecycleBin,
                confirm: Confirmation::Skip,
            };
            (op, Change::Recycled)
        }
        Deed::Rename(name) => (
            FileOp::Rename {
                path,
                name: name.into(),
            },
            renamed,
        ),
        Deed::Move(folder) => (
            FileOp::MoveBack {
                items: vec![into(folder)],
            },
            Change::Moved,
        ),
        Deed::Copy(folder) => (
            FileOp::CopyInto {
                items: vec![into(folder)],
                by: CopyingInto::Paste,
            },
            Change::Copied,
        ),
    }
}

/// The change that `items` have other names, with what gives them back those they had.
fn renamed(items: Vec<Done>) -> Change {
    let back = items.into_iter().filter_map(|item| {
        Some(RenamePair {
            from: into_text(item.to?),
            to: into_text(item.from),
        })
    });
    Change::Renamed(back.collect())
}

/// Why an operation on the fake disk failed.
#[derive(Debug, thiserror::Error)]
pub(super) enum DiskError {
    /// What a test asked the next operation to say.
    #[error("{0}")]
    Told(String),
    #[error("Can't find “{}”", .0.display())]
    Missing(PathBuf),
    #[error("The system cannot find the path specified")]
    NoFolder,
    #[error("Couldn't find a free name")]
    NoFreeName,
    #[error("A file with that name already exists")]
    NameTaken,
    /// These are too big for the Recycle Bin.
    #[error("Too big for the Recycle Bin")]
    TooBig(Vec<PathBuf>),
    /// The names of these are taken where they go back to from the Recycle Bin.
    #[error("The name is taken")]
    Taken(Vec<MoveItem>),
    /// An operation stopped after some items were done: those, and why it stopped.
    #[error("{why}")]
    Stopped {
        /// The items done before it stopped.
        done: Vec<ItemResult>,
        /// Why it stopped.
        why: Box<DiskError>,
    },
}

/// `why` after `done`, keeping what was done when there is any.
fn stopped(done: Vec<ItemResult>, why: DiskError) -> DiskError {
    if done.is_empty() {
        why
    } else {
        DiskError::Stopped {
            done,
            why: Box::new(why),
        }
    }
}

/// Copies or moves `sources` into `dest`, as `kind` says. A folder whose name another folder has there goes into that one,
/// item by item, a copy beside its original gets another name, and any other item whose name is taken is skipped.
///
/// # Errors
///
/// When a source isn't on the fake disk.
pub(super) fn transfer(
    state: &mut State,
    sources: &[PathBuf],
    dest: &Path,
    kind: JobKind,
) -> Result<Vec<ItemResult>, DiskError> {
    let mut items = Vec::new();
    for from in sources {
        let Some(entry) = entry_of(state, from) else {
            return Err(stopped(items, DiskError::Missing(from.clone())));
        };
        if kind == JobKind::Move && in_use(state, from) {
            continue;
        }
        let there = entry_of(state, dest.join(own_name(&entry)));
        let another = there.filter(|there| there.dir && entry.dir && !same_item(&there.path, from));
        if let Some(there) = another {
            items.extend(merge(state, from, &there.path, kind)?);
            continue;
        }
        let mut name = own_name(&entry).to_owned();
        if kind == JobKind::Copy && in_folder(from, dest) {
            let given = into_text(&name);
            let (stem, extension) = split_extension(&given, entry.dir);
            let dot = if extension.is_empty() { "" } else { "." };
            name = format!("{stem} - Copy{dot}{extension}").into();
        }
        if taken(state, dest, &name) {
            items.push(ItemResult {
                from: from.clone(),
                to: None,
            });
            continue;
        }
        let to = copy_tree(state, &entry, dest, &name);
        if kind == JobKind::Move {
            remove_tree(state, from);
        }
        items.push(ItemResult {
            from: from.clone(),
            to: Some(to),
        });
    }
    Ok(items)
}

/// Copies or moves what is in the folder `from` into the folder `into`, item by item, as `kind` says. A folder that a
/// move left nothing in goes.
///
/// # Errors
///
/// Those of [`transfer`].
fn merge(state: &mut State, from: &Path, into: &Path, kind: JobKind) -> Result<Vec<ItemResult>, DiskError> {
    let inside = |state: &State| -> Vec<PathBuf> {
        let folder = state.folders.get(&key(from));
        let entries = folder.into_iter().flat_map(|folder| &folder.entries);
        entries.map(|item| item.path.clone()).collect()
    };
    let items = transfer(state, &inside(state), into, kind)?;
    if kind == JobKind::Move && inside(state).is_empty() {
        remove_tree(state, from);
    }
    Ok(items)
}

/// Moves `paths` to the fake Recycle Bin, or deletes them for good, as `how` says.
///
/// # Errors
///
/// When a path isn't on the fake disk, or is too big for the Recycle Bin, after the others went.
pub(super) fn delete(state: &mut State, paths: &[PathBuf], how: Deleting) -> Result<Vec<ItemResult>, DiskError> {
    let (mut items, mut too_big) = (Vec::new(), Vec::new());
    for from in paths {
        let Some(entry) = entry_of(state, from) else {
            return Err(stopped(items, DiskError::Missing(from.clone())));
        };
        if in_use(state, from) {
            continue;
        }
        if how == Deleting::ForGood || state.answers.no_bin {
            remove_tree(state, from);
            items.push(ItemResult {
                from: from.clone(),
                to: None,
            });
            continue;
        }
        if state.answers.bin_limit.is_some_and(|limit| entry.size > limit) {
            too_big.push(from.clone());
            continue;
        }
        state.bin_seq += 1;
        let name = own_name(&entry).to_os_string();
        let mut staged = OsString::from(format!("$R{}", state.bin_seq));
        staged.push(&name);
        let stored = copy_tree(state, &entry, Path::new(BIN_STORE), &staged);
        remove_tree(state, from);
        let listed = with_details(
            RawEntry {
                name,
                path: Some(stored.clone()),
                dir: entry.dir,
                size: entry.size,
                modified: 500,
                attrs: attr::RECYCLED | if entry.dir { attr::DIRECTORY } else { 0 },
                origin: from.parent().map(Path::to_path_buf),
                ..Default::default()
            },
            BIN_STORE,
        );
        let bin = state.folders.entry(key(RECYCLE_BIN)).or_insert_with(empty_folder);
        bin.entries.push(listed);
        bin.entries = sorted(std::mem::take(&mut bin.entries));
        bin.stamp += 1.0;
        items.push(ItemResult {
            from: from.clone(),
            to: Some(stored),
        });
    }
    if too_big.is_empty() {
        Ok(items)
    } else {
        Err(stopped(items, DiskError::TooBig(too_big)))
    }
}

/// Gives `path` the name `name`, in the same folder.
///
/// # Errors
///
/// When `path` isn't on the fake disk, or its folder already has an item named `name`.
pub(super) fn rename(state: &mut State, path: &Path, name: &OsStr) -> Result<Vec<ItemResult>, DiskError> {
    let entry = entry_of(state, path).ok_or_else(|| DiskError::Missing(path.to_path_buf()))?;
    let folder = path.parent().ok_or_else(|| DiskError::Missing(path.to_path_buf()))?;
    if taken(state, folder, name) {
        return Err(DiskError::NameTaken);
    }
    if in_use(state, path) {
        return Ok(Vec::new());
    }
    let to = copy_tree(state, &entry, folder, name);
    remove_tree(state, path);
    Ok(vec![ItemResult {
        from: path.to_path_buf(),
        to: Some(to),
    }])
}

/// Takes `back` out of the fake Recycle Bin. For one whose name is taken, `how` says what to do. A folder goes into one
/// that has its name, without a question.
///
/// # Errors
///
/// When an item isn't on the fake disk, or its name is taken and `how` is to ask, after the others went back.
pub(super) fn restore(state: &mut State, back: &[MoveItem], how: Taken) -> Result<Vec<ItemResult>, DiskError> {
    let (mut ready, mut waiting, mut replaced) = (Vec::new(), Vec::new(), Vec::new());
    for item in back {
        let mut item = item.clone();
        let is_folder = |path: &Path| entry_of(state, path).is_some_and(|entry| entry.dir);
        let merges = is_folder(&item.path) && is_folder(&item.folder.join(&item.name));
        match how {
            _ if merges || !taken(state, &item.folder, &item.name) => ready.push(item),
            Taken::Ask => waiting.push(item),
            Taken::Replace => {
                let there = item.folder.join(&item.name);
                replaced.extend(delete(state, &[there], Deleting::ToRecycleBin)?);
                ready.push(item);
            }
            Taken::KeepBoth => {
                let name = into_text(&item.name);
                let free = (2..10_000)
                    .map(|n| OsString::from(numbered(&name, NewItem::File, n)))
                    .find(|free| !taken(state, &item.folder, free));
                item.name = free.ok_or(DiskError::NoFreeName)?;
                ready.push(item);
            }
        }
    }
    let mut items = place_back(state, &ready, Placing::Restore)?;
    items.extend(replaced);
    if waiting.is_empty() {
        Ok(items)
    } else {
        Err(stopped(items, DiskError::Taken(waiting)))
    }
}

/// What happens to the files an operation puts back where they were.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Placing {
    /// Moved back by undo.
    Move,
    /// Taken out of the Recycle Bin.
    Restore,
    /// Copied back by undo, leaving the originals.
    Copy,
}

/// Makes `folder` again, and those it is in, where they are gone.
///
/// # Errors
///
/// When no folder above it is on the fake disk.
fn make_again(state: &mut State, folder: &Path) -> Result<(), DiskError> {
    if entry_of(state, folder).is_some() || state.folders.contains_key(&key(folder)) {
        return Ok(());
    }
    let (Some(parent), Some(name)) = (folder.parent(), folder.file_name()) else {
        return Err(DiskError::NoFolder);
    };
    make_again(state, parent)?;
    make_numbered(state, parent, &into_text(name), NewItem::Folder).map(drop)
}

/// Puts `back` into the folders the items name; one whose name is taken there is skipped, unless both are folders. What
/// is restored goes into such a folder item by item, each told as the folder that it came in. An undo and a restore
/// make a folder again that is gone.
///
/// # Errors
///
/// When an item isn't on the fake disk, or its folder can't be made again.
pub(super) fn place_back(state: &mut State, back: &[MoveItem], placing: Placing) -> Result<Vec<ItemResult>, DiskError> {
    let mut items = Vec::new();
    for item in back {
        let Some(entry) = entry_of(state, &item.path) else {
            return Err(stopped(items, DiskError::Missing(item.path.clone())));
        };
        if placing != Placing::Copy {
            if in_use(state, &item.path) {
                continue;
            }
            make_again(state, &item.folder)?;
        }
        let went = |to: Option<PathBuf>| ItemResult {
            from: item.path.clone(),
            to,
        };
        match entry_of(state, item.folder.join(&item.name)) {
            Some(there) if !(there.dir && entry.dir) => items.push(went(None)),
            Some(there) if placing == Placing::Restore => {
                let came = merge(state, &item.path, &there.path, JobKind::Move)?;
                items.extend(came.into_iter().map(|came| went(came.to)));
            }
            _ => {
                items.push(went(Some(copy_tree(state, &entry, &item.folder, &item.name))));
                if placing != Placing::Copy {
                    remove_tree(state, &item.path);
                }
            }
        }
        if placing == Placing::Restore && entry_of(state, &item.path).is_none() {
            let bin = state.folders.entry(key(RECYCLE_BIN)).or_insert_with(empty_folder);
            bin.entries.retain(|e| !same_item(&e.path, &item.path));
            bin.stamp += 1.0;
        }
    }
    Ok(items)
}

/// Removes `paths` from the fake Recycle Bin for good.
pub(super) fn purge(state: &mut State, paths: &[PathBuf]) -> Vec<ItemResult> {
    let mut items = Vec::new();
    for from in paths {
        remove_tree(state, from);
        let bin = state.folders.entry(key(RECYCLE_BIN)).or_insert_with(empty_folder);
        bin.entries.retain(|e| !same_item(&e.path, from));
        bin.stamp += 1.0;
        items.push(ItemResult {
            from: from.clone(),
            to: None,
        });
    }
    items
}
