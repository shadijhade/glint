//! Clean up: what can go to free space below a folder.
//!
//! - Developer junk: build output and package caches that a project's own tools make again.
//! - Empty folders: nothing in them, down through their subfolders, but more empty folders.
//! - Temporary files: what programs leave behind, less what a program still has open.
//! - Big files: everything over a size.
//!
//! Found from the instant search index where it answers, otherwise with fd (and sized with pdu). Windows' own folder,
//! the Recycle Bin and System Volume Information are left out, and so is what belongs to installed programs, which stop
//! working without it (`programs`). Nothing is removed here: the UI recycles what's chosen, which Ctrl+Z takes back.

mod big;
mod empty;
mod junk;
mod leftovers;
mod programs;
mod search;

use crate::fsx::{self, ms_since};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::proc::{Missing, Slot};
use big::find_big;
use empty::find_empty;
use junk::find_junk;
pub(crate) use junk::is_junk_folder;
use leftovers::find_leftovers;
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// Why a scan ended without a report.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Stop, or a newer scan in the same tab.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// `fd.exe` isn't next to the app.
    #[error(transparent)]
    FdMissing(#[from] Missing),
    /// `fd.exe` was found but Windows couldn't start it.
    #[error("Failed to start fd: {0}")]
    StartFd(io::Error),
    /// fd started without a stdout pipe to read.
    #[error("Failed to open fd's output")]
    FdOutput,
    /// Sizing what was found failed.
    #[error(transparent)]
    Sizes(#[from] crate::sizes::Error),
    /// The folder itself couldn't be read, so nothing is known of what is in it.
    #[error("{}", fsx::describe(.0))]
    Root(io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// What Clean up looks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Build output and package caches beside their projects.
    Junk,
    /// Folders with nothing in them but empty folders.
    Empty,
    /// What programs leave behind: `LEFTOVERS`.
    Temporary,
    /// Files of `at_least` bytes or more.
    Big {
        /// The smallest size in bytes that counts as big.
        at_least: u64,
    },
}

/// What a scan is asked besides its root and mode.
#[derive(Debug, Clone)]
pub struct ScanOptions {
    /// Only items dated older than this many milliseconds, and only ones whose date is known (developer
    /// junk is dated by its project, see [`Found::date`]). None keeps every item, however new.
    pub untouched_for: Option<u64>,
    /// Paths to keep, each with what is below it: left out of the report. Compared without case and
    /// without a trailing `\`. Empty keeps everything.
    pub keep: Vec<String>,
    /// The most items the report lists: what it cut is counted in [`Report::more`], and [`Report::total`]
    /// is of what it listed. A caller pages further with a bigger limit, or asks for everything with
    /// `usize::MAX`. 5,000 by default, what the dialog shows.
    pub limit: usize,
}

impl Default for ScanOptions {
    /// Every item, however new, nothing kept out, and a report of at most 5,000 items.
    fn default() -> ScanOptions {
        ScanOptions {
            untouched_for: None,
            keep: Vec::new(),
            limit: MAX_LISTED,
        }
    }
}

/// One item that Clean up found.
#[derive(Serialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    /// The item's path.
    pub path: String,
    /// In bytes; a folder's is everything in it.
    pub size: u64,
    /// When it last changed (developer junk: when its project did, see `last_changed`); 0 when
    /// that couldn't be told.
    pub date: i64,
    /// What it is: "Rust builds", "Office owner files"…; empty for empty folders and big files.
    pub kind: String,
}

impl Found {
    fn new(path: String, size: u64, date: i64, kind: &str) -> Found {
        Found {
            path,
            size,
            date,
            kind: kind.to_string(),
        }
    }
}

/// What a scan of a folder found.
#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    /// The items found, the biggest first, or by path for empty folders. At most `ScanOptions::limit`.
    pub items: Vec<Found>,
    /// The size in bytes of the listed items.
    pub total: u64,
    /// Who found (and sized) them: "index", "fd + pdu", "index + fd"…
    pub engine: String,
    /// How long the scan took, in milliseconds.
    pub elapsed: f64,
    /// How many more were found than `ScanOptions::limit` (the biggest are listed).
    pub more: usize,
    /// Temporary files left out because a program has them open (or this account can't delete them).
    pub held: usize,
    /// The paths of what `held` counts, so they can be shown or tried again.
    #[serde(default)]
    pub held_paths: Vec<String>,
    /// Items listed with size 0 because their size couldn't be measured (a folder pdu couldn't read):
    /// the 0 there is unknown, not empty.
    #[serde(default)]
    pub unsized_paths: Vec<String>,
}

