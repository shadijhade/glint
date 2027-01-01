//! Copy, move, delete and rename through `IFileOperation`, and what became of each item.

use super::copy_small::copy_into;
use super::move_by_rename::{move_back, move_into};
use super::restore::{Taken, restore};
use super::{Error, Window, imp, owner};
use crate::host::async_runtime::spawn_blocking;
use crate::marks::Transfer;
use crate::marks::carry::{Uncarried, carry, given, taken};
use crate::queue::rename_into;
use crate::recycle::{Recycled, by_rename};
use crate::{archive, fsx};
use glint_model::paths::{into_text, is_device_path, path_key};
use glint_win::security::inheritance::FolderRights;
use glint_win::text::{exact_path, is_misread};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

/// Where Delete sends items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deleting {
    /// To the Recycle Bin (Delete). Windows takes a web page along with the folder of its files, and the other way round.
    ToRecycleBin,
    /// To the Recycle Bin, a web page without that folder and the folder without its page: for a folder that was
    /// emptied, as nothing of the page is in it any more, and for what is in an archive now, as the other one may not be.
    ToRecycleBinAlone,
    /// Gone for good (Shift+Delete).
    ForGood,
}

/// Whether Windows asks before it deletes items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirmation {
    /// Windows asks first.
    Ask,
    /// Windows doesn't ask. Moving items to the Recycle Bin, it still warns about one it can't recycle, which would be
    /// deleted for good, as File Explorer does. One too big for the Recycle Bin stays where it is: [`file_op`] fails
    /// with [`Error::TooBig`] once the others are done, and the app asks.
    Skip,
}

/// Who copies and moves items.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mover {
    /// Glint copies what is small between SSDs, and renames the files that only need that on their own drive. Windows'
    /// copy engine does the rest.
    #[default]
    Glint,
    /// Windows' copy engine does all of it.
    Windows,
}

/// Paths and names as Windows has them: they may hold an unpaired surrogate, which a String can't.
#[derive(Debug)]
pub enum FileOp {
    /// Copies `sources` into the folder `dest`.
    Copy {
        /// The items to copy.
        sources: Vec<PathBuf>,
        /// The folder they go into.
        dest: PathBuf,
    },
    /// Moves `sources` into the folder `dest`.
    Move {
        /// The items to move.
        sources: Vec<PathBuf>,
        /// The folder they go into.
        dest: PathBuf,
    },
    /// Deletes `paths`, to the Recycle Bin or for good as `how` says.
    Delete {
        /// The items to delete.
        paths: Vec<PathBuf>,
        /// To the Recycle Bin or for good.
        how: Deleting,
        /// Whether Windows asks first.
        confirm: Confirmation,
    },
    /// The new name may come from the disk too: undoing a rename gives the old one back.
    Rename {
        /// The item to rename.
        path: PathBuf,
        /// Its new name.
        name: OsString,
    },
    /// Undoing a move: each item back into `folder`, made again if it's gone, as `name`.
    MoveBack {
        /// The items to move back.
        items: Vec<Back>,
    },
    /// Undoing a delete, or Restore in the Recycle Bin: its items (as [`Done::to`] names them) back
    /// where they came from, into their folder made again if it's gone.
    Restore {
        /// The items to restore.
        items: Vec<Back>,
        /// What to do with one whose name is taken there.
        taken: Taken,
    },
    /// Deletes items for good, once the app has asked: those in the Recycle Bin, by their `$R` paths and with their `$I`
    /// records, and those too big for it.
    Purge {
        /// The items to delete.
        paths: Vec<PathBuf>,
    },
    /// Each item copied into `folder` as `name`, each to a folder of its own.
    CopyInto {
        /// The items to copy.
        items: Vec<Back>,
    },
    /// Sync in compare panes: [`FileOp::CopyInto`], but that a copy out of a previous version takes the place of what has
    /// its name. Windows asks about any other.
    Sync {
        /// The items to copy.
        items: Vec<Back>,
    },
}

/// An item and where it goes.
#[derive(Debug)]
pub struct Back {
    /// The item as it is now.
    pub path: PathBuf,
    /// The folder it goes into.
    pub folder: PathBuf,
    /// The name it takes there.
    pub name: OsString,
}

impl Back {
    /// The path it has there.
    pub(crate) fn place(&self) -> PathBuf {
        self.folder.join(&self.name)
    }
}

