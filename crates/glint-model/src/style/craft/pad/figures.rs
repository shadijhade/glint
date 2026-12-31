//! What a hand draws: a line that is made smooth, a path from corner to corner, and the figures that are drawn out from
//! one corner to the other.

use crate::style::drawing::{Area, Loop, Spot, Way};
use crate::wallpaper::Percent;
use std::f64::consts::{PI, TAU};

/// How near two places of a line are that is drawn by hand, in pixels, for the second to say nothing.
const NEAREST: f64 = 0.75;
/// How far a smooth line may be from where the hand went, in pixels.
const LOOSE: f64 = 0.6;
/// How near the end of a line comes to where it began to be meant to end there, in pixels.
const MEETS: f64 = 9.;
/// The steps that a line is turned by which is drawn out evenly.
const STEP: f64 = PI / 12.;
/// How far in the corners of a star are that are between its points.
const INNER: f64 = 0.45;

/// A figure that is drawn out from one place to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Figure {
    /// A straight line.
    Line,
    /// A rectangle, whose corners are so round: all of it is as round as they get.
    Box(Percent),
    /// An oval.
    Oval,
    /// One with so many corners.
    Corners(u8),
    /// A star with so many points.
    Star(u8),
}

/// The distance between two places.
fn apart(one: Spot, other: Spot) -> f64 {
    (one.0 - other.0).hypot(one.1 - other.1)
}

/// The place a share of the way from one to the other.
fn between(one: Spot, other: Spot, share: f64) -> Spot {
    (one.0 + (other.0 - one.0) * share, one.1 + (other.1 - one.1) * share)
}

impl Figure {
    /// How many corners one can have, and how many points a star.
    pub const CORNERS: std::ops::RangeInclusive<u8> = 3..=12;

    /// It from one place to the other. One that is `even` has sides that are as long as each other, and a line goes by
    /// steps of 15 degrees. `None` where there is nothing between the two.
    #[must_use]
    pub fn drawn_out(self, from: Spot, to: Spot, even: bool) -> Option<Loop> {
        if self == Self::Line {
            let to = if even { evenly(from, to) } else { to };
            return (apart(from, to) > 0.).then(|| Loop {
                from,
                ways: vec![Way::Straight(to)],
                is_closed: false,
            });
        }
        let (across, down) = (to.0 - from.0, to.1 - from.1);
        let to = if even {
            let long = across.abs().max(down.abs());
            (from.0 + long.copysign(across), from.1 + long.copysign(down))
        } else {
            to
        };
        let area = Area::between(from, to);
        if area.wide <= 0. || area.high <= 0. {
            return None;
        }
        Some(match self {
            Self::Box(round) => {
                let round = f64::from(round.get()) / 200. * area.wide.min(area.high);
                area.outline((round, round))
            }
            Self::Corners(count) => corners(area, count, None),
            Self::Star(count) => corners(area, count, Some(INNER)),
            Self::Line | Self::Oval => area.outline((area.wide / 2., area.high / 2.)),
        })
    }
}

/// Where a line from `from` ends that goes toward `to`, turned to the next of the even angles.
fn evenly(from: Spot, to: Spot) -> Spot {
    let angle = (to.1 - from.1).atan2(to.0 - from.0);
    let turned = (angle / STEP).round() * STEP;
    let long = apart(from, to) * (angle - turned).cos();
    (from.0 + long * turned.cos(), from.1 + long * turned.sin())
}

/// One with `count` corners in `area`, the first at the top, or a star whose corners between its points are so far `inner`.
fn corners(area: Area, count: u8, inner: Option<f64>) -> Loop {
    let count = count.clamp(*Figure::CORNERS.start(), *Figure::CORNERS.end());
    let all = if inner.is_some() { 2 * count } else { count };
    let at = |nth: u8| {
        let (sin, cos) = (TAU * f64::from(nth) / f64::from(all)).sin_cos();
        let far = inner.filter(|_| nth % 2 != 0).unwrap_or(1.);
        (far * sin, -far * cos)
    };
    let spots: Vec<Spot> = (0..all).map(at).collect();
    // It fills the box that it is drawn out to, whichever corners it has.
    let round = Area::round(spots.iter().copied()).unwrap_or(area);
    let mut spots = spots.into_iter().map(|spot| round.drawn_out(area, spot));
    Loop {
        from: spots.next().unwrap_or_default(),
        ways: spots.map(Way::Straight).collect(),
        is_closed: true,
    }
}

