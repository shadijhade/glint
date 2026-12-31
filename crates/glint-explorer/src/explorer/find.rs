//! Searching by name: Enter in the search box, searching as you type, Stop, leaving the results, saved searches.
//!
//! # How a search runs
//!
//! [`Explorer::run_find`] puts a [`FindRun`] in the tab (the file list then draws its states: searching,
//! nothing found, failed, the results) and asks the [`Source`](super::Source) to start the search. In the app that is
//! glint-core's `find_files`: the instant search index when its service runs and has the drives, else the bundled fd,
//! streaming results as they come. Each tab searches in its own lane (its id), so a newer search in a tab ends that
//! tab's older one and no other tab's.
//!
//! The stream is read by a GPUI task kept in the explorer, one per tab. What has come is added to the run at most
//! once per wake of the task (everything waiting is taken in one go), and, so a search of 50,000 names doesn't
//! copy the list again for every 40 ms batch, once the list is long a batch that would grow it by less than a
//! quarter waits for the next one (the end always shows everything). Each result carries a number: a stream's
//! answer for a search that was replaced or left is dropped.
//!
//! A search ends when a newer one starts in the tab, the tab goes to another folder, the tab is closed, New folder or
//! New file puts something in the folder, [`Explorer::stop_find`], [`Explorer::leave_find`] or
//! [`Explorer::clear_find`]. Each of those but the first tells the source to cancel the lane.
//!
//! # The flat view
//!
//! Ctrl+B ([`Explorer::toggle_flat_view`]) is a search with nothing to match: the same run, stream and rows, asked
//! for every file below the folder (`FLAT_QUERY`) and marked [`FindRun::flat`]. It has no words (its query is
//! empty), so the bars and the empty states word it as the folder's files, and Save, Search every drive and the
//! like are not offered. Settings' result limit applies to it as to a search, and says so ("Stopped at N").
//!
//! # History
//!
//! A search is a place in the tab's Back and Forward history (`history.rs`): begun in a folder, it comes after the
//! folder; leaving it for the folder is a step back, and Forward brings it back. The recent searches the empty box
//! offers are saved by the address bar.

use super::Tab;
use super::errors::FindError;
use super::find_types::{
    FLAT_QUERY, FindEngine, FindNotice, FindOptions, Found, InsideFiles, Matching, SearchIndex, Wider,
};
use super::history::restored_selection;
use super::in_comments::Flagged;
use super::model::{Explorer, Prefs};
use super::tab::Selection;
use super::types::{Caveats, Drive, DriveKind, ExplorerEvent, FindRun, Inside, NavOptions, NotSearched, TabId};
use glint_model::cut::after_prefix;
use glint_model::entries::{FileEntry, terms};
use glint_model::location::Location;
use glint_model::paths::device_name;
use glint_model::store::SavedSearch;
use gpui_kit::{App, AsyncApp, Context, Task, WeakEntity};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Once this many results show, a batch that would grow the list by less than a quarter waits for the next one.
const WORTH_WAITING_FROM: usize = 2_000;
/// Once this many show, a batch waits until the list grows to twice its length: what shows is copied each time, some
/// 50 ms for 100,000 results.
const WORTH_DOUBLING_FROM: usize = 50_000;
/// Where instant search stands is asked again when it was last read this long ago and a search as you type asks.
const INDEX_FRESH: Duration = Duration::from_secs(30);
/// How long a search without the index may take before the window offers instant search.
pub(super) const SLOW_WITHOUT_INDEX: Duration = Duration::from_secs(1);

/// The explorer's searching state.
#[derive(Default)]
pub(super) struct Searching {
    /// The numbers searches get.
    seq: u64,
    /// The task reading each tab's search stream; dropping it stops reading.
    jobs: HashMap<TabId, Task<()>>,
    /// Where instant search stands, and when that was read.
    index: Option<(SearchIndex, Instant)>,
    index_reading: bool,
    /// The "instant search finds names in milliseconds" notice was raised in this run of the app.
    offered: bool,
    /// The search inside files that runs (`inside.rs`): core has one at a time.
    pub(super) inside: Option<super::inside::InsideJob>,
    /// The numbers content searches get.
    pub(super) inside_serial: u64,
    /// Core's events to the pump that reads them, once a content search has run.
    pub(super) inside_events: Option<async_channel::Sender<super::inside::SearchEvent>>,
    /// Events handed to the pump that it hasn't applied yet.
    pub(super) inside_waiting: usize,
}

/// What a stream has brought that is not yet part of the run.
struct Progress {
    pending: Vec<FileEntry>,
    /// What the index found by a comment or a tag (`in_comments.rs`).
    flagged: Flagged,
}

/// The search a stream brings the results of.
#[derive(Clone, Copy)]
struct Streaming {
    tab: TabId,
    id: u64,
    started: Instant,
}

/// Which search a tab runs in core: the tab's own lane.
fn lane(tab: TabId) -> String {
    tab.to_string()
}

fn no_entries() -> Arc<[FileEntry]> {
    Arc::from(Vec::<FileEntry>::new())
}

/// `w` without a leading `path:` (any case) and without a leading `\\?\`.
fn bare_term(word: &str) -> &str {
    let word = after_prefix(word, "path:").unwrap_or(word);
    word.strip_prefix("\\\\?\\").unwrap_or(word)
}

