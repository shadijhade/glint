//! A grouped list's titles ([`group_titles`]). The title of the group whose rows are at the top of the list stays there
//! while they scroll by, and what is in view stays where it is while groups are folded.

use super::pointer::layout_rows;
use super::{FileList, Frame, ROW_HEIGHT, TabView};
use crate::components::group_titles::{self, TitleState};
use crate::explorer::{Line, Rows};
use crate::kit::prelude::*;
use crate::theme::Tokens;
use glint_model::groups::GroupHeader;
use glint_model::num::{nearest_f32, saturating_usize};
use gpui_kit::{ContentMask, UniformList, canvas};

/// The title that stays at the top of a list scrolled down by `scrolled`: the number of its group, and how much of its
/// line shows, as the title of the next group pushes it out. None where each title is in its own place: at the very top,
/// and in a list that isn't grouped.
fn on_top(rows: &Rows, scrolled: f32, line: f32) -> Option<(usize, f32)> {
    let headers = rows.headers();
    if scrolled <= 0. || line <= 0. {
        return None;
    }
    let at = |header: &GroupHeader| nearest_f32(header.line) * line;
    let next = headers.partition_point(|header| at(header) <= scrolled);
    let room = headers.get(next).map_or(line, |header| at(header) - scrolled);
    Some((next.checked_sub(1)?, room.min(line)))
}

/// How many lines at the top of the list are over the row `at` once it is scrolled to: the title that stays there, but not
/// over a title.
pub(super) fn over(rows: &Rows, at: usize) -> usize {
    usize::from(rows.is_grouped() && rows.folded_at(at).is_none())
}

/// Where a list goes that is scrolled down by `scrolled`, with lines `line` high, when the groups of `old` are folded as
/// in `new`, the same rows: what is at its top stays there, or the title of its group.
fn as_folded(old: &Rows, new: &Rows, scrolled: f32, line: f32) -> f32 {
    let top = (scrolled / line).floor();
    let into = scrolled - top * line;
    let there = |at: usize| nearest_f32(at) * line;
    match old.line(saturating_usize(top)) {
        Line::Header(group, _) => new
            .headers()
            .get(group)
            .map_or(scrolled, |header| there(header.line) + into),
        Line::Row(row) if new.folded_at(row).is_some() => there(layout_rows::line_of_row(new, row)),
        Line::Row(row) => there(layout_rows::line_of_row(new, row)) + into,
        Line::Hit(_) | Line::Blank => scrolled,
    }
}

impl FileList {
    /// Groups were folded or unfolded since the last frame: what was at the top of the view stays there. An item that a key
    /// unfolded the group of is brought into view.
    pub(super) fn stay_as_folded(&mut self, view: &TabView, window: &Window) {
        let old = &self.frame.rows;
        if self.frame.tab != view.id || !old.same_lists(&view.rows) || old.layout() == view.rows.layout() {
            return;
        }
        let line = f32::from(ROW_HEIGHT.to_pixels(window.rem_size())).max(1.);
        let scrolled = self.scroll_top();
        let top = as_folded(old, &view.rows, scrolled, line);
        if (top - scrolled).abs() > f32::EPSILON {
            self.scroll.0.borrow().base_handle.set_offset(point(px(0.), px(-top)));
        }
        if view.selection.len() == 1 {
            self.shown.scrolled_to = None;
        }
    }

    /// The row of `rows` at `at`, in window pixels. None beside the rows, and on a title, also on the one that stays at
    /// the top, over a row.
    pub(super) fn row_at(&self, rows: &Rows, at: Point<Pixels>, window: &Window) -> Option<usize> {
        let area = self.area.get();
        let line = f32::from(ROW_HEIGHT.to_pixels(window.rem_size()));
        let (scrolled, down) = (self.scroll_top(), f32::from(at.y - area.origin.y));
        let titled = on_top(rows, scrolled, line).map_or(0., |(_, shown)| shown);
        // A negative line is above the first row (the scroll's overshoot).
        let on = (down + scrolled) / line;
        (area.contains(&at) && down >= titled && on >= 0.)
            .then(|| layout_rows::row_of_line(rows, saturating_usize(on)))
            .flatten()
    }

    /// The lines of the list, with the title that stays at the top. They are cut off under it, so that whatever is
    /// behind the list is behind the title too.
    pub(super) fn titled(&self, lines: UniformList, cx: &mut Context<Self>) -> AnyElement {
        if !self.frame.rows.is_grouped() {
            return lines.into_any_element();
        }
        let list = cx.entity();
        canvas(
            move |place, window, cx| {
                let mut lines = lines.into_any_element();
                // They may scroll here, to bring a row into view.
                lines.prepaint_as_root(place.origin, place.size.into(), window, cx);
                let title = list.update(cx, |list, cx| list.title_on_top(place, window, cx));
                (lines, title)
            },
            |place, (mut lines, title), window, cx| {
                let Some((mut title, shown)) = title else {
                    lines.paint(window, cx);
                    return;
                };
                let bounds = Bounds::from_corners(place.origin + point(px(0.), shown), place.bottom_right());
                window.with_content_mask(Some(ContentMask { bounds }), |window| lines.paint(window, cx));
                title.paint(window, cx);
            },
        )
        .size_full()
        .into_any_element()
    }

    /// The title that stays at the top of `place`, where the lines are, and how much of it shows.
    fn title_on_top(
        &self,
        place: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(AnyElement, Pixels)> {
        let line = ROW_HEIGHT.to_pixels(window.rem_size());
        let rows = &self.frame.rows;
        let (group, shown) = on_top(rows, self.scroll_top(), f32::from(line))?;
        let header = rows.groups()?.headers.get(group)?;
        let shown = px(shown);
        let beside = |button| (button, cx.listener(Self::background_down));
        let [left, right, middle] = [MouseButton::Left, MouseButton::Right, MouseButton::Middle].map(beside);
        let mut title = div()
            .id("file-group-on-top")
            .size_full()
            // The pointer doesn't reach the row under it; the wheel does, and so do files that are dragged, which the list
            // takes.
            .when(!cx.has_active_drag(), InteractiveElement::block_mouse_except_scroll)
            .on_mouse_down(left.0, left.1)
            .on_mouse_down(right.0, right.1)
            .on_mouse_down(middle.0, middle.1)
            .child(Self::group_title(&self.frame, header, group, &self.frame.tokens, cx))
            .test_support()
            .into_any_element();
        let at = place.origin + point(px(0.), shown - line);
        title.prepaint_as_root(at, size(place.size.width, line).into(), window, cx);
        Some((title, shown))
    }

    /// A group's title line. What is beside its words is the empty part of the list.
    pub(super) fn group_title(
        frame: &Frame,
        header: &GroupHeader,
        index: usize,
        t: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let state = TitleState::of(&frame.rows, header, (&frame.selected, frame.focus_at), frame.inactive);
        group_titles::title(header, index, state, space(3.), t, cx)
    }
}
