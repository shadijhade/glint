//! Filesystem "Time Machine" and live Flight Recorder.
//!
//! 1. Maintains a bounded in-memory ring buffer (`MAX_LIVE_EVENTS = 500`) of real-time filesystem
//!    events (`created`, `modified`, `deleted`) captured from `ReadDirectoryChangesW` (`notify`).
//! 2. Lists the files modified below a folder within a chosen time horizon (e.g. last 15m, 1h, 24h, 7d), newest
//!    first, and ranks its subfolders by the bytes changed in them. When the instant search service covers the
//!    folder, one query to its index gives the files (`from_index`); otherwise the folder is walked with
//!    `fsx::read_dir` (`FindFirstFileExW`). Both skip the same folders (`SKIPPED_FOLDERS`) and links.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::{fsx, said};
use glint_index::client::{self, Cancel, Event};
use glint_index::proto::{Hit, SearchAnswer, SearchMatching, SearchRequest};
use glint_model::english;
use glint_model::format::now_ms;
use glint_model::paths::into_text;
use std::collections::{HashMap, VecDeque};
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::Instant;

const MAX_LIVE_EVENTS: usize = 500;
/// The walk reads no further folder once it has looked at this many files.
const MAX_SCAN_FILES: usize = 150_000;
const MAX_TIMELINE_ITEMS: usize = 400;
/// The hot folders a report shows.
const HOT_FOLDERS_SHOWN: usize = 8;
/// Folders the tally keeps while counting: several times what a report shows, so a folder still changing can
/// overtake one that stopped.
const TALLIED_FOLDERS: usize = 8 * HOT_FOLDERS_SHOWN;
/// The shortest time window, one minute.
const MIN_WINDOW_MS: i64 = 60_000;
const HOUR_MS: u64 = 3_600_000;
/// The times, in hours, in which the index looks for the last change where a shorter window has none: a month, a year and
/// twenty.
const LOOKS_BACK: [u64; 3] = [30 * 24, 365 * 24, 20 * 365 * 24];
/// The most files the index sends of such a time. Where more changed in it, the half nearer to now is looked in first.
const SENT_LOOKING_BACK: usize = 10_000;
/// `FILE_ATTRIBUTE_REPARSE_POINT`, set on links and on cloud files' placeholders (`fsx::read_dir` clears it on
/// placeholders).
const REPARSE_POINT: u32 = 0x0400;
/// Folders left out at any depth, by the walk and from the index's hits alike, which are Git's store and the two
/// that Windows keeps on every drive. A file with one of these names still counts.
const SKIPPED_FOLDERS: [&str; 3] = [".git", "$recycle.bin", "system volume information"];

/// What happened to a file or folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// The file or folder appeared.
    Created,
    /// Its content or attributes changed.
    Modified,
    /// It was removed.
    Deleted,
}

/// A change the folder watchers saw while Glint ran.
#[derive(Clone, Debug)]
pub struct LiveFsEvent {
    /// The path the change happened at.
    pub path: String,
    /// The last part of `path`.
    pub name: String,
    /// What happened.
    pub kind: Change,
    /// When it happened, in ms since 1970.
    pub timestamp_ms: i64,
    /// The size in bytes as it is now. None until it is sized, and for a deleted item.
    pub size: Option<u64>,
    /// Whether it is a folder.
    pub dir: bool,
}

/// A file changed within the report's window.
#[derive(Clone, Debug)]
pub struct TimelineEntry {
    /// The file's path.
    pub path: String,
    /// The file's name.
    pub name: String,
    /// The folder it is in.
    pub folder: String,
    /// The file's size in bytes.
    pub size: u64,
    /// When it was last written, in ms since 1970.
    pub modified: i64,
}

/// A folder below the root that holds changed files.
#[derive(Clone, Debug)]
pub struct HotSubfolder {
    /// The folder's path.
    pub path: String,
    /// The folder's name.
    pub name: String,
    /// The size in bytes of the changed files in it and below it.
    pub bytes_changed: u64,
    /// The number of changed files in it and below it.
    pub files_changed: usize,
}

/// What changed below a folder within a time window.
#[derive(Clone, Debug)]
pub struct TimelineReport {
    /// The folder the report is for.
    pub root: String,
    /// How far back the report looks, in milliseconds.
    pub window_ms: i64,
    /// The changed files, newest first. At most a few hundred are kept, however much changed.
    pub entries: Vec<TimelineEntry>,
    /// The subfolders with the most changed bytes, most first.
    pub hot_folders: Vec<HotSubfolder>,
    /// The latest changes the folder watchers saw in the folder or below it, newest first.
    pub live_events: Vec<LiveFsEvent>,
    /// The bytes of all the changed files, not only those in `entries`.
    pub total_bytes_changed: u64,
    /// The number of all the changed files, not only those in `entries`.
    pub total_files_changed: usize,
    /// When the last change was, in ms since 1970, also where that is before the window. None when it isn't known: there
    /// is no file, or some may be missing.
    pub last_change: Option<i64>,
    /// How many files the report covers. For a walk, the files it looked at. From the index, every file below the
    /// folder by the service's count (those in the folders both leave out too), and never fewer than the hits sent.
    pub files_scanned: usize,
    /// Files may be missing, because the walk left folders unread once it had looked at `MAX_SCAN_FILES` files, or
    /// the service cut its answer at its result limit.
    pub stopped_early: bool,
    /// The report comes from the instant search index, not from a walk of the folder.
    pub from_index: bool,
    /// How long the report took, in milliseconds.
    pub elapsed_ms: f64,
}

/// The changes that every folder watcher in the app saw, newest first, kept for Recent changes to show.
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
    // few shown are sized when Recent changes opens (`live_events`).
    let mut log = FLIGHT_RECORDER.lock().unwrap_or_else(PoisonError::into_inner);
    for p in &event.paths {
        // Recent changes are the window's, which shows and matches them as text.
        let path_str = into_text(p);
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
        let name = p.file_name().map_or_else(|| path_str.clone(), into_text);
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
    /// The folder doesn't exist.
    #[error("{}", said(english!("This folder doesn't exist."), &[]))]
    NotFound,
    /// The folder can't be read.
    #[error("{}", fsx::describe(.0))]
    Folder(io::Error),
    /// A newer request or Stop came first.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// The cancel flag of the scan under way, if any. Process-wide, since [`cancel_timeline`] is given no handle
/// to the scan it stops. Each scan gets its own flag, so a new scan never resets an older one's.
static CANCEL: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);
/// Cancels the index search under way at once. That closes its pipe, so the service stops the search too.
/// Process-wide, as [`cancel_timeline`] is given no handle to the search either.
static INDEX_CANCEL: Mutex<Option<Arc<Cancel>>> = Mutex::new(None);

/// Closing Recent changes stops its scan.
pub fn cancel_timeline() {
    if let Some(cancel) = CANCEL.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        cancel.store(true, Ordering::Relaxed);
    }
    if let Some(index) = INDEX_CANCEL.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        index.cancel();
    }
}

/// Makes a cancel flag for a scan and puts it where [`cancel_timeline`] finds it.
fn begin_scan() -> Arc<AtomicBool> {
    let cancel = Arc::new(AtomicBool::new(false));
    *CANCEL.lock().unwrap_or_else(PoisonError::into_inner) = Some(cancel.clone());
    cancel
}