/// The most a report lists.
const MAX_LISTED: usize = 5_000;

/// Which tools found and sized what's in a report.
#[derive(Default)]
struct Engines {
    index: bool,
    fd: bool,
    pdu: bool,
}

impl Engines {
    fn name(&self) -> String {
        [(self.index, "index"), (self.fd, "fd"), (self.pdu, "pdu")]
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, name)| *name)
            .collect::<Vec<_>>()
            .join(" + ")
    }
}

/// What a scan found besides its items: what it left out, and what it couldn't size.
#[derive(Default)]
struct Extras {
    /// Temporary files left out because a program has them open (or this account can't delete them).
    held: Vec<String>,
    /// Items listed with size 0 because their size couldn't be measured.
    unsized_paths: Vec<String>,
}

/// Now, in Unix milliseconds (0 when the clock says it is before 1970, which Windows never does).
fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// A path as [`ScanOptions::keep`] compares them: lowercase, without a trailing `\` unless it's a drive's.
fn keep_key(path: &str) -> String {
    let trimmed = path.trim_end_matches(['\\', '/']).to_lowercase();
    if trimmed.ends_with(':') {
        format!("{trimmed}\\")
    } else {
        trimmed
    }
}

/// Whether `path` is one of `keep` (already [`keep_key`]ed) or below one.
fn kept(keep: &HashSet<String>, path: &str) -> bool {
    let lower = path.to_lowercase();
    Path::new(&lower)
        .ancestors()
        .any(|a| a.to_str().is_some_and(|a| keep.contains(a)))
}

/// A report of `items`, biggest first (or by path: empty folders are all 0 bytes), each path once,
/// cut to `options.limit`, after `options` left out what it asked to keep and what is too new.
fn report(
    mut items: Vec<Found>,
    by_path: bool,
    engines: &Engines,
    mut extras: Extras,
    options: &ScanOptions,
    started: Instant,
) -> Report {
    // What to keep out, and how new is too new, goes first: what is listed, and what is counted as
    // more, is then what was asked for, and the cap cuts only that.
    if !options.keep.is_empty() {
        let keep: HashSet<String> = options.keep.iter().map(|path| keep_key(path)).collect();
        items.retain(|f| !kept(&keep, &f.path));
    }
    if let Some(untouched) = options.untouched_for {
        let cutoff = now_ms().saturating_sub(i64::try_from(untouched).unwrap_or(i64::MAX));
        // A date of 0 is unknown: nothing says it was left alone.
        items.retain(|f| f.date > 0 && f.date < cutoff);
    }
    if by_path {
        items.sort_by_cached_key(|f| f.path.to_lowercase());
    } else {
        items.sort_by_key(|f| Reverse(f.size));
    }
    // The index can hand a hit over and then fail, and fd finds the same file again.
    let mut seen = HashSet::new();
    items.retain(|f| seen.insert(f.path.to_lowercase()));
    // Saturating: `usize::MAX` asks for everything, and a plain subtraction would wrap when the
    // limit is bigger than what was found.
    let more = items.len().saturating_sub(options.limit);
    items.truncate(options.limit);
    let total = items.iter().map(|f| f.size).sum();
    // Only what is listed: a path the options left out (or the cap cut) isn't shown as unsized.
    if !extras.unsized_paths.is_empty() {
        let listed: HashSet<String> = items.iter().map(|f| f.path.to_lowercase()).collect();
        extras
            .unsized_paths
            .retain(|path| listed.contains(&path.to_lowercase()));
    }
    extras.held.sort();
    extras.unsized_paths.sort();
    Report {
        items,
        total,
        engine: engines.name(),
        elapsed: ms_since(started),
        more,
        held: extras.held.len(),
        held_paths: extras.held,
        unsized_paths: extras.unsized_paths,
    }
}

/// Folders never looked into, wherever they are.
const OFF_LIMITS: &[&str] = &["$Recycle.Bin", "System Volume Information"];

/// Windows' own folder, lowercase: `c:\windows`.
/// Read once, as it doesn't move while the app runs.
static WINDOWS: LazyLock<String> = LazyLock::new(|| {
    std::env::var("SystemRoot")
        .unwrap_or_else(|_| r"C:\Windows".into())
        .trim_end_matches('\\')
        .to_lowercase()
});

