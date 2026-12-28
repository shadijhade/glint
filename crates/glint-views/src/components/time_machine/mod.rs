//! Live Folder Time-Machine Scrubber: Windows shadow copies (VSS) and NTFS USN journal activity in one scrubber.
//!
//! State is per tab in [`TimeMachineModel`], made lazily, with no background work while hidden; closing the view
//! clears the cached moments and diff entries. The sources are asked at once and each one's stops arrive as found,
//! so the rail grows without reshuffling and the selected stop stays. A tab keeps the last stops it read
//! (`cache::ScrubCache`) and reads the ones either side ahead of time. The rail (`rail`) is the timeline: ticks
//! by source, a sparkline of how crowded the history is, and a playhead that snaps to stops.

mod cache;
mod draw;
mod look;
mod rail;
mod source;
#[cfg(test)]
mod tests;
mod view;

use crate::components::panel_header::{Header, panel_header, tool_button};
use crate::core_bridge;
use crate::explorer::{ExplorerEvent, Tab, TabId, explorer};
use crate::kit::prelude::*;
use crate::platform::haptics::{self, HapticCue};
use crate::unheard::{Unheard, unheard};
use crate::{i18n, state, t, theme};
use cache::{Key, ScrubCache};
use glint_model::format::{format_count, format_date, format_size};
use glint_model::paths::{into_text, is_device_path, is_folder_path, join_path, same_path};
use glint_model::time_machine::{
    EntryDelta, Moment, MomentSource, RestoreSource, TimeEntry, merge_moments, summarize_entries,
};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle, Global, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, Pixels, Render, ScrollStrategy, Subscription, Task, UniformListScrollHandle,
    Window, canvas, relative, uniform_list,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::ops::{ControlFlow, Range};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

pub use source::{MomentsSink, Source, TimeError};

/// How long a drag of the playhead waits, after the last stop it crossed, before reading that stop. Crossing
/// ten stops in a sweep reads the one the sweep ends on, not ten.
const DRAG_SETTLE: Duration = Duration::from_millis(90);

/// Which entries the scrubber table displays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterKind {
    All,
    ChangesOnly,
    Deleted,
}

/// What a tab is still waiting for.
#[derive(Clone, Copy, Debug)]
struct Loading {
    /// The stops of the rail.
    moments: bool,
    /// The entries of the stop shown.
    entries: bool,
}

#[derive(Clone, Debug)]
struct TabState {
    folder: String,
    /// Some source has not answered yet.
    loading: Loading,
    error: Option<Arc<TimeError>>,
    /// Chronological moments ordered oldest -> newest so scrubbing right advances toward today.
    moments: Arc<Vec<Moment>>,
    /// Index into `moments` of the stop shown. Meaningful once `started`.
    selected: usize,
    /// A stop has been selected (the first one to arrive is, unless the filter hides it).
    started: bool,
    /// The stop's read is waiting out [`DRAG_SETTLE`].
    deferred: bool,
    entries: Arc<Vec<TimeEntry>>,
    /// The row the keyboard is on (index into `entries`), for Space.
    row: Option<usize>,
    filter: FilterKind,
    /// Only the stops of this source are on the rail (and stepped through), when set.
    source_filter: Option<MomentSource>,
    moments_serial: u64,
    inspect_serial: u64,
    /// Reads the stops from the sources. Dropping the state (another folder, Time Machine turned off, the tab closed)
    /// drops it, and the sources still at work are told nobody listens. The copies a frame draws from share it.
    _reading: Rc<Task<()>>,
}

impl TabState {
    fn new(folder: String, reading: Task<()>) -> Self {
        Self {
            folder,
            loading: Loading {
                moments: true,
                entries: false,
            },
            error: None,
            moments: Arc::default(),
            selected: 0,
            started: false,
            deferred: false,
            entries: Arc::default(),
            row: None,
            filter: FilterKind::All,
            source_filter: None,
            moments_serial: 0,
            inspect_serial: 0,
            _reading: Rc::new(reading),
        }
    }

    fn selected_moment(&self) -> Option<&Moment> {
        self.started.then(|| self.moments.get(self.selected)).flatten()
    }

    /// Indexes into `moments` of the stops the rail shows, oldest first.
    fn visible(&self) -> Vec<usize> {
        self.moments
            .iter()
            .enumerate()
            .filter(|(_, m)| self.source_filter.is_none_or(|s| m.kind.source() == s))
            .map(|(i, _)| i)
            .collect()
    }

