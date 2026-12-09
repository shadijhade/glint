//! Glint's engine: everything that isn't a window. `host` is its side of the app: the handle the window makes at start,
//! with its events, states, windows and folders.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "test helpers may panic freely"))]
// Windows calls belong in glint-win. Each exception here names its reason in an `expect`.
#![deny(unsafe_code)]
#![warn(missing_docs)]

pub mod access;
pub mod actions;
pub mod archive;
pub mod aware;
pub mod batch_rename;
pub mod bench;
pub mod cancel;
pub mod checksums;
pub mod cleanup;
pub mod com;
pub mod compare;
pub mod crash;
pub mod data_lens;
pub mod dialogs;
pub mod doctext;
pub mod file_lego;
pub mod filediff;
pub mod find;
pub mod fsx;
pub mod gallery;
pub mod host;
pub mod index;
pub mod jq;
pub mod lens;
pub mod links;
pub mod locks;
pub mod marks;
pub mod media;
pub mod media_tools;
pub mod newmenu;
pub mod ocr;
pub mod openers;
pub mod proc;
#[cfg(test)]
mod proptests;
pub mod queue;
pub mod recent;
pub mod recycle;
pub mod remote;
pub mod retired;
pub mod scrub;
pub mod sheet;
pub mod shell;
pub mod shellmenu;
pub mod sign;
pub mod sizes;
pub mod startup;
pub mod tags;
pub mod textenc;
pub mod thumbs;
pub mod time_machine;
pub mod timeline;
pub mod tools;
pub mod usage;
pub mod verbs;
pub mod versions;
pub mod watch;
pub mod xray;

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::{State, Window};
use glint_model::cut::Cut;
use glint_model::num::nearest_f64;
use glint_model::store::MatchOptions;
use proc::{Lanes, Slot};
use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// The work in flight: the ripgrep text search, and each tab's file search (fd and the index) and
/// sizing worker (pdu's engine, sizes.rs) measuring folder sizes or a disk-usage map.
#[derive(Default)]
pub struct AppState {
    /// The running ripgrep process of the text search; starting a search stops the previous one.
    pub search: Slot,
    /// The file searches in flight, one lane per tab.
    pub finds: find::Finds,
    /// The folder-size workers, one lane per tab.
    pub sizes: Lanes,
    /// The disk-usage-map workers, one lane per tab.
    pub usage: Lanes,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("search", &self.search)
            .field("sizes", &self.sizes)
            .field("usage", &self.usage)
            .finish_non_exhaustive()
    }
}

/// Writes a temp file next to `path` and swaps it in (`ReplaceFileW` keeps the original's attributes,
/// permissions and streams), so a write cut short by a full disk or a dropped share leaves the file
/// as it was. A folder that doesn't allow a new file gets a plain write. The swap is tried five times.
/// While it swaps, a reader can find no file for a moment: Glint's own files go through [`write_whole`].
///
/// # Errors
///
/// When the temp file can't be made, or swapped in after five tries, or `path` isn't a file; a folder that refuses a
/// new file gets a plain write, whose error is returned.
pub fn replace_contents(path: &std::path::Path, content: &[u8]) -> std::io::Result<()> {
    through_temp(path, content, |temp| {
        // A new file: there's nothing to replace (ReplaceFileW would fail), so the copy takes its name.
        if !path.exists() {
            return fs::rename(temp, path);
        }
        glint_win::files::replace(path, temp)
    })
}

/// Writes one of Glint's own files the same way, but the temp file takes `path`'s name (`fs::rename`): a reader finds
/// the old file or the new one, never none, and several writers of one file all get through. What the old file had
/// besides its bytes (attributes, permissions, creation date, streams) is gone.
///
/// # Errors
///
/// As [`replace_contents`].
pub fn write_whole(path: &std::path::Path, content: &[u8]) -> std::io::Result<()> {
    through_temp(path, content, |temp| fs::rename(temp, path))
}

