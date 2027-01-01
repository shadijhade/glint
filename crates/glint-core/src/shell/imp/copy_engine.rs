//! File operations done by Windows' copy engine, with its own progress and questions, and the marks carried to where
//! the items went.

use super::super::{Back, Confirmation, Deleting, Done, Error, FileOp, Performed, inner};
use super::in_sta;
use crate::marks::carry::Uncarried;
use crate::marks::going::Going;
use crate::marks::{Transfer, caps};
use crate::recycle::in_bin;
use crate::shell::file_op::carry_to_copies;
use crate::shell::progress::{self, Operation, Told};
use crate::shell::without_streams::only_marks_stay;
use glint_model::marks::Marks;
use glint_model::paths::{into_text, name_there, path_key, same_path, share_name};
use glint_win::CallError;
use glint_win::shell::ShellItem;
use glint_win::shell::copy_engine::{self, CopyEngine, Flags, Follow, Outcome};
use glint_win::shell::recycle_bin;
use glint_win::text::is_misread;
use glint_win::window::{self, Hwnd};
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::ops::ControlFlow;
use std::os::windows::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

/// Visible top-level windows of this process, without those of the thread that made `owner`: they are Glint's own, which
/// come up where they are to.
fn visible_windows(owner: Option<Hwnd>) -> HashSet<Hwnd> {
    let (me, ui) = (std::process::id(), owner.map(Hwnd::thread_id));
    let mut found = HashSet::new();
    window::each_top_level(|window| {
        if window.process_id() == me && window.is_visible() && Some(window.thread_id()) != ui {
            found.insert(window);
        }
        ControlFlow::Continue(())
    });
    found
}

/// The copy engine shows its progress, "Replace or Skip Files" and confirmation dialogs from a
/// thread of its own, unowned, so they can open behind our window. While `done` is false, bring each new
/// one to the front like Explorer's (if we're not the foreground app, Windows flashes it instead).
/// Waits on a Condvar first so quick operations (<100 ms) finish with zero sleep and no `EnumWindows` call.
///
/// `asks_midway` is given each, and says whether the engine asks there about an item that it is at. Glint goes on meanwhile,
/// as it does while Windows' own window asks: whoever has to close a file first may have it open in Glint.
fn raise_new_dialogs(
    owner: Option<Hwnd>,
    asks_midway: impl Fn(Hwnd) -> bool + Send + 'static,
    done: Arc<(Mutex<bool>, Condvar)>,
) -> std::thread::JoinHandle<()> {
    let ours = visible_windows(owner);
    crate::named_thread("shell-dialogs", move || {
        let (lock, wake) = &*done;
        let mut shown = ours.clone();
        let mut finished = lock.lock().unwrap_or_else(PoisonError::into_inner);
        while !*finished {
            let (guard, _) = wake
                .wait_timeout(finished, Duration::from_millis(100))
                .unwrap_or_else(PoisonError::into_inner);
            finished = guard;
            if *finished {
                break;
            }
            drop(finished);
            let now = visible_windows(owner);
            for window in now.difference(&shown) {
                window.bring_to_front();
                let asks = asks_midway(*window);
                if let Some(owner) = owner.filter(|_| asks) {
                    owner.enable();
                }
            }
            // A dialog that closes and opens again (the next conflict) is raised again.
            shown = now.union(&ours).copied().collect();
            finished = lock.lock().unwrap_or_else(PoisonError::into_inner);
        }
    })
}

/// Stops the dialog raiser when dropped, so it ends even when the operation panics.
struct Raising(Arc<(Mutex<bool>, Condvar)>);

impl Drop for Raising {
    fn drop(&mut self) {
        *self.0.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.0.1.notify_one();
    }
}

/// The shell item for `path`.
///
/// # Errors
///
/// `Error::Item` when Windows can't make an item of `path` (it isn't there, say), and `Error::LooseEnding` when it would
/// make one of another item: it drops the dots and spaces that end a name.
pub(crate) fn item(path: &Path) -> Result<ShellItem, Error> {
    if is_misread(path) {
        return Err(Error::LooseEnding(loose_name(path)));
    }
    ShellItem::from_path(path).map_err(|e| Error::Item {
        path: into_text(path),
        error: e.into(),
    })
}

/// The name for which Windows reads `path` as another's ([`is_misread`]): its own when that ends in a dot or a space, else
/// that of a folder in it, which only a single dot at its end makes so.
pub(in crate::shell) fn loose_name(path: &Path) -> String {
    let mut names = path.iter().rev().map(into_text);
    let own = names.next().filter(|name| name.ends_with(['.', ' ']));
    own.or_else(|| names.find(|name| name.ends_with('.') && !name.ends_with("..")))
        .unwrap_or_default()
}

/// A path's bytes without its trailing backslashes, to compare paths in memory.
fn trimmed(path: &Path) -> &[u8] {
    let mut bytes = path.as_os_str().as_encoded_bytes();
    while let Some(rest) = bytes.strip_suffix(b"\\") {
        bytes = rest;
    }
    bytes
}

/// Whether `path` is in `dir`, with the folder's name in any case.
pub(in crate::shell) fn parent_is(path: &Path, dir: &Path) -> bool {
    path.parent().is_some_and(|parent| is_the_path(parent, dir))
}

/// Whether `path` and `other` are one path, in any case.
pub(in crate::shell) fn is_the_path(path: &Path, other: &Path) -> bool {
    match (path.to_str(), other.to_str()) {
        (Some(path), Some(other)) => same_path(path, other),
        _ => path == other,
    }
}

