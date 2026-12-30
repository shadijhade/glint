//! Which tabs show their folder as a map, and the maps they show.
//!
//! [`Usage`] is one model entity in a global ([`shared`]), with a [`Run`] per tab. It decides whether a tab shows its
//! map ([`Usage::shows`], [`Usage::set`], [`Usage::toggle`]) and maps, re-maps and stops a folder
//! ([`Usage::map_folder`], [`Usage::refresh`], [`Usage::stop`]). Its subscription in [`Usage::new`] follows the
//! explorer's events.
//!
//! Nothing here waits on the UI thread. The core call runs on core's runtime behind a [`Source`]; turning its buffer
//! into a map and its items into entries ([`Shown`]) happens on a background thread.

use crate::core_bridge::{self, CallError};
use crate::explorer::{ExplorerEvent, NavOptions, TabId, explorer};
use crate::{state, t};
use glint_core::host::async_runtime::JoinError;
use glint_model::entries::FileEntry;
use glint_model::format::now_ms;
use glint_model::location::Location;
use glint_model::paths::into_text;
use glint_model::usage::{
    SizedBy, UsageEngine, UsageGrowth, UsageItem, UsageMap, WAS_NOT_THERE, WRITTEN_SINCE, prune_usage, sub_usage,
    usage_entries,
};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, Subscription, Task};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// How many levels down a map goes (`DEPTH`).
pub const DEPTH: u32 = 6;
/// The most items a map shows, the biggest; the rest are grouped (`ITEMS`).
pub const ITEMS: u32 = 20_000;
/// How long after a folder is read again its index map is made again: the index reads the change journal every
/// 250 ms, so a second is when it has the change.
pub const REMAP_AFTER: Duration = Duration::from_secs(1);
/// How long the index has for a map before it is said to take its time.
pub const PATIENCE: Duration = Duration::from_secs(1);
/// How many measured maps are kept to show again (a 20,000-node map with its entries is about 10 MB, so 4 keeps the
/// worst case near 40 MB).
const KEEP_MEASURED: usize = 4;

/// A boxed future core's work runs as.
pub type Fut<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// What the model asks core for.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// The folder to map.
    pub folder: Location,
    pub depth: u32,
    pub items: u32,
    /// The tab's lane: each tab maps on its own, so one pane's pdu run doesn't stop the other's.
    pub lane: String,
    /// Unix ms: what each item held at the index's daily mark closest to this comes along (index maps by size only).
    pub since: Option<f64>,
    /// The sizes the map goes by.
    pub sized_by: SizedBy,
}

/// Where maps come from: glint-core in the app, a fake in tests.
pub trait Source {
    /// Maps a folder. The answer is `Err(CallError::Cancelled)` when a newer map in the lane, or [`Source::cancel`],
    /// ended it.
    fn measure(&self, ask: Ask) -> Fut<Result<UsageMap, CallError>>;
    /// Stops the lane's pdu run.
    fn cancel(&self, lane: &str);
    /// Which of these paths no longer exist, for items deleted or moved away.
    fn missing(&self, paths: Vec<String>) -> Fut<Vec<String>>;
}

/// What core measured, as the map the view draws.
///
/// # Errors
///
/// [`CallError::Failed`], when an item's parent doesn't come before it, so the items make no map.
fn map_of(measured: glint_core::usage::Measured) -> Result<UsageMap, CallError> {
    use glint_core::usage::{NEW, WRITTEN};
    use glint_model::entries::attr;
    let items = measured
        .nodes
        .into_iter()
        .map(|node| UsageItem {
            parent: node.parent,
            name: node.name,
            size: node.size,
            modified: node.modified,
            attrs: node.attrs | if node.dir { attr::DIRECTORY } else { 0 },
        })
        .collect();
    // The map names the folder and its items by text.
    let map =
        UsageMap::of_items(into_text(&measured.path), items).map_err(|error| CallError::Failed(error.to_string()))?;
    Ok(UsageMap {
        engine: measured.engine,
        sized_by: measured.sized_by,
        elapsed: measured.elapsed,
        limited: measured.limited,
        service_too_old: measured.service_too_old,
        growth_too_old: measured.growth_too_old,
        growth: measured.growth.map(|(previous, mark)| UsageGrowth {
            since: glint_model::num::nearest_f64(mark.since),
            oldest: glint_model::num::nearest_f64(mark.oldest),
            drive_then: glint_model::num::nearest_f64(mark.drive_then),
            drive_now: glint_model::num::nearest_f64(mark.drive_now),
            previous: previous
                .into_iter()
                .map(|then| match then {
                    NEW => WAS_NOT_THERE,
                    WRITTEN => WRITTEN_SINCE,
                    then => glint_model::num::nearest_f64(then),
                })
                .collect(),
        }),
        ..map
    })
}

