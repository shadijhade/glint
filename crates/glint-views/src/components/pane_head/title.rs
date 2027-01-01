//! The folder's name as a theme has heads written: with a shadow under it, a light round it, a line round its letters,
//! or in colors that run along it.

use crate::kit::prelude::*;
use crate::theme;
use glint_model::num::nearest_f32;
use glint_model::style::HeadEffect;
use gpui_kit::{HighlightStyle, Rgba, StyledText, auto};

/// Where the copies of the name are that make a light round it, or a line round its letters: across and down, as shares
/// of how far out they are.
pub(crate) const ROUND: [(f32, f32); 8] = [
    (-1., 0.),
    (1., 0.),
    (0., -1.),
    (0., 1.),
    (-0.7, -0.7),
    (0.7, -0.7),
    (-0.7, 0.7),
    (0.7, 0.7),
];

/// The room that a name has round it for what is drawn round its letters. It takes none from what is beside the name.
const ROOM: Pixels = px(3.);

/// How much of the way to the accent the last letter of a name is, where colors run along it.
const TO_ACCENT: f32 = 0.85;

/// `title`, which has the name's font and cuts what it has no room for, saying `name` as the theme has heads written.
pub(super) fn written<E: Styled + ParentElement>(title: E, name: &SharedString, t: &theme::Tokens, cx: &App) -> E {
    // A copy of the name that is `far` pixels from it, the way `at` says: it is cut where the name is.
    let copy = |at: (f32, f32), far: f32, color: Hsla| {
        let (across, down) = (px(at.0 * far), px(at.1 * far));
        div()
            .absolute()
            .top(ROOM + down)
            .bottom(ROOM - down)
            .left(ROOM + across)
            .right(ROOM - across)
            .truncate()
            .text_color(color)
            .child(name.clone())
    };
    // Room round the name that nothing beside it gives up. With it the name is wider than what it is in, which it goes out of by
    // as much: it ends where that does all the same, and isn't cut for it.
    let roomy = |title: E| title.relative().p(ROOM).m(-ROOM).max_w(auto());
    match theme::head(cx).effect {
        HeadEffect::None => title.child(name.clone()),
        HeadEffect::Gradient => title.child(in_colors(name, t.foreground, t.primary)),
        HeadEffect::Shadow => roomy(title)
            .child(copy((0.4, 1.), 2., black().opacity(0.4)))
            .child(name.clone()),
        HeadEffect::Glow => roomy(title)
            .children(ROUND.iter().map(|at| copy(*at, 2., t.primary.opacity(0.2))))
            .child(name.clone()),
        HeadEffect::Outline => roomy(title)
            .children(ROUND.iter().map(|at| copy(*at, 1., t.background.opacity(1.))))
            .child(name.clone()),
    }
}

/// `name` with its letters in colors that run `from` one toward another.
fn in_colors(name: &SharedString, from: Hsla, to: Hsla) -> StyledText {
    let last = nearest_f32(name.chars().count().max(2) - 1);
    let runs = name.char_indices().enumerate().map(|(nth, (at, letter))| {
        let color = mix(from, to, nearest_f32(nth) / last * TO_ACCENT);
        let look = HighlightStyle {
            color: Some(color),
            ..HighlightStyle::default()
        };
        (at..at + letter.len_utf8(), look)
    });
    StyledText::new(name.clone()).with_highlights(runs.collect::<Vec<_>>())
}

/// The color that is `share` of the way from `a` to `b`.
fn mix(a: Hsla, b: Hsla, share: f32) -> Hsla {
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    let between = |a: f32, b: f32| a + (b - a) * share;
    Hsla::from(Rgba {
        r: between(a.r, b.r),
        g: between(a.g, b.g),
        b: between(a.b, b.b),
        a: between(a.a, b.a),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_run_from_the_first_letter_toward_the_other_color_and_never_reach_it() {
        let (ink, accent) = (black(), white());
        assert_eq!(mix(ink, accent, 0.), ink);
        let most = Rgba::from(mix(ink, accent, TO_ACCENT));
        assert!((most.r - TO_ACCENT).abs() < 0.01, "{most:?}");
    }
}
