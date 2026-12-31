//! A garden of raked sand: long lines, stones in groups, rings in the sand round them, and a few petals that fell on it.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, behind_window, repeated, slider, tiled};
use super::noise::{FAR, field};
use super::rounds::{heights_of, rounds_at};
use super::svg::{Point, blend, both, graded, path, pen};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::{saturating_u32, saturating_usize};
use std::f64::consts::PI;
use std::sync::LazyLock;

/// A stone garden: raked lines in the sand, stones with rings round them, and petals.
pub static SAND: Maker = Maker {
    id: "sand",
    label: english!("Raked sand"),
    detail: english!("A stone garden with lines in the sand"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("stones", english!("Stones"), 0.0, 9.0, 6.0),
        slider("gap", english!("Distance between the lines"), 0.0, 100.0, 40.0),
        slider("rings", english!("Rings round the stones"), 1.0, 9.0, 5.0),
        slider("waves", english!("Waves"), 0.0, 100.0, 40.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    match how.what {
        Use::Pattern => tile(how),
        Use::Head => head(how),
        Use::Scene => scene(how),
    }
}

fn scene(how: &How) -> String {
    let land = field(&mut dice_of(&format!("{} waves", js::text(how.seed))), FAR, FAR);
    let waves = how.value("waves");
    let wave = |x: f64, y: f64| land(x / 640.0, y / 1500.0) * waves * 2.6;
    let room = Room {
        wide: SCENE.wide,
        high: SCENE.high,
        gap: 14.0 + how.value("gap") * 0.18,
        is_tile: false,
        from: 0.0,
        scale: 1.0,
    };
    behind_window(&STONE, &[garden(how, &room, &IN_SCENE, &wave)])
}

fn head(how: &How) -> String {
    let land = field(&mut dice_of(&format!("{} waves", js::text(how.seed))), FAR, FAR);
    let waves = how.value("waves");
    let wave = |x: f64, y: f64| land(x / 260.0, y / 300.0) * waves * 0.4;
    let room = Room {
        wide: HEAD.wide,
        high: HEAD.high,
        gap: 6.5 + how.value("gap") * 0.06,
        is_tile: false,
        from: HEAD.from,
        scale: 0.34,
    };
    behind_name(&STONE, &[garden(how, &room, &IN_HEAD, &wave)])
}

fn tile(how: &How) -> String {
    let side = 480.0;
    let land = field(&mut dice_of(&format!("{} waves", js::text(how.seed))), 2.0, 1.0);
    let waves = how.value("waves");
    let wave = |x: f64, _: f64| land((x / side) * 2.0, 0.5) * waves * 0.9;
    let gap = side / js::round(side / (10.0 + how.value("gap") * 0.12));
    let room = Room {
        wide: side,
        high: side,
        gap,
        is_tile: true,
        from: 0.0,
        scale: 0.42,
    };
    tiled(side, side, 0.58, &STONE, &[garden(how, &room, &IN_TILE, &wave)])
}

/// Where stones can be, the first ones first: two groups and one alone.
const IN_SCENE: [Point; 9] = [
    [1180.0, 660.0],
    [1305.0, 730.0],
    [1110.0, 760.0],
    [480.0, 760.0],
    [1450.0, 280.0],
    [575.0, 815.0],
    [1360.0, 345.0],
    [860.0, 330.0],
    [1235.0, 590.0],
];

const IN_HEAD: [Point; 9] = [
    [1850.0, 52.0],
    [1896.0, 64.0],
    [1560.0, 42.0],
    [1600.0, 56.0],
    [1812.0, 66.0],
    [1330.0, 60.0],
    [1700.0, 20.0],
    [1980.0, 30.0],
    [1440.0, 84.0],
];

const IN_TILE: [Point; 9] = [
    [140.0, 150.0],
    [190.0, 178.0],
    [360.0, 380.0],
    [120.0, 192.0],
    [405.0, 352.0],
    [330.0, 60.0],
    [60.0, 400.0],
    [440.0, 220.0],
    [240.0, 300.0],
];

/// The light on a stone, which comes from above.
static STONE: LazyLock<String> = LazyLock::new(|| graded("s", &blend("@text-62", "@text-24"), None));

/// Where a garden is, and what it is like.
struct Room {
    wide: f64,
    high: f64,
    /// How far it is from one line to the next.
    gap: f64,
    is_tile: bool,
    /// How far from the left the lines begin.
    from: f64,
    /// How large the stones are, where 1 is as in a scene.
    scale: f64,
}

#[derive(Clone)]
struct Stone {
    x: f64,
    y: f64,
    /// Half its length and half its breadth.
    long: f64,
    broad: f64,
    /// Which way it is turned, as a step in the direction of its length.
    cos: f64,
    sin: f64,
    /// Its corners, and where petals lie round it, both from its middle.
    corners: Vec<Point>,
    petals: Vec<Point>,
}

/// Sand with stones at the first of the `places`. `wave` is how far up or down a line goes at a place.
fn garden(how: &How, room: &Room, places: &[Point], wave: &dyn Fn(f64, f64) -> f64) -> String {
    let Room {
        wide,
        high,
        gap,
        is_tile,
        from,
        scale,
    } = *room;
    let rings = how.value("rings");
    let reach = (rings + 1.0) * gap;
    let mut stones: Vec<Stone> = Vec::new();
    let first = places.iter().take(saturating_usize(how.value("stones")));
    for (nth, place) in first.enumerate() {
        let throws = &mut dice_of(&format!("{} stone {nth}", js::text(how.seed)));
        let stone = stone_of(throws, *place, scale);
        if !is_tile {
            stones.push(stone);
            continue;
        }
        let far = (stone.long + reach + gap * 2.5).max(230.0 * scale);
        for [x, y] in repeated(stone.x, stone.y, far, wide, high) {
            stones.push(Stone { x, y, ..stone.clone() });
        }
    }
    let away = |x: f64, y: f64| away_from(&stones, x, y, gap * 2.5);
    let mut lines = pen();
    let mut y = -6.5 * gap;
    while y < high + 7.0 * gap {
        let place_of = |x: f64| -> Point { [x, y + wave(x, y)] };
        let is_free = |x: f64| {
            let [at_x, at_y] = place_of(x);
            away(at_x, at_y) > reach
        };
        for [start, end] in stretches(from - 40.0, wide + 40.0, gap * 2.5, &is_free) {
            let count = ((end - start) / 60.0).ceil().max(2.0);
            let line: Vec<Point> = (0..saturating_u32(count + 1.0))
                .map(f64::from)
                .map(|at| place_of(start + ((end - start) * at) / count))
                .collect();
            lines.soft(&line, false);
        }
        y += gap;
    }
    let mut round_stones = pen();
    let heights = heights_of(&|x, y| -away(x, y), wide, high, gap.max(8.0));
    let mut ring = 1.0;
    while ring <= rings && !stones.is_empty() {
        for round in rounds_at(&heights, (0.35 - ring) * gap) {
            round_stones.soft(&round, true);
        }
        ring += 1.0;
    }
    let line = says![
        "fill": "none",
        "stroke": "@accent",
        "stroke-width": (gap * 0.13).max(1.0),
        "stroke-linecap": "round",
    ];
    [
        path(&lines, &both(&line, &says!["stroke-opacity": 0.45])),
        path(&round_stones, &both(&line, &says!["stroke-opacity": 0.7])),
        stones.iter().map(|stone| drawn_stone(stone, scale)).collect(),
        petals(&stones, &away, scale),
    ]
    .concat()
}

fn stone_of(throws: &mut Dice, [x, y]: Point, scale: f64) -> Stone {
    let (size, slim, turn) = (
        throws.between(34.0, 74.0) * scale,
        throws.between(0.6, 0.85),
        throws.between(-0.5, 0.5),
    );
    let (cos, sin, broad) = (math::cos(turn), math::sin(turn), size * slim);
    let corner = |at: f64| {
        let way = ((at + throws.between(-0.3, 0.3)) / 8.0) * 2.0 * PI;
        let (across, down) = (math::cos(way) * size * 1.06, math::sin(way) * broad * 1.06);
        let far = throws.between(0.9, 1.12);
        [(across * cos - down * sin) * far, (across * sin + down * cos) * far]
    };
    let corners: Vec<Point> = (0..8).map(f64::from).map(corner).collect();
    let aside = 14.0 * scale;
    let (at_x, at_y) = (x + throws.between(-aside, aside), y + throws.between(-aside, aside));
    let petal = |_| {
        let (way, far) = (throws.between(0.0, 2.0 * PI), throws.between(1.2, 3.0) * size);
        [math::cos(way) * far, math::sin(way) * far * 0.8]
    };
    let petals: Vec<Point> = (0..4).map(petal).collect();
    Stone {
        x: at_x,
        y: at_y,
        long: size,
        broad,
        cos,
        sin,
        corners,
        petals,
    }
}

/// How far a place is from the nearest stone. Between two that are close it is a little less, so no ring has a kink.
#[expect(
    clippy::imprecise_flops,
    reason = "a distance is the root of the squares, and is to stay that to the last digit"
)]
fn away_from(stones: &[Stone], x: f64, y: f64, soft: f64) -> f64 {
    let mut away = 9999.0;
    for stone in stones {
        let (to_x, to_y) = (x - stone.x, y - stone.y);
        let (along, across) = (
            (to_x * stone.cos + to_y * stone.sin) / stone.long,
            (to_y * stone.cos - to_x * stone.sin) / stone.broad,
        );
        let parts = (along * along + across * across).sqrt();
        // In the very middle of a stone there would be nothing to divide by.
        let parts = if parts == 0.0 || parts.is_nan() { 0.001 } else { parts };
        let one = (to_x * to_x + to_y * to_y).sqrt() * (1.0 - 1.0 / parts);
        let both = (soft - (one - away).abs()).max(0.0) / soft;
        away = one.min(away) - both * both * soft * 0.25;
    }
    away
}

