//! The wheel that the handles are on. All of it is equally light: the colors go round it, and they get stronger
//! outwards. Its edge is the strongest that a screen has there, so there is no hole in it.

use super::color::{Lch, STRONGEST, color_of, rgb_of, strongest, turned};
use super::harmony::{strength_of, with_strength};
use super::js;
use crate::sdk::picture::Pixels;
use glint_model::num::{nearest_f64, saturating_u8, saturating_usize};
use std::f64::consts::PI;
use std::sync::{Arc, Mutex, PoisonError};

/// So many places are reckoned round the wheel, and so many outwards from its middle. The rest is between them.
const ROUND: u16 = 360;
const OUT: u16 = 24;

/// The colors of so many lights are kept.
const KEPT: usize = 8;

/// The red, green and blue at each place that is reckoned, by how light the wheel is.
static RECKONED: Mutex<Vec<(f64, Arc<[u8]>)>> = Mutex::new(Vec::new());

/// Where something is on the wheel, as a part of the picture's width and height.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    /// How far from the left.
    pub across: f64,
    /// How far from the top.
    pub down: f64,
}

/// The wheel in colors of the light `l`, as a picture of `size` by `size` pixels that is see-through around it.
#[must_use]
pub fn drawn_wheel(size: usize, l: f64) -> Pixels {
    let colors = colors_at(l);
    let mut data = vec![0; size * size * 4];
    let radius = nearest_f64(size) / 2.0;
    for (at, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (at % size, at / size);
        let up = radius - nearest_f64(y) - 0.5;
        let right = nearest_f64(x) + 0.5 - radius;
        #[expect(
            clippy::imprecise_flops,
            reason = "the edge of a wheel has the bytes that it was first drawn with by the root of the sum alone"
        )]
        let far = (right * right + up * up).sqrt();
        let cover = radius - far + 0.5;
        if cover <= 0.0 {
            continue;
        }
        let turn = up.atan2(right) / (2.0 * PI);
        let round = if turn < 0.0 { turn + 1.0 } else { turn };
        paint(pixel, &colors, round, (far / radius).min(1.0));
        if let Some(solid) = pixel.get_mut(3) {
            *solid = clamped(cover * 255.0);
        }
    }
    Pixels {
        width: size,
        height: size,
        data: data.into(),
    }
}

/// A number as a picture keeps it: the nearest whole one from 0 to 255, and the even one where two are as near.
fn clamped(number: f64) -> u8 {
    saturating_u8(number.round_ties_even())
}

/// Puts into `data` what is at a place on the wheel, so far round it and so far out from its middle, both from 0 to 1.
fn paint(data: &mut [u8], colors: &[u8], turn: f64, out: f64) {
    let rings = usize::from(OUT) + 1;
    let (round, ring) = (turn * f64::from(ROUND), ring_at(out));
    let (before, inside) = (
        f64::from(ROUND - 1).min(round.floor()),
        f64::from(OUT - 1).min(ring.floor()),
    );
    let (on, further) = (round - before, ring - inside);
    let at = (saturating_usize(before) * rings + saturating_usize(inside)) * 3;
    let next = at + rings * 3;
    let color = |at: usize| colors.get(at).map_or(f64::NAN, |part| f64::from(*part));
    for (part, to) in data.iter_mut().take(3).enumerate() {
        let here = color(at + part) * (1.0 - further) + color(at + part + 3) * further;
        let there = color(next + part) * (1.0 - further) + color(next + part + 3) * further;
        *to = clamped(here * (1.0 - on) + there * on);
    }
}

/// The rings are closer together at the edge, where one part of a color comes to its end and changes the fastest.
fn ring_at(out: f64) -> f64 {
    (1.0 - (1.0 - out).sqrt()) * f64::from(OUT)
}

fn out_of(ring: f64) -> f64 {
    let inwards = 1.0 - ring / f64::from(OUT);
    1.0 - inwards * inwards
}

/// Whether two lights are one, as what is kept by a number tells them apart.
#[expect(
    clippy::float_cmp,
    reason = "colors are kept for the very number that was asked for, not for one near it"
)]
fn is_one(light: f64, other: f64) -> bool {
    light == other || (light.is_nan() && other.is_nan())
}

