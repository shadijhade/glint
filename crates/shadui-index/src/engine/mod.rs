//! The running index: a worker per NTFS drive (read the MFT or load the last snapshot, catch up with
//! the journal, then follow it), and the answers to the app's requests.

#![forbid(unsafe_code)]

use crate::history::History;
#[cfg(test)]
use crate::history::Paths;
use crate::proto::{UsageSummary, VolumeStatus};
use crate::tree::Tree;
use crate::volume;
use crate::win;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod follow;
mod log;
mod marks;
mod queries;
mod stop;
#[cfg(test)]
mod tests;
mod watch;

pub use log::Log;
pub use stop::Stop;

#[cfg(any(test, fuzzing))]
pub(crate) use marks::{encode_marks, read_marks, read_tags};
pub(crate) use queries::collect_hits;

/// What a search for a client that has gone ends with: the error a write to its pipe gets, which the pipe's
/// server says nothing of.
const ERROR_BROKEN_PIPE: i32 = windows::Win32::Foundation::ERROR_BROKEN_PIPE.0.cast_signed();

/// The wait after a panic. The same data can cause another one, and reading a whole drive takes a while.
const RETRY_AFTER_PANIC: Duration = Duration::from_mins(10);

/// Results per frame.
const BATCH: usize = 4096;

/// Even a search with no limit stops here: more than any list can show.
pub const MAX_HITS: usize = 500_000;

/// Drives and folders one search scans at most. Each is a pass over every name on its drive, so a request that
/// named thousands would keep the service busy for as long as they took. The rest are answered as not indexed, as
/// a drive still being read is, and the app has fd search them.
const MAX_TARGETS: usize = 64;

/// Disk-usage maps go at most this deep and hold at most this many items: far more than a screen
/// can show.
const MAX_USAGE_DEPTH: u32 = 32;

const MAX_USAGE_ITEMS: usize = 500_000;

/// Events a history request gets at most.
const MAX_HISTORY: usize = 10_000;

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// The day `ms` (Unix ms) falls on in this PC's time zone, counted from 1601: marks of what grew
/// are taken a day apart, as people count days.
fn local_day(ms: i64) -> i64 {
    let utc = ms * 10_000 + 116_444_736_000_000_000;
    win::local_file_time(utc).unwrap_or(utc) / 864_000_000_000
}

/// Whether the service reads the marks a record doesn't show (`far.rs`). On: the read opens each item by its file
/// reference on the drive (`OpenFileById`), never by a path. This service runs as LocalSystem, and an account that
/// can write a folder could swap part of a path for a link while the service looks, and so send it to open
/// somewhere else, another computer included; a reference walks no path, and a link is not followed.
const FAR_READS: bool = true;

/// Counts from several drives as one: names alike in any case are one, shown as first met; most used first, then
/// by name.
fn merged(counts: impl Iterator<Item = (String, u64)>) -> Vec<(String, u64)> {
    let mut all: HashMap<String, (String, u64)> = HashMap::new();
    for (name, count) in counts {
        all.entry(name.to_lowercase()).or_insert_with(|| (name, 0)).1 += count;
    }
    let mut out: Vec<(String, u64)> = all.into_values().collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    out
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

/// A map's frame, what its items held at a mark (when asked), and its summary.
type MapAnswer = (Vec<u8>, Option<Vec<u8>>, UsageSummary);

/// Why the index can't answer about a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FolderError {
    #[error("Not a folder on a local drive")]
    NotLocal,
    #[error("This drive isn't indexed")]
    DriveNotIndexed,
    #[error("This folder isn't in the index")]
    NotThere,
    #[error("Not a folder")]
    NotAFolder,
    #[error("Some marks here are still being read")]
    MarksPending,
}

