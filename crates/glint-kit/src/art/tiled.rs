//! A picture over all of a box: a small one laid again and again, from the window's own corner on, so that two boxes beside
//! each other have one pattern, or one stretched to its sides.

use glint_model::num::{nearest_f32, saturating_u16};
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Corners, Pixels, RenderImage, Window, canvas, point, px, size};
use std::sync::Arc;

/// `tile`, that is `device` pixels of the screen across and down, over all of the box this is put in, whose corners are
/// `round`.
pub(super) fn tiled(tile: Arc<RenderImage>, device: (u16, u16), round: Corners<Pixels>) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
        let scale = window.scale_factor();
        let side = |device: u16| px(f32::from(device) / scale);
        let (wide, high) = (side(device.0), side(device.1));
        let count = |along: Pixels, side: Pixels| saturating_u16((along / side).ceil()) + 1;
        for part in parts(bounds, round, scale) {
            // Only the tiles that are in it.
            let first = ((part.left() / wide).floor(), (part.top() / high).floor());
            for row in 0..count(part.size.height, high) {
                for col in 0..count(part.size.width, wide) {
                    let at = point(wide * (first.0 + f32::from(col)), high * (first.1 + f32::from(row)));
                    let whole = Bounds::new(at, size(wide, high));
                    let drawn = window.paint_image(part, whole, Corners::default(), tile.clone(), 0, false);
                    if let Err(e) = drawn {
                        glint_core::crash::note(format_args!("can't draw a pattern: {e:#}"));
                        return;
                    }
                }
            }
        }
    };
    canvas(|_, _, _| (), paint).size_full()
}

/// `picture` over all of the box this is put in, whose corners are `round`, stretched to its sides. An `img` keeps to the sides
/// of its picture: in a box that is wider for its height than that, it goes on under the foot.
pub(super) fn stretched(picture: Arc<RenderImage>, round: Corners<Pixels>) -> impl IntoElement {
    let paint = move |bounds: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
        if let Err(e) = window.paint_image(bounds, bounds, round, picture, 0, false) {
            glint_core::crash::note(format_args!("can't draw a light: {e:#}"));
        }
    };
    canvas(|_, _, _| (), paint).size_full()
}

/// What a box whose corners are `round` is made of, on a screen with `scale` pixels to a logical one. Beside a round corner
/// that is a row of pixels at a time, as long as the corner leaves it: a corner can be cut off one picture, not off several
/// that lie beside each other.
fn parts(bounds: Bounds<Pixels>, round: Corners<Pixels>, scale: f32) -> Vec<Bounds<Pixels>> {
    if round.max() <= px(0.) {
        return vec![bounds];
    }
    let round = round.clamp_radii_for_quad_size(bounds.size);
    let round = round.map(|round| f32::from(*round) * scale);
    let on_screen = |at: Pixels| (f32::from(at) * scale).round();
    let (left, right) = (on_screen(bounds.left()), on_screen(bounds.right()));
    let top = on_screen(bounds.top());
    let high = saturating_u16(on_screen(bounds.bottom()) - top);
    // How many pixels a corner that is `round` takes from the row that is the `nth` from its end.
    let taken = |round: f32, nth: u16| {
        let to_middle = round - f32::from(nth) - 0.5;
        if to_middle <= 0. {
            return 0.;
        }
        (round - (round * round - to_middle * to_middle).sqrt()).ceil()
    };
    let rows: Vec<(f32, f32)> = (0..high)
        .map(|row| {
            let side = |upper: f32, lower: f32| taken(upper, row).max(taken(lower, high - 1 - row));
            (
                side(round.top_left, round.bottom_left),
                side(round.top_right, round.bottom_right),
            )
        })
        .collect();
    let mut from = top;
    let part = |alike: &[(f32, f32)]| {
        let (at_left, at_right) = alike[0];
        let to = from + nearest_f32(alike.len());
        let ends = (point(left + at_left, from), point(right - at_right, to));
        from = to;
        let logical = |device: f32| px(device / scale);
        Bounds::from_corners(ends.0.map(logical), ends.1.map(logical))
    };
    rows.chunk_by(PartialEq::eq).map(part).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCALE: f32 = 1.25;

    /// Whether the pixel of the screen that is `across` and `down` is in one of `parts`, and in no more than one.
    fn is_in(parts: &[Bounds<Pixels>], across: f32, down: f32) -> bool {
        let middle = point(px((across + 0.5) / SCALE), px((down + 0.5) / SCALE));
        let holding = parts.iter().filter(|part| part.contains(&middle)).count();
        assert!(holding <= 1, "{across}, {down} is laid {holding} times");
        holding == 1
    }

    #[test]
    fn a_box_with_square_corners_is_one_part() {
        let bounds = Bounds::new(point(px(3.3), px(7.1)), size(px(40.2), px(30.9)));
        assert_eq!(parts(bounds, Corners::default(), SCALE), [bounds]);
    }

    #[test]
    fn nothing_is_laid_beyond_a_round_corner_and_all_of_the_rest_is() {
        let bounds = Bounds::new(point(px(16.), px(24.)), size(px(80.), px(48.)));
        let round = Corners {
            top_left: px(8.),
            bottom_right: px(12.),
            ..Corners::default()
        };
        let parts = parts(bounds, round, SCALE);
        // The box is from 20 to 120 across and from 30 to 90 down.
        let (left, right, top, bottom) = (20_u8, 120_u8, 30_u8, 90_u8);
        for (across, down) in
            (left - 2..right + 2).flat_map(|across| (top - 2..bottom + 2).map(move |down| (across, down)))
        {
            let (x, y) = (f32::from(across), f32::from(down));
            let laid = is_in(&parts, x, y);
            if across < left || across >= right || down < top || down >= bottom {
                assert!(!laid, "{x}, {y} is beside the box");
                continue;
            }
            // How far the pixel's middle is past the middle of a corner's circle, toward the corner.
            let past = |from: (f32, f32), toward: f32| ((x + 0.5 - from.0) * toward, (y + 0.5 - from.1) * toward);
            let beyond =
                |(across, down): (f32, f32), round: f32| (across > 0. && down > 0.).then(|| across.hypot(down) - round);
            let first = beyond(past((30., 40.), -1.), 10.);
            let last = beyond(past((105., 75.), 1.), 15.);
            match first.or(last) {
                Some(out) if out > 0.5 => assert!(!laid, "{x}, {y} is cut off"),
                Some(out) if out > -1.5 => {}
                _ => assert!(laid, "{x}, {y} is in the box"),
            }
        }
    }
}