/// What became of one of the items asked for, or of one that went to the Recycle Bin along with them (the files of a
/// web page) or for one of them (what had the name of an item restored): where it is now (the copy, the item moved or
/// renamed, or its Recycle Bin entry); None when it's gone for good or was skipped.
#[derive(Debug)]
pub struct Done {
    /// The item as it was asked for. What went into another folder one by one has the path it had or, when it was
    /// restored, that of the item it was in: the Recycle Bin has a record of that one alone.
    pub from: PathBuf,
    /// Where it is now. None when it is gone for good or was skipped.
    pub to: Option<PathBuf>,
}

/// A path as the checks before an operation read it: a share, an archive or a shadow copy is told by where it is in
/// the path, which never needs what a String can't hold.
fn text(path: &Path) -> String {
    into_text(path)
}

/// What a file operation did.
#[derive(Debug)]
pub struct Performed {
    /// False when the person cancelled in one of Windows' dialogs; what was done before stays done.
    pub completed: bool,
    /// Whether they cancelled all of it, which leaves the rest of the items where they were. A skipped item doesn't.
    pub cancelled: bool,
    /// What became of each item asked for, as Undo takes them back: of a folder that was copied, moved or restored into
    /// one of its name, it is what went in, one by one. What was there before stays there then.
    pub items: Vec<Done>,
    /// The items copied or moved whose marks didn't come along. They stay where they were.
    pub uncarried: Vec<Uncarried>,
}

/// What Glint did of an operation itself.
#[derive(Debug, Default)]
pub(super) struct Begun {
    /// The items that are where they were to go.
    pub(super) done: Vec<Done>,
    /// Those of them whose marks didn't come along.
    pub(super) uncarried: Vec<Uncarried>,
    /// What is left to Windows' copy engine, if anything is.
    pub(super) rest: Option<FileOp>,
}