/// The items an operation asks for, each by the path the shell has for it and as the caller gave it. The engine reports
/// an item by the shell's path, which has each folder's long name where the caller's may have an 8.3 one
/// (`C:\PROGRA~1`), and it reports every item inside the folders too.
#[derive(Debug, Default)]
struct Asked {
    items: HashMap<Vec<u8>, PathBuf>,
    /// The folders that go into one of their name, each with that one, by the paths the shell has for them: those asked for,
    /// and those inside them. When that one isn't there yet, one of the folders before it in `going` brings it, and here is how
    /// many those are; else 0.
    merging: HashMap<(Vec<u8>, String), usize>,
    /// The folders that a move has, in its order, by where they go.
    going: HashMap<String, Vec<PathBuf>>,
    /// The items that are copied, moved or restored, each with where it goes.
    places: Vec<(PathBuf, PathBuf)>,
}

impl Asked {
    /// A path's key: the same path in any ASCII case, with or without a trailing backslash, is one key.
    fn key(path: &Path) -> Vec<u8> {
        trimmed(path).to_ascii_lowercase()
    }

    /// The key of the item at `from` that goes to `to`, which has the name that was there in any case.
    fn pair(from: &Path, to: &Path) -> (Vec<u8>, String) {
        (Self::key(from), path_key(&into_text(to)))
    }

    /// The shell item for `path`, which the operation asks for.
    ///
    /// # Errors
    ///
    /// `Error::Item` when Windows can't make an item of `path`.
    fn item(&mut self, path: &Path) -> Result<ShellItem, Error> {
        let made = item(path)?;
        self.note(path, made.file_system_path().as_deref());
        Ok(made)
    }

    /// The shell item for `path`, which is copied, moved or restored into `folder` as `name`. `kind` says how Undo
    /// takes it back: what was restored is recycled, as a copy is.
    ///
    /// # Errors
    ///
    /// `Error::Item` when Windows can't make an item of `path`.
    fn item_into(
        &mut self,
        path: &Path,
        folder: &ShellItem,
        name: Option<&OsStr>,
        kind: Transfer,
    ) -> Result<ShellItem, Error> {
        let made = self.item(path)?;
        if let (Some(from), Some(folder), Some(name)) = (made.file_system_path(), folder.file_system_path(), name) {
            let place = folder.join(name);
            if is_folder(&from) {
                self.note_merging(from.clone(), place.clone(), kind);
            }
            self.places.push((from, place));
        }
        Ok(made)
    }

    /// Whether something is where one of the items goes, or another of them goes there too.
    fn meets_one(&self) -> bool {
        let mut before = HashSet::new();
        let mut places = self.places.iter().map(|(_, place)| place);
        places.any(|place| !before.insert(path_key(&into_text(place))) || place.symlink_metadata().is_ok())
    }

    /// Whether one of the items goes to a drive that keeps no streams.
    fn leaves_streams(&self) -> bool {
        let folders: HashSet<&Path> = self.places.iter().filter_map(|(_, place)| place.parent()).collect();
        folders
            .into_iter()
            .any(|folder| caps::keeps_streams(folder).is_ok_and(|keeps| !keeps))
    }

    /// Notes the folder `from` if there is a folder at `to`, where it goes, or an earlier one of a move brings one
    /// there, and each folder inside it for which there is one too: Windows makes one of the two, without asking. What
    /// is copied or restored to one name is one folder, which Undo takes away whole, but what was moved goes back to
    /// where each was.
    fn note_merging(&mut self, from: PathBuf, to: PathBuf, kind: Transfer) {
        let mut left = vec![(from, to)];
        while let Some((from, to)) = left.pop() {
            let is_there = to.is_dir();
            let pair = Self::pair(&from, &to);
            let going = self.going.entry(pair.1.clone()).or_default();
            let before = going.len();
            if kind == Transfer::Move {
                going.push(from.clone());
            }
            if !is_there && before == 0 {
                continue;
            }
            let mut look_into =
                |folder: &Path| left.extend(folders_in(folder).map(|name| (folder.join(&name), to.join(&name))));
            look_into(&from);
            if !is_there && before == 1 {
                // The first one hasn't been looked into yet. What is in it goes before what is in this one.
                look_into(&going[0]);
            }
            self.merging.insert(pair, if is_there { 0 } else { before });
        }
    }

    /// The item asked for that the one at `path` is or was in, as the caller gave it.
    fn asked_for(&self, path: &Path) -> Option<&PathBuf> {
        path.ancestors().find_map(|at| self.items.get(&Self::key(at)))
    }

    /// Notes `path` as asked for, by `shell`, the path the shell has for it, or by `path` itself when it has none.
    fn note(&mut self, path: &Path, shell: Option<&Path>) {
        self.items
            .entry(Self::key(shell.unwrap_or(path)))
            .or_insert_with(|| path.to_path_buf());
    }

    /// The engine's reports on the items asked for, each from the path the caller gave, and on what it recycled along
    /// with them, which is in the Recycle Bin by itself: a web page takes the folder of its files there.
    fn reported(&self, done: Vec<copy_engine::Done>) -> Vec<Done> {
        done.into_iter()
            .filter_map(|d| {
                let along = || d.to.as_deref().is_some_and(in_bin).then_some(&d.from);
                let from = self.items.get(&Self::key(&d.from)).or_else(along)?.clone();
                Some(Done { from, to: d.to })
            })
            .collect()
    }

