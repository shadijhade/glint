//! The changed files tab's top: the summary banner and the busiest folders' cards.

use super::TimelineDialog;
use super::model::bar_percent;
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_core::timeline::{HotSubfolder, TimelineReport};
use glint_model::format::{format_count, format_duration, format_size, plural};

/// What the banner says was looked at and how long it took, and whether the index answered or the folder had more,
/// joined as the language joins facts on one line.
pub(super) fn looked(report: &TimelineReport) -> String {
    let mut parts = vec![t!(
        "Looked at {files} in {time}",
        files = plural(report.files_scanned, "file"),
        time = format_duration(report.elapsed_ms)
    )];
    if report.from_index {
        parts.push(t!("from the index"));
    }
    if report.stopped_early {
        parts.push(t!("stopped there: the folder has more"));
    }
    i18n::join(&parts, i18n::Separator::Dot)
}

/// How many files changed and what they weigh: "3 files touched (6.1 KB)".
pub(super) fn touched(report: &TimelineReport) -> SharedString {
    t!(
        "{files} touched ({size})",
        files = plural(report.total_files_changed, "file"),
        size = format_size(report.total_bytes_changed)
    )
}

/// What a screen reader hears for the banner: what changed, then what was looked at, set apart as it hears the facts
/// of one thing.
pub(super) fn banner_label(touched: &str, looked: &str) -> String {
    i18n::join(&[touched, looked], i18n::Separator::Comma)
}

impl TimelineDialog {
    /// The summary banner and the busiest folders.
    pub(super) fn summary(
        &self,
        report: &TimelineReport,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // Where nothing changed, the message in the list's place says so.
        let touched = (report.total_files_changed > 0).then(|| touched(report));
        let looked = looked(report);
        let label = touched
            .as_ref()
            .map_or_else(|| looked.clone(), |touched| banner_label(touched, &looked));
        let banner = row_start()
            .id("timeline-summary")
            .role(Role::Group)
            .aria_label(label)
            .test_support()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(space(2.))
            .text_size(theme::size::XS)
            .child(div().font_weight(FontWeight::SEMIBOLD).children(touched))
            .child(div().text_color(t.muted_foreground).child(looked));

        let busiest = report.hot_folders.first().map_or(1, |h| h.bytes_changed).max(1);
        let hot = (!report.hot_folders.is_empty()).then(|| {
            let cards: Vec<Div> = report
                .hot_folders
                .iter()
                .take(6)
                .enumerate()
                .map(|(ix, folder)| self.hot_card(ix, folder, busiest, t, cx))
                .collect();
            col()
                .gap(space(2.))
                .p(space(3.))
                .rounded(theme::size::RADIUS_LG)
                .border_1()
                .border_color(t.border)
                .bg(t.card)
                .child(
                    align_row(1.5)
                        .text_size(theme::size::XS)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(icon(IconName::Flame).size_3p5().text_color(t.warning))
                        .child(t!("Busiest folders (by bytes changed)")),
                )
                .child(
                    div()
                        .id("timeline-hot")
                        .role(Role::List)
                        .aria_label(t!("Busiest folders (by bytes changed)"))
                        .test_support()
                        .flex()
                        .flex_wrap()
                        .gap(space(1.5))
                        .children(cards),
                )
        });
        col().gap(space(3.)).child(banner).children(hot)
    }

    /// One busiest-folder card: a bar, its name and size, a button that filters to it and one that opens it.
    pub(super) fn hot_card(
        &self,
        ix: usize,
        folder: &HotSubfolder,
        busiest: u64,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = self
            .folder_filter
            .as_ref()
            .is_some_and(|f| f.to_lowercase() == folder.path.to_lowercase());
        div()
            .relative()
            .overflow_hidden()
            .w(relative(0.49))
            .min_w(space(48.))
            .flex_1()
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(if active { t.primary } else { t.border })
            .when(active, |this| this.bg(t.primary.opacity(0.05)))
            .child(Self::hot_bar(bar_percent(folder.bytes_changed, busiest), t))
            .child(
                row_start()
                    .relative()
                    .items_center()
                    .gap(space(1.))
                    .child(Self::hot_filter(ix, folder, active, t, cx))
                    .child(Self::hot_open(ix, folder, cx)),
            )
    }

    /// The bar behind a card: the folder's share of the busiest folder's changed bytes, from the reading side.
    fn hot_bar(pct: f32, t: &theme::Tokens) -> Div {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .when(i18n::is_rtl(), Styled::right_0)
            .when(!i18n::is_rtl(), Styled::left_0)
            .w(relative(pct / 100.))
            .bg(t.warning.opacity(0.12))
    }

    /// The button with the folder's name and size: it filters the list to the folder, or lifts the filter when
    /// it is on (`active`).
    fn hot_filter(ix: usize, folder: &HotSubfolder, active: bool, t: &theme::Tokens, cx: &mut Context<Self>) -> Button {
        let path = folder.path.clone();
        let name = folder.name.clone();
        let size = format_size(folder.bytes_changed);
        let count = format_count(folder.files_changed);
        Button::new(("timeline-hot", ix))
            .custom(
                ButtonCustomVariant::new(cx)
                    .color(t.accent.opacity(0.))
                    .foreground(t.foreground)
                    .hover(t.accent.opacity(0.5))
                    .active(t.accent),
            )
            .accessibility_label(t!("Only changes in {name}", name = name.clone()))
            .tooltip(path.clone())
            .toggled(active)
            .xsmall()
            .flex_1()
            .min_w_0()
            .justify_start()
            .on_click(cx.listener(move |this, _, _, cx| {
                let next = if active { None } else { Some(path.clone()) };
                this.set_folder_filter(next, cx);
            }))
            .child(
                align_row(2.)
                    .min_w_0()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(isolate(name)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::Tone::Amber.bar_text(t.dark))
                            .child(size),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(theme::size::XXS)
                            .text_color(t.muted_foreground)
                            .child(format!("({count})")),
                    ),
            )
    }

    /// The button that opens the folder in Glint.
    fn hot_open(ix: usize, folder: &HotSubfolder, cx: &mut Context<Self>) -> Button {
        let open_path = folder.path.clone();
        Button::new(("timeline-hot-open", ix))
            .ghost()
            .xsmall()
            .icon(IconName::FolderOpen)
            .tooltip(t!("Open folder in Glint"))
            .accessibility_label(t!("Open folder in Glint: {name}", name = folder.name.clone()))
            .on_click(cx.listener(move |this, _, window, cx| {
                // The dialog closes first, then the folder opens.
                window.close_dialog(cx);
                let navigate = this.effects.navigate.clone();
                navigate(&open_path, cx);
            }))
    }
}