    /// The sources that have stops, in the chips' order.
    fn sources_present(&self) -> Vec<MomentSource> {
        rail::SOURCES
            .into_iter()
            .filter(|s| self.moments.iter().any(|m| m.kind.source() == *s))
            .collect()
    }

    fn filtered_entries(&self) -> Vec<usize> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| match self.filter {
                FilterKind::All => Some(i),
                FilterKind::ChangesOnly => (!matches!(e.delta, EntryDelta::Unchanged)).then_some(i),
                FilterKind::Deleted => matches!(e.delta, EntryDelta::Deleted).then_some(i),
            })
            .collect()
    }
}

#[cfg(test)]
thread_local! {
    /// How many haptic detents were asked for on this thread (tests can't feel them).
    static DETENTS: Cell<usize> = const { Cell::new(0) };
}

/// One tick of the touchpad's haptic motor: the playhead crossed a stop.
fn detent(cx: &App) {
    #[cfg(test)]
    DETENTS.with(|detents| detents.set(detents.get() + 1));
    haptics::trigger(
        HapticCue::ZoomDetent,
        state::try_settings(cx).is_none_or(|s| s.app.haptics),
    );
}

/// What the streaming read of a folder's moments hands the model.
enum Feed {
    Batch(Vec<Moment>),
    Done(Result<(), TimeError>),
}

/// Shared per-tab state for the Time-Machine Scrubber.
pub struct TimeMachineModel {
    source: Source,
    tabs: HashMap<TabId, TabState>,
    /// What each tab read lately, and what is being read ahead.
    caches: HashMap<TabId, ScrubCache>,
    shown: HashSet<TabId>,
    serial: u64,
    _sub: Subscription,
}

/// Whether anything can keep what was in `path` before: it is a folder, and not on a phone.
fn has_past(path: &str) -> bool {
    is_folder_path(path) && !is_device_path(path)
}

impl TimeMachineModel {
    fn new(source: Source, cx: &mut Context<Self>) -> Self {
        let exp = explorer(cx);
        let sub = cx.subscribe(&exp, |this, exp, ev: &ExplorerEvent, cx| match ev {
            ExplorerEvent::TabClosed { tab, .. } => {
                let removed = this.shown.remove(tab);
                let dropped = this.tabs.remove(tab).is_some();
                this.caches.remove(tab);
                if removed || dropped {
                    cx.notify();
                }
            }
            ExplorerEvent::TabChanged(tab) if this.shown.contains(tab) => {
                // Time Machine keeps the folder as text.
                let Some(path) = exp.read(cx).tab(*tab).map(|t| t.location.text().into_owned()) else {
                    return;
                };
                let changed = this.tabs.get(tab).is_none_or(|state| !same_path(&state.folder, &path));
                if changed {
                    if has_past(&path) {
                        this.load_folder(*tab, path, cx);
                    } else {
                        this.shown.remove(tab);
                        this.tabs.remove(tab);
                        this.caches.remove(tab);
                        cx.notify();
                    }
                }
            }
            _ => {}
        });
        Self {
            source,
            tabs: HashMap::new(),
            caches: HashMap::new(),
            shown: HashSet::new(),
            serial: 0,
            _sub: sub,
        }
    }