/// What the two share, and a sidecar's write (`marks::beside`), which hides the temp file before it is renamed: the
/// temp file next to `path`, and five tries of `swap`, which is given that file.
///
/// # Errors
///
/// As [`replace_contents`].
pub(crate) fn through_temp(
    path: &std::path::Path,
    content: &[u8],
    swap: impl Fn(&std::path::Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    use std::io::Write;
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("not a file"))?
        .to_string_lossy();
    // The first name that is free: one left by a run that ended mid-write, or held by another write of this file,
    // is passed over.
    let mut taken = 0;
    let (temp, mut file) = loop {
        let temp = path.with_file_name(format!(".{name}.{}.{taken}.glint-tmp", std::process::id()));
        match fs::File::create_new(&temp) {
            Ok(file) => break (temp, file),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && taken < 99 => taken += 1,
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return fs::write(path, content),
            Err(e) => return Err(e),
        }
    };
    let written = file.write_all(content).and_then(|()| file.sync_all());
    drop(file);
    let written = written.and_then(|()| {
        // A virus scanner, an indexer or another copy of Glint writing the file holds it for a moment.
        let mut failed = 0;
        loop {
            match swap(&temp) {
                Err(_) if failed < 4 => {
                    failed += 1;
                    thread::sleep(Duration::from_millis(20 * failed));
                }
                done => break done,
            }
        }
    });
    if written.is_err() {
        if path.exists() {
            fsx::tidy(fs::remove_file(&temp));
        } else {
            // ReplaceFileW took the original but couldn't move the copy into its place
            // (ERROR_UNABLE_TO_MOVE_REPLACEMENT): the copy is all there is, so it's kept.
            if let Err(error) = fs::rename(&temp, path) {
                crash::note(format_args!(
                    "couldn't move {} to {}: {error}",
                    temp.display(),
                    path.display()
                ));
            }
        }
    }
    written
}

/// `std::thread::spawn` with a name: what `panics.log` and a debugger call the thread.
///
/// # Panics
///
/// When Windows can't start a thread, as `std::thread::spawn` does.
pub fn named_thread<T: Send + 'static>(name: &str, work: impl FnOnce() -> T + Send + 'static) -> thread::JoinHandle<T> {
    spawn_named(name, work).expect("Windows starts a thread")
}

/// Starts a thread of background work that Glint can go without: when Windows can't make it, that is logged.
pub(crate) fn spawn_or_note(name: &str, work: impl FnOnce() + Send + 'static) {
    if let Err(error) = spawn_named(name, work) {
        crash::note(format_args!("couldn't start the {name} thread: {error}"));
    }
}

/// [`named_thread`] for work that can go without its thread: a failure to start it comes back.
///
/// # Errors
///
/// When Windows can't start the thread.
pub fn spawn_named<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> io::Result<thread::JoinHandle<T>> {
    thread::Builder::new().name(name.into()).spawn(work)
}

/// What a bug report needs (Settings → About → Copy diagnostics): versions, where the tools come
/// from, and instant search's state. No file names, beyond what an error may quote.
///
/// # Errors
///
/// When the task that gathers it fails.
pub async fn diagnostics(app: crate::host::AppHandle) -> Result<String, JoinError> {
    use std::fmt::Write;
    let version = app.package_info().version;
    spawn_blocking(move || {
        let kind = if cfg!(debug_assertions) {
            "dev build"
        } else if packaged() {
            "Microsoft Store package"
        } else if installed_by_setup() {
            "installed by the setup"
        } else {
            "Scoop or portable"
        };
        let mut out = format!("Glint {version} ({kind})\n");
        let _ = writeln!(out, "{}", shadui_index::windows_version());
        for tool in tools::TOOLS {
            let found = proc::locate(tool.exe);
            let version = found
                .as_ref()
                .and_then(|(path, _)| tools::version_of(path))
                .unwrap_or_default();
            let from = match found {
                None => "missing".to_string(),
                Some((_, proc::Origin::Bundled)) => "bundled".to_string(),
                Some((path, _)) => path.display().to_string(),
            };
            let _ = writeln!(out, "{}: {version} ({from})", tool.name);
        }
        let index = index::info();
        let _ = write!(out, "Instant search: {:?}", index.state);
        if let Some(service) = &index.version {
            let _ = write!(out, " (service {service})");
        }
        if let Some(error) = &index.error {
            let _ = write!(out, ": {error}");
        }
        out.push('\n');
        for v in &index.volumes {
            let _ = write!(out, "  {} {}", v.volume, v.state);
            match v.state.as_str() {
                "ready" => {
                    let _ = write!(
                        out,
                        ", {} items from the {} in {:.0} ms, {} MB",
                        v.files + v.folders,
                        v.source,
                        v.build_ms,
                        v.memory >> 20
                    );
                }
                "scanning" => {
                    let _ = write!(out, " {} of {} records", v.progress, v.progress_total);
                }
                _ => {}
            }
            if let Some(error) = &v.error {
                let _ = write!(out, ": {error}");
            }
            out.push('\n');
        }
        if let Some(log) = shadui_index::log_path() {
            let _ = writeln!(out, "Service log (administrators can open it): {}", log.display());
        }
        if let Some(panic) = crash::last() {
            let _ = writeln!(out, "Last panic:\n{panic}");
        }
        out
    })
    .await
}

