//! Find files by name: from the instant search index when its service runs (whole drives in
//! milliseconds), otherwise with the bundled fd, which also covers what the index can't (drives it
//! doesn't index, .gitignore rules). Results stream in either way, each with its size, date and
//! attributes.

use crate::AppState;
use crate::fsx::{Entry, entry_for_path, ms_since};
use crate::host::State;
use crate::host::ipc::Channel;
use crate::proc::{self, Slot};
use glint_model::marks::{Beside, Line, Marks, Wanted, tidy};
use glint_model::paths::path_key;
use glint_query::{Filters, Kind, MarksFilter, Prop, QueryError, parse, without_marks, without_props};
use shadui_index::query::NameMatcher;
use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// Why a search couldn't run. A failure after it starts is sent as [`FindEvent::Error`].
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Type part of a file name to search for")]
    NoQuery,
    #[error(
        "No file is all of that: width:, height:, taken: and camera: go with photos and videos, artist: and album: with songs, duration: with videos and songs."
    )]
    NoSuchFiles,
    #[error(transparent)]
    Query(#[from] QueryError),
    #[error(transparent)]
    NoFd(#[from] proc::Missing),
    #[error("Failed to start fd: {0}")]
    StartFd(io::Error),
    #[error("Failed to open fd's output")]
    NoOutput,
    #[error("Failed to open fd's errors")]
    NoErrors,
    /// What fd printed.
    #[error("{0}")]
    Fd(String),
    /// The search's thread panicked; `panics.log` has what it said.
    #[error("Glint's search stopped on an error of its own (see panics.log)")]
    Panicked,
}

/// What the index is asked besides the words.
#[derive(Debug, Clone, Copy, Default)]
pub struct IndexOptions {
    /// When nothing matches as typed, the index looks again with typos allowed (a word an edit or two
    /// from the start of a name's word); fd doesn't.
    pub fuzzy: bool,
    /// The index sends the best `max_results` of every drive's matches, best first, instead of the first
    /// ones it comes to (quick search's and Files' order; fd's stays its own).
    pub rank: bool,
    /// Plain words also look in tags and comments (a hit says which it was: [`FindEvent::Marked`]). Sent only to a
    /// service that is this app's version, which is the one that knows it.
    pub marks: bool,
}

#[derive(Debug, Clone)]
pub struct FindOptions {
    /// Include hidden and system files.
    pub hidden: bool,
    /// Respect .gitignore and .ignore files.
    pub respect_ignore: bool,
    /// Names or globs to skip, e.g. `node_modules`.
    pub exclude: Vec<String>,
    pub max_results: Option<usize>,
    pub index: IndexOptions,
}

/// Who answers a search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    /// The instant search index.
    Index,
    /// fd, reading the disk.
    Fd,
    /// The index for the folders it covers, fd for the rest.
    IndexAndFd,
    /// A folder in an archive: the archive's own list of entries, by its format ("zip", "7z"…).
    Archive(&'static str),
}

/// Its name as a status line writes it: never translated.
impl std::fmt::Display for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Engine::Index => "index",
            Engine::Fd => "fd",
            Engine::IndexAndFd => "index + fd",
            Engine::Archive(format) => format,
        })
    }
}

/// What a search sends as it goes: who answers, what it found (in batches, each with its own path), how it ended.
#[derive(Clone, Debug)]
pub enum FindEvent {
    Started {
        engine: Engine,
    },
    Found(Vec<Entry>),
    /// The paths of a batch found by a comment or a tag, with their bits ([`HIT_BY_COMMENT`], [`HIT_BY_TAG`]), sent
    /// right before the `Found` batch that holds them (with property filters, before the checked ones follow).
    /// A search without `marks`, and fd, send none.
    ///
    /// [`HIT_BY_COMMENT`]: shadui_index::proto::HIT_BY_COMMENT
    /// [`HIT_BY_TAG`]: shadui_index::proto::HIT_BY_TAG
    Marked(Vec<(String, u8)>),
    Error {
        message: String,
    },
    /// `fuzzy`: nothing matched as typed, and the index found these close matches.
    Finished {
        count: usize,
        elapsed: f64,
        limited: bool,
        fuzzy: bool,
    },
}

fn tell(channel: &Channel<FindEvent>, event: FindEvent) {
    let _ = channel.send(event);
}

/// The searches in flight, one per lane (each tab searches on its own), so a newer search in the
/// same tab, or Stop, can end one.
#[derive(Clone, Default)]
pub struct Finds(Arc<Mutex<HashMap<String, Run>>>);

impl std::fmt::Debug for Finds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Finds").finish_non_exhaustive()
    }
}

/// One search: the flag that stops the index's answer, what ends its wait for the service at once, and fd's
/// process.
#[derive(Clone, Default)]
struct Run {
    stop: Arc<AtomicBool>,
    index: Arc<IndexCancel>,
    fd: Slot,
}

type IndexCancel = shadui_index::client::Cancel;
impl Run {
    fn end(&self) {
        self.stop.store(true, Ordering::SeqCst);
        // The service's answer isn't waited for: its pipe closes now, and the service stops scanning for it.
        self.index.cancel();
        self.fd.kill();
    }
}

impl Finds {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Run>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts a search in `lane`, ending the one before it there.
    fn start(&self, lane: &str) -> Run {
        let run = Run::default();
        let previous = self.lock().insert(lane.to_string(), run.clone());
        if let Some(previous) = previous {
            previous.end();
        }
        run
    }

    /// Ends the lane's search, if one runs.
    fn stop(&self, lane: &str) {
        let run = self.lock().remove(lane);
        if let Some(run) = run {
            run.end();
        }
    }

    /// Ends every lane's search.
    pub fn stop_all(&self) {
        let runs: Vec<Run> = self.lock().drain().map(|(_, run)| run).collect();
        for run in runs {
            run.end();
        }
    }

    /// Forgets `run` once it's done, unless a newer search in the lane replaced it.
    fn finished(&self, lane: &str, run: &Run) {
        let mut runs = self.lock();
        if runs
            .get(lane)
            .is_some_and(|current| Arc::ptr_eq(&current.stop, &run.stop))
        {
            runs.remove(lane);
        }
    }
}