    /// What the engine `did`, in its order, as [`Asked::reported`] has it, but with what went into a folder that was there
    /// already, one by one, in place of the folder that it came in. `None` when there was no such folder.
    fn one_by_one(&self, did: &[copy_engine::Done]) -> Option<Vec<Done>> {
        if self.merging.is_empty() {
            return None;
        }
        let mut items = Vec::new();
        let folders: HashSet<&Vec<u8>> = self.merging.keys().map(|(folder, _)| folder).collect();
        // What has gone with all that is in it.
        let mut whole: HashSet<Vec<u8>> = HashSet::new();
        for done in did {
            let has_gone = |folder: &PathBuf| folder.ancestors().any(|above| whole.contains(&Self::key(above)));
            // One folder can go into several, and only some have one of its name. A skipped one went nowhere.
            let merged = |from: &Path, to: Option<&Path>| {
                let Some(to) = to else {
                    return folders.contains(&Self::key(from));
                };
                let pair = Self::pair(from, to);
                let going = || self.going.get(&pair.1).into_iter().flatten();
                (self.merging.get(&pair)).is_some_and(|&before| before == 0 || going().take(before).any(has_gone))
            };
            if merged(&done.from, done.to.as_deref()) {
                continue;
            }
            let folder = done.to.as_deref().and_then(Path::parent);
            if done.from.parent().is_some_and(|from| merged(from, folder)) {
                items.push(Done {
                    from: done.from.clone(),
                    to: done.to.clone(),
                });
            } else {
                items.extend(self.reported(vec![done.clone()]));
            }
            if done.to.is_some() {
                whole.insert(Self::key(&done.from));
            }
        }
        Some(items)
    }
}

/// Whether `path` is a folder itself. A link to one goes as the link.
fn is_folder(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|item| item.is_dir())
}

/// The names of the folders in the folder `path`, without the links to one.
fn folders_in(path: &Path) -> impl Iterator<Item = OsString> {
    let items = std::fs::read_dir(path).into_iter().flatten().flatten();
    let folders = items.filter(|item| item.file_type().is_ok_and(|kind| kind.is_dir()));
    folders.map(|folder| folder.file_name())
}

/// Does the operation `op` with Windows' copy engine on a thread of its own, and carries the marks kept apart from the
/// files to where the items went.
///
/// # Errors
///
/// When an item can't be found, a folder can't be made, or the copy engine fails.
pub(crate) fn file_op(owner: isize, op: FileOp) -> Result<Performed, Error> {
    // Marks kept beside the files or on this PC, and not in them, go where the items went (marks::carry). An
    // item in the Recycle Bin keeps its line where it was, for when it comes back.
    let transfer = match &op {
        FileOp::Copy { .. } | FileOp::CopyInto { .. } | FileOp::Sync { .. } => Some(Transfer::Copy),
        FileOp::Move { .. } | FileOp::Rename { .. } | FileOp::MoveBack { .. } => Some(Transfer::Move),
        FileOp::Delete { .. } | FileOp::Restore { .. } | FileOp::Purge { .. } => None,
    };
    // A folder's own marks are in its own streams, and a move to another drive leaves those behind (Windows
    // makes the folder anew there): read before it goes, given to it where it went.
    // Marks take a path as text.
    let leaving: Vec<&Path> = match &op {
        FileOp::Move { sources, .. } => sources.iter().map(PathBuf::as_path).collect(),
        FileOp::MoveBack { items } => items.iter().map(|back| back.path.as_path()).collect(),
        _ => Vec::new(),
    };
    let own: Vec<(String, Marks)> = leaving
        .into_iter()
        .filter(|path| path.is_dir())
        .map(|path| {
            let path = into_text(path);
            let marks = crate::marks::carry::taken(&path);
            (path, marks)
        })
        .filter(|(_, marks)| !marks.is_empty())
        .collect();
    // The folders inside a moved folder lose theirs the same way, but only when the move leaves the volume (on one
    // it is a rename and costs nothing here): read now, for afterwards the source is gone.
    let going: Vec<(&Path, &Path)> = match &op {
        FileOp::Move { sources, dest } => sources.iter().map(|s| (s.as_path(), dest.as_path())).collect(),
        FileOp::MoveBack { items } => items
            .iter()
            .map(|back| (back.path.as_path(), back.folder.as_path()))
            .collect(),
        _ => Vec::new(),
    };
    let inside = inner::read_before_move(&going, &inner::same_volume, &crate::marks::carry::taken);
    let (mut performed, one_by_one) = in_sta(move || perform(owner, op))??;
    let left = std::mem::take(&mut performed.uncarried);
    if transfer == Some(Transfer::Copy) {
        // The folders inside the originals, still there, give theirs to the copies' folders.
        performed.uncarried = carry_to_copies(&performed.items);
    } else if let Some(transfer) = transfer {
        let pairs: Vec<(String, String)> = performed
            .items
            .iter()
            .filter_map(|done| Some((into_text(&done.from), into_text(done.to.as_deref()?))))
            .collect();
        performed.uncarried = crate::marks::carry::carry(&pairs, transfer);
        give_own(
            &own,
            &pairs,
            &mut performed.uncarried,
            &crate::marks::carry::taken,
            &crate::marks::carry::given,
        );
        performed.uncarried.extend(inner::give_inside(
            &pairs,
            &inside,
            &crate::marks::carry::taken,
            &crate::marks::carry::given,
        ));
    }
    // An item that was asked for is told of by both.
    let is_named = |left: &Uncarried| {
        performed
            .uncarried
            .iter()
            .any(|one| one.destination == left.destination)
    };
    let more: Vec<Uncarried> = left.into_iter().filter(|left| !is_named(left)).collect();
    performed.uncarried.extend(more);
    if let Some(items) = one_by_one {
        performed.items = items;
    }
    Ok(performed)
}

