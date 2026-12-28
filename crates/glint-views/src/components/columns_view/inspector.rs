//! The last column, for a file: its picture, what is known about it and the keys.

use super::{
    AnyElement, ColumnsView, Context, Extras, Face, FileEntry, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Role, SharedString, StatefulInteractiveElement, Styled, THUMB, Tab, TestSupportExt, Tone, Window,
    aware, col, div, explorer, head_of, icon, isolate, px, row_start, space, t, theme, thumbnail,
};
use crate::actions;
use crate::components::keyed::keyed;
use crate::components::menus::tooltip_under;

/// The keys that show more of the file.
fn ways_to_look() -> SharedString {
    keyed(
        "{0} shows it full size; {1} the preview pane.",
        &[&actions::QuickLook, &actions::TogglePreview],
    )
}

impl ColumnsView {
    /// The last column for a file: its thumbnail, what is known about it (the menu's head says it: type, size, size
    /// in pixels, length, lines, pages, each once it is found out), the badges the menu would show, and the keys.
    pub(super) fn inspector(&mut self, entry: &FileEntry, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::tokens(cx).clone();
        let look = self.thumbs.read(cx).look(entry, THUMB, window.scale_factor());
        let probed = aware::try_shared(cx).and_then(|aware| aware.read(cx).probed(entry).cloned());
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX));
        // No checksum verdict: a mismatch is said only in the right-click menu's head, never in passing.
        let head = head_of(
            std::slice::from_ref(entry),
            probed.as_ref(),
            &Extras {
                now,
                in_gallery: self.tab(explorer(cx).read(cx)).is_some_and(Tab::is_gallery),
                ..Extras::default()
            },
        );
        let badges = head.badges.iter().take(3).enumerate().map(|(ix, badge)| {
            let (fg, bg) = match badge.tone {
                Tone::Plain => (t.foreground, t.accent),
                Tone::Warn => (theme::Tone::Amber.bar_text(t.dark), t.warning.opacity(0.13)),
                Tone::Good => (t.success, t.success.opacity(0.13)),
            };
            let pill = row_start()
                .id(("columns-file-badge", ix))
                .role(Role::Label)
                .aria_label(badge.label.clone())
                .test_support()
                .flex_none()
                .h(px(20.))
                .px(space(2.))
                .gap(space(1.))
                .rounded_full()
                .bg(bg)
                .text_color(fg)
                .text_size(theme::size::XXS)
                .font_weight(FontWeight::MEDIUM)
                .child(icon(badge.icon).size(px(11.)).flex_none())
                .child(div().whitespace_nowrap().child(isolate(badge.label.clone())));
            match badge.tip.clone() {
                Some(tip) => pill.tooltip(move |window, cx| tooltip_under(tip.clone(), window, cx)),
                None => pill,
            }
        });
        let face = Face::of(entry, px(THUMB), cx);
        let picture = thumbnail::thumbnail_square(&look, &face, THUMB, 56., false, cx);
        let name = isolate(entry.name.clone());
        col()
            .id("columns-file")
            .role(Role::Group)
            .aria_label(t!("{name}, details", name = entry.name.clone()))
            .test_support()
            .gap(space(1.))
            .p(space(3.))
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(
                div()
                    .id("columns-file-picture")
                    .role(Role::Image)
                    .aria_label(entry.name.clone())
                    .test_support()
                    .flex()
                    .justify_center()
                    .pb(space(2.))
                    .child(picture),
            )
            .child(
                // On up to three lines, as there is room, and all of it in the tip. The picture says it for a reader.
                div()
                    .id("columns-file-name")
                    .tooltip({
                        let name = name.clone();
                        move |window, cx| tooltip_under(name.clone(), window, cx)
                    })
                    .test_support()
                    .w_full()
                    .overflow_hidden()
                    .text_ellipsis()
                    .line_clamp(3)
                    .text_size(theme::size::SM)
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.foreground)
                    .child(name),
            )
            .child(
                div()
                    .id("columns-file-facts")
                    .role(Role::Label)
                    .aria_label(head.line())
                    .test_support()
                    .child(isolate(head.line())),
            )
            .child(
                row_start()
                    .flex_wrap()
                    .gap(space(1.))
                    .py(space(1.))
                    .children(badges)
                    .children(head.changed.clone().map(|changed| div().child(isolate(changed)))),
            )
            .child(div().child(ways_to_look()))
            .into_any_element()
    }
}
