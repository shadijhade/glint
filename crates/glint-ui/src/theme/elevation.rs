//! Shadows for what sits above the sheet. GPUI draws them outside the element, so a parent that clips cuts them.

use super::tokens;
use gpui_kit::{App, BoxShadow, hsla, point, px};

fn shadow(y: f32, blur: f32, spread: f32, alpha: f32) -> BoxShadow {
    BoxShadow {
        color: hsla(240. / 360., 0.3, 0.02, alpha),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    }
}

/// Something resting on the sheet: a card, a thumbnail, a chip being dragged.
pub fn raised(cx: &App) -> Vec<BoxShadow> {
    let dark = tokens(cx).dark;
    vec![
        shadow(1., 2., 0., if dark { 0.35 } else { 0.08 }),
        shadow(2., 6., -1., if dark { 0.25 } else { 0.06 }),
    ]
}

/// Something floating over the window: a menu, the palette, a notice.
pub fn floating(cx: &App) -> Vec<BoxShadow> {
    let dark = tokens(cx).dark;
    vec![
        shadow(2., 6., 0., if dark { 0.30 } else { 0.06 }),
        shadow(12., 32., -4., if dark { 0.55 } else { 0.16 }),
    ]
}
