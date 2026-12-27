//! The dialog's controls and notices: the toolbar, the filters, the problem views, the summary line.

use super::model::{Filter, History, Problem, Span};
use super::words::count_text;
use super::{HistoryDialog, MAX};
use crate::components::segments::{Segment, segmented};
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::index::{HistoryAnswer, ONLY_ASKS, can_change};
use glint_model::format::{format_date, format_duration, plural};

impl HistoryDialog {
    /// The search box, which most come here for.
    pub(super) fn search(&self, t: &theme::Tokens) -> impl IntoElement + use<> {
        Input::new(&self.input)
            .prefix(icon(IconName::Search).size_4().text_color(t.muted_foreground))
            .cleanable(true)
            .aria_label(t!("Part of a name or a path…"))
    }

    /// What of it is shown, then how far back it goes, and the refresh button.
    pub(super) fn toolbar(&self, span: Span, loading: bool, cx: &Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let filters = Filter::ALL.map(|filter| Segment::new(filter, filter.label()));
        let filters = segmented(
            "history-filter",
            t!("Show"),
            &self.filter,
            filters.into(),
            move |filter, _, cx| {
                this.update(cx, |this, cx| {
                    this.filter = filter;
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
        let history = self.history.clone();
        let spans = Span::ALL.map(|span| Segment::new(span, span.label()).titled(span.title()));
        let spans = segmented(
            "history-span",
            t!("How far back"),
            &span,
            spans.into(),
            move |span, _, cx| history.update(cx, |history, cx| history.set_span(span, cx)),
            cx,
        );
        let refresh = Button::new("history-refresh")
            .ghost()
            .small()
            .icon(IconName::RefreshCw)
            .loading(loading)
            .tooltip(t!("Refresh (F5)"))
            .accessibility_label(t!("Refresh"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.history.update(cx, History::load);
            }));
        row_start()
            .w_full()
            .flex_wrap()
            .justify_between()
            .items_center()
            .gap(space(2.))
            .child(filters)
            .child(row_start().gap(space(1.)).child(spans).child(refresh))
    }

    /// What the service said when it gave no history: the off or too-old notice with its button, or the reason. A portable
    /// copy has no button for an installed Glint's service, and says that it is that one's.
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
                let can_change = can_change();
                let why = if can_change {
                    t!(
                        "Its service reads each drive's change journal, which Windows keeps anyway: once it's {state}, what was renamed, moved and deleted shows here, from as far back as the journal goes.",
                        state = state
                    )
                } else {
                    i18n::translate(ONLY_ASKS)
                };
                col()
                    .id("history-problem")
                    .tells(Role::Alert, title.clone())
                    .aria_description(why.clone())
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
                            .child(why),
                    )
                    .children(can_change.then(|| {
                        Button::new("history-enable")
                            .small()
                            .mt(space(1.))
                            .icon(IconName::Sparkles)
                            .label(button.clone())
                            .accessibility_label(button)
                            .tooltip(t!("Windows asks for administrator approval"))
                            .on_click(cx.listener(|_, _, window, cx| HistoryDialog::enable(window, cx)))
                    }))
                    .into_any_element()
            }
            Problem::Other(reason) => col()
                .id("history-error")
                .tells(Role::Alert, t!("Couldn't read the history"))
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
        let changes = plural(count, "change");
        let mut parts = vec![if answer.limited {
            t!(
                "{changes} (the newest {max}; a search finds older ones)",
                changes = changes,
                max = count_text(MAX)
            )
            .to_string()
        } else {
            changes
        }];
        if answer.oldest != 0 {
            // Judged from long before, it is a date, and never "Today" in the middle of the line.
            let date = format_date(answer.oldest, Some(0), i18n::language());
            parts.push(t!("kept since {date}", date = date).to_string());
        }
        parts.push(format_duration(answer.elapsed));
        i18n::join(&parts, Separator::Dot).into()
    }

    /// The notice for a search or a time with no changes, or with some that the kind chosen hides (`hidden`).
    pub(super) fn empty_view(query: &str, hidden: bool, t: &theme::Tokens) -> AnyElement {
        // This PC's drives keep a journal of what is done on them. What is done on another computer's isn't told here.
        let unknown = !hidden && glint_core::fsx::on_other_computer(query);
        let line: SharedString = if hidden {
            t!("Nothing matches")
        } else if unknown {
            t!("What is moved or deleted on a network drive isn't known here")
        } else {
            let head = if query.is_empty() {
                t!("Nothing renamed, moved or deleted")
            } else {
                t!("Nothing with “{query}” in it", query = query)
            };
            i18n::join(&[head.as_ref(), t!("in this time").as_ref()], Separator::Sentence).into()
        };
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
            .children((!hidden && !unknown).then(|| {
                div()
                    .max_w(space(144.))
                    .text_size(theme::size::XS)
                    .child(t!("What programs do with their own files (AppData, caches, temporary and Windows' folders) isn't kept here."))
            }))
            .into_any_element()
    }
}