/// What changed below `root` within `window_ms`, on a thread of the engine's. The instant search index is used
/// when it covers the folder, and otherwise the folder is walked.
///
/// # Errors
///
/// [`Error::NotFound`] when `root` doesn't exist, [`Error::Folder`] when it can't be read, [`Error::Cancelled`] when
/// the scan is cancelled, and [`Error::Task`] when the task that runs it fails.
pub async fn scan_timeline(root: PathBuf, window_ms: i64) -> Result<TimelineReport, Error> {
    let cancel = begin_scan();
    let index = Arc::new(Cancel::default());
    *INDEX_CANCEL.lock().unwrap_or_else(PoisonError::into_inner) = Some(index.clone());
    spawn_blocking(move || timeline(&root, window_ms, &cancel, &index)).await?
}

/// What changed below `root` within `window_ms`, from the index when it covers the whole folder, and otherwise
/// from a walk of it.
///
/// # Errors
///
/// As [`walk`], and [`Error::Cancelled`] when `cancel` is set while the index is searched.
fn timeline(root: &Path, window_ms: i64, cancel: &AtomicBool, index: &Cancel) -> Result<TimelineReport, Error> {
    // A walk after the index couldn't answer reports the time the two took together.
    let start = Instant::now();
    let mut links = Links::default();
    let answered = from_index(
        root,
        window_ms,
        cancel,
        &Installed(index),
        &mut |folder: &str, name: &str| links.has(folder, name),
    )?;
    match answered {
        Some(report) => Ok(report),
        None => walk(root, window_ms, cancel, MAX_SCAN_FILES, start),
    }
}

/// The folder to start from, without a separator at its end. A drive's root keeps its own: `C:` alone is the drive's
/// current folder.
fn first_folder(root: &Path) -> String {
    into_text(first_path(root))
}

/// [`first_folder`] with every unit of its name, even an unpaired surrogate.
fn first_path(root: &Path) -> PathBuf {
    let (backslash, slash, colon) = (u16::from(b'\\'), u16::from(b'/'), u16::from(b':'));
    let mut units: Vec<u16> = root.as_os_str().encode_wide().collect();
    while units.last().is_some_and(|&unit| unit == backslash || unit == slash) {
        units.pop();
    }
    if units.last() == Some(&colon) {
        units.push(backslash);
    }
    OsString::from_wide(&units).into()
}

/// Lists what changed below `root` within `window_ms`, and the folders with the most change, by walking it. It reads
/// no further folder once it has looked at `cap` files, and its report counts its time from `start`.
///
/// # Errors
///
/// When `root` doesn't exist ([`Error::NotFound`]) or can't be read ([`Error::Folder`]), or `cancel` is set
/// ([`Error::Cancelled`]).
fn walk(root: &Path, window_ms: i64, cancel: &AtomicBool, cap: usize, start: Instant) -> Result<TimelineReport, Error> {
    if !root.exists() {
        return Err(Error::NotFound);
    }

    let cutoff = cutoff(window_ms);
    let first = first_folder(root);
    // Folders are entered by the names read; the report knows them as text.
    let mut queue = VecDeque::from([first_path(root)]);
    let mut is_root = true;
    let mut files_scanned = 0usize;
    let (mut stopped_early, mut left_out) = (false, false);
    let mut tally = Tally::default();

    while let Some(dir) = queue.pop_front() {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        // A folder once begun is read to its end, so the count can pass the cap with every folder read. The
        // report is cut short only when a folder is left unread.
        if files_scanned >= cap {
            stopped_early = true;
            break;
        }
        let list = match fsx::read_dir(&dir) {
            Ok(list) => list,
            // Without a folder further down the rest is still told. Without the one asked for there is nothing.
            Err(error) if is_root => return Err(Error::Folder(error)),
            Err(error) => {
                left_out |= error.kind() != io::ErrorKind::NotFound;
                continue;
            }
        };
        is_root = false;
        // The folder as text and in lowercase, once a file in it counts.
        let mut folder: Option<(String, String)> = None;
        for item in list {
            // Links (reparse points) aren't followed.
            if (item.attrs & REPARSE_POINT) != 0 {
                continue;
            }
            if item.dir {
                if !item.name.to_str().is_some_and(skipped_folder) {
                    queue.push_back(dir.join(&item.name));
                }
            } else {
                files_scanned += 1;
                tally.saw(item.modified);
                if item.modified >= cutoff {
                    let (text, key) = folder.get_or_insert_with(|| {
                        let text = into_text(dir.clone());
                        let key = text.to_lowercase();
                        (text, key)
                    });
                    tally.add(key, text, into_text(item.name), item.size, item.modified);
                }
            }
        }
    }

    if left_out {
        // A folder that can't be read may hold a later one.
        tally.last_change = None;
    }
    let looked = Looked {
        files: files_scanned,
        stopped_early,
        from_index: false,
    };
    Ok(tally.report(root, &first, window_ms, looked, start))
}

/// The totals, each folder's share and the newest of the files changed within the window, from the walk or the
/// index's hits.
#[derive(Default)]
struct Tally {
    entries: Vec<TimelineEntry>,
    /// By lowercase folder, the folder as found and the bytes and files changed in it.
    by_folder: HashMap<String, (String, u64, usize)>,
    bytes: u64,
    files: usize,
    last_change: Option<i64>,
}

/// How a report's files were looked at.
#[derive(Clone, Copy)]
struct Looked {
    files: usize,
    stopped_early: bool,
    from_index: bool,
}

impl Tally {
    /// Remembers the newest of the times seen, whether the window holds it or not.
    fn saw(&mut self, modified: i64) {
        self.last_change = self.last_change.max(Some(modified));
    }

    /// Counts `name` in `folder`, a file changed within the window. `key` is the folder in lowercase.
    fn add(&mut self, key: &str, folder: &str, name: String, size: u64, modified: i64) {
        self.files += 1;
        self.bytes = self.bytes.saturating_add(size);
        let share = match self.by_folder.get_mut(key) {
            Some(share) => share,
            None => self
                .by_folder
                .entry(key.to_string())
                .or_insert_with(|| (folder.to_string(), 0, 0)),
        };
        share.1 = share.1.saturating_add(size);
        share.2 += 1;
        if self.by_folder.len() > TALLIED_FOLDERS {
            self.drop_least();
        }
        self.entries.push(TimelineEntry {
            path: child(folder, &name),
            name,
            folder: folder.to_string(),
            size,
            modified,
        });
        // Only the newest are shown, so only a few hundred are kept however much changed.
        if self.entries.len() >= 2 * MAX_TIMELINE_ITEMS {
            keep_newest(&mut self.entries);
        }
    }

    /// Drops the folder that ranks last once the tally is past its cap. The cap keeps several times the
    /// folders a report shows, so a dropped folder can't be one of them: more than that many rank above it,
    /// and the ones kept only grow.
    fn drop_least(&mut self) {
        let Some(key) = self
            .by_folder
            .iter()
            .max_by(|a, b| rank((&a.1.0, a.1.1, a.1.2), (&b.1.0, b.1.1, b.1.2)))
            .map(|(key, _)| key.clone())
        else {
            return;
        };
        self.by_folder.remove(&key);
    }

