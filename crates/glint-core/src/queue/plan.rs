//! What a job does before it copies. It renames what a move keeps on one drive, lists the files in its items, and
//! checks that the destination has room for them.

use super::names::key;
use super::run::MARKS_AT_ONCE;
use super::{Failure, Job, JobKind, Made, Step};
use crate::marks::Transfer;
use crate::marks::carry::{Uncarried, carry};
use crate::said;
use crate::shell::same_volume;
use glint_model::english;
use glint_model::entries::attr::REPARSE_POINT;
use glint_model::format::format_size;
use glint_model::marks::BESIDE_NAME;
use glint_model::paths::{into_text, name_there};
use glint_win::files::move_no_replace;
use glint_win::security::inheritance::{FolderRights, inherit};
use glint_win::text::exact_path;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

/// What's in the items to copy: their files (and the folders to make, each with the one it is a copy of), under
/// `dest`. It waits while the job is paused, and is left unfinished when the job is cancelled.
pub(super) fn plan(
    job: &Job,
    sources: &[PathBuf],
    dest: &Path,
    failures: &mut Vec<Failure>,
) -> (Vec<Step>, Vec<(PathBuf, PathBuf)>) {
    let mut steps = Vec::new();
    let mut folders = Vec::new();
    let is_move = job.view().kind == JobKind::Move;
    let left_out = |link: &Path| {
        let why = said(english!("A link to another folder: left out"), &[]);
        Failure::not_done(into_text(link), why)
    };
    for (item, source) in sources.iter().enumerate() {
        if !job.hold() {
            break;
        }
        let from = source.clone();
        let Some(name) = name_there(&from) else {
            failures.push(Failure::not_done(
                into_text(source),
                said(
                    english!("A drive itself can't be copied or moved: choose a folder in it"),
                    &[],
                ),
            ));
            continue;
        };
        let to = dest.join(name);
        match crate::fsx::stat(&from) {
            // A copy is one of what the link points to. A move would take that away from there.
            Some(e) if e.dir && is_move && is_link(&exact_path(&from)) => failures.push(left_out(&from)),
            Some(e) if e.dir => {
                folders.push((from.clone(), to.clone()));
                let mut stack = vec![(from, to)];
                while let Some((dir, into)) = stack.pop().filter(|_| job.hold()) {
                    match crate::fsx::read_dir(&dir) {
                        Ok(entries) => {
                            for e in entries {
                                let (a, b) = (dir.join(&e.name), into.join(&e.name));
                                if e.dir && e.attrs & 0x400 != 0 {
                                    // What it points to isn't copied here.
                                    failures.push(left_out(&a));
                                } else if e.dir {
                                    folders.push((a.clone(), b.clone()));
                                    stack.push((a, b));
                                } else if !e.name.eq_ignore_ascii_case(BESIDE_NAME) {
                                    // The marks beside the files go line by line, each with its item (marks::carry), so
                                    // those of what is there, and of what stays here, stay.
                                    steps.push(Step {
                                        from: a,
                                        to: b,
                                        size: e.size,
                                        item,
                                    });
                                }
                            }
                        }
                        Err(e) => failures.push(Failure::not_done(into_text(&dir), e.to_string())),
                    }
                }
            }
            Some(e) => steps.push(Step {
                from,
                to,
                size: e.size,
                item,
            }),
            None => failures.push(Failure::not_done(
                into_text(source),
                said(english!("It isn't there any more"), &[]),
            )),
        }
    }
    (steps, folders)
}

/// Whether `path` is a link itself, a junction included, rather than what it points at.
pub(super) fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

/// Renames the item at `from` to `to`, a name that is free on the same drive, and gives it the rights of the folder it is
/// in then (`rights`), as Windows' own moves do: a rename alone leaves it those of its old folder.
///
/// # Errors
///
/// When Windows can't rename it, or give it those rights. It is where it was then.
pub(crate) fn rename_into(from: &Path, to: &Path, rights: Option<&FolderRights>) -> io::Result<()> {
    #[cfg(test)]
    if super::run::TO_ANOTHER_DRIVE.get() {
        return Err(io::ErrorKind::CrossesDevices.into());
    }
    // A link is left as it is: asked by its path, Windows answers for what it points at.
    let other_rights = rights.is_some_and(|rights| {
        crate::fsx::stat(from)
            .filter(|found| found.attrs & REPARSE_POINT == 0)
            .is_some_and(|found| rights.leave_as_is(from, found.dir).is_ok_and(|same| !same))
    });
    // Not MOVEFILE_COPY_ALLOWED: across drives it fails.
    move_no_replace(from, to)?;
    if other_rights
        && let Err(error) = inherit(to)
        && move_no_replace(to, from).is_ok()
    {
        return Err(windows::core::Error::from(error).into());
    }
    Ok(())
}

