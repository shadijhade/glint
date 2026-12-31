//! Sashiko, as it is sewn in Japan: rows of even stitches in both directions. All that is chosen is whether a row
//! begins with a stitch or with a gap, and that is enough for shapes.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, behind_window, slider, tiled};
use super::svg::{both, path, pen, short};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::{english, says};
use glint_model::num::{nearest_f64, saturating_usize};

/// Draws sashiko stitches.
pub static STITCHES: Maker = Maker {
    id: "stitches",
    label: english!("Sashiko stitches"),
    detail: english!("Rows of stitches that form shapes"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("size", english!("Length of the stitches"), 0.0, 100.0, 40.0),
        slider("order", english!("Regularity"), 0.0, 100.0, 50.0),
        slider("tint", english!("Color in the shapes"), 0.0, 100.0, 50.0),
        slider("thread", english!("Thickness of the thread"), 0.0, 100.0, 40.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    let size = how.value("size");
    if how.what == Use::Pattern {
        let long = 14.0 + js::round(size * 0.18);
        return tiled(ROWS * long, ROWS * long, 0.5, "", &[cloth(how, long, ROWS, ROWS, true)]);
    }
    if how.what == Use::Head {
        let long = HEAD.high / js::round(8.0 - size * 0.04);
        return behind_name("", &[cloth(how, long, HEAD.wide / long, HEAD.high / long, false)]);
    }
    let long = SCENE.wide / js::round(64.0 - size * 0.4);
    behind_window("", &[cloth(how, long, SCENE.wide / long, SCENE.high / long, false)])
}

/// How many rows a tile has in each direction. It can be divided by each length that a motif has.
const ROWS: f64 = 24.0;

/// The color of the shapes of one size.
struct Shape {
    most: f64,
    fill: &'static str,
    much: f64,
}

/// The colors of the shapes. Each is for those that have no more than `most` squares.
const SHAPES: [Shape; 3] = [
    Shape {
        most: 5.0,
        fill: "@second",
        much: 0.95,
    },
    Shape {
        most: 24.0,
        fill: "@accent",
        much: 0.62,
    },
    Shape {
        most: f64::INFINITY,
        fill: "@accent",
        much: 0.26,
    },
];

/// So many squares, each `long` at a side, with the stitches between them.
fn cloth(how: &How, long: f64, across: f64, down: f64, is_tile: bool) -> String {
    let (order, tint) = (how.value("order"), how.value("tint"));
    let mut throws = dice_of(&format!("{} rows", js::text(how.seed)));
    // Whether the thread at the left of a column, or that over a row, begins with a gap.
    let upright = beginnings_of(&mut throws, across.ceil(), order, is_tile);
    let level = beginnings_of(&mut throws, down.ceil(), order, is_tile);
    let colors = if tint > 0.0 {
        filled(&shapes_of(&upright, &level, is_tile), upright.len(), long, tint)
    } else {
        String::new()
    };
    let thick = long * (0.07 + how.value("thread") * 0.0019);
    format!("{colors}{}", threads(&upright, &level, long, thick, is_tile))
}

/// The colors in the shapes, in one broad line for all squares of a shape that are side by side.
fn filled(shapes: &[Option<usize>], columns: usize, long: f64, tint: f64) -> String {
    let mut fills = SHAPES.each_ref().map(|_| pen());
    let mut from = 0;
    while from < shapes.len() {
        let kind = shapes[from];
        let column = nearest_f64(from % columns);
        let y = (nearest_f64(from / columns) + 0.5) * long;
        let mut to = from + 1;
        while to % columns != 0 && shapes.get(to) == Some(&kind) {
            to += 1;
        }
        if let Some(lines) = kind.and_then(|kind| fills.get_mut(kind)) {
            lines
                .move_to(column * long, y)
                .line((column + nearest_f64(to) - nearest_f64(from)) * long, y);
        }
        from = to;
    }
    SHAPES
        .iter()
        .zip(&fills)
        .map(|(shape, lines)| {
            let says = says![
                "stroke": shape.fill,
                "stroke-opacity": shape.much * (tint / 100.0),
                "stroke-width": long,
            ];
            path(lines, &says)
        })
        .collect()
}

/// The threads in both directions, each `thick`, as lines of dashes that begin with a stitch or with a gap.
fn threads(upright: &[bool], level: &[bool], long: f64, thick: f64, is_tile: bool) -> String {
    let (wide, high) = (nearest_f64(upright.len()) * long, nearest_f64(level.len()) * long);
    let (mut early, mut late) = (pen(), pen());
    // The threads at the first edges are cut in two there, so their other halves are at the last ones.
    let mut nth = 0.0;
    for is_late in upright.iter().chain(upright.first()) {
        let lines = if *is_late { &mut late } else { &mut early };
        lines.move_to(nth * long, 0.0).line(nth * long, high);
        nth += 1.0;
    }
    let mut nth = 0.0;
    for is_late in level.iter().chain(level.first()) {
        let lines = if *is_late { &mut late } else { &mut early };
        lines.move_to(0.0, nth * long).line(wide, nth * long);
        nth += 1.0;
    }
    let stitch = long * 0.8 - thick;
    let look = says![
        "fill": "none",
        "stroke": if is_tile { "@text" } else { "@accent" },
        "stroke-opacity": is_tile.then_some(0.65),
        "stroke-width": thick,
        "stroke-linecap": "round",
        "stroke-dasharray": format!("{} {}", short(stitch, 2), short(2.0 * long - stitch, 2)),
    ];
    let start = 2.0 * long - (long - stitch) / 2.0;
    format!(
        "{}{}",
        path(&early, &both(&look, &says!["stroke-dashoffset": start])),
        path(&late, &both(&look, &says!["stroke-dashoffset": start - long]))
    )
}

/// Which rows begin with a gap: as a motif has it that comes again and again, and for the rest of them by chance.
fn beginnings_of(throws: &mut Dice, count: f64, order: f64, is_tile: bool) -> Vec<bool> {
    let half: Vec<bool> = (0..throws.one(&[3, 4, 6])).map(|_| throws.does(0.5)).collect();
    let motif: Vec<bool> = half.iter().chain(half.iter().rev()).copied().collect();
    let mut all: Vec<bool> = (0..saturating_usize(count))
        .map(|at| {
            let (chance, other) = (throws.next() * 100.0, throws.does(0.5));
            if chance < order { motif[at % motif.len()] } else { other }
        })
        .collect();
    // Shapes go on over the edge of a tile only if so many rows begin with a gap that the number is even.
    if is_tile
        && all.iter().filter(|is_late| **is_late).count() % 2 == 1
        && let Some(last) = all.last_mut()
    {
        *last = !*last;
    }
    all
}

/// The squares beside one, as steps to the right and down.
const BESIDE: [[isize; 2]; 4] = [[1, 0], [-1, 0], [0, 1], [0, -1]];

/// For each square which of `SHAPES` it is in, or none where it is between them.
fn shapes_of(upright: &[bool], level: &[bool], is_tile: bool) -> Vec<Option<usize>> {
    let (columns, rows) = (upright.len(), level.len());
    let mut is_in: Vec<bool> = Vec::with_capacity(columns * rows);
    for (row, over) in level.iter().enumerate() {
        for (column, left) in upright.iter().enumerate() {
            // Over a stitch one goes out of a shape or into one.
            let at = row * columns + column;
            is_in.push(if column > 0 {
                is_in[at - 1] != ((row % 2 == 1) == *left)
            } else {
                row > 0 && is_in[at - columns] == *over
            });
        }
    }
    let mut kinds: Vec<Option<usize>> = vec![None; is_in.len()];
    let mut is_seen: Vec<bool> = is_in.iter().map(|is_in| !is_in).collect();
    for first in 0..is_in.len() {
        if is_seen[first] {
            continue;
        }
        let mut shape = vec![first];
        is_seen[first] = true;
        let mut nth = 0;
        while let Some(&at) = shape.get(nth) {
            let (column, row) = (at % columns, at / columns);
            for [aside, below] in BESIDE {
                let Some(next) = beside(column, row, [aside, below], columns, rows, is_tile) else {
                    continue;
                };
                if is_seen[next] {
                    continue;
                }
                is_seen[next] = true;
                shape.push(next);
            }
            nth += 1;
        }
        let kind = SHAPES.iter().position(|one| nearest_f64(shape.len()) <= one.most);
        for at in shape {
            kinds[at] = kind;
        }
    }
    kinds
}

/// The square one step beside another. Over the edge of a tile it is the one at the other side, and over any other
/// edge there is none.
fn beside(
    column: usize,
    row: usize,
    [aside, below]: [isize; 2],
    columns: usize,
    rows: usize,
    is_tile: bool,
) -> Option<usize> {
    let over = |at: usize, step: isize, count: usize| {
        let next = at.checked_add_signed(step);
        if is_tile {
            // One step back from the first is the last.
            Some(next.map_or(count - 1, |next| next % count))
        } else {
            next.filter(|next| *next < count)
        }
    };
    Some(over(row, below, rows)? * columns + over(column, aside, columns)?)
}
