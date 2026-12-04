//! Navigation: opening folders, re-reading, prefetching and the drives. Back and Forward are `history.rs`'s: a
//! navigation hands it the place the tab leaves, and lands a place it brings back ([`NavOptions::restore`]). A big
//! archive read whole says how far along it is, with Stop.
//!
//! **Stale results.** Every tab counts its navigations. A listing that comes back for an older number than
//! the tab's newest was superseded (the person clicked elsewhere meanwhile, or the tab closed) and is
//! dropped: it changes nothing, and its `Task` resolves `false`.

use super::model::Explorer;
use super::tab::Rereading;
use super::types::{
    Engine, ExplorerEvent, FindRun, ListError, ListKind, Listed, LoadState, Loaded, NavOptions, NoAccess, Notice, TabId,
};
use crate::startup::ReadingNote;
use glint_model::columns::FolderKind;
use glint_model::paths::{THIS_PC, in_archive_path, is_folder_path, parent_path, same_path};
use gpui_kit::{App, AppContext as _, AsyncApp, Context, Global, Task, WeakEntity};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A folder that takes this long to list may be an archive being read whole: the notice looks then.
const READING_FIRST: Duration = Duration::from_millis(400);
/// And asks again this often while the folder is still being listed.
const READING_EVERY: Duration = Duration::from_millis(250);

/// A prefetched listing is good for this long (and only while the folder's own date is unchanged).
const PREFETCH_FRESH: Duration = Duration::from_millis(2000);
/// The most folders read ahead at once: they're for the next click.
const PREFETCH_MOST: usize = 8;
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

// ---- A big archive read whole -----------------------------------------------------------------------------

/// How far the first read of an archive has come: the archive's path, and compressed bytes read of its size
/// (`ReadProgress`).
#[derive(Clone, Debug, PartialEq, Eq)]
struct ArchiveRead {
    archive: String,
    done: u64,
    total: u64,
}

/// What the archive-reading notice asks glint-core: how far the read has come, and to stop it. The app uses
/// [`ArchiveProbe::core`]; a test puts its own in a global.
#[derive(Clone)]
struct ArchiveProbe {
    progress: ReadProgress,
    cancel: Arc<dyn Fn(&str) + Send + Sync>,
}

/// Asks how far the read of the archive a path is in has come, if one is under way.
type ReadProgress = Arc<dyn Fn(&str) -> Option<ArchiveRead> + Send + Sync>;

impl Global for ArchiveProbe {}

impl ArchiveProbe {
    /// glint-core's own (`archive_progress`, `cancel_archive_read`): quick looks at what its reads keep.
    fn core() -> Self {
        ArchiveProbe {
            progress: Arc::new(|path| {
                let found = glint_core::archive::archive_progress(path)?;
                Some(ArchiveRead {
                    archive: found.path,
                    done: found.done,
                    total: found.total,
                })
            }),
            cancel: Arc::new(glint_core::archive::cancel_archive_read),
        }
    }
}

fn archive_probe(cx: &App) -> ArchiveProbe {
    cx.try_global::<ArchiveProbe>()
        .cloned()
        .unwrap_or_else(ArchiveProbe::core)
}

/// The folders whose reading Stop was pressed on, in lower case: their notice is not shown again while the read
/// winds down.
#[derive(Default)]
struct ReadingStops(HashSet<String>);

impl Global for ReadingStops {}

fn stop_key(target: &str) -> String {
    target.to_lowercase()
}

/// Watches one navigation for an archive being read whole; [`ReadingWatch::finish`] ends it.
struct ReadingWatch {
    target: String,
    /// The notice was shown.
    shown: Rc<Cell<bool>>,
    /// Looks every so often; dropped (cancelled) when the navigation ends.
    _poll: Task<()>,
}

impl ReadingWatch {
    /// The folder is listed or failed: the looking stops and the notice goes.
    fn finish(self, cx: &mut AsyncApp) {
        let ReadingWatch {
            target,
            shown,
            _poll: poll,
        } = self;
        drop(poll);
        cx.update(|cx| {
            let stopped = cx.default_global::<ReadingStops>().0.remove(&stop_key(&target));
            // Stop already took the notice away.
            if shown.get() && !stopped {
                crate::startup::archive_reading(cx, ReadingNote::Ended { target, shown: true });
            }
        });
    }
}

/// A folder read ahead: the listing, once it's in, and the folder's own date from before it was read.
pub(super) struct PrefetchEntry {
    /// The folder, as it was asked for.
    path: String,
    at: Instant,
    stamp: Option<f64>,
    state: PrefetchState,
    /// What the folder held when it was last read ahead, kept while it is read again: what its row says of it
    /// ([`Explorer::peeks`]) stays put meanwhile.
    seen: Option<Listed>,
}

enum PrefetchState {
    /// Still being read; anyone who wants it waits on a channel.
    Pending(Vec<async_channel::Sender<(Option<f64>, Option<Listed>)>>),
    Ready(Option<Listed>),
}

/// What `navigate` takes from the prefetches.
enum Claim {
    Ready(Option<f64>, Option<Listed>),
    Waiting(async_channel::Receiver<(Option<f64>, Option<Listed>)>),
}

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

/// What happens next to a failed navigation, decided by its kind and message (see `navigate`).
pub(super) fn failure_notice(
    kind: ListKind,
    message: &str,
    target: &str,
    tab: TabId,
    select: Option<&Vec<String>>,
) -> Option<Notice> {
    if kind == ListKind::Cancelled {
        // Stopped reading an archive: nothing to report.
        return None;
    }
    // One whose list of files is encrypted asks for its password.
    if kind == ListKind::Password {
        return Some(Notice::ArchivePassword {
            path: target.to_string(),
            tab,
            select: select.cloned(),
            message: message.to_string(),
        });
    }
    // A disk image or installer before 7-Zip is installed: install it, then open it.
    if kind == ListKind::NoSevenZip {
        return Some(Notice::NeedsSevenZip {
            path: target.to_string(),
            tab,
            select: select.cloned(),
        });
    }
    Some(Notice::CannotOpen {
        path: target.to_string(),
        message: message.to_string(),
    })
}

