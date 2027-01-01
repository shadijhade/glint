//! Gives the pixels of a picture their colors: the mean of what is seen at the samples of each.

use super::bands::{at_once, rows_each};
use super::light::{SHOWN, STEPS};
use super::seen::Seen;
use crate::memory::filled;
use glint_num::{nearest_f64, saturating_u8, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::js;

/// What is asked for the color at a place.
pub trait Shades {
    /// Three brightnesses, and how solid it is, from 0 to 1, of the triangle, or of the point of a cloud, that has this number,
    /// where the sample at `x` and `y` is.
    fn shade(&mut self, number: usize, x: usize, y: usize) -> [f64; 4];
}

/// What is seen in a picture.
pub struct Layers<'a> {
    /// What lets nothing through.
    pub solid: &'a Seen,
    /// The nearest of what lets something through, in front of that.
    pub clear: Option<&'a Seen>,
    /// How much light gets to each pixel, from 0 to 1.
    pub light: &'a [f32],
}

/// Paints a picture that has so many `samples` for each pixel across, and as many down. Its pixels are four bytes each. Each
/// thread that does so has a shader that `make` gives.
pub fn paint<Shader: Shades>(layers: &Layers<'_>, make: impl Fn() -> Shader + Sync, samples: usize) -> Done<Vec<u8>> {
    let (width, height) = (layers.solid.width / samples, layers.solid.height / samples);
    let mut data = filled(width * height * 4, 0_u8)?;
    let some = rows_each(width, height);
    let make = &make;
    at_once(data.chunks_mut(some * width * 4).enumerate().map(|(number, rows)| {
        move || {
            let first = number * some * width;
            let mut painter = Painter {
                shader: make(),
                samples,
            };
            for (pixel, at) in rows.as_chunks_mut::<4>().0.iter_mut().zip(first..) {
                let (x, y) = (at % width, at / width);
                let mut color = painter.look(layers.solid, x, y, false);
                if let Some(clear) = layers.clear {
                    color = painter.look_through(clear, x, y, color);
                }
                write(pixel, color, f64::from(layers.light[at]));
            }
        }
    }));
    Ok(data)
}

struct Painter<Shader> {
    shader: Shader,
    samples: usize,
}

impl<Shader: Shades> Painter<Shader> {
    /// The mean of the samples of the pixel at `x` and `y`: three brightnesses, as far as it is solid, and how solid it is. A
    /// triangle is looked at once, where the first sample meets it, and counts for as many as it has.
    fn look(&mut self, seen: &Seen, x: usize, y: usize, is_clear: bool) -> [f64; 4] {
        let samples = self.samples;
        let all = nearest_f64(samples * samples);
        let mut color = [0.0; 4];
        let mut add = |found: [f64; 4], count: f64| {
            let share = ((if is_clear { found[3] } else { 1.0 }) * count) / all;
            for (color, found) in color.iter_mut().zip(found).take(3) {
                *color += found * share;
            }
            color[3] += share;
        };
        let (mut last, mut count, mut found) = (0, 0.0, [0.0; 4]);
        for row in y * samples..(y + 1) * samples {
            let line = row * seen.width + x * samples;
            for (column, number) in (x * samples..).zip(&seen.triangles[line..line + samples]) {
                if *number != last {
                    if last != 0 {
                        add(found, count);
                    }
                    if *number != 0 {
                        found = self.shader.shade(*number as usize - 1, column, row);
                    }
                    last = *number;
                    count = 0.0;
                }
                count += 1.0;
            }
        }
        if last != 0 {
            add(found, count);
        }
        color
    }

    /// Lays what lets something through over what there is.
    fn look_through(&mut self, clear: &Seen, x: usize, y: usize, behind: [f64; 4]) -> [f64; 4] {
        let mut color = self.look(clear, x, y, true);
        let through = 1.0 - color[3];
        for (color, behind) in color.iter_mut().zip(behind) {
            *color += behind * through;
        }
        color
    }
}

/// Writes a pixel with this color, in the `light` that gets there.
fn write(pixel: &mut [u8; 4], color: [f64; 4], light: f64) {
    if color[3] == 0.0 {
        return;
    }
    let scale = ((0.25 + 0.75 * light) * nearest_f64(STEPS)) / color[3];
    let shown = &*SHOWN;
    for (part, color) in pixel.iter_mut().zip(color).take(3) {
        *part = shown[saturating_usize(color * scale).min(shown.len() - 1)];
    }
    pixel[3] = saturating_u8(js::round(color[3] * 255.0));
}
