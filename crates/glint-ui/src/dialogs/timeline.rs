//! Recent changes: the files touched in a folder over the last quarter hour to month, the busiest subfolders, and what
//! Glint saw change live. It works through glint-core's `timeline.rs`.
//!
//! - [`open`]; [`Timeline::scan`] for another time window.
//! - The model's `Drop` cancels a scan still running.
//! - `WINDOWS`: the time windows.
//! - `Timeline::run`: a newer scan wins.
//! - [`TimelineDialog`] caches its filters, redone when the query, the folder or the report changes.
//! - The time windows and tabs are buttons (radio and tab roles), and the filter box a kit `Input`.
//!
//! The scan is glint-core's `scan_timeline` on core's runtime, reached through a
//! [`Source`] so the tests inject fakes. Showing a file in its folder, opening a folder and "Show in File
//! Explorer" are [`Effects`], recorded in tests. The scan uses the instant search index when it covers the folder,
//! and the summary line then includes "from the index". Otherwise the folder is walked.
//!
//! The changed files (the newest 400) and the live events (up to 500) are lists of equally
//! tall rows, so only what is on screen is drawn.

use super::action_run::{CoreError, Fut};
use crate::kit::prelude::*;
use crate::{core_bridge, explorer, i18n, t, theme};
use glint_model::format::{format_count, format_date, format_full_date, format_size, plural};
use glint_model::paths::{base_name, parent_path};
use std::fmt::Write as _;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

pub use glint_core::timeline::{Change, HotSubfolder, LiveFsEvent, TimelineEntry, TimelineReport};

mod bodies;
mod cards;
mod chrome;
mod model;
mod rows;

pub use model::{
    DEFAULT_WINDOW_MS, Effects, Source, State, Tab, Timeline, bar_percent, filter_entries, filter_live,
    relative_folder, windows,
};

/// Each list row is this tall (in 4 px units), so the lists can be virtualized.
const ROW_HEIGHT: f32 = 12.;
/// The lists are this tall.
const LIST_HEIGHT: f32 = 56.;

/// Recent changes under a folder.
pub struct TimelineDialog {
    model: Entity<Timeline>,
    effects: Effects,
    tab: Tab,
    query: Entity<InputState>,
    folder_filter: Option<String>,
    /// Indexes into the report's entries and live events that pass the filters.
    entries: Vec<usize>,
    live: Vec<usize>,
    entry_scroll: UniformListScrollHandle,
    live_scroll: UniformListScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl TimelineDialog {
    pub fn new(model: Entity<Timeline>, effects: Effects, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // F5 is the Refresh button's key.
        super::refresh_on_f5(cx, |this, _, cx| {
            this.model.update(cx, |model, cx| model.scan(None, cx));
        });
        let query = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Filter files by name or path…")));
        let typed = cx.subscribe_in(&query, window, |this, _, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.refilter(cx);
                cx.notify();
            }
        });
        let redraw = cx.observe(&model, |this, _, cx| {
            this.refilter(cx);
            cx.notify();
        });
        model.update(cx, |model, cx| model.scan(None, cx));
        Self {
            model,
            effects,
            tab: Tab::History,
            query,
            folder_filter: None,
            entries: Vec::new(),
            live: Vec::new(),
            entry_scroll: UniformListScrollHandle::new(),
            live_scroll: UniformListScrollHandle::new(),
            _subscriptions: vec![typed, redraw],
        }
    }

    #[cfg(test)]
    pub fn tab(&self) -> Tab {
        self.tab
    }

    /// The lists, filtered by what is typed and the subfolder chosen.
    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.query.read(cx).value().to_string();
        let model = self.model.read(cx);
        if let Some(report) = model.report() {
            self.entries = filter_entries(&report.entries, &query, self.folder_filter.as_deref());
            self.live = filter_live(&report.live_events, &query);
        } else {
            self.entries.clear();
            self.live.clear();
        }
    }

    fn set_folder_filter(&mut self, folder: Option<String>, cx: &mut Context<Self>) {
        self.folder_filter = folder;
        self.refilter(cx);
        cx.notify();
    }

    fn choose_window(&mut self, ms: i64, cx: &mut Context<Self>) {
        // Another horizon starts afresh: the subfolder chosen was of the last report.
        self.folder_filter = None;
        self.model.update(cx, |model, cx| model.scan(Some(ms), cx));
    }
}

impl Render for TimelineDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        // Enter is the footer's one button.
        super::main_action(cx, true, |_, window, cx| window.close_dialog(cx));
        let model = self.model.read(cx);
        let state = model.state().clone();
        let root = model.root().to_string();
        let current = model.window_ms();
        let report = model.report().cloned();
        let loading = state == State::Loading;
        let name = {
            let base = base_name(&root);
            if base.is_empty() {
                root.clone()
            } else {
                base.to_string()
            }
        };
        let mono = theme::mono_font(cx);

        let header = row_start()
            .gap(space(3.))
            .items_center()
            .justify_between()
            .flex_wrap()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(mono)
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(isolate(root.clone())),
            )
            .child(Self::horizons(current, loading, &t, cx));

        let body: AnyElement = match (&state, &report) {
            (State::Loading, _) => Self::message(
                "timeline-loading",
                Role::Status,
                t!("Scanning modification timestamps across {name}…", name = name.clone()),
                64.,
            )
            .child(Spinner::new())
            .child(div().text_color(t.muted_foreground).child(t!(
                "Scanning modification timestamps across {name}…",
                name = isolate(name)
            )))
            .into_any_element(),
            (State::Failed(error), _) => Self::failed_message(error, &t),
            (State::Ready, Some(report)) => match self.tab {
                Tab::History => self.history_body(report, &t, cx),
                Tab::Live => self.live_body(report, &t, cx),
            },
            (State::Ready, None) => div().into_any_element(),
        };

        let footer = self.footer(report.is_some() && state == State::Ready, &t);

        col()
            .id("timeline")
            .role(Role::Group)
            .aria_label(title_for(&root))
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            // The dialog layer sits outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .pt(space(1.))
            .child(header)
            .child(self.toolbar(report.as_ref(), &t, cx))
            .child(div().min_h(space(LIST_HEIGHT)).child(body))
            .child(footer)
    }
}

/// The dialog's title: "Recent changes in “Photos”".
pub fn title_for(root: &str) -> SharedString {
    let name = base_name(root);
    t!(
        "Recent changes in “{name}”",
        name = if name.is_empty() { root } else { name }
    )
}

/// Opens Recent changes for `root` in `window` and starts scanning it, over the last hour (This PC's
/// `RecentChanges`, the menus' Timeline). Nothing opens for an empty path.
pub fn open(window: &mut Window, cx: &mut App, root: String) {
    open_with(window, cx, root, Source::core(), Effects::app());
}

/// [`open`] with the work and the effects given (tests pass fakes).
pub fn open_with(window: &mut Window, cx: &mut App, root: String, source: Source, effects: Effects) {
    if root.is_empty() {
        return;
    }
    let title = title_for(&root);
    let view = make(window, cx, root, source, effects);
    super::show(window, cx, title, px(860.), view);
}

/// The dialog's view, scanning already (made before it is shown, as its builder runs again).
fn make(window: &mut Window, cx: &mut App, root: String, source: Source, effects: Effects) -> Entity<TimelineDialog> {
    let model = cx.new(|_| Timeline::new(root, DEFAULT_WINDOW_MS, source));
    cx.new(|cx| TimelineDialog::new(model, effects, window, cx))
}

#[cfg(test)]
mod tests;
