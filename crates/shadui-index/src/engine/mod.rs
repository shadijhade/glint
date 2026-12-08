//! The running index: a worker per NTFS drive (read the MFT or load the last snapshot, catch up with
//! the journal, then follow it), and the answers to the app's requests.

use crate::growth::Growth;
use crate::history::{self, History, Paths};
use crate::proto::{UsageSummary, VolumeStatus};
use crate::snapshot::{self, Meta};
use crate::tree::{self, Marked, ROOT, Rec, Tree};
use crate::usn;
use crate::volume::{self, Journal, JournalError, Volume};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;

mod marks;
mod queries;
#[cfg(test)]
mod tests;

pub(crate) use marks::encode_marks;
use marks::{load_marks, load_tags, remove_stale_tags, write_marks};
#[cfg(any(test, fuzzing))]
pub(crate) use marks::{read_marks, read_tags};
pub(crate) use queries::collect_hits;

/// What a search for a client that has gone ends with: the error a write to its pipe gets, which the pipe's
/// server says nothing of.
const ERROR_BROKEN_PIPE: i32 = windows::Win32::Foundation::ERROR_BROKEN_PIPE.0.cast_signed();

/// How often a journal is checked where it can't be waited on (its watcher couldn't start, or failed).
const POLL: Duration = Duration::from_millis(250);

/// After the journal says it has something new, and between small batches of a trickle of changes, the index
/// lets them gather this long before it reads them: a burst is a few batches, not thousands.
const SETTLE: Duration = Duration::from_millis(5);

/// A batch of fewer records than this is a trickle: the next waits for `SETTLE`.
const SMALL_BATCH: usize = 64;

/// The longest an idle drive sleeps, so a day's change, a replaced journal and the like are noticed even if
/// the journal itself says nothing.
const IDLE_CHECK: Duration = Duration::from_mins(5);

/// After a scan, changes younger than this are read again: the disk's copy of the MFT can lag.
const SCAN_REPLAY: Duration = Duration::from_secs(120);

const SAVE_EVERY: Duration = Duration::from_mins(30);

const RECOUNT_EVERY: Duration = Duration::from_hours(1);

/// Maximum time hourly recount/compaction defers while interactive requests are active.
const MAX_RECOUNT_DEFER: Duration = Duration::from_mins(5);

const RETRY_AFTER: Duration = Duration::from_secs(30);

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

/// What a `Stop` holds: whether it was set, and which drives' watchers have something to say.
#[derive(Default)]
struct StopState {
    stopped: bool,
    /// One bit for each drive letter (`poke_bit`), set by that drive's watcher.
    pokes: u32,
}

/// What `Stop` shares with the threads that wake a sleeper (a drive's journal watcher).
#[derive(Default)]
pub struct StopShared {
    state: Mutex<StopState>,
    wake: Condvar,
}

/// Why `StopShared::wait_poke` returned.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Woken {
    Stopped,
    Poked,
    TimedOut,
}

/// The bit a drive's watcher pokes (0 for what isn't a letter: no watcher then).
fn poke_bit(letter: char) -> u32 {
    let letter = letter.to_ascii_uppercase();
    if letter.is_ascii_uppercase() {
        1 << (letter as u8 - b'A')
    } else {
        0
    }
}

impl StopShared {
    pub fn set(&self) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).stopped = true;
        self.wake.notify_all();
    }

    pub fn is_set(&self) -> bool {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).stopped
    }

    /// Sleeps up to `time`; true if it was stopped meanwhile.
    pub fn sleep(&self, time: Duration) -> bool {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        self.wake
            .wait_timeout_while(state, time, |s| !s.stopped)
            .unwrap_or_else(PoisonError::into_inner)
            .0
            .stopped
    }

    pub fn wait(&self) {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        drop(
            self.wake
                .wait_while(state, |s| !s.stopped)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }

    /// Sets `bit` and wakes whoever waits for it. A poke made before the wait begins is kept for it.
    fn poke(&self, bit: u32) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).pokes |= bit;
        self.wake.notify_all();
    }

    fn clear_poke(&self, bit: u32) {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).pokes &= !bit;
    }

    /// Sleeps until stopped, until `bit` is poked (which it takes), or until `time` has passed. Another
    /// drive's poke doesn't end it: the wait is only for its own bit.
    fn wait_poke(&self, bit: u32, time: Duration) -> Woken {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let mut state = self
            .wake
            .wait_timeout_while(state, time, |s| !s.stopped && s.pokes & bit == 0)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
        if state.stopped {
            Woken::Stopped
        } else if state.pokes & bit != 0 {
            state.pokes &= !bit;
            Woken::Poked
        } else {
            Woken::TimedOut
        }
    }
}

/// A stop signal that sleeping threads wake up for.
#[derive(Default)]
pub struct Stop {
    shared: Arc<StopShared>,
}