/// One line a search inside files found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextMatch {
    /// The file; empty when ripgrep gave its name as bytes.
    pub path: String,
    /// The line's text with its line end, or None when ripgrep gave it as bytes.
    pub text: Option<String>,
    /// The line's number, from 1.
    pub line_number: Option<u64>,
    /// The hits in the line: UTF-8 byte ranges of `text`.
    pub hits: Vec<(usize, usize)>,
    /// A Documents search's match: where it is in the document ("p. 3", "slide 2", "Sales, row 7"). None shows
    /// the line by its number.
    pub label: Option<String>,
}

/// What a search inside files says as it goes, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum TextSaid {
    /// Lines found.
    Matches(Vec<TextMatch>),
    /// The end-of-search summary: how long it took, in milliseconds.
    Summary {
        /// How long ripgrep ran, in milliseconds. None when its summary gave no time.
        elapsed_ms: Option<f64>,
    },
    /// The search failed, with the tool's words.
    Error(String),
    /// The search is over.
    Finished,
}

/// A search inside files' news: the search it belongs to, and what it said.
#[derive(Clone, Debug)]
pub struct SearchEvent {
    /// The id the window gave the search when it started it.
    pub id: String,
    /// What the search reported.
    pub said: TextSaid,
}

/// Text searches in the order they were asked for: one that took longer to start (its folder on a share
/// slow to answer) mustn't replace a newer one, or start after Stop.
pub static TEXT_SEARCH: AtomicU64 = AtomicU64::new(0);

/// Whether text search `ticket` is still the one wanted: no newer search, and no Stop, since.
pub fn text_current(ticket: u64) -> bool {
    TEXT_SEARCH.load(Ordering::SeqCst) == ticket
}