/// One drive's index and how it's doing.
struct Slot {
    letter: char,
    tree: RwLock<Tree>,
    ready: AtomicBool,
    status: Mutex<VolumeStatus>,
    /// What was renamed, moved and deleted. Taken before the tree when both are.
    history: Mutex<History>,
    /// Whether the saved history was read (once: it outlives a new read of the disk).
    history_loaded: AtomicBool,
    /// The tree's counts, and when they were worked out.
    counted: Mutex<Option<(Instant, crate::tree::TreeStats)>>,
    /// True while `Engine::save` holds `tree.read()` so `far_round` skips taking `tree.write()`
    /// and does not cause `SRWLock` writer-starvation against concurrent queries.
    saving: AtomicBool,
    /// When a record the journal named couldn't be read and was last logged: one is logged per
    /// [`UNREADABLE_EVERY`] at most, as one that can't be read may be named again with every change.
    unreadable_logged: Mutex<Option<Instant>>,
}

/// How often a drive logs a record the journal named that couldn't be read.
const UNREADABLE_EVERY: Duration = Duration::from_secs(3600);

/// How long the tree's counts are given as they were: counting goes over every record under the tree's lock, and
/// the app asks for the status before searches with filters (and every second or so while a drive is read).
const COUNTED_FOR: Duration = Duration::from_secs(2);

impl Slot {
    fn new(letter: char, tree: Tree, ready: bool, status: VolumeStatus) -> Slot {
        Slot {
            letter,
            tree: RwLock::new(tree),
            ready: AtomicBool::new(ready),
            status: Mutex::new(status),
            history: Mutex::default(),
            history_loaded: AtomicBool::new(false),
            counted: Mutex::new(None),
            saving: AtomicBool::new(false),
            unreadable_logged: Mutex::new(None),
        }
    }

    /// Whether a record that couldn't be read is logged now: the first is, then one per `every`.
    fn unreadable_due(&self, every: Duration) -> bool {
        let mut last = self.unreadable_logged.lock().unwrap_or_else(PoisonError::into_inner);
        let due = last.is_none_or(|at| at.elapsed() >= every);
        if due {
            *last = Some(Instant::now());
        }
        due
    }

    /// The tree's counts, worked out again once they're [`COUNTED_FOR`] old.
    fn counts(&self) -> crate::tree::TreeStats {
        let mut counted = self.counted.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, stats)) = *counted
            && at.elapsed() < COUNTED_FOR
        {
            return stats;
        }
        let stats = self.tree.read().unwrap_or_else(PoisonError::into_inner).stats();
        *counted = Some((Instant::now(), stats));
        stats
    }
}

struct RequestGuard<'a>(&'a std::sync::atomic::AtomicUsize);

impl Drop for RequestGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

pub struct Engine {
    data: PathBuf,
    /// Index only these drives (for testing from a console); all fixed NTFS drives when None.
    only: Option<Vec<char>>,
    slots: RwLock<Vec<Arc<Slot>>>,
    stop: Stop,
    workers: Mutex<Vec<JoinHandle<()>>>,
    /// Number of interactive user requests currently running, so hourly recount/compaction defers
    /// until idle instead of blocking queries under an exclusive tree write lock.
    active_requests: std::sync::atomic::AtomicUsize,
    pub log: Log,
}