    /// The report for `root`, whose files are below `first`.
    fn report(mut self, root: &Path, first: &str, window_ms: i64, looked: Looked, start: Instant) -> TimelineReport {
        keep_newest(&mut self.entries);
        self.entries.sort_unstable_by(newest_first);
        TimelineReport {
            // The report is the window's, which holds paths as text.
            root: into_text(root),
            window_ms,
            entries: self.entries,
            hot_folders: hot_folders(self.by_folder),
            live_events: live_events(&first.trim_end_matches('\\').to_lowercase()),
            total_bytes_changed: self.bytes,
            total_files_changed: self.files,
            // A time of 0 is none.
            last_change: self.last_change.filter(|&at| at > 0 && !looked.stopped_early),
            files_scanned: looked.files,
            stopped_early: looked.stopped_early,
            from_index: looked.from_index,
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
        }
    }
}

/// Orders the newest first, then the bigger of files changed at the same moment, then by path. The walk and the
/// index give files in different orders, and the path puts both lists in the same order.
fn newest_first(a: &TimelineEntry, b: &TimelineEntry) -> std::cmp::Ordering {
    b.modified
        .cmp(&a.modified)
        .then_with(|| b.size.cmp(&a.size))
        .then_with(|| a.path.cmp(&b.path))
}

/// Cuts `entries` to the newest `MAX_TIMELINE_ITEMS`, in no particular order.
fn keep_newest(entries: &mut Vec<TimelineEntry>) {
    if entries.len() > MAX_TIMELINE_ITEMS {
        entries.select_nth_unstable_by(MAX_TIMELINE_ITEMS, newest_first);
        entries.truncate(MAX_TIMELINE_ITEMS);
    }
}

/// The eight folders with the most bytes changed.
fn hot_folders(by_folder: HashMap<String, (String, u64, usize)>) -> Vec<HotSubfolder> {
    let mut hot_folders: Vec<HotSubfolder> = by_folder
        .into_values()
        .map(|(path, bytes_changed, files_changed)| {
            let name = Path::new(&path)
                .file_name()
                .and_then(OsStr::to_str)
                .map_or_else(|| path.clone(), str::to_owned);
            HotSubfolder {
                path,
                name,
                bytes_changed,
                files_changed,
            }
        })
        .collect();
    hot_folders.sort_by(|a, b| {
        rank(
            (&a.path, a.bytes_changed, a.files_changed),
            (&b.path, b.bytes_changed, b.files_changed),
        )
    });
    hot_folders.truncate(HOT_FOLDERS_SHOWN);
    hot_folders
}

/// The order hot folders rank in, best first: most bytes changed, then most files, then by path.
fn rank(a: (&str, u64, usize), b: (&str, u64, usize)) -> std::cmp::Ordering {
    b.1.cmp(&a.1).then_with(|| b.2.cmp(&a.2)).then_with(|| a.0.cmp(b.0))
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

/// The instant search service, the one running on this PC or a stand-in in tests.
trait Service {
    /// Whether it runs and is no older than this app, so it supports every filter the query uses.
    fn current(&self) -> bool;

    /// How many files are below `folder`, all the way down. None when the index doesn't have the folder or its
    /// drive.
    fn files_below(&self, folder: &Path) -> Option<u64>;

    /// Runs `request`, handing each event to `on` until it returns false.
    ///
    /// # Errors
    ///
    /// When the service can't be reached, its pipe breaks, or it answers with an error.
    fn search(&self, request: &SearchRequest, on: &mut dyn FnMut(Event) -> bool) -> Result<(), client::Error>;
}

/// The service running on this PC. Its search ends at once when `cancel_timeline` cancels the `Cancel`.
struct Installed<'a>(&'a Cancel);

impl Service for Installed<'_> {
    fn current(&self) -> bool {
        crate::find::service_is_current()
    }

    fn files_below(&self, folder: &Path) -> Option<u64> {
        client::sizes_of(folder, true).ok()?.files
    }

    fn search(&self, request: &SearchRequest, on: &mut dyn FnMut(Event) -> bool) -> Result<(), client::Error> {
        client::search_until(request, self.0, on)
    }
}

/// What changed below `root` within `window_ms`, from the instant search index, by the walk's rules. One query gives it,
/// and where nothing changed, [`look_back`] asks for the last change.
/// None when the index can't cover the whole folder, which is then walked. That is when the folder isn't a plain one
/// on a drive letter (a share, a `\\?\` path, a place of Glint's own, a folder in an archive) or is a link, when the
/// service isn't running or is older than this app, when it doesn't index the drive or have the folder, and when
/// its answer fails part way. `linked(folder, name)` is true when the walk skips that name as a link
/// ([`Links::has`]).
///
/// Two kinds of files are counted here and not by a walk, on purpose. The first are those in folders this account
/// can't list, which the walk skips with everything below them. The service reads the drive as the system, and
/// Glint lists such folders from the index too (`index::listing`). The second are those below a folder that is a
/// reparse point of another kind than a link or a cloud file's placeholder (a projected file system's), which the
/// walk doesn't enter. The index holds both in their own folders, so counting them follows no link.
///
/// # Errors
///
/// [`Error::Cancelled`] when `cancel` is set.
fn from_index(
    root: &Path,
    window_ms: i64,
    cancel: &AtomicBool,
    service: &impl Service,
    linked: &mut impl FnMut(&str, &str) -> bool,
) -> Result<Option<TimelineReport>, Error> {
    let start = Instant::now();
    let first = first_folder(root);
    let Some(depth) = index_depth(&first) else {
        return Ok(None);
    };
    if !service.current() {
        return Ok(None);
    }
    let Some(files) = service.files_below(&first_path(root)) else {
        return Ok(None);
    };
    if is_linked_folder(&first, linked) {
        return Ok(None);
    }
    let (request, counts) = (index_request(&first, window_ms), cutoff(window_ms));
    let answer = Answer::new(&first, depth, counts);
    let Some((mut answer, limited)) = ask_index(service, &request, answer, cancel, linked)? else {
        return Ok(None);
    };
    if answer.tally.last_change.is_none() && !limited {
        answer.tally.last_change = look_back(service, &first, depth, window_ms, cancel, linked)?;
    }
    let looked = Looked {
        // The service's count of the files below a folder can come out a few short of the hits it sends, which
        // are all below the folder too.
        files: usize::try_from(files).unwrap_or(usize::MAX).max(answer.seen),
        stopped_early: limited,
        from_index: true,
    };
    Ok(Some(answer.tally.report(root, &first, window_ms, looked, start)))
}

/// When the last change below `first` was that the index knows of, where it has none within `window_ms`. None when it
/// has no file there, or too many of one hour.
///
/// # Errors
///
/// [`Error::Cancelled`] when `cancel` is set.
fn look_back(
    service: &impl Service,
    first: &str,
    depth: usize,
    window_ms: i64,
    cancel: &AtomicBool,
    linked: &mut impl FnMut(&str, &str) -> bool,
) -> Result<Option<i64>, Error> {
    // Nothing changed within so many hours. What is left are the times to look in, the nearest last.
    let mut without = window_ms.unsigned_abs() / HOUR_MS;
    let mut left: Vec<u64> = LOOKS_BACK.into_iter().rev().filter(|&hours| hours > without).collect();
    while let Some(within) = left.pop() {
        let half = (within - without) / 2;
        let request = SearchRequest {
            query: format!("file: dm:{within}h dm:>={without}h"),
            max_results: (half > 0).then_some(SENT_LOOKING_BACK),
            ..index_request(first, window_ms)
        };
        // Whatever is sent counts: only its newest is asked for.
        let answer = Answer::new(first, depth, 0);
        let Some((answer, limited)) = ask_index(service, &request, answer, cancel, linked)? else {
            break;
        };
        match (limited, answer.tally.last_change) {
            (true, _) if half > 0 => left.extend([within, without + half]),
            (true, _) => break,
            (false, None) => without = within,
            (false, last) => return Ok(last),
        }
    }
    Ok(None)
}

