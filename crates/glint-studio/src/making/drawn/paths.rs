//! Ways that wind over the whole drawing and never end: in each square there are two pieces of a way, turned by chance.

use super::maker::{HEAD, How, Maker, SCENE, Use, behind_name, behind_window, slider, tiled};
use super::svg::{Pen, path, pen, short, tag};
use crate::making::chance::{Dice, dice_of};
use crate::making::js;
use crate::{english, says};
use glint_model::num::{nearest_f64, saturating_usize};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::fmt::Write as _;

/// Draws winding paths.
pub static PATHS: Maker = Maker {
    id: "paths",
    label: english!("Winding paths"),
    detail: english!("Ways that turn, cross and come back"),
    uses: &[Use::Scene, Use::Pattern, Use::Head],
    sliders: &[
        slider("size", english!("Size of the bends"), 0.0, 100.0, 40.0),
        slider("lines", english!("Lines side by side"), 1.0, 6.0, 3.0),
        slider("cross", english!("Crossings"), 0.0, 100.0, 25.0),
        slider("colored", english!("Colored paths"), 0.0, 100.0, 40.0),
    ],
    drawn: draw,
};

fn draw(how: &How) -> String {
    let asked = how.value("size");
    if how.what == Use::Pattern {
        let size = 4.0 * js::round(10.0 + asked * 0.15);
        let across = 2.0 * js::round(220.0 / size);
        let (defs, drawn) = network(how, size, across, across);
        return tiled(across * size, across * size, 0.55, &defs, &[drawn]);
    }
    if how.what == Use::Head {
        let size = HEAD.high
            / if asked < 25.0 {
                3.0
            } else if asked < 75.0 {
                2.0
            } else {
                1.0
            };
        let (defs, drawn) = network(how, size, js::round(HEAD.wide / size), js::round(HEAD.high / size));
        return behind_name(&defs, &[drawn]);
    }
    let across = js::round(1600.0 / (80.0 + asked * 1.6));
    let size = SCENE.wide / across;
    let (defs, drawn) = network(how, size, across, (SCENE.high / size).ceil());
    behind_window(&defs, &[drawn])
}

/// How many nets are thrown. The one whose longest way is the shortest is taken, for it shows the most colors.
const TRIES: usize = 8;

/// The sides of a square, in the order of a clock.
const TOP: usize = 0;
const RIGHT: usize = 1;
const FOOT: usize = 2;
const LEFT: usize = 3;

/// The two sides of a square that each piece of a way joins. The last two go under those before them.
const PIECES: [[usize; 2]; 8] = [
    [TOP, LEFT],
    [TOP, RIGHT],
    [RIGHT, FOOT],
    [FOOT, LEFT],
    [TOP, FOOT],
    [LEFT, RIGHT],
    [TOP, FOOT],
    [LEFT, RIGHT],
];

/// The two pieces in a square: two bends, or one way over the other.
const BENDS: [[usize; 2]; 2] = [[0, 2], [1, 3]];

const CROSSES: [[usize; 2]; 2] = [[4, 7], [5, 6]];

/// What a way looks like: the color of its lines, and how much of it there is. The first look is for those without
/// a color of their own.
const LOOKS: [(&str, f64); 4] = [
    ("@accent", 0.28),
    ("@accent", 0.85),
    ("@second", 0.9),
    ("@folder", 0.85),
];

/// The number of a side of a square. Two squares have a side in common, and so its number.
fn side_of(square: usize, side: usize, across: usize, down: usize) -> usize {
    let (column, row) = (square % across, square / across);
    let (to_column, to_row) = (column + usize::from(side == RIGHT), row + usize::from(side == FOOT));
    let at = (to_row % down) * across + (to_column % across);
    at * 2 + usize::from(side != TOP && side != FOOT)
}

/// The two pieces of each square, and for each piece the number of the way that it is a part of.
struct Net {
    squares: Vec<[usize; 2]>,
    ways: Vec<[usize; 2]>,
}

/// A net thrown by chance: `cross` is how many of a hundred squares have a crossing.
fn net_of(throws: &mut Dice, across: usize, down: usize, cross: f64) -> Net {
    let squares: Vec<[usize; 2]> = (0..across * down)
        .map(|_| {
            let (chance, turn) = (throws.next() * 100.0, throws.place(2).min(1));
            if chance < cross { CROSSES[turn] } else { BENDS[turn] }
        })
        .collect();
    let sides: Vec<[[usize; 2]; 2]> = squares
        .iter()
        .enumerate()
        .map(|(square, pieces)| pieces.map(|piece| PIECES[piece].map(|side| side_of(square, side, across, down))))
        .collect();
    let ways = joined(across * down * 2, sides.as_flattened());
    let ways = sides
        .iter()
        .map(|pieces| pieces.map(|[first, _]| ways[first]))
        .collect();
    Net { squares, ways }
}

fn longest_of(net: &Net) -> usize {
    lengths_of(net.ways.as_flattened())
        .into_iter()
        .map(|(_, long)| long)
        .max()
        .unwrap_or(0)
}