/// fd arguments for a query: every term must match the file name (like Everything), case-insensitively.
/// Terms with * or ? are globs over the whole name; the rest match anywhere in it.
///
/// # Errors
///
/// When the query is empty ([`Error::NoQuery`]) or can't be parsed.
pub(crate) fn fd_args(query: &str, roots: &[String], options: &FindOptions) -> Result<Vec<String>, Error> {
    let (terms, filters) = parse(query)?;
    if terms.is_empty() && filters.is_empty() {
        return Err(Error::NoQuery);
    }
    let full_path = terms.iter().any(|t| glint_query::is_path_term(t));
    // Filters alone search every name.
    let glob = !full_path && (terms.is_empty() || terms.iter().any(|t| t.contains(['*', '?'])));
    let mut patterns = terms.into_iter().map(|t| {
        if full_path {
            full_path_regex(&t)
        } else if glob && !t.contains(['*', '?']) {
            format!("*{t}*")
        } else {
            t
        }
    });

    let mut args: Vec<String> = ["--color=never", "--absolute-path", "--ignore-case"]
        .map(String::from)
        .into();
    // Over full paths, fd's globs don't reach across `\`: its patterns are regular expressions there.
    if full_path {
        args.push("--full-path".into());
    } else {
        args.push(if glob { "--glob" } else { "--fixed-strings" }.into());
    }
    if options.hidden {
        args.push("--hidden".into());
    }
    if !options.respect_ignore {
        args.push("--no-ignore".into());
    }
    for exclude in options.exclude.iter().filter(|e| !e.trim().is_empty()) {
        args.push(format!("--exclude={}", exclude.trim()));
    }
    if let Some(max) = options.max_results.filter(|&n| n > 0) {
        args.push(format!("--max-results={max}"));
    }
    // The index's filters as fd's flags: its --size counts files only, as the index does.
    args.extend(filters.exts.iter().map(|ext| format!("--extension={ext}")));
    args.extend(filters.min_size.map(|min| format!("--size=+{min}b")));
    args.extend(filters.max_size.map(|max| format!("--size=-{max}b")));
    args.extend(filters.newer_than.map(|secs| format!("--changed-within={secs}s")));
    args.extend(filters.older_than.map(|secs| format!("--changed-before={secs}s")));
    if filters.files_only() {
        args.push("--type=file".into());
    } else if filters.kind == Some(Kind::Folders) {
        args.push("--type=directory".into());
    }
    let first = patterns.next().unwrap_or_else(|| "*".into());
    args.extend(patterns.map(|p| format!("--and={p}")));
    args.push("--".into());
    args.push(first);
    args.extend(roots.iter().cloned());
    Ok(args)
}

/// A term as a regular expression over the full paths fd matches with --full-path, as the index
/// matches it: a path term anywhere in the path, a name term in its last part. `*` is any run of
/// characters (within the name, for a name term), `?` one.
fn full_path_regex(term: &str) -> String {
    let path = glint_query::is_path_term(term);
    let (any, one) = if path { (".*", ".") } else { (r"[^\\/]*", r"[^\\/]") };
    let body: String = glint_query::clean_term(term)
        .chars()
        .map(|c| match c {
            '*' => any.into(),
            '?' => one.into(),
            c => regex::escape(c.encode_utf8(&mut [0; 4])),
        })
        .collect();
    match (path, term.contains(['*', '?'])) {
        (true, _) => body,
        (false, true) => format!(r"(?:^|[\\/]){body}$"),
        (false, false) => format!(r"{body}[^\\/]*$"),
    }
}

/// What a query asks of fd, and of the marks: the query without its marks terms (fd reads names; "*" when
/// nothing else is left), and the filter its marks terms make (glint-model's, which agrees with the index's).
fn fd_side(query: &str) -> (String, Wanted) {
    let (wanted, _) = Wanted::parse(&glint_model::entries::terms(&query.to_lowercase()));
    if wanted.is_empty() {
        return (query.to_string(), wanted);
    }
    let rest = without_marks(query);
    (if rest.trim().is_empty() { "*".to_string() } else { rest }, wanted)
}

/// What a search with marks terms asks of each item: the filter, every folder's `.glint-marks` read once for
/// the whole search (four threads share them), and the ledger as it was when the search began.
struct MarkedBy {
    wanted: Wanted,
    folders: Mutex<HashMap<String, Arc<OnceLock<Option<Beside>>>>>,
    /// By path as `path_key` makes it.
    ledger: HashMap<String, Line>,
    #[cfg(test)]
    sidecar_reads: AtomicUsize,
}

impl MarkedBy {
    fn new(wanted: Wanted) -> Self {
        let lines = crate::marks::ledger::shared()
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .lines()
            .cloned()
            .collect();
        Self::with(wanted, lines)
    }

    fn with(wanted: Wanted, lines: Vec<Line>) -> Self {
        let ledger = lines.into_iter().map(|line| (path_key(&line.name), line)).collect();
        MarkedBy {
            wanted,
            folders: Mutex::new(HashMap::new()),
            ledger,
            #[cfg(test)]
            sidecar_reads: AtomicUsize::new(0),
        }
    }

    /// The folder's sidecar: read by whichever thread asks first, while the others asking for it wait.
    fn sidecar(&self, folder: &Path) -> Arc<OnceLock<Option<Beside>>> {
        let key = folder.to_string_lossy().to_lowercase();
        let cell = self
            .folders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key)
            .or_default()
            .clone();
        cell.get_or_init(|| {
            #[cfg(test)]
            self.sidecar_reads.fetch_add(1, Ordering::SeqCst);
            crate::marks::beside::read(folder)
        });
        cell
    }

    /// An item's marks, from the first home that has any (as `marks::read` does).
    fn marks(&self, path: &str) -> Marks {
        if let Some(marks) = crate::marks::streams::read(Path::new(path)) {
            return tidy(&marks);
        }
        let item = Path::new(path.trim_end_matches(['\\', '/']));
        if let (Some(folder), Some(name)) = (item.parent().filter(|f| !f.as_os_str().is_empty()), item.file_name()) {
            let side = self.sidecar(folder);
            let name = name.to_string_lossy();
            if let Some(line) = side
                .get()
                .and_then(Option::as_ref)
                .and_then(|b| crate::marks::beside::line(b, &name))
                .filter(|l| !l.marks.is_empty())
            {
                return tidy(&line.marks);
            }
        }
        self.ledger
            .get(&path_key(path))
            .filter(|l| !l.marks.is_empty())
            .map(|l| tidy(&l.marks))
            .unwrap_or_default()
    }

    fn accepts(&self, path: &str) -> bool {
        self.wanted.accepts(&self.marks(path))
    }

    /// The ledger's items under `roots` that the filter wants and whose names hold `names`, which
    /// `seen` (keyed by `path_key`) doesn't have yet: what fd can't see.
    fn ledger_adds(&self, roots: &[String], names: &[String], seen: &HashSet<String>) -> Vec<Entry> {
        let matcher = NameMatcher::from_terms(names.to_vec());
        let roots: Vec<String> = roots.iter().map(|r| path_key(r)).collect();
        let mut found: Vec<Entry> = Vec::new();
        for (key, line) in &self.ledger {
            let under = roots
                .iter()
                .filter_map(|root| key.strip_prefix(root.as_str()))
                .any(|below| below.starts_with(['\\', '/']));
            let marks = tidy(&line.marks);
            if !under || seen.contains(key) || marks.is_empty() || !self.wanted.accepts(&marks) {
                continue;
            }
            let path = line.name.trim_end_matches(['\\', '/']);
            let name = Path::new(path)
                .file_name()
                .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned());
            let lower = name.to_lowercase();
            let folded = (!name.is_ascii()).then_some(lower.as_bytes());
            if matcher.matches_in(name.as_bytes(), folded, key.as_bytes()) {
                found.push(entry_for_path(Path::new(path), false));
            }
        }
        found.sort_by(|a, b| a.path.cmp(&b.path));
        found
    }
}

