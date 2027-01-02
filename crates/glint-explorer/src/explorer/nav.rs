//! Navigation: opening folders, re-reading, prefetching and the drives. Back and Forward are `history.rs`'s: a
//! navigation hands it the place the tab leaves, and lands a place it brings back ([`NavOptions::restore`]). A big
//! archive read whole says how far along it is, with Stop.
//!
//! Every tab counts its navigations. A listing that comes back for an older number than
//! the tab's newest was superseded (the person clicked elsewhere meanwhile, or the tab closed) and is
//! dropped: it changes nothing, and its `Task` resolves `false`.

use super::find_types::Wider;
use super::model::Explorer;
use super::rename::renames_what_is_gone;
use super::tab::{PathSet, Step, way_between};
use super::types::{
    Engine, ExplorerEvent, FindRun, ListError, ListKind, Listed, LoadState, Loaded, NavOptions, NoAccess, Notice, TabId,
};
use glint_core::remote::smb::Trouble;
use glint_model::entries::is_hidden;
use glint_model::format::now_ms;
use glint_model::location::Location;
use glint_model::paths::Keeper;
use glint_model::since::changed_since;
use gpui_kit::{Context, Task};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod archive_reading;
mod prefetch;
mod reload;
mod selection;
mod walk;

#[cfg(test)]
use archive_reading::{ArchiveProbe, ArchiveRead, ReadingStops};
pub(in crate::explorer) use prefetch::PrefetchEntry;
use prefetch::read_folder;
pub use selection::same_item;
pub(in crate::explorer) use selection::{match_selection, match_text};
pub(in crate::explorer) use walk::{Walk, Walking, navigate_in};

/// A folder that takes this long to list may be an archive being read whole: the notice looks then.
const READING_FIRST: Duration = Duration::from_millis(400);
/// And asks again this often while the folder is still being listed.
const READING_EVERY: Duration = Duration::from_millis(250);

/// A prefetched listing is good for this long (and only while the folder's own date is unchanged).
const PREFETCH_FRESH: Duration = Duration::from_millis(2000);
/// The most folders read ahead at once: they're for the next click.
const PREFETCH_MOST: usize = 8;
/// The most entries the folders read ahead hold between them once nothing needs them
/// ([`Explorer::shed_prefetched`]). A folder of 100,000 files read ahead takes 26 MB, and without this it was held
/// until eight other folders had been read ahead.
pub(super) const PREFETCH_ENTRIES: usize = 10_000;
/// The pointer rests on a folder this long before it's read ahead: its row says what is in it once it has been read, so
/// this is most of what is waited for. Long enough that a pointer crossing the list reads nothing on its way.
const HOVER_FOR: Duration = Duration::from_millis(60);
/// A folder that takes this long to open says it is loading. One read in a few milliseconds is on screen before
/// a frame could have said so, and drawing that frame would only have kept its rows waiting for the next one.
const LOADING_SAID_AFTER: Duration = Duration::from_millis(40);
/// A folder re-read in less than this, while it changes, is read again as soon as the watcher says (every
/// 200 ms at most); one that takes longer waits ten times as long as its read took, up to `REREAD_PAUSE_MAX`.
/// A folder of 100,000 files that takes 47 ms to read (2026-11-11) is read about twice a second, not five times.
pub(super) const REREAD_SLOW: Duration = Duration::from_millis(20);
const REREAD_PAUSE_MAX: Duration = Duration::from_secs(2);

/// How a navigation ended ([`Explorer::navigate_task`] says only whether the folder opened).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Landed {
    /// The folder opened.
    Opened,
    /// It couldn't be listed: the message says why.
    Failed(ListKind, String),
    /// A newer navigation in the tab won, or the tab was closed meanwhile.
    Superseded,
}

/// A folder on its way into a tab ([`Explorer::opening`]).
#[derive(Clone, Copy, Debug)]
pub struct Opening {
    tab: TabId,
    /// The number of the navigation ([`NavState::seq`](super::tab::NavState::seq)).
    seq: u64,
}

