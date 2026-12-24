//! The dialog's controls: the horizon buttons, the folder chip, the toolbar and the footer.

use super::TimelineDialog;
use super::model::{Tab, windows};
use crate::components::segments::{Segment, segmented};
use crate::dialogs::action_run::CoreError;
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::timeline::TimelineReport;
use glint_model::format::plural;
use glint_model::paths::base_name;

impl TimelineDialog {
    /// How far back it looks, then refresh.
    fn horizons(current: i64, loading: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let spans = windows()
            .into_iter()
            .map(|(short, name, ms)| Segment::new(ms, short).titled(name));
        let spans = segmented(
            "timeline-window",
            t!("Time window"),
            &current,
            spans.collect(),
            move |ms, _, cx| {
                this.update(cx, |this, cx| this.choose_window(ms, cx)).ok();
            },
            cx,
        );
        row_start().items_center().gap(space(1.)).child(spans).child(
            Button::new("timeline-refresh")
                .ghost()
                .small()
                .icon(IconName::RefreshCw)
                .tooltip(t!("Refresh (F5)"))
                .accessibility_label(t!("Refresh"))
                .loading(loading)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.model.update(cx, |model, cx| model.scan(None, cx));
                })),
        )
    }

    /// The chip that names the subfolder the history is narrowed to, and clears it.
    pub(super) fn folder_chip(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.folder_filter
            .as_ref()
            .filter(|_| self.tab == Tab::History)
            .map(|folder| {
                let name = {
                    let base = base_name(folder);
                    if base.is_empty() { folder.as_str() } else { base }
                };
                let label = t!("In: {name}", name = name);
                Button::new("timeline-clear-folder")
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(t.warning.opacity(0.15))
                            .foreground(theme::Tone::Amber.bar_text(t.dark))
                            .hover(t.warning.opacity(0.25))
                            .active(t.warning.opacity(0.3)),
                    )
                    .xsmall()
                    .tooltip(t!("Clear subfolder filter"))
                    .accessibility_label(t!("Clear subfolder filter: {label}", label = label.clone()))
                    .on_click(cx.listener(|this, _, _, cx| this.set_folder_filter(None, cx)))
                    // A long name is cut, and not what says that a press takes the chip away.
                    .flex_shrink_1()
                    .min_w_0()
                    .child(
                        align_row(1.)
                            .min_w_0()
                            .child(div().min_w_0().truncate().child(isolate(label)))
                            .child(icon(IconName::X).size_3().flex_none()),
                    )
            })
    }

    /// The count of what the tab shows; empty until the scan is `ready`.
    pub(super) fn footer(&self, ready: bool, t: &theme::Tokens) -> impl IntoElement + use<> {
        let count = if ready {
            match self.tab {
                Tab::History => plural(self.entries.len(), "file"),
                Tab::Live => plural(self.live.len(), "change"),
            }
        } else {
            String::new()
        };
        div()
            .id("timeline-count")
            .role(Role::Status)
            .aria_label(count.clone())
            .test_support()
            .min_h(space(4.))
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(count)
    }

    /// The message for a scan that failed.
    pub(super) fn failed_message(error: &CoreError, t: &theme::Tokens) -> AnyElement {
        let reason = error.to_string();
        let headline = t!("Couldn't scan folder timeline");
        Self::message("timeline-error", Role::Alert, headline.clone(), 64.)
            .child(icon(IconName::TriangleAlert).size_6().text_color(t.destructive))
            .child(div().font_weight(FontWeight::MEDIUM).child(headline))
            .child(
                div()
                    .id("timeline-error-reason")
                    .role(Role::Status)
                    .aria_label(reason.clone())
                    .test_support()
                    .max_w(space(112.))
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(reason),
            )
            .into_any_element()
    }

    /// The box that filters what is listed by name or path.
    pub(super) fn search(&self, t: &theme::Tokens) -> impl IntoElement + use<> {
        Input::new(&self.query)
            .prefix(icon(IconName::Search).size_4().text_color(t.muted_foreground))
            .cleanable(true)
            .aria_label(t!("Filter files by name or path…"))
    }

    /// What is listed and the subfolder it is narrowed to, then how far back that goes.
    pub(super) fn toolbar(
        &self,
        report: Option<&TimelineReport>,
        (window_ms, loading): (i64, bool),
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let tabs = segmented(
            "timeline-tab",
            t!("Recent changes"),
            &self.tab,
            vec![
                Segment::new(Tab::History, t!("Changed files")).counted(report.map(|r| r.total_files_changed)),
                Segment::new(Tab::Live, t!("Live")).counted(report.map(|r| r.live_events.len())),
            ],
            move |tab, _, cx| {
                this.update(cx, |this, cx| {
                    this.tab = tab;
                    cx.notify();
                })
                .ok();
            },
            cx,
        );
        let chip = self.folder_chip(t, cx);
        row_start()
            .w_full()
            .flex_wrap()
            .justify_between()
            .items_center()
            .gap(space(2.))
            .child(
                row_start()
                    .min_w_0()
                    .gap(space(2.))
                    .child(div().flex_none().child(tabs))
                    .children(chip),
            )
            .child(Self::horizons(window_ms, loading, cx))
    }
}