/// Sends results in batches: up to 10,000 at a time, at least every 40 ms.
struct Out<'a> {
    channel: &'a Channel<FindEvent>,
    batch: Vec<Entry>,
    sent: Instant,
    count: usize,
    started: bool,
    /// With property filters (width:, taken:…): what's found goes to be read first (`check`), not
    /// straight to the app.
    /// The entry travels with whether its marks are still to be checked (what fd found: the index reads
    /// marks itself).
    check: Option<mpsc::SyncSender<(Entry, bool)>>,
    /// Set while fd's results are sent: they are checked against the marks filter by the same threads.
    marks: bool,
    /// Found by a comment or a tag since the last flush: sent as `Marked` just before the batch holding them.
    marked: Vec<(String, u8)>,
}

impl<'a> Out<'a> {
    fn new(channel: &'a Channel<FindEvent>, check: Option<mpsc::SyncSender<(Entry, bool)>>) -> Self {
        Out {
            channel,
            batch: Vec::new(),
            sent: Instant::now(),
            count: 0,
            started: false,
            check,
            marks: false,
            marked: Vec::new(),
        }
    }

    /// An entry the index found, with how (0: by its name).
    fn push_hit(&mut self, entry: Entry, by: u8) {
        if let Some(path) = entry.path.as_ref().filter(|_| by != 0) {
            self.marked.push((path.to_string_lossy().into_owned(), by));
        }
        self.push(entry);
    }

    fn flush_marked(&mut self) {
        if !self.marked.is_empty() {
            let _ = self.channel.send(FindEvent::Marked(std::mem::take(&mut self.marked)));
        }
    }

    fn started(&mut self, engine: Engine) {
        if !std::mem::replace(&mut self.started, true) {
            tell(self.channel, FindEvent::Started { engine });
        }
    }

    fn push(&mut self, entry: Entry) {
        self.count += 1;
        if let Some(check) = &self.check {
            let _ = check.send((entry, self.marks));
            if self.marked.len() >= 1000 {
                self.flush_marked();
            }
            return;
        }
        self.batch.push(entry);
        if self.batch.len() >= 10_000 || self.sent.elapsed() >= Duration::from_millis(40) {
            self.flush();
        }
    }

    fn flush(&mut self) {
        self.flush_marked();
        if !self.batch.is_empty() {
            let _ = self.channel.send(FindEvent::Found(std::mem::take(&mut self.batch)));
            self.sent = Instant::now();
        }
    }
}

/// What the index answered: the folders it couldn't (searched with fd instead), whether it stopped at
/// the result limit, and whether these are close matches.
struct Answered {
    skipped: Vec<String>,
    limited: bool,
    fuzzy: bool,
}

/// Asks the index service. None when it isn't running, isn't allowed, or covers none of `roots`.
fn search_index(
    roots: &[String],
    query: &str,
    options: &FindOptions,
    stop: &AtomicBool,
    cancel: &IndexCancel,
    out: &mut Out<'_>,
) -> Option<Answered> {
    use shadui_index::client::{self, Event};
    let request = index_request(roots, query, options, options.index.marks && same_service());
    let mut answered = None;
    // A failure halfway keeps what arrived; one before the plan leaves everything to fd.
    let _ = client::search_until(&request, cancel, |event| {
        if stop.load(Ordering::SeqCst) {
            return false;
        }
        match event {
            Event::Plan { indexed, skipped } => {
                if indexed.is_empty() {
                    return false;
                }
                out.started(if skipped.is_empty() {
                    Engine::Index
                } else {
                    Engine::IndexAndFd
                });
                answered = Some(Answered {
                    skipped,
                    limited: false,
                    fuzzy: false,
                });
            }
            Event::Hits(hits) => add_hits(hits, out),
            Event::Done { limited, fuzzy, .. } => {
                if let Some(answered) = answered.as_mut() {
                    (answered.limited, answered.fuzzy) = (limited, fuzzy);
                }
            }
        }
        true
    });
    answered
}

/// The request for the index. `marks` is whether the service is known to read it.
fn index_request(
    roots: &[String],
    query: &str,
    options: &FindOptions,
    marks: bool,
) -> shadui_index::proto::SearchRequest {
    shadui_index::proto::SearchRequest {
        query: query.to_string(),
        roots: roots.to_vec(),
        hidden: options.hidden,
        exclude: options.exclude.clone(),
        max_results: options.max_results,
        matching: shadui_index::proto::SearchMatching {
            fuzzy: options.index.fuzzy,
            rank: options.index.rank,
        },
        answer: shadui_index::proto::SearchAnswer {
            marks,
            count_only: false,
        },
    }
}

/// A batch of the index's hits becomes entries; the ones found by a comment or a tag are told as `Marked`.
fn add_hits(hits: Vec<shadui_index::proto::Hit>, out: &mut Out<'_>) {
    for hit in hits {
        let name = hit.path.rsplit('\\').next().unwrap_or(&hit.path).into();
        let by = hit.by;
        out.push_hit(
            Entry {
                name,
                path: Some(hit.path.into()),
                dir: hit.dir,
                size: hit.size,
                modified: hit.modified,
                attrs: hit.attrs,
            },
            by,
        );
    }
}

