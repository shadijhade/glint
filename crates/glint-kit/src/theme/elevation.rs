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

/// How opaque a shadow is that is `light` in the light and `dark` in the dark.
fn strong(light: f32, dark: f32, cx: &App) -> f32 {
    light + (dark - light) * tokens(cx).darkness
}

/// Something resting on the sheet: a card, a thumbnail, a chip being dragged.
pub fn raised(cx: &App) -> Vec<BoxShadow> {
    vec![
        shadow(1., 2., 0., strong(0.08, 0.35, cx)),
        shadow(2., 6., -1., strong(0.06, 0.25, cx)),
    ]
}

/// Something floating over the window: a menu, the palette, a notice.
pub fn floating(cx: &App) -> Vec<BoxShadow> {
    vec![
        shadow(2., 6., 0., strong(0.06, 0.30, cx)),
        shadow(12., 32., -4., strong(0.16, 0.55, cx)),
    ]
}
