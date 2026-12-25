//! The find bar, and the minimap strip beside the list.

use super::TextPane;
use super::helpers::side_tone;
use crate::dialogs::compare_files::analysis::Analysis;
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use glint_model::format::{format_count, plural};
use gpui_kit::{Bounds, MouseButton, MouseDownEvent, canvas, fill, point};
use std::sync::Arc;

impl TextPane {
    /// The find box's bar (`Inline search bar`).
    pub(super) fn find_bar(&self, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.find.matches.len();
        let status = (!self.find.input.read(cx).value().is_empty()).then(|| {
            let text = if count > 0 {
                t!(
                    "{n} of {matches}",
                    n = format_count(self.find.current.map_or(1, |c| c + 1).min(count)),
                    matches = plural(count, "matching row")
                )
            } else {
                t!("No matches")
            };
            div()
                .id("compare-find-status")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .child(text)
        });
        row_start()
            .id("compare-find-bar")
            .role(Role::Search)
            .aria_label(t!("Find in files"))
            .test_support()
            .w_full()
            .h(space(10.))
            .flex_none()
            .gap(space(2.))
            .px(space(3.5))
            .border_b_1()
            .border_color(t.border)
            .bg(t.chrome.opacity(0.4))
            .text_size(theme::size::XS)
            .child(icon(IconName::Search).size_3p5().text_color(t.muted_foreground))
            .child(
                Input::new(&self.find.input)
                    .small()
                    .w(space(64.))
                    .aria_label(t!("Find text in either file…")),
            )
            .children(status)
            .child(
                Button::new("compare-find-previous")
                    .ghost()
                    .xsmall()
                    .icon(IconName::ChevronUp)
                    .disabled(count == 0)
                    .tooltip(t!("Previous match (Shift+Enter)"))
                    .accessibility_label(t!("Previous match (Shift+Enter)"))
                    .on_click(cx.listener(|this, _, window, cx| this.find_step(-1, window, cx))),
            )
            .child(
                Button::new("compare-find-next")
                    .ghost()
                    .xsmall()
                    .icon(IconName::ChevronDown)
                    .disabled(count == 0)
                    .tooltip(t!("Next match (Enter)"))
                    .accessibility_label(t!("Next match (Enter)"))
                    .on_click(cx.listener(|this, _, window, cx| this.find_step(1, window, cx))),
            )
            .child(div().flex_1())
            .child(
                Button::new("compare-find-close")
                    .ghost()
                    .xsmall()
                    .icon(IconName::X)
                    .tooltip(t!("Close find bar (Esc)"))
                    .accessibility_label(t!("Close find bar (Esc)"))
                    .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))),
            )
    }

    /// The minimap beside the list: a mark for every change, red for lines only the left has, green for the
    /// right's, amber for both; click to go there.
    pub(super) fn minimap_strip(
        &self,
        analysis: &Arc<Analysis>,
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (blocks, at) = (analysis.clone(), self.at);
        let total = glint_model::num::nearest_f32(analysis.compare.rows.len().max(1));
        let colors = (theme::Tailwind::Amber500.hsla(), side_tone(0), side_tone(1), t.primary);
        let cell = self.minimap.clone();
        div()
            .id("compare-minimap")
            .role(Role::Group)
            .aria_label(t!("Diff minimap — click to jump to change"))
            .test_support()
            .w(space(3.))
            .flex_none()
            .h_full()
            .map(|strip| {
                if i18n::is_rtl() {
                    strip.border_r_1()
                } else {
                    strip.border_l_1()
                }
            })
            .border_color(t.border)
            .bg(t.chrome.opacity(0.5))
            .cursor_pointer()
            .tooltip(|window, cx| tooltip(t!("Diff minimap — click to jump to change"), window, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| this.minimap_click(event.position.y, cx)),
            )
            .child(
                canvas(
                    move |bounds, _, _| cell.set(bounds),
                    move |bounds, (), window, _| {
                        let mut last: Option<(i32, usize)> = None;
                        for (index, block) in blocks.blocks.iter().enumerate() {
                            let top = bounds.size.height * (glint_model::num::nearest_f32(block.start_row) / total);
                            let height = (bounds.size.height
                                * (glint_model::num::nearest_f32(block.end_row - block.start_row) / total))
                                .max(px(2.));
                            // Past a thousand changes many share a pixel; one quad per pixel is enough.
                            let bucket = glint_model::num::saturating_i32(f32::from(top).floor());
                            let kind = usize::from(block.left_range.1 > block.left_range.0) * 2
                                + usize::from(block.right_range.1 > block.right_range.0);
                            if index != at.unwrap_or(usize::MAX) && last == Some((bucket, kind)) {
                                continue;
                            }
                            last = Some((bucket, kind));
                            let color = match kind {
                                3 => colors.0,
                                2 => colors.1,
                                _ => colors.2,
                            }
                            .opacity(0.8);
                            let origin = point(bounds.origin.x + px(2.), bounds.origin.y + top);
                            let size = size(bounds.size.width - px(4.), height);
                            let shade = if at == Some(index) { colors.3 } else { color };
                            window.paint_quad(fill(Bounds { origin, size }, shade));
                        }
                    },
                )
                .size_full(),
            )
    }
}
