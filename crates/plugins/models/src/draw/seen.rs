//! What is seen at each place of a picture: the triangle that is nearest there, found with a depth buffer.

use super::bands::{at_once, rows_each};
use super::corners_of;
use super::shader::{Scene, Shader};
use crate::memory::filled;
use crate::model::small;
use glint_num::{nearest_f32, nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::js;

/// What is seen in a picture, or in more places than it has pixels.
#[derive(Debug, Clone)]
pub struct Seen {
    /// How many places there are in a row.
    pub width: usize,
    /// How many rows there are.
    pub height: usize,
    /// The number of the triangle that is seen, and 1. 0 is nothing.
    pub triangles: Vec<u32>,
    /// One by how far that is from the camera.
    pub depths: Vec<f32>,
}

/// Which triangles are looked at.
pub enum Choice<'a> {
    /// All of them, or those with these numbers.
    All(Option<&'a [u32]>),
    /// Those with these numbers, where they are there: their picture can have holes.
    There(&'a [u32], &'a Scene<'a>),
}

impl Seen {
    /// Nothing at all.
    pub fn nothing(width: usize, height: usize) -> Done<Self> {
        Ok(Self {
            width,
            height,
            triangles: filled(width * height, 0)?,
            depths: filled(width * height, 0.0)?,
        })
    }
}

/// Finds where the `triangles` are seen, whose points are at these `places`. An edge is calculated from the same end for the
/// triangles on both its sides, so there is no gap between them.
pub fn look(seen: &mut Seen, places: &[f32], triangles: &[u32], choice: &Choice<'_>) {
    let (chosen, scene) = match choice {
        Choice::All(chosen) => (*chosen, None),
        Choice::There(chosen, scene) => (Some(*chosen), Some(*scene)),
    };
    if chosen.is_some_and(<[u32]>::is_empty) {
        return;
    }
    let width = seen.width;
    let some = rows_each(width, seen.height);
    let parts = seen
        .triangles
        .chunks_mut(some * width)
        .zip(seen.depths.chunks_mut(some * width));
    at_once(parts.enumerate().map(|(number, (numbers, depths))| {
        move || {
            let first = number * some;
            let mut band = Band {
                width,
                first,
                end: first + depths.len() / width,
                numbers,
                depths,
                shader: scene.map(Shader::of),
            };
            match chosen {
                Some(chosen) => chosen
                    .iter()
                    .for_each(|number| band.look(places, triangles, *number as usize)),
                None => (0..triangles.len() / 3).for_each(|number| band.look(places, triangles, number)),
            }
        }
    }));
}

/// Some rows of a picture.
struct Band<'a> {
    width: usize,
    /// The first row, and the one behind the last.
    first: usize,
    end: usize,
    numbers: &'a mut [u32],
    depths: &'a mut [f32],
    /// Says whether a triangle is there at a sample, for those whose picture has holes.
    shader: Option<Shader<'a>>,
}

/// A point in the picture: across, down and how near.
type Place = [f64; 3];

impl Band<'_> {
    /// Finds where one triangle is seen in these rows.
    fn look(&mut self, places: &[f32], triangles: &[u32], number: usize) {
        let [a, b, c] = corners_of(triangles, number).map(|at| [places[at], places[at + 1], places[at + 2]]);
        let first = up_from(f64::from(a[1].min(b[1]).min(c[1])) - 0.5).max(whole(self.first));
        let last = down_from(f64::from(a[1].max(b[1]).max(c[1])) - 0.5).min(whole(self.end) - 1);
        if first > last {
            return;
        }
        let left = f64::from(a[0].min(b[0]).min(c[0])) - 0.5;
        let right = f64::from(a[0].max(b[0]).max(c[0])) - 0.5;
        if up_from(left) > down_from(right) || right < 0.0 || left > nearest_f64(self.width) - 1.0 {
            return;
        }
        // From the top down, and from the left where two are at the same height.
        let [mut top, mut mid, mut low] = [a, b, c].map(|place| place.map(f64::from));
        if is_below(top, mid) {
            (top, mid) = (mid, top);
        }
        if is_below(mid, low) {
            (mid, low) = (low, mid);
        }
        if is_below(top, mid) {
            (top, mid) = (mid, top);
        }
        let area = (mid[0] - top[0]) * (low[1] - top[1]) - (low[0] - top[0]) * (mid[1] - top[1]);
        if area == 0.0 {
            return;
        }
        let depth = top[2];
        let (to_mid, to_end) = (mid[2] - depth, low[2] - depth);
        let across = (to_mid * (low[1] - top[1]) - to_end * (mid[1] - top[1])) / area;
        let down = (to_end * (mid[0] - top[0]) - to_mid * (low[0] - top[0])) / area;
        let long = (low[0] - top[0]) / (low[1] - top[1]);
        let upper = if mid[1] > top[1] {
            (mid[0] - top[0]) / (mid[1] - top[1])
        } else {
            0.0
        };
        let lower = if low[1] > mid[1] {
            (low[0] - mid[0]) / (low[1] - mid[1])
        } else {
            0.0
        };
        for row in first..=last {
            let y = float(row) + 0.5;
            let one = top[0] + (y - top[1]) * long;
            let other = if y < mid[1] {
                top[0] + (y - top[1]) * upper
            } else {
                mid[0] + (y - mid[1]) * lower
            };
            let (left, right) = if one < other { (one, other) } else { (other, one) };
            let from = up_from(left - 0.5).max(0);
            let to = down_from(right - 0.5).min(whole(self.width) - 1);
            if from > to {
                continue;
            }
            let begin = depth + (y - top[1]) * down + (0.5 - top[0]) * across;
            self.look_along(number, place_of(row), (place_of(from), place_of(to)), (begin, across));
        }
    }

    /// Looks at the places of a row from the one at `from` up to that at `to`, where the triangle begins so deep and goes
    /// so much deeper with each.
    fn look_along(&mut self, number: usize, row: usize, (from, to): (usize, usize), (begin, across): (f64, f64)) {
        let line = (row - self.first) * self.width;
        let depths = &mut self.depths[line + from..=line + to];
        let numbers = &mut self.numbers[line + from..=line + to];
        for ((x, depth), own) in (from..).zip(depths).zip(numbers) {
            let there = begin + nearest_f64(x) * across;
            if there <= f64::from(*depth) || there.is_nan() {
                continue;
            }
            if self
                .shader
                .as_mut()
                .is_none_or(|shader| shader.is_there(number, x, row))
            {
                *depth = nearest_f32(there);
                *own = small(number + 1);
            }
        }
    }
}

