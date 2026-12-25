//! The list's lines: a changed or equal line, the gutter, and one side's half of a line.

use super::helpers::{clipped, side_tone};
use super::{Frame, TextPane};
use crate::dialogs::compare_files::LINE;
use crate::dialogs::compare_files::analysis::{Item, Mark, Shaped, marks};
use crate::kit::label_and_value;
use crate::kit::prelude::*;
use crate::{i18n, t, theme};
use gpui_kit::{HighlightStyle, StyledText};
use std::ops::Range;

impl TextPane {
    /// The list's line `vix`.
    pub(super) fn row(vix: usize, frame: &Frame, cx: &mut Context<Self>) -> AnyElement {
        let t = &frame.t;
        match frame.items.get(vix).copied() {
            None => div().into_any_element(),
            Some(Item::Fold { start, count, .. }) => {
                let label = super::fold_label(count);
                let ring = t.ring;
                row()
                    .id(("compare-fold", vix))
                    .role(Role::Button)
                    .aria_label(label.clone())
                    .test_support()
                    .tab_index(0)
                    .border_1()
                    .border_color(transparent_black())
                    .focus_visible(move |style| style.border_color(ring))
                    .h(LINE)
                    .w_full()
                    .gap(space(1.5))
                    .justify_center()
                    .bg(t.muted.opacity(0.4))
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .cursor_pointer()
                    .hover({
                        let (bg, ink) = (t.muted.opacity(0.8), t.foreground);
                        move |style| style.bg(bg).text_color(ink)
                    })
                    .on_click(cx.listener(move |this, _, window, cx| this.unfold(start, window, cx)))
                    .child(icon(IconName::UnfoldVertical).size_3())
                    .child(label)
                    .into_any_element()
            }
            Some(Item::Row { row: row_ix, block }) => {
                let [l, r] = frame.analysis.compare.rows.get(row_ix).copied().unwrap_or([None, None]);
                let current = block.is_some() && block == frame.at;
                let left = Self::half(vix, 0, l, block, frame, cx);
                let right = Self::half(vix, 1, r, block, frame, cx);
                let describe = |side: usize, line: Option<u32>| -> SharedString {
                    match line.and_then(|n| frame.analysis.lines(side).get(n as usize).map(|text| (n, text))) {
                        Some((n, text)) => label_and_value(&(n + 1).to_string(), &clipped(text, 120)),
                        None => SharedString::default(),
                    }
                };
                let label = t!("{left} | {right}", left = describe(0, l), right = describe(1, r));
                let gutter = Self::gutter(t);
                row()
                    .id(("compare-row", vix))
                    .role(Role::Row)
                    .aria_label(label)
                    .when(block.is_some(), |this| this.aria_selected(current))
                    .test_support()
                    .h(LINE)
                    .w_full()
                    .flex_none()
                    .child(left)
                    .child(gutter)
                    .child(right)
                    .when(current, |this| this.relative().child(Self::outline(vix, block, frame)))
                    .into_any_element()
            }
        }
    }

    /// The line around the current change, as far as it goes along row `vix`: down both its sides, over its first row and
    /// under its last. It lies over the row, whose words stay where they are.
    fn outline(vix: usize, block: Option<usize>, frame: &Frame) -> impl IntoElement + use<> {
        let goes_on = |at: Option<usize>| {
            let beside = at.and_then(|at| frame.items.get(at));
            matches!(beside, Some(Item::Row { block: other, .. }) if *other == block)
        };
        div()
            .absolute()
            .inset_0()
            .border_l_1()
            .border_r_1()
            .when(!goes_on(vix.checked_sub(1)), Styled::border_t_1)
            .when(!goes_on(vix.checked_add(1)), Styled::border_b_1)
            .border_color(frame.t.primary.opacity(0.5))
    }

    /// The middle strip of a row, between the two files.
    pub(super) fn gutter(t: &theme::Tokens) -> impl IntoElement {
        div()
            .w(space(2.))
            .h_full()
            .flex_none()
            .border_l_1()
            .border_r_1()
            .border_color(t.border)
            .bg(t.chrome.opacity(0.4))
    }

    /// One half of a row: the line number and the line, tinted when it changed, with its changed words marked. It has
    /// no hover text: the row's name says both lines, and a tooltip for each row would be one more element a line.
    pub(super) fn half(
        vix: usize,
        side: usize,
        line: Option<u32>,
        block: Option<usize>,
        frame: &Frame,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = &frame.t;
        let Some(line) = line.map(|l| l as usize) else {
            // Nothing on this side across from the other side's line.
            return div()
                .flex_1()
                .min_w_0()
                .h_full()
                .bg(t.muted.opacity(0.5))
                .into_any_element();
        };
        let text = frame.analysis.lines(side).get(line).map_or("", String::as_str);
        let changes = frame.analysis.changes(side, line);
        let tone = side_tone(side);
        let shaped = Shaped::new(text);
        let finds: Vec<Range<usize>> = frame
            .words
            .as_ref()
            .map_or_else(Vec::new, |words| words.places(text).collect());
        let runs = marks(&shaped, changes.map_or(&[][..], Vec::as_slice), &finds);
        let (change_color, find_color) = (tone.opacity(0.35), theme::match_tone(t));
        let highlights: Vec<(Range<usize>, HighlightStyle)> = runs
            .into_iter()
            .map(|(range, mark)| {
                let color = if mark == Mark::Find { find_color } else { change_color };
                (
                    range,
                    HighlightStyle {
                        background_color: Some(color),
                        ..Default::default()
                    },
                )
            })
            .collect();
        let shown = if shaped.text.is_empty() {
            " ".to_string()
        } else {
            shaped.text
        };
        let content = div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .pr(space(2.))
            .child(StyledText::new(shown).with_highlights(highlights));
        // The scroll bar is at the left in Arabic, before the first file's line numbers.
        let before = if side == 0 && i18n::is_rtl() { 3. } else { 0. };
        row()
            .id(("compare-half", vix * 2 + side))
            .test_support()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .when(changes.is_some(), |this| this.bg(tone.opacity(0.10)))
            .child(
                div()
                    .ml(space(before))
                    .w(space(12.))
                    .flex_none()
                    .pr(space(2.))
                    .text_right()
                    .text_color(t.muted_foreground.opacity(0.7))
                    .child((line + 1).to_string()),
            )
            .child(content)
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.pick(block, window, cx)))
            .into_any_element()
    }
}
