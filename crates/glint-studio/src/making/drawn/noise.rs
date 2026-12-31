//! Soft chance: numbers that go up and down as hills do, and don't jump. All drawings of a landscape begin with them.

use crate::making::chance::Dice;
use crate::making::math;
use glint_model::num::saturating_usize;
use std::f64::consts::PI;
use std::rc::Rc;

/// How high the land is at a place: around 0, and seldom past 1 or -1.
pub type Field = Rc<dyn Fn(f64, f64) -> f64>;

fn eased(part: f64) -> f64 {
    part * part * part * (part * (part * 6.0 - 15.0) + 10.0)
}

fn mixed(from: f64, to: f64, far: f64) -> f64 {
    from + (to - from) * far
}

/// After so many steps a field begins anew, unless it is told otherwise.
pub const FAR: f64 = 64.0;

/// Land with about one hill or valley in each step. After `across` and `down` steps it begins anew, without a seam.
pub fn field(throws: &mut Dice, across: f64, down: f64) -> Field {
    let mut slopes = vec![0.0; saturating_usize(across * down * 2.0)];
    for [along, down] in slopes.as_chunks_mut::<2>().0 {
        let way = throws.next() * 2.0 * PI;
        (*along, *down) = (math::cos(way), math::sin(way));
    }
    let slope = move |column: f64, row: f64, x: f64, y: f64| {
        let at = saturating_usize((in_round(row, down) * across + in_round(column, across)) * 2.0);
        match (slopes.get(at), slopes.get(at + 1)) {
            (Some(along), Some(down)) => along * x + down * y,
            _ => f64::NAN,
        }
    };
    Rc::new(move |x, y| {
        let (column, row) = (x.floor(), y.floor());
        let (right, below) = (x - column, y - row);
        let far = eased(right);
        let over = mixed(
            slope(column, row, right, below),
            slope(column + 1.0, row, right - 1.0, below),
            far,
        );
        let under = mixed(
            slope(column, row + 1.0, right, below - 1.0),
            slope(column + 1.0, row + 1.0, right - 1.0, below - 1.0),
            far,
        );
        mixed(over, under, eased(below)) * 1.5
    })
}

/// `field` in so many `layers`. The hills of each are half as wide as those of the last one, and `rough` as high.
#[must_use]
pub fn rough(field: Field, layers: f64, rough: f64) -> Field {
    let mut all = 0.0;
    let (mut layer, mut much) = (0.0, 1.0);
    while layer < layers {
        all += much;
        layer += 1.0;
        much *= rough;
    }
    Rc::new(move |x, y| {
        let (mut sum, mut much, mut times) = (0.0, 1.0, 1.0);
        let mut layer = 0.0;
        while layer < layers {
            sum += field(x * times, y * times) * much;
            much *= rough;
            times *= 2.0;
            layer += 1.0;
        }
        sum / all
    })
}

/// `value` in a round that is so `long`: from 0 up to it.
#[must_use]
pub fn in_round(value: f64, long: f64) -> f64 {
    ((value % long) + long) % long
}

/// `value`, and no less than `least` and no more than `most`. Where a script leaves both out they are 0 and 1.
#[must_use]
pub fn within(value: f64, least: f64, most: f64) -> f64 {
    // No number is no number after it either.
    if value.is_nan() {
        f64::NAN
    } else {
        value.max(least).min(most)
    }
}

/// How far `value` is on the way from `from` to `to`, with a soft start and a soft end: 0 before it and 1 after it.
#[must_use]
pub fn along(value: f64, from: f64, to: f64) -> f64 {
    let far = within((value - from) / (to - from), 0.0, 1.0);
    far * far * (3.0 - 2.0 * far)
}
