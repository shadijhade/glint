//! Find files by name: from Everything where Settings wants that, from the instant search index when its
//! service runs (whole drives in milliseconds), otherwise with the bundled fd, which also covers what the index
//! can't (drives it doesn't index, .gitignore rules). Results stream in either way, each with its size, date and
//! attributes.

mod fd;
mod index;
mod marks;
mod pass;

use crate::AppState;
use crate::everything;
use crate::fsx::{Entry, ms_since};
use crate::host::State;
use crate::host::ipc::Channel;
use crate::marks::searched::LedgerReach;
use crate::media::PropFilters;
use crate::proc::{self, Slot};
use crate::said;
use fd::fd_side;
use glint_model::english;
use glint_model::marks::Wanted;
use glint_model::paths::into_text;
use glint_query::{Filters, Prop, Query, QueryError, parse, without_props};
pub(crate) use index::service_is_current;
use index::{Ask, service_reads};
use marks::MarkedBy;
use pass::{Checker, Pass};
use std::collections::{HashMap, HashSet};
use std::io;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc};
use std::time::{Duration, Instant};

/// Why a search couldn't run. A failure after it starts is sent as [`FindEvent::Error`]. Its text is in the
/// interface's language at the time it is shown; Windows' and fd's words stay as they gave them.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The query is empty.
    #[error("{}", said(english!("Type part of a file name to search for"), &[]))]
    NoQuery,
    /// No file can match every filter, because they apply to different kinds of file.
    #[error(
        "{}",
        said(
            english!(
                "No file is all of that: width:, height:, taken: and camera: go with photos and videos, artist: and album: with songs, duration: with videos and songs."
            ),
            &[]
        )
    )]
    NoSuchFiles,
    /// The query isn't valid.
    #[error("{}", said(.0.template(), &[("term", .0.term())]))]
    Query(#[from] QueryError),
    /// `fd.exe` isn't next to the app.
    #[error(transparent)]
    NoFd(#[from] proc::Missing),
    /// `fd.exe` was found but Windows couldn't start it.
    #[error("{}", said(english!("Failed to start fd: {error}"), &[("error", &.0.to_string())]))]
    StartFd(#[source] io::Error),
    /// fd started without a stdout pipe to read.
    #[error("{}", said(english!("Failed to open fd's output"), &[]))]
    NoOutput,
    /// fd started without a stderr pipe to read.
    #[error("{}", said(english!("Failed to open fd's errors"), &[]))]
    NoErrors,
    /// What fd printed.
    #[error("{0}")]
    Fd(String),
    /// What a server shares couldn't be listed, to search it.
    #[error(transparent)]
    Shares(crate::fsx::Error),
    /// A folder in an archive was searched with photo, video or music filters, which read files on disk.
    #[error(
        "{}",
        said(english!("Photo, video and music filters don't look inside archives: they read files on disk."), &[])
    )]
    PropsInArchive,
    /// The archive a folder is in couldn't be searched.
    #[error(transparent)]
    Archive(crate::archive::Failure),
    /// The index service failed once it had taken on some of the folders: its pipe broke, it stopped answering, or it
    /// answered with an error. What the search found is not all there is.
    #[error(
        "{}",
        said(
            english!("The search stopped partway because instant search failed: {error}"),
            &[("error", &.0.to_string())]
        )
    )]
    IndexStopped(#[source] glint_index::client::Error),
    /// Everything failed once it had taken on some of the folders. What the search found is not all there is.
    #[error(
        "{}",
        said(
            english!("The search stopped partway because Everything failed: {error}"),
            &[("error", &.0.to_string())]
        )
    )]
    EverythingStopped(#[source] everything::Failure),
    /// The search's thread panicked; `panics.log` has what it said.
    #[error("{}", said(english!("Glint's search stopped on an error of its own (see panics.log)"), &[]))]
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
    /// service of this app's version or a newer one, which knows it.
    pub marks: bool,
}

/// What a file search is asked besides the query.
#[derive(Debug, Clone)]
pub struct FindOptions {
    /// Include hidden and system files.
    pub hidden: bool,
    /// Respect .gitignore and .ignore files.
    pub respect_ignore: bool,
    /// Names or globs to skip, e.g. `node_modules`.
    pub exclude: Vec<String>,
    /// The most results to send. None sends them all.
    pub max_results: Option<usize>,
    /// What is asked of the index.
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
    /// Everything, voidtools' own index.
    Everything,
    /// Everything for the folders it knows, the index or fd for the rest.
    EverythingAndOthers,
    /// A folder in an archive: the archive's own list of entries, by its format ("zip", "7z"…).
    Archive(&'static str),
}

impl Engine {
    /// Whether an index answers all of it, in milliseconds.
    #[must_use]
    pub fn is_instant(self) -> bool {
        matches!(self, Self::Index | Self::Everything)
    }
}

/// Its name as a status line writes it: never translated.
impl std::fmt::Display for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Engine::Index => "index",
            Engine::Fd => "fd",
            Engine::IndexAndFd => "index + fd",
            Engine::Everything => "Everything",
            Engine::EverythingAndOthers => "Everything + Glint",
            Engine::Archive(format) => format,
        })
    }
}