impl Engine {
    fn begin_request(&self) -> RequestGuard<'_> {
        self.active_requests.fetch_add(1, Ordering::Acquire);
        RequestGuard(&self.active_requests)
    }

    pub fn start(data: PathBuf, only: Option<Vec<char>>, echo: bool) -> Arc<Engine> {
        let made = fs::create_dir_all(&data);
        let log = Log::open(&data.join("service.log"), echo);
        if let Err(e) = made {
            log.line(&format!("couldn't create {}: {e}", data.display()));
        }
        let engine = Arc::new(Engine {
            data,
            only,
            slots: RwLock::default(),
            stop: Stop::default(),
            workers: Mutex::default(),
            active_requests: std::sync::atomic::AtomicUsize::new(0),
            log,
        });
        engine
            .log
            .line(&format!("starting {} {}", crate::SERVICE_NAME, crate::VERSION));
        engine.discover();
        // Drives can appear later (an external disk, a volume unlocked by BitLocker).
        let watcher = engine.clone();
        let handle = thread::spawn(move || {
            while !watcher.stop.sleep(Duration::from_secs(60)) {
                watcher.log.catch("looking for drives", || watcher.discover());
            }
        });
        engine
            .workers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(handle);
        // The marks a record doesn't show are read through the file system, on a thread no search waits for. It
        // is not one of `workers`, so `stop` doesn't wait for it either: another program can keep an open of its
        // own file waiting for as long as it likes (an oplock), and the service must still stop.
        if FAR_READS {
            let far = engine.clone();
            thread::spawn(move || {
                while !far.stop.is_set() {
                    let rest = match far.log.catch("reading marks", || far.far_round()) {
                        Some(0) => Duration::from_secs(1),
                        Some(_) => continue,
                        None => RETRY_AFTER_PANIC,
                    };
                    if far.stop.sleep(rest) {
                        break;
                    }
                }
            });
        }
        engine
    }

    /// One round of reading the far records (`far::drain`) of every ready drive: how many it took. No lock of the
    /// engine's is held while a drive is drained. Run by a thread of its own: see [`FAR_READS`].
    fn far_round(&self) -> usize {
        let slots = self.slots.read().unwrap_or_else(PoisonError::into_inner).clone();
        slots
            .iter()
            .filter(|s| s.ready.load(Ordering::SeqCst) && !s.saving.load(Ordering::Acquire))
            .map(|s| crate::far::drain(&s.tree, s.letter, &|| self.stop.is_set()))
            .sum()
    }

    /// An engine serving one ready drive from `tree`, with no workers: for tests.
    #[cfg(test)]
    pub(crate) fn with_tree(letter: char, tree: Tree) -> Arc<Engine> {
        let status = VolumeStatus {
            volume: format!("{letter}:"),
            state: "ready".into(),
            ..Default::default()
        };
        let slot = Arc::new(Slot::new(letter, tree, true, status));
        let log = Log {
            file: Mutex::new(None),
            echo: false,
        };
        Arc::new(Engine {
            data: PathBuf::new(),
            only: None,
            slots: RwLock::new(vec![slot]),
            stop: Stop::default(),
            workers: Mutex::default(),
            active_requests: std::sync::atomic::AtomicUsize::new(0),
            log,
        })
    }

    /// Feeds journal records to the history of the first drive, as following the journal does: for tests.
    ///
    /// # Panics
    ///
    /// If the engine has no drive, or a lock is poisoned.
    #[cfg(test)]
    pub(crate) fn feed_history(&self, records: &[crate::usn::UsnRecord]) {
        let slot = self.slots.read().unwrap()[0].clone();
        let mut history = slot.history.lock().unwrap();
        let tree = slot.tree.read().unwrap();
        let mut paths = Paths::new(&tree, slot.letter);
        paths.learn(records);
        history.feed(records, &mut paths);
    }

    /// Stops every worker; each saves its snapshot if anything changed since the last one.
    pub fn stop(&self) {
        self.stop.set();
        let workers = std::mem::take(&mut *self.workers.lock().unwrap_or_else(PoisonError::into_inner));
        for worker in workers {
            let _ = worker.join();
        }
        self.log.line("stopped");
    }

    fn discover(self: &Arc<Self>) {
        let drives = volume::fixed_indexed_drives();
        let mut slots = self.slots.write().unwrap_or_else(PoisonError::into_inner);
        for letter in drives {
            if self.stop.is_set()
                || self.only.as_ref().is_some_and(|only| !only.contains(&letter))
                || slots.iter().any(|s| s.letter == letter)
            {
                continue;
            }
            let status = VolumeStatus {
                volume: format!("{letter}:"),
                state: "scanning".into(),
                ..Default::default()
            };
            let slot = Arc::new(Slot::new(letter, Tree::default(), false, status));
            let (engine, its_slot) = (self.clone(), slot.clone());
            let worker = thread::Builder::new()
                .name(format!("index {letter}:"))
                .spawn(move || engine.worker(&its_slot));
            match worker {
                Ok(handle) => {
                    slots.push(slot);
                    self.workers.lock().unwrap_or_else(PoisonError::into_inner).push(handle);
                }
                // Windows wouldn't start a thread: the drive has no slot, so the next look for drives tries again.
                Err(e) => self.log.line(&format!("can't start the index of {letter}: {e}")),
            }
        }
    }
}