/// Whether `path` is Windows' own folder, the Recycle Bin's or the one of the restore points, or in one of them. Clean up
/// never looks there.
#[must_use]
pub fn off_limits(path: &str) -> bool {
    off_limits_lower(&path.to_lowercase())
}

/// [`off_limits`] for a path that is already lowercase (a scan has it so for its own comparisons).
fn off_limits_lower(lower: &str) -> bool {
    lower
        .strip_prefix(WINDOWS.as_str())
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
        || lower
            .split('\\')
            .any(|part| OFF_LIMITS.iter().any(|o| part.eq_ignore_ascii_case(o)))
}

fn ms_of(meta: &Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// A file's size, date and attributes, for what fd found.
fn stat_file(path: &str) -> Option<(u64, i64, u32)> {
    let meta = std::fs::symlink_metadata(path).ok().filter(Metadata::is_file)?;
    let attrs = std::os::windows::fs::MetadataExt::file_attributes(&meta);
    Some((meta.len(), ms_of(&meta), attrs))
}

/// A cleanup in flight, which a newer scan in its tab or Stop ends.
#[derive(Clone, Default)]
struct Run {
    stop: Arc<AtomicBool>,
    child: Slot,
}

impl Run {
    /// Ends the run: its process stops, and so does one that it starts only now.
    fn end(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.child.close();
    }

    /// Whether this run is still wanted.
    ///
    /// # Errors
    ///
    /// [`Error::Cancelled`] once this run was ended by a newer scan in its tab or by Stop.
    fn stopped(&self) -> Result<(), Error> {
        if self.stop.load(Ordering::Relaxed) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Each tab's cleanup in flight, by lane, since [`cancel_cleanup`] is given the lane alone.
static RUNS: LazyLock<Mutex<HashMap<String, Run>>> = LazyLock::new(Default::default);

fn start(lane: &str) -> Run {
    let run = Run::default();
    let old = RUNS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(lane.to_string(), run.clone());
    if let Some(old) = old {
        old.end();
    }
    run
}

/// Stops the scan in `lane`, if one is running.
pub fn cancel_cleanup(lane: &str) {
    let run = RUNS.lock().unwrap_or_else(PoisonError::into_inner).remove(lane);
    if let Some(run) = run {
        run.end();
    }
}

/// The stage of a scan a [`Progress`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Finding what is below the root: with the index, fd, or a walk.
    Searching,
    /// Measuring or checking what was found: sizes and dates, empty folders, files a program holds.
    Sizing,
    /// The report is ready: the last message of a scan that ends well.
    Done,
}

/// How far a scan has got, sent to the channel given to [`cleanup_scan_with_progress`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// The stage this is about.
    pub phase: Phase,
    /// What the stage has found (in [`Phase::Sizing`], checked) so far.
    pub files: usize,
    /// The folders it has found (or measured) so far.
    pub folders: usize,
    /// The bytes it knows so far, of what it found or measured.
    pub bytes: u64,
}

/// How long between two [`Progress`] messages that aren't a phase's first or last: a quarter second is
/// often enough for a label, and a scan of 100,000 files sends a few hundred instead of 100,000.
const PROGRESS_EVERY_MS: u64 = 250;

/// Sends a scan's [`Progress`] to its channel, throttled: a phase's first and last message always go,
/// and what is found in between at most every [`PROGRESS_EVERY_MS`]. With no channel (the scans that
/// don't ask for progress) a send is one check of an `Option`, and nothing is made.
struct Reporter {
    /// None: this scan reports nothing.
    sender: Option<Sender<Progress>>,
    /// Where the throttle's clock starts.
    started: Instant,
    /// The milliseconds since `started` at which the last message went.
    last: AtomicU64,
}

impl Reporter {
    /// A reporter that sends nothing.
    fn none() -> Reporter {
        Reporter {
            sender: None,
            started: Instant::now(),
            last: AtomicU64::new(0),
        }
    }

    /// A reporter that sends to `sender`.
    fn new(sender: Sender<Progress>) -> Reporter {
        Reporter {
            sender: Some(sender),
            ..Reporter::none()
        }
    }

    /// The milliseconds since this reporter started (saturating: a scan never runs for `u64::MAX` of them).
    fn millis(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// Sends `progress` now: a phase's first or last message.
    fn phase(&self, phase: Phase, files: usize, folders: usize, bytes: u64) {
        if self.sender.is_none() {
            return;
        }
        self.last.store(self.millis(), Ordering::Relaxed);
        self.send(Progress {
            phase,
            files,
            folders,
            bytes,
        });
    }

    /// Sends what was found in between, at most every [`PROGRESS_EVERY_MS`]. Several threads may report
    /// at once (the held-file checks): one wins the throttle and the rest pass.
    fn update(&self, phase: Phase, files: usize, folders: usize, bytes: u64) {
        if self.sender.is_none() {
            return;
        }
        let now = self.millis();
        let last = self.last.load(Ordering::Relaxed);
        if now.saturating_sub(last) < PROGRESS_EVERY_MS
            || self
                .last
                .compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed)
                .is_err()
        {
            return;
        }
        self.send(Progress {
            phase,
            files,
            folders,
            bytes,
        });
    }

    /// Sends `progress` if there is a channel; one the other end dropped is not an error (the dialog
    /// closed, and the scan goes on for its report).
    fn send(&self, progress: Progress) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(progress);
        }
    }
}

