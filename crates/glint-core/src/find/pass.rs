//! One pass of a search: an archive's list, or Everything, the index and then fd, with the threads that check what they find.

use super::fd::{fd_side, openable, search_fd};
use super::index::{Ask, search_index};
use super::marks::MarkedBy;
use super::{Engine, Error, FindEvent, FindOptions, IndexCancel, Out, Run, tell};
use crate::everything;
use crate::fsx::Entry;
use crate::host::ipc::Channel;
use crate::marks::searched::LedgerReach;
use crate::media::PropFilters;
use crate::proc::Slot;
use glint_model::paths::{into_text, path_key};
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError, mpsc};
use std::thread;

/// What the threads that read properties and marks share while a search runs.
#[derive(Clone, Copy)]
pub(super) struct Checker<'a> {
    pub(super) checks: &'a Mutex<mpsc::Receiver<(Entry, bool)>>,
    pub(super) held: &'a AtomicUsize,
    pub(super) props: &'a PropFilters,
    pub(super) marked: &'a Option<MarkedBy>,
    pub(super) seen: &'a Mutex<HashSet<String>>,
    pub(super) stop: &'a AtomicBool,
    pub(super) slot: &'a Slot,
    pub(super) index_cancel: &'a IndexCancel,
    pub(super) wanted: Option<usize>,
    pub(super) marks_only: bool,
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
    pub(super) fn run(&self, channel: &Channel<FindEvent>) {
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
            if !self.props.is_empty()
                && !entry
                    .path
                    .as_deref()
                    .is_some_and(|path| self.props.matches(path, entry.size, entry.modified))
            {
                continue;
            }
            if let Some(marked) = self.marked {
                // Marks know a path by its text.
                let text = entry.path.as_deref().map(into_text);
                let path = text.as_deref();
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
pub(super) struct Pass<'a> {
    pub(super) roots: &'a [String],
    pub(super) query: &'a str,
    pub(super) terms: &'a [String],
    pub(super) props: &'a PropFilters,
    pub(super) wanted: Option<usize>,
    pub(super) run: &'a Run,
    pub(super) on_event: &'a Channel<FindEvent>,
    /// How Everything is asked.
    pub(super) everything: everything::Search,
    /// How the index service is asked.
    pub(super) ask: Ask,
}

impl Pass<'_> {
    /// Searches the archive's list, or the index then fd, with four threads reading what is found when `checkers`
    /// is given: the count, whether the limit was hit, and whether the index looked again with typos allowed. The
    /// threads are done when it returns, so what they found is sent by then.
    ///
    /// # Errors
    ///
    /// [`Error::IndexStopped`] when the index fails once it has taken on some of the roots, and fd isn't asked for the
    /// rest. fd's failure, or the archive's, or [`Error::PropsInArchive`].
    pub(super) fn find(
        &self,
        options: FindOptions,
        index_reads: bool,
        marks: bool,
        checkers: Option<(Checker<'_>, mpsc::SyncSender<(Entry, bool)>)>,
    ) -> Result<(usize, bool, bool), Error> {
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
                && let Some(searched) = self.archive(root, &options, checking, &mut out)
            {
                return searched.map(|limited| (out.count, limited, false));
            }
            let searched = self.index_then_fd(options, index_reads, marks, &mut out);
            out.flush();
            let (limited, fuzzy) = searched?;
            Ok((out.count, limited, fuzzy))
        })
    }

    /// Searches a folder in an archive. Whether it hit the limit; None when `root` isn't in an archive.
    ///
    /// # Errors
    ///
    /// When the archive can't be searched, or [`Error::PropsInArchive`] for property filters, which read files on
    /// disk.
    fn archive(
        &self,
        root: &str,
        options: &FindOptions,
        checking: bool,
        out: &mut Out<'_>,
    ) -> Option<Result<bool, Error>> {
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
        let limited = match searched {
            Ok(_) if checking => Err(Error::PropsInArchive),
            Ok((engine, hit_limit)) => {
                out.started(Engine::Archive(engine));
                Ok(hit_limit)
            }
            Err(e) => Err(Error::Archive(e)),
        };
        out.flush();
        Some(limited)
    }

    /// Asks Everything for the roots it knows, where Settings wants that. `None` when it takes on none of them.
    ///
    /// # Errors
    ///
    /// [`Error::EverythingStopped`] when it fails once it has taken on some of the roots.
    fn ask_everything(&self, options: &FindOptions, out: &mut Out<'_>) -> Result<Option<everything::Answered>, Error> {
        let wanted = everything::Wanted {
            hidden: options.hidden,
            exclude: &options.exclude,
            most: options.max_results,
            best: options.index.rank,
        };
        // It is told who is there before the first result, which comes after that.
        let out = RefCell::new(out);
        let mut begin = |skipped: &[String]| {
            out.borrow_mut().started(if skipped.is_empty() {
                Engine::Everything
            } else {
                Engine::EverythingAndOthers
            });
        };
        let mut push = |entry| out.borrow_mut().push(entry);
        (self.everything)(self.roots, self.query, wanted, &self.run.stop, &mut begin, &mut push)
            .map_err(Error::EverythingStopped)
    }

    /// Asks Everything, the index for what it left, then fd for the rest. Whether it hit the limit, and whether the index
    /// looked again with typos allowed.
    ///
    /// # Errors
    ///
    /// [`Error::EverythingStopped`] and [`Error::IndexStopped`] when Everything or the index fails once it has taken on
    /// some of the roots; the next isn't asked then. fd's failure ([`search_fd`]).
    fn index_then_fd(
        &self,
        options: FindOptions,
        index_reads: bool,
        marks: bool,
        out: &mut Out<'_>,
    ) -> Result<(bool, bool), Error> {
        let (stop, slot) = (&self.run.stop, &self.run.fd);
        let mut fd_roots = self.roots.to_vec();
        let (mut limited, mut fuzzy) = (false, false);
        let most = options.max_results.filter(|&m| m > 0);
        let left = |count: usize| most.map(|m| m.saturating_sub(count));
        // .gitignore rules are fd's alone; anything else goes to an index first.
        if !options.respect_ignore
            && let Some(answered) = self.ask_everything(&options, out)?
        {
            (fd_roots, limited) = (answered.skipped, answered.limited);
        }
        if !options.respect_ignore && index_reads && !fd_roots.is_empty() && left(out.count) != Some(0) {
            let options = FindOptions {
                max_results: left(out.count),
                ..options.clone()
            };
            if let Some(answered) = search_index(&fd_roots, self.query, &options, stop, self.ask, &self.run.index, out)?
            {
                fd_roots = answered.skipped;
                (limited, fuzzy) = (limited | answered.limited, answered.fuzzy);
            }
        }
        if !fd_roots.is_empty() && !stop.load(Ordering::SeqCst) && left(out.count) != Some(0) {
            out.started(Engine::Fd);
            // fd doesn't read marks: it gets the rest of the query, and what it finds is checked.
            let (fd_query, _) = fd_side(self.query);
            out.marks = marks;
            let shares;
            (fd_roots, shares) = openable(fd_roots, &fd_query, &options)?;
            for share in shares.into_iter().take(left(out.count).unwrap_or(usize::MAX)) {
                out.push(share);
            }
            if !fd_roots.is_empty() && left(out.count) != Some(0) {
                let options = FindOptions {
                    max_results: left(out.count),
                    ..options
                };
                return Ok((
                    limited | search_fd(slot, &fd_roots, &fd_query, &options, stop, out)?,
                    fuzzy,
                ));
            }
        }
        // What is left wasn't searched: the limit came first, or a stop.
        Ok((limited | !fd_roots.is_empty(), fuzzy))
    }

    /// Adds what the ledger knows of to the count; the count and whether the limit was hit, after it.
    pub(super) fn join_ledger(
        &self,
        marked: &MarkedBy,
        reach: &mut LedgerReach,
        seen: Mutex<HashSet<String>>,
        mut count: usize,
        mut limited: bool,
    ) -> (usize, bool) {
        let seen = seen.into_inner().unwrap_or_else(PoisonError::into_inner);
        let mut more: Vec<Entry> = marked.ledger_adds(reach, self.terms, &seen);
        more.retain(|e| {
            self.props.is_empty()
                || e.path
                    .as_ref()
                    .is_some_and(|p| self.props.matches(p, e.size, e.modified))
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