/// The line that a hand drew along `spots`, made smooth. `dot` is how large a pixel is in the drawing. One that ends
/// where it began is closed. `None` of none.
#[must_use]
pub fn smooth(spots: &[Spot], dot: f64) -> Option<Loop> {
    let mut kept: Vec<Spot> = Vec::new();
    for spot in spots {
        if kept.last().is_none_or(|last| apart(*last, *spot) >= NEAREST * dot) {
            kept.push(*spot);
        }
    }
    let from = *kept.first()?;
    if kept.len() == 1 {
        // A dot is a line that ends where it begins, or as good as there: with round ends that is a round dot.
        return Some(Loop {
            from,
            ways: vec![Way::Straight((from.0 + dot / 4., from.1))],
            is_closed: false,
        });
    }
    let long: f64 = kept.windows(2).map(|two| apart(two[0], two[1])).sum();
    let ends = kept.last().map_or(0., |last| apart(from, *last));
    let is_closed = ends <= MEETS * dot && long > 4. * MEETS * dot;
    if is_closed {
        kept.pop();
    }
    for _ in 0..2 {
        kept = evened(&kept);
    }
    let corners = plain(&kept, LOOSE * dot);
    let count = corners.len();
    let at = |nth: usize| match (is_closed, nth) {
        (true, nth) => corners[(nth + count - 1) % count],
        (false, nth) => corners[nth.clamp(1, count) - 1],
    };
    // The curve through the corners leaves each the way that the one before it and the one after it lie, but no farther
    // than a third of the way to the next, so that it never goes back over itself.
    let way = |nth: usize| {
        let (before, from, to, after) = (at(nth), at(nth + 1), at(nth + 2), at(nth + 3));
        let long = apart(from, to);
        let toward = |back: Spot, on: Spot| {
            let (across, down) = ((on.0 - back.0) / 6., (on.1 - back.1) / 6.);
            let far = across.hypot(down);
            let share = if far > long / 3. { long / 3. / far } else { 1. };
            (across * share, down * share)
        };
        let (leaves, comes) = (toward(before, to), toward(from, after));
        Way::Bent(
            (from.0 + leaves.0, from.1 + leaves.1),
            (to.0 - comes.0, to.1 - comes.1),
            to,
        )
    };
    let count = if is_closed { count } else { count - 1 };
    Some(Loop {
        from: corners[0],
        ways: (0..count).map(way).collect(),
        is_closed,
    })
}

/// `spots` with each put between those beside it, but for the first and the last.
fn evened(spots: &[Spot]) -> Vec<Spot> {
    let middle = spots.windows(3).map(|three| {
        let beside = between(three[0], three[2], 0.5);
        between(beside, three[1], 0.5)
    });
    let ends = [spots.first(), spots.last()].map(Option::<&Spot>::copied);
    ends[0].into_iter().chain(middle).chain(ends[1]).collect()
}

/// The fewest of `spots` that a line goes through which is never farther than `loose` from any of them.
fn plain(spots: &[Spot], loose: f64) -> Vec<Spot> {
    let Some(end) = spots.len().checked_sub(1) else {
        return Vec::new();
    };
    let mut kept = vec![false; spots.len()];
    kept[0] = true;
    kept[end] = true;
    let mut left = vec![(0, end)];
    while let Some((from, to)) = left.pop() {
        let far = |at: usize| off(spots[at], spots[from], spots[to]);
        let farthest = (from + 1..to).max_by(|one, other| far(*one).total_cmp(&far(*other)));
        if let Some(at) = farthest.filter(|at| far(*at) > loose) {
            kept[at] = true;
            left.extend([(from, at), (at, to)]);
        }
    }
    let all = spots.iter().zip(kept);
    all.filter(|(_, kept)| *kept).map(|(spot, _)| *spot).collect()
}

/// How far `spot` is off the straight line from one place to the other.
fn off(spot: Spot, from: Spot, to: Spot) -> f64 {
    let long = apart(from, to);
    if long <= 0. {
        return apart(spot, from);
    }
    ((to.0 - from.0) * (spot.1 - from.1) - (to.1 - from.1) * (spot.0 - from.0)).abs() / long
}

/// A corner of a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Corner {
    /// Where it is.
    pub at: Spot,
    /// How far from there the place is that the path leaves toward. It comes in from the other side, as far. Nothing at a
    /// corner that is one.
    pub far: Spot,
}

impl Corner {
    /// A sharp one.
    #[must_use]
    pub const fn at(at: Spot) -> Self {
        Self { at, far: (0., 0.) }
    }

    /// One that the path goes round in a curve, toward `to`.
    #[must_use]
    pub fn toward(at: Spot, to: Spot) -> Self {
        let far = (to.0 - at.0, to.1 - at.1);
        Self { at, far }
    }
}

/// The path from corner to corner. `None` of none.
#[must_use]
pub fn path(corners: &[Corner], is_closed: bool) -> Option<Loop> {
    let first = corners.first()?;
    let next = corners.iter().skip(1).chain(is_closed.then_some(first));
    let ways = corners.iter().zip(next).map(|(from, to)| {
        if from.far == (0., 0.) && to.far == (0., 0.) {
            return Way::Straight(to.at);
        }
        let leaves = (from.at.0 + from.far.0, from.at.1 + from.far.1);
        Way::Bent(leaves, (to.at.0 - to.far.0, to.at.1 - to.far.1), to.at)
    });
    Some(Loop {
        from: first.at,
        ways: ways.collect(),
        is_closed,
    })
}

