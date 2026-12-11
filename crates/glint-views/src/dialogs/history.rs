//! A file's history: what was renamed, moved, deleted, sent to the Recycle Bin or taken out of it, on the drives
//! instant search covers.
//!
//! [`History`] is the model, [`HistoryDialog`] the view and [`Source`] where the answers come from. A new load
//! cancels the one under way, so only the newest answer reaches the model. Days start at local midnight by
//! Windows' time zone rules, and times are written as Windows writes them.
//!
//! "Turn on instant search" runs core's installer, which asks for administrator approval. It runs on core's
//! thread, so no modal loop runs inside a GPUI callback.

use crate::components::status_bar::index::{IndexState, shared_model};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::format::now_ms;
use std::time::Duration;

/// One day in milliseconds.
const DAY: i64 = 86_400_000;
/// At most this many events come from the service; a search narrows them down.
const MAX: u32 = 5000;
/// How long typing waits before the search goes to the service.
const DEBOUNCE: Duration = Duration::from_millis(250);
/// The folder inside a drive's root that holds the Recycle Bin ("C:\$Recycle.Bin\"), in lower case.
const BIN_DIR: &str = "$recycle.bin\\";

mod chrome;
mod list;
mod model;
mod rows;
mod words;

use list::Shown;
use model::Problem;
pub use model::{Filter, History, Source, core_source};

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
    /// The shared instant-search model: when it is turned on in another view, the history is read again.
    _watching_index: Subscription,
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
        // Instant search turned on (or updated) in another view: this dialog's Off or Too old notice is stale.
        let index = shared_model(cx);
        let watching = cx.observe(&index, |this, index, cx| {
            let on = index.read(cx).info().is_some_and(|info| info.state == IndexState::On);
            if on
                && this
                    .history
                    .read(cx)
                    .problem()
                    .is_some_and(|p| matches!(p, Problem::Off | Problem::TooOld))
            {
                this.history.update(cx, History::load);
            }
            cx.notify();
        });
        let typing = cx.subscribe_in(&input, window, Self::on_input);
        Self {
            history,
            input,
            filter: Filter::Everything,
            list: ListState::new(0, ListAlignment::Top, px(400.)),
            shown: Shown::default(),
            _redraw_with_model: redraw,
            _watching_index: watching,
            _typing: typing,
        }
    }

    fn on_input(&mut self, input: &Entity<InputState>, event: &InputEvent, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(event, InputEvent::Change) {
            let text = input.read(cx).value().to_string();
            self.history.update(cx, |history, cx| history.set_typed(text, cx));
        }
    }

    /// Turns instant search on (or updates it) for every view that shows it. How it went is said in a
    /// notification, and the watcher of the shared index reads the history again once it is on.
    fn enable(window: &mut Window, cx: &mut Context<Self>) {
        crate::components::status_bar::index::turn_on(window, cx).detach();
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
    open_with(window, cx, core_source(), query);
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
#[cfg(test)]
mod watch_tests;
