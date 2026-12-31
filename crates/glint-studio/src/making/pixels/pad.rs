//! A pad of cells that a small sign is drawn on, and what can be done with all of it at once. Nothing here changes
//! the pad that it is given: each gives a new one.

use glint_model::num::{nearest_f64, saturating_usize};

/// What a cell is painted in: a color as "#rrggbb", or one of the window's by what it is for, as "@accent".
pub type Ink = String;

/// How many cells there can be to a side of a pad.
pub const SIZES: [usize; 5] = [8, 12, 16, 24, 32];

/// A square of cells, row by row from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pad {
    /// How many cells there are to a side, which is one of [`SIZES`].
    pub size: usize,
    /// What each is painted in. One with nothing on it is `None`.
    pub cells: Vec<Option<Ink>>,
}

/// The pad on which each cell has what `ink` says for its place, counted from the upper left corner.
pub fn pad_of(size: usize, mut ink: impl FnMut(f64, f64) -> Option<Ink>) -> Pad {
    let cells = (0..size.saturating_mul(size)).map(|at| ink(nearest_f64(at % size), nearest_f64(at / size)));
    Pad {
        size,
        cells: cells.collect(),
    }
}

/// What is on `pad` at this place. There is nothing beyond its edges.
#[must_use]
pub fn ink_at(pad: &Pad, x: f64, y: f64) -> Option<&Ink> {
    let size = nearest_f64(pad.size);
    if x < 0.0 || y < 0.0 || x >= size || y >= size {
        return None;
    }
    // A place that is no cell, as one between two of them, has nothing on it.
    let at = y * size + x;
    if at.fract() != 0.0 {
        return None;
    }
    pad.cells.get(saturating_usize(at))?.as_ref()
}

/// Whether something is drawn in `ink`. Nothing is where there is none, and where it is one without a name.
pub(super) fn is_drawn(ink: Option<&Ink>) -> bool {
    ink.is_some_and(|ink| !ink.is_empty())
}

/// The smaller of two, and no number where one of them is none.
pub(super) fn smaller(one: f64, other: f64) -> f64 {
    if one.is_nan() || other.is_nan() {
        f64::NAN
    } else {
        one.min(other)
    }
}

/// The larger of two, and no number where one of them is none.
pub(super) fn larger(one: f64, other: f64) -> f64 {
    if one.is_nan() || other.is_nan() {
        f64::NAN
    } else {
        one.max(other)
    }
}

/// The cells that have a side in common with the one at this place.
#[must_use]
pub fn besides(x: f64, y: f64) -> [[f64; 2]; 4] {
    [[x, y - 1.0], [x + 1.0, y], [x, y + 1.0], [x - 1.0, y]]
}

/// Whether the same is drawn on both.
#[must_use]
pub fn is_alike(one: &Pad, other: &Pad) -> bool {
    let is_same = |(at, ink): (usize, &Option<Ink>)| ink.as_ref() == other.cells.get(at).and_then(Option::as_ref);
    one.size == other.size && one.cells.iter().enumerate().all(is_same)
}

/// A pad with nothing on it.
#[must_use]
pub fn empty_pad(size: usize) -> Pad {
    pad_of(size, |_, _| None)
}

/// All of it so many cells further. What goes over an edge comes back in at the other one, so nothing is lost.
#[must_use]
pub fn moved(pad: &Pad, right: f64, down: f64) -> Pad {
    let size = nearest_f64(pad.size);
    let from = |to: f64, by: f64| (((to - by) % size) + size) % size;
    pad_of(pad.size, |x, y| ink_at(pad, from(x, right), from(y, down)).cloned())
}

/// All of it turned to the right by a quarter.
#[must_use]
pub fn turned(pad: &Pad) -> Pad {
    let last = nearest_f64(pad.size) - 1.0;
    pad_of(pad.size, |x, y| ink_at(pad, y, last - x).cloned())
}

/// All of it the other way round, so that what was on the left is on the right.
#[must_use]
pub fn flipped(pad: &Pad) -> Pad {
    let last = nearest_f64(pad.size) - 1.0;
    pad_of(pad.size, |x, y| ink_at(pad, last - x, y).cloned())
}

