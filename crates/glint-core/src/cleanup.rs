//! Clean up: what can go to free space below a folder.
//!
//! - Developer junk: build output and package caches that a project's own tools make again.
//! - Empty folders: nothing in them, down through their subfolders, but more empty folders.
//! - Temporary files: what programs leave behind, less what a program still has open.
//! - Big files: everything over a size.
//!
//! Found from the instant search index where it answers, otherwise with fd (and sized with pdu). Windows' own folder,
//! the Recycle Bin and System Volume Information are left out. Nothing is removed here: the UI recycles what's chosen,
//! which Ctrl+Z takes back.

mod big;
mod empty;
mod junk;
mod leftovers;
mod search;

use crate::fsx::ms_since;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::proc::{Missing, Slot};
use big::find_big;
use empty::find_empty;
use junk::find_junk;
pub(crate) use junk::is_junk_folder;
use leftovers::find_leftovers;
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::fs::Metadata;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Instant, UNIX_EPOCH};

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
    /// The items found, the biggest first, or by path for empty folders. At most `MAX_LISTED`.
    pub items: Vec<Found>,
    /// The size in bytes of the listed items.
    pub total: u64,
    /// Who found (and sized) them: "index", "fd + pdu", "index + fd"…
    pub engine: String,
    /// How long the scan took, in milliseconds.
    pub elapsed: f64,
    /// How many more were found than `MAX_LISTED` (the biggest are listed).
    pub more: usize,
    /// Temporary files left out because a program has them open (or this account can't delete them).
    pub held: usize,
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

/// A report of `items`, biggest first (or by path: empty folders are all 0 bytes), each path once,
/// cut to [`MAX_LISTED`].
fn report(mut items: Vec<Found>, by_path: bool, engines: &Engines, held: usize, started: Instant) -> Report {
    if by_path {
        items.sort_by_cached_key(|f| f.path.to_lowercase());
    } else {
        items.sort_by_key(|f| Reverse(f.size));
    }
    // The index can hand a hit over and then fail, and fd finds the same file again.
    let mut seen = std::collections::HashSet::new();
    items.retain(|f| seen.insert(f.path.to_lowercase()));
    let more = items.len().saturating_sub(MAX_LISTED);
    items.truncate(MAX_LISTED);
    let total = items.iter().map(|f| f.size).sum();
    Report {
        items,
        total,
        engine: engines.name(),
        elapsed: ms_since(started),
        more,
        held,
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

/// Whether `path` is where Clean up never looks: Windows' own folder, or one of [`OFF_LIMITS`].
fn off_limits(path: &str) -> bool {
    let lower = path.to_lowercase();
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
        old.stop.store(true, Ordering::SeqCst);
        old.child.kill();
    }
    run
}

/// Stops the scan in `lane`, if one is running.
pub fn cancel_cleanup(lane: &str) {
    let run = RUNS.lock().unwrap_or_else(PoisonError::into_inner).remove(lane);
    if let Some(run) = run {
        run.stop.store(true, Ordering::SeqCst);
        run.child.kill();
    }
}

/// Runs the search `mode` names below `root`.
///
/// # Errors
///
/// Any error from that search: see [`find_junk`], [`find_empty`], [`find_leftovers`] and [`find_big`].
fn scan(root: &str, mode: Mode, run: &Run, use_index: bool) -> Result<Report, Error> {
    match mode {
        Mode::Junk => find_junk(root, run, use_index),
        Mode::Empty => find_empty(root, run, use_index),
        Mode::Temporary => find_leftovers(root, run, use_index),
        Mode::Big { at_least } => find_big(root, at_least.max(1), run, use_index),
    }
}

/// What Clean up's `mode` finds below `root`, for the tab `lane` (a newer scan there, or Stop, ends
/// it). Nothing is removed.
///
/// # Errors
///
/// Any error from `scan`, such as [`Error::Cancelled`] when a newer scan in the tab or Stop ends it, or from the
/// task that runs it.
pub async fn cleanup_scan(root: String, mode: Mode, lane: String) -> Result<Report, Error> {
    let run = start(&lane);
    spawn_blocking(move || {
        let report = scan(&root, mode, &run, true);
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