/// `answer` with what the index sends for `request`, and whether it cut that at its limit. None when it doesn't cover the
/// folder, or its answer fails part way.
///
/// # Errors
///
/// [`Error::Cancelled`] when `cancel` is set.
fn ask_index<'a>(
    service: &impl Service,
    request: &SearchRequest,
    mut answer: Answer<'a>,
    cancel: &AtomicBool,
    linked: &mut impl FnMut(&str, &str) -> bool,
) -> Result<Option<(Answer<'a>, bool)>, Error> {
    let (mut covered, mut done, mut limited) = (false, false, false);
    let ran = service.search(request, &mut |event| {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        match event {
            Event::Plan { indexed, .. } => {
                covered = !indexed.is_empty();
                covered
            }
            Event::Hits(hits) => {
                answer.add(hits, linked);
                true
            }
            Event::Done { limited: cut, .. } => {
                (done, limited) = (true, cut);
                true
            }
        }
    });
    if cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    let whole = ran.is_ok() && covered && done;
    Ok(whole.then_some((answer, limited)))
}

/// How many folders below its drive's root `first` is, when the index can cover it, as for any folder on a drive
/// letter (`C:\`, `D:\Work`). None for what only the walk reads, such as a share, a `\\?\` path, a place of
/// Glint's own or a folder in an archive.
fn index_depth(first: &str) -> Option<usize> {
    let on_drive = matches!(first.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic());
    if !on_drive || glint_model::paths::in_archive_path(first) {
        return None;
    }
    Some(first.split(['\\', '/']).skip(1).filter(|part| !part.is_empty()).count())
}

/// The search for the files below `folder` modified within `window_ms`. `dm:` counts whole hours, so it asks for an
/// hour more than the window holds (the service reads its clock a little after the cutoff was taken), and the hits
/// are cut to the window as the walk cuts files. The folders the walk skips are left out of the hits rather than by
/// the request's excludes, which leave out files of those names too (a worktree's `.git` file).
fn index_request(folder: &str, window_ms: i64) -> SearchRequest {
    let hours = window_ms.max(MIN_WINDOW_MS).unsigned_abs().div_ceil(HOUR_MS) + 1;
    SearchRequest {
        query: format!("file: dm:{hours}h"),
        roots: vec![folder.to_string()],
        // The walk counts hidden and system files too.
        hidden: true,
        exclude: Vec::new(),
        max_results: None,
        matching: SearchMatching::default(),
        answer: SearchAnswer::default(),
    }
}

/// Whether the walk treats the folder `first` as a link (a junction, a folder's symbolic link, a mount point). The
/// walk lists what the link points to, but the index has nothing below the link itself. A folder that `fsx::stat`
/// reports as plain isn't a link, and neither is a drive's root. For the rest, `linked` is asked with the folder's
/// parent.
fn is_linked_folder(first: &str, linked: &mut impl FnMut(&str, &str) -> bool) -> bool {
    if fsx::stat(Path::new(first)).is_some_and(|found| found.attrs & REPARSE_POINT == 0) {
        return false;
    }
    first
        .rsplit_once(['\\', '/'])
        .is_some_and(|(parent, name)| !name.is_empty() && linked(&first_folder(Path::new(parent)), name))
}

/// The index's answer for one folder, tallied as its hits arrive.
struct Answer<'a> {
    tally: Tally,
    /// The folder as it was given, which every path in the report starts with, as the walk's do.
    first: &'a str,
    /// How many folders below its drive's root `first` is.
    depth: usize,
    cutoff: i64,
    /// The hits the index sent, counted or not.
    seen: usize,
}

impl<'a> Answer<'a> {
    fn new(first: &'a str, depth: usize, cutoff: i64) -> Self {
        Self {
            tally: Tally::default(),
            first,
            depth,
            cutoff,
            seen: 0,
        }
    }

    /// Tallies the files among `hits` that the walk would count, which are those modified since the cutoff, in no
    /// folder it skips, and not links. `linked` is asked only about a file with the reparse-point attribute, which
    /// the index keeps on a cloud file's placeholder too.
    fn add(&mut self, hits: Vec<Hit>, linked: &mut impl FnMut(&str, &str) -> bool) {
        self.seen += hits.len();
        for hit in hits {
            if hit.dir || hit.modified < self.cutoff {
                continue;
            }
            let Some(below) = below_folder(&hit.path, self.depth) else {
                continue;
            };
            let (folders, name) = below.rsplit_once('\\').unwrap_or(("", below));
            if folders.split('\\').any(skipped_folder) {
                continue;
            }
            // Paths in hits use the on-disk spelling. The report's paths start with the folder as given, as the
            // walk's do.
            let folder = if folders.is_empty() {
                self.first.to_string()
            } else {
                child(self.first, folders)
            };
            if hit.attrs & REPARSE_POINT != 0 && linked(&folder, name) {
                continue;
            }
            self.tally.saw(hit.modified);
            self.tally.add(
                &folder.to_lowercase(),
                &folder,
                name.to_string(),
                hit.size,
                hit.modified,
            );
        }
    }
}

/// The part of a hit's path below the folder asked about, `depth` folders below the drive's root, such as
/// `logs\app.log` for `C:\Work\logs\app.log` and a depth of 1. None for a path that isn't below it.
fn below_folder(path: &str, depth: usize) -> Option<&str> {
    let mut rest = path.split_once('\\')?.1;
    for _ in 0..depth {
        rest = rest.split_once('\\')?.1;
    }
    (!rest.is_empty()).then_some(rest)
}

/// The links the walk skips, for checking the index's hits. These are the names in each folder that
/// `fsx::read_dir` lists with the reparse-point attribute, which it clears on a cloud file's placeholder. Each
/// folder is listed once.
#[derive(Default)]
struct Links(HashMap<String, Vec<String>>);

impl Links {
    /// Whether the walk skips `name` in `folder` as a link. Names are compared in lower case, as Windows compares
    /// them, because the root's own name comes as it was typed, in any case.
    fn has(&mut self, folder: &str, name: &str) -> bool {
        let name = name.to_lowercase();
        self.0
            .entry(folder.to_lowercase())
            .or_insert_with(|| {
                fsx::read_dir(Path::new(folder))
                    .map(|list| {
                        list.into_iter()
                            .filter(|item| item.attrs & REPARSE_POINT != 0)
                            // The index names its hits as text.
                            .map(|item| into_text(item.name).to_lowercase())
                            .collect()
                    })
                    .unwrap_or_default()
            })
            .contains(&name)
    }
}

/// `name` in `folder`, with one separator between them. A drive's root (`C:\`) already ends with one.
fn child(folder: &str, name: &str) -> String {
    if folder.ends_with(['\\', '/']) {
        format!("{folder}{name}")
    } else {
        format!("{folder}\\{name}")
    }
}