/// Why a text or Documents search couldn't start.
#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    /// A newer search, or Stop, came first.
    #[error("cancelled")]
    Cancelled,
    /// The folder to search isn't there. Holds its path as resolved.
    #[error("Can't find “{0}”. Check the folder path and try again.")]
    NotFound(String),
    /// `rg.exe` was found but Windows couldn't start it.
    #[error("Failed to start ripgrep: {0}")]
    StartRipgrep(io::Error),
    /// ripgrep started without a stdout pipe to read.
    #[error("Failed to open stdout")]
    NoStdout,
    /// ripgrep started without a stderr pipe to read.
    #[error("Failed to open stderr")]
    NoStderr,
    /// The thread that reads ripgrep's output couldn't be started.
    #[error("Windows couldn't start the search's thread: {0}")]
    Thread(io::Error),
    /// The folder path couldn't be resolved.
    #[error(transparent)]
    Fsx(#[from] fsx::Error),
    /// `rg.exe` isn't next to the app.
    #[error(transparent)]
    NoRipgrep(#[from] proc::Missing),
    /// The query of a Documents search isn't a valid pattern.
    #[error(transparent)]
    Pattern(#[from] regex::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// The folder a text search runs in (absolute, with %VARS% and ~ expanded), once it's known to be
/// there. Looking can take seconds on a sleeping share, so it's never done on the UI thread.
///
/// # Errors
///
/// When `path` can't be resolved or no folder is there ([`SearchError::NotFound`]).
pub fn text_folder(path: &str) -> Result<String, SearchError> {
    let folder = fsx::normalize(path)?;
    if std::fs::metadata(&folder).is_err() {
        return Err(SearchError::NotFound(folder));
    }
    Ok(folder)
}

/// Stops the text search and any Documents search. A search that is still starting finds [`text_current`] false and
/// doesn't run.
pub fn cancel_search(state: &State<'_, AppState>) {
    TEXT_SEARCH.fetch_add(1, Ordering::SeqCst);
    state.search.kill();
    doctext::cancel();
}

/// Stops every sidecar that runs (the text search, and each tab's file search, folder sizes and
/// disk-usage map) and waits until they've ended, so an update's installer can replace rg, fd and Glint.exe
/// (the sizing workers are copies of it).
///
/// # Errors
///
/// When waiting for the tools to end fails; the message says why.
pub async fn stop_tools(state: State<'_, AppState>) -> Result<(), String> {
    TEXT_SEARCH.fetch_add(1, Ordering::SeqCst);
    state.search.kill();
    doctext::cancel();
    state.finds.stop_all();
    state.sizes.close_all();
    state.usage.close_all();
    fsx::blocking(|| {
        proc::wait_stopped();
        Ok(())
    })
    .await
}

/// A text search as the window asks for it. ripgrep's arguments are built here from these, never passed
/// through (a flag like `--pre` would run a program).
#[derive(Debug)]
pub struct TextSearch {
    /// The text to find. It is a regular expression only when `matching.regex` is set, and may span lines.
    pub query: String,
    /// The folder to search, as typed. [`text_folder`] resolves it.
    pub path: String,
    /// Case, whole-word and regular-expression switches.
    pub matching: MatchOptions,
    /// Globs of files and folders to leave out. Ignored when `everything` is set.
    pub exclusions: Vec<String>,
    /// Searching again, skipping nothing: hidden files, what .gitignore files list and the exclusions too.
    pub everything: bool,
}

/// The arguments to ripgrep for `search` in `folder` (already resolved by [`text_folder`]), without the program name. The
/// query follows `--`, so it is never read as a flag.
pub fn rg_args(search: &TextSearch, folder: &str) -> Vec<String> {
    // --no-messages hides per-file errors (e.g. Access Denied); pattern errors still reach stderr.
    // The total result limit is enforced while reading (--max-count is per file).
    // --crlf: $ also ends a line before CRLF, as most files on Windows have them.
    let mut args: Vec<String> = ["--json", "--no-messages", "--stats", "--crlf"]
        .map(String::from)
        .into();
    args.push(
        if search.matching.case_sensitive {
            "--case-sensitive"
        } else {
            "--smart-case"
        }
        .into(),
    );
    if search.matching.whole_word {
        args.push("--word-regexp".into());
    }
    let mut query = search.query.clone();
    if query.contains('\n') {
        args.extend(["--multiline".into(), "--multiline-dotall".into()]);
        // Textareas normalize to \n but files may use \r\n, so literal searches match both.
        if !search.matching.regex {
            let escaped: String = query
                .chars()
                .flat_map(|c| ".*+?^${}()|[]\\".contains(c).then_some('\\').into_iter().chain([c]))
                .collect();
            query = escaped.replace('\n', "\\r?\\n");
        }
    } else if !search.matching.regex {
        args.push("--fixed-strings".into());
    }
    if search.everything {
        args.extend(["--hidden".into(), "--no-ignore".into()]);
    } else {
        for exclusion in &search.exclusions {
            args.extend(["--glob".into(), format!("!{exclusion}")]);
        }
    }
    // "--" so queries starting with "-" aren't parsed as flags.
    args.extend(["--".into(), query, folder.into()]);
    args
}

/// Starts a text search; its results arrive as `search-event`s. Returns the folder as searched
/// (absolute, with %VARS% and ~ expanded), which the results show their paths relative to.
///
/// # Errors
///
/// When the folder isn't there, ripgrep can't be found or started, the search is replaced by a newer one, or the task
/// fails.
pub async fn run_ripgrep_batched(
    window: Window,
    request: TextSearch,
    search_id: String,
    max_results: Option<usize>,
    state: State<'_, AppState>,
) -> Result<String, SearchError> {
    let ticket = TEXT_SEARCH.fetch_add(1, Ordering::SeqCst) + 1;
    let search = state.search.clone();
    spawn_blocking(move || {
        let folder = text_folder(&request.path)?;
        let mut command = proc::tool("rg")?;
        command
            .args(rg_args(&request, &folder))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        let child = proc::spawn_tool(&mut command).map_err(SearchError::StartRipgrep)?;
        stream_search(window, search_id, child, max_results, search, ticket)?;
        Ok(folder)
    })
    .await?
}

/// The longest match line sent as ripgrep wrote it. Its JSON printer ignores --max-columns, so a hit in a
/// minified file or a one-line log would carry the whole line, megabytes of it, to the window.
const LONGEST_MATCH_LINE: usize = 4096;
/// A cut line keeps this much before its first hit, and this much after where the hit starts.
const CUT_BEFORE: usize = 200;
const CUT_AFTER: usize = 1000;

/// One line of ripgrep's JSON, as far as it's read.
#[derive(serde::Deserialize)]
struct RgLine {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    data: RgData,
}

#[derive(Default, serde::Deserialize)]
struct RgData {
    path: Option<RgText>,
    lines: Option<RgText>,
    line_number: Option<u64>,
    #[serde(default)]
    submatches: Vec<RgHit>,
    elapsed_total: Option<RgElapsed>,
}

/// Text ripgrep gives as `{"text": …}`, or as `{"bytes": …}` when it isn't UTF-8 (then None).
#[derive(serde::Deserialize)]
struct RgText {
    text: Option<String>,
}

#[derive(serde::Deserialize)]
struct RgHit {
    start: u64,
    end: u64,
}

#[derive(serde::Deserialize)]
struct RgElapsed {
    #[serde(default)]
    secs: u64,
    #[serde(default)]
    nanos: u64,
}

/// What one line of ripgrep's JSON says: a match (a long one cut around its first hit) or the summary. None for
/// the begin, end and context lines, and for anything that isn't ripgrep's JSON.
fn rg_said(line: &str) -> Option<TextSaid> {
    // Most lines are told apart without parsing them: the JSON starts with the type field, except ripgrep 15's
    // summary, which ends with it.
    if !line.starts_with(r#"{"type":"match""#) && !is_rg_summary(line) {
        return None;
    }
    let parsed: RgLine = serde_json::from_str(line).ok()?;
    match parsed.kind.as_str() {
        "match" => {
            let data = parsed.data;
            let mut found = TextMatch {
                path: data.path.and_then(|p| p.text).unwrap_or_default(),
                text: data.lines.and_then(|l| l.text),
                line_number: data.line_number,
                // Offsets that don't fit are dropped, not guessed.
                hits: data
                    .submatches
                    .iter()
                    .filter_map(|h| Some((usize::try_from(h.start).ok()?, usize::try_from(h.end).ok()?)))
                    .collect(),
                label: None,
            };
            cut_long(&mut found);
            Some(TextSaid::Matches(vec![found]))
        }
        "summary" => Some(TextSaid::Summary {
            elapsed_ms: parsed
                .data
                .elapsed_total
                .map(|e| nearest_f64(e.secs) * 1000. + nearest_f64(e.nanos) / 1e6),
        }),
        _ => None,
    }
}

/// ripgrep 15 writes the summary's fields in another order than the rest (`{"data":…,"type":"summary"}`).
fn is_rg_summary(line: &str) -> bool {
    line.starts_with(r#"{"type":"summary""#) || line.ends_with(r#""type":"summary"}"#)
}

/// A match whose line is longer than `LONGEST_MATCH_LINE`, cut to a window around its first hit ("…" marks each
/// cut end), with the hits' offsets moved to match and those outside dropped.
fn cut_long(found: &mut TextMatch) {
    let Some(text) = found.text.as_deref().filter(|text| text.len() > LONGEST_MATCH_LINE) else {
        return;
    };
    let first = found.hits.first().map_or(0, |&(start, _)| start).min(text.len());
    let from = text.floor_char_boundary(first.saturating_sub(CUT_BEFORE));
    let to = text.floor_char_boundary(first.saturating_add(CUT_AFTER));
    let head = if from > 0 { "…" } else { "" };
    let tail = if to < text.len() { "…" } else { "" };
    let shown = format!("{head}{}{tail}", text.cut(from..to));
    found.hits.retain_mut(|(start, end)| {
        if *start < from || *end > to {
            return false;
        }
        (*start, *end) = (*start - from + head.len(), *end - from + head.len());
        true
    });
    found.text = Some(shown);
}

/// A Documents search: PDFs', Office's, OpenDocument's and EPUBs' text, read by worker processes (doctext.rs).
/// Its matches arrive as `Event::Search`es, each with a label ("p. 3"), then a summary and the end. Returns the
/// folder as searched.
///
/// # Errors
///
/// When the folder isn't there, the query isn't a valid pattern, or the search is replaced by a newer one.
pub async fn run_doc_search(
    window: Window,
    request: doctext::DocSearch,
    search_id: String,
    max_results: Option<usize>,
    state: State<'_, AppState>,
) -> Result<String, SearchError> {
    let ticket = TEXT_SEARCH.fetch_add(1, Ordering::SeqCst) + 1;
    let search = state.search.clone();
    spawn_blocking(move || doc_search(window, request, search_id, max_results, &search, ticket)).await?
}

/// Searches the documents below the request's folder, on the calling thread; the folder as searched.
///
/// # Errors
///
/// When the folder isn't there, the query isn't a valid pattern, or the search is replaced by a newer one
/// ([`SearchError::Cancelled`]).
pub fn doc_search(
    window: Window,
    request: doctext::DocSearch,
    search_id: String,
    max_results: Option<usize>,
    search: &Slot,
    ticket: u64,
) -> Result<String, SearchError> {
    let folder = text_folder(&request.path)?;
    let pattern = doctext::pattern(&request)?;
    if !text_current(ticket) {
        return Err(SearchError::Cancelled);
    }
    search.kill();
    let run = doctext::begin();
    let max = match max_results {
        Some(0) | None => usize::MAX,
        Some(n) => n,
    };
    let base = std::path::PathBuf::from(&folder);
    spawn_named("glint-documents", move || {
        let emit = |said: TextSaid| {
            window.emit(host::Event::Search(SearchEvent {
                id: search_id.clone(),
                said,
            }));
        };
        doctext::search(run, &base, &request, &pattern, max, emit);
        emit(TextSaid::Finished);
    })
    .map_err(SearchError::Thread)?;
    Ok(folder)
}

/// Sends what ripgrep finds to the window as `Event::Search`es: its matches in batches, until it ends or
/// `max_results` matches came, then its summary, any error it gave, and the end. The search replaces the one
/// before, and Documents' run, unless a newer one (or Stop) came while it started: then it's stopped instead.
///
/// # Errors
///
/// When ripgrep's output can't be taken, or a newer search (or Stop) came while it started
/// ([`SearchError::Cancelled`]).
pub fn stream_search(
    window: Window,
    search_id: String,
    mut child: std::process::Child,
    max_results: Option<usize>,
    search: proc::Slot,
    ticket: u64,
) -> Result<(), SearchError> {
    let stdout = child.stdout.take().ok_or(SearchError::NoStdout)?;
    let mut stderr = child.stderr.take().ok_or(SearchError::NoStderr)?;
    // Replaces (and stops) any search still running.
    let pid = search
        .replace_if(child, || text_current(ticket))
        .ok_or(SearchError::Cancelled)?;
    doctext::cancel();

    // Drain stderr on its own thread so a chatty search can never block stdout.
    let stopper = search.clone();
    let stderr_reader = spawn_named("glint-search-errors", move || {
        let mut text = String::new();
        fsx::unreported(stderr.read_to_string(&mut text), fsx::Unreported::ChildMessages);
        text
    })
    .map_err(|e| {
        stopper.kill();
        SearchError::Thread(e)
    })?;

    spawn_named("glint-search", move || {
        let emit = |said: TextSaid| {
            window.emit(host::Event::Search(SearchEvent {
                id: search_id.clone(),
                said,
            }));
        };
        let reader = BufReader::new(stdout);
        let mut batch: Vec<TextMatch> = Vec::new();
        let mut last_emit = Instant::now();
        let mut total_matches = 0;
        let limit = match max_results {
            Some(0) | None => usize::MAX,
            Some(n) => n,
        };
        for line in reader.lines() {
            let Ok(line) = line else { break };
            match rg_said(&line) {
                Some(TextSaid::Matches(mut found)) => {
                    total_matches += found.len();
                    batch.append(&mut found);
                }
                // The summary comes after every match it counts.
                Some(said) => {
                    if !batch.is_empty() {
                        emit(TextSaid::Matches(std::mem::take(&mut batch)));
                    }
                    emit(said);
                }
                None => continue,
            }
            if !batch.is_empty() && (batch.len() >= 1000 || last_emit.elapsed() >= Duration::from_millis(50)) {
                emit(TextSaid::Matches(std::mem::take(&mut batch)));
                last_emit = Instant::now();
            }
            if total_matches >= limit {
                // Limit reached: kill this search — but not a newer one that already replaced it.
                search.kill_if(pid);
                break;
            }
        }
        if !batch.is_empty() {
            emit(TextSaid::Matches(batch));
        }

        // Surface real failures (e.g. an invalid regex); per-file errors are silenced by --no-messages.
        let errors = stderr_reader.join().unwrap_or_default();
        let _ = search.finish(pid);
        if total_matches == 0 && !errors.trim().is_empty() {
            emit(TextSaid::Error(errors.trim().to_string()));
        }
        emit(TextSaid::Finished);
    })
    .map_err(|e| {
        stopper.kill();
        SearchError::Thread(e)
    })?;
    Ok(())
}

/// Whether the setup program installed this copy (it leaves `uninstall.exe` next to the app; the Scoop
/// manifest deletes the one 7-Zip extracts). Only those update themselves: a Scoop or portable copy, or
/// a dev build, is updated by whatever put it there, so the app just links to the new release.
#[must_use]
pub fn installed_by_setup() -> bool {
    std::env::current_exe().is_ok_and(|exe| exe.with_file_name("uninstall.exe").exists())
}

/// The package this copy runs from, by its family name (`Name_PublisherId`), when it's an MSIX
/// package: the Microsoft Store's, which Windows keeps up to date. Windows keeps such a copy's writes
/// to the current user's registry to itself, so File Explorer's entries and the Run key can't be set
/// from it.
#[expect(unsafe_code, reason = "GetCurrentPackageFamilyName has no wrapper in glint-win yet")]
pub fn package_family() -> Option<&'static str> {
    use windows::Win32::{Foundation::ERROR_SUCCESS, Storage::Packaging::Appx::GetCurrentPackageFamilyName};
    // Process-wide because the package is the same for the whole run, and the call needs only one answer.
    static FAMILY: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FAMILY
        .get_or_init(|| {
            let mut name = [0u16; 256];
            let mut len = u32::try_from(name.len()).unwrap_or(u32::MAX);
            // APPMODEL_ERROR_NO_PACKAGE when it isn't one.
            // SAFETY: `name` is 256 units long and `len` says so.
            (unsafe { GetCurrentPackageFamilyName(&raw mut len, Some(windows::core::PWSTR(name.as_mut_ptr()))) }
                == ERROR_SUCCESS)
                .then(|| String::from_utf16_lossy(&name[..(len as usize).saturating_sub(1)]))
        })
        .as_deref()
}

/// Whether this copy runs from an MSIX package.
#[must_use]
pub fn packaged() -> bool {
    package_family().is_some()
}

/// The package family when this copy is the Microsoft Store's, installed from the Store (it runs from
/// Program Files\WindowsApps): the instant search service it turns on goes once that package does
/// (`shadui_index::store`). A test package installed from its folder (npm run msix -- --try) isn't one,
/// so taking it out leaves the service where it is.
#[must_use]
pub fn store_package() -> Option<&'static str> {
    let family = package_family()?;
    let apps = std::path::Path::new(&std::env::var_os("ProgramFiles")?).join("WindowsApps");
    let exe = std::env::current_exe().ok()?;
    exe.to_string_lossy()
        .to_lowercase()
        .starts_with(&apps.to_string_lossy().to_lowercase())
        .then_some(family)
}

/// Whether the Microsoft Store keeps this copy up to date (see `package_family`): then the app doesn't
/// look for updates itself.
#[must_use]
pub fn store_copy() -> bool {
    packaged()
}

/// Glint started by itself as a helper: reading a JSON, YAML or TOML file for its tree (jq), measuring folder
/// sizes (pdu's engine), the benchmark CLI, the document reader for Documents search, reading a RAR archive
/// (UnRAR), or the installer's tool installs. Its exit code once it has answered;
/// `None` for the app.
pub fn worker() -> Option<i32> {
    jq::worker()
        .or_else(sizes::worker)
        .or_else(bench::cli)
        .or_else(doctext::worker)
        .or_else(archive::rar::worker)
        .or_else(tools::cli)
        .or_else(retired::cli)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn match_line(text: &str, hits: &[(usize, usize)]) -> String {
        let submatches: Vec<serde_json::Value> = hits
            .iter()
            .map(|(s, e)| serde_json::json!({"match": {"text": text.cut(*s..*e)}, "start": s, "end": e}))
            .collect();
        format!(
            r#"{{"type":"match","data":{}}}"#,
            serde_json::json!({"path": {"text": "C:\\a.min.js"}, "lines": {"text": text}, "line_number": 1, "submatches": submatches})
        )
    }

    fn one_match(said: Option<TextSaid>) -> TextMatch {
        match said {
            Some(TextSaid::Matches(mut found)) if found.len() == 1 => found.remove(0),
            other => panic!("one match: {other:?}"),
        }
    }

    #[test]
    fn ripgreps_matches_and_summary_are_read_and_the_rest_is_skipped() {
        assert_eq!(rg_said(r#"{"type":"begin","data":{}}"#), None);
        assert_eq!(rg_said(r#"{"type":"end","data":{}}"#), None);
        assert_eq!(rg_said(""), None);
        assert_eq!(rg_said("not json"), None);
        let found = one_match(rg_said(&match_line("    the needle is here\n", &[(8, 14)])));
        assert_eq!(
            found,
            TextMatch {
                path: "C:\\a.min.js".into(),
                text: Some("    the needle is here\n".into()),
                line_number: Some(1),
                hits: vec![(8, 14)],
                label: None
            }
        );
        assert_eq!(
            rg_said(r#"{"type":"summary","data":{"elapsed_total":{"secs":1,"nanos":500000000}}}"#),
            Some(TextSaid::Summary {
                elapsed_ms: Some(1500.)
            })
        );
        // ripgrep 15 writes the summary with its type last.
        assert_eq!(
            rg_said(r#"{"data":{"elapsed_total":{"secs":2,"nanos":0}},"type":"summary"}"#),
            Some(TextSaid::Summary {
                elapsed_ms: Some(2000.)
            })
        );
        // A line given as bytes has no text, and still counts.
        let bytes = one_match(rg_said(
            r#"{"type":"match","data":{"path":{"text":"C:\\b.bin"},"lines":{"bytes":"/w=="},"line_number":3,"submatches":[]}}"#,
        ));
        assert_eq!((bytes.text, bytes.line_number), (None, Some(3)));
    }

    #[test]
    fn a_long_match_line_is_cut_around_its_first_hit() {
        let text = format!("{}needle{}é{}", "x".repeat(5000), "y".repeat(500), "z".repeat(5000));
        let at = 5000;
        let far = text.len() - 10;
        let found = one_match(rg_said(&match_line(&text, &[(at, at + 6), (far, far + 4)])));
        let shown = found.text.as_deref().unwrap();
        assert!(shown.len() < LONGEST_MATCH_LINE);
        assert!(shown.starts_with('…') && shown.ends_with('…'));
        assert_eq!(found.hits.len(), 1, "a hit outside what's kept is dropped");
        let (start, end) = found.hits[0];
        assert_eq!(shown.cut(start..end), "needle");
        assert_eq!(found.line_number, Some(1));
    }

    #[test]
    fn a_file_past_max_path_is_replaced_like_any_other() {
        let top = std::env::temp_dir().join(format!("glint-replace-{}", std::process::id()));
        let dir = top.join("d".repeat(120)).join("e".repeat(120));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("f".repeat(40));
        assert!(file.as_os_str().len() > 260);
        replace_contents(&file, b"one").unwrap();
        // The second write finds a file to replace.
        replace_contents(&file, b"two").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temp file is left");
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn a_temp_file_left_by_an_earlier_run_is_passed_over() {
        let top = std::env::temp_dir().join(format!("glint-replace-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(&top).unwrap();
        let file = top.join("f.txt");
        // What a run that ended mid-write leaves, when a later run gets its process id.
        let left = top.join(format!(".f.txt.{}.0.glint-tmp", std::process::id()));
        std::fs::write(&left, b"half").unwrap();
        replace_contents(&file, b"one").unwrap();
        replace_contents(&file, b"two").unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"two");
        assert_eq!(
            std::fs::read(&left).unwrap(),
            b"half",
            "it may be another write's: left alone"
        );
        assert_eq!(std::fs::read_dir(&top).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn a_file_held_for_a_moment_is_replaced_once_it_is_let_go() {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
        let top = std::env::temp_dir().join(format!("glint-replace-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(&top).unwrap();
        let file = top.join("f.txt");
        std::fs::write(&file, b"old").unwrap();
        // As a virus scanner or an indexer opens it: others may read it, none may replace it.
        let scanner = || {
            std::fs::OpenOptions::new()
                .read(true)
                .share_mode(FILE_SHARE_READ.0)
                .open(&file)
                .unwrap()
        };
        let held = scanner();
        let holder = thread::spawn(move || {
            thread::sleep(Duration::from_millis(50));
            drop(held);
        });
        replace_contents(&file, b"new").unwrap();
        holder.join().unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"new");

        // Held for good: it gives up, and the file is as it was.
        let held = scanner();
        assert!(replace_contents(&file, b"newer").is_err());
        drop(held);
        assert_eq!(std::fs::read(&file).unwrap(), b"new");
        assert_eq!(std::fs::read_dir(&top).unwrap().count(), 1, "no temp file is left");
        let _ = std::fs::remove_dir_all(&top);
    }

    #[test]
    fn a_file_written_whole_is_there_for_every_reader_while_two_write_it() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let top = std::env::temp_dir().join(format!("glint-whole-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(&top).unwrap();
        let file = &top.join("f.txt");
        let (one, two) = (vec![b'1'; 4096], vec![b'2'; 8192]);
        write_whole(file, &one).unwrap();
        let done = AtomicBool::new(false);
        thread::scope(|s| {
            // As another copy of Glint reads the ledger: a file it doesn't find is one it takes for empty. Windows
            // can refuse a read that lands while the file is being replaced ("Access is denied"); the ledger keeps
            // what it has then and reads again later, and so does this.
            let watcher = s.spawn(|| {
                let mut looks = 0;
                while !done.load(Ordering::Relaxed) {
                    let got = match std::fs::read(file) {
                        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => continue,
                        read => read.unwrap(),
                    };
                    assert!(
                        got == one || got == two,
                        "the old file or the new one, never half of one"
                    );
                    looks += 1;
                }
                looks
            });
            let writers = [&one, &two].map(|bytes| s.spawn(move || (0..50).try_for_each(|_| write_whole(file, bytes))));
            let wrote = writers.map(|w| w.join().unwrap());
            done.store(true, Ordering::Relaxed);
            assert!(watcher.join().unwrap() > 0);
            for w in wrote {
                w.unwrap();
            }
        });
        assert_eq!(std::fs::read_dir(&top).unwrap().count(), 1, "no temp file is left");
        let _ = std::fs::remove_dir_all(&top);
    }
}