/// Whether a point is further down in a picture than another one, or to the right of it at the same height.
fn is_below(one: Place, other: Place) -> bool {
    let down = one[1] - other[1];
    down > 0.0 || (down == 0.0 && one[0] > other[0])
}

/// The next whole number up from here. What the processor has for that is in none of the oldest ones, and would be a call.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "no place in a picture is that far away"
)]
fn up_from(number: f64) -> i64 {
    let whole = number as i64;
    whole + i64::from((whole as f64) < number)
}

/// The next whole number down.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "no place in a picture is that far away"
)]
fn down_from(number: f64) -> i64 {
    let whole = number as i64;
    whole - i64::from((whole as f64) > number)
}

fn whole(number: usize) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

fn place_of(number: i64) -> usize {
    usize::try_from(number).unwrap_or(0)
}

fn float(number: i64) -> f64 {
    nearest_f64(number)
}

/// How much nearer something is that hides what is behind it, as one by how far it is away.
const NEARER: f64 = 0.002;

/// Fills gaps of up to `wide` samples between the points of a cloud, through which one sees what is behind them.
pub fn close_gaps(seen: &mut Seen, wide: usize) -> Done {
    let (width, height) = (seen.width, seen.height);
    let mut before = filled(seen.depths.len(), 0.0_f32)?;
    before.copy_from_slice(&seen.depths);
    let mut numbers = filled(seen.triangles.len(), 0_u32)?;
    numbers.copy_from_slice(&seen.triangles);
    for y in wide..height.saturating_sub(wide) {
        for at in y * width + wide..(y * width + width).saturating_sub(wide) {
            for far in [wide, wide * width] {
                let (one, other) = (at - far, at + far);
                let enough = f64::from(seen.depths[at]) + NEARER;
                if f64::from(before[one]) < enough || f64::from(before[other]) < enough {
                    continue;
                }
                let nearer = if before[one] > before[other] { one } else { other };
                seen.depths[at] = before[nearer];
                seen.triangles[at] = numbers[nearer];
                break;
            }
        }
    }
    Ok(())
}

/// Finds where the points of a cloud are seen, each of them a square of `size` samples.
pub fn look_at_points(seen: &mut Seen, places: &[f32], size: usize, step: usize) {
    let half = nearest_f64(size) / 2.0;
    for (number, place) in places.as_chunks::<3>().0.iter().enumerate().step_by(step) {
        let [left, top] = [place[0], place[1]].map(|along| js::round(f64::from(along) - half));
        if left < 0.0 || top < 0.0 {
            continue;
        }
        let (left, top) = (saturating_usize(left), saturating_usize(top));
        if left + size > seen.width || top + size > seen.height {
            continue;
        }
        for row in top..top + size {
            let line = row * seen.width + left;
            for at in line..line + size {
                if place[2] > seen.depths[at] {
                    seen.depths[at] = place[2];
                    seen.triangles[at] = small(number + 1);
                }
            }
        }
    }
}
