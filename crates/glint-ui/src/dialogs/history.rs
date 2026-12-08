//! A file's history: what was renamed, moved, deleted, sent to the Recycle Bin or taken out of it, on the drives
//! instant search covers.
//!
//! - [`History`], a model entity: query, span, answer, loading, problem.
//! - [`Source::answer`], glint-core's `index_history`; [`Source::enable`], glint-core's `index_enable`.
//! - [`open`]: the Explorer's folder menu passes the folder; the palette passes none.
//! - [`HistoryDialog`]: the view.
//! - [`describe`], [`old_folder`], [`day_heading`]: a change in words, where it was, and its day.
//! - [`History::set_typed`]: the 250 ms wait after typing.
//!
//! Starting a load drops the one under way (its task is cancelled), so only the newest answer
//! reaches the model.
//!
//! glint-core hands over the service's own `HistoryAnswer` as it is.
//!
//! Days are counted from local midnights, through Windows' own time zone rules ([`local_day`]). The
//! older days' heading is the date alone in Windows' long form, and a change's row shows the time alone, as Windows
//! writes it ([`time_of_day`]); hovering it gives the full date.
//!
//! - The span (24 h, 7 d, 30 d) starts at 7 d each time the dialog opens.
//! - "Turn on instant search" runs glint-core's installer, which asks for administrator approval (UAC). It runs
//!   on core's thread, never inside a GPUI callback, so no modal loop runs on the UI thread. Its owner window is
//!   the main window, found through the app handle.

use super::action_run::{CoreError, Fut, main_window};
use crate::core_bridge::{self, Core};
use crate::explorer::{self, NavOptions};
use crate::kit::prelude::*;
use crate::platform::local_time::local_system_time;
use crate::{t, theme};
use glint_core::host::AppHandle;
use glint_core::index::HistoryError;
use glint_model::calendar::days_from_civil;
use glint_model::format::{format_count, format_duration, format_full_date, now_ms};
use glint_model::paths::{base_name, parent_path};
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

/// One day in milliseconds.
const DAY: i64 = 86_400_000;
/// At most this many events come from the service; a search narrows them down.
const MAX: u32 = 5000;
/// How long typing waits before the search goes to the service.
const DEBOUNCE: Duration = Duration::from_millis(250);
/// The folder inside a drive's root that holds the Recycle Bin ("C:\$Recycle.Bin\"), in lower case.
const BIN_DIR: &str = "$recycle.bin\\";

/// What was renamed, moved and deleted, newest first: the service's own answer, as core hands it over.
pub use glint_core::index::{HistoryAnswer, HistoryEvent, HistoryKind as Kind};

mod chrome;
mod list;
mod model;
mod rows;
mod words;

use list::{Item, Shown, flatten, kind_icon, kind_label, kind_tone};
pub use model::{Filter, History, Problem, Source, Span, core_source};
use words::{count_text, day_heading, in_recycle_bin, local_day, time_of_day};
pub use words::{describe, old_folder};

/// The history in a dialog: the search and filters, the day groups, the states (loading, the service off or
/// too old, another failure, nothing found), and the summary.
pub struct HistoryDialog {
    history: Entity<History>,
    input: Entity<InputState>,
    filter: Filter,
    /// The day list's scroll state. Virtualized: `list` draws only the rows on screen.
    list: ListState,
    shown: Shown,
    _redraw_with_model: Subscription,
    _typing: Subscription,
}

impl HistoryDialog {
    /// Shows `history` in a dialog with its query in the search box, and puts the cursor there.
    pub fn new(history: Entity<History>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        // F5 is the Refresh button's key.
        super::refresh_on_f5(cx, |this, _, cx| {
            this.history.update(cx, History::load);
        });
        let query = history.read(cx).query().to_string();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(t!("Part of a name or a path…"))
                .default_value(query)
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        let redraw = cx.observe(&history, |_, _, cx| cx.notify());
        let typing = cx.subscribe_in(&input, window, Self::on_input);
        Self {
            history,
            input,
            filter: Filter::Everything,
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            shown: Shown::default(),
            _redraw_with_model: redraw,
            _typing: typing,
        }
    }