/// What happens next to a failed navigation, decided by its kind and message (see `navigate`).
pub(super) fn failure_notice(
    kind: ListKind,
    message: &str,
    target: &Location,
    tab: TabId,
    select: Option<&Vec<PathBuf>>,
) -> Option<Notice> {
    if kind == ListKind::Cancelled {
        // Stopped reading an archive: nothing to report.
        return None;
    }
    // One whose list of files is encrypted asks for its password.
    if kind == ListKind::Password {
        return Some(Notice::ArchivePassword {
            path: target.clone(),
            tab,
            select: select.cloned(),
            message: message.to_string(),
        });
    }
    // A disk image or installer before 7-Zip is installed: install it, then open it.
    if kind == ListKind::NoSevenZip {
        return Some(Notice::NeedsSevenZip {
            path: target.clone(),
            tab,
            select: select.cloned(),
        });
    }
    Some(Notice::CannotOpen {
        path: target.text().into_owned(),
        message: message.to_string(),
    })
}

/// What a refresh (F5) does.
pub enum Refresh {
    /// The folder is being read again.
    Folder(Task<()>),
    /// The tab shows a search: it is run again with this query and scope ([`Explorer::rerun_find`]).
    Search {
        /// The words of the search.
        query: String,
        /// The folder it covers, or This PC for every drive.
        scope: Location,
    },
}

/// The navigation whose listing has come back.
#[derive(Clone, Copy)]
struct Navigation<'a> {
    id: TabId,
    /// The tab's navigation number when it began ([`NavState::seq`](super::tab::NavState::seq)).
    seq: u64,
    started: Instant,
    target: &'a Location,
    options: &'a NavOptions,
}

/// What a navigation works out before the tab shows it.
struct Arrival {
    location: Location,
    same: bool,
    listing: Option<Listed>,
    load: LoadState,
    selection: super::tab::Selection,
    selected: Vec<PathBuf>,
    restored_run: Option<FindRun>,
    rerun: Option<(String, Wider)>,
    awaited: Option<Awaited>,
    /// A search of the folder left was ended, and whether it was still running.
    dropped_find: Option<bool>,
    left: Option<super::history::Visit>,
    visible: bool,
}

/// What the tab selects on arrival, as paths and as the selection (anchor and focus included): what was asked for, or
/// what it had selected, or where it came from, as far as the new listing has it; a place brought back has its own.
/// Beside it, the paths it looked for and found, as the listing spells them: none when it keeps its own selection.
fn arrival_selection(
    state: &super::tab::Tab,
    options: &NavOptions,
    same: bool,
    location: &Location,
    listing: Option<&Listed>,
    restored_run: Option<&FindRun>,
) -> (Vec<PathBuf>, super::tab::Selection) {
    let entries = listing.map_or(&[][..], |listing| &listing.entries[..]);
    if let Some(visit) = options.restore.as_deref().filter(|v| !v.selection.is_empty()) {
        let shown = restored_run.map_or(entries, |run| &run.entries[..]);
        return (Vec::new(), super::history::restored_selection(&visit.selection, shown));
    }
    let (selected, stays) = match wanted_selection(state, options.select.as_ref(), same, location) {
        Wanted::Kept => (Vec::new(), true),
        Wanted::Paths(wanted) => {
            let went_on = same && options.since.is_some_and(|began| state.went_on(began));
            (match_selection(entries, &wanted), went_on)
        }
    };
    // The results of a search stay on screen, and what is selected is among them.
    if stays && same && options.restore.is_none() && state.find.is_some() {
        return (Vec::new(), state.selection.clone());
    }
    let paths = if stays {
        PathSet::listed_in(&state.selection.paths, entries)
    } else {
        Arc::new(selected.iter().map(PathBuf::as_path).collect())
    };
    // The keyboard can be on an item that isn't selected.
    let listed = |path: &Path| entries.iter().any(|entry| entry.path.as_os_str() == path.as_os_str());
    let focus = state
        .selection
        .focus()
        .filter(|old| same && (paths.contains(old) || stays && listed(old)))
        .or_else(|| paths.last())
        .map(Path::to_path_buf);
    let selection = super::tab::Selection {
        anchor: focus.clone(),
        focus,
        paths,
    };
    (selected, selection)
}