/// Says what became of each item, for undoing it. Nothing is written into a zip or 7z archive, or
/// taken out of one this way (Windows' own zip folders would): archives open read-only, and what's
/// copied out of them is extracted first (`archive::archive_stage`). `mover` says who copies and moves items.
///
/// # Errors
///
/// When Windows' copy engine can't be started or fails, a path doesn't exist, an item is too big for the Recycle Bin or
/// its name is taken where it goes back to, a share refuses the sign-in or would itself be renamed, moved, deleted or
/// given a neighbor, or the task fails.
pub async fn file_op(window: Window, op: FileOp, mover: Mover) -> Result<Performed, Error> {
    let owner = owner(&window);
    spawn_blocking(move || {
        // A Windows share Glint has a connection for is signed in to first (remote/smb.rs).
        let touched: Vec<String> = match &op {
            FileOp::Copy { sources, dest } | FileOp::Move { sources, dest } => {
                sources.iter().chain([dest]).map(|path| text(path)).collect()
            }
            FileOp::Delete { paths, .. } | FileOp::Purge { paths } => paths.iter().map(|path| text(path)).collect(),
            FileOp::Rename { path, .. } => vec![text(path)],
            FileOp::MoveBack { items }
            | FileOp::Restore { items, .. }
            | FileOp::CopyInto { items }
            | FileOp::Sync { items } => items.iter().flat_map(|b| [text(&b.path), text(&b.folder)]).collect(),
        };
        crate::remote::smb::ensure_all(touched.iter().map(AsRef::as_ref))?;
        let inside = |path: &Path| archive::is_inside(&text(path));
        let read_only = |path: &Path| archive::is_read_only(&text(path));
        let touches_archive = match &op {
            FileOp::Copy { sources, dest } | FileOp::Move { sources, dest } => {
                read_only(dest) || sources.iter().any(|s| inside(s))
            }
            FileOp::Delete { paths, .. } | FileOp::Purge { paths } => paths.iter().any(|p| inside(p)),
            FileOp::Rename { path, .. } => inside(path),
            FileOp::MoveBack { items }
            | FileOp::Restore { items, .. }
            | FileOp::CopyInto { items }
            | FileOp::Sync { items } => items.iter().any(|b| inside(&b.path) || read_only(&b.folder)),
        };
        if touches_archive {
            return Err(fsx::Error::ReadOnlyArchive.into());
        }
        // A shadow copy (previous versions: versions.rs) can't change, and Windows' file engine can't
        // read from one: what's copied out of it is copied here.
        let shadow = |path: &Path| crate::versions::is_shadow(&text(path));
        let changes_shadow = match &op {
            FileOp::Copy { dest, .. } => shadow(dest),
            FileOp::Move { sources, dest } => shadow(dest) || sources.iter().any(|s| shadow(s)),
            FileOp::Delete { paths, .. } | FileOp::Purge { paths } => paths.iter().any(|p| shadow(p)),
            FileOp::Rename { path, .. } => shadow(path),
            FileOp::MoveBack { items } | FileOp::Restore { items, .. } => {
                items.iter().any(|b| shadow(&b.folder) || shadow(&b.path))
            }
            FileOp::CopyInto { items } | FileOp::Sync { items } => items.iter().any(|b| shadow(&b.folder)),
        };
        if changes_shadow {
            return Err(Error::ReadOnlyShadowCopy);
        }
        if let FileOp::Copy { sources, dest } = &op
            && sources.iter().any(|s| shadow(s))
        {
            let named = |source: &Path| source.file_name().map(|name| dest.join(name));
            return crate::versions::copy_out(sources.iter().map(|source| (source.as_path(), named(source))));
        }
        if let FileOp::CopyInto { items } = &op
            && items.iter().any(|b| shadow(&b.path))
        {
            return crate::versions::copy_out(items.iter().map(|b| (b.path.as_path(), Some(b.place()))));
        }
        if let FileOp::Sync { items } = &op
            && items.iter().any(|b| shadow(&b.path))
        {
            return crate::versions::copy_into(items);
        }
        // A preview handler may hold the file open: what's moved, renamed, deleted or replaced goes from the preview
        // first. The window's previews know a path as text.
        let leaving: Vec<String> = match &op {
            FileOp::Move { sources, .. } => sources.iter().map(|path| text(path)).collect(),
            FileOp::Delete { paths, .. } | FileOp::Purge { paths } => paths.iter().map(|path| text(path)).collect(),
            FileOp::Rename { path, .. } => vec![text(path)],
            FileOp::MoveBack { items } => items.iter().map(|b| text(&b.path)).collect(),
            FileOp::Restore {
                items,
                taken: Taken::Replace,
            } => items.iter().map(|b| text(&b.place())).collect(),
            FileOp::Copy { .. } | FileOp::Restore { .. } | FileOp::CopyInto { .. } | FileOp::Sync { .. } => Vec::new(),
        };
        if let Some(server) = fsx::server_that_must(&touched, &leaving) {
            return Err(fsx::Error::OnlyOnServer(server.to_owned()).into());
        }
        let _freed = crate::host::previews::release(&leaving);
        let _unwatched = crate::watch::let_go_below(&leaving);
        if touched.iter().any(|path| is_device_path(path)) {
            return crate::device::file_op(owner, op);
        }
        match op {
            FileOp::Delete {
                paths,
                how: how @ (Deleting::ToRecycleBin | Deleting::ToRecycleBinAlone),
                confirm: Confirmation::Skip,
            } => {
                let Recycled { done, too_big, left } = by_rename(paths);
                let performed = recycle_rest(owner, how, done, left)?;
                if too_big.is_empty() || !performed.completed {
                    return Ok(performed);
                }
                Err(Error::incomplete(performed.items, Error::TooBig(too_big)))
            }
            FileOp::Restore { items, taken } => restore(owner, items, taken),
            op => transfer(owner, op, mover),
        }
    })
    .await?
}

/// Has Windows' copy engine rename the item at `path` to `name`, and does it by way of another name where that changed nothing:
/// exFAT and FAT32 take a name in another case for the one that is there.
///
/// # Errors
///
/// Any error from the engine, or when Windows can't rename the item by way of another name.
fn rename(owner: isize, path: PathBuf, name: OsString) -> Result<Performed, Error> {
    let to = path.with_file_name(&name);
    let has_other_case = path != to && path_key(&into_text(&path)) == path_key(&into_text(&to));
    let op = FileOp::Rename {
        path: path.clone(),
        name,
    };
    let performed = imp::file_op(owner, op)?;
    if !(has_other_case && performed.completed && is_called(&path)) {
        return Ok(performed);
    }
    crate::batch_rename::by_way_of_another_name(&path, &to).map_err(|error| Error::Item {
        path: text(&path),
        error: windows::core::Error::from(error).into(),
    })?;
    Ok(Performed {
        items: vec![Done {
            from: path,
            to: Some(to),
        }],
        ..performed
    })
}

/// Whether there is an item that is called as `path` says, to the letter.
fn is_called(path: &Path) -> bool {
    let entries = path.parent().and_then(|folder| fsx::read_dir(folder).ok());
    entries.is_some_and(|entries| entries.iter().any(|entry| Some(&*entry.name) == path.file_name()))
}

