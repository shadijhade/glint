//! What fills the dialog under the toolbar: the message, the changed files tab and the live tab.

use super::model::horizon_to;
use super::{LIST_HEIGHT, Range, TimelineDialog, TimelineReport, format_count};
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::format::{format_date_shared, now_ms, plural};
use std::rc::Rc;

/// The note over a list cut short: "The newest 400 of 1,200 files touched".
pub(super) fn newest_note(shown: usize, total: usize) -> SharedString {
    t!(
        "The newest {n} of {files} touched",
        n = format_count(shown),
        files = plural(total, "file")
    )
}

/// The line under the empty live list: what shows there, and that the toolbar's button asks again.
pub(super) fn live_empty_hint() -> SharedString {
    t!("Changes to files in folders open in Glint show here. Make some, then click Refresh.")
}

impl TimelineDialog {
    /// A centred message in a list's place.
    pub(super) fn message(
        id: &'static str,
        role: Role,
        headline: SharedString,
        height: f32,
    ) -> impl ParentElement + IntoElement {
        col()
            .id(id)
            .tells(role, headline)
            .test_support()
            .h(space(height))
            .items_center()
            .justify_center()
            .gap(space(2.))
            .text_center()
    }

    /// The changed files tab: summary, busiest folders, the list.
    pub(super) fn history_body(
        &self,
        report: &Rc<TimelineReport>,
        t: &theme::Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let root = self.model.read(cx).root().to_string();
        let truncated = report.entries.len() < report.total_files_changed;
        let note = truncated.then(|| {
            div()
                .id("timeline-newest")
                .role(Role::Status)
                .aria_label(newest_note(report.entries.len(), report.total_files_changed))
                .test_support()
                .px(space(3.))
                .py(space(1.5))
                .text_size(theme::size::XS)
                .text_color(t.muted_foreground)
                .child(newest_note(report.entries.len(), report.total_files_changed))
        });
        let list: AnyElement = if self.entries.is_empty() {
            // The search or the subfolder chosen hides them.
            let hidden = !report.entries.is_empty();
            let headline = if hidden {
                t!("Nothing matches")
            } else {
                t!("No files modified in this time window")
            };
            let last = report.last_change.filter(|_| !hidden);
            Self::message("timeline-empty", Role::Status, headline.clone(), 44.)
                .child(icon(IconName::Clock).size_8().text_color(t.muted_foreground))
                .child(div().font_weight(FontWeight::MEDIUM).child(headline))
                .children(last.map(|at| Self::last_change(at, t, cx)))
                // Only the files of a list cut short were searched.
                .children(note)
                .into_any_element()
        } else {
            let entries = report.clone();
            let shown = self.entries.clone();
            let colors = t.clone();
            let count = shown.len();
            let uniform = uniform_list(
                "timeline-entries",
                count,
                cx.processor(move |_, range: Range<usize>, _, cx| {
                    range
                        .filter_map(|slot| {
                            let item = entries.entries.get(*shown.get(slot)?)?;
                            Some(Self::entry_row(slot, item, &root, &colors, cx))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.entry_scroll)
            .size_full();
            col()
                .rounded(theme::size::RADIUS_LG)
                .border_1()
                .border_color(t.border)
                .bg(t.card)
                .overflow_hidden()
                .children(note)
                .child(
                    div()
                        .relative()
                        .h(space(LIST_HEIGHT))
                        .child(keeps_wheel(&self.entry_scroll))
                        .child(
                            div()
                                .id("timeline-list")
                                .role(Role::List)
                                .aria_label(t!("Changed files"))
                                .test_support()
                                .size_full()
                                .child(uniform),
                        )
                        .vertical_scrollbar(&self.entry_scroll),
                )
                .into_any_element()
        };
        col()
            .gap(space(3.))
            .child(self.summary(report, t, window, cx))
            .child(list)
            .into_any_element()
    }

    /// Under the message that nothing changed: when the last change was, and the button that looks back that far.
    fn last_change(at: i64, t: &theme::Tokens, cx: &mut Context<Self>) -> Div {
        let now = now_ms();
        let words = t!(
            "Last change: {when}",
            when = format_date_shared(at, now, i18n::language())
        );
        let line = div()
            .id("timeline-last-change")
            .role(Role::Status)
            .aria_label(words.clone())
            .test_support()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(words);
        let button = horizon_to(at, now).map(|(name, ms)| {
            Button::new("timeline-look-back")
                .outline()
                .small()
                .label(name)
                .on_click(cx.listener(move |this, _, _, cx| this.choose_window(ms, cx)))
        });
        col().items_center().gap(space(2.)).child(line).children(button)
    }

    /// The live tab: the explanation, then the list.
    pub(super) fn live_body(
        &self,
        report: &Rc<TimelineReport>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let intro = div()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(t!("Changes Glint saw in folders open in its tabs since it started."));
        let list: AnyElement = if self.live.is_empty() {
            // The search hides them.
            let hidden = !report.live_events.is_empty();
            let headline = if hidden {
                t!("Nothing matches")
            } else {
                t!("No changes seen in this folder yet")
            };
            Self::message("timeline-live-empty", Role::Status, headline.clone(), 48.)
                .child(icon(IconName::Activity).size_8().text_color(t.success))
                .child(div().font_weight(FontWeight::MEDIUM).child(headline))
                .children((!hidden).then(|| {
                    div()
                        .max_w(space(96.))
                        .text_size(theme::size::XS)
                        .text_color(t.muted_foreground)
                        .child(live_empty_hint())
                }))
                .into_any_element()
        } else {
            let events = report.clone();
            let shown = self.live.clone();
            let colors = t.clone();
            let count = shown.len();
            let uniform = uniform_list(
                "timeline-live-events",
                count,
                cx.processor(move |_, range: Range<usize>, _, cx| {
                    range
                        .filter_map(|slot| {
                            let event = events.live_events.get(*shown.get(slot)?)?;
                            Some(Self::live_row(slot, event, &colors, cx))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.live_scroll)
            .size_full();
            div()
                .relative()
                .h(space(LIST_HEIGHT + 20.))
                .rounded(theme::size::RADIUS_LG)
                .border_1()
                .border_color(t.border)
                .bg(t.card)
                .overflow_hidden()
                .child(keeps_wheel(&self.live_scroll))
                .child(
                    div()
                        .id("timeline-live-list")
                        .role(Role::List)
                        .aria_label(t!("Live"))
                        .test_support()
                        .size_full()
                        .child(uniform),
                )
                .vertical_scrollbar(&self.live_scroll)
                .into_any_element()
        };
        col().gap(space(3.)).child(intro).child(list).into_any_element()
    }
}