/// The colors of the light `l`: ring by ring from the middle outwards, one place after another round the wheel.
fn colors_at(l: f64) -> Arc<[u8]> {
    let mut reckoned = RECKONED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, known)) = reckoned.iter().find(|(light, _)| is_one(*light, l)) {
        return Arc::clone(known);
    }
    let mut colors = Vec::with_capacity((usize::from(ROUND) + 1) * (usize::from(OUT) + 1) * 3);
    for round in 0..=ROUND {
        let h = f64::from(round) * 360.0 / f64::from(ROUND);
        let most = strongest(l, h, STRONGEST);
        for ring in 0..=OUT {
            let c = most * out_of(f64::from(ring));
            let color = rgb_of(&color_of(Lch { l, c, h }));
            colors.extend(color.map(|part| saturating_u8(js::round(part * 255.0))));
        }
    }
    let colors: Arc<[u8]> = colors.into();
    reckoned.push((l, Arc::clone(&colors)));
    if reckoned.len() > KEPT {
        reckoned.remove(0);
    }
    colors
}

/// Where a color is on the wheel, as a part of the picture's width and height.
#[must_use]
pub fn place_of(color: Lch) -> Place {
    let (out, turn) = (strength_of(color) / 2.0, color.h * PI / 180.0);
    Place {
        across: 0.5 + out * turn.cos(),
        down: 0.5 - out * turn.sin(),
    }
}

/// The color at a place on a wheel of the light `l`. For a place outside of the wheel it is the nearest on its edge.
#[must_use]
pub fn color_at(across: f64, down: f64, l: f64) -> Lch {
    let (right, up) = (across * 2.0 - 1.0, 1.0 - down * 2.0);
    let h = turned(up.atan2(right) * 180.0 / PI);
    let far = far_of(right, up);
    with_strength(l, h, if far.is_nan() { far } else { far.min(1.0) })
}