/// glint-core's `disk_usage`, through the app's handle.
pub struct CoreUsage {
    app: glint_core::host::AppHandle,
}

impl CoreUsage {
    #[must_use]
    pub fn new(app: glint_core::host::AppHandle) -> Self {
        Self { app }
    }
}

impl Source for CoreUsage {
    fn measure(&self, ask: Ask) -> Fut<Result<UsageMap, CallError>> {
        use glint_core::host::Manager as _;
        use glint_core::usage::Asked;
        // Begun here and not on core's threads, which may take up two maps of a tab in the other order: the one asked for
        // last is the one wanted.
        let state = self.app.try_state::<glint_core::AppState>();
        let run = state.map(|state| glint_core::usage::begin(&state, &ask.lane));
        // The folder's own path, so one whose name a `String` can't hold is measured too.
        let path = ask.folder.to_path_buf();
        core_bridge::call(async move {
            let run = run.ok_or_else(|| CallError::Failed(t!("Glint's engine isn't ready yet").to_string()))?;
            let asked = Asked {
                depth: ask.depth,
                max_items: ask.items,
                since: ask.since,
                sized_by: ask.sized_by,
            };
            let measured = glint_core::usage::disk_usage(run, path, asked).await;
            map_of(measured.map_err(CallError::new)?)
        })
    }

    fn cancel(&self, lane: &str) {
        use glint_core::host::Manager as _;
        if let Some(state) = self.app.try_state::<glint_core::AppState>() {
            // Ending the run kills pdu's process: not on the UI thread.
            let stop = glint_core::usage::cancel_disk_usage(&state, lane);
            glint_core::host::async_runtime::spawn_blocking(stop);
        }
    }

    fn missing(&self, paths: Vec<String>) -> Fut<Vec<String>> {
        let running = glint_core::host::async_runtime::spawn_blocking(move || glint_core::fsx::gone(paths));
        Box::pin(async move {
            match gone_of(running.await) {
                Ok(gone) => gone,
                Err(why) => {
                    glint_core::crash::note(format_args!("{why}"));
                    // Nothing is known to be gone, so the map keeps its items.
                    Vec::new()
                }
            }
        })
    }
}

/// What a stat task's answer means: the paths gone, or why nothing was checked, which is not the same as nothing
/// being gone.
///
/// # Errors
///
/// When the task gave no answer: it panicked or was stopped.
pub(super) fn gone_of(statted: Result<Vec<String>, JoinError>) -> Result<Vec<String>, String> {
    statted.map_err(|error| format!("couldn't check which map items are gone: {error}"))
}

/// For an app whose core isn't up: every map fails with that reason.
pub struct NoCore;

impl Source for NoCore {
    fn measure(&self, _: Ask) -> Fut<Result<UsageMap, CallError>> {
        Box::pin(async { Err(CallError::Failed(t!("Glint's engine isn't running").to_string())) })
    }

    fn cancel(&self, _: &str) {}

    fn missing(&self, _: Vec<String>) -> Fut<Vec<String>> {
        Box::pin(async { Vec::new() })
    }
}

/// Ids for the maps shown, which only have to differ from each other, so one per process serves every window.
static NEXT_SHOWN: AtomicU64 = AtomicU64::new(1);

/// A map with its items as file-list entries, made once per map, in node order (the folder mapped first). The
/// selection, the keys and the menus work on these.
pub struct Shown {
    /// Tells one map from another (the paint plan is made again when it changes).
    pub id: u64,
    /// The folder mapped, as it was asked for. The map names it and its items by text.
    pub folder: Location,
    pub map: UsageMap,
    pub entries: Vec<FileEntry>,
    by_path: HashMap<String, usize>,
}

impl Shown {
    /// Makes the entries and the path index for `map`, the map of `folder`. Meant for a background thread: a big
    /// map has twenty thousand nodes.
    pub fn new(folder: Location, map: UsageMap) -> Self {
        let entries = usage_entries(&map);
        let by_path = map.paths.iter().enumerate().map(|(i, p)| (p.clone(), i)).collect();
        Self {
            id: NEXT_SHOWN.fetch_add(1, Ordering::Relaxed),
            folder,
            map,
            entries,
            by_path,
        }
    }