    fn next_serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }

    /// Whether `tab` has Time Machine turned on.
    #[must_use]
    pub fn shows(&self, tab: TabId) -> bool {
        self.shown.contains(&tab)
    }

    /// Turns Time Machine on for `tab` in `folder` (none when the tab is gone, and nothing is shown).
    pub fn show(&mut self, tab: TabId, folder: Option<String>, cx: &mut Context<Self>) {
        let Some(folder) = folder.filter(|p| has_past(p)) else {
            return;
        };
        self.shown.insert(tab);
        self.load_folder(tab, folder, cx);
    }

    /// Turns Time Machine off for `tab`, dropping its cached moments and entries.
    pub fn hide(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let removed = self.shown.remove(&tab);
        let dropped = self.tabs.remove(&tab).is_some();
        self.caches.remove(&tab);
        if removed || dropped {
            cx.notify();
        }
    }

    /// Toggles Time Machine for `tab`, in `folder` when it is turned on.
    pub fn toggle(&mut self, tab: TabId, folder: Option<String>, cx: &mut Context<Self>) {
        if self.shows(tab) {
            self.hide(tab, cx);
        } else {
            self.show(tab, folder, cx);
        }
    }

    fn load_folder(&mut self, tab: TabId, folder: String, cx: &mut Context<Self>) {
        let serial = self.next_serial();
        let reading = self.read_moments(tab, serial, folder.clone(), cx);
        let mut state = TabState::new(folder, reading);
        // The filters stay with the tab while it lives, whatever folder it goes to.
        if let Some(old) = self.tabs.get(&tab) {
            state.filter = old.filter;
            state.source_filter = old.source_filter;
        }
        state.moments_serial = serial;
        self.tabs.insert(tab, state);
        self.caches.insert(tab, ScrubCache::default());
        cx.notify();
    }

    /// Asks every source for the stops of `folder` at once; what each finds comes through a channel, in whatever
    /// order. The task that reads it holds the channel's end: once the task is dropped, the sink answers the sources
    /// that nobody listens.
    fn read_moments(&self, tab: TabId, serial: u64, folder: String, cx: &mut Context<Self>) -> Task<()> {
        let (tx, rx) = async_channel::unbounded::<Feed>();
        let sink: MomentsSink = {
            let tx = tx.clone();
            Arc::new(move |batch| {
                if tx.try_send(Feed::Batch(batch)).is_ok() {
                    ControlFlow::Continue(())
                } else {
                    ControlFlow::Break(())
                }
            })
        };
        let fetch = (self.source.moments)(folder, sink);
        let fetching = cx.background_spawn(async move {
            let res = fetch.await;
            // Refused only when nobody listens any more, and then nobody is waiting for the end either.
            unheard(tx.try_send(Feed::Done(res)), Unheard::Left);
        });
        cx.spawn(async move |this, cx| {
            let _fetching = fetching;
            while let Ok(feed) = rx.recv().await {
                let more = this
                    .update(cx, |this, cx| this.on_feed(tab, serial, feed, cx))
                    .unwrap_or(false);
                if !more {
                    break;
                }
            }
        })
    }

    /// One thing the sources found. Returns whether the read is still wanted.
    fn on_feed(&mut self, tab: TabId, serial: u64, feed: Feed, cx: &mut Context<Self>) -> bool {
        if !self.shown.contains(&tab) || self.tabs.get(&tab).is_none_or(|s| s.moments_serial != serial) {
            return false;
        }
        match feed {
            Feed::Batch(batch) => self.add_moments(tab, batch, cx),
            Feed::Done(res) => {
                let mut start = None;
                if let Some(state) = self.tabs.get_mut(&tab) {
                    state.loading.moments = false;
                    if state.moments.is_empty() {
                        state.entries = Arc::default();
                        if let Err(err) = res {
                            state.error = Some(Arc::new(err));
                        }
                    } else if !state.started {
                        // The source the filter asked for has no stops here: show them all instead.
                        state.source_filter = None;
                        start = state.moments.len().checked_sub(1);
                    }
                }
                if let Some(last) = start {
                    self.select_with(tab, last, None, cx);
                }
                cx.notify();
            }
        }
        true
    }

    /// Merges a source's stops into the tab's. The stop on screen stays selected; the first stop to arrive
    /// (the newest one the filter lets through) is selected and read.
    fn add_moments(&mut self, tab: TabId, batch: Vec<Moment>, cx: &mut Context<Self>) {
        let Some(state) = self.tabs.get_mut(&tab) else {
            return;
        };
        let kept = state.selected_moment().map(|m| (m.kind.source(), m.id.clone()));
        let mut all: Vec<Moment> = state.moments.iter().cloned().collect();
        all.extend(batch);
        let mut merged = merge_moments(all);
        // Newest-first -> oldest-first so scrubbing forward moves right toward Today.
        merged.reverse();
        state.moments = Arc::new(merged);
        if let Some((source, id)) = kept
            && let Some(at) = state
                .moments
                .iter()
                .position(|m| m.kind.source() == source && m.id == id)
        {
            state.selected = at;
        }
        let first = if state.started {
            None
        } else {
            state.visible().last().copied()
        };
        state.error = None;
        cx.notify();
        if let Some(last) = first {
            self.select_with(tab, last, None, cx);
        }
    }

    fn select_moment(&mut self, tab: TabId, index: usize, cx: &mut Context<Self>) {
        self.select_with(tab, index, None, cx);
    }

    /// Selects stop `index` and reads it, after `delay` when there is one (a drag that is still going).
    fn select_with(&mut self, tab: TabId, index: usize, delay: Option<Duration>, cx: &mut Context<Self>) {
        let Some(state) = self.tabs.get_mut(&tab) else {
            return;
        };
        let Some(moment) = state.moments.get(index).cloned() else {
            return;
        };
        let reading = state.loading.entries && !(state.deferred && delay.is_none());
        if state.started && state.selected == index && (reading || !state.entries.is_empty()) {
            return;
        }
        state.started = true;
        state.selected = index;
        let folder = state.folder.clone();
        self.load_entries(tab, folder, moment, delay, cx);
    }

    /// Steps to the stop `delta` places along the rail's visible stops, never past either end.
    fn step_moment(&mut self, tab: TabId, delta: isize, delay: Option<Duration>, cx: &mut Context<Self>) -> bool {
        let Some(state) = self.tabs.get(&tab) else {
            return false;
        };
        let visible = state.visible();
        let Some(at) = visible.iter().position(|&i| i == state.selected) else {
            return false;
        };
        let next = at.saturating_add_signed(delta).min(visible.len() - 1);
        if next == at {
            return false;
        }
        self.select_with(tab, visible[next], delay, cx);
        true
    }

    /// Jumps to the oldest (or newest) visible stop.
    fn jump_moment(&mut self, tab: TabId, oldest: bool, cx: &mut Context<Self>) -> bool {
        let Some(state) = self.tabs.get(&tab) else {
            return false;
        };
        let visible = state.visible();
        let target = if oldest { visible.first() } else { visible.last() };
        match target.copied() {
            Some(index) if index != state.selected => {
                self.select_with(tab, index, None, cx);
                true
            }
            _ => false,
        }
    }

    /// A drag has come to rest: read the stop it ended on now instead of waiting out the settle time.
    fn settle(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(state) = self.tabs.get(&tab) else {
            return;
        };
        if !state.deferred {
            // The stop it rests on was kept: only the reading ahead was waiting.
            self.prefetch(tab, cx);
            return;
        }
        let (index, folder) = (state.selected, state.folder.clone());
        if let Some(moment) = state.moments.get(index).cloned() {
            self.load_entries(tab, folder, moment, None, cx);
        }
    }

    fn set_filter(&mut self, tab: TabId, filter: FilterKind, cx: &mut Context<Self>) {
        if let Some(state) = self.tabs.get_mut(&tab)
            && state.filter != filter
        {
            state.filter = filter;
            state.row = None;
            cx.notify();
        }
    }

    /// Shows only `source`'s stops (or all of them). When the stop on screen isn't one of them, the nearest
    /// one in time is selected.
    fn set_source_filter(&mut self, tab: TabId, source: Option<MomentSource>, cx: &mut Context<Self>) {
        let Some(state) = self.tabs.get_mut(&tab) else {
            return;
        };
        if state.source_filter == source {
            return;
        }
        state.source_filter = source;
        let visible = state.visible();
        let now_at = state.selected_moment().map_or(0, |m| m.timestamp_ms);
        let hidden = !visible.contains(&state.selected);
        let nearest = visible
            .iter()
            .copied()
            .min_by_key(|&i| (state.moments[i].timestamp_ms - now_at).abs());
        cx.notify();
        if let (true, Some(near)) = (hidden, nearest) {
            self.select_with(tab, near, None, cx);
        }
    }

    /// Moves the keyboard's row `delta` places among the rows the filter shows, and says its place among them.
    fn move_row(&mut self, tab: TabId, delta: isize, cx: &mut Context<Self>) -> Option<usize> {
        let state = self.tabs.get_mut(&tab)?;
        let rows = state.filtered_entries();
        if rows.is_empty() {
            return None;
        }
        let now = state.row.and_then(|r| rows.iter().position(|&i| i == r));
        let next = match now {
            Some(at) => at.saturating_add_signed(delta).min(rows.len() - 1),
            None if delta >= 0 => 0,
            None => rows.len() - 1,
        };
        if state.row != Some(rows[next]) {
            state.row = Some(rows[next]);
            cx.notify();
        }
        Some(next)
    }

    fn pick_row(&mut self, tab: TabId, row: usize, cx: &mut Context<Self>) {
        if let Some(state) = self.tabs.get_mut(&tab)
            && state.row != Some(row)
        {
            state.row = Some(row);
            cx.notify();
        }
    }

    fn load_entries(
        &mut self,
        tab: TabId,
        folder: String,
        moment: Moment,
        delay: Option<Duration>,
        cx: &mut Context<Self>,
    ) {
        let serial = self.next_serial();
        let key = Key::new(&folder, &moment);
        let kept = self.caches.get_mut(&tab).and_then(|c| c.get(&key));
        let Some(state) = self.tabs.get_mut(&tab) else {
            return;
        };
        state.inspect_serial = serial;
        state.row = None;
        state.error = None;
        if let Some(hit) = kept {
            // Read lately: it is on screen in this frame.
            state.entries = hit;
            state.loading.entries = false;
            state.deferred = false;
            cx.notify();
            if delay.is_none() {
                self.prefetch(tab, cx);
            }
            return;
        }
        state.loading.entries = true;
        state.deferred = delay.is_some();
        cx.notify();

        let inspect = self.source.inspect.clone();
        cx.spawn(async move |this, cx| {
            if let Some(wait) = delay {
                cx.background_executor().timer(wait).await;
                let wanted = this
                    .update(cx, |this, _| {
                        this.tabs.get(&tab).is_some_and(|s| s.inspect_serial == serial)
                    })
                    .unwrap_or(false);
                if !wanted {
                    return;
                }
            }
            let res = inspect(folder, moment).await;
            this.update(cx, |this, cx| {
                if !this.shown.contains(&tab) {
                    return;
                }
                let Some(state) = this.tabs.get_mut(&tab) else {
                    return;
                };
                if state.inspect_serial != serial {
                    // Not the stop on screen any more, but worth keeping for when the person comes back to it.
                    if let (Ok(entries), Some(cache)) = (res, this.caches.get_mut(&tab)) {
                        cache.insert(key, Arc::new(entries));
                    }
                    return;
                }
                state.loading.entries = false;
                state.deferred = false;
                match res {
                    Ok(entries) => {
                        let entries = Arc::new(entries);
                        state.entries = entries.clone();
                        state.error = None;
                        if let Some(cache) = this.caches.get_mut(&tab) {
                            cache.insert(key, entries);
                        }
                    }
                    Err(err) => {
                        state.entries = Arc::default();
                        state.error = Some(Arc::new(err));
                    }
                }
                cx.notify();
                this.prefetch(tab, cx);
            })
            .ok();
        })
        .detach();
    }

    /// Reads the stops either side of the one on screen, so the next arrow key finds them kept.
    fn prefetch(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let Some(state) = self.tabs.get(&tab) else {
            return;
        };
        if state.deferred {
            return;
        }
        let visible = state.visible();
        let Some(at) = visible.iter().position(|&i| i == state.selected) else {
            return;
        };
        let folder = state.folder.clone();
        let next = [at.checked_sub(1), Some(at + 1)]
            .into_iter()
            .flatten()
            .filter_map(|v| visible.get(v))
            .map(|&i| state.moments[i].clone())
            .collect::<Vec<_>>();
        for moment in next {
            let key = Key::new(&folder, &moment);
            let Some(cache) = self.caches.get_mut(&tab) else {
                return;
            };
            if !cache.begin_read(&key) {
                continue;
            }
            let inspect = self.source.inspect.clone();
            let folder = folder.clone();
            cx.spawn(async move |this, cx| {
                let res = inspect(folder.clone(), moment).await;
                this.update(cx, |this, _| {
                    let same_folder = this.tabs.get(&tab).is_some_and(|s| same_path(&s.folder, &folder));
                    if let Some(cache) = this.caches.get_mut(&tab) {
                        cache.end_read(&key);
                        if let (true, Ok(entries)) = (same_folder, res) {
                            cache.insert(key, Arc::new(entries));
                        }
                    }
                })
                .ok();
            })
            .detach();
        }
    }

    fn source(&self) -> Source {
        self.source.clone()
    }
}