/// Whether the running service is this app's version (so it reads every filter this app knows). Asked before
/// every search with a filter or a path (as each key is typed), and the service counts every record to answer,
/// so the answer is kept a minute; a service that didn't answer is asked again next time.
pub(crate) fn same_service() -> bool {
    static KNOWN: std::sync::Mutex<Option<(bool, std::time::Instant)>> = std::sync::Mutex::new(None);
    const KNOWN_FOR: std::time::Duration = std::time::Duration::from_secs(60);
    if let Some((same, at)) = *KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
        && at.elapsed() < KNOWN_FOR
    {
        return same;
    }
    let Ok(status) = shadui_index::client::status() else {
        return false;
    };
    let same = status.version == shadui_index::VERSION;
    *KNOWN.lock().unwrap_or_else(PoisonError::into_inner) = Some((same, std::time::Instant::now()));
    same
}

/// Whether the running service reads all of a query: an older one reads ext: and the like, and paths
/// (src\lib, path:docs), as part of a name and finds nothing, so fd answers those until it's updated.
/// Asking it can wait on its pipe.
pub(crate) fn service_reads(terms: &[String], filters: &Filters) -> bool {
    any_service_reads(terms, filters) || same_service()
}

/// A query of names alone, which every version of the service reads.
fn any_service_reads(terms: &[String], filters: &Filters) -> bool {
    filters.is_empty() && !terms.iter().any(|t| glint_query::is_path_term(t))
}

/// Searches `roots` with fd, streaming what it finds. Returns whether it hit `options.max_results`.
///
/// # Errors
///
/// When fd can't be started or its output can't be read, or the query has no terms.
fn search_fd(
    slot: &Slot,
    roots: &[String],
    query: &str,
    options: &FindOptions,
    out: &mut Out<'_>,
) -> Result<bool, Error> {
    let args = fd_args(query, roots, options)?;
    let mut command = proc::tool("fd")?;
    command
        .args(&args)
        // fd prints "/" separators when it thinks it runs under MSYS (e.g. a dev build started from Git Bash).
        .env_remove("MSYSTEM")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = proc::spawn_tool(&mut command).map_err(Error::StartFd)?;
    let stdout = child.stdout.take().ok_or(Error::NoOutput)?;
    let mut stderr = child.stderr.take().ok_or(Error::NoErrors)?;
    let pid = slot.replace(child);

    let stderr_reader = crate::named_thread("fd-stderr", move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });
    let before = out.count;
    for line in BufReader::new(stdout).lines() {
        let Ok(line) = line else { break };
        // fd marks folders with a trailing separator.
        let dir = line.ends_with(['\\', '/']);
        let path = line.trim_end_matches(['\\', '/']);
        if !path.is_empty() {
            out.push(entry_for_path(Path::new(path), dir));
        }
    }
    let found = out.count - before;
    let errors = stderr_reader.join().unwrap_or_default();
    // A stopped search ends quietly, and so do warnings about folders fd can't open (it still exits
    // 0); only a run that failed (a missing folder, a bad pattern) reports what fd said.
    if slot.finish(pid).is_some_and(|status| !status.success()) && found == 0 && !errors.trim().is_empty() {
        return Err(Error::Fd(errors.trim().to_string()));
    }
    Ok(options.max_results.is_some_and(|max| max > 0 && found >= max))
}

/// Narrows the query to the files that can say what the properties ask, and parses it again.
///
/// # Errors
///
/// When no file can say what the properties ask ([`Error::NoSuchFiles`]), or the narrowed query can't be parsed.
fn narrow_to_props(query: String, filters: Filters, props: &[Prop]) -> Result<(String, Filters), Error> {
    if props.is_empty() {
        return Ok((query, filters));
    }
    let exts = crate::media::exts_for(props);
    if exts.is_empty() {
        return Err(Error::NoSuchFiles);
    }
    let mut narrowed = without_props(&query);
    if filters.exts.is_empty() {
        narrowed = format!("{narrowed} ext:{}", exts.join(";")).trim().to_string();
    }
    let filters = parse(&narrowed)?.1;
    Ok((narrowed, filters))
}

/// What the threads that read properties and marks share while a search runs.
#[derive(Clone, Copy)]
struct Checker<'a> {
    checks: &'a Mutex<mpsc::Receiver<(Entry, bool)>>,
    held: &'a AtomicUsize,
    props: &'a [Prop],
    marked: &'a Option<MarkedBy>,
    seen: &'a Mutex<HashSet<String>>,
    stop: &'a AtomicBool,
    slot: &'a Slot,
    index_cancel: &'a IndexCancel,
    wanted: Option<usize>,
    marks_only: bool,
}

impl Checker<'_> {
    /// The next entry to check; None once what finds them is done.
    fn next(&self) -> Option<(Entry, bool)> {
        self.checks.lock().unwrap_or_else(PoisonError::into_inner).recv().ok()
    }

    /// Stops the index and fd.
    fn halt(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.index_cancel.cancel();
        self.slot.kill();
    }

    /// `check`, and when it panics: the search stops, and this thread goes on taking what is left. What finds it
    /// would otherwise wait for good once the queue is full and the last thread reading it is gone. The panic then
    /// goes on to the search's thread, which says the search failed.
    fn run(&self, channel: &Channel<FindEvent>) {
        if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.check(channel))) {
            self.halt();
            while self.next().is_some() {}
            std::panic::resume_unwind(panic);
        }
    }

    /// Reads what the index and fd found, until they are done or the search stops.
    fn check(&self, channel: &Channel<FindEvent>) {
        let mut out = Out::new(channel, None);
        out.started = true;
        while let Some((entry, marks_too)) = self.next() {
            // Stopped: what's left is passed over, so what finds it never waits.
            if self.stop.load(Ordering::SeqCst) {
                continue;
            }
            let text = entry.path.as_ref().map(|path| path.to_string_lossy());
            let path = text.as_deref();
            if !self.props.is_empty()
                && !path.is_some_and(|path| crate::media::matches(path, entry.size, entry.modified, self.props))
            {
                continue;
            }
            if let Some(marked) = self.marked {
                if marks_too && !path.is_some_and(|path| marked.accepts(path)) {
                    continue;
                }
                if self.marks_only
                    && let Some(path) = path
                {
                    self.seen
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(path_key(path));
                }
            }
            if self
                .wanted
                .is_some_and(|w| self.held.fetch_add(1, Ordering::SeqCst) >= w)
            {
                // The limit: the index and fd stop too.
                self.halt();
                continue;
            }
            if self.wanted.is_none() {
                self.held.fetch_add(1, Ordering::SeqCst);
            }
            out.push(entry);
        }
        out.flush();
    }
}