/// Whether `text` starts with a drive letter, a colon and a separator ("D:\", "d:/").
pub(super) fn starts_with_drive(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next(), chars.next()),
        (Some(letter), Some(':'), Some('\\' | '/')) if letter.is_ascii_alphabetic()
    )
}

/// Whether `term` is a path on a drive. Among an expression's terms (`regex`) `x:\s*\d+` is none, though it starts like
/// one: `\s` and `\d` are classes there.
pub(super) fn names_drive(term: &str, regex: bool) -> bool {
    starts_with_drive(term) && !(regex && has_a_class(term))
}

/// Whether `text` has one of the classes of an expression, `\d` say. A folder's name goes on after its first letter:
/// `D:\docs` has none.
fn has_a_class(text: &str) -> bool {
    text.split('\\').skip(1).any(|after| {
        let mut chars = after.chars();
        matches!(chars.next(), Some('d' | 'D' | 'w' | 'W' | 's' | 'S' | 'b' | 'B'))
            && chars.next().is_none_or(|c| !c.is_alphanumeric())
    })
}

/// Whether the path `typed` is `folder` or below it, by whole names: `d:\workshop` is not below `d:\work`. Both are
/// lowercase, with `\` between names and none at the end.
fn is_within(typed: &str, folder: &str) -> bool {
    typed
        .strip_prefix(folder)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

/// Where a search from `location` looks: there, unless an absolute drive path typed outside it names another. From a page
/// (This PC, a plugin's) it looks on every drive. With `regex` the words are an expression.
pub(super) fn find_scope(query: &str, location: &Location, regex: bool) -> Location {
    if location.is_page() {
        return Location::default();
    }
    let all = terms(query);
    // After `path:` it is a path in any case.
    let drive = |word: &str| names_drive(bare_term(word), regex && after_prefix(word, "path:").is_none());
    let Some(term) = all.iter().find(|w| drive(w)).map(|w| bare_term(w)) else {
        return location.clone();
    };
    let typed = term.replace('/', "\\").to_lowercase();
    // The typed path is text, so the folder is compared with it as text.
    let here = location.text().trim_end_matches(['\\', '/']).to_lowercase();
    if is_within(&typed, &here) {
        return location.clone();
    }
    // The drive letter was checked above, so the first character is a letter.
    let letter = typed.chars().next().map_or('C', |c| c.to_ascii_uppercase());
    Location::parse(&format!("{letter}:\\"))
}

/// What the engine is asked for a search: every file for a flat view, typos and ranking for words.
fn find_options(prefs: &Prefs, wider: &Wider, query: &str) -> FindOptions {
    let flat = wider.flat;
    FindOptions {
        hidden: prefs.list.show_hidden,
        respect_ignore: prefs.find.respect_ignore && !wider.skip_nothing,
        max_results: if wider.unlimited {
            None
        } else {
            prefs.find.max_results.and_then(|max| usize::try_from(max).ok())
        },
        // Typos allowed when nothing matches as typed; past the limit, the best matches are what's kept. A flat
        // view has nothing to rank or to mistype: past the limit it keeps the first files the engine comes to.
        matching: Matching {
            fuzzy: !flat,
            rank: !flat,
            // Plain words also look in tags and comments, as they are typed too: the index answers from memory.
            marks: !flat && !super::inside::inside_words(query).is_empty(),
        },
        exclude: if wider.skip_nothing {
            Vec::new()
        } else {
            prefs.find.exclusions.clone()
        },
    }
}

/// What is inside the files: searched too when the search has words for it (`regex`: an expression), unasked below a
/// drive's top. Also whether that search starts with this one.
fn inside_plan(query: &str, scope: &Location, wider: &Wider, regex: bool) -> (Inside, bool) {
    let words = super::inside::text_asked(query, regex);
    let can_inside = !words.is_empty() && super::inside::can_search_inside(scope);
    let inside_now = can_inside
        && wider.inside != InsideFiles::NamesOnly
        && (wider.inside == InsideFiles::Also || super::inside::inside_unasked(scope));
    let inside = Inside {
        words: if can_inside { words } else { String::new() },
        offered: can_inside && !inside_now && wider.inside != InsideFiles::NamesOnly,
        ..Default::default()
    };
    (inside, inside_now)
}

impl Explorer {
    /// Where instant search stood when last read, if it has been ([`Explorer::set_search_index`]).
    #[must_use]
    pub fn search_index(&self) -> Option<&SearchIndex> {
        self.searching.index.as_ref().map(|(index, _)| index)
    }

    /// Tells the explorer where instant search stands. The status bar's model hands over each answer of the service, from
    /// the start on, so that folders show their sizes as they open and nobody has to search first (issue #192).
    pub fn set_search_index(&mut self, index: Option<SearchIndex>, cx: &mut Context<Self>) {
        let changed = self.search_index() != index.as_ref();
        // A folder on screen whose drive just became ready shows its sizes without waiting for a navigation.
        let before = self.sized_on_screen();
        let now = cx.background_executor().now();
        self.searching.index = index.map(|index| (index, now));
        if changed {
            cx.notify();
            self.sizes_after_index(before, cx);
        }
    }

    /// Asks the source how instant search stands, in the background. A question under way isn't repeated; a
    /// question that gets no answer keeps what was known.
    #[must_use = "dropping the task stops waiting for the answer; `.detach()` it to let it run"]
    pub fn refresh_search_index(&mut self, cx: &mut Context<Self>) -> Task<()> {
        if std::mem::replace(&mut self.searching.index_reading, true) {
            return Task::ready(());
        }
        let asking = self.source.search_index();
        cx.spawn(async move |this, cx| {
            let answer = asking.await;
            this.update(cx, |this, cx| {
                this.searching.index_reading = false;
                if answer.is_some() {
                    this.set_search_index(answer, cx);
                }
            })
            .ok();
        })
    }

    /// The drives a search from This PC looks through.
    fn searched_drives(&self) -> impl Iterator<Item = &Drive> {
        self.drives
            .iter()
            .filter(|d| d.kind.is_hard_disk() || d.kind == DriveKind::Removable)
    }

    /// Whether the index has the drive `path` is on, ready to answer (`indexed`).
    pub(super) fn indexed(&self, path: &str) -> bool {
        self.search_index().is_some_and(|index| index.indexed(path))
    }

    /// Whether the index has the drive `location` is on, ready to answer.
    #[must_use]
    pub fn indexed_location(&self, location: &Location) -> bool {
        // The index is told by the drive letter, which the text keeps.
        self.indexed(&location.text())
    }

    /// Whether a search for `query` from `location` is the index's or Everything's alone, answered in milliseconds, so it
    /// can run as it's typed. fd's walks, .gitignore rules and what photos, videos and songs say (read from each file) wait for
    /// Enter, while typing filters what's shown; so do filters and paths while the service is older than the app, as fd
    /// answers them until it's updated. Until where instant search stands is known (see
    /// [`Explorer::refresh_search_index`]) nothing is the index's alone.
    pub fn finds_as_typed(&self, query: &str, location: &Location, cx: &App) -> bool {
        if Prefs::one(cx, |s| s.find_respect_ignore) || glint_model::entries::has_prop_filter(query) {
            return false;
        }
        let outdated = self.search_index().is_some_and(|index| index.outdated);
        let is_the_index_s = !(outdated && glint_model::entries::has_filter_or_path(query));
        let is_everything_s = !glint_model::entries::has_marks_filter(query);
        let at_once =
            |path: &str| (is_the_index_s && self.indexed(path)) || (is_everything_s && self.everything_finds(path));
        let scope = find_scope(query, location, super::inside::switches(cx).matching.regex);
        if scope.is_this_pc() {
            self.searched_drives().all(|d| at_once(&d.path))
        } else {
            at_once(&scope.text())
        }
    }

    /// The search box paused on `query`: searches the open folder's subfolders if [`Explorer::finds_as_typed`] says the
    /// index answers at once. Where instant search stands is read first when it isn't known, or was last read long ago.
    #[must_use = "dropping the task stops waiting for the search; `.detach()` it to let it run"]
    pub fn find_as_typed(&mut self, query: &str, cx: &mut Context<Self>) -> Task<()> {
        let tab = self.active_tab_id();
        let Some(location) = self.tabs.get(&tab).map(|t| t.location.clone()) else {
            return Task::ready(());
        };
        let now = cx.background_executor().now();
        let known = self
            .searching
            .index
            .as_ref()
            .map(|(_, at)| now.saturating_duration_since(*at) < INDEX_FRESH);
        if known == Some(false) {
            self.refresh_search_index(cx).detach();
        }
        self.look_at_everything_again(cx);
        if known.is_some() {
            return if self.finds_as_typed(query, &location, cx) {
                self.run_find_in(tab, query, &Wider::default().names_only(), cx)
            } else {
                Task::ready(())
            };
        }
        let asking = self.refresh_search_index(cx);
        let query = query.to_string();
        cx.spawn(async move |this, cx| {
            asking.await;
            // Still the same box, in the same folder: the person hasn't moved on while the service answered.
            let running = this
                .update(cx, |this, cx| {
                    let same = this
                        .tabs
                        .get(&tab)
                        .is_some_and(|t| t.location == location && t.filter == query);
                    (same && this.finds_as_typed(&query, &location, cx))
                        .then(|| this.run_find_in(tab, &query, &Wider::default().names_only(), cx))
                })
                .ok()
                .flatten();
            if let Some(running) = running {
                running.await;
            }
        })
    }

    /// Searches the open folder and its subfolders (or every drive, from This PC) by name or path: the index, else fd.
    /// An empty query leaves the results for the folder ([`Explorer::clear_find`]). The tab shows the results as they
    /// come; the task resolves when the search ends (or is replaced or left).
    ///
    /// `wider` searches more widely than Settings say, once: elsewhere, without the limit, or skipping nothing.
    #[must_use = "dropping the task stops waiting for the search, not the search; `.detach()` it to let it run"]
    pub fn run_find(&mut self, query: &str, wider: &Wider, cx: &mut Context<Self>) -> Task<()> {
        let tab = self.active_tab_id();
        self.run_find_in(tab, query, wider, cx)
    }

    /// [`Explorer::run_find`] in a particular tab.
    #[must_use = "dropping the task stops waiting for the search, not the search; `.detach()` it to let it run"]
    pub fn run_find_in(&mut self, tab: TabId, query: &str, wider: &Wider, cx: &mut Context<Self>) -> Task<()> {
        self.run_find_with(tab, query, wider, true, cx)
    }

    /// A search brought back from Back or Forward runs again as `wider` says it ran (its results weren't kept, or weren't
    /// all in when it was left). The history already has it where it belongs.
    #[must_use = "dropping the task stops waiting for the search, not the search; `.detach()` it to let it run"]
    pub(super) fn run_find_again(
        &mut self,
        tab: TabId,
        query: &str,
        wider: &Wider,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        self.run_find_with(tab, query, wider, false, cx)
    }

    /// Runs a search in `tab`. With `history`, a search begun where the tab showed its folder is a place of its own
    /// after the folder (`history.rs`); refining the search shown stays the same place.
    fn run_find_with(
        &mut self,
        tab: TabId,
        query: &str,
        wider: &Wider,
        history: bool,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let flat = wider.flat;
        if query.trim().is_empty() && !flat {
            self.clear_find_in(tab, cx);
            return Task::ready(());
        }
        let Some(t) = self.tabs.get(&tab) else {
            return Task::ready(());
        };
        let prefs = Prefs::read(cx);
        let regex = super::inside::switches(cx).matching.regex;
        let typed_scope = || find_scope(query, &t.location, regex);
        let scope = wider.scope.clone().unwrap_or_else(typed_scope);
        // Every file of every drive isn't a view anyone can use: a flat view is one folder's.
        if flat && scope.is_this_pc() {
            return Task::ready(());
        }
        // A flat view asks the engine for every file; the run itself has no words.
        let (asked, query) = if flat { (FLAT_QUERY, "") } else { (query, query) };
        // What's in the Recycle Bin, the Gallery or Recent isn't in folders to search, and no search reads what is on a
        // phone: the box filters it as it's typed.
        if scope.is_recycle_bin() || scope.is_gallery() || scope.is_recent() || scope.is_on_device() {
            if scope.is_recycle_bin() {
                cx.emit(ExplorerEvent::Find(FindNotice::NothingBelowRecycleBin));
            } else if let Some(device) = device_name(&scope.text()) {
                let device = device.to_owned();
                cx.emit(ExplorerEvent::Find(FindNotice::NothingBelowDevice { device }));
            }
            // The results of a drive that was typed here go, and the box narrows the place again.
            self.leave_find(Some(tab), cx);
            return Task::ready(());
        }
        self.searching.seq += 1;
        let id = self.searching.seq;
        let roots: Vec<String> = if scope.is_this_pc() {
            self.searched_drives().map(|d| d.path.clone()).collect()
        } else {
            // The engine takes the folders it searches as text.
            vec![scope.text().into_owned()]
        };
        let options = find_options(&prefs, wider, query);
        let mut skipped: Vec<NotSearched> = options.exclude.iter().cloned().map(NotSearched::Named).collect();
        if options.respect_ignore {
            skipped.push(NotSearched::GitIgnored);
        }
        // The same folder searched again keeps showing the last results until the first new ones come.
        let before = t.find.as_ref().filter(|f| f.scope == scope);
        let entries = before.map_or_else(no_entries, |f| f.entries.clone());
        // The same search again also keeps what is selected.
        let again = before.is_some_and(|f| f.query == query && f.flat == flat);
        // Close matches stay listed as such: they don't have the words as they were typed.
        let fuzzy = again && before.is_some_and(|f| f.caveats.fuzzy);
        let engine = t.find.as_ref().and_then(|f| f.engine);
        let kept = !entries.is_empty();
        // The folder, as it was before the search: Back from the results goes there.
        let folder = (history && t.ready && t.find.is_none()).then(|| t.folder_visit());
        let (inside, inside_now) = inside_plan(query, &scope, wider, regex);
        // The older search's content search (this tab's) ends with it.
        self.inside_left(tab);
        self.update_tab(tab, |t| {
            if let Some(folder) = folder {
                t.leave_for_new(folder);
                // A grouping chosen for an earlier search's results was theirs alone.
                t.results_group = None;
            }
            t.find = Some(FindRun {
                id,
                query: query.to_string(),
                flat,
                engine,
                scope,
                wider: wider.clone(),
                entries,
                lost: no_entries(),
                kept,
                running: true,
                elapsed: Duration::ZERO,
                caveats: Caveats {
                    limited: false,
                    fuzzy,
                    no_hidden: !options.hidden,
                },
                error: None,
                skipped,
                inside,
            });
            if !again {
                t.selection = Selection::default();
            }
            t.renaming = None;
        });
        if self.resolve_view(tab, cx) {
            cx.emit(ExplorerEvent::ViewChanged(tab));
        }
        self.rebuild_rows(tab, cx);
        cx.emit(ExplorerEvent::SelectionChanged(tab));
        self.tab_changed(tab, cx);

        let streaming = Streaming {
            tab,
            id,
            started: cx.background_executor().now(),
        };
        let waiting = self.start_reading(streaming, roots, asked.to_string(), options, cx);
        if inside_now {
            self.search_inside(tab, wider, cx);
        }
        waiting
    }

    /// Starts the engine's search and reads its results into the tab, replacing the tab's older search job. The task
    /// it answers ends with the reading.
    fn start_reading(
        &mut self,
        streaming: Streaming,
        roots: Vec<String>,
        asked: String,
        options: FindOptions,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        let Streaming { tab, id, .. } = streaming;
        let starting = self.source.find(&lane(tab), roots, asked, options);
        let (finished, wait) = async_channel::bounded::<()>(1);
        let reading = cx.spawn(async move |this, cx| {
            // Dropped when the reading ends or is cancelled, which is what the returned task waits for.
            let _finished = finished;
            let stream = match starting.await {
                Ok(stream) => stream,
                Err(error) => {
                    this.update(cx, |this, cx| this.find_failed(tab, id, error, cx)).ok();
                    return;
                }
            };
            Self::read_stream(&this, cx, &stream, streaming).await;
        });
        // A newer search in the tab replaces this job, which stops reading; core ends the older search itself.
        self.searching.jobs.insert(tab, reading);
        // Closed, with nothing sent, when the reading ends.
        cx.spawn(async move |_, _| while wait.recv().await.is_ok() {})
    }

    /// F5 with results showing: the same search again, where it was run and as widely. Nothing if the active tab shows no
    /// search.
    #[must_use = "dropping the task stops waiting for the search, not the search; `.detach()` it to let it run"]
    pub fn rerun_find(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let Some(find) = self.active_tab().and_then(|t| t.find.as_ref()) else {
            return Task::ready(());
        };
        let (query, wider) = (find.query.clone(), find.again());
        self.run_find(&query, &wider, cx)
    }

    /// Whether the tab shows the flat view.
    #[must_use]
    pub fn is_flat(&self, tab: TabId) -> bool {
        self.tabs
            .get(&tab)
            .and_then(|t| t.find.as_ref())
            .is_some_and(|f| f.flat)
    }

    /// Whether the tab can show the flat view of its folder: a folder that has finished listing, not This PC (every
    /// file of every drive), the Recycle Bin, Recent, the Gallery, another computer's, a phone's or the inside of an
    /// archive.
    #[must_use]
    pub fn can_flatten(&self, tab: TabId) -> bool {
        self.tabs.get(&tab).is_some_and(|t| {
            t.ready && t.location.is_folder_path() && !t.location.is_on_device() && t.archive().is_none()
        })
    }

    /// Ctrl+B, in the active tab: every file of the folder and its subfolders as one list, or, when that is
    /// showing, back to the folder. See [`Explorer::toggle_flat_view_in`].
    #[must_use = "dropping the task stops waiting for the listing, not the listing; `.detach()` it to let it run"]
    pub fn toggle_flat_view(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let tab = self.active_tab_id();
        self.toggle_flat_view_in(tab, cx)
    }

    /// The flat view of `tab`'s folder is a search for every file below it, answered by the index (or fd, for a
    /// folder it doesn't have), so it streams in as results do, in the same rows, columns (with the folder of each
    /// file), sort, grid and batch rename. Like a search it is a place after the folder in Back and Forward;
    /// toggling again, Escape, Back, Up or opening a folder ends it. The task resolves when the listing ends.
    #[must_use = "dropping the task stops waiting for the listing, not the listing; `.detach()` it to let it run"]
    pub fn toggle_flat_view_in(&mut self, tab: TabId, cx: &mut Context<Self>) -> Task<()> {
        if self.is_flat(tab) {
            self.leave_find(Some(tab), cx);
            return Task::ready(());
        }
        if !self.can_flatten(tab) {
            return Task::ready(());
        }
        let Some(location) = self.tabs.get(&tab).map(|t| t.location.clone()) else {
            return Task::ready(());
        };
        self.run_find_with(tab, "", &Wider::flat_in(location), true, cx)
    }

    /// A saved search from the sidebar: its folder opens in this tab, with its query in the box, searched. Does nothing
    /// more when the folder can't be opened.
    #[must_use = "dropping the task stops waiting for the search; `.detach()` it to let it run"]
    pub fn run_saved_search(&mut self, saved: SavedSearch, cx: &mut Context<Self>) -> Task<()> {
        let tab = self.active_tab_id();
        let SavedSearch { query, folder } = saved;
        let opening = self.navigate_task(folder, NavOptions::in_tab(tab), cx);
        cx.spawn(async move |this, cx| {
            if !opening.await {
                return;
            }
            let running = this
                .update(cx, |this, cx| {
                    this.set_filter(&query, Some(tab), cx);
                    this.run_find_in(tab, &query, &Wider::default(), cx)
                })
                .ok();
            if let Some(running) = running {
                running.await;
            }
        })
    }

    /// A search could not start or failed outright: its error shows, with nothing found.
    fn find_failed(&mut self, tab: TabId, id: u64, error: FindError, cx: &mut Context<Self>) {
        let ours = self
            .tabs
            .get(&tab)
            .and_then(|t| t.find.as_ref())
            .is_some_and(|f| f.id == id);
        if !ours {
            return;
        }
        // A search that failed shows its error alone: what was found inside files goes with it.
        self.inside_left(tab);
        self.update_tab(tab, |t| {
            if let Some(find) = &mut t.find {
                find.running = false;
                find.error = Some(Arc::new(error));
                find.entries = no_entries();
                find.kept = false;
                find.inside = Inside::default();
            }
        });
        self.rebuild_rows(tab, cx);
        self.keep_what_was_found(tab, cx);
        cx.emit(ExplorerEvent::TabChanged(tab));
        cx.notify();
    }

    /// Applies what `stream` brings to the run, batch by batch, until the search is done or is no longer the tab's.
    async fn read_stream(
        this: &WeakEntity<Self>,
        cx: &mut AsyncApp,
        stream: &async_channel::Receiver<Found>,
        of: Streaming,
    ) {
        let Streaming { tab, id, started } = of;
        let mut progress = Progress {
            pending: Vec::new(),
            flagged: Flagged::default(),
        };
        while let Ok(first) = stream.recv().await {
            // A long list is put in order first, and what is found meanwhile goes in with this. Once the search has
            // ended these are its last results, and they wait for nothing.
            if !stream.is_closed() {
                Self::rows_built(this, tab, cx).await;
            }
            let mut batch = vec![first];
            while let Ok(more) = stream.try_recv() {
                batch.push(more);
            }
            let ended = this
                .update(cx, |this, cx| {
                    let _span = crate::perf::span("find applied");
                    this.found(tab, id, started, batch, &mut progress, cx)
                })
                .unwrap_or(true);
            if ended {
                return;
            }
        }
        // The stream closed without saying it finished (core's search thread went): what came is what there is.
        let closed = vec![Found::Finished {
            count: 0,
            elapsed: 0.0,
            limited: false,
            fuzzy: false,
        }];
        this.update(cx, |this, cx| this.found(tab, id, started, closed, &mut progress, cx))
            .ok();
    }

    /// Applies what a search said to its run, if the run is still the tab's. Returns whether the stream is done:
    /// the search finished, or this is no longer the tab's search.
    fn found(
        &mut self,
        tab: TabId,
        id: u64,
        started: Instant,
        batch: Vec<Found>,
        progress: &mut Progress,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(mut run) = self
            .tabs
            .get(&tab)
            .and_then(|t| t.find.as_ref())
            .filter(|f| f.id == id)
            .cloned()
        else {
            return true;
        };
        let mut ended = false;
        let mut changed = false;
        let mut slow_without_index = false;
        // The files this batch says were found by a comment or a tag, whose marks are to be read.
        let mut to_read: Vec<(String, u8)> = Vec::new();
        // The files to put under *In comments*, marked once the run is the tab's.
        let mut flagged: Vec<String> = Vec::new();
        for event in batch {
            match event {
                Found::Started { engine } => {
                    if run.engine != Some(engine) {
                        run.engine = Some(engine);
                        changed = true;
                    }
                }
                Found::Marked(marked) => to_read.append(&mut progress.flagged.note(marked)),
                Found::Entries(mut entries) => {
                    changed |= drop_kept(&mut run);
                    progress.pending.append(&mut entries);
                }
                Found::Error(error) => {
                    // The search's last word: it failed, and what it found goes with it.
                    ended = true;
                    changed = true;
                    let took = cx.background_executor().now().saturating_duration_since(started);
                    run.running = false;
                    run.elapsed = took;
                    run.caveats = Caveats::default();
                    run.error = Some(Arc::new(FindError::Find(error)));
                    run.entries = no_entries();
                    run.kept = false;
                    run.inside = Inside::default();
                    progress.pending.clear();
                    break;
                }
                Found::Finished { limited, fuzzy, .. } => {
                    ended = true;
                    changed = true;
                    let took = cx.background_executor().now().saturating_duration_since(started);
                    flagged.extend(add_pending(&mut run, progress));
                    // Nothing came at all: the older results (if they were kept) are not this search's.
                    drop_kept(&mut run);
                    run.running = false;
                    run.elapsed = took;
                    run.caveats.limited = limited;
                    run.caveats.fuzzy = fuzzy;
                    slow_without_index = took > SLOW_WITHOUT_INDEX && run.engine == Some(FindEngine::Fd);
                }
            }
        }
        if !ended && !progress.pending.is_empty() {
            let shown = run.entries.len();
            let part = if shown < WORTH_DOUBLING_FROM { 4 } else { 1 };
            let worth_waiting = shown >= WORTH_WAITING_FROM && progress.pending.len() * part < shown;
            if !worth_waiting {
                flagged.extend(add_pending(&mut run, progress));
                changed = true;
            }
        }
        if !changed {
            if !to_read.is_empty() {
                let words = super::inside::inside_words(&run.query);
                Self::read_flagged(tab, id, words, to_read, cx);
            }
            return false;
        }
        let failed = run.error.is_some();
        let words = if failed {
            String::new()
        } else {
            super::inside::inside_words(&run.query)
        };
        self.update_tab(tab, |t| t.find = Some(run));
        if !flagged.is_empty() {
            // After the run is the tab's: its sets are then the only ones and are marked in place.
            self.update_tab(tab, |t| {
                t.rows_spec = None;
                if let Some(find) = t.find.as_mut() {
                    super::in_comments::mark_rows(find, flagged);
                }
            });
        }
        Self::read_flagged(tab, id, words, to_read, cx);
        if failed {
            self.inside_left(tab);
        }
        self.rebuild_rows(tab, cx);
        if ended {
            self.keep_what_was_found(tab, cx);
        }
        // Not `tab_changed`: nothing the session keeps changed, and this runs for every batch.
        cx.emit(ExplorerEvent::TabChanged(tab));
        cx.notify();
        if slow_without_index {
            self.offer_instant_search(cx);
        }
        ended
    }

    /// The search in `tab` has ended: what stayed selected from the same one before and wasn't found again isn't selected
    /// any more. A command would reach it unseen.
    pub(super) fn keep_what_was_found(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(t) = self.tabs.get(&tab) else { return };
        let Some(find) = t.find.as_ref().filter(|find| !find.running && !find.inside.running) else {
            return;
        };
        let was = &t.selection;
        let found = |path: &&Path| find.entries.iter().any(|entry| entry.path == **path);
        let now = if was.is_empty() {
            // The keyboard can be on an item that isn't selected.
            Selection {
                focus: was.focus().filter(found).map(Path::to_path_buf),
                anchor: was.anchor().filter(found).map(Path::to_path_buf),
                ..Selection::default()
            }
        } else {
            restored_selection(was, &find.entries)
        };
        self.replace_selection(tab, now, cx);
    }

    /// After a slow search without the index: what it would have been with it, once. Raised only when instant search
    /// can be turned on (not installed, or stopped).
    fn offer_instant_search(&mut self, cx: &mut Context<Self>) {
        if self.searching.offered {
            return;
        }
        let asking = self.refresh_search_index(cx);
        cx.spawn(async move |this, cx| {
            asking.await;
            this.update(cx, |this, cx| {
                let can_turn_on = this.search_index().is_some_and(|index| index.can_turn_on);
                if can_turn_on && !std::mem::replace(&mut this.searching.offered, true) {
                    cx.emit(ExplorerEvent::Find(FindNotice::OfferInstantSearch));
                }
            })
            .ok();
        })
        .detach();
    }

    /// Stops reading a tab's search, and tells the source to end it if it was running. The tab's run isn't
    /// touched: the caller says what becomes of it.
    pub(super) fn stop_find_job(&mut self, tab: TabId, was_running: bool) {
        self.searching.jobs.remove(&tab);
        self.inside_left(tab);
        if was_running {
            self.source.cancel_find(&lane(tab));
        }
    }

    /// Stop: the active tab's running search ends, keeping what it found. The stream still brings its last words, which
    /// mark the run as no longer running. (What runs inside the files is stopped with [`Explorer::stop_inside`].)
    pub fn stop_find(&mut self) {
        let tab = self.active_tab_id();
        if self
            .tabs
            .get(&tab)
            .and_then(|t| t.find.as_ref())
            .is_some_and(|f| f.running)
        {
            self.source.cancel_find(&lane(tab));
        }
    }

    /// Leaves the results (stopping a search that runs) while keeping whatever text is in the filter box, and
    /// shows the folder again. The tab is the active one's by default.
    pub fn leave_find(&mut self, tab: Option<TabId>, cx: &mut Context<Self>) {
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        let Some(running) = self.tabs.get(&id).and_then(|t| t.find.as_ref()).map(|f| f.running) else {
            return;
        };
        let left = self.tabs.get(&id).map(Tab::visit);
        self.stop_find_job(id, running);
        self.update_tab(id, |t| {
            t.find = None;
            t.selection = Selection::default();
            if let Some(left) = left {
                t.back_from_search(left);
            }
        });
        self.after_find_ended(id, cx);
        self.reload(Some(id), cx).detach();
    }

    /// Leaves the results (and the filter) for the folder itself, in the active tab.
    pub fn clear_find(&mut self, cx: &mut Context<Self>) {
        let tab = self.active_tab_id();
        self.clear_find_in(tab, cx);
    }

    /// [`Explorer::clear_find`] in a particular tab.
    pub fn clear_find_in(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(t) = self.tabs.get(&tab) else {
            return;
        };
        let find = t.find.as_ref().map(|f| f.running);
        if find.is_none() && t.filter.is_empty() {
            return;
        }
        let left = find.is_some().then(|| t.visit());
        if let Some(running) = find {
            self.stop_find_job(tab, running);
        }
        self.update_tab(tab, |t| {
            t.filter.clear();
            if t.find.take().is_some() {
                t.selection = Selection::default();
            }
            if let Some(left) = left {
                t.back_from_search(left);
            }
        });
        self.after_find_ended(tab, cx);
        if find.is_some() {
            self.reload(Some(tab), cx).detach();
        }
    }

    /// The tab shows its folder again, not a search: its view, sort, columns and rows follow.
    pub(super) fn after_find_ended(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.show_as_kept(tab, None, cx);
        if self.resolve_view(tab, cx) {
            cx.emit(ExplorerEvent::ViewChanged(tab));
        }
        self.rebuild_rows(tab, cx);
        cx.emit(ExplorerEvent::SelectionChanged(tab));
        self.tab_changed(tab, cx);
    }
}

/// Adds what has come to the run's results, and gives back the files the index flagged as found by a comment or a
/// tag, for `in_comments.rs` to mark once the run is the tab's.
fn add_pending(run: &mut FindRun, progress: &mut Progress) -> Vec<String> {
    if progress.pending.is_empty() {
        return Vec::new();
    }
    // The files the index found by a comment or a tag go under their own header, with no line until read. The
    // index and the search inside files name files by their paths as text.
    let flagged: Vec<String> = progress
        .pending
        .iter()
        .filter_map(|entry| entry.path.to_str())
        .filter(|path| progress.flagged.has(path))
        .map(str::to_string)
        .collect();
    // A file found by what is in it has its row already: found by its name too, it is no longer "inside only".
    if !run.inside.only.is_empty() {
        let mut only = (*run.inside.only).clone();
        progress
            .pending
            .retain(|entry| !entry.path.to_str().is_some_and(|path| only.remove(path)));
        if only.len() != run.inside.only.len() {
            run.inside.only = Arc::new(only);
        }
    }
    let mut all = Vec::with_capacity(run.entries.len() + progress.pending.len());
    all.extend(run.entries.iter().cloned());
    all.append(&mut progress.pending);
    run.entries = all.into();
    flagged
}

/// The older search's results, kept on screen until this one's first came, go: all but the files this search has
/// found by their contents meanwhile. Returns whether the run still had them.
fn drop_kept(run: &mut FindRun) -> bool {
    if !std::mem::replace(&mut run.kept, false) {
        return false;
    }
    if run.inside.only.is_empty() {
        run.entries = no_entries();
        return true;
    }
    let only = run.inside.only.clone();
    let ours: Vec<FileEntry> = run
        .entries
        .iter()
        .filter(|e| e.path.to_str().is_some_and(|path| only.contains(path)))
        .cloned()
        .collect();
    run.entries = ours.into();
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::paths::THIS_PC;

    /// [`super::find_scope`] from the folder `path`, as text.
    fn find_scope(query: &str, path: &str) -> String {
        super::find_scope(query, &Location::parse(path), false)
            .text()
            .into_owned()
    }

    /// Bug: `x:\s*\d+` was searched for on a drive X:.
    #[test]
    fn an_expression_that_starts_like_a_drives_path_is_searched_for_here() {
        let scope = |query, regex| super::find_scope(query, &Location::parse("C:\\Users"), regex);
        for query in [r"x:\s*\d+", r"T:\d\d", r"x:\w", r"y:\b"] {
            assert_eq!(scope(query, true), Location::parse("C:\\Users"), "{query}");
        }
        for query in [r"D:\work \d+", r"D:\docs\*.txt", r"D:\", r"path:D:\d"] {
            assert_eq!(scope(query, true), Location::parse("D:\\"), "{query}");
        }
        assert_eq!(scope(r"D:\d", false), Location::parse("D:\\"));
    }

    #[test]
    fn a_search_looks_where_the_tab_is_unless_a_drive_path_typed_names_another_place() {
        assert_eq!(find_scope("report", "C:\\Users"), "C:\\Users");
        assert_eq!(find_scope("report", THIS_PC), THIS_PC);
        assert_eq!(
            find_scope("D:\\photos", THIS_PC),
            THIS_PC,
            "This PC already searches every drive"
        );
        // Inside the folder: stays.
        assert_eq!(find_scope("c:\\users\\me\\docs", "C:\\Users"), "C:\\Users");
        assert_eq!(find_scope("path:C:/Users/me", "C:\\Users\\"), "C:\\Users\\");
        // Outside it: the typed path's drive.
        assert_eq!(find_scope("D:\\photos", "C:\\Users"), "D:\\");
        assert_eq!(find_scope("holiday path:d:/pics", "C:\\Users"), "D:\\");
        assert_eq!(find_scope("\\\\?\\e:\\x", "C:\\Users"), "E:\\");
        // Not a drive path: a relative one, a quoted space, a scheme-like word.
        assert_eq!(find_scope("src\\lib", "C:\\Users"), "C:\\Users");
        assert_eq!(find_scope("http://x", "C:\\Users"), "C:\\Users");
        assert_eq!(
            find_scope("ا:\\x", "C:\\Users"),
            "C:\\Users",
            "only a Latin letter is a drive"
        );
    }

    #[test]
    fn a_folder_whose_name_only_starts_like_the_tabs_folder_is_outside_it() {
        assert_eq!(find_scope("D:\\Workshop\\*.txt", "D:\\Work"), "D:\\");
        assert_eq!(find_scope("d:/work2/x", "D:\\Work"), "D:\\");
        // The folder itself and what is below it stay.
        assert_eq!(find_scope("d:\\work", "D:\\Work"), "D:\\Work");
        assert_eq!(find_scope("d:\\work\\", "D:\\Work"), "D:\\Work");
        assert_eq!(find_scope("D:\\Work\\notes\\*.md", "D:\\Work"), "D:\\Work");
        // A drive's top holds every path on its drive.
        assert_eq!(find_scope("d:\\workshop", "D:\\"), "D:\\");
    }

    #[test]
    fn a_path_prefix_only_comes_off_when_it_is_there_in_any_case() {
        assert_eq!(bare_term("PATH:d:\\x"), "d:\\x");
        assert_eq!(bare_term("pathology"), "pathology");
        assert_eq!(bare_term("\\\\?\\c:\\x"), "c:\\x");
        assert_eq!(bare_term("ملف"), "ملف", "short or non-ASCII words don't panic");
        assert_eq!(bare_term("pat"), "pat");
    }
}
