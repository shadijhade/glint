//! A floor of terrazzo: chips of colored stone in all sizes, with crumbs where there is room between them.

use super::cells::{Break, Cell, cells_of, cut};
use super::maker::{HEAD, How, Maker, Use, behind_name, often_of, repeated, slider, tiled};
use super::noise::along;
use super::svg::{Pen, Point, path, pen};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::saturating_usize;
use std::f64::consts::PI;

/// Draws a floor of terrazzo.
pub static TERRAZZO: Maker = Maker {
    id: "terrazzo",
    label: english!("Terrazzo"),
    detail: english!("Chips of colored stone"),
    uses: &[Use::Pattern, Use::Head],
    sliders: &[
        slider("size", english!("Size of the stones"), 0.0, 100.0, 45.0),
        slider("many", english!("How close the stones are"), 0.0, 100.0, 55.0),
        slider("crumbs", english!("Crumbs"), 0.0, 100.0, 50.0),
        slider("colors", english!("Colors"), 1.0, 6.0, 5.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    let asked = how.value("size");
    if how.what == Use::Pattern {
        let side = 520.0;
        let room = Room {
            wide: side,
            high: side,
            size: 33.0 + asked * 0.62,
            much: &|_| 1.0,
            places_of: &|x, y, reach| repeated(x, y, reach, side, side),
        };
        return tiled(side, side, 0.36, "", &[floor(how, &room)]);
    }
    // The floor goes on beyond the edges by one stone, and toward the folder's name all stones get smaller.
    let beyond = 24.0 + asked * 0.45;
    let room = Room {
        wide: HEAD.wide + 2.0 * beyond,
        high: HEAD.high + 2.0 * beyond,
        size: beyond,
        much: &|x| along(x, 800.0, 1750.0),
        places_of: &|x, y, _| vec![[x - beyond, y - beyond]],
    };
    behind_name("", &[floor(how, &room)])
}

/// A color of the stones, and how often it is thrown.
struct Stone {
    fill: &'static str,
    much: f64,
    often: f64,
}

/// The colors of the stones, and how often each is thrown.
const STONES: [Stone; 6] = [
    Stone {
        fill: "@accent",
        much: 0.85,
        often: 10.0,
    },
    Stone {
        fill: "@text",
        much: 0.4,
        often: 8.0,
    },
    Stone {
        fill: "@second",
        much: 0.85,
        often: 6.0,
    },
    Stone {
        fill: "@folder",
        much: 0.8,
        often: 5.0,
    },
    Stone {
        fill: "@accent",
        much: 0.4,
        often: 6.0,
    },
    Stone {
        fill: "@text",
        much: 0.8,
        often: 3.0,
    },
];

/// Where a floor is.
struct Room<'at> {
    wide: f64,
    high: f64,
    /// How large the stones are.
    size: f64,
    /// How much of a stone there is so far from the left, from 0 to 1.
    much: &'at dyn Fn(f64) -> f64,
    /// Where in the drawing a stone is that reaches so far from its middle.
    places_of: &'at dyn Fn(f64, f64, f64) -> Vec<Point>,
}

fn floor(how: &How, room: &Room) -> String {
    let (size, much) = (room.size, room.much);
    let seed = js::text(how.seed);
    let stones = &STONES[..saturating_usize(how.value("colors")).min(STONES.len())];
    let often: Vec<f64> = stones.iter().map(|stone| stone.often).collect();
    let mut all: Vec<Pen> = stones.iter().map(|_| pen()).collect();
    let mut throws = dice_of(&format!("{seed} stones"));
    let ground = Break {
        wide: room.wide,
        high: room.high,
        across: 3.0_f64.max(js::round(room.wide / size)),
        down: 2.0 * 1.0_f64.max(js::round(room.high / size / 1.732)),
        loose: 1.0,
        gap: 0.0,
    };
    let cells = cells_of(&mut dice_of(&format!("{seed} floor")), &ground);
    let mut put = |color: usize, corners: &[Point], x: f64, y: f64, reach: f64| {
        for [at_x, at_y] in (room.places_of)(x, y, reach) {
            if let Some(lines) = all.get_mut(color) {
                lines.straight(&moved(corners, at_x, at_y), true);
            }
        }
    };
    for Cell { x, y, corners } in &cells {
        let (here, kind) = (much(*x), often_of(&mut throws, &often));
        let whole = sized(corners, throws.between(0.25, 0.7) + how.value("many") * 0.0025);
        let stone = chipped(&whole, size, &mut throws);
        if here > 0.04 {
            put(kind, &sized(&stone, here), *x, *y, size * 1.4);
        }
        // Where three stones meet is the highest corner of one or the lowest of another, so no place has two crumbs.
        let mut by_height = corners.clone();
        by_height.sort_by(|one, other| one[1].total_cmp(&other[1]));
        let (Some(highest), Some(lowest)) = (by_height.first(), by_height.last()) else {
            continue;
        };
        for [to_x, to_y] in [*highest, *lowest] {
            let (chance, color) = (throws.next() * 110.0, often_of(&mut throws, &often));
            let small = size * throws.between(0.05, 0.13);
            let crumb = crumb_of(small, &mut throws);
            if chance < how.value("crumbs") * much(x + to_x) {
                put(color, &crumb, x + to_x, y + to_y, small * 2.0);
            }
        }
    }
    all.iter()
        .zip(stones)
        .map(|(lines, stone)| path(lines, &says!["fill": stone.fill, "fill-opacity": stone.much]))
        .collect()
}

fn sized(corners: &[Point], size: f64) -> Vec<Point> {
    corners.iter().map(|[x, y]| [x * size, y * size]).collect()
}

fn moved(corners: &[Point], x: f64, y: f64) -> Vec<Point> {
    corners.iter().map(|[to_x, to_y]| [x + to_x, y + to_y]).collect()
}

/// A stone with a corner or two broken off.
fn chipped(corners: &[Point], size: f64, throws: &mut Dice) -> Vec<Point> {
    let mut left = corners.to_vec();
    for _ in 0..3 {
        let way = throws.between(0.0, 2.0 * PI);
        left = cut(&left, math::cos(way), math::sin(way), size * throws.between(0.16, 0.4));
    }
    left
}

fn crumb_of(size: f64, throws: &mut Dice) -> Vec<Point> {
    let (corners, turn) = (throws.whole(3.0, 5.0), throws.between(0.0, 6.0));
    let mut all = Vec::new();
    let mut nth = 0.0;
    while nth < corners {
        let (way, far) = (turn + (nth * 2.0 * PI) / corners, size * throws.between(0.7, 1.2));
        all.push([math::cos(way) * far, math::sin(way) * far]);
        nth += 1.0;
    }
    all
}