/// What one search looks through and sends its results to.
struct Pass<'a> {
    roots: &'a [String],
    query: &'a str,
    terms: &'a [String],
    props: &'a [Prop],
    wanted: Option<usize>,
    run: &'a Run,
    on_event: &'a Channel<FindEvent>,
}

impl Pass<'_> {
    /// Searches the archive's list, or the index then fd, with four threads reading what is found when `checkers`
    /// is given: the count, whether the limit was hit, and whether the index looked again with typos allowed.
    fn find(
        &self,
        options: FindOptions,
        index_reads: bool,
        marks: bool,
        checkers: Option<(Checker<'_>, mpsc::SyncSender<(Entry, bool)>)>,
    ) -> (usize, bool, bool) {
        let checking = !self.props.is_empty();
        thread::scope(|scope| {
            let to_check = checkers.map(|(checker, to_check)| {
                for _ in 0..4 {
                    let channel = self.on_event.clone();
                    scope.spawn(move || checker.run(&channel));
                }
                to_check
            });
            let mut out = Out::new(self.on_event, to_check);
            // A folder in an archive: searched in the archive's own list of entries.
            if let [root] = self.roots
                && let Some(limited) = self.archive(root, &options, checking, &mut out)
            {
                return (out.count, limited, false);
            }
            let (limited, fuzzy) = self.index_then_fd(options, index_reads, marks, &mut out);
            out.flush();
            (out.count, limited, fuzzy)
        })
    }

    /// Searches a folder in an archive. Whether it hit the limit; None when `root` isn't in an archive.
    fn archive(&self, root: &str, options: &FindOptions, checking: bool, out: &mut Out<'_>) -> Option<bool> {
        let on_event = self.on_event;
        let searched = crate::archive::search(
            root,
            self.query,
            options.hidden,
            &options.exclude,
            options.max_results,
            &self.run.stop,
            &mut |entry| {
                if !checking {
                    out.push(entry);
                }
            },
        )?;
        let mut limited = false;
        match searched {
            Ok(_) if checking => tell(
                on_event,
                FindEvent::Error {
                    message: "Photo, video and music filters don't look inside archives: they read files on disk."
                        .into(),
                },
            ),
            Ok((engine, hit_limit)) => {
                out.started(Engine::Archive(engine));
                limited = hit_limit;
            }
            Err(e) => {
                out.flush();
                tell(on_event, FindEvent::Error { message: e.to_string() });
            }
        }
        out.flush();
        Some(limited)
    }

    /// Asks the index, then fd for what it left. Whether it hit the limit, and whether the index looked again
    /// with typos allowed.
    fn index_then_fd(&self, options: FindOptions, index_reads: bool, marks: bool, out: &mut Out<'_>) -> (bool, bool) {
        let (stop, slot) = (&self.run.stop, &self.run.fd);
        let mut fd_roots = self.roots.to_vec();
        let (mut limited, mut fuzzy) = (false, false);
        // .gitignore rules are fd's alone; anything else goes to the index first.
        if !options.respect_ignore
            && index_reads
            && let Some(answered) = search_index(self.roots, self.query, &options, stop, &self.run.index, out)
        {
            (fd_roots, limited, fuzzy) = (answered.skipped, answered.limited, answered.fuzzy);
        }
        let left = options
            .max_results
            .filter(|&m| m > 0)
            .map(|m| m.saturating_sub(out.count));
        if !fd_roots.is_empty() && !stop.load(Ordering::SeqCst) && left != Some(0) {
            out.started(Engine::Fd);
            // fd doesn't read marks: it gets the rest of the query, and what it finds is checked.
            let (fd_query, _) = fd_side(self.query);
            out.marks = marks;
            let options = FindOptions {
                max_results: left,
                ..options
            };
            match search_fd(slot, &fd_roots, &fd_query, &options, out) {
                Ok(hit_limit) => limited |= hit_limit,
                Err(e) => {
                    out.flush();
                    tell(self.on_event, FindEvent::Error { message: e.to_string() });
                }
            }
        } else if !fd_roots.is_empty() {
            limited = true;
        }
        (limited, fuzzy)
    }

    /// Adds what the ledger knows of to the count; the count and whether the limit was hit, after it.
    fn join_ledger(
        &self,
        marked: &MarkedBy,
        seen: Mutex<HashSet<String>>,
        mut count: usize,
        mut limited: bool,
    ) -> (usize, bool) {
        let seen = seen.into_inner().unwrap_or_else(PoisonError::into_inner);
        let mut more: Vec<Entry> = marked.ledger_adds(self.roots, self.terms, &seen);
        more.retain(|e| {
            self.props.is_empty()
                || e.path
                    .as_ref()
                    .is_some_and(|p| crate::media::matches(&p.to_string_lossy(), e.size, e.modified, self.props))
        });
        let room = self.wanted.map_or(usize::MAX, |w| w.saturating_sub(count));
        limited |= more.len() > room;
        more.truncate(room);
        count += more.len();
        if !more.is_empty() {
            tell(self.on_event, FindEvent::Found(more));
        }
        (count, limited)
    }
}

/// Runs a search on its thread. One that panics is stopped and says it failed: without that the interface would
/// take what had come until then for all there is. Nothing follows the error. The stream closes with the thread,
/// which is how a search's end is known when it doesn't say `Finished`.
fn run_search(run: &Run, on_event: &Channel<FindEvent>, search: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(search)).is_err() {
        run.end();
        tell(
            on_event,
            FindEvent::Error {
                message: Error::Panicked.to_string(),
            },
        );
    }
}

/// A query as the index and fd are given it, with what is read here of the files they find.
struct Search {
    roots: Vec<String>,
    query: String,
    terms: Vec<String>,
    filters: Filters,
    props: Vec<Prop>,
    wanted_marks: Wanted,
    marks_only: bool,
    options: FindOptions,
}

