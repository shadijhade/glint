//! A pad as a drawing that a theme can have: as SVG, with one shape for each ink.

use super::pad::{Pad, ink_at, inks_of, is_drawn, outline_of};
use glint_model::num::nearest_f64;
use std::fmt::Write as _;

/// The sides of cells that shapes end at, in the order in which they were found. A side is known by the corner that
/// it begins at and by the way that it goes.
struct Sides {
    found: Vec<i64>,
    there: Vec<bool>,
}

impl Sides {
    fn place(&mut self, side: i64) -> Option<&mut bool> {
        self.there.get_mut(usize::try_from(side).ok()?)
    }

    fn add(&mut self, side: i64) {
        if let Some(there) = self.place(side)
            && !*there
        {
            *there = true;
            self.found.push(side);
        }
    }

    fn has(&self, side: i64) -> bool {
        let there = usize::try_from(side).ok().and_then(|side| self.there.get(side));
        there.is_some_and(|there| *there)
    }

    /// Takes a side away, and says whether it was there.
    fn delete(&mut self, side: i64) -> bool {
        self.place(side).is_some_and(std::mem::take)
    }
}

/// The way round the shapes that some cells make together, as the text of a path. Each shape is to the right of it.
fn way_round(size: usize, is_in: impl Fn(f64, f64) -> bool) -> String {
    // Corners are counted row by row. A side goes from one corner to the next: to the right, down, to the left or up.
    let row = i64::try_from(size).unwrap_or(i64::MAX).saturating_add(1);
    let step = |way: i64| match way {
        0 => 1,
        1 => row,
        2 => -1,
        _ => -row,
    };
    let letter = |way: i64| match way {
        0 => "h",
        1 => "v",
        2 => "h-",
        _ => "v-",
    };
    let side_at = |corner: i64, way: i64| corner * 4 + (way % 4);
    let mut sides = Sides {
        found: Vec::new(),
        there: vec![false; (size + 1).saturating_mul(size + 1).saturating_mul(4)],
    };
    for y in 0..row - 1 {
        for x in 0..row - 1 {
            let corner = y * row + x;
            let (x, y) = (nearest_f64(x), nearest_f64(y));
            if !is_in(x, y) {
                continue;
            }
            if !is_in(x, y - 1.0) {
                sides.add(side_at(corner, 0));
            }
            if !is_in(x + 1.0, y) {
                sides.add(side_at(corner + 1, 1));
            }
            if !is_in(x, y + 1.0) {
                sides.add(side_at(corner + 1 + row, 2));
            }
            if !is_in(x - 1.0, y) {
                sides.add(side_at(corner + row, 3));
            }
        }
    }
    let mut text = String::new();
    for at in 0..sides.found.len() {
        let Some(start) = sides.found.get(at).copied().filter(|start| sides.has(*start)) else {
            continue;
        };
        let (mut corner, mut way) = (start >> 2, start % 4);
        // One that goes on straight from another isn't where a shape begins.
        if sides.has(side_at(corner - step(way), way)) {
            continue;
        }
        let mut lines: Vec<String> = Vec::new();
        let _ = write!(text, "M{} {}", corner % row, corner / row);
        loop {
            let mut length = 0;
            while sides.delete(side_at(corner, way)) {
                corner += step(way);
                length += 1;
            }
            lines.push(format!("{}{length}", letter(way)));
            let right = side_at(corner, way + 1);
            way = (if sides.has(right) || right == start {
                way + 1
            } else {
                way + 3
            }) % 4;
            if side_at(corner, way) == start {
                break;
            }
        }
        // The last line leads back to where the shape began, which "z" says as well.
        lines.pop();
        text.push_str(&lines.concat());
        text.push('z');
    }
    text
}

/// What stands for an empty pad, as Glint takes no drawing with nothing in it: a cell that nobody can see.
const NOTHING: &str = "<path fill='@sheet' fill-opacity='.01' d='M0 0h1v1z'/>";

/// `pad` as Glint reads a drawing. The outline lies under all of the others, so that nothing shines through between
/// them.
#[must_use]
pub fn svg_of(pad: &Pad) -> String {
    let under = outline_of(pad);
    let mut inks = inks_of(pad);
    inks.sort_by_key(|ink| Some(ink) != under.as_ref());
    let mut paths = String::new();
    for ink in &inks {
        let is_under = Some(ink) == under.as_ref();
        let is_in = |x: f64, y: f64| {
            let there = ink_at(pad, x, y);
            if is_under { is_drawn(there) } else { there == Some(ink) }
        };
        let _ = write!(paths, "<path fill='{ink}' d='{}'/>", way_round(pad.size, is_in));
    }
    let paths = if paths.is_empty() { NOTHING } else { &paths };
    let size = pad.size;
    format!("<svg viewBox='0 0 {size} {size}' shape-rendering='crispEdges'>{paths}</svg>")
}
