//! Files programs leave behind (`*.tmp`, Office's `~$` owner files, Thumbs.db…), less what a program still has
//! open.

use super::programs::{self, Programs};
use super::search::{fd_paths, index_search};
use super::{
    Engines, Error, Extras, Found, Phase, Report, Reporter, Run, ScanOptions, off_limits_lower, report, stat_file,
};
use std::collections::HashMap;
use std::num::NonZero;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

/// A name programs give what they leave behind.
#[derive(Debug, Clone, Copy)]
pub(super) enum Name {
    /// Any with this extension: `*.tmp`.
    Ext(&'static str),
    /// Any starting so: `~$*`.
    Prefix(&'static str),
    Exact(&'static str),
    /// Any starting and ending so: `.~lock.*#`.
    Around(&'static str, &'static str),
}

impl Name {
    /// As the index and fd read it: a whole-name glob.
    pub(super) fn glob(self) -> String {
        match self {
            Name::Ext(ext) => format!("*.{ext}"),
            Name::Prefix(start) => format!("{start}*"),
            Name::Exact(name) => name.to_string(),
            Name::Around(start, end) => format!("{start}*{end}"),
        }
    }

    /// Whether a lowercase name is one.
    fn fits(self, name: &str) -> bool {
        match self {
            Name::Ext(ext) => {
                name.len() > ext.len() + 1 && name.ends_with(ext) && name.as_bytes()[name.len() - ext.len() - 1] == b'.'
            }
            Name::Prefix(start) => name.len() > start.len() && name.starts_with(start),
            Name::Exact(exact) => name == exact,
            Name::Around(start, end) => {
                name.len() > start.len() + end.len() && name.starts_with(start) && name.ends_with(end)
            }
        }
    }
}

/// What programs leave behind, and what to call it.
pub(super) const LEFTOVERS: &[(Name, &str)] = &[
    (Name::Ext("tmp"), "Temporary files"),
    (Name::Ext("temp"), "Temporary files"),
    // Word, Excel and PowerPoint's ~$report.docx, there while the document is open.
    (Name::Prefix("~$"), "Office owner files"),
    (Name::Around(".~lock.", "#"), "LibreOffice lock files"),
    (Name::Exact("thumbs.db"), "Thumbnail caches"),
    (Name::Exact("ehthumbs.db"), "Thumbnail caches"),
    (Name::Exact("ehthumbs_vista.db"), "Thumbnail caches"),
    (Name::Exact(".ds_store"), "macOS folder settings"),
    // AppleDouble files: a Mac's resource forks, on a drive it wrote to.
    (Name::Prefix("._"), "macOS resource forks"),
];

/// What a file a program left behind is, by its name.
pub(super) fn leftover(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    LEFTOVERS.iter().find(|(n, _)| n.fits(&name)).map(|(_, what)| *what)
}

/// Whether a file can't go now: a program has it open without letting it be deleted (as Office has
/// its ~$ owner files), or this account may not delete it. Asked as deleting asks, for DELETE
/// access, so nothing is read (an online-only OneDrive file isn't downloaded).
pub(super) fn held(path: &str) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    const SHARE_ALL: u32 = 0x7;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    std::fs::OpenOptions::new()
        .access_mode(DELETE)
        .share_mode(SHARE_ALL)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .is_err()
}

/// The most held-file checks at once: each is mostly waiting on the disk (and on Windows' file
/// system drivers), so a few at a time help even with few cores, and past this Windows only queues them.
const HELD_WORKERS: usize = 8;

/// [`held`] for each of `items`, a few at a time (at most [`HELD_WORKERS`]), each answer kept in its
/// item's place so the report is the same whatever order they finish in. A stopped run ends it
/// between two files, as it did one at a time.
pub(super) fn held_flags(items: &[Found], run: &Run, progress: &Reporter) -> Vec<bool> {
    let next = AtomicUsize::new(0);
    let checked = AtomicUsize::new(0);
    let flags: Vec<AtomicBool> = items.iter().map(|_| AtomicBool::new(false)).collect();
    let workers = std::thread::available_parallelism()
        .map_or(4, NonZero::get)
        .clamp(2, HELD_WORKERS)
        .min(items.len());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    if run.stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(at) else { break };
                    flags[at].store(held(&item.path), Ordering::Relaxed);
                    let done = checked.fetch_add(1, Ordering::Relaxed) + 1;
                    progress.update(Phase::Sizing, done, 0, 0);
                }
            });
        }
    });
    flags.into_iter().map(AtomicBool::into_inner).collect()
}

/// What programs left behind below `root`, biggest first, less what a program still has open. Nothing from where
/// programs are installed: a `.tmp` that came with one is a part of it. The rest of `AppData` is looked into, as that is
/// where programs leave the most behind.
///
/// # Errors
///
/// When the run is stopped.
pub(super) fn find_leftovers(
    root: &str,
    options: &ScanOptions,
    run: &Run,
    use_index: bool,
    progress: &Reporter,
) -> Result<Report, Error> {
    let started = Instant::now();
    let mut engines = Engines::default();
    let mut found: HashMap<String, Found> = HashMap::new();
    let mut bytes = 0u64;
    progress.phase(Phase::Searching, 0, 0, 0);
    let mut programs = Programs::default();
    let mut keep = |path: String, size: u64, date: i64| {
        let name = path.rsplit('\\').next().unwrap_or_default();
        let Some(kind) = leftover(name) else { return };
        let lower = path.to_lowercase();
        if off_limits_lower(&lower) || programs::installed(&lower) || programs.hold(Path::new(&path)) {
            return;
        }
        // The index can hand a hit over and then fail, and fd finds the same file again.
        if found.insert(lower, Found::new(path, size, date, kind)).is_none() {
            bytes = bytes.saturating_add(size);
            progress.update(Phase::Searching, found.len(), 0, bytes);
        }
    };
    let queries: Vec<String> = LEFTOVERS
        .iter()
        .map(|(name, _)| format!("file: \"{}\"", name.glob()))
        .collect();
    let indexed = if use_index {
        index_search(root, &queries, true, programs::PLACES, &run.stop, |hit| {
            if !hit.dir {
                keep(hit.path, hit.size, hit.modified);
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
        let pattern = format!(
            "{{{}}}",
            LEFTOVERS
                .iter()
                .map(|(name, _)| name.glob())
                .collect::<Vec<_>>()
                .join(",")
        );
        for path in fd_paths(
            &["--hidden", "--ignore-case", "--type=file", "--glob"],
            Some(&pattern),
            &rest,
            programs::PLACES,
            run,
        )? {
            if let Some((size, date, _)) = stat_file(&path) {
                keep(path, size, date);
            }
        }
        progress.update(Phase::Searching, found.len(), 0, bytes);
    }
    let all: Vec<Found> = found.into_values().collect();
    progress.phase(Phase::Sizing, 0, 0, 0);
    let flags = held_flags(&all, run, progress);
    run.stopped()?;
    let mut items = Vec::new();
    let mut held_paths = Vec::new();
    for (item, is_held) in all.into_iter().zip(flags) {
        if is_held {
            held_paths.push(item.path);
        } else {
            items.push(item);
        }
    }
    let report = report(
        items,
        false,
        &engines,
        Extras {
            held: held_paths,
            ..Default::default()
        },
        options,
        started,
    );
    progress.phase(Phase::Done, report.items.len(), 0, report.total);
    Ok(report)
}