/// Whether a folder of this name is one of `SKIPPED_FOLDERS`.
fn skipped_folder(name: &str) -> bool {
    SKIPPED_FOLDERS.iter().any(|skipped| name.eq_ignore_ascii_case(skipped))
}

/// The oldest modification time a window of `window_ms` counts from now.
fn cutoff(window_ms: i64) -> i64 {
    now_ms().saturating_sub(window_ms.max(MIN_WINDOW_MS))
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const HOUR: i64 = 3_600_000;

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

    /// Bug: a folder that one may see but not open had "no files modified in this time window".
    #[test]
    fn a_closed_folder_is_said_and_one_further_down_is_left_out() {
        use crate::testing::icacls;
        let dir = std::env::temp_dir().join(format!("glint-timeline-closed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let closed = dir.join("closed");
        std::fs::create_dir_all(&closed).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        std::fs::write(closed.join("b.txt"), "b").unwrap();
        icacls(&closed, &["/deny", "*S-1-1-0:(RD)"]);
        let look = |dir: &Path| walk(dir, HOUR, &AtomicBool::new(false), MAX_SCAN_FILES, Instant::now());
        let (above, itself) = (look(&dir), look(&closed));
        icacls(&closed, &["/remove:d", "*S-1-1-0"]);
        std::fs::remove_dir_all(&dir).unwrap();
        let above = above.unwrap();
        assert_eq!(above.total_files_changed, 1);
        assert_eq!(above.last_change, None, "the closed folder may hold a later one");
        assert!(
            matches!(&itself, Err(Error::Folder(error)) if error.kind() == io::ErrorKind::PermissionDenied),
            "{itself:?}"
        );
    }

    #[test]
    fn scans_recent_modifications_and_hot_folders() {
        let dir = std::env::temp_dir().join(format!("glint-timeline-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sub = dir.join("logs");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("app.log"), vec![b'x'; 4096]).unwrap();

        let report = walk(&dir, 3_600_000, &AtomicBool::new(false), MAX_SCAN_FILES, Instant::now()).unwrap();
        assert_eq!(report.total_files_changed, 1);
        assert_eq!(report.total_bytes_changed, 4096);
        assert_eq!(report.entries[0].name, "app.log");
        assert_eq!(report.hot_folders.len(), 1);
        assert!(!report.from_index);

        let stopped = walk(&dir, 3_600_000, &AtomicBool::new(true), MAX_SCAN_FILES, Instant::now());
        assert!(matches!(stopped, Err(Error::Cancelled)));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_walk_tells_the_last_change_from_before_the_window_too() {
        let dir = std::env::temp_dir().join(format!("glint-timeline-last-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let look = |cap| walk(&dir, HOUR, &AtomicBool::new(false), cap, Instant::now()).unwrap();
        assert_eq!(look(MAX_SCAN_FILES).last_change, None, "there is no file");
        let days_ago = |days: i64| now_ms() / 1000 * 1000 - days * 24 * HOUR;
        for (name, days) in [("a.txt", 400), (r"sub\b.txt", 300)] {
            let file = std::fs::File::create(dir.join(name)).unwrap();
            let since_1970 = std::time::Duration::from_millis(days_ago(days).unsigned_abs());
            file.set_modified(std::time::UNIX_EPOCH + since_1970).unwrap();
        }
        let report = look(MAX_SCAN_FILES);
        assert_eq!(report.total_files_changed, 0);
        let about = |at: i64| (at - days_ago(300)).abs() < HOUR;
        assert!(report.last_change.is_some_and(about), "{:?}", report.last_change);
        // With the folder below left unread, another file may have changed later.
        assert_eq!(look(1).last_change, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_walk_enters_a_folder_whose_name_is_not_unicode() {
        let dir = std::env::temp_dir().join(format!("glint-timeline-surrogate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let units = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
        let folder = dir.join(OsString::from_wide(&[units("dir"), vec![0xDC00], units("x")].concat()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("inside.txt"), "inside").unwrap();

        let report = walk(&dir, HOUR, &AtomicBool::new(false), usize::MAX, Instant::now()).unwrap();
        assert_eq!(report.total_files_changed, 1);
        assert_eq!(report.entries[0].name, "inside.txt");
        assert_eq!(report.entries[0].folder, folder.to_string_lossy());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_walk_stops_early_only_when_it_leaves_a_folder_unread() {
        let dir = std::env::temp_dir().join(format!("glint-timeline-cap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["a.txt", "b.txt", "c.txt"] {
            std::fs::write(dir.join(name), "x").unwrap();
        }
        let looked = |cap| {
            let report = walk(&dir, HOUR, &AtomicBool::new(false), cap, Instant::now()).unwrap();
            (report.files_scanned, report.total_files_changed, report.stopped_early)
        };
        // One listing reads the whole folder, past the cap, and leaves nothing unread.
        assert_eq!(looked(2), (3, 3, false));

        std::fs::create_dir(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub").join("d.txt"), "x").unwrap();
        // The subfolder found on the way is left unread.
        assert_eq!(looked(2), (3, 3, true));
        assert_eq!(looked(4), (4, 4, false));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A hit for a file, its path in the on-disk spelling.
    fn hit(path: &str, size: u64, modified: i64) -> Hit {
        Hit {
            path: path.into(),
            dir: false,
            size,
            modified,
            attrs: 0x20,
            by: 0,
        }
    }

    /// The report for `first` from `hits`, with `cutoff` as the window's start.
    fn answered(
        first: &str,
        cutoff: i64,
        hits: Vec<Hit>,
        linked: &mut impl FnMut(&str, &str) -> bool,
    ) -> TimelineReport {
        let mut answer = Answer::new(first, index_depth(first).unwrap(), cutoff);
        answer.add(hits, linked);
        let looked = Looked {
            files: 1000,
            stopped_early: false,
            from_index: true,
        };
        answer
            .tally
            .report(Path::new(first), first, HOUR, looked, Instant::now())
    }

    /// No file is a link.
    fn none_linked(_: &str, _: &str) -> bool {
        false
    }

    fn paths(report: &TimelineReport) -> Vec<&str> {
        report.entries.iter().map(|e| e.path.as_str()).collect()
    }

    fn rows(report: &TimelineReport) -> Vec<(String, String, u64, i64)> {
        report
            .entries
            .iter()
            .map(|e| (e.path.clone(), e.folder.clone(), e.size, e.modified))
            .collect()
    }

    fn hot(report: &TimelineReport) -> Vec<(&str, u64, usize)> {
        report
            .hot_folders
            .iter()
            .map(|h| (h.path.as_str(), h.bytes_changed, h.files_changed))
            .collect()
    }

    #[test]
    fn hits_count_as_the_walk_counts_files() {
        let now = now_ms();
        let cutoff = now - HOUR;
        let reparse = |mut hit: Hit| {
            hit.attrs |= REPARSE_POINT;
            hit
        };
        let hits = vec![
            hit(r"X:\Work\src\main.rs", 4096, now - 1_000),
            hit(r"X:\Work\notes.txt", 100, now - 2_000),
            hit(r"X:\Work\old.txt", 50, cutoff - 1),
            hit(r"X:\Work\edge.txt", 10, cutoff),
            hit(r"X:\Work\.git\index", 999, now),
            hit(r"X:\Work\sub\.GIT\objects\ab", 1, now),
            hit(r"X:\Work\$RECYCLE.BIN\S-1-5-21\$R1.txt", 1, now),
            hit(r"X:\Work\System Volume Information\tracking.log", 1, now),
            // A worktree's .git is a file, and .github isn't .git.
            hit(r"X:\Work\wt\.git", 40, now - 3_000),
            hit(r"X:\Work\.github\ci.yml", 20, now - 4_000),
            reparse(hit(r"X:\Work\cloud.docx", 300, now - 6_000)),
            reparse(hit(r"X:\Work\link.txt", 5, now - 7_000)),
            Hit {
                dir: true,
                ..hit(r"X:\Work\src", 0, now)
            },
        ];
        let mut asked = Vec::new();
        // The folder is given in lower case, and the paths start with it as given, as the walk's do.
        let report = answered(r"x:\work", cutoff, hits, &mut |folder: &str, name: &str| {
            asked.push(format!("{folder}|{name}"));
            name == "link.txt"
        });
        assert_eq!(asked, [r"x:\work|cloud.docx", r"x:\work|link.txt"]);
        assert_eq!(
            paths(&report),
            [
                r"x:\work\src\main.rs",
                r"x:\work\notes.txt",
                r"x:\work\wt\.git",
                r"x:\work\.github\ci.yml",
                r"x:\work\cloud.docx",
                r"x:\work\edge.txt",
            ]
        );
        assert_eq!(
            (report.entries[0].folder.as_str(), report.entries[0].name.as_str()),
            (r"x:\work\src", "main.rs")
        );
        assert_eq!(report.total_files_changed, 6);
        assert_eq!(report.total_bytes_changed, 4096 + 100 + 40 + 20 + 300 + 10);
        assert_eq!(
            hot(&report),
            [
                (r"x:\work\src", 4096, 1),
                (r"x:\work", 410, 3),
                (r"x:\work\wt", 40, 1),
                (r"x:\work\.github", 20, 1)
            ]
        );
        assert_eq!(report.hot_folders[1].name, "work");
    }

    #[test]
    fn a_drive_root_is_answered_whole() {
        let now = now_ms();
        let hits = vec![
            hit(r"X:\top.txt", 1, now - 1_000),
            hit(r"X:\a\b\deep.txt", 2, now - 2_000),
            hit(r"X:\$Recycle.Bin\S-1-5-21\$R1.txt", 4, now),
            hit(r"X:\System Volume Information\tracking.log", 8, now),
        ];
        let report = answered(r"X:\", now - HOUR, hits, &mut none_linked);
        assert_eq!(paths(&report), [r"X:\top.txt", r"X:\a\b\deep.txt"]);
        assert_eq!(report.entries[0].folder, r"X:\");
        assert_eq!(hot(&report), [(r"X:\a\b", 2, 1), (r"X:\", 1, 1)]);
        assert_eq!(report.hot_folders[1].name, r"X:\");
    }

    #[test]
    fn only_the_newest_are_listed_but_every_change_counts() {
        let now = now_ms();
        // Two files share each moment and arrive in the opposite order to their names, so the path decides.
        let hits = (0..1000i64)
            .rev()
            .map(|i| hit(&format!(r"X:\Work\f{i:04}.txt"), 1, now - i / 2))
            .collect();
        let report = answered(r"X:\Work", now - HOUR, hits, &mut none_linked);
        assert_eq!(report.entries.len(), MAX_TIMELINE_ITEMS);
        assert_eq!(report.total_files_changed, 1000);
        assert_eq!(report.entries[0].name, "f0000.txt");
        assert_eq!(report.entries[1].name, "f0001.txt");
        assert_eq!(report.entries[MAX_TIMELINE_ITEMS - 1].name, "f0399.txt");
    }

    #[test]
    fn the_folder_tally_keeps_its_hot_ones_within_its_cap() {
        let mut tally = Tally::default();
        let mut all = HashMap::new();
        for i in 0..(TALLIED_FOLDERS + 100) {
            let folder = format!("X:\\f{i:04}");
            let key = folder.to_lowercase();
            let size = u64::try_from(i).unwrap() + 1;
            tally.add(&key, &folder, format!("f{i:04}.txt"), size, HOUR);
            all.insert(key, (folder, size, 1));
        }
        assert_eq!(
            tally.by_folder.len(),
            TALLIED_FOLDERS,
            "the tally keeps its cap, not every folder"
        );
        let shown = |by_folder: HashMap<String, (String, u64, usize)>| -> Vec<(String, u64, usize)> {
            hot_folders(by_folder)
                .into_iter()
                .map(|h| (h.path, h.bytes_changed, h.files_changed))
                .collect()
        };
        assert_eq!(
            shown(tally.by_folder.clone()),
            shown(all),
            "the folders shown don't depend on the cap"
        );
    }

    #[test]
    fn the_index_answer_and_the_walk_agree() {
        let dir = std::env::temp_dir().join(format!("glint-timeline-agree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (file, size) in [
            ("a.txt", 10),
            (r"sub\b.log", 20),
            (r"sub\deeper\c.bin", 30),
            (r".git\HEAD", 40),
            (r"wt\.git", 50),
            (r".github\ci.yml", 60),
            (r"sub\$Recycle.Bin\d.txt", 70),
        ] {
            let path = dir.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, vec![b'x'; size]).unwrap();
        }
        let walked = walk(&dir, HOUR, &AtomicBool::new(false), MAX_SCAN_FILES, Instant::now()).unwrap();

        // The index has every file below the folder, including those the walk doesn't look at.
        let first = first_folder(&dir);
        let (mut hits, mut folders) = (Vec::new(), vec![first.clone()]);
        while let Some(folder) = folders.pop() {
            for item in fsx::read_dir(Path::new(&folder)).unwrap() {
                let path = child(&folder, &item.name.to_string_lossy());
                if item.dir {
                    folders.push(path);
                } else {
                    hits.push(Hit {
                        attrs: item.attrs,
                        ..hit(&path, item.size, item.modified)
                    });
                }
            }
        }
        assert_eq!(hits.len(), 7);
        let indexed = answered(&first, now_ms() - HOUR, hits, &mut none_linked);

        assert_eq!(rows(&indexed), rows(&walked));
        assert_eq!(hot(&indexed), hot(&walked));
        assert_eq!(indexed.last_change, walked.last_change);
        assert_eq!(
            (indexed.total_files_changed, indexed.total_bytes_changed),
            (walked.total_files_changed, walked.total_bytes_changed)
        );
        assert_eq!((walked.total_files_changed, walked.total_bytes_changed), (5, 170));
        let _ = std::fs::remove_dir_all(&dir);
    }

    type Reply = Box<dyn Fn() -> (Vec<Event>, Option<client::Error>)>;

    /// A stand-in for the service, set up with whether it's no older than the app, how many files it counts below the
    /// folder, and its answer to a search (its events, then an error part way or none). It keeps the folders it
    /// counted in and the requests it was sent.
    struct Fake {
        current: bool,
        files: Option<u64>,
        reply: Reply,
        counted: RefCell<Vec<PathBuf>>,
        asked: RefCell<Vec<SearchRequest>>,
    }

    impl Service for Fake {
        fn current(&self) -> bool {
            self.current
        }

        fn files_below(&self, folder: &Path) -> Option<u64> {
            self.counted.borrow_mut().push(folder.to_path_buf());
            self.files
        }

        fn search(&self, request: &SearchRequest, on: &mut dyn FnMut(Event) -> bool) -> Result<(), client::Error> {
            self.asked.borrow_mut().push(request.clone());
            let (events, error) = (self.reply)();
            for event in events {
                if !on(event) {
                    return Ok(());
                }
            }
            error.map_or(Ok(()), Err)
        }
    }

    fn fake(reply: impl Fn() -> (Vec<Event>, Option<client::Error>) + 'static) -> Fake {
        Fake {
            current: true,
            files: Some(1234),
            reply: Box::new(reply),
            counted: RefCell::default(),
            asked: RefCell::default(),
        }
    }

    /// The service's answer when it covers the folder, which is `hits` and then `Done`, with `limited` set when the
    /// answer was cut at the result limit.
    fn covered(hits: Vec<Hit>, limited: bool) -> Vec<Event> {
        vec![
            Event::Plan {
                indexed: vec![r"X:\Work".into()],
                skipped: Vec::new(),
            },
            Event::Hits(hits),
            Event::Done {
                count: 1,
                limited,
                elapsed: 1.0,
                fuzzy: false,
            },
        ]
    }

    /// One file changed a moment ago.
    fn one_file() -> (Vec<Event>, Option<client::Error>) {
        (covered(vec![hit(r"X:\Work\a.txt", 10, now_ms())], false), None)
    }

    /// The report from the index for `root` over the last hour, or None when the folder is to be walked.
    fn ask(root: &str, service: &Fake) -> Option<TimelineReport> {
        from_index(
            Path::new(root),
            HOUR,
            &AtomicBool::new(false),
            service,
            &mut none_linked,
        )
        .unwrap()
    }

    #[test]
    fn a_folder_the_index_covers_is_answered_from_it() {
        let service = fake(one_file);
        let report = ask(r"X:\Work\", &service).unwrap();
        assert!(report.from_index && !report.stopped_early);
        assert_eq!(report.files_scanned, 1234);
        assert_eq!(report.root, r"X:\Work\");
        assert_eq!(paths(&report), [r"X:\Work\a.txt"]);
        let asked = service.asked.borrow();
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].query, "file: dm:2h");
        assert_eq!(asked[0].roots, [r"X:\Work"]);
        assert!(asked[0].hidden && asked[0].exclude.is_empty() && asked[0].max_results.is_none());

        let cut = fake(|| (covered(vec![hit(r"X:\Work\a.txt", 10, now_ms())], true), None));
        assert!(ask(r"X:\Work", &cut).unwrap().stopped_early);
        // The count can come out short of the hits, and the file sent still counts as looked at.
        let behind = Fake {
            files: Some(0),
            ..fake(one_file)
        };
        assert_eq!(ask(r"X:\Work", &behind).unwrap().files_scanned, 1);
    }

    /// A service that answers as the real one does for files that changed at these times.
    struct Drive {
        changed: Vec<i64>,
        asked: RefCell<Vec<String>>,
    }

    impl Service for Drive {
        fn current(&self) -> bool {
            true
        }

        fn files_below(&self, _: &Path) -> Option<u64> {
            Some(0)
        }

        fn search(&self, request: &SearchRequest, on: &mut dyn FnMut(Event) -> bool) -> Result<(), client::Error> {
            self.asked.borrow_mut().push(request.query.clone());
            let (now, age) = (now_ms(), glint_query::parse(&request.query).unwrap().filters.age());
            let is_in = |at: &&i64| age.holds_age((now - **at).div_euclid(1000));
            let mut hits: Vec<Hit> = self
                .changed
                .iter()
                .filter(is_in)
                .map(|at| hit(r"X:\Work\a", 1, *at))
                .collect();
            let most = request.max_results.unwrap_or(usize::MAX);
            let limited = hits.len() > most;
            hits.truncate(most);
            for event in covered(hits, limited) {
                on(event);
            }
            Ok(())
        }
    }

    /// The last change on a drive with files of these times, of which none changed lately, and what the service was asked.
    fn looked_back(changed: Vec<i64>) -> (Option<i64>, Vec<String>) {
        let (asked, never) = (RefCell::default(), AtomicBool::new(false));
        let drive = Drive { changed, asked };
        let report = from_index(Path::new(r"X:\Work"), HOUR, &never, &drive, &mut none_linked);
        let report = report.unwrap().unwrap();
        assert_eq!(report.total_files_changed, 0);
        (report.last_change, drive.asked.into_inner())
    }

    /// Where nothing changed in the window, the index is asked for longer times until it has the last change.
    #[test]
    fn the_index_looks_back_for_the_last_change() {
        let at = now_ms() - 200 * 24 * HOUR;
        let (last, asked) = looked_back(vec![at - 5000, at, at - HOUR]);
        assert_eq!(last, Some(at));
        assert_eq!(
            asked,
            ["file: dm:2h", "file: dm:720h dm:>=1h", "file: dm:8760h dm:>=720h"]
        );
        // A folder without files has none, however far back.
        let (last, asked) = looked_back(Vec::new());
        assert_eq!((last, asked.len()), (None, 4));
        // Of an answer that was cut, nobody knows which change is the last.
        let cut = fake(move || (covered(vec![hit(r"X:\Work\a.txt", 10, at)], true), None));
        assert_eq!(ask(r"X:\Work", &cut).unwrap().last_change, None);
        assert_eq!(cut.asked.borrow().len(), 1);
        // Where something changed there is nothing to look for.
        let changed = fake(one_file);
        assert!(ask(r"X:\Work", &changed).unwrap().last_change.is_some());
        assert_eq!(changed.asked.borrow().len(), 1);
    }

    /// Bug: of a drive with very many old files the service sent them all, and then nothing was said.
    #[test]
    fn among_very_many_old_files_the_index_finds_the_last_change_without_sending_them() {
        let many = i64::try_from(SENT_LOOKING_BACK).unwrap() + 1;
        let old = now_ms() - 5 * 365 * 24 * HOUR;
        // One of them changed two years after the others, which were written over some days.
        let last = old + 2 * 365 * 24 * HOUR;
        let (found, asked) = looked_back((0..many).map(|n| old - n * 60_000).chain([last]).collect());
        assert_eq!(found, Some(last));
        assert!(asked.len() < 15, "{asked:?}");
        // All of them were written at once.
        let (found, asked) = looked_back((0..many).map(|n| old - n).collect());
        assert_eq!(found, Some(old));
        assert!(asked.len() < 45, "{asked:?}");
    }

    #[test]
    fn the_files_below_a_folder_are_counted_by_every_unit_of_its_name() {
        let file = crate::index::odd_path();
        let folder = file.parent().unwrap();
        let service = fake(one_file);
        let answer = from_index(folder, HOUR, &AtomicBool::new(false), &service, &mut none_linked);
        assert!(answer.unwrap().is_some_and(|report| report.from_index));
        assert_eq!(*service.counted.borrow(), [folder]);
    }

    #[test]
    fn the_walk_answers_what_the_index_cant() {
        // When the service is older than the app, or the folder or its drive isn't in the index, nothing is searched.
        for service in [
            Fake {
                current: false,
                ..fake(one_file)
            },
            Fake {
                files: None,
                ..fake(one_file)
            },
        ] {
            assert!(ask(r"X:\Work", &service).is_none());
            assert!(service.asked.borrow().is_empty());
        }
        // Folders only a walk reads.
        for root in [
            r"\\server\share\Work",
            r"\\?\X:\Work",
            r"X:\Work\photos.zip",
            r"X:\Work\photos.zip\2024",
        ] {
            let service = fake(one_file);
            assert!(ask(root, &service).is_none(), "{root}");
            assert!(service.asked.borrow().is_empty(), "{root}");
        }
        // The folder isn't covered, the answer breaks off with an error, or it ends without `Done`.
        let skipped = fake(|| {
            let plan = Event::Plan {
                indexed: Vec::new(),
                skipped: vec![r"X:\Work".into()],
            };
            (vec![plan], None)
        });
        let broken = fake(|| {
            let (mut events, _) = one_file();
            events.pop();
            (events, Some(client::Error::Service("busy".into())))
        });
        let unfinished = fake(|| {
            let (mut events, _) = one_file();
            events.pop();
            (events, None)
        });
        for service in [skipped, broken, unfinished] {
            assert!(ask(r"X:\Work", &service).is_none());
            assert_eq!(service.asked.borrow().len(), 1);
        }
    }

    #[test]
    fn a_folder_that_is_a_link_is_walked_and_a_drive_never_is_one() {
        let service = fake(one_file);
        let mut asked = Vec::new();
        let answer = from_index(
            Path::new(r"X:\Work"),
            HOUR,
            &AtomicBool::new(false),
            &service,
            &mut |folder: &str, name: &str| {
                asked.push(format!("{folder}|{name}"));
                true
            },
        );
        assert!(answer.unwrap().is_none());
        assert_eq!(asked, [r"X:\|Work"]);
        assert!(service.asked.borrow().is_empty());
        assert!(!is_linked_folder(r"X:\", &mut |_: &str, _: &str| -> bool {
            panic!("a drive's root has no parent to ask")
        }));
    }

    #[test]
    fn a_junction_is_walked_in_whatever_case_it_is_typed() {
        let dir = std::env::temp_dir().join(format!("glint-timeline-junction-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("real")).unwrap();
        std::fs::write(dir.join("real").join("a.txt"), "x").unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(dir.join("Link"))
            .arg(dir.join("real"))
            .output()
            .unwrap();
        assert!(
            made.status.success(),
            "mklink /J: {}",
            String::from_utf8_lossy(&made.stderr)
        );
        let first = first_folder(&dir);
        let searched = |typed: &str| {
            let (service, mut links) = (fake(one_file), Links::default());
            let answer = from_index(
                Path::new(&child(&first, typed)),
                HOUR,
                &AtomicBool::new(false),
                &service,
                &mut |folder: &str, name: &str| links.has(folder, name),
            )
            .unwrap();
            let was_asked = !service.asked.borrow().is_empty();
            (answer.is_some(), was_asked)
        };
        let (real, junction) = (searched("real"), ["Link", "link", "LINK"].map(searched));
        let _ = std::fs::remove_dir(dir.join("Link"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(real, (true, true));
        assert_eq!(junction, [(false, false); 3]);
    }

    #[test]
    fn cancelling_stops_the_index_answer() {
        let answer = from_index(
            Path::new(r"X:\Work"),
            HOUR,
            &AtomicBool::new(true),
            &fake(one_file),
            &mut none_linked,
        );
        assert!(matches!(answer, Err(Error::Cancelled)));
    }

    /// Bug: every scan reset the one shared cancel flag, so starting a scan revived an older one that had been
    /// stopped, and a Stop between two scans was lost.
    #[test]
    fn a_new_scan_never_resets_an_older_scans_cancel() {
        let first = begin_scan();
        let second = begin_scan();
        cancel_timeline();
        assert!(second.load(Ordering::Relaxed), "the scan under way is stopped");
        assert!(!first.load(Ordering::Relaxed), "the older scan keeps its own flag");
        // With no scan under way, a stop does nothing.
        *CANCEL.lock().unwrap_or_else(PoisonError::into_inner) = None;
        cancel_timeline();
    }

    #[test]
    fn the_index_is_asked_about_folders_on_drive_letters_for_whole_hours() {
        assert_eq!(index_depth(r"C:\"), Some(0));
        assert_eq!(index_depth(r"C:\Users\me"), Some(2));
        assert_eq!(index_depth("c:/Users"), Some(1));
        for other in [
            r"\\server\share",
            r"\\?\C:\Users",
            "shell:Downloads",
            r"C:\x\a.zip",
            r"C:\x\a.zip\in",
        ] {
            assert_eq!(index_depth(other), None, "{other}");
        }
        for (window, query) in [
            (0, "file: dm:2h"),
            (15 * 60_000, "file: dm:2h"),
            (HOUR, "file: dm:2h"),
            (HOUR + 1, "file: dm:3h"),
            (30 * 24 * HOUR, "file: dm:721h"),
        ] {
            assert_eq!(index_request(r"C:\Work", window).query, query, "{window}");
        }
    }

    /// Compares the running service's answer for a real folder with a walk of it, over `GLINT_TIMELINE_DAYS` (30 by
    /// default), and changes nothing. Run it with `GLINT_TIMELINE_ROOT` set to the folder and
    /// `cargo test -p glint-core --lib -- --ignored --nocapture running_index`.
    #[test]
    #[ignore = "needs GLINT_TIMELINE_ROOT, a folder the running index service covers"]
    fn the_running_index_and_a_walk_agree_on_a_real_folder() {
        let Ok(root) = std::env::var("GLINT_TIMELINE_ROOT") else {
            return;
        };
        let days: i64 = std::env::var("GLINT_TIMELINE_DAYS")
            .ok()
            .and_then(|days| days.parse().ok())
            .unwrap_or(30);
        let window = days * 24 * HOUR;
        let (cancel, mut links) = (Cancel::default(), Links::default());
        let indexed = from_index(
            Path::new(&root),
            window,
            &AtomicBool::new(false),
            &Installed(&cancel),
            &mut |folder: &str, name: &str| links.has(folder, name),
        )
        .unwrap()
        .expect("the running service answers for the folder");
        let walked = walk(
            Path::new(&root),
            window,
            &AtomicBool::new(false),
            MAX_SCAN_FILES,
            Instant::now(),
        )
        .unwrap();
        for (how, report) in [("index", &indexed), ("walk", &walked)] {
            println!(
                "{how}: {} files changed ({} bytes) of {} looked at, {} busy folders, {:.1} ms{}",
                report.total_files_changed,
                report.total_bytes_changed,
                report.files_scanned,
                report.hot_folders.len(),
                report.elapsed_ms,
                if report.stopped_early { ", stopped early" } else { "" }
            );
        }
        assert_eq!(rows(&indexed), rows(&walked));
        assert_eq!(hot(&indexed), hot(&walked));
        assert_eq!(
            (indexed.total_files_changed, indexed.total_bytes_changed),
            (walked.total_files_changed, walked.total_bytes_changed)
        );
    }

    /// That the folder isn't there is said in the interface's language; a stop keeps its plain word, which the window
    /// says in its own.
    #[test]
    fn a_folder_that_is_not_there_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || Error::NotFound.to_string());
        assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        assert_eq!(speaking(Language::Pseudo, || Error::Cancelled.to_string()), "cancelled");
    }
}