/// Gives each moved folder's own marks, read before it went, to where it went, once its destination has none. What
/// `given` couldn't keep goes to `uncarried`, except a refusal for a destination `carry` already named.
fn give_own(
    own: &[(String, Marks)],
    pairs: &[(String, String)],
    uncarried: &mut Vec<Uncarried>,
    taken: &dyn Fn(&str) -> Marks,
    given: &dyn Fn(&str, &Marks) -> Vec<Uncarried>,
) {
    for (from, marks) in own {
        let to = pairs
            .iter()
            .find(|(source, _)| source.eq_ignore_ascii_case(from))
            .map(|(_, to)| to);
        // Only where it has none now: a folder that kept its streams, or one it was merged into, keeps its own.
        if let Some(to) = to.filter(|to| taken(to).is_empty()) {
            for left in given(to, marks) {
                if !uncarried
                    .iter()
                    .any(|named| named.destination.eq_ignore_ascii_case(&left.destination))
                {
                    uncarried.push(left);
                }
            }
        }
    }
}

/// A recycled item is `$R…` in the Recycle Bin's folder, with its original path and deletion time
/// in `$I…` next to it: once the `$R` file is back, that record goes too, as Restore does.
fn forget_recycled(recycled: &Path) {
    if let Some(record) = crate::recycle::record_of(recycled).filter(|_| in_bin(recycled)) {
        crate::fsx::tidy(std::fs::remove_file(record));
    }
}

/// The items restored or purged whose Recycle Bin records to forget: those that are gone from there. A skipped one
/// isn't, nor is a folder that went into another one but for a skipped file in it, and without its record what is left
/// can't be restored.
fn records_to_forget<'a>(items: &'a [Done], exists: &dyn Fn(&Path) -> bool) -> Vec<&'a Path> {
    let items = items.iter().map(|done| done.from.as_path());
    items.filter(|item| !exists(item)).collect()
}

/// The engine's flags for a delete. A recycle that doesn't ask, as in Explorer, still warns about an item that can't be
/// recycled.
fn delete_flags(how: Deleting, confirm: Confirmation) -> Flags {
    let recycle = Flags::ALLOW_UNDO | Flags::RECYCLE_ON_DELETE;
    let how = match (how, confirm) {
        (Deleting::ForGood, Confirmation::Ask) => return Flags::NONE,
        (Deleting::ForGood, Confirmation::Skip) => return Flags::NO_CONFIRMATION,
        (Deleting::ToRecycleBin, _) => recycle,
        (Deleting::ToRecycleBinAlone, _) => recycle | Flags::NO_CONNECTED_ELEMENTS,
    };
    match confirm {
        Confirmation::Ask => how,
        Confirmation::Skip => how | Flags::NO_CONFIRMATION | Flags::WANT_NUKE_WARNING,
    }
}

/// Queues what `op` does on `engine`, notes in `asked` the items it asks for, and says whether there is anything to do
/// (moving files into the folder they're in is nothing).
///
/// # Errors
///
/// When an item can't be found, a folder can't be made, or the copy engine refuses an item.
fn queue(engine: &CopyEngine, op: FileOp, asked: &mut Asked) -> Result<bool, Error> {
    let restoring = matches!(op, FileOp::Restore { .. });
    match op {
        FileOp::MoveBack { items } | FileOp::Restore { items, .. } => {
            engine.set_flags(Flags::ALLOW_UNDO | Flags::NO_CONFIRM_MKDIR)?;
            // All items are looked up before any folder is made: a missing one leaves no new folder behind then, and no
            // folder made here is taken for one that was there. What is moved back is told whole, as an Undo that went
            // into another folder has no Redo.
            let look_up = |back: &Back| {
                if restoring && back.place().is_dir() {
                    asked.item_into(&back.path, &item(&back.folder)?, Some(&back.name), Transfer::Copy)
                } else {
                    asked.places.push((back.path.clone(), back.place()));
                    asked.item(&back.path)
                }
            };
            let found: Vec<ShellItem> = items.iter().map(look_up).collect::<Result<_, _>>()?;
            for (back, found) in items.iter().zip(&found) {
                // As File Explorer restores: into the folder it was in, made again if it's gone.
                if !back.folder.exists() {
                    std::fs::create_dir_all(&back.folder).map_err(|error| Error::Folder {
                        path: into_text(&back.folder),
                        error,
                    })?;
                }
                engine.move_item(found, &item(&back.folder)?, Some(&back.name))?;
            }
        }
        FileOp::Purge { paths } => {
            engine.set_flags(Flags::NO_CONFIRMATION)?;
            for path in &paths {
                engine.delete_item(&asked.item(path)?)?;
            }
        }
        FileOp::CopyInto { items } | FileOp::Sync { items } => {
            engine.set_flags(Flags::ALLOW_UNDO | Flags::NO_CONFIRM_MKDIR)?;
            for each in &items {
                let folder = item(&each.folder)?;
                let found = asked.item_into(&each.path, &folder, Some(&each.name), Transfer::Copy)?;
                engine.copy_item(&found, &folder, Some(&each.name))?;
            }
        }
        FileOp::Copy { sources, dest } => {
            // Pasting into the folder the files came from makes "name - Copy" duplicates, like Explorer.
            let duplicate = sources.iter().all(|s| parent_is(s, &dest));
            let rename = if duplicate {
                Flags::RENAME_ON_COLLISION
            } else {
                Flags::NONE
            };
            engine.set_flags(Flags::ALLOW_UNDO | Flags::NO_CONFIRM_MKDIR | rename)?;
            let folder = item(&dest)?;
            for source in &sources {
                let found = if duplicate {
                    asked.item(source)?
                } else {
                    asked.item_into(source, &folder, name_there(source), Transfer::Copy)?
                };
                // By itself, Windows would call a share's copy "photos (nas)".
                engine.copy_item(&found, &folder, share_name(source))?;
            }
        }
        FileOp::Move { sources, dest } => {
            let sources: Vec<PathBuf> = sources.into_iter().filter(|s| !parent_is(s, &dest)).collect();
            if sources.is_empty() {
                return Ok(false);
            }
            engine.set_flags(Flags::ALLOW_UNDO | Flags::NO_CONFIRM_MKDIR)?;
            let folder = item(&dest)?;
            for source in &sources {
                let found = asked.item_into(source, &folder, name_there(source), Transfer::Move)?;
                engine.move_item(&found, &folder, None)?;
            }
        }
        FileOp::Delete { paths, how, confirm } => {
            engine.set_flags(delete_flags(how, confirm))?;
            for path in &paths {
                engine.delete_item(&asked.item(path)?)?;
            }
        }
        FileOp::Rename { path, name } => {
            engine.set_flags(Flags::ALLOW_UNDO)?;
            engine.rename_item(&asked.item(&path)?, &name)?;
        }
    }
    Ok(true)
}

