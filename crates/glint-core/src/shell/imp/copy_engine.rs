//! File operations done by Windows' copy engine, with its own progress and questions, and the marks carried to where
//! the items went.

use super::super::{Done, Error, FileOp, Performed, inner};
use super::in_sta;
use glint_win::shell::ShellItem;
use glint_win::shell::copy_engine::{CopyEngine, Flags};
use glint_win::window::{self, Hwnd};
use std::collections::HashSet;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

/// Visible top-level windows of this process.
fn visible_windows() -> HashSet<Hwnd> {
    let me = std::process::id();
    let mut found = HashSet::new();
    window::each_top_level(|window| {
        if window.process_id() == me && window.is_visible() {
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
fn raise_new_dialogs(done: Arc<(Mutex<bool>, Condvar)>) -> std::thread::JoinHandle<()> {
    let ours = visible_windows();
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
            let now = visible_windows();
            for window in now.difference(&shown) {
                window.bring_to_front();
            }
            // A dialog that closes and opens again (the next conflict) is raised again.
            shown = now.union(&ours).copied().collect();
            finished = lock.lock().unwrap_or_else(PoisonError::into_inner);
        }
    })
}

/// The shell item for `path`.
///
/// # Errors
///
/// `Error::Item` when Windows can't make an item of `path` (it isn't there, say).
fn item(path: &Path) -> Result<ShellItem, Error> {
    ShellItem::from_path(path).map_err(|e| Error::Item {
        path: path.display().to_string(),
        error: e.into(),
    })
}

/// A path's bytes without its trailing backslashes, to compare paths in memory.
fn trimmed(path: &Path) -> &[u8] {
    let mut bytes = path.as_os_str().as_encoded_bytes();
    while let Some(rest) = bytes.strip_suffix(b"\\") {
        bytes = rest;
    }
    bytes
}

/// Whether `path` is in `dir`, with the folder's name in any ASCII case.
fn parent_is(path: &Path, dir: &Path) -> bool {
    path.parent()
        .is_some_and(|parent| trimmed(parent).eq_ignore_ascii_case(trimmed(dir)))
}

/// Does the operation `op` with Windows' copy engine on a thread of its own, and carries the marks kept apart from the
/// files to where the items went.
///
/// # Errors
///
/// When an item can't be found, a folder can't be made, or the copy engine fails.
pub fn file_op(owner: isize, op: FileOp) -> Result<Performed, Error> {
    // Marks kept beside the files or on this PC, and not in them, go where the items went (marks::carry). An
    // item in the Recycle Bin keeps its line where it was, for when it comes back.
    let moved = match &op {
        FileOp::Copy { .. } | FileOp::CopyInto { .. } => Some(false),
        FileOp::Move { .. } | FileOp::Rename { .. } | FileOp::MoveBack { .. } => Some(true),
        FileOp::Delete { .. } | FileOp::Restore { .. } | FileOp::Purge { .. } => None,
    };
    // A folder's own marks are in its own streams, and a move to another drive leaves those behind (Windows
    // makes the folder anew there): read before it goes, given to it where it went.
    // Marks know a path as text.
    let text = |path: &Path| path.to_string_lossy().into_owned();
    let leaving: Vec<&Path> = match &op {
        FileOp::Move { sources, .. } => sources.iter().map(PathBuf::as_path).collect(),
        FileOp::MoveBack { items } => items.iter().map(|back| back.path.as_path()).collect(),
        _ => Vec::new(),
    };
    let own: Vec<(String, glint_model::marks::Marks)> = leaving
        .into_iter()
        .filter(|path| path.is_dir())
        .map(|path| {
            let path = text(path);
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
    let performed = in_sta(move || perform(owner, op))??;
    if let Some(moved) = moved {
        let pairs: Vec<(String, String)> = performed
            .items
            .iter()
            .filter_map(|done| Some((text(&done.from), text(done.to.as_deref()?))))
            .collect();
        crate::marks::carry::carry(&pairs, moved);
        for (from, marks) in &own {
            let to = pairs
                .iter()
                .find(|(source, _)| source.eq_ignore_ascii_case(from))
                .map(|(_, to)| to);
            // Only where it has none now: a folder that kept its streams, or one it was merged into, keeps its own.
            if let Some(to) = to.filter(|to| crate::marks::carry::taken(to).is_empty()) {
                crate::marks::carry::given(to, marks);
            }
        }
        // A copy: the folders inside the originals, still there, give theirs to the copies' folders.
        let inside = if moved {
            inside
        } else {
            let roots: Vec<&Path> = performed
                .items
                .iter()
                .filter(|done| done.to.is_some())
                .map(|done| done.from.as_path())
                .collect();
            inner::read_inside(&roots, &crate::marks::carry::taken)
        };
        inner::give_inside(
            &pairs,
            &inside,
            &crate::marks::carry::taken,
            &crate::marks::carry::given,
        );
    }
    Ok(performed)
}

/// A recycled item is `$R…` in the Recycle Bin's folder, with its original path and deletion time
/// in `$I…` next to it: once the `$R` file is back, that record goes too, as Restore does.
fn forget_recycled(recycled: &Path) {
    let in_bin = recycled
        .components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case("$recycle.bin"));
    if let Some(record) = crate::recycle::record_of(recycled).filter(|_| in_bin) {
        crate::fsx::tidy(std::fs::remove_file(record));
    }
}

/// Queues what `op` does on `engine`, and says whether there is anything to do (moving files into the
/// folder they're in is nothing).
///
/// # Errors
///
/// When an item can't be found, a folder can't be made, or the copy engine refuses an item.
fn queue(engine: &CopyEngine, op: FileOp) -> Result<bool, Error> {
    let restoring = matches!(op, FileOp::Restore { .. });
    match op {
        FileOp::MoveBack { items } | FileOp::Restore { items } => {
            engine.set_flags(Flags::ALLOW_UNDO | Flags::NO_CONFIRM_MKDIR)?;
            for back in &items {
                // As File Explorer restores: into the folder it was deleted from, made again if it's gone.
                if restoring && !back.folder.exists() {
                    std::fs::create_dir_all(&back.folder).map_err(|error| Error::Folder {
                        path: back.folder.display().to_string(),
                        error,
                    })?;
                }
                engine.move_item(&item(&back.path)?, &item(&back.folder)?, Some(&back.name))?;
            }
        }
        FileOp::Purge { paths } => {
            engine.set_flags(Flags::NO_CONFIRMATION)?;
            for path in &paths {
                engine.delete_item(&item(path)?)?;
            }
        }
        FileOp::CopyInto { items } => {
            engine.set_flags(Flags::ALLOW_UNDO | Flags::NO_CONFIRM_MKDIR)?;
            for each in &items {
                engine.copy_item(&item(&each.path)?, &item(&each.folder)?, Some(&each.name))?;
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
                engine.copy_item(&item(source)?, &folder, None)?;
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
                engine.move_item(&item(source)?, &folder, None)?;
            }
        }
        FileOp::Delete {
            paths,
            permanent,
            confirm,
        } => {
            // Like Explorer: recycle without asking, but warn if something can't be recycled.
            let flags = match (permanent, confirm) {
                (true, _) => Flags::NONE,
                (false, true) => Flags::ALLOW_UNDO | Flags::RECYCLE_ON_DELETE,
                (false, false) => {
                    Flags::ALLOW_UNDO | Flags::RECYCLE_ON_DELETE | Flags::NO_CONFIRMATION | Flags::WANT_NUKE_WARNING
                }
            };
            engine.set_flags(flags)?;
            for path in &paths {
                engine.delete_item(&item(path)?)?;
            }
        }
        FileOp::Rename { path, name } => {
            engine.set_flags(Flags::ALLOW_UNDO)?;
            engine.rename_item(&item(&path)?, &name)?;
        }
    }
    Ok(true)
}

/// Does one file operation with the shell's own copy engine, its progress and its questions, on a thread in a
/// single-threaded apartment (`in_sta`).
///
/// # Errors
///
/// When an item can't be found, a folder can't be made, or the copy engine fails or refuses an item. Declining a
/// question isn't an error: the result says it wasn't completed.
fn perform(owner: isize, op: FileOp) -> Result<Performed, Error> {
    // Either way, what's left of an item in the Recycle Bin is its `$I` record, which goes too.
    let restoring = matches!(op, FileOp::Restore { .. });
    let purging = matches!(op, FileOp::Purge { .. });
    let engine = CopyEngine::new((owner != 0).then_some(Hwnd::from_raw(owner)))?;
    // The items asked for: the engine reports what's inside folders too.
    let asked: Vec<PathBuf> = match &op {
        FileOp::Copy { sources, .. } | FileOp::Move { sources, .. } => sources.clone(),
        FileOp::Delete { paths, .. } | FileOp::Purge { paths } => paths.clone(),
        FileOp::Rename { path, .. } => vec![path.clone()],
        FileOp::MoveBack { items } | FileOp::Restore { items } | FileOp::CopyInto { items } => {
            items.iter().map(|b| b.path.clone()).collect()
        }
    };
    if !queue(&engine, op)? {
        return Ok(Performed {
            completed: true,
            items: Vec::new(),
        });
    }
    let done = Arc::new((Mutex::new(false), Condvar::new()));
    let raiser = raise_new_dialogs(done.clone());
    let performed = engine.perform();
    *done.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
    done.1.notify_one();
    let _ = raiser.join();
    let outcome = performed?;
    // The items asked for as a set (same path in any ASCII case, with or without a trailing backslash): the
    // engine reports every item inside the folders too, and a big delete compared each with every one asked.
    let key = |path: &Path| trimmed(path).to_ascii_lowercase();
    let wanted: HashSet<Vec<u8>> = asked.iter().map(|a| key(a)).collect();
    let items: Vec<Done> = outcome
        .done
        .into_iter()
        .filter(|d| wanted.contains(&key(&d.from)))
        .map(|d| Done { from: d.from, to: d.to })
        .collect();
    if restoring {
        items
            .iter()
            .filter(|d| d.to.is_some())
            .for_each(|d| forget_recycled(&d.from));
    } else if purging {
        for d in &items {
            forget_recycled(&d.from);
        }
    }
    Ok(Performed {
        completed: outcome.completed,
        items,
    })
}