    /// The node at `path`, if the map has it. The map names its items by text.
    pub fn node_of(&self, path: impl AsRef<Path>) -> Option<usize> {
        self.by_path.get(path.as_ref().to_str()?).copied()
    }

    /// The node's entry (a file or folder as the list would show it).
    #[must_use]
    pub fn entry(&self, node: usize) -> Option<&FileEntry> {
        self.entries.get(node)
    }
}

/// How soon a map is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pace {
    /// In a moment: the index or an archive's list answers.
    Quick,
    /// It takes its time: the disk is measured, or the index still reads what the drive's files take up.
    Slow,
}

impl Pace {
    /// How soon `engine` is expected to have a map.
    const fn of(engine: UsageEngine) -> Self {
        if engine.reads_the_disk() {
            Pace::Slow
        } else {
            Pace::Quick
        }
    }
}

/// A tab's disk-usage map, from the index or measured on the disk.
#[derive(Clone)]
pub struct Run {
    /// Which request this is: an answer for an older one is dropped.
    pub id: u64,
    /// The folder being mapped.
    pub folder: Location,
    /// The sizes its map goes by.
    pub sized_by: SizedBy,
    /// The latest map: this folder's once it arrives, until then the one shown before, if any.
    pub shown: Option<Arc<Shown>>,
    pub running: bool,
    /// Who answers (while running, who's expected to).
    pub engine: UsageEngine,
    /// While running: whether it is said to take its time, with a way to stop it.
    pub pace: Pace,
    /// Why the last map failed ("" for none, and for Stop).
    pub error: String,
    /// When the click or key that asked for it happened.
    pub started: Instant,
    /// From that click to the map on screen; None until it's drawn.
    pub shown_in: Option<Duration>,
    /// The map shown is this folder's part of an earlier map, while the folder is measured.
    pub preview: bool,
    /// The person pressed Stop: a change in the folder doesn't measure it again.
    pub stopped: bool,
}

impl Run {
    /// The map when it's this run's own (not an earlier one shown meanwhile).
    #[must_use]
    pub fn current(&self) -> Option<&Arc<Shown>> {
        self.shown.as_ref().filter(|shown| self.is_of(shown))
    }

    /// Whether `shown` is a map of this run's folder, by the sizes this run's map goes by.
    #[must_use]
    pub fn is_of(&self, shown: &Shown) -> bool {
        shown.folder.same(&self.folder) && shown.map.sized_by == self.sized_by
    }
}

/// What the model tells the window about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UsageEvent {
    /// A tab started or stopped showing its map.
    Toggled { tab: TabId, on: bool },
}

/// The tabs that show their folder as a map, and their maps. One lives in a global ([`shared`]).
pub struct Usage {
    source: Rc<dyn Source>,
    runs: HashMap<TabId, Run>,
    /// The last maps measured on the disk, oldest first: going back to one shows it again instead of measuring it again (F5
    /// does). Index maps are always asked for afresh; they take milliseconds.
    measured: Vec<Arc<Shown>>,
    /// The sizes chosen for the maps, which count where what is taken up on the disk is said ([`Usage::wanted`]).
    chosen: SizedBy,
    /// The maps that the index service running is too old for, as it answered: they are expected to be measured until one
    /// comes from the index.
    too_old_for: HashSet<SizedBy>,
    seq: u64,
    /// The one-second waits before an index map is made again.
    timers: HashMap<TabId, Task<()>>,
    /// What was selected last in each map (what a delete takes away needs finding, the selection is gone by then).
    last_selected: HashMap<TabId, Vec<String>>,
    /// How long after a re-read the index map is made again (a test shortens it).
    remap_after: Duration,
    _subscription: Subscription,
}

impl EventEmitter<UsageEvent> for Usage {}