/// So many `spots` round a circle, for a hand that draws one.
#[cfg(test)]
pub(super) fn circle(middle: Spot, radius: f64, spots: u16) -> Vec<Spot> {
    let at = |nth: u16| {
        let (sin, cos) = (TAU * f64::from(nth) / f64::from(spots)).sin_cos();
        (middle.0 + radius * cos, middle.1 + radius * sin)
    };
    (0..=spots).map(at).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_by_hand_is_smooth_and_near_to_where_the_hand_went() {
        let wave: Vec<Spot> = (0..200)
            .map(|x| (f64::from(x), 50. + 20. * (f64::from(x) / 20.).sin()))
            .collect();
        let line = smooth(&wave, 1.).expect("a line");
        assert!(!line.is_closed && line.ways.len() < 40, "{}", line.ways.len());
        assert_eq!(
            (line.from, line.ways.last().map(|way| way.to())),
            (wave[0], wave.last().copied())
        );
        for (x, y) in line.spots() {
            assert!((y - 50. - 20. * (x / 20.).sin()).abs() < 1.5, "{x} {y}");
        }
    }

    #[test]
    fn a_line_that_comes_back_to_where_it_began_is_closed() {
        let round = smooth(&circle((50., 50.), 30., 90), 1.).expect("a circle");
        assert!(round.is_closed && round.ways.len() < 30, "{}", round.ways.len());
        for (x, y) in round.spots() {
            assert!(((x - 50.).hypot(y - 50.) - 30.).abs() < 1.2, "{x} {y}");
        }
        // One that stays where it is, is a dot, and a short one isn't a circle.
        assert_eq!(
            smooth(&[(5., 5.), (5.1, 5.)], 1.).map(|line| (line.ways.len(), line.is_closed)),
            Some((1, false))
        );
        assert!(!smooth(&[(0., 0.), (4., 0.), (4., 4.)], 1.).expect("a line").is_closed);
        assert_eq!(smooth(&[], 1.), None);
    }

    #[test]
    fn how_smooth_a_line_is_goes_by_the_pixels_it_is_drawn_with() {
        let spots = circle((50., 50.), 30., 90);
        let small: Vec<Spot> = spots.iter().map(|(x, y)| (x / 100., y / 100.)).collect();
        let (one, other) = (smooth(&spots, 1.).expect("one"), smooth(&small, 0.01).expect("one"));
        assert_eq!(one.ways.len(), other.ways.len());
    }

    #[test]
    fn a_figure_fills_the_box_it_is_drawn_out_to_from_any_corner() {
        let (from, to) = ((10., 50.), (30., 20.));
        let all = [
            Figure::Box(Percent::NONE),
            Figure::Box(Percent::ALL),
            Figure::Oval,
            Figure::Corners(3),
            Figure::Corners(6),
            Figure::Star(5),
        ];
        for figure in all {
            let drawn = figure.drawn_out(from, to, false).expect("a figure");
            let area = Area::round(drawn.spots()).expect("it is somewhere");
            for (one, other) in [(area.left, 10.), (area.top, 20.), (area.wide, 20.), (area.high, 30.)] {
                assert!((one - other).abs() < 0.05, "{figure:?} {area:?}");
            }
            assert!(drawn.is_closed);
            assert_eq!(figure.drawn_out(from, (from.0, 90.), false), None);
        }
        assert_eq!(
            Figure::Star(5).drawn_out(from, to, false).map(|star| star.ways.len()),
            Some(9)
        );
        assert_eq!(
            Figure::Corners(2)
                .drawn_out(from, to, false)
                .map(|three| three.ways.len()),
            Some(2)
        );
    }

    #[test]
    fn an_even_figure_has_sides_as_long_as_each_other_and_an_even_line_turns_by_steps() {
        let square = Figure::Box(Percent::NONE)
            .drawn_out((10., 10.), (4., 30.), true)
            .expect("a square");
        assert_eq!(
            Area::round(square.spots()),
            Some(Area::between((-10., 10.), (10., 30.)))
        );
        let line = |to: Spot| {
            let line = Figure::Line.drawn_out((0., 0.), to, true).expect("a line");
            line.ways[0].to()
        };
        let (x, y) = line((10., 0.8));
        assert!((x - 10.).abs() < 0.1 && y.abs() < 1e-9);
        let (x, y) = line((10., 9.));
        assert!((x - y).abs() < 1e-9 && (x - 9.5).abs() < 0.01);
        assert_eq!(Figure::Line.drawn_out((3., 3.), (3., 3.), false), None);
    }

    #[test]
    fn a_path_is_straight_between_corners_and_bent_where_one_was_drawn_out() {
        let corners = [
            Corner::at((0., 0.)),
            Corner::toward((10., 0.), (10., 5.)),
            Corner::at((0., 10.)),
        ];
        let open = path(&corners, false).expect("a path");
        assert_eq!(
            open.ways,
            [
                Way::Bent((0., 0.), (10., -5.), (10., 0.)),
                Way::Bent((10., 5.), (0., 10.), (0., 10.)),
            ]
        );
        let closed = path(&corners, true).expect("a path");
        assert_eq!(
            (closed.ways.len(), closed.ways.last()),
            (3, Some(&Way::Straight((0., 0.))))
        );
        assert_eq!(path(&[], true), None);
    }
}