/// The entries of `entries` whose paths match `wanted`, ignoring case and a trailing separator, with the
/// path as the listing spells it.
///
/// Only entries as long as something asked for are lowercased: a big folder read again (a change on disk)
/// with a few items selected doesn't lowercase every path in it.
pub(super) fn match_selection(entries: &[glint_model::entries::FileEntry], wanted: &[String]) -> Vec<String> {
    if wanted.is_empty() || entries.is_empty() {
        return Vec::new();
    }
    let asked: Vec<&str> = wanted.iter().map(|p| p.trim_end_matches(['\\', '/'])).collect();
    // Fast path for small selections: avoid building a huge HashMap (up to 100k lowercased Strings in
    // uniform-length folders like `IMG_000001.JPG`).
    if asked.len() <= 32 {
        let mut found: Vec<Option<&str>> = vec![None; asked.len()];
        if asked.iter().all(|p| p.is_ascii()) {
            let mut min_len = usize::MAX;
            let mut max_len = 0usize;
            for p in &asked {
                min_len = min_len.min(p.len());
                max_len = max_len.max(p.len());
            }
            for e in entries {
                let len = e.path.len();
                if len < min_len || len > max_len || !e.path.is_ascii() {
                    continue;
                }
                for (slot, &p) in found.iter_mut().zip(&asked) {
                    if p.len() == len && e.path.eq_ignore_ascii_case(p) {
                        *slot = Some(e.path.as_str());
                    }
                }
            }
        } else {
            let lowered: Vec<(usize, String)> = asked.iter().map(|p| (utf16_len(p), p.to_lowercase())).collect();
            for e in entries {
                let len = utf16_len(&e.path);
                if !lowered.iter().any(|(l, _)| *l == len) {
                    continue;
                }
                let el = e.path.to_lowercase();
                for (slot, (l, p)) in found.iter_mut().zip(&lowered) {
                    if *l == len && el == *p {
                        *slot = Some(e.path.as_str());
                    }
                }
            }
        }
        return found.into_iter().flatten().map(str::to_string).collect();
    }
    let lengths: HashSet<usize> = asked.iter().map(|p| utf16_len(p)).collect();
    let by_lower: HashMap<String, &str> = entries
        .iter()
        .filter(|e| lengths.contains(&utf16_len(&e.path)))
        .map(|e| (e.path.to_lowercase(), e.path.as_str()))
        .collect();
    asked
        .iter()
        .filter_map(|p| by_lower.get(&p.to_lowercase()).map(|s| (*s).to_string()))
        .collect()
}

/// A string's length in UTF-16 units, how JavaScript counts it. Most paths are ASCII, one unit a byte: told at once.
fn utf16_len(text: &str) -> usize {
    if text.is_ascii() {
        text.len()
    } else {
        text.chars().map(char::len_utf16).sum()
    }
}

/// What a refresh (F5) does.
pub enum Refresh {
    /// The folder is being read again.
    Folder(Task<()>),
    /// The tab shows a search: the find part runs it again with this query and scope.
    Search { query: String, scope: String },
}

/// The navigation whose listing has come back.
#[derive(Clone, Copy)]
struct Navigation<'a> {
    id: TabId,
    /// The tab's navigation number when it began ([`NavState::seq`](super::tab::NavState::seq)).
    seq: u64,
    started: Instant,
    target: &'a str,
    options: &'a NavOptions,
}

/// What a navigation works out before the tab shows it.
struct Arrival {
    path: String,
    same: bool,
    listing: Option<Listed>,
    load: LoadState,
    selection: super::tab::Selection,
    selected: Vec<String>,
    restored_run: Option<FindRun>,
    rerun: Option<(String, String)>,
    asleep: bool,
    /// A search of the folder left was ended, and whether it was still running.
    dropped_find: Option<bool>,
    left: Option<super::history::Visit>,
    visible: bool,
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

/// What to select once the folder at `path` is open: what was asked for; on a refresh the selection kept; a new
/// tab selects what it was opened with; going up selects where we came from.
fn wanted_selection(state: &super::tab::Tab, select: Option<&Vec<String>>, same: bool, path: &str) -> Vec<String> {
    if let Some(select) = select {
        select.clone()
    } else if same || (!state.ready && !state.selection.is_empty()) {
        state.selection.to_vec()
    } else if state.path != THIS_PC && same_path(&parent_path(&state.path), path) {
        vec![state.path.clone()]
    } else {
        Vec::new()
    }
}

impl Explorer {
    /// Opens a folder (or This PC) in a tab; the task resolves `false` if it couldn't, or a newer navigation
    /// won (`navigate`).
    ///
    /// The listing is read on core's runtime and decoded off the UI thread; the tab shows its old folder with
    /// [`Tab::loading`](super::Tab::loading) set until the new one is in. A path that is an archive, a remote
    /// folder, the Recycle Bin, Recent or the Gallery lists like any other. A folder Windows keeps this
    /// account out of opens all the same: its tab says why ([`LoadState::NoAccess`]).
    ///
    /// Failures are not shown here: unless `silent`, a [`Notice`] event says what to tell the person.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub fn navigate_task(
        &mut self,
        target: impl Into<String>,
        options: NavOptions,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let landing = self.navigate_landing(target, options, cx);
        cx.spawn(async move |_, _| landing.await == Landed::Opened)
    }

