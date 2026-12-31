//! A ground broken into pieces, as glass and stone are: each place belongs to the piece whose middle is the nearest.

use super::noise::in_round;
use super::svg::Point;
use crate::making::chance::Dice;
use crate::making::math;
use glint_model::num::saturating_usize;

/// One piece: where its middle is, and its corners from there.
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    /// How far right its middle is.
    pub x: f64,
    /// How far down its middle is.
    pub y: f64,
    /// Its corners, from its middle.
    pub corners: Vec<Point>,
}

/// How a ground is broken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Break {
    /// How wide the ground is.
    pub wide: f64,
    /// How high the ground is.
    pub high: f64,
    /// How many pieces are side by side.
    pub across: f64,
    /// How many rows of pieces there are, which has to be even.
    pub down: f64,
    /// From 0 for pieces that are all the same to 1 for none like another.
    pub loose: f64,
    /// How much is taken away at each side of a piece, so that there is a gap between it and the next.
    pub gap: f64,
}

/// The columns and rows from a piece to all others that it can have a side in common with.
fn near() -> impl Iterator<Item = (f64, f64)> {
    const STEPS: [f64; 5] = [-2.0, -1.0, 0.0, 1.0, 2.0];
    STEPS
        .into_iter()
        .flat_map(|below| STEPS.into_iter().map(move |aside| (aside, below)))
        .filter(|(aside, below)| *aside != 0.0 || *below != 0.0)
}

/// The pieces of a ground. What is broken goes on beyond each edge at the other side, so it can be a tile.
pub fn cells_of(throws: &mut Dice, ground: &Break) -> Vec<Cell> {
    let Break {
        wide,
        high,
        across,
        down,
        loose,
        gap,
    } = *ground;
    let (step_x, step_y) = (wide / across, high / down);
    let mut middles: Vec<Point> = Vec::new();
    let mut at = 0.0;
    while at < across * down {
        let row = (at / across).floor();
        let aside = throws.between(-0.5, 0.5) * loose;
        let below = throws.between(-0.5, 0.5) * loose;
        middles.push([
            ((at % across) + 0.25 + (row % 2.0) / 2.0 + aside) * step_x,
            (row + 0.5 + below) * step_y,
        ]);
        at += 1.0;
    }
    let middle_at = |at: f64| middles.get(saturating_usize(at)).copied().unwrap_or([f64::NAN; 2]);
    let mut cells = Vec::with_capacity(middles.len());
    let mut at = 0.0;
    for &[x, y] in &middles {
        let (column, row) = (at % across, (at / across).floor());
        let far = 2.0 * step_x.max(step_y);
        let mut corners = vec![[-far, -far], [far, -far], [far, far], [-far, far]];
        for (aside, below) in near() {
            let (other_column, other_row) = (column + aside, row + below);
            let other = middle_at(in_round(other_row, down) * across + in_round(other_column, across));
            let to_x = other[0] + (other_column / across).floor() * wide - x;
            let to_y = other[1] + (other_row / down).floor() * high - y;
            let long = math::hypot2(to_x, to_y);
            corners = cut(&corners, to_x / long, to_y / long, long / 2.0 - gap);
        }
        cells.push(Cell { x, y, corners });
        at += 1.0;
    }
    cells
}

/// What is left of `corners` on this side of a line that is so `far` in the direction `x`, `y`.
#[must_use]
pub fn cut(corners: &[Point], x: f64, y: f64, far: f64) -> Vec<Point> {
    let mut left = Vec::new();
    for (at, corner) in corners.iter().enumerate() {
        let next = corners[(at + 1) % corners.len()];
        let here = corner[0] * x + corner[1] * y - far;
        let there = next[0] * x + next[1] * y - far;
        if here <= 0.0 {
            left.push(*corner);
        }
        if (here < 0.0) != (there < 0.0) {
            let part = here / (here - there);
            left.push([
                corner[0] + (next[0] - corner[0]) * part,
                corner[1] + (next[1] - corner[1]) * part,
            ]);
        }
    }
    left
}