struct State(Entity<TimeMachineModel>);
impl Global for State {}

/// Initializes the shared [`TimeMachineModel`] using `glint-core`.
pub fn init(cx: &mut App) {
    let source = Source::core(cx);
    init_with(cx, source);
}

/// Initializes the shared [`TimeMachineModel`] with an explicit [`Source`] (for tests).
pub fn init_with(cx: &mut App, source: Source) {
    let model = cx.new(|cx| TimeMachineModel::new(source, cx));
    cx.set_global(State(model));
}

/// Returns the shared [`TimeMachineModel`], initializing it on demand.
pub fn shared(cx: &mut App) -> Entity<TimeMachineModel> {
    if !cx.has_global::<State>() {
        init(cx);
    }
    cx.global::<State>().0.clone()
}

/// Returns the shared [`TimeMachineModel`] if already initialized.
pub fn try_shared(cx: &App) -> Option<Entity<TimeMachineModel>> {
    cx.try_global::<State>().map(|s| s.0.clone())
}

/// Whether `tab` has Time Machine turned on.
pub fn shows(cx: &App, tab: TabId) -> bool {
    try_shared(cx).is_some_and(|m| m.read(cx).shows(tab))
}

/// Whether `pane`'s tab should draw Time Machine instead of files (`shows(tab)` and showing a real folder).
pub fn visible(cx: &App, tab: TabId) -> bool {
    shows(cx, tab) && explorer(cx).read(cx).tab(tab).is_some_and(Tab::shows_a_folder)
}

