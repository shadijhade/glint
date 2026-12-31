//! Files over a size, less Windows' own and what programs keep in hidden folders, in `AppData` and where they are
//! installed.

use super::programs::{self, Programs};
use super::search::{fd_paths, index_search};
use super::{Engines, Error, Extras, Found, Phase, Report, Reporter, Run, ScanOptions, off_limits, report, stat_file};
use glint_model::entries::attr::ONLINE_ONLY;
use std::path::Path;
use std::time::Instant;

/// `FILE_ATTRIBUTE_SYSTEM`: the page file, the hibernation file…
const SYSTEM: u32 = 0x4;

/// A folder big files aren't looked for in, besides hidden ones and those programs are installed in: a profile's
/// `AppData` holds programs' own (WSL's and Docker's disks are whole systems), even where someone has unhidden it.
const APP_DATA: &str = "AppData";

/// Files of `at_least` bytes or more below `root`, biggest first, less Windows' own (the page file,
/// the hibernation file: system files) and cloud files that are only online, which take no space here. Nothing in
/// hidden folders, in [`APP_DATA`], where programs are [`programs::installed`] or in the folders of [`Programs`]
/// anywhere else: what's big there is a program's (a game's data, a database's tables), not a file to recycle.
///
/// # Errors
///
/// When the run is stopped.
pub(super) fn find_big(
    root: &str,
    at_least: u64,
    options: &ScanOptions,
    run: &Run,
    use_index: bool,
    progress: &Reporter,
) -> Result<Report, Error> {
    let started = Instant::now();
    let mut engines = Engines::default();
    let mut items = Vec::new();
    let mut bytes = 0u64;
    progress.phase(Phase::Searching, 0, 0, 0);
    let skip: Vec<&str> = programs::PLACES.iter().copied().chain([APP_DATA]).collect();
    // Below `root` only: looking in a folder that's in AppData, or in a program's, was asked for.
    let from = root.trim_end_matches('\\').len();
    let mut programs = Programs::default();
    let asked = programs::installed(&root.to_lowercase()) || programs.claim(Path::new(root));
    let mut keep = |path: String, size: u64, date: i64, attrs: u32| {
        if size < at_least || attrs & (SYSTEM | ONLINE_ONLY) != 0 || off_limits(&path) {
            return;
        }
        let in_place = path
            .get(from..)
            .unwrap_or_default()
            .split('\\')
            .any(|part| skip.iter().any(|n| part.eq_ignore_ascii_case(n)));
        if in_place || (!asked && (programs::installed(&path.to_lowercase()) || programs.hold(Path::new(&path)))) {
            return;
        }
        bytes = bytes.saturating_add(size);
        items.push(Found::new(path, size, date, ""));
        progress.update(Phase::Searching, items.len(), 0, bytes);
    };
    let query = format!("file: size:>={at_least}");
    let indexed = if use_index {
        index_search(root, &[query], false, &skip, &run.stop, |hit| {
            if !hit.dir {
                keep(hit.path, hit.size, hit.modified, hit.attrs);
            }
        })
    } else {
        None
    };
    run.stopped()?;
    engines.index = indexed.is_some();
    let rest = indexed.unwrap_or_else(|| vec![root.to_string()]);
    if !rest.is_empty() {
        engines.fd = true;
        for path in fd_paths(
            &["--type=file", &format!("--size=+{at_least}b")],
            None,
            &rest,
            &skip,
            run,
        )? {
            if let Some((size, date, attrs)) = stat_file(&path) {
                keep(path, size, date, attrs);
            }
        }
    }
    let report = report(items, false, &engines, Extras::default(), options, started);
    progress.phase(Phase::Done, report.items.len(), 0, report.total);
    Ok(report)
}
