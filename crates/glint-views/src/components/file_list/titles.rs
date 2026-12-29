//! A grouped list's titles. A press on one selects its group, and the title of the group whose rows are at the top of the
//! list stays there while they scroll by.

use super::cells::header_count;
use super::pointer::layout_rows;
use super::{FileList, ROW_HEIGHT};
use crate::components::menus::tooltip_under;
use crate::explorer::Rows;
use crate::kit::prelude::*;
use crate::theme::Tokens;
use crate::{t, theme};
use glint_model::groups::GroupHeader;
use glint_model::num::{nearest_f32, saturating_usize};
use gpui_kit::{ContentMask, UniformList, canvas};

/// The title that stays at the top of a list scrolled down by `scrolled`: the number of its group, and how much of its
/// line shows, as the title of the next group pushes it out. None where each title is in its own place: at the very top,
/// and in a list that isn't grouped.
fn on_top(rows: &Rows, scrolled: f32, line: f32) -> Option<(usize, f32)> {
    let headers = &rows.groups().filter(|_| rows.is_grouped())?.headers;
    if scrolled <= 0. || line <= 0. {
        return None;
    }
    // A title is on the line above its group's first row.
    let at = |header: &GroupHeader| (nearest_f32(layout_rows::line_of_row(rows, header.first)) - 1.) * line;
    let next = headers.partition_point(|header| at(header) <= scrolled);
    let room = headers.get(next).map_or(line, |header| at(header) - scrolled);
    Some((next.checked_sub(1)?, room.min(line)))
}

impl FileList {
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
            .child(Self::group_title(header, group, &self.frame.tokens, cx))
            .test_support()
            .into_any_element();
        let at = place.origin + point(px(0.), shown - line);
        title.prepaint_as_root(at, size(place.size.width, line).into(), window, cx);
        Some((title, shown))
    }

    /// A group's title line: its name, how many items it has and their size. A press on these selects the group; the
    /// rest of the line is the empty part of the list.
    pub(super) fn group_title(header: &GroupHeader, index: usize, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let counted = header_count(header.count, (header.size > 0).then_some(header.size));
        let (first, over) = (header.first, t.accent);
        let words = row_start()
            .id(("file-group-title", index))
            .role(Role::Button)
            .aria_label(t!("Select the whole group"))
            .aria_description(header.label.clone())
            .ms(-1.5)
            .px(space(1.5))
            .gap(space(2.))
            .rounded(theme::size::RADIUS_SM)
            .hover(move |style| style.bg(over))
            .tooltip(|window, cx| tooltip_under(t!("Select the whole group"), window, cx))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    this.take_focus(window, cx);
                    let rows = this.frame.rows.clone();
                    let add = event.modifiers.control || event.modifiers.platform;
                    this.explorer
                        .update(cx, |explorer, cx| explorer.select_group(&rows, first, add, cx));
                }),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(t.foreground)
                    .child(isolate(header.label.clone())),
            )
            .child(div().text_color(t.muted_foreground).child(counted.clone()))
            .test_support();
        // Named groups, so a screen reader hears which kind the rows after one belong to.
        row_start()
            .id(("file-group", index))
            .role(Role::Group)
            .aria_label(header.label.clone())
            .aria_description(counted)
            .w_full()
            .h(ROW_HEIGHT)
            .flex_none()
            .items_end()
            .px(space(3.))
            .pb(space(1.))
            .border_b_1()
            .border_color(t.border.opacity(0.7))
            .text_size(theme::size::XS)
            .child(words)
            .test_support()
            .into_any_element()
    }
}