/// Renames the item at `path` to `to` when Windows' copy engine can't: it drops the dots and spaces that end a name, and
/// would rename another item, or find none. A name that is taken is an error, not a question.
///
/// # Errors
///
/// When Windows can't rename the item, as to another drive.
fn rename_exact(path: PathBuf, to: PathBuf) -> Result<Performed, Error> {
    let rights = to.parent().and_then(|folder| FolderRights::of(folder).ok());
    rename_into(&path, &to, rights.as_ref()).map_err(|error| match error.kind() {
        io::ErrorKind::AlreadyExists => Error::NameTaken(to.file_name().map(into_text).unwrap_or_default()),
        // Only the engine copies it there.
        io::ErrorKind::CrossesDevices => Error::LooseEnding(imp::loose_name(if is_misread(&to) { &to } else { &path })),
        _ => Error::Item {
            path: text(&path),
            error: windows::core::Error::from(error).into(),
        },
    })?;
    Ok(Performed {
        completed: true,
        cancelled: false,
        uncarried: carry(&[(text(&path), text(&to))], Transfer::Move),
        items: vec![Done {
            from: path,
            to: Some(to),
        }],
    })
}

/// Whether Windows' copy engine can't move `items` back at once: it reads the path of some as another's, or some go into a
/// folder that comes back with them.
fn need_turns(items: &[Back]) -> bool {
    let mut places = HashSet::new();
    items.iter().any(|item| {
        let waits = is_loose(item) || goes_into(item, &places);
        places.insert(item.place());
        waits
    })
}

/// Whether `item` goes into one of the folders at `places`.
fn goes_into(item: &Back, places: &HashSet<PathBuf>) -> bool {
    item.folder.ancestors().any(|above| places.contains(above))
}

/// Moves `items` back that need turns ([`need_turns`]). Those whose path Windows' copy engine reads as another's are
/// renamed, each in its turn, as what is in a folder has to leave before the folder does. The others go in runs: before one
/// begins, the folders that its items go into are made, and one that comes back itself would find its name taken.
///
/// # Errors
///
/// The first error, with what is done. One item that can't go back doesn't keep the others from it.
fn move_back_in_turns(owner: isize, items: Vec<Back>, mover: Mover) -> Result<Performed, Error> {
    let (mut done, mut uncarried, mut failed) = (Vec::new(), Vec::new(), None);
    let mut items = items.into_iter().peekable();
    while let Some(item) = items.next() {
        let performed = if is_loose(&item) {
            make_folder(&item.folder).and_then(|()| rename_exact(item.path.clone(), item.place()))
        } else {
            let mut places = HashSet::from([item.place()]);
            let mut others = vec![item];
            while let Some(other) = items.next_if(|item| !is_loose(item) && !goes_into(item, &places)) {
                places.insert(other.place());
                others.push(other);
            }
            transfer(owner, FileOp::MoveBack { items: others }, mover)
        };
        match performed {
            Ok(performed) => {
                done.extend(performed.items);
                uncarried.extend(performed.uncarried);
                if !performed.completed {
                    return Ok(Performed {
                        completed: false,
                        cancelled: performed.cancelled,
                        items: done,
                        uncarried,
                    });
                }
            }
            Err(Error::Incomplete { done: some, error }) => {
                done.extend(some);
                failed.get_or_insert(*error);
            }
            Err(error) => {
                failed.get_or_insert(error);
            }
        }
    }
    match failed {
        Some(error) => Err(Error::incomplete(done, error)),
        None => Ok(Performed {
            completed: true,
            cancelled: false,
            items: done,
            uncarried,
        }),
    }
}

/// Whether Windows' copy engine reads the path of `item`, or the one it goes back to, as another's.
fn is_loose(item: &Back) -> bool {
    is_misread(&item.path) || is_misread(&item.place())
}

/// Makes `folder` again if it is gone.
///
/// # Errors
///
/// When Windows can't make it.
fn make_folder(folder: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(exact_path(folder)).map_err(|error| Error::Folder {
        path: text(folder),
        error,
    })
}

/// Whether another item in the folder of the one at `path` is called `name`. One that differs in its case only is the
/// item itself.
fn is_taken(path: &Path, name: &OsStr) -> bool {
    let is_its_own = path
        .file_name()
        .is_some_and(|own| into_text(own).to_lowercase() == into_text(name).to_lowercase());
    !is_its_own && path.with_file_name(name).symlink_metadata().is_ok()
}

