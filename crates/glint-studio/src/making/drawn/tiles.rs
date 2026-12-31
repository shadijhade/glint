//! Star tiles, as on a wall in Morocco. Under them is a net of regular shapes: from the middle of each side go two
//! lines at one angle, and where they meet there are stars, with crosses and kites between them.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, slider, tiled};
use super::noise::{FAR, along, field, in_round};
use super::svg::{Point, drawing, path, pen};
use crate::making::chance::dice_of;
use crate::making::js;
use crate::making::math;
use crate::{english, says};
use glint_model::num::saturating_usize;
use std::collections::HashMap;
use std::f64::consts::{FRAC_1_SQRT_2, PI, SQRT_2};
use std::sync::LazyLock;

/// Draws star tiles.
pub static TILES: Maker = Maker {
    id: "tiles",
    label: english!("Star tiles"),
    detail: english!("Stars and crosses, as on a wall in Morocco"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("size", english!("Size of the tiles"), 0.0, 100.0, 45.0),
        slider("points", english!("Sharpness of the stars"), 0.0, 100.0, 60.0),
        slider("gap", english!("Gaps"), 0.0, 100.0, 35.0),
        slider("colors", english!("Colors"), 1.0, 5.0, 4.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    let seed = js::text(how.seed);
    let nets = &*NETS;
    let net = &nets[dice_of(&format!("{seed} net")).place(nets.len()).min(nets.len() - 1)];
    let size = how.value("size");
    if how.what == Use::Pattern {
        let long = net.scale * (22.0 + size * 0.3);
        let [across, down] = [net.wide, net.high].map(|side| 1.0_f64.max(js::round(300.0 / side / long)));
        let wide = 4.0 * js::round((net.wide * long * across) / 4.0);
        let high = 4.0 * js::round((net.high * long * down) / 4.0);
        let on = Wall {
            wide,
            high,
            across,
            down,
            is_tile: true,
            there: &|_, _| 1.0,
        };
        return tiled(wide, high, 0.34, "", &[wall(how, net, &on)]);
    }
    if how.what == Use::Head {
        let long = net.scale * (17.0 + size * 0.26);
        let (across, down) = (HEAD.wide / net.wide / long, HEAD.high / net.high / long);
        let clouds = field(&mut dice_of(&format!("{seed} clouds")), FAR, FAR);
        let on = Wall {
            wide: HEAD.wide,
            high: HEAD.high,
            across,
            down,
            is_tile: false,
            there: &|x, y| along(x + clouds(x / 90.0, y / 90.0) * 260.0, 1050.0, 1750.0),
        };
        return behind_name("", &[wall(how, net, &on)]);
    }
    let long = net.scale * (58.0 + size * 0.62);
    let (across, down) = (SCENE.wide / net.wide / long, SCENE.high / net.high / long);
    let clouds = field(&mut dice_of(&format!("{seed} clouds")), FAR, FAR);
    let on = Wall {
        wide: SCENE.wide,
        high: SCENE.high,
        across,
        down,
        is_tile: false,
        there: &|x, y| {
            along(
                x * 0.62 + y * 0.78 + clouds(x / 260.0, y / 260.0) * 300.0,
                520.0,
                1250.0,
            )
        },
    };
    drawing(SCENE.wide, SCENE.high, &[wall(how, net, &on)])
}

/// Half a turn, as an angle.
const HALF: f64 = PI;

/// A shape of a net. All of its sides are 1 long.
#[derive(Clone, Copy)]
struct Shape {
    sides: f64,
    x: f64,
    y: f64,
    /// Which way it is from its middle to that of its first side.
    turn: f64,
}

/// Shapes that cover all without a gap, and how far it is until they begin anew.
struct Net {
    wide: f64,
    high: f64,
    all: Vec<Shape>,
    /// How large its sides are drawn, so that the stars of all nets are about as large.
    scale: f64,
}

/// How far the middle of a side is from the middle of a shape.
fn beside_of(sides: f64) -> f64 {
    0.5 / math::tan(HALF / sides)
}

/// How far a corner is from the middle of a shape.
fn corner_of(sides: f64) -> f64 {
    0.5 / math::sin(HALF / sides)
}

/// A net with its largest shapes as the cells of a honeycomb stand, one `step` apart, and the others `around` each.
fn honeycomb(step: f64, scale: f64, around: &[Shape]) -> Net {
    let (wide, high) = (step, step * 3_f64.sqrt());
    let all = [[0.0, 0.0], [wide / 2.0, high / 2.0]]
        .into_iter()
        .flat_map(|[to_x, to_y]| {
            around.iter().map(move |shape| Shape {
                x: shape.x + to_x,
                y: shape.y + to_y,
                ..*shape
            })
        })
        .collect();
    Net { wide, high, all, scale }
}

/// A shape that is so `far` away in the direction `way`, in degrees as its `turn`.
fn shape_at(sides: f64, far: f64, way: f64, turn: f64) -> Shape {
    Shape {
        sides,
        x: math::cos((way / 180.0) * HALF) * far,
        y: math::sin((way / 180.0) * HALF) * far,
        turn: (turn / 180.0) * HALF,
    }
}

/// Between three shapes that are a `step` from each other.
fn amid(step: f64) -> f64 {
    step / 3_f64.sqrt()
}

static NETS: LazyLock<[Net; 4]> = LazyLock::new(|| {
    let root = 3_f64.sqrt();
    // How far the largest shapes of each honeycomb are from one another.
    let (wide, middling, narrow) = (3.0 + root, 2.0 + root, 1.0 + root);
    [
        // Octagons and squares.
        Net {
            wide: 1.0 + SQRT_2,
            high: 1.0 + SQRT_2,
            all: vec![
                shape_at(8.0, 0.0, 0.0, 0.0),
                shape_at(4.0, 1.0 + FRAC_1_SQRT_2, 45.0, 45.0),
            ],
            scale: 1.45,
        },
        // Dodecagons, hexagons and squares.
        honeycomb(
            wide,
            0.95,
            &[
                shape_at(12.0, 0.0, 0.0, 0.0),
                shape_at(4.0, wide / 2.0, 0.0, 0.0),
                shape_at(4.0, wide / 2.0, 60.0, 60.0),
                shape_at(4.0, wide / 2.0, 120.0, 120.0),
                shape_at(6.0, amid(wide), 30.0, 30.0),
                shape_at(6.0, amid(wide), 90.0, 30.0),
            ],
        ),
        // Dodecagons and triangles.
        honeycomb(
            middling,
            1.05,
            &[
                shape_at(12.0, 0.0, 0.0, 0.0),
                shape_at(3.0, amid(middling), 30.0, 90.0),
                shape_at(3.0, amid(middling), 90.0, 30.0),
            ],
        ),
        // Hexagons, squares and triangles.
        honeycomb(
            narrow,
            1.4,
            &[
                shape_at(6.0, 0.0, 0.0, 0.0),
                shape_at(4.0, narrow / 2.0, 0.0, 0.0),
                shape_at(4.0, narrow / 2.0, 60.0, 60.0),
                shape_at(4.0, narrow / 2.0, 120.0, 120.0),
                shape_at(3.0, amid(narrow), 30.0, 30.0),
                shape_at(3.0, amid(narrow), 90.0, 90.0),
            ],
        ),
    ]
});

/// The colors, which are given to the kinds of pieces by chance: what fills them, and how much of it.
const COLORS: [(&str, f64); 5] = [
    ("@accent", 0.9),
    ("@second", 0.9),
    ("@accent", 0.42),
    ("@folder", 0.85),
    ("@text", 0.7),
];

/// Where a wall is, and how many times its net is on it.
struct Wall<'there> {
    wide: f64,
    high: f64,
    across: f64,
    down: f64,
    is_tile: bool,
    /// How many of the tiles are at a place, from 0 to 1. What is at the edge of them has come loose.
    there: &'there dyn Fn(f64, f64) -> f64,
}

fn wall(how: &How, net: &Net, on: &Wall) -> String {
    let Wall {
        wide,
        high,
        across,
        down,
        is_tile,
        there,
    } = *on;
    let seed = js::text(how.seed);
    let (unit_x, unit_y) = (wide / across / net.wide, high / down / net.high);
    let count = saturating_usize(how.value("colors")).min(COLORS.len());
    let colors = dice_of(&format!("{seed} colors")).mixed(&COLORS[..count]);
    let mut lines: Vec<_> = colors.iter().map(|_| pen()).collect();
    let mut throws = dice_of(&format!("{seed} loose"));
    for piece in pieces_of(net, across.ceil(), down.ceil(), how) {
        let (x, y) = (piece.x * unit_x, piece.y * unit_y);
        let (chance, way, far, turn) = (throws.next(), throws.next(), throws.next(), throws.between(-1.0, 1.0));
        let here = there(x, y);
        if chance > here * 1.6 || is_out(x, wide, unit_x) || is_out(y, high, unit_y) {
            continue;
        }
        let gone = 1.0 - here;
        let loose = if is_tile { 0.0 } else { gone * gone };
        let to_x = x + math::cos(way * 2.0 * HALF) * far * loose * unit_x;
        let to_y = y + math::sin(way * 2.0 * HALF) * far * loose * unit_y;
        let (cos, sin) = (math::cos(turn * loose * 1.5), math::sin(turn * loose * 1.5));
        let Some(of_kind) = piece.kind.checked_rem(colors.len()).and_then(|at| lines.get_mut(at)) else {
            continue;
        };
        for corners in &piece.outlines {
            let placed: Vec<Point> = corners
                .iter()
                .map(|[x, y]| [to_x + (x * cos - y * sin) * unit_x, to_y + (x * sin + y * cos) * unit_y])
                .collect();
            of_kind.straight(&placed, true);
        }
    }
    colors
        .iter()
        .zip(&lines)
        .map(|((fill, much), lines)| {
            path(
                lines,
                &says!["fill": *fill, "fill-opacity": *much, "fill-rule": "evenodd"],
            )
        })
        .collect()
}

/// Whether a place is so far out that no piece there is seen.
fn is_out(place: f64, side: f64, unit: f64) -> bool {
    place < -2.0 * unit || place > side + 2.0 * unit
}

/// A piece of a wall.
struct Piece {
    /// Which of the colors it has.
    kind: usize,
    x: f64,
    y: f64,
    /// Its outlines, from its middle. One in another is a hole.
    outlines: Vec<Vec<Point>>,
}

/// A shape that meets others at a corner of a net: which way it is from there, and how many sides it has.
struct Met {
    way: f64,
    sides: f64,
}

/// A corner of a net, and the shapes that meet there: which way each is from it, and how many sides it has.
struct Corner {
    x: f64,
    y: f64,
    around: Vec<Met>,
}

/// The corners of a net by their names, in the order in which they came.
#[derive(Default)]
struct Corners {
    all: Vec<Corner>,
    places: HashMap<String, usize>,
}

/// All pieces of a net that is there so many times, and once more on each side.
#[expect(clippy::float_cmp, reason = "both are whole numbers: how many sides a shape has")]
fn pieces_of(net: &Net, across: f64, down: f64, how: &How) -> Vec<Piece> {
    let (points, gap) = (how.value("points"), how.value("gap"));
    let angle = ((46.0 + points * 0.32) / 180.0) * HALF;
    let joint = 0.012 + gap * 0.0011;
    let largest = net
        .all
        .iter()
        .fold(f64::NEG_INFINITY, |most, shape| most.max(shape.sides));
    let mut pieces = Vec::new();
    let mut corners = Corners::default();
    let mut row = -1.0;
    while row <= down {
        let mut column = -1.0;
        while column <= across {
            for one in &net.all {
                let shape = Shape {
                    x: one.x + column * net.wide,
                    y: one.y + row * net.high,
                    ..*one
                };
                pieces.extend(stars_of(&shape, angle, joint, shape.sides == largest));
                meet(&mut corners, &shape);
            }
            column += 1.0;
        }
        row += 1.0;
    }
    for Corner { x, y, around } in &corners.all {
        // At the edge of the wall there are corners that not all of their shapes are at.
        let all = around
            .iter()
            .fold(0.0, |sum, met| sum + HALF - (2.0 * HALF) / met.sides);
        if all > 2.0 * HALF - 0.01 {
            pieces.push(Piece {
                kind: 2,
                x: *x,
                y: *y,
                outlines: vec![between_of(around, angle, joint)],
            });
        }
    }
    pieces
}

/// Adds a shape to each of the `corners` that it has, and those that aren't there yet.
fn meet(corners: &mut Corners, shape: &Shape) {
    let Shape { sides, turn, x, y } = *shape;
    let mut nth = 0.0;
    while nth < sides {
        let way = turn + ((2.0 * nth + 1.0) * HALF) / sides;
        let (at_x, at_y) = (
            x + math::cos(way) * corner_of(sides),
            y + math::sin(way) * corner_of(sides),
        );
        let name = format!(
            "{} {}",
            js::text(js::round(at_x * 100.0)),
            js::text(js::round(at_y * 100.0))
        );
        let place = *corners.places.entry(name).or_insert_with(|| {
            corners.all.push(Corner {
                x: at_x,
                y: at_y,
                around: Vec::new(),
            });
            corners.all.len() - 1
        });
        if let Some(corner) = corners.all.get_mut(place) {
            corner.around.push(Met {
                way: in_round(way + HALF, 2.0 * HALF),
                sides,
            });
        }
        nth += 1.0;
    }
}

/// How far the hollows of a star are from the corner of the net that each points to.
fn hollow_of(sides: f64, angle: f64) -> f64 {
    (0.5 * math::sin(angle)) / math::cos(angle - HALF / sides)
}

/// The star in a shape of the net. One of the largest has a smaller star in it.
#[expect(clippy::float_cmp, reason = "both are whole numbers: how many sides a shape has")]
fn stars_of(shape: &Shape, angle: f64, joint: f64, is_largest: bool) -> Vec<Piece> {
    let Shape { sides, turn, x, y } = *shape;
    let far = beside_of(sides) - joint / math::cos(angle);
    let near = corner_of(sides) - hollow_of(sides, angle) - joint / math::cos(angle - HALF / sides);
    if far < 0.08 {
        return Vec::new();
    }
    let star = star_of(sides, far, 0.02_f64.max(near), turn);
    if !is_largest {
        let kind = if sides == 4.0 { 1 } else { 3 };
        return vec![Piece {
            kind,
            x,
            y,
            outlines: vec![star],
        }];
    }
    let inner = turn + HALF / sides;
    let hole = star_of(sides, near * 0.86, near * 0.62, inner);
    let heart = star_of(sides, near * 0.86 - joint * 3.0, near * 0.62 - joint * 3.0, inner);
    vec![
        Piece {
            kind: 0,
            x,
            y,
            outlines: vec![star, hole],
        },
        Piece {
            kind: 1,
            x,
            y,
            outlines: vec![heart],
        },
    ]
}

/// A star with its points so `far` and its hollows so `near`.
fn star_of(sides: f64, far: f64, near: f64, turn: f64) -> Vec<Point> {
    let mut all = Vec::new();
    let (mut at, mut is_point) = (0.0, true);
    while at < sides * 2.0 {
        let (way, long) = (turn + (at * HALF) / sides, if is_point { far } else { near });
        all.push([math::cos(way) * long, math::sin(way) * long]);
        at += 1.0;
        is_point = !is_point;
    }
    all
}

/// What is left at a corner of the net between the stars `around` it.
fn between_of(around: &[Met], angle: f64, joint: f64) -> Vec<Point> {
    let mut sorted: Vec<&Met> = around.iter().collect();
    sorted.sort_by(|one, other| one.way.total_cmp(&other.way));
    sorted
        .into_iter()
        .flat_map(|&Met { way, sides }| {
            let hollow = hollow_of(sides, angle) - joint / math::cos(angle - HALF / sides);
            let (side, beside) = (way + HALF / 2.0 - HALF / sides, 0.5 - joint / math::sin(angle));
            [
                [math::cos(way) * hollow, math::sin(way) * hollow],
                [math::cos(side) * beside, math::sin(side) * beside],
            ]
        })
        .collect()
}