/// How the tab's load stands on arrival: refused, or read from `listing` (or This PC, which has none).
fn arrival_load(no_access: Option<NoAccess>, listing: Option<&Listed>) -> LoadState {
    match (no_access, listing) {
        (Some(no_access), _) => LoadState::NoAccess(no_access),
        (None, Some(listing)) => LoadState::Ready(Loaded {
            read_ms: listing.elapsed,
            engine: listing.engine(),
        }),
        (None, None) => LoadState::Ready(Loaded {
            read_ms: 0.0,
            engine: Engine::Page,
        }),
    }
}

/// What a tab with nothing to show waits for, to be read again once it is there.
#[derive(Clone, Copy)]
enum Awaited {
    /// A server that doesn't answer.
    Server,
    /// What is on a phone, which shows nothing of it as long as it is locked.
    Device,
}

impl Awaited {
    /// What `location` waits for, read as `listing` or kept closed as `no_access` says.
    fn by(location: &Location, listing: Option<&Listed>, no_access: Option<NoAccess>) -> Option<Self> {
        if let Some(Trouble::Asleep { .. }) = no_access.and_then(|closed| closed.share) {
            return Some(Self::Server);
        }
        let is_bare = listing.is_some_and(|listed| listed.entries.is_empty());
        (is_bare && matches!(location.keeper(), Some(Keeper::Device(_)))).then_some(Self::Device)
    }
}

/// Listed from the index or not at all, the folder is one Windows keeps closed; a refresh keeps what Get access
/// found out.
fn closed_off(denied: Option<&ListError>, listing: Option<&Listed>) -> Option<NoAccess> {
    match (denied, listing) {
        (Some(d), _) => Some(NoAccess {
            remote: d.remote,
            share: match d.kind {
                ListKind::Share(trouble) => Some(trouble),
                _ => None,
            },
            ..Default::default()
        }),
        (None, Some(l)) if l.from_index => Some(NoAccess::default()),
        _ => None,
    }
}

/// What a tab wants selected once a folder is open.
enum Wanted {
    /// What it has selected: the folder read again, or a new tab opened with it.
    Kept,
    /// These paths: what was asked for, or the folder it came out of.
    Paths(Vec<PathBuf>),
}

/// What to select once the folder at `location` is open: what was asked for; on a refresh the selection kept; a new
/// tab selects what it was opened with; going up selects the folder we came out of, the last one after several steps.
fn wanted_selection(state: &super::tab::Tab, select: Option<&Vec<PathBuf>>, same: bool, location: &Location) -> Wanted {
    if let Some(select) = select {
        Wanted::Paths(select.clone())
    } else if same || (!state.ready && !state.selection.is_empty()) {
        Wanted::Kept
    } else {
        let left = match &state.nav.step {
            Some(Step::Up { from }) => from,
            _ => &state.location,
        };
        if !left.is_this_pc() && left.parent().same(location) {
            // The folder left is an item of its parent's listing, named by its path.
            Wanted::Paths(vec![left.to_path_buf()])
        } else {
            Wanted::Paths(Vec::new())
        }
    }
}