/// A stone with its shadow and with light on it.
fn drawn_stone(stone: &Stone, scale: f64) -> String {
    let shape = |aside: f64, down: f64, size: f64| {
        let corners: Vec<Point> = stone
            .corners
            .iter()
            .map(|[to_x, to_y]| [stone.x + to_x * size + aside, stone.y + to_y * size + down])
            .collect();
        let mut drawn = pen();
        drawn.soft(&corners, true);
        drawn
    };
    [
        path(
            &shape(5.0 * scale, 8.0 * scale, 1.03),
            &says!["fill": "#000000", "fill-opacity": 0.25],
        ),
        path(&shape(0.0, 0.0, 1.0), &says!["fill": "url(#s)"]),
        path(
            &shape(-5.0 * scale, -7.0 * scale, 0.62),
            &says!["fill": "#ffffff", "fill-opacity": 0.09],
        ),
    ]
    .concat()
}

/// The petals round the stones, but none on a stone.
fn petals(stones: &[Stone], away: &dyn Fn(f64, f64) -> f64, scale: f64) -> String {
    let mut drawn = pen();
    for stone in stones {
        for [across, down] in &stone.petals {
            let (at_x, at_y) = (stone.x + across, stone.y + down);
            if away(at_x, at_y) < 20.0 * scale {
                continue;
            }
            // Which way it points is left to where it is: that looks like chance too.
            let (turn, size) = (across * 0.7 + down, (10.0 + (across.abs() % 6.0)) * scale);
            let (to_x, to_y) = (math::cos(turn) * size, math::sin(turn) * size);
            drawn
                .move_to(at_x - to_x, at_y - to_y)
                .bend([at_x - to_y * 0.95, at_y + to_x * 0.95], at_x + to_x, at_y + to_y)
                .bend([at_x + to_y * 0.75, at_y - to_x * 0.75], at_x - to_x, at_y - to_y)
                .close();
        }
    }
    path(&drawn, &says!["fill": "@second", "fill-opacity": 0.95])
}

/// The parts of the way from one place to another that are free.
fn stretches(from: f64, to: f64, step: f64, is_free: &dyn Fn(f64) -> bool) -> Vec<[f64; 2]> {
    let mut all = Vec::new();
    let edge_of = |mut free: f64, mut taken: f64| {
        for _ in 0..6 {
            let middle = f64::midpoint(free, taken);
            if is_free(middle) {
                free = middle;
            } else {
                taken = middle;
            }
        }
        free
    };
    let mut start = is_free(from).then_some(from);
    let mut at = from + step;
    while at < to + step {
        if is_free(at) {
            if start.is_none() {
                start = Some(edge_of(at, at - step));
            }
        } else if let Some(begun) = start.take() {
            all.push([begun, edge_of(at - step, at)]);
        }
        at += step;
    }
    if let Some(begun) = start {
        all.push([begun, to]);
    }
    all
}
