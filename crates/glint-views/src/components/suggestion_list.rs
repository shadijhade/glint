//! The list of suggestions beside a box that somebody is typing in: the tags there are, for a new one, and better names,
//! for an item being renamed. The keyboard stays in the box, whose view says which suggestion its arrows are on.

use crate::i18n;
use crate::kit::prelude::*;
use crate::theme::{self, Tokens};
use glint_model::num::nearest_f32;
use gpui_kit::accesskit::Live;

/// What is around the suggestions, in spacing units.
const PADDING: f32 = 1.;
/// Between the box and the list, and between the list and the window's edges.
const GAP: Pixels = px(4.);

/// Which side of its box a list is on, and how tall it can be there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    pub(crate) above: bool,
    pub(crate) room: Pixels,
}

impl Place {
    /// Below `field` when a list `tall` fits there, or else where there is more room. Above, it is over the whole `row`
    /// the box is in, whose other parts stay in sight.
    pub(crate) fn beside(field: Bounds<Pixels>, row: Bounds<Pixels>, tall: Pixels, window: Size<Pixels>) -> Self {
        let below = window.height - GAP - field.bottom() - GAP;
        let over = row.top() - GAP - GAP;
        let above = tall > below && over > below;
        Self {
            above,
            room: if above { over } else { below },
        }
    }

    /// `list` on that side of `field` and its `row`, which may have moved since, in the layer `z`. It arrives once for
    /// each `id`, and leaves.
    pub(crate) fn put<E>(
        self,
        field: Bounds<Pixels>,
        row: Bounds<Pixels>,
        id: impl Into<SharedString>,
        list: E,
        z: usize,
    ) -> AnyElement
    where
        E: IntoElement + Styled + 'static,
    {
        let id = id.into();
        let (under, over) = (field.bottom() + GAP, row.top() - GAP);
        // The corner of the list that is at the box's corner on that side, where lines begin.
        let (corner, at) = match (self.above, i18n::is_rtl()) {
            (false, false) => (Anchor::TopLeft, point(field.left(), under)),
            (false, true) => (Anchor::TopRight, point(field.right(), under)),
            (true, false) => (Anchor::BottomLeft, point(field.left(), over)),
            (true, true) => (Anchor::BottomRight, point(field.right(), over)),
        };
        let arriving = SharedString::from(format!("{id}-in"));
        deferred(
            anchored()
                .position(at)
                .anchor(corner)
                .snap_to_window_with_margin(GAP)
                .child(leaves(id, arrives(arriving, list, Arrival::pop()))),
        )
        .with_priority(z)
        .into_any_element()
    }
}

/// How tall a list of `count` suggestions is, each `high` in spacing units.
pub(crate) fn height(count: usize, high: f32, window: &Window) -> Pixels {
    space(high * nearest_f32(count) + 2. * PADDING).to_pixels(window.rem_size()) + px(2.)
}

/// A list called `name`, without its suggestions. A press on it leaves the keyboard in the box.
pub(crate) fn list(id: impl Into<ElementId>, name: SharedString, cx: &App) -> Stateful<Div> {
    let t = theme::tokens(cx);
    col()
        .id(id)
        .role(Role::ListBox)
        .aria_label(name)
        .occlude()
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .p(space(PADDING))
        .rounded(theme::size::RADIUS_FLOAT)
        .border_1()
        .border_color(t.stroke)
        .bg(t.popover)
        .text_color(t.popover_foreground)
        .text_start()
        .shadow(theme::elevation::floating(cx))
}

/// A suggestion called `name`, without what it shows. The arrows are on it when it `is_picked`.
pub(crate) fn suggestion(id: impl Into<ElementId>, name: SharedString, is_picked: bool, t: &Tokens) -> Stateful<Div> {
    align_row(2.)
        .id(id)
        .role(Role::ListBoxOption)
        .aria_label(name)
        .aria_selected(is_picked)
        // The keyboard stays in the box, so a screen reader has to be told.
        .when(is_picked, |row| row.aria_live(Live::Polite))
        .flex_none()
        .px(space(2.))
        .rounded(theme::size::RADIUS_SM)
        .cursor_pointer()
        .when(is_picked, |row| row.bg(t.accent))
        .hover(|row| row.bg(t.accent))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(top: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(20.), px(top)), size(px(200.), px(24.)))
    }

    /// The row of a box at `top`, which has a line over it.
    fn row(top: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(20.), px(top - 28.)), size(px(300.), px(52.)))
    }

    #[test]
    fn the_list_is_below_the_box_unless_it_only_fits_above() {
        let window = size(px(600.), px(500.));
        let below = Place::beside(field(100.), row(100.), px(200.), window);
        assert_eq!((below.above, below.room), (false, px(500. - 4. - 124. - 4.)));
        let above = Place::beside(field(400.), row(400.), px(200.), window);
        assert_eq!((above.above, above.room), (true, px(400. - 28. - 4. - 4.)));
    }

    #[test]
    fn a_list_that_fits_on_neither_side_is_where_there_is_more_room() {
        let window = size(px(600.), px(300.));
        assert!(!Place::beside(field(100.), row(100.), px(200.), window).above);
        assert!(Place::beside(field(200.), row(200.), px(200.), window).above);
    }
}