/// Has `engine` do what is queued on it, with its dialogs brought to the front.
///
/// # Errors
///
/// When the engine fails.
pub(crate) fn in_front(engine: CopyEngine) -> Result<Outcome, CallError> {
    raised(engine, |_| false)
}

/// [`in_front`], with what [`raise_new_dialogs`] says of `asks_midway`.
///
/// # Errors
///
/// When the engine fails.
fn raised(engine: CopyEngine, asks_midway: impl Fn(Hwnd) -> bool + Send + 'static) -> Result<Outcome, CallError> {
    let done = Arc::new((Mutex::new(false), Condvar::new()));
    let raiser = raise_new_dialogs(engine.owner(), asks_midway, done.clone());
    // The raiser is stopped on every way out, a panic of the engine's included.
    let raising = Raising(done);
    let performed = engine.perform();
    drop(raising);
    // It only brings the dialogs to the front: if it panicked, the operation's own result still stands.
    let _ = raiser.join();
    performed
}

/// Whether Windows does `op` only once an administrator agrees, going by the folders that items go to and the first item
/// that leaves each folder. What is inside a folder that goes isn't looked at.
fn needs_administrator(op: &FileOp) -> bool {
    const ADD_FILE: u32 = 0x2;
    const ADD_SUBDIRECTORY: u32 = 0x4;
    const DELETE: u32 = 0x0001_0000;
    // To open a folder, and a link itself.
    const BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let is_refused = |path: &Path, right: u32| {
        let mut opening = std::fs::OpenOptions::new();
        opening.access_mode(right);
        opening.custom_flags(BACKUP_SEMANTICS | OPEN_REPARSE_POINT);
        let opened = opening.open(path);
        opened.is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied)
    };
    let paths = |items: &[Back]| items.iter().map(|item| item.path.clone()).collect();
    let folders = |items: &[Back]| items.iter().map(|item| item.folder.clone()).collect();
    let (leaving, to): (Vec<PathBuf>, HashSet<PathBuf>) = match op {
        FileOp::Copy { dest, .. } => (Vec::new(), HashSet::from([dest.clone()])),
        FileOp::Move { sources, dest } => (sources.clone(), HashSet::from([dest.clone()])),
        FileOp::Delete { paths, .. } | FileOp::Purge { paths } => (paths.clone(), HashSet::new()),
        FileOp::Rename { path, .. } => (vec![path.clone()], HashSet::new()),
        FileOp::CopyInto { items } | FileOp::Sync { items } => (Vec::new(), folders(items)),
        FileOp::MoveBack { items } | FileOp::Restore { items, .. } => (paths(items), folders(items)),
    };
    let mut left = HashSet::new();
    let mut first = leaving.iter().filter(|path| left.insert(path.parent()));
    first.any(|path| is_refused(path, DELETE)) || to.iter().any(|to| is_refused(to, ADD_FILE | ADD_SUBDIRECTORY))
}

/// Has the marks of the files of a batch go along to a drive without streams.
struct Follower(Arc<Mutex<Going>>);

impl Follower {
    fn going(&self) -> std::sync::MutexGuard<'_, Going> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Follow for Follower {
    fn goes(&mut self, from: &Path, to: &Path) {
        self.going().goes(from, to);
    }
    fn went(&mut self, from: &Path, to: &Path) {
        self.going().went(from, to);
    }
}

/// Has the marks of the files that `engine` is to copy or move go along where their drive keeps no streams, and nobody asked
/// about them there. `asked` has the items, `moves` says that they are moved, and `may_ask` that Windows has to ask about
/// something else.
///
/// # Errors
///
/// When the engine refuses the flags.
fn follow(engine: &CopyEngine, asked: &Asked, moves: bool, may_ask: bool) -> Result<Option<Arc<Mutex<Going>>>, Error> {
    if !asked.leaves_streams() {
        return Ok(None);
    }
    let going = Arc::new(Mutex::new(Going::default()));
    engine.followed_by(Box::new(Follower(going.clone())));
    let items: Vec<&PathBuf> = asked.places.iter().map(|(from, _)| from).collect();
    if !may_ask && !asked.meets_one() && only_marks_stay(&items, moves) {
        // Every question is answered yes then, so a name that is taken by now is left alone.
        let unasked = Flags::NO_CONFIRMATION | Flags::RENAME_ON_COLLISION;
        engine.set_flags(Flags::ALLOW_UNDO | Flags::NO_CONFIRM_MKDIR | unasked)?;
    }
    Ok(Some(going))
}