impl Usage {
    /// A model that maps through `source` and follows the explorer's tabs.
    pub fn new(source: Rc<dyn Source>, cx: &mut Context<Self>) -> Self {
        let explorer = explorer(cx);
        // A map follows its tab: a folder opened is mapped, one read again is mapped again shortly, and a tab
        // closed takes its map along.
        let subscription = cx.subscribe(&explorer, |this, _, event: &ExplorerEvent, cx| match event {
            ExplorerEvent::ListingChanged { tab, .. } => this.listing_changed(*tab, cx),
            ExplorerEvent::TabClosed { tab, .. } => this.forget(*tab, cx),
            ExplorerEvent::TabsChanged => {
                this.forget_closed(cx);
                this.follow_choice(cx);
            }
            ExplorerEvent::SelectionChanged(tab) => this.note_selection(*tab, cx),
            ExplorerEvent::TabChanged(tab) => this.hand_rename_to_list(*tab, cx),
            _ => {}
        });
        Self {
            source,
            runs: HashMap::new(),
            measured: Vec::new(),
            chosen: SizedBy::default(),
            too_old_for: HashSet::new(),
            seq: 0,
            timers: HashMap::new(),
            last_selected: HashMap::new(),
            remap_after: REMAP_AFTER,
            _subscription: subscription,
        }
    }

    /// Changes how long after a re-read an index map is made again.
    #[cfg(test)]
    pub fn set_remap_after(&mut self, after: Duration) {
        self.remap_after = after;
    }

    /// The tab's run, if it shows its map.
    #[must_use]
    pub fn run(&self, tab: TabId) -> Option<&Run> {
        self.runs.get(&tab)
    }

    /// Whether a tab shows its disk-usage map.
    #[must_use]
    pub fn shows(&self, tab: TabId) -> bool {
        self.runs.contains_key(&tab)
    }

    /// The measured maps kept to show again, oldest first.
    #[cfg(test)]
    #[must_use]
    pub fn measured(&self) -> &[Arc<Shown>] {
        &self.measured
    }

    /// Whether a tab's map can go by what is taken up on the disk: Settings has that said, and it can be told there.
    #[must_use]
    pub fn has_choice(tab: TabId, cx: &App) -> bool {
        let settings = state::settings(cx);
        let explorer = explorer(cx);
        explorer.read(cx).tab(tab).is_some_and(|tab| tab.says_on_disk(settings))
    }

    /// The sizes a tab's map is to go by: the ones chosen, where there is a choice.
    fn wanted(&self, tab: TabId, cx: &App) -> SizedBy {
        if Self::has_choice(tab, cx) {
            self.chosen
        } else {
            SizedBy::Length
        }
    }

    /// Has the maps go by `sizes`: those on screen now, the others once their tab is.
    pub fn choose(&mut self, sizes: SizedBy, cx: &mut Context<Self>) {
        self.chosen = sizes;
        self.follow_choice(cx);
    }

    /// Maps the folders on screen again whose maps go by other sizes than they are to.
    fn follow_choice(&mut self, cx: &mut Context<Self>) {
        let tabs = explorer(cx).read(cx).visible_tabs();
        for tab in tabs {
            let Some(run) = self.runs.get(&tab) else { continue };
            let folder = run.folder.clone();
            let is_open = |tab: &crate::explorer::Tab| tab.location.same(&folder);
            // A folder on its way is mapped once it is listed.
            if run.sized_by != self.wanted(tab, cx) && explorer(cx).read(cx).tab(tab).is_some_and(is_open) {
                self.map_folder(tab, &folder, false, cx);
            }
        }
    }

    /// Shows a tab's folder as a disk-usage map (`on`), or as a list again.
    pub fn set(&mut self, tab: TabId, on: bool, cx: &mut Context<Self>) {
        if !on || self.runs.contains_key(&tab) {
            if !on && self.runs.contains_key(&tab) {
                self.stop(tab, cx);
                self.remove(tab, cx);
            }
            return;
        }
        let explorer = explorer(cx);
        let Some(folder) = explorer.read(cx).tab(tab).map(|t| t.location.clone()) else {
            return;
        };
        // A name being edited is the list's.
        if explorer.read(cx).tab(tab).is_some_and(|t| t.renaming.is_some()) {
            explorer.update(cx, |e, cx| e.cancel_rename_in(tab, cx));
        }
        self.runs.insert(
            tab,
            Run {
                id: 0,
                folder: folder.clone(),
                sized_by: self.wanted(tab, cx),
                shown: None,
                running: false,
                engine: UsageEngine::Pdu,
                pace: Pace::Quick,
                error: String::new(),
                started: Instant::now(),
                shown_in: None,
                preview: false,
                stopped: false,
            },
        );
        cx.emit(UsageEvent::Toggled { tab, on: true });
        cx.notify();
        if folder.is_folder_path() {
            self.map_folder(tab, &folder, false, cx);
        }
    }

