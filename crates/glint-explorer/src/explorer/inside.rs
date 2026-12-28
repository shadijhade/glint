//! Searching inside files: the other half of a search. `find.rs` looks for the words in names; this looks for them
//! in what the files hold, and adds the files whose lines match to the same run, so one list shows both.
//!
//! Core's text search answers; what it finds is a file's row with its matching lines under it.
//!
//! # How it runs
//!
//! [`Explorer::run_find_in`] starts it beside the name search when the search has words to look for
//! ([`text_asked`]) in a folder on disk ([`can_search_inside`]). A whole drive is searched only when asked
//! ([`Wider::inside_too`], the results' bar offers it): its run says so with [`Inside::offered`]. A search as it is
//! typed looks only at names, since it must answer at once.
//!
//! Core has one content search at a time: a newer one ends the older (in any tab), which keeps what it found. It reads
//! text files with ripgrep and, beside them, the documents and pictures that the search box's switches ask for
//! (`persistence::app(cx).options`), each only when the search's filters keep such files ([`kinds_read`]).
//!
//! What core finds comes as `search-event`s ([`Explorer::inside_heard`]). One pump reads them in order: the files not
//! seen yet are read for their size and date through the [`Source`](super::Source) and added to a copy of the results
//! on a background thread ([`BatchFiles`]), then the lot is the run's ([`Explorer::inside_apply`]). It takes in no more
//! while a long list's rows are being put in order ([`Explorer::rows_built`]).
//!
//! # What a run holds
//!
//! [`Inside`]: every file's matching lines by path ([`Hit`]), and which files were found by their contents alone
//! (`only`): those are appended to [`FindRun::entries`], so every operation on a result (open, copy, rename,
//! delete, drag) works on them as on any other. The rows put them under "Inside files" and each file's lines
//! under its row (`rows.rs`).

use super::errors::InsideError;
use super::find_types::Wider;
use super::model::{Explorer, Prefs};
use super::types::{ExplorerEvent, FindRun, Hit, Hits, Inside, InsideFailure, NotSearched, TabId};
use glint_core::doctext;
use glint_model::cut::after_prefix;
use glint_model::entries::{
    FileEntry, extensions_kept, is_filter_term, is_marks_term, is_path_term, is_prop_term, matcher, terms,
    typed_without,
};
use glint_model::location::Location;
use glint_model::store::{MatchOptions, SearchOptions};
use glint_model::text::{self, RgMatch, Submatch};
use gpui_kit::{App, AppContext as _, Context, Task};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The fewest characters looked for inside files: one letter is in every file.
const FEWEST_CHARACTERS: usize = 2;

/// A search inside files. Core builds the tool's arguments from these; nothing here is passed through as a flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InsideRequest {
    /// Names the search in its `search-event`s.
    pub id: String,
    pub query: String,
    pub path: String,
    pub matching: MatchOptions,
    /// Whether text files are read.
    pub text: bool,
    /// The documents (PDF, Office, books) and pictures that are read, by extension.
    pub documents: Vec<&'static str>,
    pub exclusions: Vec<String>,
    /// Hidden files and folders too (Settings → Show hidden items), less the exclusions.
    pub hidden: bool,
    /// Skipping nothing: hidden files, what .gitignore files list and the exclusions too.
    pub everything: bool,
    /// Stop after this many matching lines (None: all).
    pub max_results: Option<usize>,
}

/// Whether a term of a search is a word to look for inside files: not a filter (`ext:pdf`, `width:>100`,
/// `label:red`), a path (`src\lib`, `path:docs`) or a wildcard (`*.rs`), each as the search reads it.
fn is_word(term: &str) -> bool {
    !term.contains(['*', '?'])
        && !is_path_term(term)
        && !is_filter_term(term)
        && !is_prop_term(term)
        && !is_marks_term(term)
}

/// The words of a search that are looked for inside files, as one phrase: its terms that are neither filters
/// (`ext:pdf`), paths (`src\lib`) nor wildcards (`*.rs`).
pub(super) fn inside_words(query: &str) -> String {
    let mut words = terms(query);
    words.retain(|t| is_word(t));
    worth_looking_for(query, words.join(" "))
}