/// Runs the search `mode` names below `root`, with `options`.
///
/// # Errors
///
/// Any error from that search: see [`find_junk`], [`find_empty`], [`find_leftovers`] and [`find_big`]. [`Error::Root`]
/// when it found nothing because `root` can't be read.
fn scan(
    root: &str,
    mode: Mode,
    options: &ScanOptions,
    run: &Run,
    use_index: bool,
    progress: &Reporter,
) -> Result<Report, Error> {
    let report = match mode {
        Mode::Junk => find_junk(root, options, run, use_index, progress),
        Mode::Empty => find_empty(root, options, run, use_index, progress),
        Mode::Temporary => find_leftovers(root, options, run, use_index, progress),
        Mode::Big { at_least } => find_big(root, at_least.max(1), options, run, use_index, progress),
    }?;
    // fd says nothing of a folder that it can't read, which is not the same as one with nothing to clean up.
    if report.items.is_empty() {
        fsx::read_some(Path::new(root), 1).map_err(Error::Root)?;
    }
    Ok(report)
}

/// What Clean up's `mode` finds below `root`, for the tab `lane` (a newer scan there, or Stop, ends
/// it). Nothing is removed.
///
/// # Errors
///
/// Any error from `scan`, such as [`Error::Cancelled`] when a newer scan in the tab or Stop ends it, or from the
/// task that runs it.
pub async fn cleanup_scan(root: String, mode: Mode, lane: String) -> Result<Report, Error> {
    cleanup_scan_with(root, mode, ScanOptions::default(), lane).await
}

/// [`cleanup_scan`] with `options`: what to keep out of the report, how new is too new, and how much it
/// lists.
///
/// # Errors
///
/// As [`cleanup_scan`].
pub async fn cleanup_scan_with(root: String, mode: Mode, options: ScanOptions, lane: String) -> Result<Report, Error> {
    run_scan(root, mode, options, lane, Reporter::none()).await
}

/// [`cleanup_scan_with`] reporting how far it has got: a [`Progress`] at each phase and batch, sent to
/// `progress` (throttled in between phases, with every phase change sent). The report is the same as without
/// it; a receiver dropped early (the dialog closed) is not an error, and the scan goes on.
///
/// # Errors
///
/// As [`cleanup_scan`].
pub async fn cleanup_scan_with_progress(
    root: String,
    mode: Mode,
    options: ScanOptions,
    lane: String,
    progress: Sender<Progress>,
) -> Result<Report, Error> {
    run_scan(root, mode, options, lane, Reporter::new(progress)).await
}

/// The scan both entry points run, reporting to `progress`.
///
/// # Errors
///
/// As [`cleanup_scan`].
async fn run_scan(
    root: String,
    mode: Mode,
    options: ScanOptions,
    lane: String,
    progress: Reporter,
) -> Result<Report, Error> {
    let run = start(&lane);
    spawn_blocking(move || {
        let report = scan(&root, mode, &options, &run, true, &progress);
        let mut runs = RUNS.lock().unwrap_or_else(PoisonError::into_inner);
        if runs.get(&lane).is_some_and(|r| Arc::ptr_eq(&r.stop, &run.stop)) {
            runs.remove(&lane);
        }
        report
    })
    .await?
}

#[cfg(test)]
mod tests;
