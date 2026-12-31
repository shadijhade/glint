//! The wheel that colors are chosen on. All of it is equally light: the colors go round it, and they get stronger
//! outwards. Its edge is the strongest that a screen has there, so there is no hole in it. A handle on it is a color
//! of that light, and a rule says how the other handles turn with the one that is dragged.

use super::super::Color;
use super::super::make::oklch::Oklch;
use super::Sight;
use crate::num::{nearest_f64, saturating_u8, saturating_usize};
use serde::Deserialize;

/// So many places are reckoned round the wheel, and so many outwards from its middle. The rest is between them.
const ROUND: usize = 360;
const OUT: usize = 24;

/// How light a wheel is at the least and at the most: what is nearly black or white has no colors to choose from.
pub const LIGHTS: std::ops::RangeInclusive<f64> = 0.05..=0.97;

/// With less of its strength than this a handle is a gray, by which the others can't be measured.
const GRAY: f64 = 0.004;

/// Where a handle is on the wheel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// How far round the wheel it is, in degrees: from the right, and upwards from there.
    pub turn: f64,
    /// How far out from the middle it is, from 0 to 1: how strong its color is, of what a screen has there.
    pub out: f64,
}

impl Spot {
    /// The spot at a place in the wheel's picture: how far from the left and from the top, both from 0 to 1. For a
    /// place outside of the wheel it is the nearest on its edge.
    #[must_use]
    pub fn at(across: f64, down: f64) -> Self {
        let (right, up) = (across * 2. - 1., 1. - down * 2.);
        Self {
            turn: up.atan2(right).to_degrees().rem_euclid(360.),
            out: right.hypot(up).min(1.),
        }
    }

    /// Where it is in the wheel's picture: how far from the left and from the top, both from 0 to 1.
    #[must_use]
    pub fn place(self) -> (f64, f64) {
        let (out, turn) = (self.out / 2., self.turn.to_radians());
        (0.5 + out * turn.cos(), 0.5 - out * turn.sin())
    }

    /// The spot of `color`, and how light that is, from 0 to 1.
    #[must_use]
    pub fn of(color: Color) -> (Self, f64) {
        let own = Oklch::of(color);
        let spot = Self {
            turn: own.hue,
            out: own.strength(),
        };
        (spot, own.light)
    }

    /// Its color on a wheel that is so light.
    #[must_use]
    pub fn color(self, light: f64) -> Color {
        Oklch::of_strength(light, self.turn, self.out).color()
    }
}

/// How the handles of a wheel go with the one that is moved.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
pub struct Rule {
    /// How far each handle is from the first, in degrees round the wheel. Where the rule doesn't say that, there are
    /// none, and each moves by itself.
    #[serde(default)]
    pub turns: Vec<f64>,
    /// Whether all of them turn as one, each as far from the others as it is.
    #[serde(default)]
    pub together: bool,
}

impl Rule {
    /// The handles once the one at `which` is at `to`. The others turn with it as the rule says, and get stronger or
    /// paler by as much as it does. `spots` is where they were when that one was taken: reckoned from there, nothing
    /// is lost on the way.
    #[must_use]
    pub fn moved(&self, spots: &[Spot], which: usize, to: Spot) -> Vec<Spot> {
        let Some(was) = spots.get(which).copied() else {
            return spots.to_vec();
        };
        let own: Vec<f64>;
        let turns: &[f64] = if self.together {
            own = spots.iter().map(|spot| spot.turn).collect();
            &own
        } else {
            &self.turns
        };
        let times = if was.out < GRAY { 1. } else { to.out / was.out };
        let from = turns.get(which).copied();
        let each = spots.iter().enumerate().map(|(at, spot)| {
            if at == which {
                return to;
            }
            match from.zip(turns.get(at)) {
                Some((from, turn)) => Spot {
                    turn: (to.turn + turn - from).rem_euclid(360.),
                    out: (spot.out * times).clamp(0., 1.),
                },
                None => *spot,
            }
        });
        each.collect()
    }
}

