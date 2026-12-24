//! Files over a size, less Windows' own and what programs keep in hidden folders and `AppData`.

use super::search::{fd_paths, index_search};
use super::{Engines, Error, Extras, Found, Phase, Report, Reporter, Run, ScanOptions, off_limits, report, stat_file};
use glint_model::entries::attr::ONLINE_ONLY;
use std::time::Instant;

/// `FILE_ATTRIBUTE_SYSTEM`: the page file, the hibernation file…
const SYSTEM: u32 = 0x4;

/// Folders big files aren't looked for in, besides hidden ones: a profile's `AppData` holds programs'
/// own (WSL's and Docker's disks are whole systems), even where someone has unhidden it.
const NOT_FOR_BIG: &[&str] = &["AppData"];

/// Files of `at_least` bytes or more below `root`, biggest first, less Windows' own (the page file,
/// the hibernation file: system files) and cloud files that are only online, which take no space here. Hidden
/// folders and [`NOT_FOR_BIG`] aren't looked into: what's big there is a program's, not a file to recycle.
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
    // Below `root` only: looking in a folder that's in AppData itself was asked for.
    let from = root.trim_end_matches('\\').len();
    let mut keep = |path: String, size: u64, date: i64, attrs: u32| {
        let programs = path
            .get(from..)
            .unwrap_or_default()
            .split('\\')
            .any(|part| NOT_FOR_BIG.iter().any(|n| part.eq_ignore_ascii_case(n)));
        if size >= at_least && attrs & (SYSTEM | ONLINE_ONLY) == 0 && !programs && !off_limits(&path) {
            bytes = bytes.saturating_add(size);
            items.push(Found::new(path, size, date, ""));
            progress.update(Phase::Searching, items.len(), 0, bytes);
        }
    };
    let query = format!("file: size:>={at_least}");
    let indexed = if use_index {
        index_search(root, &[query], false, NOT_FOR_BIG, &run.stop, |hit| {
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
            NOT_FOR_BIG,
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