    fn on_input(&mut self, input: &Entity<InputState>, event: &InputEvent, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(event, InputEvent::Change) {
            let text = input.read(cx).value().to_string();
            self.history.update(cx, |history, cx| history.set_typed(text, cx));
        }
    }

    /// Turns instant search on, then reads the history. A failure is told in a notification.
    fn enable(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let turned_on = self.history.update(cx, History::enable);
        cx.spawn_in(window, async move |_, cx| {
            if let Err(error) = turned_on.await {
                let _ = cx.update(|window, cx| {
                    window.push_notification(
                        Notification::error(t!(
                            "Couldn't turn on instant search: {reason}",
                            reason = error.to_string()
                        )),
                        cx,
                    );
                });
            }
        })
        .detach();
    }
}

impl Render for HistoryDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        // Enter is the footer's one button.
        super::main_action(cx, true, |_, window, cx| window.close_dialog(cx));
        let now = now_ms();
        let history = self.history.read(cx);
        let span = history.span();
        let loading = history.loading();
        let query = history.query().trim().to_string();
        let problem = history.problem().cloned();
        let answer = history.answer_shared();
        // The day list is rebuilt only when the answer or the filter has changed (see [`Shown`]): not on each render,
        // and not while the search box is typed in.
        let key = (history.generation(), self.filter);
        self.refresh_shown(key, answer.clone(), now);
        let count = self.shown.count;

        let body = if let Some(problem) = &problem {
            Self::problem_view(problem, &t, cx)
        } else if answer.is_some() {
            if count == 0 {
                Self::empty_view(&query, &t)
            } else {
                self.day_list(loading, cx).into_any_element()
            }
        } else if loading {
            row_start()
                .id("history-loading")
                .role(Role::Status)
                .aria_label(t!("Loading"))
                .test_support()
                .py(space(12.))
                .justify_center()
                .child(Spinner::new().color(t.primary))
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let summary: Option<SharedString> = answer
            .filter(|_| problem.is_none())
            .map(|answer| Self::summary(&answer, count));

        col()
            .id("history")
            .role(Role::Group)
            .aria_label(t!("Moved and deleted"))
            .test_support()
            .text_size(theme::size::SM)
            // The dialog layer sits outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .pt(space(1.))
            .gap(space(3.))
            .child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!(
                        "What was renamed, moved and deleted on the drives instant search covers"
                    )),
            )
            .child(self.toolbar(span, loading, &t, cx))
            .child(self.filters(&t, cx))
            .child(
                // A fixed height, so the day list has a height to fill and scroll within (the dialog itself has no
                // height of its own here).
                col()
                    .id("history-body")
                    .relative()
                    .h(space(96.))
                    .justify_center()
                    .p(space(1.))
                    .child(keeps_wheel(&self.list))
                    .child(body),
            )
            .child(
                row_start()
                    .justify_between()
                    .items_center()
                    .gap(space(3.))
                    .pt(space(2.5))
                    .border_t_1()
                    .border_color(t.border)
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(div().flex_1().min_w_0().truncate().child(summary.unwrap_or_default()))
                    .child(
                        Button::new("history-close")
                            .primary()
                            .small()
                            .label(t!("Close"))
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    ),
            )
    }
}

/// Opens the dialog in `window`, searching for `query` (part of a name, or a folder's path) when given, and reads
/// the history at once. Reads through glint-core.
pub fn open(window: &mut Window, cx: &mut App, query: &str) {
    let source = core_source(&cx.global::<Core>().app);
    open_with(window, cx, source, query);
}

/// [`open`] with a source of its own (tests pass one with fake answers). Returns the dialog's view, so a test can
/// look at what it built.
pub fn open_with(window: &mut Window, cx: &mut App, source: Source, query: &str) -> Entity<HistoryDialog> {
    let history = cx.new(|_| History::new(source, query.to_string()));
    history.update(cx, History::load);
    let view = cx.new(|cx| HistoryDialog::new(history.clone(), window, cx));
    super::show(window, cx, t!("Moved and deleted"), px(880.), view.clone());
    view
}

#[cfg(test)]
mod tests;
