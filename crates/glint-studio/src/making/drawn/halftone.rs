//! Dots as in an old print: large where there is much ink, small where there is little, and in two inks side by side.

use super::maker::{HEAD, How, Maker, SCENE, Use, slider, tiled};
use super::noise::{FAR, Field, field, in_round, rough, within};
use super::svg::{Pen, Point, drawing, path, pen};
use crate::making::chance::dice_of;
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::{nearest_f64, saturating_usize};

/// Draws halftone dots.
pub static HALFTONE: Maker = Maker {
    id: "halftone",
    label: english!("Halftone dots"),
    detail: english!("Dots of two inks, as in an old print"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("size", english!("Distance between the dots"), 0.0, 100.0, 40.0),
        slider("much", english!("How much ink"), 10.0, 100.0, 50.0),
        slider("waves", english!("Waves"), 0.0, 100.0, 50.0),
        slider("second", english!("Second ink"), 0.0, 100.0, 60.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    if how.what == Use::Pattern {
        tile(how)
    } else {
        print(how)
    }
}

/// Much ink at the lower right, and less and less from there.
fn print(how: &How) -> String {
    let is_head = how.what == Use::Head;
    let (wide, high) = if is_head {
        (HEAD.wide, HEAD.high)
    } else {
        (SCENE.wide, SCENE.high)
    };
    let (size, waves, share) = (how.value("size"), how.value("waves"), how.value("second"));
    let gap = if is_head { 12.0 + size * 0.1 } else { 28.0 + size * 0.3 };
    let long = if is_head { 190.0 } else { 560.0 };
    let seed = js::text(how.seed);
    let wave = rough(field(&mut dice_of(&format!("{seed} ink")), FAR, FAR), 2.0, 0.35);
    let other = field(&mut dice_of(&format!("{seed} second")), FAR, FAR);
    // The land is turned, or its hills would stand in rows with the window.
    let turned = |land: &Field, x: f64, y: f64| land((x * 0.8 + y * 0.6) / long, (y * 0.8 - x * 0.6) / long);
    let slope = |x: f64, y: f64| {
        if is_head {
            (x - 1590.0) / 540.0 + y / 900.0
        } else {
            (x * 0.84 + y * 0.82 - 1240.0) / 1000.0
        }
    };
    let usual = 0.38 + (how.value("much") - 50.0) * 0.009;
    let ink = |x: f64, y: f64| within(usual + slope(x, y) + turned(&wave, x, y) * waves * 0.013, 0.0, 0.85);
    let some = within(share / 20.0, 0.0, 1.0);
    let part = |x: f64, y: f64| within(share * 0.009 + turned(&other, x, y) * 1.6, 0.0, 1.0) * some;
    let first = |x: f64, y: f64| ink(x, y) * (1.0 - part(x, y) * 0.9);
    let second = |x: f64, y: f64| ink(x, y) * part(x, y);
    drawing(
        wide,
        high,
        &[
            ink_of("@accent", gap, &first, &places_of(wide, high, gap, 0.32)),
            ink_of("@second", gap, &second, &places_of(wide, high, gap, 1.1)),
        ],
    )
}

/// Clouds of the one ink, and of the other where the first has none.
fn tile(how: &How) -> String {
    let (waves, share) = (how.value("waves"), how.value("second"));
    let gap = 16.0 + 2.0 * js::round(how.value("size") * 0.08);
    let count = 2.0 * js::round(240.0 / gap);
    let side = count * gap;
    let land = field(&mut dice_of(&format!("{} ink", js::text(how.seed))), 2.0, 2.0);
    let wave = |x: f64, y: f64| land((x / side) * 2.0 + 0.3, (y / side) * 2.0 + 0.3) * (0.25 + waves * 0.013);
    let much = how.value("much") * 0.005 - 0.08;
    // Each second row stands between those over it and under it. What is on the first edge is on the last one too.
    let places = |aside: f64| {
        let mut all: Vec<Point> = Vec::new();
        let mut at = 0.0;
        while at < (count + 1.0) * (count * 2.0 + 1.0) {
            let row = (at / (count + 1.0)).floor();
            let shifted = row + aside;
            let x = ((at % (count + 1.0)) + in_round(shifted / 2.0, 1.0)) * gap;
            if x <= side {
                all.push([x, (row * gap) / 2.0]);
            }
            at += 1.0;
        }
        all
    };
    let near = gap * 0.707;
    tiled(
        side,
        side,
        0.36,
        "",
        &[
            ink_of("@accent", near, &|x, y| much + wave(x, y), &places(0.0)),
            ink_of(
                "@second",
                near,
                &|x, y| ((much - wave(x, y)) * share) / 60.0,
                &places(1.0),
            ),
        ],
    )
}

/// How many sizes of dots there are.
const SIZES: f64 = 12.0;

/// The dots of one ink: one at each of the `places`, as large as there is ink there, from 0 to 1.
fn ink_of(color: &str, gap: f64, ink: &dyn Fn(f64, f64) -> f64, places: &[Point]) -> String {
    let mut all: Vec<Pen> = (0..=saturating_usize(SIZES)).map(|_| pen()).collect();
    for &[x, y] in places {
        let size = js::round(within(ink(x, y), 0.0, 1.0).sqrt() * SIZES);
        if let Some(dots) = all.get_mut(saturating_usize(size)) {
            dots.dot(x, y);
        }
    }
    all.iter()
        .enumerate()
        .skip(2)
        .map(|(size, dots)| {
            let says = says![
                "stroke": color,
                "stroke-linecap": "round",
                "stroke-opacity": 0.85,
                "stroke-width": (nearest_f64(size) / SIZES) * gap,
            ];
            path(dots, &says)
        })
        .collect()
}

/// Places in rows that are turned by an angle, and that go over all edges.
fn places_of(wide: f64, high: f64, gap: f64, turn: f64) -> Vec<Point> {
    let (cos, sin) = (math::cos(turn), math::sin(turn));
    let far = (math::hypot2(wide, high) / 2.0 / gap).ceil() + 1.0;
    let mut places = Vec::new();
    let mut row = -far;
    while row <= far {
        let mut column = -far;
        while column <= far {
            let x = wide / 2.0 + (column * cos - row * sin) * gap;
            let y = high / 2.0 + (column * sin + row * cos) * gap;
            if x > -gap / 2.0 && y > -gap / 2.0 && x < wide + gap / 2.0 && y < high + gap / 2.0 {
                places.push([x, y]);
            }
            column += 1.0;
        }
        row += 1.0;
    }
    places
}