impl Search {
    /// Parses `query`, narrowed to the files that can say what its property filters ask.
    ///
    /// # Errors
    ///
    /// When the query is empty or can't be parsed, or no file can say what its property filters ask.
    fn new(roots: Vec<String>, query: String, options: FindOptions) -> Result<Self, Error> {
        let (terms, filters) = parse(&query)?;
        if terms.is_empty() && filters.is_empty() {
            return Err(Error::NoQuery);
        }
        // What photos, videos and songs say of themselves (width:, taken:, artist:…) is read here: the
        // index and fd get the query without it, narrowed to the files that can say it.
        let props = filters.props.clone();
        // Whether the marks (and the names) are all a query asks: only then can what only this PC knows of be judged.
        let marks_only = Filters {
            marks: MarksFilter::default(),
            props: Vec::new(),
            ..filters.clone()
        } == Filters::default();
        let (query, filters) = narrow_to_props(query, filters, &props)?;
        // What the marks terms ask is read here for what fd finds (and for what only this PC knows of): the index
        // reads them itself, fd is given the query without them.
        let (_, wanted_marks) = fd_side(&query);
        Ok(Search {
            roots,
            query,
            terms,
            filters,
            props,
            wanted_marks,
            marks_only,
            options,
        })
    }

    /// Runs the search on this thread, then adds what only this PC knows of and sends `Finished`.
    fn run(self, run: &Run, on_event: &Channel<FindEvent>) {
        let Search {
            roots,
            query,
            terms,
            filters,
            props,
            wanted_marks,
            marks_only,
            options,
        } = self;
        // Until an older service is updated, fd answers queries with filters or paths. Asking it can wait
        // on its pipe, so it's asked here.
        let index_reads = service_reads(&terms, &filters);
        let started = Instant::now();
        // With properties to check, the index and fd find every candidate, which four threads read
        // (each file once a session): the limit is on what holds them.
        let wanted = options.max_results.filter(|&m| m > 0);
        let checking = !props.is_empty();
        // Properties and marks are read by four threads (each file once a session) after the index and fd.
        let marked = (!wanted_marks.is_empty()).then(|| MarkedBy::new(wanted_marks));
        let threaded = checking || marked.is_some();
        let seen: Mutex<HashSet<String>> = Mutex::new(HashSet::new());
        let options = if threaded {
            FindOptions {
                max_results: None,
                ..options
            }
        } else {
            options
        };
        let (to_check, checks) = mpsc::sync_channel::<(Entry, bool)>(1024);
        let checks = Mutex::new(checks);
        let held = AtomicUsize::new(0);
        let pass = Pass {
            roots: &roots,
            query: &query,
            terms: &terms,
            props: &props,
            wanted,
            run,
            on_event,
        };
        let checker = Checker {
            checks: &checks,
            held: &held,
            props: &props,
            marked: &marked,
            seen: &seen,
            stop: &run.stop,
            slot: &run.fd,
            index_cancel: &run.index,
            wanted,
            marks_only,
        };
        let checkers = threaded.then_some((checker, to_check));
        let (count, limited, fuzzy) = pass.find(options, index_reads, marked.is_some(), checkers);
        // Checked: as many as held, up to the limit.
        let (mut count, mut limited) = if threaded {
            let held = held.into_inner();
            (wanted.map_or(held, |w| held.min(w)), wanted.is_some_and(|w| held > w))
        } else {
            (count, limited)
        };
        // What only this PC knows of (marks in the ledger: inside an archive, on a remote) joins what was found.
        if let Some(marked) = marked
            .as_ref()
            .filter(|_| marks_only && !run.stop.load(Ordering::SeqCst))
        {
            (count, limited) = pass.join_ledger(marked, seen, count, limited);
        }
        tell(
            on_event,
            FindEvent::Finished {
                count,
                elapsed: ms_since(started),
                limited,
                fuzzy,
            },
        );
    }
}

/// Searches `roots` by name for the tab `lane`, stopping that tab's previous search (another tab's
/// keeps going).
///
/// # Errors
///
/// When the query is empty or can't be parsed, or no file can say what its property filters ask.
pub fn find_files(
    state: &State<'_, AppState>,
    roots: Vec<String>,
    query: String,
    options: FindOptions,
    on_event: Channel<FindEvent>,
    lane: String,
) -> Result<(), Error> {
    let search = Search::new(roots, query, options)?;
    let run = state.finds.start(&lane);
    let finds = state.finds.clone();
    crate::named_thread("find", move || {
        run_search(&run, &on_event, || search.run(&run, &on_event));
        finds.finished(&lane, &run);
    });
    Ok(())
}

