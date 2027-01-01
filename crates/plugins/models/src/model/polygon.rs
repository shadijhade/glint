//! Cuts polygons into triangles, those too that aren't convex.

use super::place_of;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::threads;

const TRIANGLE: [usize; 3] = [0, 1, 2];
const FAN: [usize; 6] = [0, 1, 2, 0, 2, 3];
const OTHER_FAN: [usize; 6] = [1, 2, 3, 1, 3, 0];

/// How often corners of one polygon are looked at, before any is taken that comes next. Nobody draws one that takes so many
/// steps, and a broken file would take hours.
const MOST_STEPS: usize = 2_000_000_000;

/// Cuts one polygon after another.
#[derive(Debug, Default)]
pub struct Cutter {
    /// The corners as one sees them from the front.
    flat: Vec<[f64; 2]>,
    /// Those that are still to be cut.
    left: Vec<usize>,
    triangles: Vec<usize>,
}

impl Cutter {
    /// The triangles of the polygon between the points in `ring`: three of its corners each, by where they stand in there.
    /// All points have to be in `places`, and there are at least three.
    pub fn cut(&mut self, ring: &[u32], places: &[f32]) -> Done<&[usize]> {
        if ring.len() == 3 {
            return Ok(&TRIANGLE);
        }
        self.flatten(ring, places);
        if ring.len() == 4 {
            let is_fan = is_left(&self.flat, [0, 1, 2]) && is_left(&self.flat, [0, 2, 3]);
            return Ok(if is_fan { &FAN } else { &OTHER_FAN });
        }
        self.cut_ears()?;
        Ok(&self.triangles)
    }

    /// Puts the polygon flat: its corners as one sees them from the front.
    fn flatten(&mut self, ring: &[u32], places: &[f32]) {
        let mut normal = [0.0; 3];
        let Some(last) = ring.last() else { return };
        let mut before = place_of(places, *last);
        for point in ring {
            let at = place_of(places, *point);
            normal[0] += (before[1] - at[1]) * (before[2] + at[2]);
            normal[1] += (before[2] - at[2]) * (before[0] + at[0]);
            normal[2] += (before[0] - at[0]) * (before[1] + at[1]);
            before = at;
        }
        let size = normal.map(f64::abs);
        let (across, up, is_front) = if size[2] >= size[0] && size[2] >= size[1] {
            (0, 1, normal[2] > 0.0)
        } else if size[0] >= size[1] {
            (1, 2, normal[0] > 0.0)
        } else {
            (2, 0, normal[1] > 0.0)
        };
        self.flat.clear();
        self.flat.extend(ring.iter().map(|point| {
            let place = place_of(places, *point);
            let along = place[across];
            [if is_front { along } else { -along }, place[up]]
        }));
    }

    /// Takes one corner after another whose triangle has no other corner in it, until there are only three.
    fn cut_ears(&mut self) -> Done {
        let Self { flat, left, triangles } = self;
        left.clear();
        left.extend(0..flat.len());
        triangles.clear();
        let (mut at, mut since, mut steps) = (0, 0, 0_usize);
        // Once around without a corner to take, the polygon crosses itself. Then any will do.
        while left.len() > 3 {
            let count = left.len();
            let three = [left[(at + count - 1) % count], left[at], left[(at + 1) % count]];
            if since < count && steps < MOST_STEPS {
                if steps % (1 << 16) < count && !threads::is_wanted() {
                    return Err(Fault::Stopped);
                }
                steps += count;
                if !is_ear(flat, left, three) {
                    at = (at + 1) % count;
                    since += 1;
                    continue;
                }
            }
            triangles.extend_from_slice(&three);
            left.remove(at);
            // The corner before can be one now, and to go on from there keeps the triangles from getting thin.
            at %= left.len();
            since = 0;
        }
        triangles.extend_from_slice(left);
        Ok(())
    }
}

/// Twice how large the triangle between three corners is. It is less than 0 when they go around to the right.
fn turn(flat: &[[f64; 2]], [a, b, c]: [usize; 3]) -> f64 {
    let [from, one, other] = [flat[a], flat[b], flat[c]];
    (one[0] - from[0]) * (other[1] - from[1]) - (other[0] - from[0]) * (one[1] - from[1])
}

fn is_left(flat: &[[f64; 2]], corners: [usize; 3]) -> bool {
    turn(flat, corners) >= 0.0
}

fn is_ear(flat: &[[f64; 2]], left: &[usize], corners: [usize; 3]) -> bool {
    let size = turn(flat, corners);
    if size.is_nan() || size <= 0.0 {
        return false;
    }
    let [a, b, c] = corners;
    !left.iter().any(|corner| {
        let corner = *corner;
        is_left(flat, [a, b, corner])
            && is_left(flat, [b, c, corner])
            && is_left(flat, [c, a, corner])
            && !corners.contains(&corner)
            && !is_at_one(flat, corner, corners)
    })
}

/// Whether a corner is where one of the others is, as where a hole is joined to the outline.
fn is_at_one(flat: &[[f64; 2]], corner: usize, others: [usize; 3]) -> bool {
    let [x, y] = flat[corner];
    others.iter().any(|other| {
        let [other_x, other_y] = flat[*other];
        (other_x - x).abs() <= 0.0 && (other_y - y).abs() <= 0.0
    })
}
