//! Marks on a picture of a model: lines along edges, and rings around what is too small to be seen.

use super::Wish;
use super::camera::{Camera, project};
use super::seen::Seen;
use crate::memory::filled;
use crate::model::{Vector, three};
use glint_num::{nearest_f32, nearest_f64, saturating_i64, saturating_u8, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::math;

/// What is marked in one color.
#[derive(Debug, Clone, Default)]
pub struct Mark {
    /// Red, green and blue from 0 to 1, as a screen shows them.
    pub color: Vector,
    /// Where edges begin and end: six numbers for each.
    pub edges: Vec<f32>,
    /// The middles of places, and how far each reaches.
    pub places: Vec<[f32; 4]>,
}

/// How wide a line is, how much of it is seen through what is in front of it, and how large a ring is at least.
const WIDE: f64 = 0.003_2;
const HIDDEN: f64 = 0.35;
const RING: f64 = 0.02;

/// How much nearer something is that hides a line. A line on a surface is as near as that.
const NEARER: f64 = 1.006;

/// Draws the marks of a `wish` over its picture, whose pixels are in `data`. `seen` is what has been seen, with so many
/// `samples` for each pixel.
pub fn draw_marks(data: &mut [u8], wish: &Wish, camera: &Camera, seen: &Seen, samples: usize) -> Done {
    let size = nearest_f64(wish.width.min(wish.height));
    for mark in &*wish.marks {
        let mut layer = Layer {
            width: wish.width,
            height: wish.height,
            seen,
            samples,
            wide: (size * WIDE).max(0.8),
            strength: filled(wish.width * wish.height, 0.0)?,
        };
        let ends = project(&mark.edges, camera)?;
        for ends in ends.as_chunks::<6>().0 {
            let end = |from: usize| three(ends, from).map(f64::from);
            layer.line(end(0), end(3));
        }
        layer.ring_around(&mark.places, camera, size)?;
        layer.lay(data, mark.color);
    }
    Ok(())
}

/// How strongly each pixel is marked, from 0 to 1. Where lines meet, the stronger one counts, so nothing adds up.
struct Layer<'a> {
    width: usize,
    height: usize,
    seen: &'a Seen,
    samples: usize,
    wide: f64,
    strength: Vec<f32>,
}

impl Layer<'_> {
    /// Rings the `places` that are smaller in the picture than a ring is.
    fn ring_around(&mut self, places: &[[f32; 4]], camera: &Camera, size: f64) -> Done {
        let middles: Vec<f32> = places.iter().flat_map(|[x, y, z, _]| [*x, *y, *z]).collect();
        let middles = project(&middles, camera)?;
        // The rows of a camera are in radiuses of the model.
        let per_unit = camera.focus * math::hypot(&camera.right[..3]);
        for (middle, [.., reach]) in middles.as_chunks::<3>().0.iter().zip(places) {
            let [x, y, near] = middle.map(f64::from);
            let far = (f64::from(*reach) * per_unit * near) / nearest_f64(self.samples);
            if far < size * RING {
                self.ring([x, y, near], size * RING);
            }
        }
        Ok(())
    }

    /// A line between two places that are given in samples, with how near they are.
    fn line(&mut self, from: Vector, to: Vector) {
        let samples = nearest_f64(self.samples);
        let (x, y) = (from[0] / samples, from[1] / samples);
        let (across, down, nearer) = (to[0] / samples - x, to[1] / samples - y, to[2] - from[2]);
        let is_flat = across.abs() > down.abs();
        let far = across.abs().max(down.abs());
        let steps = saturating_usize(far.ceil());
        // One that goes up at an angle has more pixels above each other than a flat one that is as wide.
        let reach = (self.wide / 2.0)
            * if far == 0.0 {
                1.0
            } else {
                math::hypot2(across, down) / far
            };
        for step in 0..=steps {
            let part = if steps == 0 {
                0.0
            } else {
                nearest_f64(step) / nearest_f64(steps)
            };
            self.dot(
                [x + across * part, y + down * part, from[2] + nearer * part],
                is_flat,
                reach,
            );
        }
    }

    fn ring(&mut self, [x, y, near]: Vector, radius: f64) {
        let samples = nearest_f64(self.samples);
        let (x, y) = (x / samples, y / samples);
        let steps = saturating_usize((radius * 8.0).ceil());
        for step in 0..steps {
            let angle = (nearest_f64(step) / nearest_f64(steps)) * 2.0 * std::f64::consts::PI;
            let (to_x, to_y) = (math::cos(angle), math::sin(angle));
            self.dot(
                [x + to_x * radius, y + to_y * radius, near],
                to_y.abs() > to_x.abs(),
                self.wide / 2.0,
            );
        }
    }

    /// Marks the pixels of a line at a place of it: those above and below when it is flat, else those beside it.
    fn dot(&mut self, [x, y, near]: Vector, is_flat: bool, reach: f64) {
        let (middle, along) = if is_flat { (y, x.floor()) } else { (x, y.floor()) };
        let along = saturating_i64(along);
        for at in saturating_i64((middle - reach).floor())..=saturating_i64((middle + reach).floor()) {
            let cover = (reach + 0.5 - (nearest_f64(at) + 0.5 - middle).abs()).min(1.0);
            if cover > 0.0 {
                let (x, y) = if is_flat { (along, at) } else { (at, along) };
                self.mark(x, y, near, cover);
            }
        }
    }

    fn mark(&mut self, x: i64, y: i64, near: f64, cover: f64) {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return;
        };
        if x >= self.width || y >= self.height {
            return;
        }
        let there = self.seen.depths[y * self.samples * self.seen.width + x * self.samples];
        let is_hidden = f64::from(there) > near * NEARER;
        let strength = if is_hidden { cover * HIDDEN } else { cover };
        let own = &mut self.strength[y * self.width + x];
        if strength > f64::from(*own) {
            *own = nearest_f32(strength);
        }
    }

    /// Lays the marks over the pixels in `data`.
    fn lay(&self, data: &mut [u8], color: Vector) {
        for (pixel, strength) in data.as_chunks_mut::<4>().0.iter_mut().zip(&self.strength) {
            let strength = f64::from(*strength);
            if strength == 0.0 {
                continue;
            }
            let behind = (f64::from(pixel[3]) / 255.0) * (1.0 - strength);
            let solid = strength + behind;
            for (own, color) in pixel.iter_mut().zip(color) {
                *own = byte((color * 255.0 * strength + f64::from(*own) * behind) / solid);
            }
            pixel[3] = byte(solid * 255.0);
        }
    }
}

/// A number as a byte of a picture: the nearest, and the even one of two that are as near.
fn byte(number: f64) -> u8 {
    saturating_u8(number.round_ties_even())
}
