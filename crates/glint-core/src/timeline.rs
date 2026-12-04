//! Filesystem "Time Machine" and live Flight Recorder.
//!
//! 1. Maintains a bounded in-memory ring buffer (`MAX_LIVE_EVENTS = 500`) of real-time filesystem
//!    events (`created`, `modified`, `deleted`) captured from `ReadDirectoryChangesW` (`notify`).
//! 2. Scans any folder tree using `fsx::read_dir` (`FindFirstFileExW`) across a chosen time horizon
//!    (e.g. last 15m, 1h, 24h, 7d) in milliseconds, ranking the fastest-growing subfolders and listing
//!    every file touched in chronological order.

use crate::fsx;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::format::now_ms;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Instant;

const MAX_LIVE_EVENTS: usize = 500;
const MAX_SCAN_FILES: usize = 150_000;
const MAX_TIMELINE_ITEMS: usize = 400;

/// What happened to a file or folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Created,
    Modified,
    Deleted,
}

#[derive(Clone, Debug)]
pub struct LiveFsEvent {
    pub path: String,
    pub name: String,
    pub kind: Change,
    pub timestamp_ms: i64,
    pub size: Option<u64>,
    pub dir: bool,
}

#[derive(Clone, Debug)]
pub struct TimelineEntry {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub size: u64,
    pub modified: i64,
}

#[derive(Clone, Debug)]
pub struct HotSubfolder {
    pub path: String,
    pub name: String,
    pub bytes_changed: u64,
    pub files_changed: usize,
}

#[derive(Clone, Debug)]
pub struct TimelineReport {
    pub root: String,
    pub window_ms: i64,
    pub entries: Vec<TimelineEntry>,
    pub hot_folders: Vec<HotSubfolder>,
    pub live_events: Vec<LiveFsEvent>,
    pub total_bytes_changed: u64,
    pub total_files_changed: usize,
    pub files_scanned: usize,
    /// It stopped at `MAX_SCAN_FILES`: the folder has more files than it looked at.
    pub stopped_early: bool,
    pub elapsed_ms: f64,
}

static FLIGHT_RECORDER: LazyLock<Mutex<VecDeque<LiveFsEvent>>> =
    LazyLock::new(|| Mutex::new(VecDeque::with_capacity(MAX_LIVE_EVENTS)));

/// Called by `watch.rs` when `notify` delivers a filesystem event on a watched directory.
pub fn record_notify_event(event: &notify::Event) {
    use notify::EventKind;
    let kind = match event.kind {
        EventKind::Create(_) => Change::Created,
        EventKind::Modify(_) => Change::Modified,
        EventKind::Remove(_) => Change::Deleted,
        _ => return,
    };
    let ts = now_ms();
    // Only what happened, with nothing read from the disk: this runs for every change in the folders on
    // screen (a build writes thousands), on the watcher's own thread, and a slow one loses events. The
    // few shown are sized when Recent changes opens (`build_timeline`).
    let mut log = FLIGHT_RECORDER.lock().unwrap_or_else(PoisonError::into_inner);
    for p in &event.paths {
        let path_str = p.to_string_lossy().into_owned();
        // Coalesce consecutive identical events on the same path within 500 ms.
        if let Some(front) = log.front_mut()
            && front.path.eq_ignore_ascii_case(&path_str)
            && front.kind == kind
            && (ts - front.timestamp_ms).abs() < 500
        {
            front.timestamp_ms = ts;
            continue;
        }
        if log.len() >= MAX_LIVE_EVENTS {
            log.pop_back();
        }
        let name = p
            .file_name()
            .map_or_else(|| path_str.clone(), |n| n.to_string_lossy().into_owned());
        log.push_front(LiveFsEvent {
            path: path_str,
            name,
            kind,
            timestamp_ms: ts,
            size: None,
            dir: false,
        });
    }
}

/// Why the recent changes in a folder couldn't be listed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Folder does not exist")]
    NotFound,
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Task(#[from] JoinError),
}

static CANCEL: AtomicBool = AtomicBool::new(false);

/// Closing Recent changes stops its scan.
pub fn cancel_timeline() {
    CANCEL.store(true, Ordering::Relaxed);
}

/// What changed below `root` within `window_ms`, on a thread of the engine's.
///
/// # Errors
///
/// Any error from [`build_timeline`], or from the task that runs it.
pub async fn scan_timeline(root: PathBuf, window_ms: i64) -> Result<TimelineReport, Error> {
    CANCEL.store(false, Ordering::Relaxed);
    spawn_blocking(move || build_timeline(&root, window_ms, &CANCEL)).await?
}

/// The folder to start from, without a separator at its end. A drive's root keeps its own: `C:` alone is the drive's
/// current folder.
fn first_folder(root: &Path) -> String {
    let root = root.to_string_lossy();
    let trimmed = root.trim_end_matches(['\\', '/']);
    if trimmed.ends_with(':') {
        format!("{trimmed}\\")
    } else {
        trimmed.to_string()
    }
}