impl Stop {
    /// The signal, for a thread of its own to poke a sleeper with.
    fn shared(&self) -> Arc<StopShared> {
        self.shared.clone()
    }
}

impl std::ops::Deref for Stop {
    type Target = StopShared;
    fn deref(&self) -> &StopShared {
        &self.shared
    }
}

/// What a drive's change journal can be waited on with.
trait JournalWait: Send + Sync + 'static {
    /// Blocks until the journal has a record at or after `start` (an error ends the wait too).
    ///
    /// # Errors
    ///
    /// When the journal can't be read: it went away, its records at `start` were deleted, the volume left, or the
    /// wait was cancelled.
    fn wait(&self, start: i64, id: u64) -> io::Result<()>;
    /// Ends a wait in progress on another thread.
    fn cancel(&self);
}

impl JournalWait for volume::Waiter {
    fn wait(&self, start: i64, id: u64) -> io::Result<()> {
        let mut buf = [0u8; 16 << 10];
        volume::Waiter::wait(self, start, id, &mut buf).map(drop)
    }

    fn cancel(&self) {
        volume::Waiter::cancel(self);
    }
}

#[derive(Default)]
struct WatchState {
    /// Where to wait from (the journal's position and id), until the thread takes it up.
    arm: Option<(i64, u64)>,
    quit: bool,
    exited: bool,
    /// The wait ended with an error: the journal, or the drive, has a problem the index's own read will name.
    failed: bool,
}

struct WatchInner {
    source: Box<dyn JournalWait>,
    state: Mutex<WatchState>,
    cv: Condvar,
}

/// What `Watch::wait` ended with.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Idle {
    Stopped,
    /// The journal has something new (or something's wrong with it: reading it will say).
    Changed,
    TimedOut,
    /// The watcher can't go on: poll instead.
    Failed,
}

/// A thread that sits in a blocking read of the drive's change journal and pokes the index's thread when
/// the journal has something new, so a change shows at once and an idle drive costs no wakeups.
struct Watch {
    inner: Arc<WatchInner>,
    stop: Arc<StopShared>,
    bit: u32,
    /// The thread is waiting (or about to) from the position it was given.
    armed: bool,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    fn start(source: Box<dyn JournalWait>, stop: Arc<StopShared>, letter: char) -> Option<Watch> {
        let bit = poke_bit(letter);
        if bit == 0 {
            return None;
        }
        stop.clear_poke(bit);
        let inner = Arc::new(WatchInner {
            source,
            state: Mutex::default(),
            cv: Condvar::new(),
        });
        let (shared, poke) = (inner.clone(), stop.clone());
        let thread = thread::Builder::new()
            .name(format!("journal-watch-{letter}"))
            .spawn(move || {
                loop {
                    let (start, id) = {
                        let mut state = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
                        while state.arm.is_none() && !state.quit {
                            state = shared.cv.wait(state).unwrap_or_else(PoisonError::into_inner);
                        }
                        match state.arm.take() {
                            Some(arm) if !state.quit => arm,
                            _ => break,
                        }
                    };
                    let result = shared.source.wait(start, id);
                    let mut state = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
                    if state.quit {
                        break;
                    }
                    state.failed = result.is_err();
                    drop(state);
                    poke.poke(bit);
                }
                shared.state.lock().unwrap_or_else(PoisonError::into_inner).exited = true;
                shared.cv.notify_all();
            })
            .ok()?;
        Some(Watch {
            inner,
            stop,
            bit,
            armed: false,
            thread: Some(thread),
        })
    }

    /// Waits for the journal to have something past `cursor`, for the stop, or for `time` to pass.
    fn wait(&mut self, cursor: i64, journal: u64, time: Duration) -> Idle {
        if !self.armed {
            self.inner.state.lock().unwrap_or_else(PoisonError::into_inner).arm = Some((cursor, journal));
            self.inner.cv.notify_all();
            self.armed = true;
        }
        match self.stop.wait_poke(self.bit, time) {
            Woken::Stopped => Idle::Stopped,
            Woken::TimedOut => Idle::TimedOut,
            Woken::Poked => {
                self.armed = false;
                if self.inner.state.lock().unwrap_or_else(PoisonError::into_inner).failed {
                    Idle::Failed
                } else {
                    Idle::Changed
                }
            }
        }
    }
}

/// How long stopping a drive's watcher keeps cancelling its read before leaving the thread to end with the
/// process: the service's stop, and so its updates, must never hang on a driver that won't let a read go.
const WATCH_STOP_PATIENCE: Duration = Duration::from_secs(2);

