//! Which part of a long drawing a poster shows, which has room for a small one alone: the part that has the most in it. What
//! a theme has behind a head is near the end of that, as a narrow head shows it, but seldom at the very end.
//!
//! It is looked for in a small picture of the drawing, where the dots of a print and the grain of paper are gone, and what they
//! make up is still there.

use super::own::safely;
use super::scene::from_its_end;
use glint_model::num::{nearest_f32, saturating_u16};
use glint_model::style::Color;
use gpui_kit::{RenderImage, SvgRenderer};
use std::sync::{Mutex, PoisonError};

/// A drawing by the ids of its version for the light and of that for the dark, which can be the same one.
pub(super) type Versions = [Option<u64>; 2];

/// How much of a drawing is looked at, from its end, in heights of it: a little more than the narrowest head shows.
const FAR: f32 = 4.;
/// How many pixels high it is then, and how many of those wide a part of it is: about as wide for its height as a poster.
const HIGH: u16 = 34;
const WIDE: usize = 27;
/// How many times as much there has to be in a part as at the end, for that to be shown instead.
const MORE: f32 = 1.2;
/// How much what is at the edges of a part counts, of what is in its middle.
const AT_EDGE: f32 = 0.25;
/// Of how many drawings that is kept.
const KEPT: usize = 256;

/// Where the middle of that part is, in heights of the drawing from its end. `None` where the end is what there is to see.
static FOUND: Mutex<Vec<(Versions, Option<f32>)>> = Mutex::new(Vec::new());

/// How far from the end of a drawing the part of it ends that has the most in it, where a part is so `wide`: both in heights
/// of the drawing, which is `svg` with these `sides` in one of its `versions`, on a `ground`. The light and the dark half of
/// a poster show the same place, so the one that asks first says it for both.
pub(super) fn aside(
    versions: Versions,
    (svg, sides, ground): (&str, (u16, u16), Color),
    wide: f32,
    renderer: &SvgRenderer,
) -> f32 {
    let known = FOUND
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .find(|(of, _)| *of == versions)
        .map(|(_, middle)| *middle);
    let middle = known.unwrap_or_else(|| {
        let middle = middle(svg, sides, ground, renderer);
        let mut found = FOUND.lock().unwrap_or_else(PoisonError::into_inner);
        if !found.iter().any(|(of, _)| *of == versions) {
            if found.len() >= KEPT {
                found.remove(0);
            }
            found.push((versions, middle));
        }
        middle
    });
    middle.map_or(0., |middle| (middle - wide / 2.).max(0.))
}

/// The middle of the part of `svg` that has the most in it, as [`FOUND`] says it.
fn middle(svg: &str, sides: (u16, u16), ground: Color, renderer: &SvgRenderer) -> Option<f32> {
    let high = f32::from(sides.1.max(1));
    let far = (high * FAR).min(f32::from(sides.0));
    let across = saturating_u16((far / high * f32::from(HIGH)).round()).max(1);
    let picture = safely(&from_its_end(svg, sides, saturating_u16(far)), (across, HIGH), renderer)?;
    let begins = fullest(&detail(&picture, ground))?;
    Some((nearest_f32(begins) + nearest_f32(WIDE) / 2.) / f32::from(HIGH))
}

/// How much there is to see in each column of `picture` on its `ground`: how much the colors change from each pixel to those
/// around it.
fn detail(picture: &RenderImage, Color([r, g, b]): Color) -> Vec<f32> {
    let wide = usize::try_from(picture.size(0).width.0).unwrap_or(0);
    let mut columns = vec![0.; wide];
    let Some(bytes) = picture.as_bytes(0).filter(|_| wide > 0) else {
        return columns;
    };
    let ground = [b, g, r].map(f32::from);
    let on_ground = |[b, g, r, there]: &[u8; 4]| {
        let there = f32::from(*there) / 255.;
        let color = [*b, *g, *r].map(f32::from);
        [0, 1, 2].map(|part| (color[part] - ground[part]).mul_add(there, ground[part]))
    };
    let pixels: Vec<[f32; 3]> = bytes.as_chunks::<4>().0.iter().map(on_ground).collect();
    let rows: Vec<&[[f32; 3]]> = pixels.chunks_exact(wide).collect();
    let apart = |one: [f32; 3], other: [f32; 3]| -> f32 {
        let far = one.iter().zip(other).map(|(one, other)| one - other);
        far.map(|far| far * far).sum()
    };
    for around in rows.windows(3) {
        let [over, row, under] = around else { continue };
        for (at, three) in row.windows(3).enumerate() {
            let [before, _, after] = three else { continue };
            columns[at + 1] += (apart(*before, *after) + apart(over[at + 1], under[at + 1])).sqrt();
        }
    }
    columns
}