/// Lists what changed below `root` within `window_ms`, and the folders with the most change.
///
/// # Errors
///
/// When `root` doesn't exist ([`Error::NotFound`]) or `cancel` is set ([`Error::Cancelled`]).
pub fn build_timeline(root: &Path, window_ms: i64, cancel: &AtomicBool) -> Result<TimelineReport, Error> {
    let start = Instant::now();
    if !root.exists() {
        return Err(Error::NotFound);
    }

    let now = now_ms();
    let cutoff = now.saturating_sub(window_ms.max(60_000));
    let first = first_folder(root);
    let root_lower = first.trim_end_matches('\\').to_lowercase();

    let mut queue = VecDeque::from([first]);

    let mut files_scanned = 0usize;
    let mut total_bytes_changed = 0u64;
    let mut total_files_changed = 0usize;
    let mut entries = Vec::new();
    let mut by_folder: HashMap<String, (String, u64, usize)> = HashMap::new();

    while let Some(dir) = queue.pop_front() {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        if files_scanned >= MAX_SCAN_FILES {
            break;
        }
        let Ok(list) = fsx::read_dir(Path::new(&dir)) else {
            continue;
        };
        let sep = if dir.ends_with(['\\', '/']) { "" } else { "\\" };
        let mut folder_key: Option<String> = None;
        for item in list {
            // Links (reparse points) aren't followed.
            if (item.attrs & 0x0400) != 0 {
                continue;
            }
            if item.dir {
                if !item.name.eq_ignore_ascii_case(".git")
                    && !item.name.eq_ignore_ascii_case("$recycle.bin")
                    && !item.name.eq_ignore_ascii_case("system volume information")
                {
                    queue.push_back(format!("{dir}{sep}{}", item.name));
                }
            } else {
                files_scanned += 1;
                if item.modified >= cutoff {
                    total_files_changed += 1;
                    total_bytes_changed = total_bytes_changed.saturating_add(item.size);
                    let key = folder_key.get_or_insert_with(|| dir.to_lowercase());
                    let entry_ref = match by_folder.get_mut(key.as_str()) {
                        Some(existing) => existing,
                        None => by_folder.entry(key.clone()).or_insert_with(|| (dir.clone(), 0, 0)),
                    };
                    entry_ref.1 = entry_ref.1.saturating_add(item.size);
                    entry_ref.2 += 1;

                    entries.push(TimelineEntry {
                        path: format!("{dir}{sep}{}", item.name),
                        name: item.name,
                        folder: dir.clone(),
                        size: item.size,
                        modified: item.modified,
                    });
                }
            }
        }
    }

    entries.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| b.size.cmp(&a.size)));
    entries.truncate(MAX_TIMELINE_ITEMS);

    let hot_folders = hot_folders(by_folder);
    let live_events = live_events(&root_lower);

    Ok(TimelineReport {
        root: root.to_string_lossy().into_owned(),
        window_ms,
        entries,
        hot_folders,
        live_events,
        total_bytes_changed,
        total_files_changed,
        files_scanned,
        stopped_early: files_scanned >= MAX_SCAN_FILES,
        elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
    })
}

/// The eight folders with the most bytes changed.
fn hot_folders(by_folder: HashMap<String, (String, u64, usize)>) -> Vec<HotSubfolder> {
    let mut hot_folders: Vec<HotSubfolder> = by_folder
        .into_values()
        .map(|(path, bytes_changed, files_changed)| {
            let name = Path::new(&path)
                .file_name()
                .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
            HotSubfolder {
                path,
                name,
                bytes_changed,
                files_changed,
            }
        })
        .collect();
    hot_folders.sort_by(|a, b| {
        b.bytes_changed
            .cmp(&a.bytes_changed)
            .then_with(|| b.files_changed.cmp(&a.files_changed))
    });
    hot_folders.truncate(8);
    hot_folders
}

/// The latest events of the flight recorder in the folder or below it, sized as they are now.
fn live_events(root_lower: &str) -> Vec<LiveFsEvent> {
    let mut live_events: Vec<LiveFsEvent> = FLIGHT_RECORDER
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|ev| {
            // In the folder or below it: C:\foo, not C:\foobar.
            let path = ev.path.to_lowercase();
            path.strip_prefix(root_lower)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(['\\', '/']))
        })
        .take(100)
        .cloned()
        .collect();
    // Sized now, outside the lock: what's there now (what was deleted, nothing).
    for ev in live_events.iter_mut().filter(|ev| ev.kind != Change::Deleted) {
        if let Some(found) = fsx::stat(Path::new(&ev.path)) {
            (ev.size, ev.dir) = ((!found.dir).then_some(found.size), found.dir);
        }
    }
    live_events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_drive_keeps_the_separator_at_its_end() {
        for (root, first) in [
            (r"C:\", r"C:\"),
            ("C:/", r"C:\"),
            (r"\\?\C:\", r"\\?\C:\"),
            (r"C:\Users\", r"C:\Users"),
            (r"C:\Users", r"C:\Users"),
            (r"\\server\share\", r"\\server\share"),
        ] {
            assert_eq!(first_folder(Path::new(root)), first);
        }
    }

    #[test]
    fn scans_recent_modifications_and_hot_folders() {
        let dir = std::env::temp_dir().join(format!("glint-timeline-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("logs");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("app.log"), vec![b'x'; 4096]).unwrap();

        let report = build_timeline(&dir, 3_600_000, &AtomicBool::new(false)).unwrap();
        assert_eq!(report.total_files_changed, 1);
        assert_eq!(report.total_bytes_changed, 4096);
        assert_eq!(report.entries[0].name, "app.log");
        assert_eq!(report.hot_folders.len(), 1);

        let stopped = build_timeline(&dir, 3_600_000, &AtomicBool::new(true));
        assert!(matches!(stopped, Err(Error::Cancelled)));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