/// Does one file operation with the shell's own copy engine, its progress and its questions, on a thread in a
/// single-threaded apartment (`in_sta`). Gives what became of the items asked for, which their marks go by, and
/// [`Asked::one_by_one`] of it. Those whose marks couldn't go along to a drive without streams are named there.
///
/// # Errors
///
/// When an item can't be found, a folder can't be made, or the copy engine fails or refuses an item. Declining a
/// question isn't an error: the result says it wasn't completed.
fn perform(owner: isize, op: FileOp) -> Result<(Performed, Option<Vec<Done>>), Error> {
    // Either way, what's left of an item in the Recycle Bin is its `$I` record, which goes too.
    let restoring = matches!(op, FileOp::Restore { .. });
    let purging = matches!(op, FileOp::Purge { .. });
    let recycling = matches!(
        op,
        FileOp::Delete {
            how: Deleting::ToRecycleBin | Deleting::ToRecycleBinAlone,
            ..
        }
    );
    let engine = CopyEngine::new((owner != 0).then_some(Hwnd::from_raw(owner)))?;
    let moves = matches!(op, FileOp::Move { .. } | FileOp::MoveBack { .. });
    let copies = matches!(op, FileOp::Copy { .. } | FileOp::CopyInto { .. } | FileOp::Sync { .. });
    let needs_consent = needs_administrator(&op);
    // How an administrator's consent goes without Windows' own window hasn't been tried, so what needs it keeps that.
    let operation = Operation::of(&op).filter(|_| !needs_consent);
    let mut asked = Asked::default();
    if !queue(&engine, op, &mut asked)? {
        let nothing = Performed {
            completed: true,
            cancelled: false,
            items: Vec::new(),
            uncarried: Vec::new(),
        };
        return Ok((nothing, None));
    }
    let going = if copies || moves {
        follow(&engine, &asked, moves, needs_consent)?
    } else {
        None
    };
    // Where a name is taken, Windows' own window asks about all of them at once. Without it, Windows would ask about one
    // after the other, and about folders that it otherwise makes one.
    let told = operation
        .and_then(progress::begin)
        .filter(|told| !asked.meets_one() && engine.watched_by(told.watch()).is_ok());
    let asks = told.as_ref().map(Told::asks);
    let outcome = raised(engine, move |window| asks.as_ref().is_some_and(|asks| asks(window)));
    drop(told);
    // Also of what went before the engine failed.
    let uncarried = going.map_or_else(Vec::new, |going| {
        std::mem::take(&mut *going.lock().unwrap_or_else(PoisonError::into_inner)).finish()
    });
    let outcome = outcome?;
    let mut one_by_one = asked.one_by_one(&outcome.done);
    if restoring {
        // The Recycle Bin only knows the folder that they came in.
        for done in one_by_one.iter_mut().flatten() {
            if let Some(asked_for) = asked.asked_for(&done.from) {
                done.from.clone_from(asked_for);
            }
        }
    }
    let items = asked.reported(outcome.done);
    if restoring || purging {
        let exists = |path: &Path| std::fs::symlink_metadata(path).is_ok();
        for record in records_to_forget(&items, &exists) {
            forget_recycled(record);
        }
    }
    if restoring || purging || recycling {
        recycle_bin::update_icon();
    }
    let performed = Performed {
        completed: outcome.completed,
        cancelled: outcome.cancelled,
        items,
        uncarried,
    };
    Ok((performed, one_by_one))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_that_windows_would_misread_is_told() {
        for (path, name) in [
            (r"C:\a\foo ", "foo "),
            (r"C:\a.\foo.", "foo."),
            // Of a folder inside a path Windows takes off a single dot, but no space and no three dots.
            (r"C:\etc.\more...\foo \b", "etc."),
        ] {
            assert!(is_misread(Path::new(path)), "{path}");
            assert_eq!(loose_name(Path::new(path)), name);
        }
    }

    /// Windows' own window asks about all the names that are taken at once, and makes one of two folders without asking.
    #[test]
    fn what_goes_where_something_is_already_is_left_to_windows_own_window() {
        let scratch = crate::testing::Scratch::new("meets");
        let at = |name: &str| scratch.path().join(name);
        for folder in ["from\\album", "other", "to\\Album"] {
            std::fs::create_dir_all(at(folder)).unwrap();
        }
        for file in ["from\\a.txt", "from\\b.txt", "other\\a.txt", "to\\B.TXT"] {
            std::fs::write(at(file), "glint").unwrap();
        }
        let copy = |from: &[&str], to: &str| FileOp::Copy {
            sources: from.iter().map(|name| at(name)).collect(),
            dest: at(to),
        };
        let back = |from: &str, name: &str| Back {
            path: at(from),
            folder: at("to"),
            name: name.into(),
        };
        let cases = vec![
            (copy(&["from\\a.txt"], "to"), false),
            (copy(&["from\\a.txt", "from\\b.txt"], "to"), true),
            (copy(&["from\\album"], "to"), true),
            // Two that would have one name there.
            (copy(&["from\\a.txt", "other\\a.txt"], "to"), true),
            // Copies beside the originals get names of their own.
            (copy(&["from\\a.txt", "from\\b.txt"], "from"), false),
            (
                FileOp::Move {
                    sources: vec![at("from\\b.txt")],
                    dest: at("to"),
                },
                true,
            ),
            (
                FileOp::CopyInto {
                    items: vec![back("from\\a.txt", "new.txt")],
                },
                false,
            ),
            (
                FileOp::CopyInto {
                    items: vec![back("from\\a.txt", "b.txt")],
                },
                true,
            ),
            (
                FileOp::MoveBack {
                    items: vec![back("from\\a.txt", "a.txt")],
                },
                false,
            ),
            (
                FileOp::MoveBack {
                    items: vec![back("from\\album", "album")],
                },
                true,
            ),
        ];
        let answers = in_sta(move || {
            let meets = |(op, meets): (FileOp, bool)| {
                let said = format!("{op:?}");
                let engine = CopyEngine::new(None).unwrap();
                let mut asked = Asked::default();
                assert!(queue(&engine, op, &mut asked).unwrap());
                (said, asked.meets_one(), meets)
            };
            cases.into_iter().map(meets).collect::<Vec<_>>()
        });
        for (op, said, meets) in answers.unwrap() {
            assert_eq!(said, meets, "{op}");
        }
    }

    /// Into a folder that Windows protects, and out of one.
    #[test]
    fn what_an_administrator_has_to_agree_to_is_left_to_windows_own_window() {
        use crate::testing::icacls;
        let scratch = crate::testing::Scratch::new("agrees");
        let at = |name: &str| scratch.path().join(name);
        for folder in ["open", "closed"] {
            std::fs::create_dir_all(at(folder)).unwrap();
            std::fs::write(at(folder).join("a.txt"), "glint").unwrap();
        }
        let (free, kept) = (at("open\\a.txt"), at("closed\\a.txt"));
        let copy = |from: &Path, to: &str| FileOp::Copy {
            sources: vec![from.to_path_buf()],
            dest: at(to),
        };
        let moves = |from: &Path, to: &str| FileOp::Move {
            sources: vec![from.to_path_buf()],
            dest: at(to),
        };
        let delete = |path: &Path| FileOp::Purge {
            paths: vec![path.to_path_buf()],
        };
        let all = || {
            [
                copy(&free, "closed"),
                copy(&kept, "open"),
                moves(&free, "closed"),
                moves(&kept, "open"),
                delete(&kept),
                delete(&free),
            ]
        };
        assert_eq!(all().map(|op| needs_administrator(&op)), [false; 6]);
        icacls(&at("closed"), &["/deny", "*S-1-1-0:(WD,AD,DC)"]);
        icacls(&kept, &["/deny", "*S-1-1-0:(DE)"]);
        let needs = all().map(|op| needs_administrator(&op));
        icacls(&kept, &["/remove:d", "*S-1-1-0"]);
        icacls(&at("closed"), &["/remove:d", "*S-1-1-0"]);
        assert_eq!(needs, [true, false, true, true, true, false]);
        assert!(
            !needs_administrator(&copy(&free, "gone")),
            "a folder that isn't there yet"
        );
    }

    /// Of the folders before it, only one that has a folder of the name in it brings that one: when it stays, the folder in
    /// this one goes whole.
    #[test]
    fn a_folder_goes_into_one_that_an_earlier_folder_brings() {
        let scratch = crate::testing::Scratch::new("brought");
        let at = |name: &str| scratch.path().join(name);
        for folder in ["a\\sub", "b\\sub\\Über", "c\\sub\\über", "to"] {
            std::fs::create_dir_all(at(folder)).unwrap();
        }
        let mut asked = Asked::default();
        for from in ["a", "b", "c"] {
            asked.note_merging(at(from).join("sub"), at("to\\sub"), Transfer::Move);
        }
        let expected = [
            ("b\\sub", "sub", 1),
            ("c\\sub", "sub", 2),
            ("c\\sub\\über", "sub\\über", 1),
        ];
        let expected = expected.map(|(from, to, before)| (Asked::pair(&at(from), &at("to").join(to)), before));
        assert_eq!(asked.merging, HashMap::from(expected));
        // Each by its own name on the disk, as Windows tells of it.
        let deep = path_key(&into_text(at("to\\sub\\über")));
        assert_eq!(asked.going[&deep], [at("b\\sub\\Über"), at("c\\sub\\über")]);
    }

    /// The engine's report that an item went to `D:\copies`.
    fn copied(from: &str) -> copy_engine::Done {
        copy_engine::Done {
            from: PathBuf::from(from),
            to: Some(PathBuf::from(r"D:\copies\item")),
        }
    }

    /// A folder moved to another drive keeps its own marks even when `carry` named the pair for another reason. The
    /// source folder is gone, so what `own` holds is the only copy.
    #[test]
    fn a_moved_folders_own_marks_are_given_even_when_carry_named_the_pair() {
        let (from, to) = (r"C:\a", r"D:\a");
        let marks = Marks {
            label: Some("Red".into()),
            ..Marks::default()
        };
        let mut uncarried = vec![Uncarried {
            source: from.to_string(),
            destination: to.to_string(),
            why: crate::marks::carry::NotCarried::Unread {
                kind: std::io::ErrorKind::PermissionDenied,
                message: "no".into(),
            },
        }];
        let asked = std::cell::RefCell::new(Vec::new());
        let taken = |_: &str| Marks::default();
        let given = |path: &str, _: &Marks| {
            asked.borrow_mut().push(path.to_string());
            Vec::new()
        };
        give_own(
            &[(from.to_string(), marks)],
            &[(from.to_string(), to.to_string())],
            &mut uncarried,
            &taken,
            &given,
        );
        assert_eq!(
            *asked.borrow(),
            [to.to_string()],
            "the folder's only copy of its marks is written"
        );
        assert_eq!(uncarried.len(), 1, "the pair is named once");
    }

    /// A refusal `given` gives back for a destination `carry` already named is left out of `uncarried`. One for
    /// another destination is added.
    #[test]
    fn a_give_refusal_is_named_once() {
        let refusal = |path: &str| Uncarried {
            source: path.to_string(),
            destination: path.to_string(),
            why: crate::marks::carry::NotCarried::Refused(glint_model::marks::NotMarked::Drive),
        };
        let marks = Marks {
            label: Some("Red".into()),
            ..Marks::default()
        };
        let taken = |_: &str| Marks::default();
        let given = |path: &str, _: &Marks| vec![refusal(path)];
        let mut uncarried = vec![refusal(r"D:\a")];
        give_own(
            &[(r"C:\a".to_string(), marks.clone())],
            &[(r"C:\a".to_string(), r"D:\a".to_string())],
            &mut uncarried,
            &taken,
            &given,
        );
        assert_eq!(uncarried.len(), 1, "the destination is named once");
        let mut uncarried = Vec::new();
        give_own(
            &[(r"C:\b".to_string(), marks)],
            &[(r"C:\b".to_string(), r"D:\b".to_string())],
            &mut uncarried,
            &taken,
            &given,
        );
        assert_eq!(uncarried.len(), 1, "a new refusal is named");
        assert_eq!(uncarried[0].destination, r"D:\b");
    }

    #[test]
    fn reports_are_matched_by_the_shells_path_and_given_back_from_the_path_asked_for() {
        let mut asked = Asked::default();
        asked.note(
            Path::new(r"C:\PROGRA~1\Glint\"),
            Some(Path::new(r"C:\Program Files\Glint")),
        );
        asked.note(Path::new(r"c:\temp\notes.txt"), None);
        let reported = asked.reported(vec![
            copied(r"C:\Program Files\Glint"),
            copied(r"C:\Program Files\Glint\Glint.exe"),
            copied(r"C:\Temp\Notes.txt"),
        ]);
        let from: Vec<&Path> = reported.iter().map(|done| done.from.as_path()).collect();
        assert_eq!(
            from,
            [Path::new(r"C:\PROGRA~1\Glint\"), Path::new(r"c:\temp\notes.txt")],
            "an item inside a folder asked for is left out"
        );
    }

    #[test]
    fn what_was_recycled_along_with_an_item_is_reported_too() {
        let mut asked = Asked::default();
        asked.note(Path::new(r"C:\page.htm"), None);
        let recycled = |from: &str| copy_engine::Done {
            from: PathBuf::from(from),
            to: Some(PathBuf::from(r"C:\$RECYCLE.BIN\S-1-5-21\$RABCDEF")),
        };
        let reported = asked.reported(vec![
            recycled(r"C:\page.htm"),
            recycled(r"C:\page_files"),
            copied(r"C:\page_files"),
        ]);
        let from: Vec<&Path> = reported.iter().map(|done| done.from.as_path()).collect();
        assert_eq!(from, [Path::new(r"C:\page.htm"), Path::new(r"C:\page_files")]);
    }

    #[test]
    fn what_is_still_in_the_recycle_bin_keeps_its_record() {
        let item = |name: &str, to: Option<&str>| Done {
            from: PathBuf::from(name),
            to: to.map(PathBuf::from),
        };
        let items = [
            item(r"C:\$Recycle.Bin\S-1\$Rback.txt", Some(r"C:\back.txt")),
            item(r"C:\$Recycle.Bin\S-1\$Rgone.txt", None),
            item(r"C:\$Recycle.Bin\S-1\$Rskipped.txt", None),
            // It went into the folder there, but for a file in it.
            item(r"C:\$Recycle.Bin\S-1\$Ralbum", Some(r"C:\album")),
        ];
        let exists = |path: &Path| path.ends_with("$Rskipped.txt") || path.ends_with("$Ralbum");
        let forgotten = records_to_forget(&items, &exists);
        let gone = [r"C:\$Recycle.Bin\S-1\$Rback.txt", r"C:\$Recycle.Bin\S-1\$Rgone.txt"];
        assert_eq!(forgotten, gone.map(Path::new));
    }

    #[test]
    fn windows_asks_before_a_delete_only_when_told_to_and_warns_of_what_it_cant_recycle() {
        assert_eq!(delete_flags(Deleting::ForGood, Confirmation::Ask), Flags::NONE);
        assert_eq!(
            delete_flags(Deleting::ForGood, Confirmation::Skip),
            Flags::NO_CONFIRMATION
        );
        let recycle = Flags::ALLOW_UNDO | Flags::RECYCLE_ON_DELETE;
        let alone = recycle | Flags::NO_CONNECTED_ELEMENTS;
        for (how, flags) in [(Deleting::ToRecycleBin, recycle), (Deleting::ToRecycleBinAlone, alone)] {
            assert_eq!(delete_flags(how, Confirmation::Ask), flags);
            assert_eq!(
                delete_flags(how, Confirmation::Skip),
                flags | Flags::NO_CONFIRMATION | Flags::WANT_NUKE_WARNING
            );
        }
    }

    #[test]
    fn an_item_asked_for_by_its_8_3_path_is_matched_by_its_long_one() {
        // Windows' setup names Program Files PROGRA~1 too, and the name stays where new files get no 8.3 names.
        let short = Path::new(r"C:\PROGRA~1");
        let asked = in_sta(move || {
            let mut asked = Asked::default();
            asked.item(short).map(|_| asked)
        })
        .expect("a thread in an apartment")
        .expect("an item for Program Files");
        let reported = asked.reported(vec![copied(r"C:\Program Files")]);
        assert_eq!(reported.len(), 1, "{reported:?}");
        assert_eq!(reported[0].from, short);
    }

    /// A panic in the operation still tells the dialog raiser to stop, so its thread ends.
    #[test]
    fn a_panicking_operation_still_stops_the_dialog_raiser() {
        let done = Arc::new((Mutex::new(false), Condvar::new()));
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _raising = Raising(Arc::clone(&done));
            panic!("on purpose");
        }));
        assert!(panicked.is_err());
        assert!(
            *done.0.lock().unwrap_or_else(PoisonError::into_inner),
            "the raiser is told to stop when the operation unwinds"
        );
    }
}
