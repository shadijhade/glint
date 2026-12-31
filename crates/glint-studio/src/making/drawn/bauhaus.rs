//! Squares with circles, halves and quarters of circles, triangles and stripes, as they were taught at the Bauhaus.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, slider, tiled};
use super::noise::along;
use super::svg::{Pen, Point, drawing, path, pen};
use crate::making::chance::dice_of;
use crate::making::js;
use crate::{english, says};
use glint_model::num::{nearest_f64, saturating_usize};

/// Draws Bauhaus shapes.
pub static BAUHAUS: Maker = Maker {
    id: "bauhaus",
    label: english!("Bauhaus shapes"),
    detail: english!("Circles, triangles and stripes in squares"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("size", english!("Size of the squares"), 0.0, 100.0, 45.0),
        slider("many", english!("How many shapes"), 10.0, 100.0, 75.0),
        slider("round", english!("Round shapes"), 0.0, 100.0, 65.0),
        slider("colors", english!("Colors"), 1.0, 5.0, 4.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    let asked = how.value("size");
    if how.what == Use::Pattern {
        let size = 4.0 * js::round(9.0 + asked * 0.13);
        let count = 3.0_f64.max(js::round(440.0 / size));
        let all = squares(how, size, count, count, &|_, _| 1.0);
        return tiled(count * size, count * size, 0.3, "", &[all]);
    }
    if how.what == Use::Head {
        let size = HEAD.high
            / if asked < 30.0 {
                3.0
            } else if asked < 80.0 {
                2.0
            } else {
                1.0
            };
        let there = |x: f64, _: f64| along(x, 900.0, 1800.0);
        return behind_name("", &[squares(how, size, HEAD.wide / size, HEAD.high / size, &there)]);
    }
    let size = SCENE.wide / js::round(22.0 - asked * 0.14);
    let there = |x: f64, y: f64| along(x * 0.5 + y * 0.85, 500.0, 1300.0);
    drawing(
        SCENE.wide,
        SCENE.high,
        &[squares(how, size, SCENE.wide / size, SCENE.high / size, &there)],
    )
}

/// The colors of the shapes: what fills them, and how much of it.
const COLORS: [(&str, f64); 5] = [
    ("@accent", 0.9),
    ("@second", 0.9),
    ("@text", 0.75),
    ("@folder", 0.9),
    ("@accent", 0.45),
];

/// Squares of one `size`, so many side by side. `there` is how many of them there are at a place, from 0 to 1.
#[expect(
    clippy::float_cmp,
    reason = "all are whole numbers: the row and the column of the last square"
)]
fn squares(how: &How, size: f64, across: f64, down: f64, there: &dyn Fn(f64, f64) -> f64) -> String {
    let (many, round, colors) = (how.value("many"), how.value("round"), how.value("colors"));
    let mut throws = dice_of(&format!("{} squares", js::text(how.seed)));
    let (mut pale, mut all) = (pen(), COLORS.map(|_| pen()));
    let (columns, rows) = (across.ceil(), down.ceil());
    // The squares begin at the foot, where all of them are seen whole.
    let top = (down - rows) * size;
    let mut row = 0.0;
    while row < rows {
        let mut column = 0.0;
        while column < columns {
            let (x, y) = (column * size, top + row * size);
            let (chance, kind, color, ground) = (throws.next(), throws.next() * 100.0, throws.next(), throws.next());
            let (which, turn) = (throws.next(), throws.whole(0.0, 3.0));
            // The last square is always there, or there could be nothing at all.
            let is_last = row == rows - 1.0 && column == columns - 1.0;
            column += 1.0;
            if chance * 100.0 > many * there(x + size / 2.0, y + size / 2.0) && !is_last {
                continue;
            }
            let shapes = if kind < round { ROUND } else { STRAIGHT };
            let Some(lines) = all.get_mut(saturating_usize((color * colors).floor())) else {
                continue;
            };
            let place = Place { x, y, size, turn };
            // A shape alone, on a pale square, or cut out of a square.
            if ground < 0.3 {
                square(&mut pale, &place);
            } else if ground > 0.72 {
                square(lines, &place);
            }
            if let Some(shape) = shapes.get(saturating_usize((which * nearest_f64(shapes.len())).floor())) {
                shape(lines, &place);
            }
        }
        row += 1.0;
    }
    let shapes: String = COLORS
        .iter()
        .zip(&all)
        .map(|((fill, much), lines)| {
            path(
                lines,
                &says!["fill": *fill, "fill-opacity": *much, "fill-rule": "evenodd"],
            )
        })
        .collect();
    format!(
        "{}{shapes}",
        path(&pale, &says!["fill": "@accent", "fill-opacity": 0.16])
    )
}