/// The wheel in colors of the light `light`, as `eye` sees them: a picture of `size` by `size` pixels, each its red,
/// green, blue and cover. Around the wheel its edge goes on into the corners: whoever draws the picture cuts it
/// round, which is sharp at any size, and so a small picture is enough for a large wheel.
#[must_use]
pub fn picture(size: usize, light: f64, eye: Sight) -> Vec<u8> {
    let colors = colors_at(light, eye);
    let mut data = vec![0; size * size * 4];
    let radius = nearest_f64(size) / 2.;
    for (at, pixel) in data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = (nearest_f64(at % size), nearest_f64(at / size));
        let (right, up) = (x + 0.5 - radius, radius - y - 0.5);
        let turn = up.atan2(right) / std::f64::consts::TAU;
        let turn = if turn < 0. { turn + 1. } else { turn };
        let [red, green, blue] = painted(&colors, turn, (right.hypot(up) / radius).min(1.));
        *pixel = [red, green, blue, u8::MAX];
    }
    data
}

/// What is at a place on the wheel, so far round it and so far out from its middle, both from 0 to 1.
fn painted(colors: &[[f64; 3]], turn: f64, out: f64) -> [u8; 3] {
    let (round, ring) = (turn * nearest_f64(ROUND), ring_at(out));
    let before = saturating_usize(round.floor()).min(ROUND - 1);
    let inside = saturating_usize(ring.floor()).min(OUT - 1);
    let (on, further) = (round - nearest_f64(before), ring - nearest_f64(inside));
    let at = before * (OUT + 1) + inside;
    let next = at + OUT + 1;
    let part = |part: usize| {
        let here = colors[at][part] * (1. - further) + colors[at + 1][part] * further;
        let there = colors[next][part] * (1. - further) + colors[next + 1][part] * further;
        saturating_u8(here * (1. - on) + there * on)
    };
    [part(0), part(1), part(2)]
}

/// The rings are closer together at the edge, where one part of a color comes to its end and changes the fastest.
fn ring_at(out: f64) -> f64 {
    (1. - (1. - out).sqrt()) * nearest_f64(OUT)
}

/// How far out a ring is.
fn out_of(ring: usize) -> f64 {
    1. - (1. - nearest_f64(ring) / nearest_f64(OUT)).powi(2)
}

