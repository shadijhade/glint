//! The small sign of a label or a tag, in its color: a dot, or a ribbon like a bookmark's where that was chosen in
//! Settings → Labels. Everything that draws a label or a tag draws its sign with this, so that one switch is for all of it.

use crate::kit::prelude::*;
use crate::{art, state};

/// How much higher a ribbon is than it is wide.
const HIGH: f32 = 1.5;
/// The widest a ribbon is, in the units of [`space`]. As wide as the largest dots are, it would be higher than its line.
const WIDEST: f32 = 2.5;

/// Whether labels and tags have ribbons rather than dots.
pub(crate) fn has_ribbons(cx: &App) -> bool {
    state::settings(cx).marks.ribbons
}

/// The sign of a label or a tag in its `color`: a dot as wide as `across`, or the ribbon in its place.
pub(crate) fn mark_sign(color: Hsla, across: Rems, cx: &App) -> Div {
    if has_ribbons(cx) {
        ribbon(across, Some(color), None)
    } else {
        div().flex_none().size(across).rounded_full().bg(color)
    }
}

/// A ribbon where a dot as wide as `across` would be: full of its label's color, or empty for no label, with an `edge` of
/// this color where it has one.
pub(crate) fn ribbon(across: Rems, color: Option<Hsla>, edge: Option<Hsla>) -> Div {
    let wide = if across.0 > space(WIDEST).0 {
        space(WIDEST)
    } else {
        across
    };
    let part = |path: &'static str, color: Hsla| {
        let part = svg().path(path).text_color(color);
        part.absolute().top_0().left_0().size_full()
    };
    div()
        .relative()
        .flex_none()
        .w(wide)
        .h(wide * HIGH)
        .children(color.map(|color| part(art::RIBBON, color)))
        .children(edge.map(|edge| part(art::RIBBON_LINE, edge)))
}
