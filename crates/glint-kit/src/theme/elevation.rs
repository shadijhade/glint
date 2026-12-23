//! Shadows for what sits above the sheet, as deep as the person chose ([`Depth`]). GPUI draws them outside the element, so
//! a parent that clips cuts them.

use super::{style, tokens};
use glint_model::style::Depth;
use gpui_kit::{App, BoxShadow, Hsla, Pixels, hsla, point, px};

fn shadow(y: f32, blur: f32, spread: f32, alpha: f32) -> BoxShadow {
    BoxShadow {
        color: hsla(240. / 360., 0.3, 0.02, alpha),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset: false,
    }
}

/// The shadow of a print that is stuck on: as sharp as the thing itself, down and to the side, in the color of text.
fn hard(by: Pixels, ink: Hsla) -> BoxShadow {
    BoxShadow {
        color: ink,
        offset: point(by, by),
        blur_radius: px(0.),
        spread_radius: px(0.),
        inset: false,
    }
}

/// How opaque a shadow is that is `light` in the light and `dark` in the dark.
fn strong(light: f32, dark: f32, cx: &App) -> f32 {
    light + (dark - light) * tokens(cx).darkness
}

/// Something resting on the sheet: a card, a thumbnail, a chip being dragged.
pub fn raised(cx: &App) -> Vec<BoxShadow> {
    match style(cx).depth {
        Depth::None => Vec::new(),
        Depth::Soft => vec![
            shadow(1., 2., 0., strong(0.08, 0.35, cx)),
            shadow(2., 6., -1., strong(0.06, 0.25, cx)),
        ],
        Depth::Deep => vec![
            shadow(2., 5., 0., strong(0.12, 0.42, cx)),
            shadow(8., 22., -4., strong(0.16, 0.45, cx)),
        ],
        Depth::Hard => vec![hard(px(2.), tokens(cx).foreground)],
    }
}

/// What a card that lies on the window is filled with: the veil that the sheet is. A hard shadow would be seen through it.
pub fn card_fill(cx: &App) -> Hsla {
    let t = tokens(cx);
    if is_hard(cx) { t.chrome.blend(t.sheet) } else { t.sheet }
}

/// What the chosen one of several options is filled with, on their trough: a raised part. A hard shadow would be seen through
/// it.
pub fn raised_fill(cx: &App) -> Hsla {
    let t = tokens(cx);
    if is_hard(cx) {
        t.background.blend(t.foreground.opacity(0.06)).blend(t.raised)
    } else {
        t.raised
    }
}

/// Whether a shadow is as sharp as what it is of.
pub(crate) fn is_hard(cx: &App) -> bool {
    style(cx).depth == Depth::Hard
}

/// Something floating over the window: a menu, the palette, a notice.
pub fn floating(cx: &App) -> Vec<BoxShadow> {
    match style(cx).depth {
        Depth::None => Vec::new(),
        Depth::Soft => vec![
            shadow(2., 6., 0., strong(0.06, 0.30, cx)),
            shadow(12., 32., -4., strong(0.16, 0.55, cx)),
        ],
        Depth::Deep => vec![
            shadow(4., 12., 0., strong(0.12, 0.40, cx)),
            shadow(28., 64., -10., strong(0.34, 0.75, cx)),
        ],
        Depth::Hard => vec![hard(px(4.), tokens(cx).foreground)],
    }
}
