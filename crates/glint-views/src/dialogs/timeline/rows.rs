//! The rows of the two lists: a changed file and a live event.

use super::model::relative_folder;
use super::{ROW_HEIGHT, TimelineDialog};
use crate::kit::prelude::*;
use crate::kit::{label_and_value, one_line};
use crate::{i18n, t, theme};
use glint_core::timeline::{Change, LiveFsEvent, TimelineEntry};
use glint_model::format::{format_date, format_full_date, format_size};

impl TimelineDialog {
    /// A changed file's row.
    pub(super) fn entry_row(
        slot: usize,
        item: &TimelineEntry,
        root: &str,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mono = theme::mono_font(cx);
        let folder = relative_folder(root, &item.folder);
        let when = format_date(item.modified, None, i18n::language());
        let size = format_size(item.size);
        row_start()
            .id(("timeline-entry", slot))
            .role(Role::Group)
            .aria_label(i18n::join(
                &[item.name.as_str(), &size, &folder, &when],
                i18n::Separator::Comma,
            ))
            .test_support()
            .w_full()
            .h(space(ROW_HEIGHT))
            .items_center()
            .gap(space(3.))
            .px(space(3.))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .hover(|style| style.bg(t.accent))
            .child(Self::entry_name(slot, item, size, folder, &mono, t))
            .child(Self::entry_date(slot, item.modified, when, mono, t))
            .child(Self::entry_buttons(slot, item, cx))
            .into_any_element()
    }

    /// A changed file's name and size, and the folder it is in under them.
    fn entry_name(
        slot: usize,
        item: &TimelineEntry,
        size: String,
        folder: String,
        mono: &SharedString,
        t: &theme::Tokens,
    ) -> Div {
        col()
            .flex_1()
            .min_w_0()
            .align_start()
            .child(
                align_row(2.)
                    .max_w_full()
                    .child(
                        div()
                            .min_w_0()
                            .font_weight(FontWeight::MEDIUM)
                            .child(one_line(("timeline-entry-name", slot), isolate(item.name.clone()))),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_family(mono.clone())
                            .text_size(theme::size::XXS)
                            .text_color(t.muted_foreground)
                            .child(size),
                    ),
            )
            .child(
                div()
                    .max_w_full()
                    .font_family(mono.clone())
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .child(one_line(("timeline-entry-folder", slot), isolate(folder))),
            )
    }

    /// When the file changed, with the full date in a tooltip.
    fn entry_date(slot: usize, modified: i64, when: String, mono: SharedString, t: &theme::Tokens) -> impl IntoElement {
        let tip = format_full_date(modified);
        div()
            .id(("timeline-entry-date", slot))
            .flex_none()
            .font_family(mono)
            .text_size(theme::size::XXS)
            .text_color(t.muted_foreground)
            .tooltip(move |window, cx| tooltip(tip.clone().into(), window, cx))
            .child(when)
    }

    /// The buttons that open the file's location, in Glint and in File Explorer.
    fn entry_buttons(slot: usize, item: &TimelineEntry, cx: &mut Context<Self>) -> impl IntoElement {
        let (reveal_path, show_path) = (item.path.clone(), item.path.clone());
        align_row(0.5)
            .flex_none()
            .child(
                Button::new(("timeline-entry-reveal", slot))
                    .ghost()
                    .xsmall()
                    .icon(IconName::FolderInput)
                    .tooltip(t!("Open file location"))
                    .accessibility_label(t!("Open file location of {name}", name = item.name.clone()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        window.close_dialog(cx);
                        let reveal = this.effects.reveal.clone();
                        reveal(&reveal_path, cx);
                    })),
            )
            .child(
                Button::new(("timeline-entry-explorer", slot))
                    .ghost()
                    .xsmall()
                    .icon(IconName::FolderOpen)
                    .tooltip(t!("Show in File Explorer"))
                    .accessibility_label(t!("Show in File Explorer: {name}", name = item.name.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let show = this.effects.show_in_file_explorer.clone();
                        show(&show_path, cx);
                    })),
            )
    }

    /// A live event's row.
    pub(super) fn live_row(slot: usize, event: &LiveFsEvent, t: &theme::Tokens, cx: &mut Context<Self>) -> AnyElement {
        let mono = theme::mono_font(cx);
        let (word, icon_name, tone) = match event.kind {
            Change::Created => (t!("created"), IconName::FilePlus, t.success),
            Change::Deleted => (t!("deleted"), IconName::FileX, t.destructive),
            Change::Modified => (t!("modified"), IconName::FilePen, t.primary),
        };
        let full = format_full_date(event.timestamp_ms);
        let reveal_path = event.path.clone();
        let deleted = event.kind == Change::Deleted;
        row_start()
            .id(("timeline-live", slot))
            .role(Role::Group)
            .aria_label(label_and_value(
                &word,
                &i18n::join(&[&event.name, &event.path], i18n::Separator::Comma),
            ))
            .test_support()
            .w_full()
            .h(space(ROW_HEIGHT))
            .items_center()
            .gap(space(3.))
            .px(space(3.))
            .border_b_1()
            .border_color(t.border)
            .text_size(theme::size::XS)
            .child(
                align_row(1.)
                    .flex_none()
                    .px(space(1.5))
                    .py(space(0.5))
                    .rounded(theme::size::RADIUS_SM)
                    .bg(tone.opacity(0.15))
                    .text_color(tone)
                    .font_family(mono.clone())
                    .text_size(theme::size::XXS)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon(icon_name).size_3())
                    .child(word.to_uppercase()),
            )
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .align_start()
                    .child(
                        div()
                            .max_w_full()
                            .font_weight(FontWeight::MEDIUM)
                            .child(one_line(("timeline-live-name", slot), isolate(event.name.clone()))),
                    )
                    .child(
                        div()
                            .max_w_full()
                            .font_family(mono.clone())
                            .text_size(theme::size::XXS)
                            .text_color(t.muted_foreground)
                            .child(one_line(("timeline-live-path", slot), isolate(event.path.clone()))),
                    ),
            )
            .children(event.size.map(|size| {
                div()
                    .flex_none()
                    .font_family(mono.clone())
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .child(format_size(size))
            }))
            .child(
                div()
                    .flex_none()
                    .font_family(mono)
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .child(full),
            )
            .when(!deleted, |this| {
                this.child(
                    Button::new(("timeline-live-reveal", slot))
                        .ghost()
                        .xsmall()
                        .icon(IconName::FolderInput)
                        .tooltip(t!("Open file location"))
                        .accessibility_label(t!("Open file location of {name}", name = event.name.clone()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            window.close_dialog(cx);
                            let reveal = this.effects.reveal.clone();
                            reveal(&reveal_path, cx);
                        })),
                )
            })
            .into_any_element()
    }
}