/// Stops the tab's search (Stop, a new folder, or the tab closed).
pub fn cancel_find(state: &State<'_, AppState>, lane: &str) {
    state.finds.stop(lane);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> FindOptions {
        FindOptions {
            hidden: false,
            respect_ignore: false,
            exclude: vec!["node_modules".into(), " ".into()],
            max_results: Some(100),
            index: IndexOptions::default(),
        }
    }

    #[test]
    fn builds_fixed_string_and_glob_queries() {
        let roots = vec![r"C:\Users".to_string()];
        let args = fd_args("budget 2026", &roots, &options()).unwrap();
        assert!(args.contains(&"--fixed-strings".into()));
        assert!(args.contains(&"--no-ignore".into()));
        assert!(args.contains(&"--exclude=node_modules".into()));
        assert!(args.contains(&"--max-results=100".into()));
        assert!(args.ends_with(&["--and=2026".into(), "--".into(), "budget".into(), r"C:\Users".into()]));

        let args = fd_args("*.pdf -draft", &roots, &options()).unwrap();
        assert!(args.contains(&"--glob".into()));
        assert!(args.ends_with(&["--and=*-draft*".into(), "--".into(), "*.pdf".into(), r"C:\Users".into()]));
        assert!(matches!(fd_args("  ", &roots, &options()), Err(Error::NoQuery)));

        let args = fd_args("ext:pdf size:>1kb dm:7d", &roots, &options()).unwrap();
        for flag in [
            "--glob",
            "--extension=pdf",
            "--size=+1025b",
            "--changed-within=604800s",
            "--type=file",
        ] {
            assert!(args.contains(&flag.into()), "{flag}");
        }
        assert!(args.ends_with(&["--".into(), "*".into(), r"C:\Users".into()]));
        assert!(
            fd_args("report folder: dm:>1y", &roots, &options())
                .unwrap()
                .contains(&"--type=directory".into())
        );
        assert!(matches!(
            fd_args("size:huge", &roots, &options()),
            Err(Error::Query(QueryError::Size(_)))
        ));

        // A path term matches the full path, and the names in its last part, by regular expressions.
        let args = fd_args("src/lib util *.ts", &roots, &options()).unwrap();
        assert!(
            args.contains(&"--full-path".into())
                && !args.contains(&"--glob".into())
                && !args.contains(&"--fixed-strings".into())
        );
        assert!(args.ends_with(&[
            r"--and=util[^\\/]*$".into(),
            r"--and=(?:^|[\\/])[^\\/]*\.ts$".into(),
            "--".into(),
            r"src\\lib".into(),
            r"C:\Users".into()
        ]));
        assert!(fd_args(r"path:docs\*.md", &roots, &options()).unwrap().ends_with(&[
            "--".into(),
            r"docs\\.*\.md".into(),
            r"C:\Users".into()
        ]));
    }

    #[test]
    fn an_older_service_is_asked_only_for_names() {
        let reads = |query: &str| {
            let (terms, filters) = parse(query).unwrap();
            any_service_reads(&terms, &filters)
        };
        assert!(reads("budget 2026") && reads("*.pdf -draft"));
        for query in [
            "ext:pdf",
            "report folder:",
            r"src\lib main",
            "src/lib",
            "path:docs",
            r"D:\photos",
        ] {
            assert!(!reads(query), "{query}");
        }
    }

    #[test]
    fn a_new_search_stops_only_the_last_one_in_its_tab() {
        let finds = Finds::default();
        let stopped = |run: &Run| run.stop.load(Ordering::SeqCst);
        let first = finds.start("left");
        let other = finds.start("right");
        let second = finds.start("left");
        assert!(stopped(&first) && !stopped(&second) && !stopped(&other));

        // A search that ended by itself is forgotten, but never one that replaced it.
        finds.finished("left", &first);
        finds.stop("left");
        assert!(stopped(&second) && !stopped(&other));
        finds.finished("right", &other);
        assert!(finds.lock().is_empty());
        finds.stop("right");
        assert!(!stopped(&other));
    }

    fn line(path: &str, label: &str) -> Line {
        Line {
            name: path.into(),
            marks: Marks {
                label: Some(label.into()),
                ..Marks::default()
            },
            ..Line::default()
        }
    }

    #[test]
    fn a_querys_marks_terms_are_taken_out_of_what_fd_is_asked_and_kept_as_the_filter() {
        let (fd, wanted) = fd_side("report label:red !tag:old");
        assert_eq!(fd, "report");
        let (expected, _) = Wanted::parse(&glint_model::entries::terms("label:red !tag:old"));
        assert_eq!(wanted, expected);
        assert!(!wanted.is_empty());
        // Marks terms alone leave fd every name; a query without any is as typed.
        assert_eq!(fd_side("has:comment").0, "*");
        let (plain, none) = fd_side("report 2026");
        assert_eq!((plain.as_str(), none.is_empty()), ("report 2026", true));
        assert!(fd_args(&fd, &["C:\\".to_string()], &options()).is_ok());
    }

    #[test]
    fn the_request_says_marks_only_when_asked_to() {
        let roots = vec![r"C:\".to_string()];
        let plain = index_request(&roots, "lacp", &options(), false);
        assert!(!plain.answer.marks);
        assert_eq!(
            (
                plain.query.as_str(),
                plain.matching.fuzzy,
                plain.matching.rank,
                plain.max_results
            ),
            ("lacp", false, false, Some(100))
        );
        assert!(index_request(&roots, "lacp", &options(), true).answer.marks);
    }

    /// A channel, and what it was sent.
    fn listener() -> (Channel<FindEvent>, impl Fn() -> Vec<FindEvent>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let channel = Channel::new(move |event| {
            seen.lock().unwrap_or_else(PoisonError::into_inner).push(event);
            Ok(())
        });
        (channel, move || {
            events.lock().unwrap_or_else(PoisonError::into_inner).clone()
        })
    }

    fn sent(hits: Vec<shadui_index::proto::Hit>) -> Vec<FindEvent> {
        let (channel, events) = listener();
        let mut out = Out::new(&channel, None);
        add_hits(hits, &mut out);
        out.flush();
        events()
    }

    #[test]
    fn a_search_that_panics_is_stopped_and_says_it_failed() {
        let (channel, events) = listener();
        let run = Run::default();
        run_search(&run, &channel, || panic!("on purpose"));
        let events = events();
        assert!(
            matches!(events.as_slice(), [FindEvent::Error { message }] if message.contains("panics.log")),
            "{events:?}"
        );
        assert!(run.stop.load(Ordering::SeqCst));

        // One that ends by itself is left alone.
        let (channel, events) = listener();
        let run = Run::default();
        run_search(&run, &channel, || {});
        assert!(events().is_empty() && !run.stop.load(Ordering::SeqCst));
    }

    /// What a search sent, once it has sent `Finished` (it runs on a thread of its own).
    fn when_finished(events: &impl Fn() -> Vec<FindEvent>) -> Vec<FindEvent> {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let sent = events();
            if matches!(sent.last(), Some(FindEvent::Finished { .. })) {
                return sent;
            }
            assert!(Instant::now() < deadline, "the search didn't finish: {sent:?}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    #[test]
    fn a_search_in_an_archive_sends_what_matches_and_how_it_ended() {
        use crate::host::Manager;
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("glint-find-archive-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let archive = dir.join("files.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        for name in ["docs/report.txt", "docs/notes.md", "old/report-2019.txt"] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(b"x").unwrap();
        }
        zip.finish().unwrap();
        let app = crate::host::AppHandle::new(|_| {}, |task| task(), |_| {});
        app.manage(AppState::default());
        let root = archive.to_string_lossy().into_owned();
        let search = |query: &str, max_results| {
            let (channel, events) = listener();
            let options = FindOptions {
                max_results,
                ..options()
            };
            find_files(
                &app.state(),
                vec![root.clone()],
                query.into(),
                options,
                channel,
                "archive".into(),
            )
            .map(|()| when_finished(&events))
        };

        let events = search("report", Some(100)).unwrap();
        let mut found: Vec<String> = events
            .iter()
            .filter_map(|event| match event {
                FindEvent::Found(batch) => Some(batch),
                _ => None,
            })
            .flatten()
            .filter_map(|entry| Some(entry.path.as_ref()?.to_string_lossy().into_owned()))
            .collect();
        found.sort();
        assert_eq!(
            found,
            [
                format!("{root}\\docs\\report.txt"),
                format!("{root}\\old\\report-2019.txt")
            ]
        );
        assert!(
            events.iter().any(|event| matches!(
                event,
                FindEvent::Started {
                    engine: Engine::Archive("zip")
                }
            )),
            "{events:?}"
        );
        assert!(
            matches!(
                events.last(),
                Some(FindEvent::Finished {
                    count: 2,
                    limited: false,
                    fuzzy: false,
                    ..
                })
            ),
            "{events:?}"
        );
        // The limit stops the search, which says so.
        let events = search("report", Some(1)).unwrap();
        assert!(
            matches!(
                events.last(),
                Some(FindEvent::Finished {
                    count: 1,
                    limited: true,
                    ..
                })
            ),
            "{events:?}"
        );
        // A query with nothing to look for is refused before a search starts.
        assert!(matches!(search("  ", Some(100)), Err(Error::NoQuery)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn four_checkers_that_panic_stop_the_search_and_leave_nothing_waiting() {
        let (to_check, checks) = mpsc::sync_channel::<(Entry, bool)>(1024);
        let (done, ended) = mpsc::channel();
        thread::spawn(move || {
            let checks = Mutex::new(checks);
            let (held, seen, marked) = (AtomicUsize::new(0), Mutex::new(HashSet::new()), None);
            let run = Run::default();
            // Whatever a checker sends panics, so each of the four is gone with its first batch: after 10,000 entries
            // at the latest, and more than four times that are found.
            let channel = Channel::new(|_| panic!("on purpose"));
            let searched = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                thread::scope(|scope| {
                    for _ in 0..4 {
                        let checker = Checker {
                            checks: &checks,
                            held: &held,
                            props: &[],
                            marked: &marked,
                            seen: &seen,
                            stop: &run.stop,
                            slot: &run.fd,
                            index_cancel: &run.index,
                            wanted: None,
                            marks_only: false,
                        };
                        let channel = channel.clone();
                        scope.spawn(move || checker.run(&channel));
                    }
                    let mut out = Out::new(&channel, Some(to_check));
                    for _ in 0..50_000 {
                        out.push(Entry {
                            name: "b.txt".into(),
                            path: Some(r"C:\a\b.txt".into()),
                            dir: false,
                            size: 1,
                            modified: 0,
                            attrs: 0,
                        });
                    }
                });
            }));
            let _ = done.send((searched.is_err(), run.stop.load(Ordering::SeqCst)));
        });
        let (panicked, stopped) = ended
            .recv_timeout(Duration::from_secs(30))
            .expect("what finds isn't left waiting for the checkers");
        assert!(panicked, "the panic reaches the search's thread");
        assert!(stopped, "and the search is stopped");
    }

    fn hit(path: &str, by: u8) -> shadui_index::proto::Hit {
        shadui_index::proto::Hit {
            path: path.into(),
            dir: false,
            size: 1,
            modified: 0,
            attrs: 0,
            by,
        }
    }

    #[test]
    fn a_batch_with_a_hit_by_comment_says_so_before_it_is_found_and_one_without_only_found() {
        use shadui_index::proto::{HIT_BY_COMMENT, HIT_BY_TAG};
        let events = sent(vec![
            hit(r"C:\a\notes.txt", 0),
            hit(r"C:\a\bond0.conf", HIT_BY_COMMENT),
            hit(r"C:\a\x.md", HIT_BY_COMMENT | HIT_BY_TAG),
        ]);
        let [FindEvent::Marked(marked), FindEvent::Found(found)] = events.as_slice() else {
            panic!("{events:?}")
        };
        assert_eq!(
            marked,
            &[
                (r"C:\a\bond0.conf".to_string(), HIT_BY_COMMENT),
                (r"C:\a\x.md".to_string(), HIT_BY_COMMENT | HIT_BY_TAG)
            ]
        );
        assert_eq!(found.len(), 3);

        let events = sent(vec![hit(r"C:\a\notes.txt", 0)]);
        assert!(
            matches!(events.as_slice(), [FindEvent::Found(found)] if found.len() == 1),
            "{events:?}"
        );
    }

    #[test]
    fn two_hundred_items_of_one_folder_read_its_sidecar_once() {
        let dir = std::env::temp_dir().join(format!("glint-find-marks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (wanted, _) = Wanted::parse(&["label:red".to_string()]);
        crate::marks::beside::change(
            &dir,
            &[(
                "f7.txt".to_string(),
                Marks {
                    label: Some("Red".into()),
                    ..Marks::default()
                },
            )],
            1,
        )
        .unwrap_or_default();
        let marked = MarkedBy::with(wanted, Vec::new());
        let paths: Vec<String> = (0..200)
            .map(|i| dir.join(format!("f{i}.txt")).to_string_lossy().into_owned())
            .collect();
        std::thread::scope(|scope| {
            for chunk in paths.chunks(50) {
                let marked = &marked;
                scope.spawn(move || {
                    for p in chunk {
                        let _ = marked.accepts(p);
                    }
                });
            }
        });
        assert_eq!(marked.sidecar_reads.load(Ordering::SeqCst), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_ledgers_lines_under_a_searched_folder_that_pass_are_added_once_and_one_outside_is_not() {
        let (wanted, _) = Wanted::parse(&["label:red".to_string()]);
        let lines = vec![
            line(r"Z:\gone\inside.zip\report.txt", "Red"),
            line(r"Z:\gone\inside.zip\other.txt", "Red"),
            line(r"Z:\gone\inside.zip\blue.txt", "Blue"),
            line(r"Z:\gone\seen.txt", "Red"),
            line(r"Z:\elsewhere\report.txt", "Red"),
            line(r"Z:\gone-too\report.txt", "Red"),
        ];
        let marked = MarkedBy::with(wanted, lines);
        let roots = vec![r"Z:\gone".to_string()];
        let seen: HashSet<String> = [path_key(r"Z:\gone\seen.txt")].into();
        let paths = |found: Vec<Entry>| {
            found
                .into_iter()
                .filter_map(|e| e.path?.into_os_string().into_string().ok())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            paths(marked.ledger_adds(&roots, &[], &seen)),
            [r"Z:\gone\inside.zip\other.txt", r"Z:\gone\inside.zip\report.txt"]
        );
        // With name terms the name must hold them.
        assert_eq!(
            paths(marked.ledger_adds(&roots, &["report".to_string()], &seen)),
            [r"Z:\gone\inside.zip\report.txt"]
        );
        assert!(marked.ledger_adds(&[r"Z:\nowhere".to_string()], &[], &seen).is_empty());
    }
}