impl Explorer {
    /// Opens a folder (or a page, such as This PC) in a tab; the task resolves `false` if it couldn't, or a newer navigation
    /// won (`navigate`).
    ///
    /// The listing is read on core's runtime and decoded off the UI thread; the tab shows its old folder with
    /// [`Tab::loading`](super::Tab::loading) set until the new one is in. A path that is an archive, a remote
    /// folder, the Recycle Bin, Recent or the Gallery lists like any other. A folder Windows keeps this
    /// account out of opens all the same: its tab says why ([`LoadState::NoAccess`]).
    ///
    /// Failures are not shown here: unless `silent`, a [`Notice`] event says what to tell the person.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub fn navigate_task(&mut self, target: Location, options: NavOptions, cx: &mut Context<Self>) -> Task<bool> {
        let landing = self.navigate_landing(target, options, cx);
        cx.spawn(async move |_, _| landing.await == Landed::Opened)
    }

    /// [`Explorer::navigate_task`], saying how the navigation ended: opened, failed (and why), or overtaken.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub(super) fn navigate_landing(
        &mut self,
        target: Location,
        options: NavOptions,
        cx: &mut Context<Self>,
    ) -> Task<Landed> {
        let id = options.tab.unwrap_or_else(|| self.active_tab_id());
        // A tab that shows nothing yet has no files that the page could be beside.
        let shows_files = self.tabs.get(&id).is_some_and(|tab| tab.ready);
        if shows_files && self.shows_beside(&target, cx) {
            return Task::ready(Landed::Superseded);
        }
        let Some(tab) = self.tabs.get_mut(&id) else {
            return Task::ready(Landed::Superseded);
        };
        let seq = tab.nav.overtake();
        tab.nav.selecting = options.quiet && options.select.is_some();
        let started = Instant::now();
        if !options.quiet {
            tab.nav.goes_to = Some(target.clone());
            tab.loading = true;
            if !tab.ready {
                tab.load = LoadState::Loading;
            }
            // Said after a moment, if the folder is still being read then (see `LOADING_SAID_AFTER`).
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(LOADING_SAID_AFTER).await;
                this.update(cx, |this, cx| {
                    if this.tabs.get(&id).is_some_and(|tab| tab.nav.seq == seq && tab.loading) {
                        cx.emit(ExplorerEvent::TabChanged(id));
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
        let claim = (!target.is_page()).then(|| self.claim_prefetch(&target)).flatten();
        let source = self.source.clone();
        // Listing a big .tar.gz reads it whole: while it does, a notice says how far along that is, with Stop.
        // glint-core finds the read by the folder's text, and the notice names it so.
        let watch = (!target.is_page()).then(|| Self::watch_archive_reading(&target.text(), cx));
        cx.spawn(async move |this, cx| {
            let outcome = if target.is_page() {
                None
            } else {
                Some(read_folder(&*source, &target, claim).await)
            };
            if let Some(watch) = watch {
                watch.finish(cx);
            }
            crate::perf::note("nav read", crate::perf::ms(started));
            crate::perf::say(|| {
                let (items, core) = match &outcome {
                    Some(Ok(listing)) => (listing.entries.len(), listing.elapsed),
                    _ => (0, 0.0),
                };
                format!(
                    "nav read at={:.2} core={core:.2} items={items} path={}",
                    crate::perf::ms(started),
                    target.text()
                )
            });
            let landed = this
                .update(cx, |this, cx| {
                    let applying = Instant::now();
                    let nav = Navigation {
                        id,
                        seq,
                        started,
                        target: &target,
                        options: &options,
                    };
                    let landed = this.finish_navigation(&nav, outcome, cx);
                    // The keyboard is on another item now: what was read ahead for the one before may go.
                    this.shed_prefetched(cx);
                    crate::perf::note("nav applied", crate::perf::ms(started));
                    crate::perf::say(|| {
                        format!(
                            "nav applied at={:.2} took={:.2}",
                            crate::perf::ms(started),
                            crate::perf::ms(applying)
                        )
                    });
                    landed
                })
                .unwrap_or(Landed::Superseded);
            // Everyone who follows the explorer has heard by now.
            crate::perf::note("nav told", crate::perf::ms(started));
            crate::perf::say(|| format!("nav told at={:.2}", crate::perf::ms(started)));
            landed
        })
    }

    /// Opens tab `id`, which has shown nothing yet, with what tab `like` has of the same folder: that listing
    /// is its first, so the tab shows the folder in its first frame, with no read to wait for. The folder is
    /// read again as the tab comes on screen, as any tab's is. Nothing when `like` has none of that folder.
    pub(super) fn open_like(&mut self, id: TabId, like: TabId, cx: &mut Context<Self>) {
        let Some(target) = self
            .tabs
            .get(&id)
            .filter(|tab| !tab.ready)
            .map(|tab| tab.location.clone())
        else {
            return;
        };
        let listing = self
            .tabs
            .get(&like)
            .filter(|tab| tab.ready)
            .and_then(|tab| tab.listing.clone())
            .filter(|listing| super::history::same_location(&listing.path, &target));
        let (Some(listing), Some(tab)) = (listing, self.tabs.get_mut(&id)) else {
            return;
        };
        let options = NavOptions {
            silent: true,
            ..NavOptions::in_tab(id)
        };
        let nav = Navigation {
            id,
            seq: tab.nav.overtake(),
            started: Instant::now(),
            target: &target,
            options: &options,
        };
        self.finish_navigation(&nav, Some(Ok(listing)), cx);
    }

    /// [`Explorer::navigate_task`], detached: opens the folder and doesn't wait.
    pub fn navigate(&mut self, target: Location, options: NavOptions, cx: &mut Context<Self>) {
        self.navigate_task(target, options, cx).detach();
    }

    /// The folder that is on its way into tab `id`, to stop it with [`Explorer::stop_opening`].
    #[must_use]
    pub fn opening(&self, id: TabId) -> Option<Opening> {
        let tab = self.tabs.get(&id).filter(|tab| tab.loading)?;
        Some(Opening {
            tab: id,
            seq: tab.nav.seq,
        })
    }

    /// The tab stays in the folder it shows: the one on its way doesn't open. False when that is there already, couldn't
    /// be read, or the tab has gone elsewhere since.
    pub fn stop_opening(&mut self, opening: Opening, cx: &mut Context<Self>) -> bool {
        let Opening { tab: id, seq } = opening;
        if self.tabs.get(&id).is_none_or(|t| t.nav.seq != seq || !t.loading) {
            return false;
        }
        self.update_tab(id, |t| {
            t.nav.overtake();
            t.loading = false;
        });
        self.tab_changed(id, cx);
        // What changed there meanwhile is read now.
        self.reload_if_waiting(id, true, cx);
        true
    }

    /// The listing is in (or failed): applies it to the tab, if this is still the newest navigation.
    fn finish_navigation(
        &mut self,
        nav: &Navigation<'_>,
        outcome: Option<Result<Listed, ListError>>,
        cx: &mut Context<Self>,
    ) -> Landed {
        let Navigation {
            id,
            seq,
            started,
            target,
            options,
        } = *nav;
        let (listing, denied) = match outcome {
            None => (None, None),
            Some(Ok(listing)) => (Some(listing), None),
            // A folder Windows keeps this account out of opens all the same, and so does a share Windows won't open
            // for a reason the folder view can help with.
            Some(Err(failure)) if matches!(failure.kind, ListKind::Denied | ListKind::Share(_)) => {
                (None, Some(failure))
            }
            Some(Err(failure)) => return self.navigation_failed(id, seq, target, options, failure, cx),
        };
        let Some(arrival) = self.plan_arrival(nav, listing, denied.as_ref(), cx) else {
            return Landed::Superseded;
        };
        self.apply_arrival(id, started, options, arrival, cx);
        Landed::Opened
    }

    /// The folder couldn't be read: the tab stays where it was, unless a newer navigation took it over.
    fn navigation_failed(
        &mut self,
        id: TabId,
        seq: u64,
        target: &Location,
        options: &NavOptions,
        failure: ListError,
        cx: &mut Context<Self>,
    ) -> Landed {
        if self.tabs.get(&id).is_none_or(|t| t.nav.seq != seq) {
            return Landed::Superseded;
        }
        self.update_tab(id, |t| {
            t.loading = false;
            t.nav.step = None;
            t.nav.selecting = false;
            let is_gone = failure.kind == ListKind::Gone;
            if is_gone && t.way_down().iter().any(|below| below.location.same(target)) {
                t.below = None;
            }
            if !t.ready {
                // A stopped read is no failure, so a tab with no folder yet goes back to having none.
                t.load = match failure.kind {
                    ListKind::Cancelled => LoadState::Idle,
                    _ => LoadState::Failed(failure.message.clone()),
                };
            }
        });
        if !options.silent
            && let Some(notice) = failure_notice(failure.kind, &failure.message, target, id, options.select.as_ref())
        {
            cx.emit(ExplorerEvent::Notice(notice));
            if failure.kind == ListKind::Gone {
                self.say_where_it_went(id, target, cx);
            }
        }
        self.tab_changed(id, cx);
        // The tab stays where it was: what changed there meanwhile is read now.
        self.reload_if_waiting(id, true, cx);
        Landed::Failed(failure.kind, failure.message)
    }

    /// Works out what the tab shows once `listing` (or the refusal `denied`) is in, and lets go of the folder it
    /// leaves. Nothing if a newer navigation in this tab won, or the tab was closed meanwhile.
    fn plan_arrival(
        &mut self,
        nav: &Navigation<'_>,
        listing: Option<Listed>,
        denied: Option<&ListError>,
        cx: &mut Context<Self>,
    ) -> Option<Arrival> {
        let Navigation {
            id,
            seq,
            target,
            options,
            ..
        } = *nav;
        let Some(state) = self.tabs.get(&id).filter(|t| t.nav.seq == seq) else {
            // Nobody will show it: a big one's entries are freed away from this thread.
            super::model::let_go(listing.map(|l| l.entries), cx);
            return None;
        };
        // A place brought back from Back or Forward, as it was left.
        let restore = options.restore.as_deref();

        // The source names the folder it listed, which may not be the one asked for (a link it followed). A refusal
        // names the folder asked for as text, made absolute, so when that text is the target's own, the target is
        // kept with every unit.
        let location = listing
            .as_ref()
            .map(|l| l.path.clone())
            .or_else(|| {
                denied.map(|d| {
                    if target.text() == d.path {
                        target.clone()
                    } else {
                        Location::parse(&d.path)
                    }
                })
            })
            // A page, which nothing was read for.
            .unwrap_or_else(|| target.clone());
        let same = state.ready && super::history::same_location(&location, &state.location);
        let closed = closed_off(denied, listing.as_ref());
        // A frozen tab keeps its order through a re-read of the folder; going to another folder ends the freeze.
        let listing = if self.freezes.is_empty() {
            listing
        } else if same {
            let held = listing.map(|fresh| self.freezes.hold(id, state.entries(), fresh));
            self.freezes.refresh_dim(&self.ops.cut);
            held
        } else {
            self.freezes.release(id, &self.ops.cut);
            listing
        };
        // A share's trouble is as it's said now (asleep a moment ago, refusing a password now).
        let no_access = closed.map(|closed| match state.no_access() {
            Some(known) if same && closed.share.is_none() && known.share.is_none() => *known,
            _ => closed,
        });
        let awaited = Awaited::by(&location, listing.as_ref(), no_access);
        // A place brought back shows its search's results, if they were kept (else the search runs again once it is
        // back), and what was selected there, as far as it is still there.
        let (restored_run, rerun) = restore.map(Self::restored_run).unwrap_or_default();
        let (selected, selection) =
            arrival_selection(state, options, same, &location, listing.as_ref(), restored_run.as_ref());
        // Going to another folder ends the search shown; so does a place brought back, which shows its own.
        let leaving_find = !same || restore.is_some();
        let was_running = leaving_find && state.find.as_ref().is_some_and(|f| f.running);
        let dropped_find = (leaving_find && state.find.is_some()).then_some(was_running);
        let was_ready = state.ready;

        let load = arrival_load(no_access, listing.as_ref());
        let keep_history = !options.no_history && was_ready && !same;
        // The place the tab leaves, as it is now: Back brings it back.
        let left = (was_ready && (keep_history || restore.is_some())).then(|| state.visit());
        // The folder left: a big one's entries are freed away from this thread.
        super::model::let_go(state.shared_entries(), cx);
        Some(Arrival {
            location,
            same,
            listing,
            load,
            selection,
            selected,
            restored_run,
            rerun,
            awaited,
            dropped_find,
            left,
            // Timed from the click to the list on screen; a tab out of sight is timed when it's shown.
            visible: self.visible_tabs().contains(&id),
        })
    }

    /// Puts the planned arrival on the tab and tells everyone who follows the explorer.
    fn apply_arrival(
        &mut self,
        id: TabId,
        started: Instant,
        options: &NavOptions,
        arrival: Arrival,
        cx: &mut Context<Self>,
    ) {
        let Arrival {
            location,
            same,
            listing,
            load,
            selection,
            selected,
            restored_run,
            rerun,
            awaited,
            dropped_find,
            left,
            visible,
        } = arrival;
        let check_restored = restored_run.is_some() && rerun.is_none();
        let restore = options.restore.as_deref();
        let before = self
            .tabs
            .get(&id)
            .filter(|tab| tab.ready)
            .map(|tab| tab.location.clone());
        self.update_tab(id, |tab| {
            if std::mem::take(&mut tab.nav.gone) {
                tab.below = None;
            } else if !same && tab.ready {
                tab.keep_way_down(&location);
            }
            tab.ready = true;
            tab.location = location.clone();
            tab.listing = listing;
            tab.load = load;
            tab.end_way_if_gone();
            tab.loading = false;
            tab.nav.step = None;
            tab.nav.selecting = false;
            // What was selected here gives way to a folder just made, or to what was pasted. After a deletion it is gone,
            // and back only with Undo: then it doesn't take the place of a selection lost before.
            if same
                && options.select.is_some()
                && (tab.lost.is_none() || PathSet::listed_in(&tab.selection.paths, tab.entries()).len() > 1)
            {
                tab.keep_if_lost(&selection);
            }
            tab.selection = selection;
            if !same {
                tab.filter.clear();
                tab.find = None;
            }
            if !same || renames_what_is_gone(tab) {
                tab.renaming = None;
            }
            match (restore, left) {
                (Some(visit), left) => {
                    tab.filter = visit.filter.clone();
                    tab.find = restored_run;
                    tab.results_group = visit.search.as_ref().and_then(|search| search.group);
                    if visit.scroll.is_some() {
                        tab.scroll = visit.scroll.clone();
                    }
                    if let Some(left) = left {
                        tab.arrive(left, visit.id);
                    }
                }
                (None, Some(left)) => tab.leave_for_new(left),
                (None, None) => {}
            }
            tab.nav.started = visible.then_some(started);
        });
        if let Some(was_running) = dropped_find {
            // Going to another folder ends the search.
            self.stop_find_job(id, was_running);
            cx.emit(ExplorerEvent::FindDropped { tab: id, was_running });
        }
        match awaited {
            Some(Awaited::Server) => Self::watch_server(id, location.clone(), cx),
            Some(Awaited::Device) => Self::watch_device(id, location.clone(), cx),
            None => {}
        }
        let to_see = selected.clone();
        if options.select.is_some() && !selected.is_empty() {
            self.flash_paths(selected, cx);
        }
        if !same {
            let last = self.remember_arrival(id, &location, before.as_ref(), cx);
            self.tell_changed(id, last, cx);
            self.stop_unwanted_sizes(None);
        }
        // The kind of folder decides its default columns. Whether it is a list or a grid is asked only as the place
        // opens: a re-read leaves the view on screen alone.
        let kind = self.kind_of(id);
        self.update_tab(id, |t| t.kind = kind);
        self.resolve_view(id, cx);
        if !same || restore.is_some() {
            self.show_as_kept(id, restore, cx);
        }
        self.rebuild_rows(id, cx);
        self.unfold_to(id, to_see, cx);
        cx.emit(ExplorerEvent::ListingChanged { tab: id, same });
        cx.emit(ExplorerEvent::SelectionChanged(id));
        self.tab_changed(id, cx);
        // In an archive every folder's size comes with the listing; with the index, every folder shows its
        // subfolders' sizes as it opens (and after each refresh).
        self.sizes_for_listing(id, same, cx);
        // A read of this same folder that waited for the navigation is done now (the listing may be from before
        // the change); one of the folder left behind is forgotten.
        self.reload_if_waiting(id, same, cx);
        if restore.is_some() {
            self.after_restore(id, rerun, check_restored, cx);
        }
    }

    /// A new folder is shown in `id`, which leaves the one `before`: remembered as the last folder and a visit, and the
    /// watches follow it. Returns when it was last open, in Unix milliseconds.
    fn remember_arrival(
        &mut self,
        id: TabId,
        location: &Location,
        before: Option<&Location>,
        cx: &mut Context<Self>,
    ) -> Option<i64> {
        // The last folder and the visit are told together: each MemoryChanged copies the explorer's part of the
        // saved state into the app's and wakes everything that shows it.
        let mut remembered = if id == self.active_tab_id() {
            self.editing_address = false;
            self.memory.set_last_folder(location)
        } else {
            false
        };
        self.sync_watches();
        let (now, last) = (now_ms(), self.memory.last_open(location));
        if let Some(before) = before.filter(|before| before.is_folder_path()) {
            self.memory.end_visit(before, now);
            remembered = true;
        }
        if location.is_folder_path() {
            self.memory.record_visit(location, now);
            remembered = true;
        }
        if remembered {
            cx.emit(ExplorerEvent::MemoryChanged);
        }
        if location.is_this_pc() {
            self.refresh_drives(cx).detach();
        }
        last
    }

    /// Keeps which of the files that `id` shows changed since its folder was `last` open. A folder on disk only: what goes
    /// into an archive keeps the date it had, so the dates don't tell what is new there.
    fn tell_changed(&mut self, id: TabId, last: Option<i64>, cx: &Context<Self>) {
        let hidden = crate::state::settings(cx).show_hidden;
        self.update_tab(id, |tab| {
            let last = last.filter(|_| matches!(tab.location, Location::Disk(_)));
            let shown = tab.entries().iter().filter(|entry| hidden || !is_hidden(entry));
            tab.changed = last.and_then(|last| changed_since(shown, last, now_ms()));
        });
    }

    /// A navigation has landed: the read that waited for it ([`Explorer::reload`]) is done now if the tab still
    /// shows the folder it was for (`still`), and forgotten otherwise.
    fn reload_if_waiting(&mut self, id: TabId, still: bool, cx: &mut Context<Self>) {
        let waiting = self
            .tabs
            .get_mut(&id)
            .is_some_and(|tab| std::mem::take(&mut tab.nav.reload_waiting));
        if waiting && still {
            self.reload(Some(id), cx).detach();
        }
    }

    /// Records the active tab's location in the memory as the last one the app was in.
    pub(super) fn remember_current_folder(&mut self, cx: &mut Context<Self>) {
        let current = self.current_location().clone();
        if self.memory.set_last_folder(&current) {
            cx.emit(ExplorerEvent::MemoryChanged);
        }
    }

    /// Up (Alt+Up, Ctrl+Backspace; Backspace with nothing to go back to): the parent folder. `false` on This PC. From
    /// a search's results, up is the folder they were found in: the search is left for it, as Escape leaves it.
    ///
    /// Up again before the parent has opened (a held key, a slow share) goes on from the parent, so every press is one
    /// folder up however long the folders on the way take to list. After Down it is the folder that Down is opening.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub fn go_up(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get(&id) else {
            return Task::ready(false);
        };
        if tab.find.is_some() {
            self.clear_find(cx);
            return Task::ready(true);
        }
        let from = tab.heading_for();
        if from.is_this_pc() {
            return Task::ready(false);
        }
        let opened = self.navigate_task(from.parent(), NavOptions::in_tab(id), cx);
        self.update_tab(id, |t| t.nav.step = Some(Step::Up { from }));
        opened
    }

    /// Down (Alt+Down): one folder back down toward the one the tab came out of ([`Tab::way_down`](super::Tab::way_down)).
    /// `false` when it came out of none. Again before that has opened, or Up's folder has, goes on from there, as Up does.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub fn go_down(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        let id = self.active_tab_id();
        let next = self.tabs.get(&id).and_then(|tab| {
            let deepest = tab.below.as_ref().unwrap_or(&tab.location);
            way_between(&tab.heading_for(), deepest).into_iter().next()
        });
        let Some(to) = next.map(|next| next.location) else {
            return Task::ready(false);
        };
        let opened = self.navigate_task(to.clone(), NavOptions::in_tab(id), cx);
        self.update_tab(id, |t| t.nav.step = Some(Step::Down { to }));
        opened
    }
}

#[cfg(test)]
mod tests;

/// The notice for an archive read whole: shown after a moment, kept up to date, stoppable, and gone when the
/// folder is.
#[cfg(test)]
mod reading_tests;
