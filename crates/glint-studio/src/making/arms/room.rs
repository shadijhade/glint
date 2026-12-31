//! How much room a charge has on a shield. Wherever it lies, it keeps away from the edge.

use super::charges::{CHARGES, Charge, path_of, size_of};
use super::shields::{Place, SHAPES, Shield};
use crate::making::drawn::svg::Point;
use crate::making::js;
use crate::making::math;
use glint_model::num::saturating_usize;
use std::borrow::Cow;
use std::f64::consts::PI;
use std::sync::LazyLock;

/// How far a charge is from the edge of the shield, so that the rim is clear of it, and from what it lies beside.
const RIM: f64 = 13.0;
const GAP: f64 = 5.0;

/// How many numbers each step of a path has.
const fn steps_of(letter: char) -> Option<usize> {
    match letter {
        'm' | 'l' => Some(2),
        'h' | 'v' => Some(1),
        'c' => Some(6),
        'z' => Some(0),
        _ => None,
    }
}

/// The numbers that a step of a path says: each with or without a sign, and with digits before a point, after it or
/// both.
fn numbers_of(said: &str) -> Vec<f64> {
    let signs: Vec<char> = said.chars().collect();
    let digits_from = |from: usize| signs.iter().skip(from).take_while(|sign| sign.is_ascii_digit()).count();
    let mut numbers = Vec::new();
    let mut at = 0;
    while at < signs.len() {
        let begin = if signs[at] == '-' { at + 1 } else { at };
        let whole = digits_from(begin);
        let point = begin + whole;
        let part = if signs.get(point) == Some(&'.') {
            digits_from(point + 1)
        } else {
            0
        };
        if whole == 0 && part == 0 {
            at += 1;
            continue;
        }
        let end = if part > 0 { point + 1 + part } else { point };
        let written: String = signs[at..end].iter().collect();
        numbers.push(js::number(&written));
        at = end;
    }
    numbers
}

/// Where the steps of a path end, from the middle of its square.
fn corners_of(path: &str) -> Vec<Point> {
    let mut corners = Vec::new();
    let (mut x, mut y, mut start_x, mut start_y) = (-50.0, -50.0, -50.0, -50.0);
    let letters: Vec<(usize, char)> = path
        .char_indices()
        .filter(|(_, sign)| steps_of(*sign).is_some())
        .collect();
    for (nth, (from, letter)) in letters.iter().enumerate() {
        let end = letters.get(nth + 1).map_or(path.len(), |(next, _)| *next);
        let said = path.get(from + 1..end).unwrap_or_default();
        if *letter == 'z' {
            (x, y) = (start_x, start_y);
        }
        let numbers = numbers_of(said);
        let step = steps_of(*letter).unwrap_or(0);
        let mut at = step;
        while at > 0 && at <= numbers.len() {
            if *letter != 'v' {
                x += numbers[if *letter == 'h' { at - 1 } else { at - 2 }];
            }
            if *letter != 'h' {
                y += numbers[at - 1];
            }
            if *letter == 'm' && at == 2 {
                (start_x, start_y) = (x, y);
            }
            corners.push([x, y]);
            at += step;
        }
    }
    corners
}

/// Points along the right side of a shield, close to each other, from the middle of its top to that of its foot.
fn side_of(shield: &Shield) -> Vec<Point> {
    let top = shield.sides.first().map_or(0.0, |[down, _]| *down);
    let all: Vec<Point> = std::iter::once([0.0, top])
        .chain(shield.sides.iter().map(|[down, half]| [*half, *down]))
        .collect();
    let mut side = Vec::new();
    for ends in all.windows(2) {
        let ([from_x, from_y], [x, y]) = (ends[0], ends[1]);
        let count = (math::hypot2(x - from_x, y - from_y) / 2.0).ceil();
        let mut step = 0.0;
        while step < count + 1.0 {
            let far = step / count.max(1.0);
            side.push([from_x + (x - from_x) * far, from_y + (y - from_y) * far]);
            step += 1.0;
        }
    }
    side
}

