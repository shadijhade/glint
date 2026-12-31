//! Folders that hold nothing but more empty folders, outermost only, each checked on disk.

use super::programs::{self, Programs};
use super::search::{fd_paths, index_search};
use super::{
    Engines, Error, Extras, Found, Phase, Report, Reporter, Run, ScanOptions, ms_of, off_limits_lower, report,
};
use glint_model::paths::into_text;
use std::collections::HashSet;
use std::path::Path;
use std::time::Instant;

/// A folder as [`below`] takes it: lowercase, without a trailing `\` unless it's a drive's (`c:\`).
fn folder_key(path: &str) -> String {
    let trimmed = path.trim_end_matches('\\').to_lowercase();
    if trimmed.ends_with(':') {
        format!("{trimmed}\\")
    } else {
        trimmed
    }
}

/// Whether the lowercase `path` is below the lowercase folder `top` (`c:\` or `c:\repos`).
pub(super) fn below(top: &str, path: &str) -> bool {
    path.len() > top.len() && path.starts_with(top) && (top.ends_with('\\') || path.as_bytes()[top.len()] == b'\\')
}

/// Whether the folder `dir` holds nothing but folders that hold nothing: no files, and no links (a
/// junction in it isn't an empty folder's to take along). Gives up past 10,000 folders.
fn holds_nothing(dir: &Path) -> bool {
    // A link's own metadata isn't a folder's.
    if !std::fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir()) {
        return false;
    }
    let mut pending = vec![dir.to_path_buf()];
    let mut seen = 0;
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            return false;
        };
        for entry in entries {
            let Ok(entry) = entry else { return false };
            seen += 1;
            if seen > 10_000 || !entry.file_type().is_ok_and(|k| k.is_dir()) {
                return false;
            }
            pending.push(entry.path());
        }
    }
    true
}

/// A folder found, with its date (0 when what found it doesn't know it).
type Dated = (String, i64);

/// Empty folders from the index: the folders below `root` that add up to 0 bytes, less those with a
/// 0-byte file somewhere below them. What it can't answer for, for fd.
fn empty_from_index(root: &str, run: &Run, progress: &Reporter) -> Option<(Vec<Dated>, Vec<String>)> {
    let mut zero = Vec::new();
    // Hidden folders (AppData, .git) aren't looked into, as fd doesn't.
    let skipped = index_search(root, &["folder:".into()], false, programs::PLACES, &run.stop, |hit| {
        if hit.dir && hit.size == 0 {
            zero.push((hit.path, hit.modified));
            progress.update(Phase::Searching, 0, zero.len(), 0);
        }
    })?;
    let mut holding = HashSet::new();
    index_search(root, &["file: size:0".into()], true, &[], &run.stop, |hit| {
        // Every folder it's in holds something; once one is marked, so are those above it.
        for dir in Path::new(&hit.path.to_lowercase()).ancestors().skip(1) {
            // Made of the index's text, so the text loses nothing.
            if !holding.insert(into_text(dir)) {
                break;
            }
        }
    })?;
    zero.retain(|(path, _)| !holding.contains(&path.to_lowercase()));
    Some((zero, skipped))
}

/// Empty folders from fd: the ones with nothing in them at all, then up from each while a folder
/// holds only empty ones. Hidden folders aren't looked into, nor counted as empty.
///
/// # Errors
///
/// When fd fails (see [`fd_paths`]) or the run is stopped.
fn empty_from_fd(roots: &[String], run: &Run, progress: &Reporter) -> Result<Vec<Dated>, Error> {
    let leaves = fd_paths(
        &["--type=directory", "--type=empty"],
        None,
        roots,
        programs::PLACES,
        run,
    )?;
    let tops: Vec<String> = roots.iter().map(|r| folder_key(r)).collect();
    let mut empty: HashSet<String> = leaves.iter().map(|p| p.to_lowercase()).collect();
    let mut found = leaves.clone();
    let mut level = leaves;
    progress.update(Phase::Searching, 0, found.len(), 0);
    while !level.is_empty() {
        let mut parents: Vec<String> = level
            .iter()
            .filter_map(|p| Path::new(p).parent().and_then(Path::to_str).map(str::to_owned))
            .filter(|p| tops.iter().any(|top| below(top, &p.to_lowercase())))
            .collect();
        parents.sort_by_cached_key(|p| p.to_lowercase());
        parents.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        level.clear();
        for parent in parents {
            run.stopped()?;
            let lower = parent.to_lowercase();
            if empty.contains(&lower) {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&parent) else {
                continue;
            };
            // Compared with the folders the index found, which it names as text.
            let only_empty = entries.into_iter().all(|e| {
                e.is_ok_and(|e| {
                    e.file_type().is_ok_and(|k| k.is_dir() && !k.is_symlink())
                        && empty.contains(&into_text(e.path()).to_lowercase())
                })
            });
            if only_empty {
                empty.insert(lower);
                level.push(parent);
            }
        }
        found.extend(level.iter().cloned());
        progress.update(Phase::Searching, 0, found.len(), 0);
    }
    Ok(found.into_iter().map(|path| (path, 0)).collect())
}

/// Empty folders below `root` (not `root` itself), outermost only, each checked on disk. Those of installed programs
/// are left out: some don't start without an empty folder of theirs.
///
/// # Errors
///
/// When fd fails or the run is stopped.
pub(super) fn find_empty(
    root: &str,
    options: &ScanOptions,
    run: &Run,
    use_index: bool,
    progress: &Reporter,
) -> Result<Report, Error> {
    let started = Instant::now();
    let mut engines = Engines::default();
    let mut found = Vec::new();
    progress.phase(Phase::Searching, 0, 0, 0);
    let indexed = if use_index {
        empty_from_index(root, run, progress)
    } else {
        None
    };
    run.stopped()?;
    engines.index = indexed.is_some();
    let rest = match indexed {
        Some((from_index, rest)) => {
            found = from_index;
            rest
        }
        None => vec![root.to_string()],
    };
    if !rest.is_empty() {
        engines.fd = true;
        found.extend(empty_from_fd(&rest, run, progress)?);
    }
    let top = folder_key(root);
    found.retain(|(path, _)| {
        let lower = path.to_lowercase();
        !off_limits_lower(&lower) && !programs::own(&lower) && folder_key(path) != top
    });
    found.sort_by_cached_key(|(path, _)| path.to_lowercase());
    found.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
    // Outermost first (sorted, a folder comes before what's in it): what's in a folder taken goes
    // with it. One the index called empty but that isn't (it changed, or holds a junction) is passed
    // over, and what's in it is looked at on its own.
    let mut programs = Programs::default();
    let mut taken: HashSet<String> = HashSet::new();
    let mut items = Vec::new();
    progress.phase(Phase::Sizing, 0, found.len(), 0);
    for (path, modified) in found {
        run.stopped()?;
        let lower = path.to_lowercase();
        if Path::new(&lower)
            .ancestors()
            .skip(1)
            .any(|a| a.to_str().is_some_and(|a| taken.contains(a)))
            || !holds_nothing(Path::new(&path))
            || programs.hold(Path::new(&path))
        {
            continue;
        }
        let date = if modified > 0 {
            modified
        } else {
            std::fs::metadata(&path).map_or(0, |m| ms_of(&m))
        };
        taken.insert(lower);
        items.push(Found::new(path, 0, date, ""));
        progress.update(Phase::Sizing, 0, items.len(), 0);
    }
    let report = report(items, true, &engines, Extras::default(), options, started);
    progress.phase(Phase::Done, 0, report.items.len(), 0);
    Ok(report)
}