/// What a search sends as it goes: who answers, what it found (in batches, each with its own path), how it ended. It
/// ends with one `Finished` or one `Error`, sent after every batch, and nothing follows either.
#[derive(Debug)]
pub enum FindEvent {
    /// The search began.
    Started {
        /// Who answers it.
        engine: Engine,
    },
    /// A batch of results.
    Found(Vec<Entry>),
    /// The paths of a batch found by a comment or a tag, with their bits ([`HIT_BY_COMMENT`], [`HIT_BY_TAG`]), sent
    /// right before the `Found` batch that holds them (with property filters, before the checked ones follow).
    /// A search without `marks`, and fd, send none.
    ///
    /// [`HIT_BY_COMMENT`]: glint_index::proto::HIT_BY_COMMENT
    /// [`HIT_BY_TAG`]: glint_index::proto::HIT_BY_TAG
    Marked(Vec<(String, u8)>),
    /// The search failed, so what it found is not all there is.
    Error(Error),
    /// `fuzzy`: nothing matched as typed, and the index found these close matches.
    Finished {
        /// The number of results sent.
        count: usize,
        /// How long the search took, in milliseconds.
        elapsed: f64,
        /// Whether results were left out at `max_results`.
        limited: bool,
        /// Whether the results are close matches, because nothing matched as typed.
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

type IndexCancel = glint_index::client::Cancel;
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
            // The window matches marked hits by path, as text.
            self.marked.push((into_text(path), by));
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
    if filters.exts().is_empty() {
        narrowed = format!("{narrowed} ext:{}", exts.join(";")).trim().to_string();
    }
    let filters = parse(&narrowed)?.filters;
    Ok((narrowed, filters))
}

/// Runs a search on its thread. One that panics is stopped and says it failed: without that the interface would
/// take what had come until then for all there is. Nothing follows the error. The stream closes with the thread,
/// which is how a search's end is known when it doesn't say `Finished`.
fn run_search(run: &Run, on_event: &Channel<FindEvent>, search: impl FnOnce()) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(search)).is_err() {
        run.end();
        tell(on_event, FindEvent::Error(Error::Panicked));
    }
}

/// A query as the index and fd are given it, with what is read here of the files they find.
struct Search {
    roots: Vec<String>,
    query: String,
    terms: Vec<String>,
    filters: Filters,
    props: PropFilters,
    wanted_marks: Wanted,
    marks_only: bool,
    options: FindOptions,
    /// How Everything is asked.
    everything: everything::Search,
    /// How the index service is asked.
    ask: Ask,
    /// Whether the running index service reads all of the query ([`service_reads`]); a test answers in its place.
    reads: fn(&[String], &Filters) -> bool,
}

impl Search {
    /// Parses `query`, narrowed to the files that can say what its property filters ask.
    ///
    /// # Errors
    ///
    /// When the query is empty or can't be parsed, or no file can say what its property filters ask.
    fn new(roots: Vec<String>, query: String, options: FindOptions) -> Result<Self, Error> {
        let Query { names: terms, filters } = parse(&query)?;
        if terms.is_empty() && filters.is_empty() {
            return Err(Error::NoQuery);
        }
        // What photos, videos and songs say of themselves (width:, taken:, artist:…) is read here: the
        // index and fd get the query without it, narrowed to the files that can say it.
        let props = filters.props().to_vec();
        // Whether the marks (and the names) are all a query asks: only then can what only this PC knows of be judged.
        let marks_only = !filters.has_filter_terms();
        let (query, filters) = narrow_to_props(query, filters, &props)?;
        // What the marks terms ask is read here for what fd finds (and for what only this PC knows of): the index
        // reads them itself, fd is given the query without them.
        let (_, wanted_marks) = fd_side(&query);
        Ok(Search {
            roots,
            query,
            terms,
            filters,
            props: PropFilters::new(props),
            wanted_marks,
            marks_only,
            options,
            everything: everything::search,
            ask: index::ask_service,
            reads: service_reads,
        })
    }

    /// Runs the search on this thread, then adds what only this PC knows of and sends `Finished`. One that fails
    /// partway sends the error last instead, as one that panics does.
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
            everything,
            ask,
            reads,
        } = self;
        // Until an older service is updated, fd answers queries with filters or paths. Asking it can wait
        // on its pipe, so it's asked here.
        let index_reads = reads(&terms, &filters);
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
        // The ledger's items are added as fd and the index find theirs: what is hidden or excluded stays out.
        let mut reach = LedgerReach::new(&roots, options.hidden, &options.exclude);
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
            everything,
            ask,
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
        let (count, limited, fuzzy) = match pass.find(options, index_reads, marked.is_some(), checkers) {
            Ok(found) => found,
            Err(e) => {
                // The threads that check what was found are done, so this comes after all of it, and nothing follows:
                // Finished would say what came was all there is.
                tell(on_event, FindEvent::Error(e));
                return;
            }
        };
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
            (count, limited) = pass.join_ledger(marked, &mut reach, seen, count, limited);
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
mod tests;
