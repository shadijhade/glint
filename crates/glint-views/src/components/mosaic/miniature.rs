//! A mosaic in small: a picture of how the panes are laid out.

use crate::kit::prelude::*;
use crate::{i18n, theme};
use glint_model::mosaic::{Mosaic, Rect, Room};

/// How wide a miniature is for one pixel of its height, about as a window's files are.
const SHAPE: f32 = 1.25;
/// The least room between two of its panes, in pixels.
const LEAST_GAP: f32 = 1.5;

/// A picture of how the panes of `mosaic` are laid out, `across` wide, as an icon among words is. Pane `lit` is in `tone`,
/// and the others are fainter.
#[must_use]
pub fn miniature<T: Copy + PartialEq>(mosaic: &Mosaic<T>, lit: Option<T>, across: Pixels, tone: Hsla) -> Div {
    let (wide, tall) = (f32::from(across), f32::from(across) / SHAPE);
    // Whichever pane has the whole room now, all of them are in their places.
    let laid = mosaic.laid(&Room {
        rect: Rect::new(0., 0., wide, tall),
        gap: (wide / 12.).max(LEAST_GAP),
        least: 0.,
        rtl: i18n::is_rtl(),
    });
    let round = px((wide / 9.).clamp(1.5, 4.));
    let panes = laid.panes.into_iter().map(move |(pane, rect)| {
        let strength = if lit == Some(pane) { 1. } else { 0.38 };
        div()
            .absolute()
            .left(px(rect.x))
            .top(px(rect.y))
            .w(px(rect.w))
            .h(px(rect.h))
            .rounded(round)
            .bg(tone.opacity(strength))
    });
    div().relative().flex_none().w(across).h(px(tall)).children(panes)
}

/// [`miniature`] in the box an icon of `across` has, which it is in the middle of.
#[must_use]
pub fn as_icon<T: Copy + PartialEq>(mosaic: &Mosaic<T>, lit: Option<T>, across: Pixels, active: bool, cx: &App) -> Div {
    let t = theme::tokens(cx);
    let tone = if active { t.primary } else { t.muted_foreground };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(across)
        .child(miniature(mosaic, lit, across * 0.94, tone))
}
