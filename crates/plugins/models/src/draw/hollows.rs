//! How little light gets into hollows and corners. That is what makes a model look solid, and it is told from the depths in
//! the picture alone.

use super::bands::{at_once, rows_each};
use super::seen::Seen;
use crate::memory::filled;
use glint_num::{nearest_f32, nearest_f64, saturating_i64};
use glint_plugin::fault::Done;
use glint_plugin::{js, math};
use std::sync::LazyLock;

/// How far around itself a place is hidden from the light by others, in radiuses of the model.
const REACH: f64 = 0.16;

/// How far something can stand out and still hide a place behind it. What is further in front has air behind it.
const DEEP: f64 = REACH * 2.5;

/// How many places around each pixel are looked at.
const LOOKS: usize = 8;

/// The pattern of pixels that look into other directions.
const PATTERN: usize = 4;

/// Where a pixel looks: across and down, within a circle of radius 1.
type Looks = [[f64; 2]; LOOKS];

/// Where each pixel of the pattern looks.
static AROUND: LazyLock<[Looks; PATTERN * PATTERN]> = LazyLock::new(|| {
    std::array::from_fn(|pixel| {
        let turned = nearest_f64((pixel * 7) % 16) / 16.0;
        std::array::from_fn(|look| {
            let look = nearest_f64(look);
            let angle = (look + turned) * 2.399_963;
            let far = ((look + 0.3 + 0.7 * turned) / nearest_f64(LOOKS)).sqrt();
            [math::cos(angle) * far, math::sin(angle) * far].map(|along| f64::from(nearest_f32(along)))
        })
    })
});

/// How much light each pixel gets, from 0 to 1. `focus` is how many samples a radius has at the distance 1.
pub fn light_in(seen: &Seen, focus: f64, samples: usize) -> Done<Vec<f32>> {
    let (width, height) = (seen.width / samples, seen.height / samples);
    let mut depths = filled(width * height, 0.0_f32)?;
    for (y, row) in depths.chunks_mut(width).enumerate() {
        let from = seen.depths[y * samples * seen.width..].iter().step_by(samples);
        for (own, depth) in row.iter_mut().zip(from) {
            *own = *depth;
        }
    }
    let depths = Depths { depths: &depths, width };
    let some = rows_each(width, height);
    let mut light = filled(width * height, 1.0_f32)?;
    at_once(light.chunks_mut(some * width).enumerate().map(|(number, rows)| {
        move || {
            for (y, row) in (number * some..).zip(rows.chunks_mut(width)) {
                depths.find_light(row, y, focus / nearest_f64(samples));
            }
        }
    }));
    let mut soft = filled(width * height, 0.0_f32)?;
    let light = &light;
    at_once(soft.chunks_mut(some * width).enumerate().map(|(number, rows)| {
        move || {
            for (y, row) in (number * some..).zip(rows.chunks_mut(width)) {
                depths.soften(row, light, y);
            }
        }
    }));
    Ok(soft)
}

/// How far away what is seen at each pixel is, as one by that. 0 is nothing.
#[derive(Clone, Copy)]
struct Depths<'a> {
    depths: &'a [f32],
    width: usize,
}

impl Depths<'_> {
    /// Finds how much light there is at the pixels of a row, by what stands out around each over the plane that it is on.
    fn find_light(&self, light: &mut [f32], y: usize, focus: f64) {
        let (depths, width) = (self.depths, self.width);
        let around = &*AROUND;
        let (wide, high) = (signed(width), signed(depths.len() / width));
        let depth_at = |at: Option<usize>| f64::from(at.and_then(|at| depths.get(at)).copied().unwrap_or(0.0));
        for (x, light) in light.iter_mut().enumerate() {
            let at = y * width + x;
            let depth = f64::from(depths[at]);
            if depth == 0.0 {
                continue;
            }
            let reach = REACH * focus * depth;
            let scale = 1.0 / (focus * depth);
            let slope_x = slope(depth_at(at.checked_sub(1)), depth, depth_at(Some(at + 1)));
            let slope_y = slope(depth_at(at.checked_sub(width)), depth, depth_at(Some(at + width)));
            let mut hidden = 0.0;
            for look in &around[(y % PATTERN) * PATTERN + x % PATTERN] {
                let [move_x, move_y] = look.map(|along| js::round(along * reach));
                let (to_x, to_y) = (signed(x) + saturating_i64(move_x), signed(y) + saturating_i64(move_y));
                if to_x < 0 || to_y < 0 || to_x >= wide || to_y >= high {
                    continue;
                }
                let there = depth_at(usize::try_from(to_y * wide + to_x).ok());
                let flat = depth + slope_x * move_x + slope_y * move_y;
                if there <= flat || flat <= 0.0 {
                    continue;
                }
                // How far it stands out, and how far away it is, both in radiuses.
                let high = 1.0 / flat - 1.0 / there;
                if !(0.004..DEEP).contains(&high) {
                    continue;
                }
                let far = (move_x * move_x + move_y * move_y) * scale * scale;
                hidden += ((high - 0.004) / (high * high + far).sqrt()) * (1.0 - high / DEEP);
            }
            *light = nearest_f32(1.0 - ((hidden / nearest_f64(LOOKS)) * 1.5).min(1.0));
        }
    }

    /// Takes the mean of the pattern around each pixel of a row, so that it isn't seen.
    fn soften(&self, soft: &mut [f32], light: &[f32], y: usize) {
        let (depths, width) = (self.depths, self.width);
        let height = depths.len() / width;
        let rows = y.saturating_sub(2)..height.min(y + 2);
        for (x, soft) in soft.iter_mut().enumerate() {
            if depths[y * width + x] == 0.0 {
                *soft = 1.0;
                continue;
            }
            let columns = x.saturating_sub(2)..width.min(x + 2);
            let (mut sum, mut count) = (0.0, 0.0);
            for row in rows.clone() {
                let line = row * width;
                let near = line + columns.start..line + columns.end;
                for (depth, light) in depths[near.clone()].iter().zip(&light[near]) {
                    if *depth != 0.0 {
                        sum += f64::from(*light);
                        count += 1.0;
                    }
                }
            }
            *soft = nearest_f32(sum / count);
        }
    }
}

/// How a depth changes from one pixel to the next: as on the side where it changes less, as there is no edge.
fn slope(before: f64, here: f64, after: f64) -> f64 {
    let back = if before > 0.0 { here - before } else { f64::INFINITY };
    let on = if after > 0.0 { after - here } else { f64::INFINITY };
    let less = if back.abs() < on.abs() { back } else { on };
    if less == f64::INFINITY { 0.0 } else { less }
}

fn signed(number: usize) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}