/// `pad` with an outline in `ink` round what is drawn, on the cells beside it that are free.
#[must_use]
pub fn outlined(pad: &Pad, ink: &str) -> Pad {
    let touches = |x: f64, y: f64| besides(x, y).iter().any(|[x, y]| is_drawn(ink_at(pad, *x, *y)));
    pad_of(pad.size, |x, y| {
        let there = ink_at(pad, x, y).cloned();
        there.or_else(|| touches(x, y).then(|| ink.to_owned()))
    })
}

/// The inks on `pad`, each once: first the one for which `worth` gives the most, added up over all of its cells.
fn ranked(pad: &Pad, worth: impl Fn(f64, f64) -> usize) -> Vec<Ink> {
    let size = nearest_f64(pad.size);
    let mut sums: Vec<(&Ink, usize)> = Vec::new();
    for at in 0..pad.cells.len() {
        let at = nearest_f64(at);
        let (x, y) = (at % size, (at / size).floor());
        let Some(ink) = ink_at(pad, x, y).filter(|ink| !ink.is_empty()) else {
            continue;
        };
        match sums.iter_mut().find(|(known, _)| *known == ink) {
            Some((_, sum)) => *sum += worth(x, y),
            None => sums.push((ink, worth(x, y))),
        }
    }
    sums.sort_by(|(_, one), (_, other)| other.cmp(one));
    sums.into_iter().map(|(ink, _)| ink.clone()).collect()
}

/// The inks on `pad`, each once, those with the most cells first.
#[must_use]
pub fn inks_of(pad: &Pad) -> Vec<Ink> {
    ranked(pad, |_, _| 1)
}

/// The ink that most of the edge of the drawing is in, as an outline is. An empty pad has none.
#[must_use]
pub fn outline_of(pad: &Pad) -> Option<Ink> {
    let free = |x: f64, y: f64| {
        let beside = besides(x, y);
        beside.iter().filter(|[x, y]| !is_drawn(ink_at(pad, *x, *y))).count()
    };
    ranked(pad, free).into_iter().next()
}

/// The old cells that lie under a new one, across or down, and how much of it each of them covers.
fn covered(at: usize, from: usize, to: usize) -> Vec<(usize, usize)> {
    let (start, end) = (at * from, (at + 1) * from);
    let cells = (start / to)..end.div_ceil(to);
    cells
        .map(|cell| (cell, end.min((cell + 1) * to) - start.max(cell * to)))
        .collect()
}

/// The same drawing on a pad with `size` cells to a side. Two, three or four times as many change nothing in it.
#[must_use]
pub fn resized(pad: &Pad, size: usize) -> Pad {
    // Where two inks have as much of a cell, the outline wins, then what there is less of, such as the eyes.
    let mut inks = vec![outline_of(pad)];
    inks.extend(inks_of(pad).into_iter().rev().map(Some));
    inks.push(None);
    let across: Vec<_> = (0..size).map(|at| covered(at, pad.size, size)).collect();
    let none = Vec::new();
    pad_of(size, |x, y| {
        let mut parts: Vec<(Option<&Ink>, usize)> = Vec::new();
        for (old_x, wide) in across.get(saturating_usize(x)).unwrap_or(&none) {
            for (old_y, high) in across.get(saturating_usize(y)).unwrap_or(&none) {
                let ink = ink_at(pad, nearest_f64(*old_x), nearest_f64(*old_y));
                match parts.iter_mut().find(|(known, _)| *known == ink) {
                    Some((_, part)) => *part += wide * high,
                    None => parts.push((ink, wide * high)),
                }
            }
        }
        let most = parts.iter().map(|(_, part)| *part).max()?;
        let part_of = |ink: Option<&Ink>| parts.iter().find(|(known, _)| *known == ink).map(|(_, part)| *part);
        let first = inks.iter().find(|ink| part_of(ink.as_ref()) == Some(most));
        first.cloned().flatten()
    })
}