/// Finds the places in a square: from 0 to 1 to the right and down, as if it weren't turned.
struct Place {
    x: f64,
    y: f64,
    size: f64,
    /// How many quarters of a turn it is turned.
    turn: f64,
}

impl Place {
    fn at(&self, right: f64, down: f64) -> Point {
        let (mut to_x, mut to_y) = (right, down);
        let mut nth = 0.0;
        while nth < self.turn {
            (to_x, to_y) = (1.0 - to_y, to_x);
            nth += 1.0;
        }
        [self.x + to_x * self.size, self.y + to_y * self.size]
    }
}

/// Draws one shape in a square.
type Shape = fn(&mut Pen, &Place);

fn square(lines: &mut Pen, place: &Place) {
    lines.straight(
        &[
            place.at(0.0, 0.0),
            place.at(1.0, 0.0),
            place.at(1.0, 1.0),
            place.at(0.0, 1.0),
        ],
        true,
    );
}

/// A quarter of a circle round the first corner, so `far` out. One in another is a hole.
fn quarter(lines: &mut Pen, place: &Place, far: f64) {
    let (corner, from, to) = (place.at(0.0, 0.0), place.at(far, 0.0), place.at(0.0, far));
    lines
        .move_to(corner[0], corner[1])
        .line(from[0], from[1])
        .arc(far * place.size, to[0], to[1], true, false)
        .close();
}

const ROUND: &[Shape] = &[
    |lines, place| quarter(lines, place, 1.0),
    |lines, place| {
        for far in [1.0, 0.75, 0.5, 0.25] {
            quarter(lines, place, far);
        }
    },
    |lines, place| {
        let [x, y] = place.at(0.5, 0.5);
        lines.circle(x, y, place.size / 2.0);
    },
    |lines, place| {
        let [x, y] = place.at(0.5, 0.5);
        lines.circle(x, y, place.size / 2.0).circle(x, y, place.size / 4.0);
    },
    // Two halves of a circle, one over the other.
    |lines, place| {
        for down in [0.0, 0.5] {
            let (from, to) = (place.at(0.0, down), place.at(1.0, down));
            lines
                .move_to(from[0], from[1])
                .arc(place.size / 2.0, to[0], to[1], false, false)
                .close();
        }
    },
    // A leaf.
    |lines, place| {
        let (from, to) = (place.at(0.0, 0.0), place.at(1.0, 1.0));
        lines
            .move_to(from[0], from[1])
            .arc(place.size, to[0], to[1], true, false)
            .arc(place.size, from[0], from[1], true, false)
            .close();
    },
    |lines, place| {
        for right in [0.25, 0.75] {
            for down in [0.25, 0.75] {
                let [x, y] = place.at(right, down);
                lines.circle(x, y, place.size * 0.15);
            }
        }
    },
];

const STRAIGHT: &[Shape] = &[
    |lines, place| {
        lines.straight(&[place.at(0.0, 0.0), place.at(1.0, 0.0), place.at(0.0, 1.0)], true);
    },
    |lines, place| {
        lines.straight(&[place.at(0.0, 1.0), place.at(0.5, 0.0), place.at(1.0, 1.0)], true);
    },
    // Two triangles that meet in the middle.
    |lines, place| {
        lines
            .straight(&[place.at(0.0, 0.0), place.at(1.0, 0.0), place.at(0.5, 0.5)], true)
            .straight(&[place.at(0.0, 1.0), place.at(0.5, 0.5), place.at(1.0, 1.0)], true);
    },
    |lines, place| {
        for from in [0.0, 0.25, 0.5, 0.75] {
            lines.straight(
                &[
                    place.at(from, 0.0),
                    place.at(from + 0.125, 0.0),
                    place.at(from + 0.125, 1.0),
                    place.at(from, 1.0),
                ],
                true,
            );
        }
    },
    |lines, place| {
        lines.straight(
            &[
                place.at(0.25, 0.25),
                place.at(0.75, 0.25),
                place.at(0.75, 0.75),
                place.at(0.25, 0.75),
            ],
            true,
        );
    },
];