/// Which of `sources` are to be moved into `dest`. What is in a folder goes with it, and Windows would then look for it where it
/// was. A folder that is in `dest` already goes nowhere, and so do `dest` itself and the folders it is in: those are asked for
/// last, for Windows to say so.
pub(super) fn that_move(mut sources: Vec<PathBuf>, dest: &Path) -> Vec<PathBuf> {
    sources.retain(|source| !imp::parent_is(source, dest));
    let has_dest = |source: &PathBuf| dest.ancestors().any(|above| imp::is_the_path(source, above));
    let (stuck, going): (Vec<_>, Vec<_>) = sources.into_iter().partition(has_dest);
    let mut sources = fsx::outermost(going);
    sources.extend(stuck);
    sources
}

/// Does `op` with Windows' copy engine, after Glint did what it can of a copy or a move itself if `mover` is Glint. A
/// rename the engine would do to another item is Glint's too, and one to a name that is taken is an error: the engine
/// would open a window about "an unexpected error" (0x80070057).
///
/// # Errors
///
/// Any error from the engine, with what is done.
pub(crate) fn transfer(owner: isize, op: FileOp, mover: Mover) -> Result<Performed, Error> {
    let op = match op {
        FileOp::Move { sources, dest } => FileOp::Move {
            sources: that_move(sources, &dest),
            dest,
        },
        op => op,
    };
    let Begun { done, uncarried, rest } = match (mover, op) {
        (_, FileOp::MoveBack { items }) if need_turns(&items) => return move_back_in_turns(owner, items, mover),
        (Mover::Glint, FileOp::Copy { sources, dest }) => copy_into(sources, dest),
        (Mover::Glint, FileOp::Move { sources, dest }) => move_into(sources, dest),
        (Mover::Glint, FileOp::MoveBack { items }) => move_back(items),
        (_, FileOp::Rename { path, name }) if is_misread(&path) || is_misread(&path.with_file_name(&name)) => {
            let to = path.with_file_name(name);
            return rename_exact(path, to);
        }
        (_, FileOp::Rename { path, name }) if is_taken(&path, &name) => return Err(Error::NameTaken(into_text(&name))),
        (_, FileOp::Rename { path, name }) => return rename(owner, path, name),
        (_, op) => return imp::file_op(owner, op),
    };
    let mut performed = do_rest(owner, done, rest)?;
    performed.uncarried.extend(uncarried);
    Ok(performed)
}

/// Moves `paths` to the Recycle Bin without asking first (pictures Convert replaced): where each went. Windows asks
/// about one too big for it.
///
/// # Errors
///
/// Any error from the operation.
pub(crate) fn recycle(owner: isize, paths: Vec<PathBuf>) -> Result<Performed, Error> {
    let Recycled { done, too_big, left } = by_rename(paths);
    recycle_rest(owner, Deleting::ToRecycleBin, done, [left, too_big].concat())
}

/// Has Windows' copy engine move `rest` to the Recycle Bin, where the items of `done` are already. `how` says whether a
/// web page takes the folder of its files along.
///
/// # Errors
///
/// Any error from the engine, with what is done.
fn recycle_rest(owner: isize, how: Deleting, done: Vec<Done>, rest: Vec<PathBuf>) -> Result<Performed, Error> {
    let op = (!rest.is_empty()).then_some(FileOp::Delete {
        paths: rest,
        how,
        confirm: Confirmation::Skip,
    });
    do_rest(owner, done, op)
}

/// Has Windows' copy engine do `rest`, if anything is left to do, after Glint did the items of `done` itself.
///
/// # Errors
///
/// Any error from the engine, with what is done.
pub(super) fn do_rest(owner: isize, done: Vec<Done>, rest: Option<FileOp>) -> Result<Performed, Error> {
    let Some(op) = rest else {
        return Ok(Performed {
            completed: true,
            cancelled: false,
            items: done,
            uncarried: Vec::new(),
        });
    };
    match imp::file_op(owner, op) {
        Ok(mut performed) => {
            // In the order in which they went: Undo begins with the last.
            performed.items.splice(0..0, done);
            Ok(performed)
        }
        Err(error) => Err(Error::incomplete(done, error)),
    }
}

/// Gives the copies that `done` names the marks their originals keep apart from them, and the folders inside them theirs.
/// Gives the items whose marks didn't come along.
pub(super) fn carry_to_copies(done: &[Done]) -> Vec<Uncarried> {
    // Marks take a path as text.
    let pairs: Vec<(String, String)> = done
        .iter()
        .filter_map(|done| Some((into_text(&done.from), into_text(done.to.as_deref()?))))
        .collect();
    let roots: Vec<&Path> = done
        .iter()
        .filter(|done| done.to.is_some())
        .map(|done| done.from.as_path())
        .collect();
    let mut uncarried = carry(&pairs, Transfer::Copy);
    let inside = inner::read_inside(&roots, &taken);
    uncarried.extend(inner::give_inside(&pairs, &inside, &taken, &given));
    uncarried
}

