//! The dialog's controls and notices: the toolbar, the filters, the problem views, the summary line.

use super::model::{Filter, History, Problem, Span};
use super::words::count_text;
use super::{HistoryDialog, MAX};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::index::HistoryAnswer;
use glint_model::format::{format_count, format_duration, format_full_date};
use std::fmt::Write as _;

impl HistoryDialog {
    /// The span buttons and the refresh button, then the search box at the end of the row.
    pub(super) fn toolbar(&self, span: Span, loading: bool, t: &theme::Tokens, cx: &Context<Self>) -> impl IntoElement {
        let spans = row_start()
            .gap(space(0.5))
            .p(space(0.5))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(t.border)
            .bg(t.muted.opacity(0.4))
            .children(Span::ALL.into_iter().enumerate().map(|(i, option)| {
                Button::new(("history-span", i))
                    .ghost()
                    .xsmall()
                    .selected(option == span)
                    .label(option.label())
                    .tooltip(option.title())
                    .accessibility_label(option.title())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.history.update(cx, |history, cx| history.set_span(option, cx));
                    }))
            }));
        let refresh = Button::new("history-refresh")
            .ghost()
            .xsmall()
            .icon(IconName::RefreshCw)
            .loading(loading)
            .tooltip(t!("Refresh (F5)"))
            .accessibility_label(t!("Refresh"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.history.update(cx, History::load);
            }));
        let search = Input::new(&self.input)
            .small()
            .w(space(64.))
            .aria_label(t!("Part of a name or a path…"));
        row_start()
            .w_full()
            .flex_wrap()
            .justify_between()
            .items_center()
            .gap(space(2.))
            .child(row_start().gap(space(2.)).child(spans).child(refresh))
            .child(search)
    }

    /// The filter chips, in a band under the toolbar.
    pub(super) fn filters(&self, t: &theme::Tokens, cx: &Context<Self>) -> impl IntoElement {
        row_start()
            .flex_wrap()
            .items_center()
            .gap(space(1.))
            .px(space(4.))
            .py(space(2.))
            .border_b_1()
            .border_color(t.border)
            .bg(t.muted.opacity(0.2))
            .text_size(theme::size::XS)
            .children(Filter::ALL.into_iter().enumerate().map(|(i, option)| {
                Button::new(("history-filter", i))
                    .ghost()
                    .small()
                    .selected(option == self.filter)
                    .label(option.label())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.filter = option;
                        cx.notify();
                    }))
            }))
    }

    /// What the service said when it gave no history: the off or too-old notice with its button, or the reason.
    pub(super) fn problem_view(problem: &Problem, t: &theme::Tokens, cx: &Context<Self>) -> AnyElement {
        match problem {
            Problem::Off | Problem::TooOld => {
                let (title, state, button) = if *problem == Problem::Off {
                    (
                        t!("This comes from instant search, which isn't on"),
                        t!("on"),
                        t!("Turn on instant search"),
                    )
                } else {
                    (
                        t!("The instant search service running is from before this history"),
                        t!("updated"),
                        t!("Update instant search"),
                    )
                };
                col()
                    .id("history-problem")
                    .role(Role::Alert)
                    .aria_label(title.clone())
                    .test_support()
                    .items_center()
                    .gap(space(3.))
                    .py(space(8.))
                    .text_center()
                    .child(icon(IconName::Clock).size_7().text_color(t.muted_foreground))
                    .child(div().font_weight(FontWeight::MEDIUM).child(title))
                    .child(
                        div()
                            .max_w(space(144.))
                            .text_size(theme::size::XS)
                            .text_color(t.muted_foreground)
                            .child(t!(
                                "Its service reads each drive's change journal, which Windows keeps anyway: once it's {state}, what was renamed, moved and deleted shows here, from as far back as the journal goes.",
                                state = state
                            )),
                    )
                    .child(
                        Button::new("history-enable")
                            .small()
                            .mt(space(1.))
                            .icon(IconName::Sparkles)
                            .label(button.clone())
                            .accessibility_label(button)
                            .tooltip(t!("Windows asks for administrator approval"))
                            .on_click(cx.listener(|this, _, window, cx| this.enable(window, cx))),
                    )
                    .into_any_element()
            }
            Problem::Other(reason) => col()
                .id("history-error")
                .role(Role::Alert)
                .aria_label(t!("Couldn't read the history"))
                .test_support()
                .items_center()
                .gap(space(2.))
                .py(space(8.))
                .text_center()
                .child(icon(IconName::TriangleAlert).size_6().text_color(t.destructive))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child(t!("Couldn't read the history")),
                )
                .child(
                    div()
                        .max_w(space(144.))
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(reason.clone()),
                )
                .into_any_element(),
        }
    }

    /// The line under the list: how many changes, how far back the service kept them, and how long it took.
    pub(super) fn summary(answer: &HistoryAnswer, count: usize) -> SharedString {
        let mut line = format!(
            "{} {}",
            format_count(count),
            if count == 1 { t!("change") } else { t!("changes") }
        );
        if answer.limited {
            line.push(' ');
            line.push_str(&t!(
                "(the newest {max}; a search finds older ones)",
                max = count_text(MAX)
            ));
        }
        if answer.oldest != 0 {
            let _ = write!(
                line,
                " · {}",
                t!("kept since {date}", date = format_full_date(answer.oldest))
            );
        }
        let _ = write!(line, " · {}", format_duration(answer.elapsed));
        line.into()
    }

    /// The notice for a search or a time with no changes.
    pub(super) fn empty_view(query: &str, t: &theme::Tokens) -> AnyElement {
        let head = if query.is_empty() {
            t!("Nothing renamed, moved or deleted")
        } else {
            t!("Nothing with “{query}” in it", query = query)
        };
        let line: SharedString = format!("{head} {}", t!("in this time")).into();
        col()
            .id("history-empty")
            .role(Role::Status)
            .aria_label(line.clone())
            .test_support()
            .items_center()
            .gap(space(2.))
            .py(space(8.))
            .text_center()
            .text_color(t.muted_foreground)
            .child(icon(IconName::Clock).size_7())
            .child(div().font_weight(FontWeight::MEDIUM).text_color(t.foreground).child(line))
            .child(
                div()
                    .max_w(space(144.))
                    .text_size(theme::size::XS)
                    .child(t!("What programs do with their own files (AppData, caches, temporary and Windows' folders) isn't kept here.")),
            )
            .into_any_element()
    }
}
