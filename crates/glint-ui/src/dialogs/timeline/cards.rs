//! The changed files tab's top: the summary banner and the busiest folders' cards.

use super::*;

impl TimelineDialog {
    /// The summary banner and the busiest folders.
    pub(super) fn summary(
        &self,
        report: &TimelineReport,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let touched = t!(
            "{files} touched ({size})",
            files = plural(report.total_files_changed, "file"),
            size = format_size(report.total_bytes_changed)
        );
        let mut looked = t!(
            "Looked at {files} in {ms} ms",
            files = plural(report.files_scanned, "file"),
            ms = format!("{:.1}", report.elapsed_ms)
        )
        .to_string();
        if report.from_index {
            let _ = write!(looked, " · {}", t!("from the index"));
        }
        if report.stopped_early {
            let _ = write!(looked, " · {}", t!("stopped there: the folder has more"));
        }
        let banner = row_start()
            .id("timeline-summary")
            .role(Role::Group)
            .aria_label(format!("{touched}. {looked}"))
            .test_support()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(space(2.))
            .px(space(3.5))
            .py(space(2.5))
            .rounded(theme::size::RADIUS_LG)
            .border_1()
            .border_color(t.border)
            .bg(t.muted.opacity(0.2))
            .text_size(theme::size::XS)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(touched))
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
        let pct = bar_percent(folder.bytes_changed, busiest);
        let path = folder.path.clone();
        let open_path = folder.path.clone();
        let name = folder.name.clone();
        let size = format_size(folder.bytes_changed);
        let count = format_count(folder.files_changed);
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
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .when(i18n::is_rtl(), Styled::right_0)
                    .when(!i18n::is_rtl(), Styled::left_0)
                    .w(relative(pct / 100.))
                    .bg(t.warning.opacity(0.12)),
            )
            .child(
                row_start()
                    .relative()
                    .items_center()
                    .gap(space(1.))
                    .child(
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
                                            .text_color(t.warning)
                                            .child(size),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_size(theme::size::XXS)
                                            .text_color(t.muted_foreground)
                                            .child(format!("({count})")),
                                    ),
                            ),
                    )
                    .child(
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
                            })),
                    ),
            )
    }
}