/// Shows Time Machine for `tab` when `on`, else hides it.
pub fn set(cx: &mut App, tab: TabId, on: bool) {
    if on {
        // Time Machine keeps the folder as text.
        let folder = explorer(cx).read(cx).tab(tab).map(|t| t.location.text().into_owned());
        shared(cx).update(cx, |m, cx| m.show(tab, folder, cx));
    } else if let Some(model) = try_shared(cx) {
        model.update(cx, |m, cx| m.hide(tab, cx));
    }
}

/// Toggles Time Machine for `tab`.
pub fn toggle(cx: &mut App, tab: TabId) {
    // Time Machine keeps the folder as text.
    let folder = explorer(cx).read(cx).tab(tab).map(|t| t.location.text().into_owned());
    let model = shared(cx);
    model.update(cx, |m, cx| m.toggle(tab, folder, cx));
}

/// Actions the Time-Machine Scrubber asks the workspace to complete.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimeMachineEvent {
    /// An item was restored into `folder`.
    Restored { folder: String, path: String },
    /// A historical file version was staged for side-by-side comparison with `current`.
    Compare { current: String, staged: String },
    /// An operation failed.
    Error { title: SharedString, message: String },
}

/// Where the rail was drawn and what it drew, for turning a pointer position into a stop. Written while the
/// view renders (the bounds from a canvas), read by the pointer handlers.
#[derive(Default)]
struct RailGeom {
    bounds: Bounds<Pixels>,
    /// Along the rail, 0..1 from its start edge, for each visible stop.
    positions: Vec<f32>,
    /// Index into the tab's moments of each visible stop.
    visible: Vec<usize>,
}

/// The per-pane Time-Machine Scrubber view.
pub struct TimeMachineView {
    pane: usize,
    focus_handle: FocusHandle,
    scroll: UniformListScrollHandle,
    geom: Rc<RefCell<RailGeom>>,
    /// The playhead is being dragged.
    dragging: Rc<Cell<bool>>,
    _sub: Subscription,
}

impl EventEmitter<TimeMachineEvent> for TimeMachineView {}

impl Render for TimeMachineView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(tab_id) = self.tab_id(cx) else {
            return div().into_any_element();
        };
        if !visible(cx, tab_id) {
            return div().into_any_element();
        }
        let model = shared(cx);
        let state = model.read(cx).tabs.get(&tab_id).cloned();
        let Some(state) = state else {
            return div().into_any_element();
        };

        let t = theme::tokens(cx).clone();
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        let header = Self::header(&state, &t, cx);
        let scrubber = self.scrubber(&state, &t, now_ms, cx);
        let body = self.body(&state, &t, now_ms, cx);

        col()
            .id(("time-machine", self.pane))
            .role(Role::Region)
            .aria_label(t!("Time Machine"))
            .key_context("TimeMachine")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .size_full()
            .child(header)
            .child(scrubber)
            .child(body)
            .into_any_element()
    }
}