/// How far from the middle line there is room, at each height from the top of a shield on.
fn reach_of(shield: &Shield) -> Vec<f64> {
    let side = side_of(shield);
    let count = (shield.high + 1.0).floor();
    let mut reaches = Vec::new();
    let mut down = 0.0;
    while down < count {
        let near = side.iter().filter(|[_, y]| (y - down).abs() <= RIM);
        let least = near
            .map(|[x, y]| x - (math::pow(RIM, 2.0) - math::pow(y - down, 2.0)).sqrt())
            .fold(f64::INFINITY, f64::min);
        reaches.push(least);
        down += 1.0;
    }
    reaches
}

/// The room on each of the shapes, which is only worked out once.
static REACHES: LazyLock<Vec<Vec<f64>>> =
    LazyLock::new(|| SHAPES.iter().map(|shape| reach_of(shape.shield())).collect());

/// Where the silhouette of each charge has its corners, which is only worked out once.
static CORNERS: LazyLock<Vec<(Charge, Vec<Point>)>> = LazyLock::new(|| {
    CHARGES
        .iter()
        .map(|charge| (*charge, corners_of(path_of(*charge))))
        .collect()
});

/// The room on a shield at each height.
fn reaches_of(shield: &Shield) -> Cow<'static, [f64]> {
    let known = SHAPES.iter().position(|shape| shape.shield() == shield);
    match known.and_then(|at| REACHES.get(at)) {
        Some(reaches) => Cow::Borrowed(reaches),
        None => Cow::Owned(reach_of(shield)),
    }
}

/// The room at the height `down` among `reaches`. Beyond the shield there is none.
fn reach_in(reaches: &[f64], down: f64) -> f64 {
    let at = js::round(down);
    let reach = if at >= 0.0 {
        reaches.get(saturating_usize(at))
    } else {
        None
    };
    reach.copied().unwrap_or(-RIM)
}

/// How far from the middle line of a shield there is room for a charge, at the height `down`.
#[must_use]
pub fn reach_at(shield: &Shield, down: f64) -> f64 {
    reach_in(&reaches_of(shield), down)
}

/// A charge in some `places`, as large as it is said there, or as much smaller as it has to be for all of them to be
/// clear of the edge, and of what is `away` from a point.
#[must_use]
pub fn fitted(charge: Charge, shield: &Shield, places: &[Place], away: Option<&dyn Fn(Point) -> f64>) -> Vec<Place> {
    let drawn: &[Point] = CORNERS
        .iter()
        .find(|(one, _)| *one == charge)
        .map_or(&[], |(_, corners)| corners);
    let reaches = reaches_of(shield);
    let fits = |place: &Place| {
        let Place { at, size, turn } = *place;
        let turn = turn.unwrap_or(0.0);
        let [cos, sin] =
            [math::cos((turn * PI) / 180.0), math::sin((turn * PI) / 180.0)].map(|part| (part * size) / 50.0);
        drawn.iter().all(|[x, y]| {
            let (across, down) = (at[0] + x * cos - y * sin, at[1] + x * sin + y * cos);
            (across - 100.0).abs() <= reach_in(&reaches, down) && away.is_none_or(|away| away([across, down]) >= GAP)
        })
    };
    let sized = |much: f64| -> Vec<Place> {
        places
            .iter()
            .map(|place| Place {
                size: place.size * size_of(charge) * much,
                ..*place
            })
            .collect()
    };
    if sized(1.0).iter().all(fits) {
        return sized(1.0);
    }
    let (mut least, mut over) = (0.0, 1.0);
    for _ in 0..8 {
        let much = f64::midpoint(least, over);
        if sized(much).iter().all(fits) {
            least = much;
        } else {
            over = much;
        }
    }
    sized(least)
}