/// The colors of the light `light`: one place after another round the wheel, and at each ring by ring from the
/// middle outwards.
fn colors_at(light: f64, eye: Sight) -> Vec<[f64; 3]> {
    let mut colors = Vec::with_capacity((ROUND + 1) * (OUT + 1));
    for round in 0..=ROUND {
        let hue = nearest_f64(round) * 360. / nearest_f64(ROUND);
        let most = Oklch::strongest(light, hue);
        for ring in 0..=OUT {
            let color = eye.sees(Oklch::new(light, most * out_of(ring), hue).color());
            colors.push(color.0.map(f64::from));
        }
    }
    colors
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_about(one: f64, other: f64, by: f64) -> bool {
        (one - other).abs() <= by
    }

    #[test]
    fn a_spot_is_where_its_place_in_the_picture_is() {
        let middle = Spot::at(0.5, 0.5);
        assert!(middle.out < 1e-9);
        let right = Spot::at(1., 0.5);
        assert!(is_about(right.turn, 0., 1e-9) && is_about(right.out, 1., 1e-9));
        let top = Spot::at(0.5, 0.25);
        assert!(is_about(top.turn, 90., 1e-9) && is_about(top.out, 0.5, 1e-9));
        let outside = Spot::at(-1., 0.5);
        assert!(
            is_about(outside.turn, 180., 1e-9) && is_about(outside.out, 1., 1e-9),
            "{outside:?}"
        );
        for (across, down) in [(0.2, 0.3), (0.9, 0.6), (0.5, 0.95)] {
            let (back, below) = Spot::at(across, down).place();
            assert!(is_about(back, across, 1e-9) && is_about(below, down, 1e-9));
        }
    }

    #[test]
    fn a_color_is_found_again_where_it_is_on_the_wheel() {
        for color in [
            Color([200, 60, 50]),
            Color([30, 90, 220]),
            Color([120, 160, 90]),
            Color([128, 128, 128]),
        ] {
            let (spot, light) = Spot::of(color);
            let back = spot.color(light);
            let far = |part: usize| (i32::from(back.0[part]) - i32::from(color.0[part])).abs();
            assert!(far(0) + far(1) + far(2) <= 3, "{color:?} came back as {back:?}");
        }
        let (gray, _) = Spot::of(Color([128, 128, 128]));
        assert!(gray.out < 0.01, "{gray:?}");
        let (red, _) = Spot::of(Color([255, 0, 0]));
        assert!(red.out > 0.99, "a screen has no stronger red: {red:?}");
    }

    #[test]
    fn the_other_handles_turn_with_the_one_that_is_dragged() {
        let spot = |turn: f64, out: f64| Spot { turn, out };
        let spots = [spot(10., 0.5), spot(130., 0.8), spot(250., 0.4)];
        let rule = Rule {
            turns: vec![0., 120., 240.],
            together: false,
        };
        let moved = rule.moved(&spots, 1, spot(100., 0.4));
        assert_eq!(moved[1], spot(100., 0.4));
        assert!(is_about(moved[0].turn, 340., 1e-9) && is_about(moved[0].out, 0.25, 1e-9));
        assert!(is_about(moved[2].turn, 220., 1e-9) && is_about(moved[2].out, 0.2, 1e-9));
        // Each as far from the others as it is.
        let together = Rule {
            turns: Vec::new(),
            together: true,
        };
        let moved = together.moved(&spots, 0, spot(40., 1.));
        assert!(is_about(moved[1].turn, 160., 1e-9) && is_about(moved[1].out, 1., 1e-9));
        assert!(is_about(moved[2].turn, 280., 1e-9) && is_about(moved[2].out, 0.8, 1e-9));
        // Each by itself.
        let free = Rule::default().moved(&spots, 2, spot(300., 0.1));
        assert_eq!(free, [spots[0], spots[1], spot(300., 0.1)]);
        // A rule that says nothing of a handle leaves it where it is, and there is no handle that isn't there.
        let short = Rule {
            turns: vec![0., 180.],
            together: false,
        };
        assert_eq!(short.moved(&spots, 0, spot(20., 0.5))[2], spots[2]);
        assert_eq!(short.moved(&spots, 7, spot(20., 0.5)), spots);
        // A gray has no strength that the others could get stronger by.
        let grays = [spot(0., 0.), spot(180., 0.6)];
        assert!(is_about(short.moved(&grays, 0, spot(90., 0.9))[1].out, 0.6, 1e-9));
    }

    #[test]
    fn the_wheel_is_round_and_has_every_color_of_its_light() {
        let size = 64;
        let wheel = picture(size, 0.7, Sight::Usual);
        assert_eq!(wheel.len(), size * size * 4);
        let pixel = |x: usize, y: usize| <[u8; 4]>::try_from(&wheel[(y * size + x) * 4..][..4]).expect("four");
        // A corner is what the edge is on the way to it, for who cuts the picture round.
        assert_eq!(pixel(0, 0)[3], 255);
        let (corner, edge) = (pixel(0, 0), pixel(9, 9));
        assert!(
            (0..3).all(|part| corner[part].abs_diff(edge[part]) < 12),
            "{corner:?} {edge:?}"
        );
        // Its middle is a gray, and its edge is not.
        let [red, green, blue, _] = pixel(size / 2, size / 2);
        assert!(
            red.abs_diff(green) < 6 && green.abs_diff(blue) < 6,
            "{red} {green} {blue}"
        );
        let [red, green, blue, cover] = pixel(size - 3, size / 2);
        assert!(
            cover == 255 && red > green && red > blue,
            "red is at the right: {red} {green} {blue}"
        );
        // All of it is as light as it says, as far as a screen has that.
        let light = Oklch::of(Color([red, green, blue])).light;
        assert!(is_about(light, 0.7, 0.03), "{light}");
        // Another eye sees another wheel.
        assert_ne!(picture(size, 0.7, Sight::NoGreen), wheel);
    }
}