/// Which column the part of `columns` begins with that has the most in it. `None` where the first part has nearly as much.
fn fullest(columns: &[f32]) -> Option<usize> {
    let count = |at: usize| {
        let from_middle = (nearest_f32(at) + 0.5) / nearest_f32(WIDE) * 2. - 1.;
        (1. - AT_EDGE).mul_add(-from_middle * from_middle, 1.)
    };
    let counts: Vec<f32> = (0..WIDE).map(count).collect();
    let parts = columns.windows(WIDE);
    let sums: Vec<f32> = parts
        .map(|part| part.iter().zip(&counts).map(|(column, count)| column * count).sum())
        .collect();
    let at_end = sums.first()?;
    let most = sums
        .iter()
        .enumerate()
        .max_by(|(_, one), (_, other)| one.total_cmp(other))?;
    (*most.1 > at_end * MORE).then_some(most.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drawing a hundred high and `wide`, with a wheel in the middle of each of `at`.
    fn wheels(wide: u16, at: &[u16]) -> String {
        let wheel = |at: &u16| {
            let from = at - 30;
            format!(
                "<circle cx=\"{at}\" cy=\"50\" r=\"30\" fill=\"#d03020\"/><path d=\"M{at} 20v60M{from} 50h60\" stroke=\"#fff\" stroke-width=\"8\"/>"
            )
        };
        let wheels: String = at.iter().map(wheel).collect();
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {wide} 100\"><path d=\"M0 0h{wide}v100H0z\" fill=\"#f0e0c0\"/>{wheels}</svg>"
        )
    }

    #[gpui_kit::test]
    fn a_poster_shows_what_there_is_to_see(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            let renderer = cx.svg_renderer();
            let ground = Color([30, 30, 40]);
            let middle = |wide: u16, at: &[u16]| middle(&wheels(wide, at), (wide, 100), ground, &renderer);
            let far = middle(2000, &[1710]).expect("it isn't at the end");
            assert!((far - 2.9).abs() < 0.08, "{far}");
            // What no head shows at its narrowest isn't worth a poster.
            assert_eq!(middle(2000, &[900]), None);
            // The end is as good as any other part with as much in it.
            assert_eq!(middle(2000, &[1710, 1950]), None);
            assert_eq!(middle(2000, &[]), None);
            assert_eq!(middle(60, &[30]), None, "all of it is there");
            // What is hardly there is hardly seen, whatever its colors are.
            let stripes = "<g opacity=\"0.02\"><path d=\"M1610 0h10v100h-10zM1640 0h10v100h-10zM1670 0h10v100h-10z\" fill=\"#fff\"/></g>";
            let end = "<path d=\"M1950 0h50v100h-50z\" fill=\"#c04020\"/>";
            let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 2000 100\">{stripes}{end}</svg>");
            assert_eq!(super::middle(&svg, (2000, 100), ground, &renderer), None);
        });
    }

    #[gpui_kit::test]
    fn both_halves_of_a_poster_show_the_same_part(cx: &mut gpui_kit::TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(|cx| {
            let renderer = cx.svg_renderer();
            let (day, night) = (wheels(2000, &[1710]), wheels(2000, &[1950]));
            let (both, ground) = ([Some(u64::MAX), Some(u64::MAX - 1)], Color::WHITE);
            let first = aside(both, (&day, (2000, 100), ground), 0.8, &renderer);
            assert!((first - 2.5).abs() < 0.08, "{first}");
            let second = aside(both, (&night, (2000, 100), ground), 0.8, &renderer);
            assert!((first - second).abs() < f32::EPSILON);
            // A wider one has the same in its middle, as far as the drawing goes.
            let wide = aside(both, (&day, (2000, 100), ground), 1.6, &renderer);
            assert!((first - wide - 0.4).abs() < 0.001, "{wide}");
            assert!(aside(both, (&day, (2000, 100), ground), 9., &renderer).abs() < f32::EPSILON);
        });
    }

    #[test]
    fn a_part_has_to_be_much_fuller_than_the_end_to_be_shown() {
        let with = |much: f32| {
            let mut columns = vec![1.; 120];
            columns[60..60 + WIDE].fill(much);
            fullest(&columns)
        };
        assert_eq!((with(1.), with(1.15), with(2.)), (None, None, Some(60)));
        assert_eq!(fullest(&[]), None);
    }
}