/// What is to be defined for a net of ways, and what is drawn with it.
fn network(how: &How, size: f64, across: f64, down: f64) -> (String, String) {
    let seed = js::text(how.seed);
    let (columns, rows) = (saturating_usize(across), saturating_usize(down));
    let net_at = |nth: usize| {
        let mut throws = dice_of(&format!("{seed} squares {nth}"));
        net_of(&mut throws, columns, rows, how.value("cross") * 0.6)
    };
    let mut best = net_at(0);
    for nth in 1..TRIES {
        let one = net_at(nth);
        if longest_of(&one) < longest_of(&best) {
            best = one;
        }
    }
    let looks = looks_of(
        best.ways.as_flattened(),
        how.value("colored") / 100.0,
        &mut dice_of(&format!("{seed} colors")),
    );
    let mut uses = LOOKS.map(|_| String::new());
    for (square, (pieces, ways)) in best.squares.iter().zip(&best.ways).enumerate() {
        let x = short(nearest_f64(square % columns) * size, 1);
        let y = short(nearest_f64(square / columns) * size, 1);
        for (piece, way) in pieces.iter().zip(ways) {
            let look = looks.get(way).copied().unwrap_or(0);
            let _ = write!(uses[look], "<use href='#p{piece}' x='{x}' y='{y}'/>");
        }
    }
    let lines = how.value("lines");
    let thin = (size * 0.4) / (2.0 * lines - 1.0);
    let defs: String = (0..PIECES.len())
        .map(|piece| path(&piece_of(piece, size, lines, thin), &says!["id": format!("p{piece}")]))
        .collect();
    let drawn: String = LOOKS
        .iter()
        .zip(&uses)
        .filter(|(_, uses)| !uses.is_empty())
        .map(|((stroke, much), uses)| tag("g", &says!["stroke": *stroke, "opacity": *much], uses))
        .collect();
    (defs, tag("g", &says!["fill": "none", "stroke-width": thin], &drawn))
}

/// The way that a side is a part of: the last of the sides that each is joined to.
fn end_of(ways: &mut [usize], mut side: usize) -> usize {
    while ways[side] != side {
        ways[side] = ways[ways[side]];
        side = ways[side];
    }
    side
}

/// For each side the number of the way that goes over it, where each of the `pieces` joins two sides.
fn joined(sides: usize, pieces: &[[usize; 2]]) -> Vec<usize> {
    let mut ways: Vec<usize> = (0..sides).collect();
    for [from, to] in pieces {
        let (from, to) = (end_of(&mut ways, *from), end_of(&mut ways, *to));
        ways[from] = to;
    }
    (0..sides).map(|side| end_of(&mut ways, side)).collect()
}

/// How many pieces each way has, in the order in which the ways came.
fn lengths_of(ways: &[usize]) -> Vec<(usize, usize)> {
    let mut long: Vec<(usize, usize)> = Vec::new();
    let mut places: HashMap<usize, usize> = HashMap::new();
    for way in ways {
        let place = *places.entry(*way).or_insert_with(|| {
            long.push((*way, 0));
            long.len() - 1
        });
        long[place].1 += 1;
    }
    long
}

/// Which of `LOOKS` each way has. So `much` of them have a color, as often among the long ones as among the short.
fn looks_of(ways: &[usize], much: f64, throws: &mut Dice) -> HashMap<usize, usize> {
    let mut order = lengths_of(ways);
    order.sort_by_key(|(_, long)| Reverse(*long));
    let colors = throws.mixed(&[1, 2, 3]);
    order
        .iter()
        .enumerate()
        .map(|(nth, (way, _))| {
            let [count, next] = [nth, nth + 1].map(|nth| (0.5 + nearest_f64(nth) * much).floor());
            let look = if next > count {
                colors[saturating_usize(count) % colors.len()]
            } else {
                0
            };
            (*way, look)
        })
        .collect()
}

/// The lines of one piece of a way. Each begins and ends a little beyond the square, or a seam would be seen there.
fn piece_of(piece: usize, size: f64, lines: f64, thin: f64) -> Pen {
    let mut drawn = pen();
    let middle = size / 2.0;
    let (from, to) = (-1.0, size + 1.0);
    let mut nth = 0.0;
    while nth < lines {
        let aside = (2.0 * nth - lines + 1.0) * thin;
        let (near, far) = (middle + aside, middle - aside);
        // What goes under is not there where the other one is, and a little around it.
        let gap = size * 0.27;
        match piece {
            0 => drawn
                .move_to(near, from)
                .line(near, 0.0)
                .arc(near, 0.0, near, true, false)
                .line(from, near),
            1 => drawn
                .move_to(far, from)
                .line(far, 0.0)
                .arc(near, size, near, false, false)
                .line(to, near),
            2 => drawn
                .move_to(to, far)
                .line(size, far)
                .arc(near, far, size, false, false)
                .line(far, to),
            3 => drawn
                .move_to(near, to)
                .line(near, size)
                .arc(near, 0.0, far, false, false)
                .line(from, far),
            4 => drawn.move_to(near, from).line(near, to),
            5 => drawn.move_to(from, near).line(to, near),
            6 => drawn
                .move_to(near, from)
                .line(near, middle - gap)
                .move_to(near, middle + gap)
                .line(near, to),
            7 => drawn
                .move_to(from, near)
                .line(middle - gap, near)
                .move_to(middle + gap, near)
                .line(to, near),
            _ => &mut drawn,
        };
        nth += 1.0;
    }
    drawn
}