impl Drop for Watch {
    fn drop(&mut self) {
        let mut state = self.inner.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.quit = true;
        // A cancel that comes before the thread has begun its read is lost: repeat it until the thread is gone.
        let started = Instant::now();
        while !state.exited && started.elapsed() < WATCH_STOP_PATIENCE {
            drop(state);
            self.inner.source.cancel();
            self.inner.cv.notify_all();
            state = self.inner.state.lock().unwrap_or_else(PoisonError::into_inner);
            if !state.exited {
                state = self
                    .inner
                    .cv
                    .wait_timeout(state, Duration::from_millis(5))
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
            }
        }
        let exited = state.exited;
        drop(state);
        if let Some(thread) = self.thread.take() {
            // A thread still in its read is left behind (it ends with the process) rather than joined forever.
            if exited {
                let _ = thread.join();
            }
        }
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// The day `ms` (Unix ms) falls on in this PC's time zone, counted from 1601: marks of what grew
/// are taken a day apart, as people count days.
fn local_day(ms: i64) -> i64 {
    let utc = ms * 10_000 + 116_444_736_000_000_000;
    let [l0, l1, l2, l3, h0, h1, h2, h3] = utc.to_le_bytes();
    let at = FILETIME {
        dwLowDateTime: u32::from_le_bytes([l0, l1, l2, l3]),
        dwHighDateTime: u32::from_le_bytes([h0, h1, h2, h3]),
    };
    let mut local = FILETIME::default();
    // SAFETY: the call reads one local structure and writes another.
    let local = match unsafe { FileTimeToLocalFileTime(&raw const at, &raw mut local) } {
        Ok(()) => i64::from(local.dwHighDateTime) << 32 | i64::from(local.dwLowDateTime),
        Err(_) => utc,
    };
    local / 864_000_000_000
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

/// A line-per-event log in the data folder (and on the console when run there).
pub struct Log {
    file: Mutex<Option<fs::File>>,
    echo: bool,
}

impl Log {
    pub fn open(path: &Path, echo: bool) -> Log {
        // Start over past 1 MiB, so it never grows unbounded.
        let restarted = if fs::metadata(path).is_ok_and(|m| m.len() > 1 << 20) {
            fs::rename(path, path.with_extension("old.log"))
        } else {
            Ok(())
        };
        let opened = fs::OpenOptions::new().create(true).append(true).open(path);
        let (file, unopened) = match opened {
            Ok(file) => (Some(file), None),
            Err(e) => (None, Some(e)),
        };
        let log = Log {
            file: Mutex::new(file),
            echo,
        };
        if let Err(e) = restarted {
            log.line(&format!("couldn't start a new log: {e}"));
        }
        if let Some(e) = unopened {
            log.line(&format!("couldn't open {}: {e}", path.display()));
        }
        log
    }

    pub fn line(&self, text: &str) {
        let secs = now_ms() / 1000;
        let (days, rest) = (secs / 86_400, secs % 86_400);
        let line = format!(
            "day {days} {:02}:{:02}:{:02} UTC  {text}\n",
            rest / 3600,
            rest / 60 % 60,
            rest % 60
        );
        if self.echo {
            eprint!("{line}");
        }
        if let Some(file) = self.file.lock().unwrap_or_else(PoisonError::into_inner).as_mut()
            && let Err(e) = file.write_all(line.as_bytes())
            && self.echo
        {
            // The log can't report its own failure to the file.
            eprintln!("couldn't write the log: {e}");
        }
    }

    /// Runs `work`. If it panics, this logs the panic and returns `None`, so the calling thread can continue.
    pub fn catch<T>(&self, what: &str, work: impl FnOnce() -> T) -> Option<T> {
        let panic = match catch_unwind(AssertUnwindSafe(work)) {
            Ok(done) => return Some(done),
            Err(panic) => panic,
        };
        let text = panic.downcast_ref::<&str>().copied();
        let text = text.or_else(|| panic.downcast_ref::<String>().map(String::as_str));
        self.line(&format!("{what} panicked: {}", text.unwrap_or("no message")));
        None
    }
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

/// A failed step of `Engine::follow` that did not stop it: what to try next.
fn retry(what: &str, e: &io::Error) -> Restart {
    Restart::Retry(format!("{what}: {e}"))
}

/// Where the journal replay starts, and where the index came from.
struct Start {
    cursor: i64,
    /// Only changes since this time (a Windows FILETIME) are reread: the index was just read from the disk.
    since: Option<i64>,
    source: &'static str,
}

/// What `Engine::keep_current` carries from one round to the next.
struct Upkeep {
    /// The journal position the index is current to.
    cursor: i64,
    /// Changes since the last snapshot.
    dirty: bool,
    /// Changes since the folder totals were last counted.
    recount_needed: bool,
    saved_at: Instant,
    counted_at: Instant,
    today: i64,
}

impl Upkeep {
    /// How long until the snapshot or the recount is due, whichever comes first.
    fn next_due(&self) -> Duration {
        let mut due = IDLE_CHECK;
        if self.recount_needed {
            let remaining = RECOUNT_EVERY.saturating_sub(self.counted_at.elapsed());
            due = due.min(if remaining.is_zero() {
                Duration::from_secs(2)
            } else {
                remaining
            });
        }
        if self.dirty {
            due = due.min(SAVE_EVERY.saturating_sub(self.saved_at.elapsed()));
        }
        due
    }
}

enum Restart {
    /// The journal can't bring the index up to date any more: read the MFT again now.
    Rescan(String),
    /// Something failed (the drive went away, a read error…): try again in a while.
    Retry(String),
    /// A panic, which can leave the index damaged: drop it, and try again after a longer wait.
    Panicked,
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

    fn worker(&self, slot: &Slot) {
        self.keep_following(slot, RETRY_AFTER_PANIC, |rescan| self.follow(slot, rescan));
    }

    /// Calls `follow` until the service stops, and again each time it fails. `follow` is told whether to read the
    /// drive again instead of loading its snapshot.
    fn keep_following(&self, slot: &Slot, after_panic: Duration, mut follow: impl FnMut(bool) -> Result<(), Restart>) {
        let mut rescan = false;
        let mut last_rescan: Option<Instant> = None;
        let mut panicked = false;
        while !self.stop.is_set() {
            let followed = self
                .log
                .catch(&format!("indexing {}:", slot.letter), || follow(rescan))
                .unwrap_or(Err(Restart::Panicked));
            let (why, wait) = match followed {
                Ok(()) => return,
                Err(Restart::Rescan(why)) => {
                    self.log.line(&format!("{}: {why}; reading the MFT again", slot.letter));
                    slot.ready.store(false, Ordering::SeqCst);
                    // A journal that keeps failing mustn't turn into back-to-back full reads of the disk.
                    if last_rescan.is_some_and(|at| at.elapsed() < Duration::from_secs(60))
                        && self.stop.sleep(RETRY_AFTER)
                    {
                        return;
                    }
                    (rescan, last_rescan) = (true, Some(Instant::now()));
                    continue;
                }
                Err(Restart::Retry(why)) => (why, RETRY_AFTER),
                Err(Restart::Panicked) => {
                    // The snapshot is tried first, because reading the drive again loses the record of what grew.
                    (rescan, panicked) = (panicked, true);
                    ("the index panicked (see service.log)".to_string(), after_panic)
                }
            };
            self.log
                .line(&format!("{}: {why}; trying again in {}s", slot.letter, wait.as_secs()));
            slot.ready.store(false, Ordering::SeqCst);
            *slot.tree.write().unwrap_or_else(PoisonError::into_inner) = Tree::default();
            {
                let mut status = slot.status.lock().unwrap_or_else(PoisonError::into_inner);
                status.state = "error".into();
                status.error = Some(why);
            }
            if self.stop.sleep(wait) {
                return;
            }
        }
    }

    /// Builds the drive's index and keeps it current until stopped.
    ///
    /// # Errors
    ///
    /// `Retry` when the drive, its change journal or the disk can't be read; `Rescan` when the journal no longer
    /// reaches back far enough to bring the index up to date.
    fn follow(&self, slot: &Slot, rescan: bool) -> Result<(), Restart> {
        let volume = Volume::open(slot.letter).map_err(|e| retry("can't open the drive", &e))?;
        let journal = self.open_journal(&volume, slot.letter)?;
        let path = self.snapshot_path(&volume, slot.letter);
        self.load_history(slot, &path.with_extension("hist"));
        let started = Instant::now();
        let Some(Start {
            mut cursor,
            since,
            source,
        }) = self.build_index(slot, &volume, &journal, &path, rescan, started)?
        else {
            return Ok(());
        };

        let mut page = vec![0u8; 1 << 20];
        // The index stands where the snapshot left off, or (read from the disk) where the journal was.
        let stands_at = if source == "snapshot" { cursor } else { journal.next_usn };
        self.catch_up_history(&volume, slot, &journal, stands_at, &mut page);
        let Some(replayed) = self.replay_journal(slot, &volume, &journal, &mut cursor, since, &mut page)? else {
            return Ok(());
        };
        self.mark_ready(slot, source, ms(started));

        let marked = Self::mark_day(slot);
        if source == "scan" {
            self.save(slot, &volume, &path, Self::meta(&volume, &journal, cursor));
        }
        // A snapshot the journal had to catch up gets saved again at the next chance.
        let upkeep = Upkeep {
            cursor,
            dirty: source == "snapshot" && (replayed > 0 || marked),
            recount_needed: source == "snapshot" && replayed > 0,
            saved_at: Instant::now(),
            counted_at: Instant::now(),
            today: local_day(now_ms()),
        };
        self.keep_current(slot, &volume, &journal, &path, upkeep, &mut page)
    }

    /// The drive's change journal, turned on if it was off.
    ///
    /// # Errors
    ///
    /// `Retry` when the journal can't be read or turned on, or is still missing after it was turned on.
    fn open_journal(&self, volume: &Volume, letter: char) -> Result<Journal, Restart> {
        let read = || volume.journal().map_err(|e| retry("can't read the change journal", &e));
        if let Some(journal) = read()? {
            return Ok(journal);
        }
        volume
            .create_journal()
            .map_err(|e| retry("can't turn the change journal on", &e))?;
        self.log.line(&format!("{letter}: turned the change journal on"));
        read()?.ok_or_else(|| Restart::Retry("no change journal".into()))
    }

    /// Where the drive's snapshot lives, moving an older one (named by serial alone) there.
    fn snapshot_path(&self, volume: &Volume, letter: char) -> PathBuf {
        // By serial and letter: a cloned disk next to its original has the same serial (and journal).
        let path = self.data.join(format!("{:016X}-{letter}.idx", volume.serial));
        let legacy = self.data.join(format!("{:016X}.idx", volume.serial));
        if !path.exists()
            && legacy.exists()
            && let Err(e) = fs::rename(&legacy, &path)
        {
            self.log.line(&format!(
                "{letter}: couldn't move the old snapshot to {}: {e}",
                path.display()
            ));
        }
        path
    }

    /// What was renamed, moved and deleted: read once, then kept across new reads of the disk.
    fn load_history(&self, slot: &Slot, history_path: &Path) {
        if slot.history_loaded.swap(true, Ordering::SeqCst) {
            return;
        }
        match history::load(history_path) {
            Ok(saved) => *slot.history.lock().unwrap_or_else(PoisonError::into_inner) = saved,
            Err(e) if history_path.exists() => self.log.line(&format!("{}: history unusable ({e})", slot.letter)),
            Err(_) => {}
        }
    }

    /// Puts the drive's index in the slot, from its snapshot or by reading the disk. `None` when
    /// stopped while reading.
    ///
    /// # Errors
    ///
    /// `Retry` when the disk can't be read.
    fn build_index(
        &self,
        slot: &Slot,
        volume: &Volume,
        journal: &Journal,
        path: &Path,
        rescan: bool,
        started: Instant,
    ) -> Result<Option<Start>, Restart> {
        // What grew carries over a new read of the disk (as far as it can): from the index read last,
        // or the snapshot the journal no longer reaches.
        let (saved, mut growth) = if rescan {
            (
                None,
                std::mem::take(&mut slot.tree.write().unwrap_or_else(PoisonError::into_inner).growth),
            )
        } else {
            self.load(slot.letter, path, volume, journal)
        };
        if let Some((tree, meta)) = saved {
            *slot.tree.write().unwrap_or_else(PoisonError::into_inner) = tree;
            return Ok(Some(Start {
                cursor: meta.next_usn,
                since: None,
                source: "snapshot",
            }));
        }
        *slot.status.lock().unwrap_or_else(PoisonError::into_inner) = VolumeStatus {
            volume: format!("{}:", slot.letter),
            state: "scanning".into(),
            ..Default::default()
        };
        let since =
            (now_ms() - i64::try_from(SCAN_REPLAY.as_millis()).unwrap_or(i64::MAX)) * 10_000 + 116_444_736_000_000_000;
        let progress = |done: u64, total: u64| {
            let mut status = slot.status.lock().unwrap_or_else(PoisonError::into_inner);
            (status.progress, status.progress_total) = (done, total);
            !self.stop.is_set()
        };
        let what = if volume.is_refs() { "the folders" } else { "the MFT" };
        let mut tree = match volume.scan(&progress) {
            Ok(tree) => tree,
            Err(_) if self.stop.is_set() => return Ok(None),
            Err(e) => return Err(retry(&format!("can't read {what}"), &e)),
        };
        self.log
            .line(&format!("{}: read {what} in {:.0} ms", slot.letter, ms(started)));
        // Records may hold other folders now than the notes say: folders compare from now on.
        if growth.tracking() {
            growth.restart(now_ms(), tree.rec(ROOT).map_or(0, Rec::size));
        }
        tree.growth = std::mem::take(&mut growth);
        *slot.tree.write().unwrap_or_else(PoisonError::into_inner) = tree;
        // The whole journal is replayed, but only recent changes are reread.
        Ok(Some(Start {
            cursor: journal.first_usn,
            since: Some(since),
            source: "scan",
        }))
    }

    /// Applies the journal up to its end. Returns how many records it read, or `None` when stopped.
    ///
    /// # Errors
    ///
    /// `Rescan` when the journal no longer reaches back far enough, and `Retry` when it can't be read.
    fn replay_journal(
        &self,
        slot: &Slot,
        volume: &Volume,
        journal: &Journal,
        cursor: &mut i64,
        since: Option<i64>,
        page: &mut [u8],
    ) -> Result<Option<usize>, Restart> {
        let mut replayed = 0;
        loop {
            let read = match self.apply(volume, slot, cursor, journal.id, since, page) {
                // A busy drive's journal can drop its oldest records while the drive is read. What's
                // left is enough if it still reaches back to where the journal was when the read
                // began: every change the read could have missed comes after that.
                Err(Restart::Rescan(why)) if since.is_some() => match volume.journal() {
                    Ok(Some(now))
                        if now.id == journal.id && now.first_usn > *cursor && now.first_usn <= journal.next_usn =>
                    {
                        *cursor = now.first_usn;
                        continue;
                    }
                    _ => return Err(Restart::Rescan(why)),
                },
                read => read?,
            };
            if read == 0 {
                return Ok(Some(replayed));
            }
            replayed += read;
            if self.stop.is_set() {
                return Ok(None);
            }
        }
    }

    /// Marks the drive ready and logs what the index holds.
    fn mark_ready(&self, slot: &Slot, source: &str, build_ms: f64) {
        {
            let mut status = slot.status.lock().unwrap_or_else(PoisonError::into_inner);
            status.state = "ready".into();
            status.source = source.into();
            status.build_ms = build_ms;
            status.error = None;
            status.progress = status.progress_total;
        }
        slot.ready.store(true, Ordering::SeqCst);
        let stats = slot.tree.read().unwrap_or_else(PoisonError::into_inner).stats();
        self.log.line(&format!(
            "{}: ready from {source} in {build_ms:.0} ms: {} files, {} folders, {} MB in memory",
            slot.letter,
            stats.files,
            stats.folders,
            stats.memory >> 20
        ));
    }

    /// What a snapshot of the index at `cursor` records about it.
    fn meta(volume: &Volume, journal: &Journal, cursor: i64) -> Meta {
        Meta {
            volume_serial: volume.serial,
            journal_id: journal.id,
            next_usn: cursor,
            saved_at: now_ms(),
        }
    }

    /// Applies the journal as it grows, saves the snapshot now and then, and recounts folder totals,
    /// until stopped.
    ///
    /// # Errors
    ///
    /// `Rescan` when the journal no longer reaches back far enough, and `Retry` when it can't be read.
    fn keep_current(
        &self,
        slot: &Slot,
        volume: &Volume,
        journal: &Journal,
        path: &Path,
        mut up: Upkeep,
        page: &mut [u8],
    ) -> Result<(), Restart> {
        // A thread that waits in the journal for what's new: none (polling instead) if it can't start.
        let mut watch = volume
            .waiter()
            .ok()
            .and_then(|w| Watch::start(Box::new(w), self.stop.shared(), slot.letter));
        loop {
            if self.stop.is_set() {
                if up.dirty {
                    self.save(slot, volume, path, Self::meta(volume, journal, up.cursor));
                }
                return Ok(());
            }
            let read = self.apply(volume, slot, &mut up.cursor, journal.id, None, page)?;
            if read > 0 {
                up.dirty = true;
                up.recount_needed = true;
                if read < SMALL_BATCH {
                    self.stop.sleep(SETTLE);
                }
                continue;
            }
            if local_day(now_ms()) != up.today {
                up.dirty |= Self::mark_day(slot);
                up.today = local_day(now_ms());
            }
            if up.dirty && up.saved_at.elapsed() > SAVE_EVERY {
                self.save(slot, volume, path, Self::meta(volume, journal, up.cursor));
                (up.dirty, up.saved_at) = (false, Instant::now());
            }
            if up.recount_needed && up.counted_at.elapsed() > RECOUNT_EVERY {
                self.recount_if_idle(slot, &mut up);
            }
            let Some(watching) = watch.as_mut() else {
                self.stop.sleep(POLL);
                continue;
            };
            // Asleep until the journal has something, or until something else is due.
            match watching.wait(up.cursor, journal.id, up.next_due().max(Duration::from_secs(1))) {
                Idle::Changed => {
                    self.stop.sleep(SETTLE);
                }
                Idle::Failed => watch = None,
                Idle::Stopped | Idle::TimedOut => {}
            }
        }
    }

    /// Recounts the folder totals (and compacts the tree if it needs it), unless requests are being
    /// served and the recount has not waited too long already.
    fn recount_if_idle(&self, slot: &Slot, up: &mut Upkeep) {
        let busy = self.active_requests.load(Ordering::Acquire) > 0;
        if busy && up.counted_at.elapsed() <= RECOUNT_EVERY + MAX_RECOUNT_DEFER {
            return;
        }
        let needs_compact = {
            let mut tree = slot.tree.write().unwrap_or_else(PoisonError::into_inner);
            tree.recompute_totals();
            tree.needs_compact()
        };
        if needs_compact && !self.stop.is_set() {
            if self.active_requests.load(Ordering::Acquire) > 0 {
                let _ = self.stop.sleep(Duration::from_millis(50));
            }
            if !self.stop.is_set() {
                slot.tree
                    .write()
                    .unwrap_or_else(PoisonError::into_inner)
                    .maybe_compact();
            }
        }
        up.recount_needed = false;
        up.counted_at = Instant::now();
    }

    /// The last snapshot, if the journal still reaches back to where it left off; otherwise what grew,
    /// as it says (a snapshot of this drive's).
    fn load(&self, letter: char, path: &Path, volume: &Volume, journal: &Journal) -> (Option<(Tree, Meta)>, Growth) {
        let started = Instant::now();
        let (tree, meta) = match snapshot::load(path) {
            Ok(loaded) => loaded,
            Err(e) => {
                if path.exists() {
                    self.log.line(&format!("{letter}: snapshot unusable ({e})"));
                }
                return (None, Growth::default());
            }
        };
        if meta.volume_serial != volume.serial {
            self.log.line(&format!("{letter}: the snapshot is of another drive"));
            return (None, Growth::default());
        }
        if meta.journal_id != journal.id || meta.next_usn < journal.first_usn || meta.next_usn > journal.next_usn {
            self.log
                .line(&format!("{letter}: the journal no longer reaches back to the snapshot"));
            return (None, tree.growth);
        }
        // A ReFS snapshot goes with the record numbers its file ids were given.
        if !volume.load_ids(&path.with_extension("ids")) {
            self.log
                .line(&format!("{letter}: the snapshot's record numbers are missing"));
            return (None, tree.growth);
        }
        let mut tree = tree;
        // Marks are kept beside the snapshot (a snapshot from before them has none: they come back
        // as their files change, or at the next read of the disk). 0.16 kept only tags, in `.tags`.
        let marks = path.with_extension("marks");
        (tree.marks, tree.far) = if marks.exists() {
            load_marks(&marks)
        } else {
            let old = load_tags(&path.with_extension("tags"));
            let marks = old
                .into_iter()
                .map(|(n, tags)| {
                    (
                        n,
                        Marked {
                            tags,
                            ..Default::default()
                        },
                    )
                })
                .collect();
            (marks, HashSet::new())
        };
        self.log
            .line(&format!("{letter}: loaded the snapshot in {:.0} ms", ms(started)));
        (Some((tree, meta)), Growth::default())
    }

    /// Takes the day's mark for what grew, unless one was taken today already. True if it did.
    fn mark_day(slot: &Slot) -> bool {
        let now = now_ms();
        let mut tree = slot.tree.write().unwrap_or_else(PoisonError::into_inner);
        if tree.growth.last().is_some_and(|m| local_day(m.at) == local_day(now)) {
            return false;
        }
        let total = tree.rec(ROOT).map_or(0, Rec::size);
        tree.growth.mark(now, total);
        true
    }

    fn save(&self, slot: &Slot, volume: &Volume, path: &Path, meta: Meta) {
        struct ClearSaving<'a>(&'a AtomicBool);
        impl Drop for ClearSaving<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let started = Instant::now();
        if let Err(e) = volume.save_ids(&path.with_extension("ids")) {
            self.log
                .line(&format!("{}: couldn't save the record numbers: {e}", slot.letter));
        }
        slot.saving.store(true, Ordering::Release);
        let saving = ClearSaving(&slot.saving);
        // Serialize marks and snapshot bytes under the tree's read lock, then flush/rename off-lock so journal
        // writes and searches queued behind them don't wait on disk I/O.
        let (marks_bytes, written) = {
            let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
            let marks = encode_marks(&tree.marks, &tree.far);
            let written = snapshot::write(path, &tree, &meta);
            (marks, written)
        };
        drop(saving);
        let marks_path = path.with_extension("marks");
        match write_marks(&marks_path, &marks_bytes) {
            Ok(()) => {
                if let Err(e) = remove_stale_tags(&marks_path) {
                    self.log
                        .line(&format!("{}: couldn't remove the old tags file: {e}", slot.letter));
                }
            }
            Err(e) => self.log.line(&format!("{}: couldn't save the marks: {e}", slot.letter)),
        }
        let saved = written.and_then(snapshot::Written::finish);
        match saved {
            Ok(()) => self
                .log
                .line(&format!("{}: saved the snapshot in {:.0} ms", slot.letter, ms(started))),
            Err(e) => self
                .log
                .line(&format!("{}: couldn't save the snapshot: {e}", slot.letter)),
        }
        let hist_bytes = {
            let history = slot.history.lock().unwrap_or_else(PoisonError::into_inner);
            history::encode(&history)
        };
        if let Err(e) = history::write_encoded(&path.with_extension("hist"), &hist_bytes) {
            self.log
                .line(&format!("{}: couldn't save the history: {e}", slot.letter));
        }
    }

    /// Brings what was renamed, moved and deleted up to where the index stands (`to`), when it's
    /// behind: none kept yet (or by a service from before it), or kept less often than the index.
    /// The journal's records from where it left off (its last 256 MB at most) are read twice: first
    /// for how the folders stood before them, then for what happened.
    fn catch_up_history(&self, volume: &Volume, slot: &Slot, journal: &Journal, to: i64, page: &mut [u8]) {
        let mut history = slot.history.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = if history.journal == journal.id {
            history.next_usn
        } else {
            0
        };
        // Reads start at a record (where history or the journal starts); a journal made far bigger
        // than Windows' 32 MB is told for its last 256 MB.
        let from = kept.max(journal.first_usn);
        let oldest = to - (256 << 20);
        if from < to {
            let started = Instant::now();
            let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
            let mut paths = Paths::new(&tree, slot.letter);
            let mut read = 0;
            for learning in [true, false] {
                let mut cursor = from;
                while cursor < to {
                    let Ok(len) = volume.read_journal(cursor, journal.id, page) else {
                        break;
                    };
                    let Some((next, records)) = usn::parse_page(&page[..len]) else {
                        break;
                    };
                    let end = records.partition_point(|r| r.usn < to);
                    let start = records[..end].partition_point(|r| r.usn < oldest);
                    if learning {
                        paths.learn(&records[start..end]);
                    } else {
                        history.feed(&records[start..end], &mut paths);
                        read += end - start;
                    }
                    if end < records.len() || records.is_empty() {
                        break;
                    }
                    cursor = next;
                }
            }
            self.log.line(&format!(
                "{}: read {read} journal records for history in {:.0} ms: {} events kept",
                slot.letter,
                ms(started),
                history.len()
            ));
        }
        history.journal = journal.id;
        history.next_usn = history.next_usn.max(to);
    }

    /// Reads the next page of the journal and brings every record it touched up to date. Returns
    /// how many journal records it read: 0 once caught up.
    ///
    /// # Errors
    ///
    /// `Rescan` when the journal no longer reaches back to `cursor`, and `Retry` when it can't be read.
    fn apply(
        &self,
        volume: &Volume,
        slot: &Slot,
        cursor: &mut i64,
        journal: u64,
        since: Option<i64>,
        page: &mut [u8],
    ) -> Result<usize, Restart> {
        let len = volume.read_journal(*cursor, journal, page).map_err(|e| match e {
            JournalError::Lost => Restart::Rescan("the change journal no longer goes back far enough".into()),
            JournalError::Io(e) => Restart::Retry(format!("can't read the change journal: {e}")),
        })?;
        let Some((next, records)) = usn::parse_page(&page[..len]) else {
            return Ok(0);
        };
        if records.is_empty() {
            *cursor = next.max(*cursor);
            return Ok(0);
        }
        // What was renamed, moved or deleted is told before the index takes the changes in, while it
        // still names folders as they were.
        {
            let mut history = slot.history.lock().unwrap_or_else(PoisonError::into_inner);
            if history.journal == journal {
                let fresh = records.partition_point(|r| r.usn < history.next_usn);
                if fresh < records.len() {
                    let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                    let mut paths = Paths::new(&tree, slot.letter);
                    paths.learn(&records[fresh..]);
                    history.feed(&records[fresh..], &mut paths);
                }
                history.next_usn = history.next_usn.max(next);
            }
        }
        // Read what each record holds now before taking the lock, so searches don't wait on the disk.
        // A record that can't be read right now is left as it is.
        let mut unreadable = None;
        let states = tree::parents_first(
            usn::touched(&records, since)
                .into_iter()
                .filter_map(|n| match volume.record_state(n) {
                    Ok(state) => Some((n, state)),
                    Err(e) => {
                        unreadable.get_or_insert((n, e));
                        None
                    }
                })
                .collect(),
        );
        if let Some((number, e)) = unreadable
            && slot.unreadable_due(UNREADABLE_EVERY)
        {
            self.log.line(&format!(
                "{}: can't read {}, left as it was: {e} (others aren't logged for an hour)",
                slot.letter,
                volume.record_label(number)
            ));
        }
        if !states.is_empty() {
            let mut tree = slot.tree.write().unwrap_or_else(PoisonError::into_inner);
            for (number, state) in &states {
                match state {
                    Some(state) => tree.set_record(*number, state),
                    None => tree.remove_record(*number),
                }
            }
            slot.status.lock().unwrap_or_else(PoisonError::into_inner).updated = now_ms();
        }
        *cursor = next;
        Ok(records.len())
    }
}