    /// The command bar's and the palette's Disk usage: map or list.
    pub fn toggle(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let on = !self.runs.contains_key(&tab);
        self.set(tab, on, cx);
    }

    /// Takes the tab's run away and tells the window.
    fn remove(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.timers.remove(&tab);
        self.last_selected.remove(&tab);
        if self.runs.remove(&tab).is_some() {
            cx.emit(UsageEvent::Toggled { tab, on: false });
            cx.notify();
        }
    }

    /// A tab closed: its map goes, and pdu stops if it was measuring.
    fn forget(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.runs.contains_key(&tab) {
            self.stop(tab, cx);
            self.remove(tab, cx);
        }
    }

    /// Tabs came and went: the maps of tabs that are gone go too.
    fn forget_closed(&mut self, cx: &mut Context<Self>) {
        let explorer = explorer(cx);
        let gone: Vec<TabId> = self
            .runs
            .keys()
            .copied()
            .filter(|tab| explorer.read(cx).tab(*tab).is_none())
            .collect();
        for tab in gone {
            self.forget(tab, cx);
        }
    }

    /// Maps `folder` in a tab that shows its map: from the index when it has the folder, else as measured on the disk.
    /// `again` measures a folder that was measured before instead of showing that map.
    pub fn map_folder(&mut self, tab: TabId, folder: &Location, again: bool, cx: &mut Context<Self>) {
        self.timers.remove(&tab);
        let Some(before) = self.runs.get(&tab).cloned() else {
            return;
        };
        // Nor a server's list of shares, which is no folder to measure.
        if !folder.is_folder_path() || folder.is_on_device() || folder.keeper().is_some() {
            self.leave_for(tab, folder);
            return;
        }
        self.seq += 1;
        let id = self.seq;
        let sized_by = self.wanted(tab, cx);
        // A folder in an archive is mapped from the archive's own list of entries, at once.
        let engine = self.expected_engine(tab, folder, sized_by, cx);
        let mut run = Run {
            id,
            folder: folder.clone(),
            sized_by,
            shown: before.shown.clone(),
            running: true,
            engine,
            pace: Pace::of(engine),
            error: String::new(),
            started: Instant::now(),
            shown_in: None,
            preview: false,
            stopped: false,
        };
        if engine.reads_the_disk() {
            let known = (!again).then(|| self.known_map(folder, sized_by)).flatten();
            if let Some(known) = known {
                // Nothing is measured in place of the folder left, so that one is stopped here.
                self.leave_for(tab, folder);
                run.shown = Some(known);
                run.running = false;
                self.runs.insert(tab, run);
                cx.notify();
                return;
            }
            self.show_part_of_known_map(tab, id, folder, sized_by, cx);
        } else if sized_by == SizedBy::Disk {
            Self::say_when_slow(tab, id, cx);
        }
        self.runs.insert(tab, run);
        cx.notify();

        // The index tells what grew too, for the Growth colors (it costs it a millisecond or two). Its marks are by size.
        let growth_days = f64::from(state::settings(cx).growth_days);
        let by_size = sized_by == SizedBy::Length;
        let ask = Ask {
            folder: folder.clone(),
            depth: DEPTH,
            items: ITEMS,
            lane: tab.to_string(),
            since: by_size.then(|| glint_model::num::nearest_f64(now_ms()) - growth_days * 86_400_000.0),
            sized_by,
        };
        let measuring = self.source.measure(ask);
        let folder = folder.clone();
        cx.spawn(async move |this, cx| {
            let answer = measuring.await;
            let built = match answer {
                Ok(map) => Ok(cx
                    .background_executor()
                    .spawn(async move { Shown::new(folder, map) })
                    .await),
                Err(reason) => Err(reason),
            };
            this.update(cx, |this, cx| this.arrived(tab, id, built, cx)).ok();
        })
        .detach();
    }