/// How far it is to what is so far to the right and so far up. The squares are summed with what the sum before lost,
/// which gives the last digit that a wheel's places were first reckoned with.
fn far_of(right: f64, up: f64) -> f64 {
    let parts = [right.abs(), up.abs()];
    if parts.contains(&f64::INFINITY) {
        return f64::INFINITY;
    }
    if parts.iter().any(|part| part.is_nan()) {
        return f64::NAN;
    }
    let most = parts[0].max(parts[1]);
    if most == 0.0 {
        return 0.0;
    }
    let (mut sum, mut lost) = (0.0, 0.0);
    for part in parts {
        let part = part / most;
        let summand = part * part - lost;
        let so_far = sum + summand;
        lost = (so_far - sum) - summand;
        sum = so_far;
    }
    sum.sqrt() * most
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::making::chance::{dice, hash_of};
    use crate::making::color::way_round;

    const LIGHTS: [f64; 5] = [0.2, 0.45, 0.6, 0.75, 0.9];

    fn near(one: f64, other: f64, by: f64) {
        assert!((one - other).abs() <= by, "{one} is not {other}");
    }

    #[test]
    fn a_handle_is_where_its_color_is() {
        let mut throws = dice(1.0);
        for l in LIGHTS {
            for _ in 0..60 {
                let h = throws.between(0.0, 360.0);
                let c = strongest(l, h, STRONGEST) * throws.between(0.05, 1.0);
                let color = Lch { l, c, h };
                let Place { across, down } = place_of(color);
                let back = color_at(across, down, l);
                assert_eq!(back.l.to_bits(), l.to_bits());
                near(back.c, color.c, 0.001);
                near(way_round(h, back.h), 0.0, 0.1);
            }
        }
    }

    #[test]
    fn each_pixel_has_the_color_that_is_there() {
        let mut throws = dice(2.0);
        for l in LIGHTS {
            let Pixels { data, width, height } = drawn_wheel(200, l);
            assert_eq!((width, height, data.len()), (200, 200, 160_000));
            for _ in 0..300 {
                let (turn, far) = (throws.next() * 2.0 * PI, throws.next() * 98.0);
                let x = (100.0 + far * turn.cos()).floor();
                let y = (100.0 + far * turn.sin()).floor();
                let at = (saturating_usize(y) * 200 + saturating_usize(x)) * 4;
                let color = rgb_of(&color_of(color_at((x + 0.5) / 200.0, (y + 0.5) / 200.0, l)));
                for part in 0..3 {
                    near(f64::from(data[at + part]), color[part] * 255.0, 5.0);
                }
                assert_eq!(data[at + 3], 255);
            }
        }
    }

    #[test]
    fn one_sees_through_what_is_outside_and_the_edge_is_smooth() {
        let Pixels { data, .. } = drawn_wheel(120, 0.7);
        let alphas: Vec<u8> = data.iter().copied().skip(3).step_by(4).collect();
        assert_eq!([alphas[0], alphas[119], alphas[120 * 60 + 60]], [0, 0, 255]);
        let part = alphas.iter().filter(|alpha| **alpha > 0 && **alpha < 255).count();
        assert!(part > 200 && part < 900, "{part} pixels are at the edge");
    }

    #[test]
    fn outside_of_the_wheel_is_the_nearest_color_on_its_edge() {
        let outside = color_at(1.4, 0.5, 0.6);
        assert_eq!(outside, color_at(1.0, 0.5, 0.6));
        near(outside.c, strongest(0.6, 0.0, STRONGEST), 0.001);
    }

    #[test]
    fn a_light_has_the_same_picture_after_many_others() {
        let before = drawn_wheel(60, 0.61).data;
        let mut l = 0.1;
        while l < 0.9 {
            let _ = drawn_wheel(60, l);
            l += 0.05;
        }
        assert_eq!(drawn_wheel(60, 0.61).data, before);
    }

    #[test]
    fn a_number_is_kept_as_a_picture_keeps_it() {
        let kept = [-3.0, 0.4, 0.5, 0.51, 1.5, 2.5, 254.5, 254.51, 300.0, f64::NAN].map(clamped);
        assert_eq!(kept, [0, 0, 0, 1, 2, 2, 254, 255, 255, 0]);
    }

    #[test]
    fn the_wheel_is_as_the_script_draws_it() {
        let mut throws = dice(31.0);
        let mut lines = Vec::new();
        for _ in 0..200 {
            let (l, h) = (throws.between(0.05, 0.98), throws.between(-360.0, 720.0));
            let c = strongest(l, h, STRONGEST) * throws.between(0.0, 1.2);
            let Place { across, down } = place_of(Lch { l, c, h });
            lines.push(format!("place {} {}", js::fixed(across, 12), js::fixed(down, 12)));
            let (right, below) = (throws.between(-0.3, 1.3), throws.between(-0.3, 1.3));
            let at = color_at(right, below, l);
            let (c, h) = (js::fixed(at.c, 12), js::fixed(at.h, 9));
            lines.push(format!("color {} {} {c} {h}", color_of(at), js::text(at.l)));
        }
        let places = [
            (0.5, 0.5),
            (1.0, 0.5),
            (0.5, 0.0),
            (0.0, 0.5),
            (0.5, 1.0),
            (0.0, 0.0),
            (1.0, 1.0),
            (0.75, 0.25),
            (f64::NAN, 0.5),
            (f64::INFINITY, 0.5),
            (0.5, f64::NEG_INFINITY),
        ];
        for (x, y) in places {
            let at = color_at(x, y, 0.6);
            lines.push(format!("at {} {} {}", js::text(at.l), js::text(at.c), js::text(at.h)));
        }
        let wheels = [
            (1, 0.5),
            (2, 0.5),
            (3, 0.7),
            (7, 0.61),
            (16, 0.2),
            (61, 0.9),
            (120, 0.7),
            (200, 0.45),
        ];
        for (size, l) in wheels {
            let Pixels { data, width, height } = drawn_wheel(size, l);
            let text = data.iter().map(ToString::to_string).collect::<Vec<_>>().join(",");
            lines.push(format!(
                "wheel {size} {} {width} {height} {} {}",
                js::text(l),
                data.len(),
                hash_of(&text)
            ));
            if size <= 7 {
                lines.push(text);
            }
        }
        let gold = include_str!("gold/basey_wheel.txt").trim().replace("\r\n", "\n");
        for (line, wanted) in lines.iter().zip(gold.lines()) {
            assert_eq!(line, wanted);
        }
        assert_eq!(lines.len(), gold.lines().count());
    }
}
