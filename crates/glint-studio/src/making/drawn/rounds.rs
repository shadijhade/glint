//! The lines along which a landscape is equally high, as a hiker's map has them. What is cut out of paper has them too.

use super::svg::Point;
use glint_model::num::{nearest_f64, saturating_usize};

/// How high the land is at places in rows, each a `step` from the next, beginning a little outside of the drawing.
#[derive(Clone, Debug, PartialEq)]
pub struct Heights {
    /// How many places there are in a row.
    pub across: usize,
    /// How many rows there are.
    pub down: usize,
    /// How far it is from one place to the next.
    pub step: f64,
    /// How high each place is, one row after the other.
    pub high: Vec<f64>,
}

/// How many steps a grid goes beyond the drawing on each side.
const BEYOND: f64 = 3.0;

/// Lower than any land. All outermost places are this low, so that each line comes back to its start.
const DEEP: f64 = -99.0;

/// The heights of `land` for a drawing so `wide` and so `high`.
#[must_use]
pub fn heights_of(land: &dyn Fn(f64, f64) -> f64, wide: f64, high: f64, step: f64) -> Heights {
    let [across, down] = [wide, high].map(|side| saturating_usize((side / step).ceil() + 2.0 * BEYOND + 1.0));
    let mut all = vec![DEEP; across * down];
    for row in 1..down.saturating_sub(1) {
        for column in 1..across.saturating_sub(1) {
            all[row * across + column] = land(
                (nearest_f64(column) - BEYOND) * step,
                (nearest_f64(row) - BEYOND) * step,
            );
        }
    }
    Heights {
        across,
        down,
        step,
        high: all,
    }
}

/// How low and how high it gets, but for the outermost places.
#[must_use]
pub fn range_of(heights: &Heights) -> (f64, f64) {
    let (mut least, mut most) = (f64::INFINITY, f64::NEG_INFINITY);
    for one in &heights.high {
        if *one == DEEP {
            continue;
        }
        least = least.min(*one);
        most = most.max(*one);
    }
    (least, most)
}

/// Where the land is highest among the places that are `there`.
#[must_use]
pub fn highest_of(heights: &Heights, there: impl Fn(f64, f64) -> bool) -> Point {
    let (mut best, mut place) = (f64::NEG_INFINITY, [0.0, 0.0]);
    for (row, places) in heights.high.chunks(heights.across.max(1)).enumerate() {
        for (column, one) in places.iter().enumerate() {
            let x = (nearest_f64(column) - BEYOND) * heights.step;
            let y = (nearest_f64(row) - BEYOND) * heights.step;
            if *one > best && there(x, y) {
                (best, place) = (*one, [x, y]);
            }
        }
    }
    place
}

/// The sides of a square between four places. At most one line goes over each.
const TOP: usize = 0;
const RIGHT: usize = 1;
const FOOT: usize = 2;
const LEFT: usize = 3;

/// From which side to which one the line goes, by which corners are higher: 8 for the upper left, 4 for the upper right,
/// 2 for the lower right and 1 for the lower left. What is higher is at its right hand.
const WAYS: [&[usize]; 16] = [
    &[],
    &[LEFT, FOOT],
    &[FOOT, RIGHT],
    &[LEFT, RIGHT],
    &[RIGHT, TOP],
    &[RIGHT, TOP, LEFT, FOOT],
    &[FOOT, TOP],
    &[LEFT, TOP],
    &[TOP, LEFT],
    &[TOP, FOOT],
    &[TOP, LEFT, FOOT, RIGHT],
    &[TOP, RIGHT],
    &[RIGHT, LEFT],
    &[RIGHT, FOOT],
    &[FOOT, LEFT],
    &[],
];

/// The same for two higher corners that face each other, where the middle is higher too. The first is for 5, and
/// the second for 10.
const JOINED: [&[usize]; 2] = [&[LEFT, TOP, RIGHT, FOOT], &[TOP, RIGHT, FOOT, LEFT]];

/// The lines round all land that is higher than `level`. One within another goes round a hollow.
#[must_use]
pub fn rounds_at(heights: &Heights, level: f64) -> Vec<Vec<Point>> {
    let Heights {
        across,
        down,
        step,
        high,
    } = heights;
    let (across, down, step) = (*across, *down, *step);
    // A place that isn't there is no number, and so neither higher nor lower than anything.
    let high_at = |at: usize| high.get(at).copied().unwrap_or(f64::NAN);
    let mut next: Vec<Option<usize>> = vec![None; across * down * 2];
    for row in 0..down.saturating_sub(1) {
        for column in 0..across.saturating_sub(1) {
            let at = row * across + column;
            let corners = [
                high_at(at),
                high_at(at + 1),
                high_at(at + across + 1),
                high_at(at + across),
            ];
            let mut which = 0;
            for corner in corners {
                which = which * 2 + usize::from(corner > level);
            }
            if which == 0 || which == 15 {
                continue;
            }
            let is_joined =
                (which == 5 || which == 10) && corners[0] + corners[1] + corners[2] + corners[3] > level * 4.0;
            let ways = if is_joined {
                JOINED[usize::from(which == 10)]
            } else {
                WAYS[which]
            };
            // A side by its number: that over a place is even, and that at its left is odd.
            let sides = [at * 2, at * 2 + 3, (at + across) * 2, at * 2 + 1];
            for [from, to] in ways.as_chunks::<2>().0 {
                next[sides[*from]] = Some(sides[*to]);
            }
        }
    }
    let place_of = |side: usize| -> Point {
        let at = side / 2;
        let is_over = side % 2 == 0;
        let other = if is_over { at + 1 } else { at + across };
        let far = (level - high_at(at)) / (high_at(other) - high_at(at));
        let (column, row) = (nearest_f64(at % across) - BEYOND, nearest_f64(at / across) - BEYOND);
        if is_over {
            [(column + far) * step, row * step]
        } else {
            [column * step, (row + far) * step]
        }
    };
    let mut all = Vec::new();
    for first in 0..next.len() {
        if next[first].is_none() {
            continue;
        }
        let mut round = Vec::new();
        let mut side = first;
        while let Some(following) = next[side] {
            round.push(place_of(side));
            next[side] = None;
            side = following;
        }
        // Where a line turns within a square it has a kink. The middles of what is between the middles have none.
        all.push(middles_of(&middles_of(&round)));
    }
    all
}

/// The middles between each of the `points` and the next, all the way round.
fn middles_of(points: &[Point]) -> Vec<Point> {
    points
        .iter()
        .enumerate()
        .map(|(at, [x, y])| {
            let next = points[(at + 1) % points.len()];
            [(x + next[0]) / 2.0, (y + next[1]) / 2.0]
        })
        .collect()
}