/// What a search looks for inside files: its words, or with `regex` the expression exactly as it was typed, with its
/// quotes and spaces. `*`, `?`, `\` and `/` are the expression's own then, so only the filters, `path:` and a drive's
/// path stay out.
///
/// Empty, too, for a search by marks or by what photos and songs say: that isn't read of the files found by their
/// contents, so files that don't fit would be listed. The names alone answer it.
pub(super) fn text_asked(query: &str, regex: bool) -> String {
    if terms(query).iter().any(|t| is_marks_term(t) || is_prop_term(t)) {
        return String::new();
    }
    if !regex {
        return inside_words(query);
    }
    let says_where =
        |t: &str| is_filter_term(t) || after_prefix(t, "path:").is_some() || super::find::names_drive(t, true);
    worth_looking_for(query, typed_without(query, says_where))
}

/// `phrase`, what `query` looks for inside files, or nothing when that is one letter or the search is for folders alone.
fn worth_looking_for(query: &str, phrase: String) -> String {
    let folders_only = terms(query).iter().any(|t| {
        let t = t.to_ascii_lowercase();
        t == "folder:" || t == "folders:"
    });
    if folders_only || phrase.chars().count() < FEWEST_CHARACTERS {
        return String::new();
    }
    phrase
}

/// The filters of a search (`ext:pdf size:>1mb dm:7d`), which narrow the files found by their contents as they
/// narrow the ones found by name. Paths and wildcards are about names, so they aren't among them.
pub(super) fn inside_filters(query: &str) -> String {
    terms(query)
        .into_iter()
        .filter(|t| is_filter_term(t))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The search box's switches, which say how the words are matched inside files.
pub(super) fn switches(cx: &App) -> SearchOptions {
    crate::persistence::app(cx).map(|app| app.options).unwrap_or_default()
}

/// Whether what is inside the files of `scope` can be searched: a folder on disk (not This PC, an archive or the
/// Recycle Bin).
pub(super) fn can_search_inside(scope: &Location) -> bool {
    matches!(scope, Location::Disk(_))
}

/// Whether a search from `scope` looks inside the files without being asked: any folder but a drive's top, whose
/// every file would be read.
pub(super) fn inside_unasked(scope: &Location) -> bool {
    can_search_inside(scope) && !scope.is_root()
}

/// What core's search inside files said, and the search it belongs to.
pub(super) use glint_core::{SearchEvent, TextMatch as Match, TextSaid as Said};

/// Adds the lines of a batch to the files' hits, leaving out the files the filters refused. How many lines were
/// added.
fn add_hits(hits: &mut Hits, found: &[Match], refused: &HashSet<String>) -> usize {
    let mut by_file: HashMap<String, Vec<Hit>> = HashMap::new();
    for m in found {
        if m.path.is_empty() || refused.contains(&m.path) {
            continue;
        }
        by_file.entry(m.path.clone()).or_default().push(hit_of(m));
    }
    let mut added = 0;
    for (path, mut lines) in by_file {
        added += lines.len();
        let all = match hits.get(&path) {
            Some(before) => {
                let mut all = before.to_vec();
                all.append(&mut lines);
                all
            }
            None => lines,
        };
        hits.insert(path, all.into());
    }
    added
}

/// A match as a row shows it: trimmed, in plain and matching parts.
pub(super) fn hit_of(found: &Match) -> Hit {
    let rg = RgMatch {
        lines_text: found.text.clone(),
        submatches: found.hits.iter().map(|&(start, end)| Submatch { start, end }).collect(),
    };
    Hit {
        line: found.line_number,
        label: found.label.clone(),
        first: found.first.clone(),
        parts: text::segments(&rg),
    }
}

/// The content search that runs (core has one at a time).
pub(super) struct InsideJob {
    tab: TabId,
    /// The tab's search it belongs to ([`FindRun::id`]).
    find: u64,
    /// Names it in core's events.
    id: String,
    /// When it started, by the executor's clock.
    started: Instant,
    /// The files already read for their size and date, so each is read once.
    seen: HashSet<String>,
    /// The files of `seen` that the search's filters refused: their lines in any later batch are left out too.
    refused: HashSet<String>,
    /// How many lines core was asked for at most, and how many it has sent, with those of `refused`: it stops by that count.
    limit: Option<usize>,
    heard: usize,
    /// The start, which asks core to begin. Dropped with the job.
    _starting: Task<()>,
}

/// What a run of events of one search said.
struct Heard {
    id: String,
    said: Vec<Said>,
}

/// The files a batch is the first to name, and the search's results with them.
#[derive(Default)]
struct BatchFiles {
    /// The ones the filters of the search refuse.
    refused: Vec<String>,
    /// The others.
    files: Vec<FileEntry>,
    /// The results as they were when these files were added to them.
    listed: Arc<[FileEntry]>,
    /// `listed` with `files` added ([`with_files`]).
    entries: Arc<[FileEntry]>,
}

impl BatchFiles {
    /// Sorts out the `files` of a search that has `listed` these results, which may be `kept` from an older one, and
    /// narrows by `filters`. It goes through all of the results and copies them, so it is for a background thread.
    fn new(files: Vec<FileEntry>, listed: Arc<[FileEntry]>, kept: bool, filters: &str) -> Self {
        // The filters narrow these files as they narrow the names (`ext:pdf budget`).
        let test = matcher(filters, None);
        let (files, refused): (Vec<_>, Vec<_>) = files
            .into_iter()
            .partition(|file| test.as_ref().is_none_or(|test| test(file)));
        Self {
            // The search names files by their paths as text.
            refused: refused
                .into_iter()
                .map(|file| glint_model::paths::into_text(file.path))
                .collect(),
            entries: with_files(&listed, &files, kept),
            files,
            listed,
        }
    }
}

/// `listed` and, after it, those of `files` that aren't in it: the files the name search listed already keep their
/// rows, and their lines go under them. Results `kept` from an older search ([`FindRun::kept`]) don't say what this one
/// found by name: the rows these files had in them go, and all of `files` are added.
fn with_files(listed: &Arc<[FileEntry]>, files: &[FileEntry], kept: bool) -> Arc<[FileEntry]> {
    let mut new: HashSet<&OsStr> = files.iter().map(|file| file.path.as_os_str()).collect();
    if kept {
        let others = listed.iter().filter(|entry| !new.contains(entry.path.as_os_str()));
        return others.chain(files).cloned().collect();
    }
    for entry in listed.iter() {
        new.remove(entry.path.as_os_str());
    }
    if new.is_empty() {
        return listed.clone();
    }
    let added: Vec<&FileEntry> = files
        .iter()
        .filter(|file| new.contains(file.path.as_os_str()))
        .collect();
    listed.iter().chain(added).cloned().collect()
}

impl Explorer {
    /// Starts looking inside the files for the words of `tab`'s search, replacing any content search that runs.
    /// Nothing when the tab shows no search, the search has no words, or the place can't be searched.
    /// `wider` carries the same "without the limit" and "skipping nothing" the name search was given.
    pub fn search_inside(&mut self, tab: TabId, wider: &Wider, cx: &mut Context<Self>) {
        let Some(find) = self.tabs.get(&tab).and_then(|t| t.find.as_ref()) else {
            return;
        };
        let (find_id, scope) = (find.id, find.scope.clone());
        let options = switches(cx);
        let words = text_asked(&find.query, options.matching.regex);
        let (text, documents) = kinds_read(options, &inside_filters(&find.query));
        if words.is_empty() || !can_search_inside(&scope) {
            return;
        }
        self.end_inside_job(cx);
        let prefs = Prefs::read(cx);
        self.searching.inside_serial += 1;
        let id = format!("in-{:x}-{}", std::process::id(), self.searching.inside_serial);
        let request = InsideRequest {
            id: id.clone(),
            query: words.clone(),
            // glint-core searches inside the files of a folder it is given as text.
            path: scope.text().into_owned(),
            matching: options.matching,
            text,
            documents,
            exclusions: if wider.skip_nothing {
                Vec::new()
            } else {
                prefs.inside_exclusions.clone()
            },
            hidden: prefs.list.show_hidden,
            everything: wider.skip_nothing,
            max_results: if wider.unlimited {
                None
            } else {
                prefs.inside_max_results.and_then(|max| usize::try_from(max).ok())
            },
        };
        self.update_tab(tab, |t| {
            if let Some(find) = &mut t.find {
                drop_inside_files(find);
                find.inside = Inside {
                    words,
                    running: true,
                    skipped: left_out(&request, &find.skipped),
                    ..Default::default()
                };
            }
        });
        self.ensure_inside_pump(cx);
        let source = self.source.clone();
        // None is asked for with 0 as well.
        let limit = request.max_results.filter(|&max| max > 0);
        let run_id = id.clone();
        let starting = cx.spawn(async move |this, cx| {
            let started = source.inside_start(request).await;
            this.update(cx, |this, cx| match started {
                Ok(()) => {}
                // Stopped, or replaced, as it started: not a failure.
                Err(InsideError::Cancelled) => this.inside_ended(&run_id, None, cx),
                Err(error) => this.inside_ended(&run_id, Some(InsideFailure::Start(Arc::new(error))), cx),
            })
            .ok();
        });
        self.searching.inside = Some(InsideJob {
            tab,
            find: find_id,
            id,
            started: cx.background_executor().now(),
            seen: HashSet::new(),
            refused: HashSet::new(),
            limit,
            heard: 0,
            _starting: starting,
        });
        self.rebuild_rows(tab, cx);
        cx.emit(ExplorerEvent::TabChanged(tab));
        cx.notify();
    }

    /// Stop: the content search of `tab` ends, keeping what it found.
    pub fn stop_inside(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.searching.inside.as_ref().is_some_and(|job| job.tab == tab) {
            self.end_inside_job(cx);
        }
    }

    /// Ends the content search that runs, if one does: core is told, and its run stops saying it is running.
    pub(super) fn end_inside_job(&mut self, cx: &mut Context<Self>) {
        let Some(job) = self.searching.inside.take() else {
            return;
        };
        self.source.inside_cancel();
        let ours = |t: &super::Tab| t.find.as_ref().is_some_and(|f| f.id == job.find && f.inside.running);
        if self.tabs.get(&job.tab).is_some_and(ours) {
            self.update_tab(job.tab, |t| {
                if let Some(find) = &mut t.find {
                    find.inside.running = false;
                }
            });
            self.keep_what_was_found(job.tab, cx);
            cx.emit(ExplorerEvent::TabChanged(job.tab));
            cx.notify();
        }
    }

    /// Lists every line of `path` that matched the search in `tab`, under its row, where only the first few were
    /// ("3 more matching lines" pressed). A file that is not one of the search's, or is listed in full already,
    /// changes nothing.
    pub fn expand_hits(&mut self, tab: TabId, path: &str, cx: &mut Context<Self>) {
        let mut changed = false;
        self.update_tab(tab, |t| {
            let Some(find) = t.find.as_mut().filter(|find| find.inside.hits.contains_key(path)) else {
                return;
            };
            if !find.inside.expanded.contains(path) {
                let mut all = (*find.inside.expanded).clone();
                all.insert(path.to_string());
                find.inside.expanded = Arc::new(all);
                changed = true;
            }
        });
        if changed {
            self.rebuild_rows(tab, cx);
            cx.emit(ExplorerEvent::TabChanged(tab));
            cx.notify();
        }
    }

    /// A tab's search went away (left, replaced, its tab closed or moved to another folder): its content search
    /// ends with it.
    pub(super) fn inside_left(&mut self, tab: TabId) {
        if self.searching.inside.as_ref().is_some_and(|job| job.tab == tab) {
            self.searching.inside = None;
            self.source.inside_cancel();
        }
    }

    /// One of core's `search-event`s: handed to the pump, which applies them in order.
    pub fn inside_heard(&mut self, event: &SearchEvent, cx: &mut Context<Self>) {
        if self.searching.inside.as_ref().is_none_or(|job| job.id != event.id) {
            return;
        }
        self.ensure_inside_pump(cx);
        if let Some(events) = &self.searching.inside_events
            && events.try_send(event.clone()).is_ok()
        {
            self.searching.inside_waiting += 1;
        }
    }

    /// Whether every event handed over has been applied (tests wait for it).
    #[cfg(test)]
    #[must_use]
    pub fn inside_idle(&self) -> bool {
        self.searching.inside_waiting == 0
    }

    /// The pump, made at the first content search: the events waiting, their new files read through the source,
    /// then applied. Every event that is waiting is taken with the first, and so is what comes while a long list's rows
    /// are being put in order: each application copies the run's results and puts its rows in order again, so taking
    /// them one at a time while they came faster than they were applied made a big search's cost grow with the square
    /// of what it found.
    fn ensure_inside_pump(&mut self, cx: &mut Context<Self>) {
        if self.searching.inside_events.is_some() {
            return;
        }
        let (events, heard) = async_channel::unbounded::<SearchEvent>();
        self.searching.inside_events = Some(events);
        let source = self.source.clone();
        cx.spawn(async move |this, cx| {
            while let Ok(first) = heard.recv().await {
                let Ok(tab) = this.update(cx, |this, _| this.searching.inside.as_ref().map(|job| job.tab)) else {
                    return;
                };
                if let Some(tab) = tab {
                    Self::rows_built(&this, tab, cx).await;
                }
                let mut waiting = vec![first];
                while let Ok(more) = heard.try_recv() {
                    waiting.push(more);
                }
                // One read per run of events of the same search, in order, with how many events it holds.
                let mut reads: Vec<(Heard, usize)> = Vec::new();
                for event in waiting {
                    match reads.last_mut() {
                        Some((read, count)) if read.id == event.id => {
                            read.said.push(event.said);
                            *count += 1;
                        }
                        _ => reads.push((
                            Heard {
                                said: vec![event.said],
                                id: event.id,
                            },
                            1,
                        )),
                    }
                }
                for (read, count) in reads {
                    // The files of this batch that have no row yet.
                    let unread = this.update(cx, |this, _| this.inside_unread(&read));
                    let Ok(unread) = unread else { return };
                    let batch = if unread.is_empty() {
                        BatchFiles::default()
                    } else {
                        let files = source.entries_of(unread).await;
                        let sorting = this.update(cx, |this, cx| this.inside_files(&read.id, files, cx));
                        let Ok(sorting) = sorting else { return };
                        sorting.await
                    };
                    let applied = this.update(cx, |this, cx| {
                        this.searching.inside_waiting = this.searching.inside_waiting.saturating_sub(count);
                        this.inside_apply(read, batch, cx);
                    });
                    if applied.is_err() {
                        return;
                    }
                }
            }
        })
        .detach();
    }

    /// The files a batch names that were not read yet (none when the batch is another search's).
    fn inside_unread(&mut self, heard: &Heard) -> Vec<PathBuf> {
        let Some(job) = self.searching.inside.as_mut().filter(|job| job.id == heard.id) else {
            return Vec::new();
        };
        let mut unread = Vec::new();
        for said in &heard.said {
            if let Said::Matches(matches) = said {
                for m in matches {
                    if !m.path.is_empty() && job.seen.insert(m.path.clone()) {
                        unread.push(PathBuf::from(&m.path));
                    }
                }
            }
        }
        unread
    }

    /// Sorts out the files a batch was the first to name, on a background thread ([`BatchFiles`]). None of them when
    /// the batch is another search's.
    fn inside_files(&self, id: &str, files: Vec<FileEntry>, cx: &Context<Self>) -> Task<BatchFiles> {
        let job = self.searching.inside.as_ref().filter(|job| job.id == id);
        let run = job.and_then(|job| self.tabs.get(&job.tab)?.find.as_ref().filter(|run| run.id == job.find));
        let Some(run) = run else {
            return Task::ready(BatchFiles::default());
        };
        let (listed, kept, filters) = (run.entries.clone(), run.kept, inside_filters(&run.query));
        cx.background_spawn(async move { BatchFiles::new(files, listed, kept, &filters) })
    }

    /// Takes the tab's hit map and inside-only set into `run`: the rows keep their own lines and the row spec is
    /// only a cache, so the batch that follows changes the sets in place instead of copying everything found.
    fn take_inside_maps(&mut self, tab: TabId, find: u64, run: &mut FindRun) {
        if let Some(t) = self.tabs.get_mut(&tab) {
            t.rows_spec = None;
            if let Some(f) = t.find.as_mut().filter(|f| f.id == find) {
                run.inside.hits = std::mem::take(&mut f.inside.hits);
                run.inside.only = std::mem::take(&mut f.inside.only);
            }
        }
    }

    /// Adds what a batch found to its run, if the run is still the tab's.
    fn inside_apply(&mut self, heard: Heard, batch: BatchFiles, cx: &mut Context<Self>) {
        let _span = crate::perf::span("inside applied");
        let Some(job) = self.searching.inside.as_mut().filter(|job| job.id == heard.id) else {
            return;
        };
        let (tab, find_id, started) = (job.tab, job.find, job.started);
        // A file is read once, in the batch that first names it, so the job keeps those refused for the batches after.
        job.refused.extend(batch.refused);
        let refused = std::mem::take(&mut job.refused);
        let Some(mut run) = self
            .tabs
            .get(&tab)
            .and_then(|t| t.find.as_ref())
            .filter(|f| f.id == find_id)
            .cloned()
        else {
            self.inside_left(tab);
            return;
        };
        self.take_inside_maps(tab, find_id, &mut run);
        let mut ended: Option<Option<InsideFailure>> = None;
        let mut core_took = None;
        let hits = Arc::make_mut(&mut run.inside.hits);
        let mut matches = run.inside.matches;
        let mut lines = 0;
        for said in heard.said {
            match said {
                Said::Matches(found) => {
                    lines += found.len();
                    matches += add_hits(hits, &found, &refused);
                }
                Said::Took(took) => core_took = Some(took),
                Said::Error(message) => ended = Some(Some(InsideFailure::Said(message))),
                Said::Finished => ended = ended.or(Some(None)),
            }
        }
        if let Some(job) = self.searching.inside.as_mut() {
            job.refused = refused;
            job.heard += lines;
            run.inside.limited = ended.is_some() && job.limit.is_some_and(|limit| job.heard >= limit);
        }
        if !batch.files.is_empty() {
            // The name search may have listed more since.
            let entries = if Arc::ptr_eq(&batch.listed, &run.entries) {
                batch.entries
            } else {
                with_files(&run.entries, &batch.files, run.kept)
            };
            // The files added come last. Beside an older search's results, they are all of the batch's.
            let others = if run.kept {
                entries.len().saturating_sub(batch.files.len())
            } else {
                run.entries.len()
            };
            let added = entries.iter().skip(others).filter_map(|e| e.path.to_str());
            Arc::make_mut(&mut run.inside.only).extend(added.map(str::to_string));
            run.entries = entries;
        }
        run.inside.matches = matches;
        if core_took.is_some() {
            run.inside.took = core_took;
        }
        let ends = ended.is_some();
        if let Some(error) = ended {
            run.inside.running = false;
            if run.inside.took.is_none() {
                run.inside.took = Some(since(started, cx));
            }
            if error.is_some() {
                run.inside.error = error;
            }
        }
        self.update_tab(tab, |t| t.find = Some(run));
        self.rebuild_rows(tab, cx);
        if ends {
            self.searching.inside = None;
            self.keep_what_was_found(tab, cx);
        }
        cx.emit(ExplorerEvent::TabChanged(tab));
        cx.notify();
    }

    /// The content search named `id` couldn't start, or was stopped as it started.
    fn inside_ended(&mut self, id: &str, error: Option<InsideFailure>, cx: &mut Context<Self>) {
        let Some(job) = self.searching.inside.take_if(|job| job.id == id) else {
            return;
        };
        self.update_tab(job.tab, |t| {
            if let Some(find) = t.find.as_mut().filter(|f| f.id == job.find) {
                find.inside.running = false;
                if error.is_some() {
                    find.inside.error = error;
                }
            }
        });
        self.keep_what_was_found(job.tab, cx);
        cx.emit(ExplorerEvent::TabChanged(job.tab));
        cx.notify();
    }
}

/// How long it has been since `started`, by the executor's clock (a test's own time in tests).
fn since(started: Instant, cx: &Context<Explorer>) -> Duration {
    cx.background_executor().now().saturating_duration_since(started)
}

/// What a search inside files reads: whether it reads text files, and which documents and pictures, by extension. The
/// switches of the box say so, less what its `filters` refuse whatever it holds.
fn kinds_read(options: SearchOptions, filters: &str) -> (bool, Vec<&'static str>) {
    let mut documents = if options.documents {
        doctext::kinds(options.ocr)
    } else {
        Vec::new()
    };
    let kept = extensions_kept(filters);
    if kept.is_empty() {
        return (true, documents);
    }
    let text = kept.iter().any(|ext| !documents.contains(&ext.as_str()));
    documents.retain(|kind| kept.iter().any(|ext| ext == kind));
    (text, documents)
}

/// What a search inside files leaves out beside what the search by name did, `by_name`. What .gitignore files list is
/// first, as only the first few are told by name. The documents' reader takes no notice of those files, nor of the
/// kinds of files that are excluded (`*.pdf`).
fn left_out(request: &InsideRequest, by_name: &[NotSearched]) -> Arc<[NotSearched]> {
    let gitignored = (request.text && !request.everything).then_some(NotSearched::GitIgnored);
    let is_read = |kind: &str| request.documents.iter().any(|read| read.eq_ignore_ascii_case(kind));
    let excluded = request.exclusions.iter();
    let named = excluded.filter(|name| match name.strip_prefix("*.") {
        Some(kind) => request.text && !is_read(kind),
        None => true,
    });
    gitignored
        .into_iter()
        .chain(named.cloned().map(NotSearched::Named))
        .filter(|left_out| !by_name.contains(left_out))
        .collect()
}

/// Takes the files an earlier content search added out of a run's results (a newer one starts from the names).
pub(super) fn drop_inside_files(find: &mut FindRun) {
    if find.inside.only.is_empty() {
        return;
    }
    let only = find.inside.only.clone();
    let kept: Vec<FileEntry> = find
        .entries
        .iter()
        .filter(|e| !e.path.to_str().is_some_and(|path| only.contains(path)))
        .cloned()
        .collect();
    find.entries = kept.into();
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::paths::THIS_PC;

    #[test]
    fn a_marks_term_is_never_text_to_look_for_inside_files() {
        for term in [
            "label:red",
            "LBL:red",
            "!tag:old",
            "tag:work",
            "has:comment",
            "cmt:x",
            "comment:lacp",
        ] {
            assert_eq!(inside_words(&format!("{term} budget")), "budget", "{term}");
            assert_eq!(inside_filters(term), "", "{term}");
        }
        assert_eq!(inside_words("ext:pdf budget"), "budget");
    }

    #[test]
    fn the_words_looked_for_inside_files_leave_out_filters_paths_and_wildcards() {
        assert_eq!(inside_words("budget"), "budget");
        assert_eq!(inside_words("ext:pdf budget meeting"), "budget meeting");
        assert_eq!(inside_words("\"two words\" size:>1mb"), "two words");
        assert_eq!(inside_words("*.rs"), "", "a wildcard is about names");
        assert_eq!(inside_words("src\\lib"), "", "a path is about names");
        assert_eq!(inside_words("ext:pdf"), "", "filters alone look for nothing");
        assert_eq!(inside_words("a"), "", "one letter is in every file");
        assert_eq!(inside_words("folder: notes"), "", "folders hold no lines");
        assert_eq!(inside_words("http://x"), "", "a slash makes it a path");
        assert_eq!(
            inside_words("12:30 meeting"),
            "12:30 meeting",
            "a colon alone is no filter"
        );
    }

    #[test]
    fn a_regular_expression_is_looked_for_as_it_was_typed() {
        for expression in ["error.*timeout", r"\d{4}", "colou?r", "https?://x"] {
            assert_eq!(text_asked(expression, true), expression);
            assert_eq!(text_asked(expression, false), "", "{expression}: about names");
        }
        assert_eq!(text_asked(r"ext:rs path:src D:\work fn \w+_test", true), r"fn \w+_test");
        assert_eq!(text_asked(r#"ext:json "id":  \d+ size:>1kb"#, true), r#""id":  \d+"#);
        assert_eq!(text_asked("ext:pdf budget", false), "budget");
        // Bug: this was taken for a path on a drive X:, and nothing was looked for.
        assert_eq!(text_asked(r"x:\s*\d+", true), r"x:\s*\d+");
    }

    #[test]
    fn a_search_by_marks_or_media_looks_for_nothing_inside_files() {
        for query in ["budget tag:work", "beach taken:2024", "!has:comment budget"] {
            assert_eq!(text_asked(query, false), "", "{query}");
            assert_eq!(text_asked(query, true), "", "{query}");
        }
    }

    #[test]
    fn only_the_filters_that_say_which_files_narrow_what_is_found_inside() {
        assert_eq!(inside_filters("ext:pdf budget size:>1mb"), "ext:pdf size:>1mb");
        assert_eq!(inside_filters("budget"), "");
        assert_eq!(inside_filters("path:src tag:work dm:7d x"), "dm:7d");
    }

    /// Bug (issue #149): with Documents on, the text files weren't read.
    #[test]
    fn documents_are_read_beside_the_text_files_unless_the_filters_leave_one_of_them_nothing() {
        let switches = |documents, ocr| SearchOptions {
            documents,
            ocr,
            ..SearchOptions::default()
        };
        let (text, documents) = kinds_read(switches(true, false), "size:>1kb");
        assert!(text && documents.contains(&"pdf") && !documents.contains(&"png"));
        let (text, documents) = kinds_read(switches(true, true), "");
        assert!(text && documents.contains(&"pdf") && documents.contains(&"png"));
        for (options, filters, text, documents) in [
            (switches(false, false), "", true, &[][..]),
            (switches(false, true), "ext:pdf;png", true, &[]),
            (switches(true, false), "ext:pdf", false, &["pdf"]),
            (
                switches(true, false),
                "ext:.DOCX;pdf size:>1mb",
                false,
                &["pdf", "docx"],
            ),
            (switches(true, false), "ext:pdf ext:txt", true, &["pdf"]),
            (switches(true, false), "ext:txt", true, &[]),
            (switches(true, false), "ext:png", true, &[]),
            (switches(true, true), "ext:png", false, &["png"]),
        ] {
            assert_eq!(kinds_read(options, filters), (text, documents.to_vec()), "{filters}");
        }
    }

    /// `file:` and `folder:` take no value, and the search reads one with a value as a name. So does the search
    /// inside files.
    #[test]
    fn a_kind_filter_with_a_value_is_a_word_as_the_search_reads_it() {
        assert_eq!(inside_words("file:x"), "file:x");
        assert_eq!(inside_filters("file:x"), "");
        assert_eq!(inside_words("file: report"), "report");
        assert_eq!(inside_filters("file: report"), "file:");
        assert_eq!(inside_words("FOLDER:notes budget"), "FOLDER:notes budget");
    }

    #[test]
    fn contents_are_searched_in_folders_on_disk_and_unasked_below_a_drives_top() {
        assert!(can_search_inside(&Location::parse("C:\\Users\\me")));
        assert!(can_search_inside(&Location::parse("D:\\")));
        assert!(!can_search_inside(&Location::parse(THIS_PC)));
        assert!(inside_unasked(&Location::parse("C:\\Users\\me")));
        assert!(
            !inside_unasked(&Location::parse("D:\\")),
            "a whole drive waits to be asked"
        );
    }

    #[test]
    fn a_batchs_files_go_after_what_is_listed_and_the_ones_listed_already_are_left_out() {
        let files = |names: &[&str]| -> Vec<FileEntry> {
            names
                .iter()
                .map(|name| crate::explorer::fake::file("C:\\x", name, 1, 1))
                .collect()
        };
        let listed: Arc<[FileEntry]> = files(&["b.txt", "a.txt"]).into();
        let all = with_files(&listed, &files(&["d.txt", "a.txt", "c.txt"]), false);
        let names: Vec<&str> = all.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["b.txt", "a.txt", "d.txt", "c.txt"]);
        let same = with_files(&listed, &files(&["a.txt"]), false);
        assert!(Arc::ptr_eq(&same, &listed), "nothing new, so nothing is copied");
        // An older search's results: the file they have too is listed as this one found it.
        let anew = with_files(&listed, &files(&["d.txt", "a.txt", "c.txt"]), true);
        let names: Vec<&str> = anew.iter().map(|file| file.name.as_str()).collect();
        assert_eq!(names, ["b.txt", "d.txt", "a.txt", "c.txt"]);
    }

    #[test]
    fn a_match_becomes_a_hit_in_plain_and_matching_parts() {
        let found = Match {
            path: "C:\\x\\a.txt".into(),
            text: Some("    the needle is here\n".into()),
            line_number: Some(3),
            hits: vec![(8, 14)],
            first: Some(8..14),
            label: None,
        };
        let hit = hit_of(&found);
        assert_eq!((hit.line, hit.label), (Some(3), None));
        assert_eq!(hit.first, Some(8..14), "in the line as it is in the file");
        let parts: Vec<(&str, bool)> = hit.parts.iter().map(|p| (p.text.as_str(), p.hit)).collect();
        assert_eq!(parts, [("the ", false), ("needle", true), (" is here", false)]);
        let labelled = hit_of(&Match {
            label: Some("p. 3".into()),
            ..found
        });
        assert_eq!(labelled.label.as_deref(), Some("p. 3"));
    }
}