    /// [`Explorer::navigate_task`], saying how the navigation ended: opened, failed (and why), or overtaken.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub(super) fn navigate_landing(
        &mut self,
        target: impl Into<String>,
        options: NavOptions,
        cx: &mut Context<Self>,
    ) -> Task<Landed> {
        let target: String = target.into();
        let id = options.tab.unwrap_or_else(|| self.active_tab_id());
        let Some(tab) = self.tabs.get_mut(&id) else {
            return Task::ready(Landed::Superseded);
        };
        tab.nav.seq += 1;
        let seq = tab.nav.seq;
        let started = Instant::now();
        if !options.quiet {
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
        let claim = (target != THIS_PC).then(|| self.claim_prefetch(&target)).flatten();
        let source = self.source.clone();
        // Listing a big .tar.gz reads it whole: while it does, a notice says how far along that is, with Stop.
        let watch = (target != THIS_PC).then(|| Self::watch_archive_reading(&target, cx));
        cx.spawn(async move |this, cx| {
            let outcome = if target == THIS_PC {
                None
            } else {
                Some(read_folder(&*source, &target, claim).await)
            };
            if let Some(watch) = watch {
                watch.finish(cx);
            }
            crate::perf::say(|| {
                let (items, core) = match &outcome {
                    Some(Ok(listing)) => (listing.entries.len(), listing.elapsed),
                    _ => (0, 0.0),
                };
                format!(
                    "nav read at={:.2} core={core:.2} items={items} path={target}",
                    crate::perf::ms(started)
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
            crate::perf::say(|| format!("nav told at={:.2}", crate::perf::ms(started)));
            landed
        })
    }

    /// Looks, after a moment and then every so often, whether `target` is an archive being read whole, and says
    /// how far along that is ([`ReadingNote`]) until the returned watch is finished.
    fn watch_archive_reading(target: &str, cx: &mut Context<Self>) -> ReadingWatch {
        let shown = Rc::new(Cell::new(false));
        let seen = shown.clone();
        let asked = target.to_string();
        let poll = cx.spawn(async move |_, cx| {
            cx.background_executor().timer(READING_FIRST).await;
            loop {
                let probe = cx.update(|cx| archive_probe(cx));
                let looking = asked.clone();
                // Off the UI thread: core's reads keep their state behind a lock.
                let progress = cx.background_spawn(async move { (probe.progress)(&looking) }).await;
                let stopped = cx.update(|cx| {
                    cx.try_global::<ReadingStops>()
                        .is_some_and(|stops| stops.0.contains(&stop_key(&asked)))
                });
                if stopped {
                    return;
                }
                if let Some(read) = progress {
                    seen.set(true);
                    let note = ReadingNote::Progress {
                        target: asked.clone(),
                        archive: read.archive,
                        done: read.done,
                        total: read.total,
                    };
                    cx.update(|cx| crate::startup::archive_reading(cx, note));
                }
                cx.background_executor().timer(READING_EVERY).await;
            }
        });
        ReadingWatch {
            target: target.to_string(),
            shown,
            _poll: poll,
        }
    }

    /// Stop on the archive-reading notice: the first read of the archive `target` is in is cancelled (its
    /// listing then fails as cancelled, which says nothing), and the notice isn't shown again meanwhile. The
    /// caller takes the notice down ([`crate::startup`] does) once this has returned.
    pub fn stop_archive_reading(target: &str, cx: &mut Context<Self>) {
        cx.default_global::<ReadingStops>().0.insert(stop_key(target));
        let probe = archive_probe(cx);
        let target = target.to_string();
        cx.background_spawn(async move { (probe.cancel)(&target) }).detach();
    }

    /// [`Explorer::navigate_task`], detached: opens the folder and doesn't wait.
    pub fn navigate(&mut self, target: impl Into<String>, options: NavOptions, cx: &mut Context<Self>) {
        self.navigate_task(target, options, cx).detach();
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
        let Some(arrival) = self.plan_arrival(id, seq, options, listing, denied.as_ref(), cx) else {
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
        target: &str,
        options: &NavOptions,
        failure: ListError,
        cx: &mut Context<Self>,
    ) -> Landed {
        if self.tabs.get(&id).is_none_or(|t| t.nav.seq != seq) {
            return Landed::Superseded;
        }
        self.update_tab(id, |t| {
            t.loading = false;
            t.nav.walking = None;
            if !t.ready {
                t.load = LoadState::Failed(failure.message.clone());
            }
        });
        if !options.silent
            && let Some(notice) = failure_notice(failure.kind, &failure.message, target, id, options.select.as_ref())
        {
            cx.emit(ExplorerEvent::Notice(notice));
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
        id: TabId,
        seq: u64,
        options: &NavOptions,
        listing: Option<Listed>,
        denied: Option<&ListError>,
        cx: &mut Context<Self>,
    ) -> Option<Arrival> {
        let state = self.tabs.get(&id).filter(|t| t.nav.seq == seq)?;
        // A place brought back from Back or Forward, as it was left.
        let restore = options.restore.as_deref();

        let path = listing
            .as_ref()
            .map(|l| l.path.clone())
            .or_else(|| denied.map(|d| d.path.clone()))
            .unwrap_or_else(|| THIS_PC.to_string());
        let same = state.ready
            && if path == THIS_PC {
                state.path == THIS_PC
            } else {
                state.path != THIS_PC && same_path(&path, &state.path)
            };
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
        let asleep =
            no_access.is_some_and(|n| matches!(n.share, Some(glint_core::remote::smb::Trouble::Asleep { .. })));
        let wanted = wanted_selection(state, options.select.as_ref(), same, &path);
        let selected: Vec<String> = match &listing {
            Some(listing) if !wanted.is_empty() => match_selection(&listing.entries, &wanted),
            _ => Vec::new(),
        };
        let focus = match state.selection.focus() {
            Some(old) if same && selected.iter().any(|p| p == old) => Some(old.to_string()),
            _ => selected.last().cloned(),
        };
        let mut selection = super::tab::Selection {
            paths: std::sync::Arc::new(selected.iter().map(String::as_str).collect()),
            anchor: focus.clone(),
            focus: focus.clone(),
        };
        // A place brought back shows its search's results, if they were kept (else the search runs again once it is
        // back), and what was selected there, as far as it is still there.
        let (restored_run, rerun) = restore.map(Self::restored_run).unwrap_or_default();
        if let Some(visit) = restore.filter(|v| !v.selection.is_empty()) {
            let empty: &[glint_model::entries::FileEntry] = &[];
            let shown = match (&restored_run, &listing) {
                (Some(run), _) => &run.entries[..],
                (None, Some(listing)) => &listing.entries[..],
                (None, None) => empty,
            };
            selection = super::history::restored_selection(&visit.selection, shown);
        }
        // Going to another folder ends the search shown; so does a place brought back, which shows its own.
        let leaving_find = !same || restore.is_some();
        let was_running = leaving_find && state.find.as_ref().is_some_and(|f| f.running);
        let dropped_find = (leaving_find && state.find.is_some()).then_some(was_running);
        let was_ready = state.ready;

        let load = match (&no_access, &listing) {
            (Some(no_access), _) => LoadState::NoAccess(*no_access),
            (None, Some(listing)) => LoadState::Ready(Loaded {
                read_ms: listing.elapsed,
                engine: listing.engine(),
            }),
            (None, None) => LoadState::Ready(Loaded {
                read_ms: 0.0,
                engine: Engine::ThisPc,
            }),
        };
        let keep_history = !options.no_history && was_ready && !same;
        // The place the tab leaves, as it is now: Back brings it back.
        let left = (was_ready && (keep_history || restore.is_some())).then(|| state.visit());
        // The folder left: a big one's entries are freed away from this thread.
        super::model::let_go(state.shared_entries(), cx);
        Some(Arrival {
            path,
            same,
            listing,
            load,
            selection,
            selected,
            restored_run,
            rerun,
            asleep,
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
            path,
            same,
            listing,
            load,
            selection,
            selected,
            restored_run,
            rerun,
            asleep,
            dropped_find,
            left,
            visible,
        } = arrival;
        let check_restored = restored_run.is_some() && rerun.is_none();
        let restore = options.restore.as_deref();
        self.update_tab(id, |tab| {
            tab.ready = true;
            tab.path = path.clone();
            tab.listing = listing;
            tab.load = load;
            tab.loading = false;
            tab.nav.walking = None;
            tab.selection = selection;
            if !same {
                tab.filter.clear();
                tab.find = None;
                tab.renaming = None;
            }
            match (restore, left) {
                (Some(visit), left) => {
                    tab.filter = visit.filter.clone();
                    tab.find = restored_run;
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
        if asleep {
            Self::watch_server(id, path.clone(), cx);
        }
        if options.select.is_some() && !selected.is_empty() {
            self.flash_paths(selected, cx);
        }
        if !same {
            self.remember_arrival(id, &path, cx);
        }
        // The kind of folder decides its default columns, and a folder whose own view is a grid or a list
        // opens as it (the Gallery as a grid, until it has its own): only as the folder opens, since
        // choosing the other one there changes what it keeps.
        let kind = self.kind_of(id);
        self.update_tab(id, |t| t.kind = kind);
        self.resolve_view(id, cx);
        if !same {
            self.apply_wanted_view(id, kind, cx);
        }
        self.rebuild_rows(id, cx);
        cx.emit(ExplorerEvent::ListingChanged { tab: id, same });
        cx.emit(ExplorerEvent::SelectionChanged(id));
        self.tab_changed(id, cx);
        // In an archive every folder's size comes with the listing; with the index, every folder shows its
        // subfolders' sizes as it opens (and after each refresh).
        self.sizes_for_listing(id, cx);
        // A read of this same folder that waited for the navigation is done now (the listing may be from before
        // the change); one of the folder left behind is forgotten.
        self.reload_if_waiting(id, same, cx);
        if restore.is_some() {
            self.after_restore(id, rerun, check_restored, cx);
        }
    }

    /// A new folder is shown in `id`: remembered as the last folder and a visit, and the watches follow it.
    fn remember_arrival(&mut self, id: TabId, path: &str, cx: &mut Context<Self>) {
        // The last folder and the visit are told together: each MemoryChanged copies the explorer's part of the
        // saved state into the app's and wakes everything that shows it.
        let mut remembered = false;
        if id == self.active_tab_id() {
            self.editing_address = false;
            remembered = self.memory.set_last_folder(path);
        }
        self.sync_watches();
        if is_folder_path(path) {
            self.memory.record_visit(path, glint_model::format::now_ms());
            remembered = true;
        }
        if remembered {
            cx.emit(ExplorerEvent::MemoryChanged);
        }
        if path == THIS_PC {
            self.refresh_drives(cx).detach();
        }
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

    /// A folder whose own view is a grid or a list opens as it.
    fn apply_wanted_view(&mut self, id: TabId, kind: FolderKind, cx: &mut gpui_kit::Context<Self>) {
        let per_folder = super::model::Prefs::one(cx, |s| s.folder.per_folder_views);
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let own = (per_folder && tab.find.is_none() && tab.path != THIS_PC)
            .then(|| self.memory.folder_view(&tab.path).and_then(|v| v.view))
            .flatten();
        let by_place = (per_folder && matches!(kind, FolderKind::Recent | FolderKind::Gallery | FolderKind::Downloads))
            .then(|| kind.def().view)
            .flatten();
        if let Some(wanted) = own.or(by_place)
            && wanted != tab.view
        {
            self.update_tab(id, |t| t.view = wanted);
            cx.emit(ExplorerEvent::ViewChanged(id));
        }
    }

    /// Records the folder in the memory as the last one the app was in.
    pub(super) fn remember_last_folder(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.memory.set_last_folder(path) {
            cx.emit(ExplorerEvent::MemoryChanged);
        }
    }

    /// Up (Alt+Up; Backspace with nothing to go back to): the parent folder. `false` on This PC. From a search's
    /// results, up is the folder they were found in: the search is left for it, as Escape leaves it.
    #[must_use = "dropping the task cancels the navigation; `.detach()` it to let it run"]
    pub fn go_up(&mut self, cx: &mut Context<Self>) -> Task<bool> {
        if self.active_tab().is_some_and(|tab| tab.find.is_some()) {
            self.clear_find(cx);
            return Task::ready(true);
        }
        let path = self.current_path().to_string();
        if path == THIS_PC {
            return Task::ready(false);
        }
        self.navigate_task(parent_path(&path), NavOptions::default(), cx)
    }

    /// Re-reads a tab's folder in place; if it's gone, opens its parent (`reload`). The tab is the active
    /// one's by default.
    #[must_use = "dropping the task cancels the reload; `.detach()` it to let it run"]
    pub fn reload(&mut self, tab: Option<TabId>, cx: &mut Context<Self>) -> Task<()> {
        let id = tab.unwrap_or_else(|| self.active_tab_id());
        let Some(t) = self.tabs.get_mut(&id) else {
            return Task::ready(());
        };
        if t.path == THIS_PC {
            return self.refresh_drives(cx);
        }
        // The tab is on its way to a folder. Reading the one it is leaving again would be the newer navigation
        // of the two, and the folder asked for would never open: a change on disk in the moment after Enter
        // took the tab back. The read waits for the navigation instead: `finish_navigation` does it if the tab
        // still shows this folder then.
        if t.loading {
            t.nav.reload_waiting = true;
            return Task::ready(());
        }
        let (path, was_archive) = (t.path.clone(), t.archive().is_some());
        // A false result from a navigation that was overtaken by a newer one isn't a missing folder.
        let seq = t.nav.seq + 1;
        let navigation = self.navigate_task(
            path.clone(),
            NavOptions {
                no_history: true,
                quiet: true,
                silent: true,
                tab: Some(id),
                ..Default::default()
            },
            cx,
        );
        cx.spawn(async move |this, cx| {
            if navigation.await {
                return;
            }
            let still_there = this
                .update(cx, |this, _| this.tabs.get(&id).is_some_and(|t| t.nav.seq == seq))
                .unwrap_or(false);
            if !still_there {
                return;
            }
            this.update(cx, |_, cx| {
                cx.emit(ExplorerEvent::Notice(Notice::NoLongerAvailable { path: path.clone() }));
            })
            .ok();
            let up_options = |silent: bool| NavOptions {
                no_history: true,
                silent,
                tab: Some(id),
                ..Default::default()
            };
            if !was_archive {
                navigate_in(&this, cx, parent_path(&path), up_options(false)).await;
                return;
            }
            // A changed (or deleted) archive: the nearest folder above that's still there, in it or out of it.
            let mut at = parent_path(&path);
            while at != THIS_PC {
                if navigate_in(&this, cx, at.clone(), up_options(true)).await != Walk::Failed {
                    return;
                }
                if !this.update(cx, |this, _| this.tabs.contains_key(&id)).unwrap_or(false) {
                    return;
                }
                at = parent_path(&at);
            }
            navigate_in(&this, cx, THIS_PC.to_string(), up_options(false)).await;
        })
    }

    /// `folder` changed on disk: re-reads every tab on screen that shows it, or an archive in it.
    pub fn reload_folder(&mut self, folder: &str, cx: &mut Context<Self>) {
        let shown: Vec<TabId> = self
            .visible_tabs()
            .into_iter()
            .filter(|id| {
                self.tabs
                    .get(id)
                    .is_some_and(|t| t.find.is_none() && t.path != THIS_PC && same_path(folder, &t.watched_folder()))
            })
            .collect();
        for id in shown {
            self.reread(id, folder, cx);
        }
    }

    /// One read at a time per tab, then one more for what changed meanwhile: a big folder that takes longer
    /// to read than changes take to come (a build, an unzip) isn't read several times over at once.
    fn reread(&mut self, id: TabId, folder: &str, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        if !matches!(tab.rereading, Rereading::Idle) {
            tab.rereading = Rereading::Changed(folder.to_string());
            return;
        }
        tab.rereading = Rereading::Reading;
        let reading = self.reload(Some(id), cx);
        let started = Instant::now();
        cx.spawn(async move |this, cx| {
            reading.await;
            // Changes came while it was read (a build, a download, an unzip): a folder that took a while to read waits
            // ten times as long before it's read again (at most 2 s), so a big one isn't read back to back for as long
            // as the changes go on. Changes meanwhile join the read that follows.
            let took = started.elapsed();
            let again = this
                .read_with(cx, |this, _| {
                    this.tabs
                        .get(&id)
                        .is_some_and(|t| matches!(t.rereading, Rereading::Changed(_)))
                })
                .unwrap_or(false);
            if again && took >= REREAD_SLOW {
                cx.background_executor().timer((took * 10).min(REREAD_PAUSE_MAX)).await;
            }
            this.update(cx, |this, cx| {
                let again = this
                    .tabs
                    .get_mut(&id)
                    .and_then(|t| match std::mem::take(&mut t.rereading) {
                        Rereading::Changed(folder) => Some(folder),
                        Rereading::Idle | Rereading::Reading => None,
                    });
                let wanted = again.filter(|again| {
                    this.tabs
                        .get(&id)
                        .is_some_and(|t| t.find.is_none() && same_path(again, &t.watched_folder()))
                });
                if let Some(again) = wanted {
                    this.reread(id, &again, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Sends the tabs showing `folder` or a folder in it to This PC: a Windows share's connection was removed.
    pub fn leave_place(&mut self, folder: &str, cx: &mut Context<Self>) {
        let top = folder.trim_end_matches('\\').to_lowercase();
        if top.is_empty() {
            return;
        }
        let leaving: Vec<TabId> = self
            .tabs
            .values()
            .filter(|t| {
                let path = t.path.to_lowercase();
                path == top || path.strip_prefix(&top).is_some_and(|rest| rest.starts_with('\\'))
            })
            .map(|t| t.id)
            .collect();
        for tab in leaving {
            self.navigate(THIS_PC, NavOptions::in_tab(tab), cx);
        }
    }

    /// A share whose server doesn't answer: knocked on every few seconds while the tab shows it so, and read again as
    /// soon as it answers (asleep, it may take a minute or two to wake). Gives up after ten minutes.
    pub fn watch_server(id: TabId, path: String, cx: &mut Context<Self>) {
        thread_local! {
            /// The tabs a server is watched for (Try again lands on the same page again: one watch is enough).
            static WATCHED: std::cell::RefCell<HashSet<TabId>> = std::cell::RefCell::default();
        }
        if !WATCHED.with(|w| w.borrow_mut().insert(id)) {
            return;
        }
        let server = glint_core::remote::smb::server_of(&path).to_string();
        cx.spawn(async move |this, cx| {
            struct Done(TabId);
            impl Drop for Done {
                fn drop(&mut self) {
                    WATCHED.with(|w| w.borrow_mut().remove(&self.0));
                }
            }
            let _done = Done(id);
            let started = Instant::now();
            while started.elapsed() < Duration::from_secs(600) {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let still = this
                    .update(cx, |e, _| {
                        e.tabs.get(&id).is_some_and(|t| {
                            same_path(&t.path, &path)
                                && t.no_access().is_some_and(|n| {
                                    matches!(n.share, Some(glint_core::remote::smb::Trouble::Asleep { .. }))
                                })
                        })
                    })
                    .unwrap_or(false);
                if !still {
                    return;
                }
                let knocking = server.clone();
                let answered = cx
                    .background_spawn(async move { glint_core::remote::smb::answers(&knocking) })
                    .await;
                if answered {
                    let _ = this.update(cx, |e, cx| e.reload(Some(id), cx).detach());
                    return;
                }
            }
        })
        .detach();
    }

    /// F5: runs the search again when one is shown, otherwise re-reads the folder (`refresh`).
    pub fn refresh(&mut self, cx: &mut Context<Self>) -> Refresh {
        let id = self.active_tab_id();
        if let Some(find) = self.tabs.get(&id).and_then(|t| t.find.as_ref()) {
            return Refresh::Search {
                query: find.query.clone(),
                scope: find.scope.clone(),
            };
        }
        Refresh::Folder(self.reload(Some(id), cx))
    }

    /// Reads the drives again. A failure keeps the drives already known.
    #[must_use = "dropping the task cancels the read; `.detach()` it to let it run"]
    pub fn refresh_drives(&mut self, cx: &mut Context<Self>) -> Task<()> {
        let reading = self.source.drives();
        cx.spawn(async move |this, cx| {
            if let Ok(drives) = reading.await {
                this.update(cx, |this, cx| {
                    this.drives = drives.into();
                    cx.emit(ExplorerEvent::DrivesChanged);
                    // The drives name their tabs ("Local Disk (C:)").
                    cx.notify();
                })
                .ok();
            }
        })
    }

    // ---- Prefetching ------------------------------------------------------------------------------------

    /// Reads a folder ahead: the one under the pointer (after a moment, or at once on the first click of a
    /// double-click) and the one the arrow keys land on. Opening it then shows that listing at once, as long
    /// as it's fresh: under two seconds old, and the folder's own date (which every add, delete and rename
    /// in it changes) as it was.
    pub fn prefetch_folder(&mut self, path: &str, cx: &mut Context<Self>) {
        if !is_folder_path(path) || in_archive_path(path) {
            return;
        }
        let key = path.to_lowercase();
        if self
            .prefetched
            .get(&key)
            .is_some_and(|known| known.at.elapsed() < PREFETCH_FRESH)
        {
            return;
        }
        let at = Instant::now();
        // What it held the last time it was read ahead stays to be peeked at while it is read again.
        self.prefetch_gen = self.prefetch_gen.wrapping_add(1);
        let seen = self.prefetched.remove(&key).and_then(|known| match known.state {
            PrefetchState::Ready(listed) => listed,
            PrefetchState::Pending(_) => known.seen,
        });
        self.prefetched.insert(
            key.clone(),
            PrefetchEntry {
                path: path.to_string(),
                at,
                stamp: None,
                state: PrefetchState::Pending(Vec::new()),
                seen,
            },
        );
        // A few at most: they're for the next click.
        while self.prefetched.len() > PREFETCH_MOST {
            let oldest = self.prefetched.iter().min_by_key(|(_, e)| e.at).map(|(k, _)| k.clone());
            let Some(gone) = oldest.and_then(|oldest| self.prefetched.remove(&oldest)) else {
                break;
            };
            for listed in [
                gone.seen,
                match gone.state {
                    PrefetchState::Ready(listed) => listed,
                    PrefetchState::Pending(_) => None,
                },
            ] {
                super::model::let_go(listed.map(|listed| listed.entries), cx);
            }
        }
        let source = self.source.clone();
        let path = path.to_string();
        cx.spawn(async move |this, cx| {
            let stamp = source.stamp(&path).await;
            this.update(cx, |this, _| {
                if let Some(entry) = this.prefetched.get_mut(&key).filter(|e| e.at == at) {
                    entry.stamp = stamp;
                }
            })
            .ok();
            let listed = source.list(&path).await.ok();
            this.update(cx, |this, cx| {
                this.prefetch_gen = this.prefetch_gen.wrapping_add(1);
                let Some(entry) = this.prefetched.get_mut(&key).filter(|e| e.at == at) else {
                    return;
                };
                let stamp = entry.stamp;
                entry.seen = None;
                // Anyone waiting for it gets it now (and it's theirs: taken, so it's used once).
                if let PrefetchState::Pending(waiting) =
                    std::mem::replace(&mut entry.state, PrefetchState::Ready(listed.clone()))
                    && !waiting.is_empty()
                {
                    for waiter in waiting {
                        let _ = waiter.try_send((stamp, listed.clone()));
                    }
                    this.prefetched.remove(&key);
                    return;
                }
                // Its row can say what is in it now: said to who draws rows, tiles and cards, not to everyone.
                if listed.is_some() {
                    cx.emit(ExplorerEvent::PrefetchReady);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The folders read ahead and what each holds, newest read first: a folder's row says what is in it while the
    /// pointer or the keyboard is on it, before it is opened. A few at most ([`PREFETCH_MOST`]), each as it was
    /// when the pointer last came to it.
    pub fn peeks(&self) -> Vec<(&str, &Listed)> {
        let mut known: Vec<&PrefetchEntry> = self.prefetched.values().collect();
        known.sort_by_key(|entry| std::cmp::Reverse(entry.at));
        known
            .into_iter()
            .filter_map(|entry| {
                let listed = match &entry.state {
                    PrefetchState::Ready(listed) => listed.as_ref(),
                    PrefetchState::Pending(_) => entry.seen.as_ref(),
                };
                listed.map(|listed| (entry.path.as_str(), listed))
            })
            .collect()
    }

    /// A number that is the same for as long as [`Explorer::peeks`] says the same: a view that drew from the peeks
    /// at one number needs to ask again only when it is another.
    pub fn prefetch_generation(&self) -> u64 {
        self.prefetch_gen
    }

    /// Takes the listing read ahead for `path`, if there is a fresh one: it's used once.
    fn claim_prefetch(&mut self, path: &str) -> Option<Claim> {
        let key = path.to_lowercase();
        let entry = self.prefetched.get_mut(&key)?;
        if entry.at.elapsed() > PREFETCH_FRESH {
            self.prefetched.remove(&key);
            self.prefetch_gen = self.prefetch_gen.wrapping_add(1);
            return None;
        }
        match &mut entry.state {
            PrefetchState::Pending(waiting) => {
                let (sender, receiver) = async_channel::bounded(1);
                waiting.push(sender);
                Some(Claim::Waiting(receiver))
            }
            PrefetchState::Ready(_) => {
                self.prefetch_gen = self.prefetch_gen.wrapping_add(1);
                let entry = self.prefetched.remove(&key)?;
                let PrefetchState::Ready(listed) = entry.state else {
                    return None;
                };
                Some(Claim::Ready(entry.stamp, listed))
            }
        }
    }

    /// The pointer rests on a folder: read it ahead after a moment.
    pub fn hover_folder(&mut self, path: &str, cx: &mut Context<Self>) {
        let path = path.to_string();
        // Replacing the task cancels the older wait, as clearTimeout did.
        self.hover_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HOVER_FOR).await;
            this.update(cx, |this, cx| this.prefetch_folder(&path, cx)).ok();
        }));
    }

    /// The pointer left the folder.
    pub fn leave_folder(&mut self) {
        self.hover_task = None;
    }
}

/// Reads a folder: the listing read ahead if it's still as the folder is, else a fresh one.
///
/// # Errors
///
/// The [`ListError`] of reading the folder, when no listing read ahead can be used.
async fn read_folder(
    source: &dyn super::source::Source,
    target: &str,
    claim: Option<Claim>,
) -> Result<Listed, ListError> {
    if let Some(claim) = claim {
        let (stamp, listed) = match claim {
            Claim::Ready(stamp, listed) => (stamp, listed),
            Claim::Waiting(receiver) => receiver.recv().await.unwrap_or((None, None)),
        };
        if let (Some(listed), Some(then)) = (listed, stamp) {
            // Good only while the folder's own date is what it was when the read began.
            if source.stamp(target).await == Some(then) {
                return Ok(listed);
            }
        }
    }
    source.list(target).await
}

/// How a navigation inside an async task ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Walk {
    /// The folder opened.
    Opened,
    /// It couldn't be listed (or the tab is gone).
    Failed,
    /// A newer navigation in the same tab took over while it was under way.
    Superseded,
}

/// A navigation started on behalf of a walk (opening a tab's folder, then its parents), to be waited for.
pub(super) struct Walking {
    task: Task<bool>,
    id: TabId,
    /// The tab's navigation number the walk's own took.
    seq: Option<u64>,
}

impl Walking {
    /// Waits for it.
    pub async fn finish(self, this: &WeakEntity<Explorer>, cx: &mut AsyncApp) -> Walk {
        if self.task.await {
            return Walk::Opened;
        }
        // A walk up to the parent folder stops when the tab's newest navigation isn't its own: the person has meanwhile
        // opened something else in the tab, and the walk would take the tab away from them.
        match this.update(cx, |this, _| this.tabs.get(&self.id).map(|t| t.nav.seq)) {
            Ok(now) if now == self.seq => Walk::Failed,
            Ok(_) => Walk::Superseded,
            Err(_) => Walk::Failed,
        }
    }
}

impl Explorer {
    /// Starts opening `target` in a tab now (the tab's navigation number is taken at once), to wait for with
    /// [`Walking::finish`].
    pub(super) fn begin_walk(
        &mut self,
        id: TabId,
        target: String,
        options: NavOptions,
        cx: &mut Context<Self>,
    ) -> Walking {
        let options = NavOptions {
            tab: Some(id),
            ..options
        };
        let task = self.navigate_task(target, options, cx);
        Walking {
            task,
            id,
            seq: self.tabs.get(&id).map(|t| t.nav.seq),
        }
    }
}

/// Opens a folder from inside an async task and waits for the answer.
pub(super) async fn navigate_in(
    this: &WeakEntity<Explorer>,
    cx: &mut AsyncApp,
    target: String,
    options: NavOptions,
) -> Walk {
    let started = this.update(cx, |this, cx| {
        let id = options.tab.unwrap_or_else(|| this.active_tab_id());
        this.begin_walk(id, target, options, cx)
    });
    match started {
        Ok(walking) => walking.finish(this, cx).await,
        Err(_) => Walk::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::entries::{RawEntry, with_details};

    fn entry(path: &str) -> glint_model::entries::FileEntry {
        let (dir, name) = path.rsplit_once('\\').unwrap_or(("", path));
        with_details(
            RawEntry {
                name: name.into(),
                ..Default::default()
            },
            dir,
        )
    }

    #[test]
    fn selection_finds_paths_ignoring_case_and_trailing_separators() {
        let entries = [entry("C:\\Docs\\Report.TXT"), entry("C:\\Docs\\other.txt")];
        let found = match_selection(
            &entries,
            &["c:\\docs\\report.txt".into(), "C:\\Docs\\other.txt\\".into()],
        );
        // The path as the listing spells it, in the order asked.
        assert_eq!(found, ["C:\\Docs\\Report.TXT", "C:\\Docs\\other.txt"]);
        assert_eq!(
            match_selection(&entries, &["C:\\Docs\\missing.txt".into()]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn failures_are_told_by_their_kind_and_message() {
        let select = None;
        let other = ListKind::Other;
        assert_eq!(
            failure_notice(ListKind::Cancelled, "cancelled", "C:\\a.zip", TabId(1), select.as_ref()),
            None
        );
        let locked = "It is password-protected";
        assert!(matches!(
            failure_notice(ListKind::Password, locked, "C:\\a.zip", TabId(1), select.as_ref()),
            Some(Notice::ArchivePassword { .. })
        ));
        // The kind decides, not the words.
        assert!(matches!(
            failure_notice(other, locked, "C:\\a.zip", TabId(1), select.as_ref()),
            Some(Notice::CannotOpen { .. })
        ));
        assert!(matches!(
            failure_notice(
                ListKind::NoSevenZip,
                "7-Zip isn't installed",
                "C:\\a.iso",
                TabId(1),
                select.as_ref()
            ),
            Some(Notice::NeedsSevenZip { .. })
        ));
        assert!(matches!(
            failure_notice(other, "7-Zip isn't installed", "C:\\a.iso", TabId(1), select.as_ref()),
            Some(Notice::CannotOpen { .. })
        ));
        assert!(matches!(
            failure_notice(other, "Access is denied", "C:\\x", TabId(1), select.as_ref()),
            Some(Notice::CannotOpen { .. })
        ));
    }
}

/// The notice for an archive read whole: shown after a moment, kept up to date, stoppable, and gone when the
/// folder is.
#[cfg(test)]
mod reading_tests {
    use super::*;
    use crate::explorer::fake::{FakeDisk, file};
    use crate::startup::ReadingSink;
    use crate::testing;
    use gpui_kit::TestAppContext;
    use std::cell::RefCell;
    use std::sync::Mutex;

    const ARCHIVE: &str = r"C:\big.tar.gz";

    /// An explorer on a fake disk whose `big.tar.gz` takes its time (`gate.close()` ends it), a probe that says
    /// what `reads` holds, and every note the notice was told.
    struct Rig {
        explorer: gpui_kit::Entity<Explorer>,
        gate: async_channel::Sender<()>,
        reads: Arc<Mutex<Option<ArchiveRead>>>,
        cancelled: Arc<Mutex<Vec<String>>>,
        notes: Rc<RefCell<Vec<ReadingNote>>>,
    }

    fn rig(cx: &mut TestAppContext) -> Rig {
        cx.update(testing::init);
        let disk = FakeDisk::new();
        disk.folder(ARCHIVE, vec![file(ARCHIVE, "inside.txt", 1, 1)]);
        let gate = disk.hold(ARCHIVE);
        let reads = Arc::new(Mutex::new(None));
        let cancelled = Arc::new(Mutex::new(Vec::new()));
        let notes = Rc::new(RefCell::new(Vec::new()));
        let (asked, stopped, heard) = (reads.clone(), cancelled.clone(), notes.clone());
        cx.update(|cx| {
            cx.set_global(ArchiveProbe {
                progress: Arc::new(move |_| asked.lock().unwrap().clone()),
                cancel: Arc::new(move |path| stopped.lock().unwrap().push(path.to_string())),
            });
            cx.set_global(ReadingSink(Rc::new(move |note| heard.borrow_mut().push(note.clone()))));
        });
        let explorer = cx.update(|cx| cx.new(|cx| Explorer::new(disk.source(), cx)));
        Rig {
            explorer,
            gate,
            reads,
            cancelled,
            notes,
        }
    }

    impl Rig {
        fn navigate(&self, cx: &mut TestAppContext) -> Task<bool> {
            self.explorer
                .update(cx, |e, cx| e.navigate_task(ARCHIVE, NavOptions::default(), cx))
        }

        fn wait(cx: &mut TestAppContext, millis: u64) {
            cx.executor().advance_clock(Duration::from_millis(millis));
            cx.run_until_parked();
        }

        fn reading(&self, done: u64, total: u64) {
            *self.reads.lock().unwrap() = Some(ArchiveRead {
                archive: ARCHIVE.to_string(),
                done,
                total,
            });
        }
    }

    fn progress(done: u64, total: u64) -> ReadingNote {
        ReadingNote::Progress {
            target: ARCHIVE.to_string(),
            archive: ARCHIVE.to_string(),
            done,
            total,
        }
    }

    #[gpui_kit::test]
    fn a_folder_that_takes_a_moment_says_how_far_the_archive_read_has_come(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let rig = rig(cx);
        let opening = rig.navigate(cx);
        // Not before 400 ms: a quick folder never shows it.
        rig.reading(10, 100);
        Rig::wait(cx, 300);
        assert!(rig.notes.borrow().is_empty());
        Rig::wait(cx, 150);
        assert_eq!(*rig.notes.borrow(), [progress(10, 100)]);
        // Then every 250 ms, with where it has got to.
        rig.reading(60, 100);
        Rig::wait(cx, 250);
        assert_eq!(rig.notes.borrow().last(), Some(&progress(60, 100)));
        // The folder arrives: the notice goes.
        rig.gate.close();
        assert!(cx.foreground_executor().block_test(opening));
        assert_eq!(
            rig.notes.borrow().last(),
            Some(&ReadingNote::Ended {
                target: ARCHIVE.to_string(),
                shown: true
            })
        );
        // And nothing is looked at afterwards.
        let told = rig.notes.borrow().len();
        Rig::wait(cx, 1000);
        assert_eq!(rig.notes.borrow().len(), told);
    }

    #[gpui_kit::test]
    fn a_slow_folder_that_is_not_an_archive_read_shows_nothing(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let rig = rig(cx);
        let opening = rig.navigate(cx);
        // Core has no read of an archive going: nothing to say, however long it takes.
        Rig::wait(cx, 2000);
        rig.gate.close();
        assert!(cx.foreground_executor().block_test(opening));
        assert!(rig.notes.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn stop_cancels_the_read_and_the_notice_is_not_shown_again_meanwhile(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let rig = rig(cx);
        let opening = rig.navigate(cx);
        rig.reading(10, 100);
        Rig::wait(cx, 450);
        assert_eq!(rig.notes.borrow().len(), 1);
        // Stop (the notice's button): core is asked to stop reading, whatever case the path is in.
        rig.explorer
            .update(cx, |_, cx| Explorer::stop_archive_reading(r"C:\BIG.tar.gz", cx));
        cx.run_until_parked();
        assert_eq!(*rig.cancelled.lock().unwrap(), [r"C:\BIG.tar.gz"]);
        // The read winds down slowly; the notice does not come back.
        rig.reading(20, 100);
        Rig::wait(cx, 1000);
        assert_eq!(rig.notes.borrow().len(), 1);
        // Its listing then fails as cancelled, which says nothing, and the next time starts clean.
        rig.gate.close();
        let _ = cx.foreground_executor().block_test(opening);
        assert_eq!(rig.notes.borrow().len(), 1, "the notice was taken down by Stop itself");
        cx.update(|cx| assert!(cx.global::<ReadingStops>().0.is_empty()));
    }

    #[gpui_kit::test]
    fn the_core_probe_reads_nothing_where_no_archive_is_being_read(_cx: &mut TestAppContext) {
        let probe = ArchiveProbe::core();
        assert_eq!((probe.progress)(r"C:\nothing-is-reading-this.tar.gz"), None);
        // Cancelling a read that is not there does nothing.
        (probe.cancel)(r"C:\nothing-is-reading-this.tar.gz");
    }
}
