//! A bar that says how much of something there is: how full a drive is, how far a copy is. It is drawn as the theme has
//! its meters: one even bar, blocks that light up one after the other, a bar with stripes, or a thin line.

use super::row_start;
use crate::theme;
use glint_model::style::MeterStyle;
use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Hsla, PathBuilder, Pixels, Rems, canvas, div, hsla, point, px, relative};

/// How many blocks a meter of blocks has.
const BLOCKS: u8 = 12;
/// The room between two blocks.
const BETWEEN: Pixels = px(2.);
/// How high a thin meter is.
const THIN: Pixels = px(2.);
/// How wide a stripe is, and the room between two.
const STRIPE: Pixels = px(5.);

/// Whether the theme's meters are blocks: then one is drawn whole ([`blocks`]), with nothing that grows in it.
#[must_use]
pub fn is_of_blocks(cx: &App) -> bool {
    theme::meter_style(cx) == MeterStyle::Segmented
}

/// What a meter `high` is filled in, in `color`: its [`filled`] part is put in it. Not for a meter of blocks.
#[must_use]
pub fn track(high: Rems, color: Hsla, cx: &App) -> Div {
    let track = row_start().w_full().overflow_hidden().bg(color);
    match theme::meter_style(cx) {
        MeterStyle::Smooth | MeterStyle::Segmented => track.h(high).rounded_full(),
        MeterStyle::Striped => track.h(high).rounded(px(2.)),
        MeterStyle::Thin => track.h(THIN),
    }
}

/// The part of a meter that says how much there is, in `color`: whoever shows it says how wide it is.
#[must_use]
pub fn filled(color: Hsla, cx: &App) -> Div {
    let filled = div().h_full().bg(color);
    match theme::meter_style(cx) {
        MeterStyle::Smooth | MeterStyle::Segmented => filled.rounded_full(),
        MeterStyle::Striped => filled.relative().overflow_hidden().child(stripes()),
        MeterStyle::Thin => filled,
    }
}

/// How many of a meter's blocks are lit at `share`, from 0 to 1: one at the least where there is anything, and all of
/// them only where it is full.
fn lit(share: f32) -> usize {
    let all = f32::from(BLOCKS);
    let lit = if share > 0. {
        // A drive that is nearly full has a dark one left.
        let most = if share < 1. { all - 1. } else { all };
        (share * all).ceil().clamp(1., most)
    } else {
        0.
    };
    (0..BLOCKS).filter(|&block| f32::from(block) < lit).count()
}

/// A meter of blocks `high`, of which as many are lit in `fill` as `share` of them, from 0 to 1: one at the least where
/// there is anything. The others are in `track`.
#[must_use]
pub fn blocks(share: f32, high: Rems, track: Hsla, fill: Hsla) -> Div {
    let lit = lit(share);
    row_start()
        .h(high)
        .w_full()
        .gap(BETWEEN)
        .children((0..usize::from(BLOCKS)).map(move |block| {
            let color = if block < lit { fill } else { track };
            div().h_full().flex_1().rounded(px(1.)).bg(color)
        }))
}

/// A meter `high` that stands at `share`, from 0 to 1, in `fill` over `track`.
#[must_use]
pub fn meter(share: f32, high: Rems, track_color: Hsla, fill: Hsla, cx: &App) -> Div {
    if is_of_blocks(cx) {
        return blocks(share, high, track_color, fill);
    }
    track(high, track_color, cx).child(filled(fill, cx).w(relative(share)))
}

/// Light stripes that lean, over all of what they are in.
fn stripes() -> impl IntoElement {
    let light = hsla(0., 0., 1., 0.26);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let high = bounds.size.height;
            let mut from = bounds.left() - high;
            while from < bounds.right() {
                let mut stripe = PathBuilder::fill();
                stripe.move_to(point(from, bounds.bottom()));
                stripe.line_to(point(from + STRIPE, bounds.bottom()));
                stripe.line_to(point(from + STRIPE + high, bounds.top()));
                stripe.line_to(point(from + high, bounds.top()));
                stripe.close();
                if let Ok(stripe) = stripe.build() {
                    window.paint_path(stripe, light);
                }
                from += STRIPE * 2.;
            }
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meter_of_blocks_lights_one_for_anything_and_all_for_everything() {
        let all = usize::from(BLOCKS);
        assert_eq!(lit(0.), 0, "nothing is nothing");
        assert_eq!(lit(0.001), 1, "a drive with one file on it is not empty");
        assert_eq!((lit(0.5), lit(0.51)), (all / 2, all / 2 + 1));
        assert_eq!((lit(0.94), lit(0.999), lit(1.)), (all - 1, all - 1, all));
        // What no drive says: more than all of it, less than nothing, and no number at all.
        assert_eq!((lit(7.), lit(-1.), lit(f32::NAN)), (all, 0, 0));
    }
}
