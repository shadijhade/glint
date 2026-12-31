//! A picture as a small drawing in cells: as large as the pad is, and in a few of its own colors.

use super::pad::{Pad, pad_of};
use crate::making::color::{distance, hex_of};
use crate::making::js::{larger, smaller};
use crate::making::photo::{Pixels, main_colors};
use glint_model::num::{nearest_f64, saturating_usize};

/// In how many of its colors a picture is drawn at the most.
const COLORS: usize = 12;

/// How much of a cell has to be in the picture for the cell to be painted.
const HALF: f64 = 0.5;

/// A part of a picture, in pixels.
#[derive(Clone, Copy)]
struct Part {
    left: f64,
    top: f64,
    wide: f64,
    high: f64,
}

/// A part of a pixel. Where a picture has fewer pixels than it says, the part is no number.
fn read(data: &[u8], at: usize) -> f64 {
    data.get(at).map_or(f64::NAN, |part| f64::from(*part))
}

/// Where something is to be seen in the picture.
fn part_seen(pixels: &Pixels) -> Option<Part> {
    let Pixels { data, width, height } = pixels;
    let mut seen: Option<[usize; 4]> = None;
    for at in 0..width.saturating_mul(*height) {
        if read(data, at.saturating_mul(4).saturating_add(3)) < 128.0 {
            continue;
        }
        let (x, y) = (at % width, at / width);
        let [left, top, right, foot] = seen.unwrap_or([x, y, x, y]);
        seen = Some([left.min(x), top.min(y), right.max(x), foot.max(y)]);
    }
    let [left, top, right, foot] = seen?.map(nearest_f64);
    Some(Part {
        left,
        top,
        wide: right + 1.0 - left,
        high: foot + 1.0 - top,
    })
}

/// The color that a part of the picture has all in all, and how much of the part is seen.
fn color_of_part(pixels: &Pixels, part: Part) -> (String, f64) {
    let Part { left, top, wide, high } = part;
    let (width, height) = (nearest_f64(pixels.width), nearest_f64(pixels.height));
    let (mut sums, all) = ([0.0; 3], wide * high);
    let mut seen = 0.0;
    let mut y = larger(0.0, top.floor());
    while y < smaller(height, top + high) {
        let down = smaller(y + 1.0, top + high) - larger(y, top);
        let mut x = larger(0.0, left.floor());
        while x < smaller(width, left + wide) {
            let at = saturating_usize((y * width + x) * 4.0);
            let solid = read(&pixels.data, at.saturating_add(3));
            let much = (down * (smaller(x + 1.0, left + wide) - larger(x, left)) * solid) / 255.0;
            for (part, sum) in sums.iter_mut().enumerate() {
                *sum += (read(&pixels.data, at.saturating_add(part)) / 255.0) * much;
            }
            seen += much;
            x += 1.0;
        }
        y += 1.0;
    }
    // Where nothing is seen, or the picture breaks off, there is nothing to share the sums by.
    let by = if seen == 0.0 || seen.is_nan() { 1.0 } else { seen };
    (hex_of(sums.map(|sum| sum / by)), seen / all)
}

/// What is seen in `picture` on a pad of `size` cells to a side: all of it, in the middle. Where it isn't as wide as it
/// is high, there are cells with nothing on them. There is no pad for a picture in which nothing is seen.
#[must_use]
#[expect(
    clippy::float_cmp,
    reason = "the nearest color is the one that is as far as the nearest is"
)]
pub fn pad_from(picture: &Pixels, size: usize) -> Option<Pad> {
    let part = part_seen(picture)?;
    let colors: Vec<String> = main_colors(picture, COLORS)
        .into_iter()
        .map(|main| main.color)
        .collect();
    let many = nearest_f64(size);
    let cell = larger(part.wide, part.high) / many;
    let (left, top) = (
        part.left - (many * cell - part.wide) / 2.0,
        part.top - (many * cell - part.high) / 2.0,
    );
    let parts: Vec<(String, f64)> = (0..size.saturating_mul(size))
        .map(|at| {
            let part = Part {
                left: left + nearest_f64(at % size) * cell,
                top: top + nearest_f64(at / size) * cell,
                wide: cell,
                high: cell,
            };
            color_of_part(picture, part)
        })
        .collect();
    // No cell is half full in a picture of thin lines.
    let most = parts
        .iter()
        .fold(f64::NEG_INFINITY, |most, (_, seen)| larger(most, *seen));
    let least = smaller(HALF, most / 2.0);
    Some(pad_of(size, |x, y| {
        let (color, seen) = parts.get(saturating_usize(y * many + x))?;
        if *seen < least {
            return None;
        }
        let far: Vec<f64> = colors.iter().map(|other| distance(color, other)).collect();
        let nearest = far.iter().copied().fold(f64::INFINITY, smaller);
        colors.get(far.iter().position(|far| *far == nearest)?).cloned()
    }))
}
