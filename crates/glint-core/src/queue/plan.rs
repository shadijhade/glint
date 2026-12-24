//! What a job does before it copies. It renames what a move keeps on one drive, lists the files in its items, and
//! checks that the destination has room for them.

use super::names::key;
use super::{Failure, Job, JobKind, Made, Step};
use crate::marks::Transfer;
use crate::marks::carry::Uncarried;
use crate::said;
use glint_model::english;
use glint_model::entries::attr::REPARSE_POINT;
use glint_model::format::format_size;
use glint_model::paths::{into_text, name_there};
use glint_win::security::inheritance::{FolderRights, inherit};
use glint_win::text::exact_path;
use std::collections::HashMap;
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
                                } else {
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

/// Renames each item into `dest`, at once. Gives what's left to copy (the items that can't be renamed, whose name is taken,
/// or that share it) and the items whose marks didn't come along, for the job to tell when it has ended.
pub(super) fn move_within_drive(job: &Job, sources: Vec<PathBuf>, dest: &Path) -> (Vec<PathBuf>, Vec<Uncarried>) {
    let (mut left, mut uncarried) = (Vec::new(), Vec::new());
    // Items of one name are all copied. With one of them renamed, the others would go into it or over it, and Undo would
    // take them along to where it was.
    let mut names: HashMap<String, usize> = HashMap::with_capacity(sources.len());
    for source in &sources {
        *names.entry(key(&item_root(dest, source))).or_default() += 1;
    }
    let rights = FolderRights::of(dest).ok();
    let _unwatched = crate::watch::let_go_below(&sources.iter().map(into_text).collect::<Vec<_>>());
    for source in sources {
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
        // A rename leaves an item the rights of its old folder, where Windows' own moves give it those of the new one.
        // A link is left as it is: asked by its path, Windows answers for what it points at.
        let other_rights = rights.as_ref().is_some_and(|rights| {
            crate::fsx::stat(&source)
                .filter(|found| found.attrs & REPARSE_POINT == 0)
                .is_some_and(|found| rights.leave_as_is(&source, found.dir).is_ok_and(|same| !same))
        });
        // Not MOVEFILE_COPY_ALLOWED: across drives it fails, and the queue copies instead.
        match glint_win::files::move_no_replace(&source, &to) {
            // Where they can't be given, the item goes back, for a copy has them from the start.
            Ok(())
                if other_rights && inherit(&to).is_err() && glint_win::files::move_no_replace(&to, &source).is_ok() =>
            {
                left.push(source);
            }
            Ok(()) => {
                // Undo's list and marks both take a path as text.
                uncarried.extend(crate::marks::carry::carry_one(
                    &into_text(&source),
                    &into_text(&to),
                    Transfer::Move,
                ));
                let made = Made {
                    from: into_text(&source),
                    to: into_text(to),
                };
                job.set(|v| {
                    v.renamed += 1;
                    v.went.push(made.clone());
                    v.made.push(made);
                });
                // The next item can take long. A tab in this folder is not to find it gone meanwhile.
                super::tell_soon();
            }
            Err(_) => left.push(source),
        }
    }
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

/// Whether something is where the item `source` goes in `dest`.
pub(super) fn is_taken(dest: &Path, source: &Path) -> bool {
    exact_path(&item_root(dest, source)).exists()
}

/// Where an item goes in `dest`: its own name.
pub(super) fn item_root(dest: &Path, source: &Path) -> PathBuf {
    dest.join(name_there(source).unwrap_or_default())
}