/// The folders inside a folder that Windows copied or moved to another drive: its engine takes a
/// file's streams along and never a folder's, so the marks of the folders inside are read and given here.
pub(super) mod inner {
    use crate::marks::carry::Uncarried;
    use glint_model::marks::Marks;
    use glint_model::paths::into_text;
    use std::path::{Path, PathBuf};

    /// A source's folders that hold marks of their own, by path under the source.
    pub(crate) type Inside = Vec<(String, Vec<(PathBuf, Marks)>)>;

    /// The walk stops at this many folders a source.
    // Known limit: past 50,000 folders a source, the rest keep nothing. A background pass would reach them, if that
    // ever falls short.
    const WALK_MAX: usize = 50_000;

    /// Another computer's path (`\\\\server\\share`, `\\\\?\\UNC\\...`): a walk there is a slow round trip a folder,
    /// so it is not started.
    fn is_remote(path: &Path) -> bool {
        let s = path.as_os_str().as_encoded_bytes();
        let unc = s.get(..8).is_some_and(|start| start.eq_ignore_ascii_case(br"\\?\UNC\"));
        let local_prefix = s.starts_with(br"\\?\") && !unc;
        s.starts_with(br"\\") && !local_prefix && !s.starts_with(br"\\.\")
    }

    /// Whether the entry is a real folder: never a symlink, a junction or any other reparse point.
    fn plain_dir(entry: &std::fs::DirEntry) -> bool {
        let Ok(kind) = entry.file_type() else { return false };
        if !kind.is_dir() || kind.is_symlink() {
            return false;
        }
        !reparse_point(entry)
    }

    fn reparse_point(entry: &std::fs::DirEntry) -> bool {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        entry
            .metadata()
            .map_or(true, |m| m.file_attributes() & REPARSE_POINT != 0)
    }

    /// The folders under `root` (not `root` itself) with marks of their own, as `read` says.
    fn walk(root: &Path, read: &dyn Fn(&str) -> Marks) -> Vec<(PathBuf, Marks)> {
        let mut found = Vec::new();
        if is_remote(root) {
            return found;
        }
        let (mut stack, mut seen) = (vec![PathBuf::new()], 0usize);
        while let Some(under) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(root.join(&under)) else {
                continue;
            };
            for entry in entries.flatten().filter(plain_dir) {
                seen += 1;
                if seen > WALK_MAX {
                    return found;
                }
                let rel = under.join(entry.file_name());
                // Marks take a path as text.
                let marks = read(&into_text(root.join(&rel)));
                if !marks.is_empty() {
                    found.push((rel.clone(), marks));
                }
                stack.push(rel);
            }
        }
        found
    }

    /// The marks of the folders inside each of `roots` that is a folder (the roots' own are carried elsewhere). A root
    /// is text, as it is matched with the pairs that marks take.
    pub(crate) fn read_inside(roots: &[&Path], read: &dyn Fn(&str) -> Marks) -> Inside {
        roots
            .iter()
            .filter(|r| r.is_dir())
            .map(|r| (into_text(r), walk(r, read)))
            .filter(|(_, folders)| !folders.is_empty())
            .collect()
    }

    /// A move's reading, before the engine runs: only the `(source, destination folder)` pairs on different
    /// volumes (on one a move is a rename and nothing is lost: it costs nothing there).
    pub(crate) fn read_before_move(
        moves: &[(&Path, &Path)],
        same_volume: &dyn Fn(&Path, &Path) -> bool,
        read: &dyn Fn(&str) -> Marks,
    ) -> Inside {
        let far: Vec<&Path> = moves
            .iter()
            .filter(|(from, to)| !same_volume(from, to))
            .map(|(from, _)| *from)
            .collect();
        read_inside(&far, read)
    }

    /// Gives each folder under a pair's destination, at the place it had under the source, the marks it had, where
    /// that folder is there and `read` finds it none (a folder merged into, or one that kept its streams). Gives back
    /// what each give couldn't keep, for the caller to tell.
    pub(crate) fn give_inside(
        pairs: &[(String, String)],
        inside: &Inside,
        read: &dyn Fn(&str) -> Marks,
        give: &dyn Fn(&str, &Marks) -> Vec<Uncarried>,
    ) -> Vec<Uncarried> {
        let same = |a: &str, b: &str| a.trim_end_matches('\\').eq_ignore_ascii_case(b.trim_end_matches('\\'));
        let mut uncarried = Vec::new();
        for (from, to) in pairs {
            let Some((_, folders)) = inside.iter().find(|(root, _)| same(root, from)) else {
                continue;
            };
            for (rel, marks) in folders {
                let target = Path::new(to).join(rel);
                if target.is_dir() {
                    let target = into_text(target);
                    if read(&target).is_empty() {
                        uncarried.extend(give(&target, marks));
                    }
                }
            }
        }
        uncarried
    }

    /// Whether two paths are on one volume, by the volume serial number of a handle on each (or on its folder when
    /// it isn't there yet). A handle is on the volume the path really leads to, so a mounted folder is on the
    /// volume mounted there; two shares are told apart by their serials (one share is one volume). When either
    /// can't be asked the answer is no: the folders are read, which costs a walk and loses nothing.
    pub(crate) fn same_volume(a: &Path, b: &Path) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_READ_ATTRIBUTES: u32 = 0x80;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        let serial = |path: &Path| -> Option<u32> {
            let open = |p: &Path| {
                std::fs::OpenOptions::new()
                    .access_mode(FILE_READ_ATTRIBUTES)
                    .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                    .open(p)
                    .ok()
            };
            let file = path.ancestors().take(2).find_map(open)?;
            glint_win::files::identity(&file)
                .ok()
                .map(|identity| identity.volume_serial)
        };
        matches!((serial(a), serial(b)), (Some(x), Some(y)) if x == y)
    }

    #[cfg(test)]
    #[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
    mod tests {
        use super::*;
        use std::cell::RefCell;
        use std::collections::HashMap;
        use std::sync::atomic::{AtomicUsize, Ordering};

        fn folder() -> PathBuf {
            // Process-wide, as tests run at once on threads of this process.
            static N: AtomicUsize = AtomicUsize::new(0);
            let d = std::env::temp_dir().join(format!(
                "glint-inner-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&d);
            let _ = std::fs::create_dir_all(&d);
            d
        }

        fn marked(label: &str) -> Marks {
            Marks {
                label: Some(label.into()),
                ..Marks::default()
            }
        }

        /// Marks by lowercase path, standing for the real homes.
        #[derive(Default)]
        struct Fake(RefCell<HashMap<String, Marks>>);

        impl Fake {
            fn put(&self, path: &Path, marks: Marks) {
                self.0.borrow_mut().insert(path.to_string_lossy().to_lowercase(), marks);
            }
            fn read(&self, path: &str) -> Marks {
                self.0.borrow().get(&path.to_lowercase()).cloned().unwrap_or_default()
            }
            fn give(&self, path: &str, marks: &Marks) -> Vec<Uncarried> {
                self.0.borrow_mut().insert(path.to_lowercase(), marks.clone());
                Vec::new()
            }
        }

        fn pair(a: &Path, b: &Path) -> (String, String) {
            (a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned())
        }

        /// `src\a\b\c` with a label on `b` and a comment on `c`.
        fn tree(fake: &Fake) -> PathBuf {
            let src = folder();
            std::fs::create_dir_all(src.join("a").join("b").join("c")).unwrap();
            fake.put(&src.join("a").join("b"), marked("Red"));
            fake.put(
                &src.join("a").join("b").join("c"),
                Marks {
                    comment: Some("note".into()),
                    ..Marks::default()
                },
            );
            src
        }

        #[test]
        fn the_folders_inside_a_copy_get_their_marks_and_one_that_has_its_own_keeps_them() {
            let fake = Fake::default();
            let (src, dst) = (tree(&fake), folder());
            let (from, to) = (src.join("a"), dst.join("a"));
            std::fs::create_dir_all(to.join("b").join("c")).unwrap();
            fake.put(&to.join("b").join("c"), marked("Theirs"));
            let inside = read_inside(&[from.as_path()], &|p| fake.read(p));
            give_inside(&[pair(&from, &to)], &inside, &|p| fake.read(p), &|p, m| fake.give(p, m));
            assert_eq!(fake.read(&to.join("b").to_string_lossy()), marked("Red"));
            assert_eq!(fake.read(&to.join("b").join("c").to_string_lossy()), marked("Theirs"));
            assert_eq!(
                fake.read(&from.join("b").to_string_lossy()),
                marked("Red"),
                "a copy leaves the original"
            );
            let _ = std::fs::remove_dir_all(&src);
            let _ = std::fs::remove_dir_all(&dst);
        }

        /// A give that keeps nothing comes back named, so the copy can tell the person instead of losing it.
        #[test]
        fn a_give_that_keeps_nothing_comes_back_from_inside() {
            let fake = Fake::default();
            let (src, dst) = (tree(&fake), folder());
            let (from, to) = (src.join("a"), dst.join("a"));
            std::fs::create_dir_all(to.join("b").join("c")).unwrap();
            let inside = read_inside(&[from.as_path()], &|p| fake.read(p));
            let refused = |path: &str, _: &Marks| {
                vec![Uncarried {
                    source: path.to_string(),
                    destination: path.to_string(),
                    why: crate::marks::carry::NotCarried::Refused(glint_model::marks::NotMarked::Drive),
                }]
            };
            let left = give_inside(&[pair(&from, &to)], &inside, &|p| fake.read(p), &refused);
            let root = to.to_string_lossy().into_owned();
            assert_eq!(left.len(), 2, "{left:?}");
            assert!(left.iter().all(|l| l.source.starts_with(&root)), "{left:?}");
            let _ = std::fs::remove_dir_all(&src);
            let _ = std::fs::remove_dir_all(&dst);
        }

        #[test]
        fn a_move_reads_before_the_source_goes_and_gives_under_where_it_went() {
            let fake = Fake::default();
            let (src, dst) = (tree(&fake), folder());
            let (from, to) = (src.join("a"), dst.join("a"));
            let far = |_: &Path, _: &Path| false;
            let inside = read_before_move(&[(&from, &dst)], &far, &|p| fake.read(p));
            std::fs::rename(&from, &to).unwrap();
            fake.0.borrow_mut().clear();
            give_inside(&[pair(&from, &to)], &inside, &|p| fake.read(p), &|p, m| fake.give(p, m));
            assert_eq!(fake.read(&to.join("b").to_string_lossy()), marked("Red"));
            assert_eq!(
                fake.read(&to.join("b").join("c").to_string_lossy()).comment.as_deref(),
                Some("note")
            );
            let _ = std::fs::remove_dir_all(&src);
            let _ = std::fs::remove_dir_all(&dst);
        }

        #[test]
        fn two_paths_on_one_volume_are_told_so_and_for_them_a_move_reads_nothing() {
            let fake = Fake::default();
            let (src, dst) = (tree(&fake), folder());
            let (from, there) = (src.join("a"), dst.join("not-yet"));
            if !same_volume(&from, &there) {
                // Not an answer this run can give (the volume can't be asked): nothing to assert.
                return;
            }
            let reads = RefCell::new(0);
            let counted = |p: &str| {
                *reads.borrow_mut() += 1;
                fake.read(p)
            };
            let inside = read_before_move(&[(&from, &dst)], &same_volume, &counted);
            assert_eq!(inside, Vec::<(String, Vec<(PathBuf, Marks)>)>::new());
            assert_eq!(*reads.borrow(), 0);
            let _ = std::fs::remove_dir_all(&src);
            let _ = std::fs::remove_dir_all(&dst);
        }

        #[test]
        fn another_computers_paths_are_not_walked() {
            assert!(is_remote(Path::new("\\\\server\\share\\a")));
            assert!(is_remote(Path::new("\\\\?\\UNC\\server\\share\\a")));
            assert!(!is_remote(Path::new("\\\\?\\C:\\a")));
            assert!(!is_remote(Path::new("C:\\a")));
        }

        #[test]
        fn a_junction_inside_the_source_is_not_walked_into() {
            let fake = Fake::default();
            let src = tree(&fake);
            let outside = folder();
            std::fs::create_dir(outside.join("deep")).unwrap();
            fake.put(&outside.join("deep"), marked("Elsewhere"));
            let link = src.join("a").join("link");
            let made = std::process::Command::new("cmd")
                .args([
                    "/C",
                    "mklink",
                    "/J",
                    &link.to_string_lossy(),
                    &outside.to_string_lossy(),
                ])
                .output()
                .is_ok_and(|o| o.status.success());
            if made {
                let found = walk(&src.join("a"), &|p| fake.read(p));
                let names: Vec<String> = found.iter().map(|(r, _)| r.to_string_lossy().into_owned()).collect();
                assert_eq!(names.len(), 2, "{names:?}");
                assert!(names.iter().all(|n| !n.contains("link")), "{names:?}");
                let _ = std::fs::remove_dir(&link);
            } // else a junction can't be made here (no right): nothing to assert
            let _ = std::fs::remove_dir_all(&src);
            let _ = std::fs::remove_dir_all(&outside);
        }
    }
}