/// Renames each item into `dest`, at once. Gives what's left to copy (the items that can't be renamed, whose name is taken,
/// or that share it) and the items whose marks didn't come along, for the job to tell when it has ended.
pub(super) fn move_within_drive(job: &Job, sources: Vec<PathBuf>, dest: &Path) -> (Vec<PathBuf>, Vec<Uncarried>) {
    let (mut left, mut uncarried) = (Vec::new(), Vec::new());
    // The renamed items whose marks are still to go along.
    let mut moved: Vec<(String, String)> = Vec::new();
    // Items of one name are all copied. With one of them renamed, the others would go into it or over it, and Undo would
    // take them along to where it was.
    let mut names: HashMap<String, usize> = HashMap::with_capacity(sources.len());
    for source in &sources {
        *names.entry(key(&item_root(dest, source))).or_default() += 1;
    }
    let rights = FolderRights::of(dest).ok();
    let _unwatched = crate::watch::let_go_below(&sources.iter().map(into_text).collect::<Vec<_>>());
    for source in sources {
        // One by one, a folder's `.glint-marks` would be written again for every file that leaves it. But what has gone shows
        // its marks while the job is paused.
        if moved.len() == MARKS_AT_ONCE || job.is_interrupted() {
            uncarried.extend(carry(&std::mem::take(&mut moved), Transfer::Move));
        }
        if !job.hold() {
            left.push(source);
            continue;
        }
        let Some(name) = source.file_name() else {
            // A drive root: the plan reports it as the item it can't copy.
            left.push(source);
            continue;
        };
        let to = dest.join(name);
        if names.get(&key(&to)) != Some(&1) || exact_path(&to).exists() {
            left.push(source);
            continue;
        }
        match rename_into(&source, &to, rights.as_ref()) {
            Ok(()) => {
                // Undo's list and marks both take a path as text.
                let made = Made {
                    from: into_text(&source),
                    to: into_text(to),
                };
                moved.push((made.from.clone(), made.to.clone()));
                job.set(|v| {
                    v.renamed += 1;
                    v.went.push(made.clone());
                    v.made.push(made);
                });
                // The next item can take long. A tab in this folder is not to find it gone meanwhile.
                super::tell_soon();
            }
            // It goes to another drive, or can't have the rights of its new folder. A copy has them from the start.
            Err(_) => left.push(source),
        }
    }
    uncarried.extend(carry(&moved, Transfer::Move));
    (left, uncarried)
}

/// Whether `dest` has the room `total` bytes need; when it hasn't, the job says so.
pub(super) fn enough_room(job: &Job, sources: &[PathBuf], dest: &Path, total: u64) -> bool {
    if let Some(free) = crate::archive::extract::free_space(dest) {
        // Where Windows clones blocks (ReFS, a Dev Drive) a copy within the volume takes no room: it isn't
        // refused for the room it would take, and what truly can't be made fails file by file.
        if free < total && !clones_blocks(sources, dest) {
            job.set(|v| {
                v.errors.push(Failure::not_done(
                    into_text(dest),
                    said(
                        english!("Not enough space there: it needs {need}, and has {free}"),
                        &[("need", &format_size(total)), ("free", &format_size(free))],
                    ),
                ));
            });
            return false;
        }
    }
    true
}

/// Whether every source is on `dest`'s volume and that volume clones blocks (ReFS, a Dev Drive). `CopyFileEx`
/// clones inside Windows itself there on current Windows 11 (the queue passes no flag that turns that off), and a clone
/// shares the original's space.
pub(super) fn clones_blocks(sources: &[PathBuf], dest: &Path) -> bool {
    !sources.is_empty()
        && sources.iter().all(|s| {
            reflink_copy::check_reflink_support(s, dest)
                .is_ok_and(|support| support == reflink_copy::ReflinkSupport::Supported)
        })
}

/// Whether each of `sources` is on the drive of the folder `dest`.
pub(super) fn within_drive(sources: &[PathBuf], dest: &Path) -> Vec<bool> {
    // The items of one folder are on one drive, but for another that is mounted there: a link, which doesn't move.
    let mut folders: HashMap<&Path, bool> = HashMap::new();
    let is_within = sources.iter().map(|source| {
        let ask = |folder: &&Path| same_volume(&exact_path(folder), &exact_path(dest));
        (source.parent()).is_some_and(|folder| *folders.entry(folder).or_insert_with_key(ask))
    });
    is_within.collect()
}

/// Whether something is where the item `source` goes in `dest`.
pub(super) fn is_taken(dest: &Path, source: &Path) -> bool {
    exact_path(&item_root(dest, source)).exists()
}

/// Where an item goes in `dest`: its own name.
pub(super) fn item_root(dest: &Path, source: &Path) -> PathBuf {
    dest.join(name_there(source).unwrap_or_default())
}