    /// Says of the map `id` that it takes its time, if it isn't there in a moment: the index answers in milliseconds, unless it
    /// still has to read what the drive's files take up.
    fn say_when_slow(tab: TabId, id: u64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PATIENCE).await;
            this.update(cx, |this, cx| {
                if let Some(run) = this.runs.get_mut(&tab).filter(|run| run.id == id && run.running) {
                    run.pace = Pace::Slow;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Who is expected to answer for a map of `folder` in `tab`, by the sizes it is to go by.
    fn expected_engine(&self, tab: TabId, folder: &Location, sized_by: SizedBy, cx: &App) -> UsageEngine {
        let explorer = explorer(cx);
        let explorer = explorer.read(cx);
        if let Some(archive) = explorer.tab(tab).and_then(|t| t.archive()) {
            return UsageEngine::Archive(archive.format);
        }
        let indexed = explorer.indexed_location(folder);
        if indexed && !self.too_old_for.contains(&sized_by) {
            UsageEngine::Index
        } else {
            UsageEngine::without_index(sized_by)
        }
    }

    /// The measured map kept for `folder` by these sizes, if there is one.
    fn known_map(&self, folder: &Location, sized_by: SizedBy) -> Option<Arc<Shown>> {
        let is_it = |shown: &&Arc<Shown>| shown.folder.same(folder) && shown.map.sized_by == sized_by;
        self.measured.iter().rev().find(is_it).cloned()
    }

    /// Shows `folder`'s part of a map on hand while the folder is measured: the map the tab shows, or one of the last
    /// measured. The cutting happens on a background thread.
    fn show_part_of_known_map(
        &self,
        tab: TabId,
        id: u64,
        folder: &Location,
        sized_by: SizedBy,
        cx: &mut Context<Self>,
    ) {
        let current = self.runs.get(&tab).and_then(|run| run.shown.clone());
        let candidates = current.into_iter().chain(self.measured.iter().rev().cloned());
        let candidates: Vec<Arc<Shown>> = candidates.filter(|shown| shown.map.sized_by == sized_by).collect();
        if candidates.is_empty() {
            return;
        }
        // A map names its items by text, so the folder is looked for by its text.
        let wanted = folder.text().to_lowercase();
        let folder = folder.clone();
        cx.spawn(async move |this, cx| {
            let part = cx
                .background_executor()
                .spawn(async move {
                    candidates.iter().find_map(|shown| {
                        let map = &shown.map;
                        let node = map.paths.iter().position(|p| p.to_lowercase() == wanted)?;
                        if node == 0 || map.end.get(node) <= map.first.get(node) {
                            return None;
                        }
                        sub_usage(map, node).map(|part| Shown::new(folder.clone(), part))
                    })
                })
                .await;
            let Some(part) = part else { return };
            this.update(cx, |this, cx| {
                // Only while the same request is still waiting for its own map.
                if let Some(run) = this.runs.get_mut(&tab).filter(|r| r.id == id && r.running) {
                    run.shown = Some(Arc::new(part));
                    run.preview = true;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// The map (or why not) for request `id` came back.
    fn arrived(&mut self, tab: TabId, id: u64, built: Result<Shown, CallError>, cx: &mut Context<Self>) {
        if self.runs.get(&tab).is_none_or(|run| run.id != id) {
            return;
        }
        match built {
            Ok(shown) => {
                let shown = Arc::new(shown);
                let sized_by = shown.map.sized_by;
                if shown.map.service_too_old {
                    self.too_old_for.insert(sized_by);
                } else {
                    self.too_old_for.remove(&sized_by);
                }
                if shown.map.engine.reads_the_disk() {
                    self.remember(shown.clone());
                }
                if let Some(run) = self.runs.get_mut(&tab) {
                    run.engine = shown.map.engine;
                    run.sized_by = sized_by;
                    run.shown = Some(shown);
                    run.running = false;
                    run.preview = false;
                    run.error.clear();
                }
            }
            Err(reason) => {
                if let Some(run) = self.runs.get_mut(&tab) {
                    run.running = false;
                    // Stop is not a failure.
                    run.error = match reason {
                        CallError::Cancelled => String::new(),
                        CallError::Failed(reason) => reason,
                    };
                }
            }
        }
        cx.notify();
    }

    /// Keeps a measured map to show again (`remember`): the four most recent, one per folder and the sizes it goes by.
    pub(super) fn remember(&mut self, shown: Arc<Shown>) {
        let sized_by = shown.map.sized_by;
        self.measured
            .retain(|kept| kept.map.sized_by != sized_by || !kept.folder.same(&shown.folder));
        self.measured.push(shown);
        if self.measured.len() > KEEP_MEASURED {
            self.measured.remove(0);
        }
    }

    /// F5 on a map: reads the folder again and maps it again (measures it again when it was measured).
    pub fn refresh(tab: TabId, cx: &mut Context<Self>) {
        let explorer = explorer(cx);
        let reload = explorer.update(cx, |e, cx| e.reload(Some(tab), cx));
        cx.spawn(async move |this, cx| {
            reload.await;
            this.update(cx, |this, cx| {
                let folder = explorer.read(cx).tab(tab).map(|t| t.location.clone());
                if let Some(folder) = folder.filter(Location::is_folder_path) {
                    this.map_folder(tab, &folder, true, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Stops a tab's map that is still being made, until the person asks for it again or goes to another folder.
    pub fn stop(&mut self, tab: TabId, _cx: &mut Context<Self>) {
        self.timers.remove(&tab);
        if let Some(run) = self.runs.get_mut(&tab).filter(|run| run.running) {
            run.stopped = true;
            self.source.cancel(&tab.to_string());
        }
    }

    /// [`Usage::stop`] for every tab: the window is put away, where nobody sees the maps.
    pub fn stop_all(&mut self, cx: &mut Context<Self>) {
        let measuring = self.runs.iter().filter(|(_, run)| run.running);
        let tabs: Vec<TabId> = measuring.map(|(tab, _)| *tab).collect();
        for tab in tabs {
            self.stop(tab, cx);
        }
    }

    /// Stops what is still measured for the folder a tab left for `place`. Going back there measures it again.
    fn leave_for(&mut self, tab: TabId, place: &Location) {
        self.timers.remove(&tab);
        if let Some(run) = self.runs.get_mut(&tab).filter(|run| run.running) {
            run.running = false;
            run.folder = place.clone();
            self.source.cancel(&tab.to_string());
        }
    }

    /// Called once a map is drawn, to time it from the click; not for a part of an earlier map shown meanwhile.
    pub fn mark_shown(&mut self, tab: TabId, id: u64, cx: &mut Context<Self>) {
        let Some(run) = self.runs.get_mut(&tab) else { return };
        if run.id == id && !run.running && run.shown_in.is_none() {
            run.shown_in = Some(run.started.elapsed());
            cx.notify();
        }
    }

    /// The tab's folder was listed (or listed again): a folder opened is mapped, one read again is mapped
    /// again shortly.
    fn listing_changed(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let _span = crate::perf::span("usage listing");
        let Some(run) = self.runs.get(&tab) else { return };
        let explorer = explorer(cx);
        let Some((folder, has_listing)) = explorer
            .read(cx)
            .tab(tab)
            .map(|t| (t.location.clone(), t.listing.is_some()))
        else {
            return;
        };
        if !has_listing {
            self.leave_for(tab, &folder);
            return;
        }
        let is_new = !folder.same(&run.folder) || run.sized_by != self.wanted(tab, cx);
        if is_new || (run.shown.is_none() && !run.running && !run.stopped) {
            self.map_folder(tab, &folder, false, cx);
        } else {
            self.drop_gone(tab, cx);
            self.remap_soon(tab, cx);
        }
    }

    /// After the tab's folder was read again (it changed, or files were pasted or deleted), maps it again from
    /// the index once the index has the change. A measured map stays as it is until F5.
    fn remap_soon(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let after = self.remap_after;
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            this.update(cx, |this, cx| {
                this.timers.remove(&tab);
                let Some(run) = this.runs.get(&tab) else { return };
                let folder = explorer(cx).read(cx).tab(tab).map(|t| t.location.clone());
                let is_quick = run.shown.as_ref().is_some_and(|s| !s.map.engine.reads_the_disk());
                if let Some(folder) = folder.filter(|f| !run.running && is_quick && run.folder.same(f)) {
                    this.map_folder(tab, &folder, false, cx);
                }
            })
            .ok();
        });
        self.timers.insert(tab, timer);
    }

    /// Remembers what is selected in the map: after a delete the selection is gone with the items.
    fn note_selection(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(run) = self.runs.get(&tab) else { return };
        let Some(shown) = run.shown.clone() else { return };
        let selected: Vec<String> = explorer(cx)
            .read(cx)
            .tab(tab)
            .map(|t| {
                t.selection
                    .iter()
                    .filter_map(|p| shown.node_of(p).and_then(|node| shown.map.paths.get(node).cloned()))
                    .collect()
            })
            .unwrap_or_default();
        if !selected.is_empty() {
            self.last_selected.insert(tab, selected);
        }
    }

    /// Takes the items that were selected and are gone now (deleted, moved away) off the tab's maps at once.
    fn drop_gone(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(run) = self.runs.get(&tab) else { return };
        let Some(shown) = run.shown.clone() else { return };
        let in_map: Vec<String> = self
            .last_selected
            .remove(&tab)
            .unwrap_or_default()
            .into_iter()
            .filter(|p| shown.node_of(p).is_some())
            .collect();
        if in_map.is_empty() {
            return;
        }
        let id = run.id;
        let asking = self.source.missing(in_map);
        let measured = self.measured.clone();
        cx.spawn(async move |this, cx| {
            let gone: HashSet<String> = asking.await.into_iter().collect();
            if gone.is_empty() {
                return;
            }
            let (now, kept) = cx
                .background_executor()
                .spawn(async move {
                    let cut = |known: &Arc<Shown>| match prune_usage(&known.map, &gone) {
                        std::borrow::Cow::Borrowed(_) => known.clone(),
                        std::borrow::Cow::Owned(map) => Arc::new(Shown::new(known.folder.clone(), map)),
                    };
                    (cut(&shown), measured.iter().map(cut).collect::<Vec<_>>())
                })
                .await;
            this.update(cx, |this, cx| {
                this.measured = kept;
                if let Some(run) = this.runs.get_mut(&tab).filter(|r| r.id == id) {
                    run.shown = Some(now);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Names are edited in the list: Rename (F2 or the menu) hands over to it, in the item's own folder.
    fn hand_rename_to_list(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(run) = self.runs.get(&tab) else { return };
        let explorer = explorer(cx);
        let Some(renaming) = explorer.read(cx).tab(tab).and_then(|t| t.renaming.clone()) else {
            return;
        };
        let folder = Location::from_path(renaming.as_path()).parent();
        let same_folder = folder.same(&run.folder);
        self.set(tab, false, cx);
        if same_folder {
            return;
        }
        let navigation = explorer.update(cx, |e, cx| {
            e.navigate_task(
                folder,
                NavOptions {
                    select: Some(vec![renaming.clone()]),
                    tab: Some(tab),
                    ..Default::default()
                },
                cx,
            )
        });
        cx.spawn(async move |_, cx| {
            if navigation.await {
                explorer.update(cx, |e, cx| e.begin_rename(Some(&renaming), cx));
            }
        })
        .detach();
    }
}

/// The shared model, in a GPUI `Global`.
struct SharedUsage(Entity<Usage>);

impl Global for SharedUsage {}

/// Makes the shared model, mapping through glint-core. Call after `core_bridge::init` and `explorer::init`.
pub fn init(cx: &mut App) {
    let source: Rc<dyn Source> = match cx.try_global::<core_bridge::Core>() {
        Some(core) => Rc::new(CoreUsage::new(core.app.clone())),
        None => Rc::new(NoCore),
    };
    init_with(cx, source);
}

/// [`init`] with a source of your own (tests, tools).
pub fn init_with(cx: &mut App, source: Rc<dyn Source>) {
    let usage = cx.new(|cx| Usage::new(source, cx));
    cx.set_global(SharedUsage(usage));
}

/// The shared model, made on first use if [`init`] has not run.
pub fn shared(cx: &mut App) -> Entity<Usage> {
    if cx.try_global::<SharedUsage>().is_none() {
        init(cx);
    }
    cx.global::<SharedUsage>().0.clone()
}

/// The shared model, if it exists.
pub fn try_shared(cx: &App) -> Option<Entity<Usage>> {
    cx.try_global::<SharedUsage>().map(|shared| shared.0.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::i18n::{Language, speaking};

    /// Without Glint's engine, a map fails with the interface's words.
    #[test]
    fn a_map_without_the_engine_says_why_in_the_interfaces_language() {
        let ask = Ask {
            folder: Location::parse("C:\\data"),
            depth: 1,
            items: 10,
            lane: "0".into(),
            since: None,
            sized_by: SizedBy::Length,
        };
        let failed = speaking(Language::Pseudo, || {
            glint_core::host::async_runtime::block_on(NoCore.measure(ask))
        });
        let Err(CallError::Failed(reason)) = failed else {
            panic!("a map without the engine fails, not {failed:?}");
        };
        assert!(reason.starts_with('[') && reason.ends_with(']'), "{reason}");
    }
}
