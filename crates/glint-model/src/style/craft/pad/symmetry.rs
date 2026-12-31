//! What is drawn once and is there several times: the other half of a face, the arms of a star, a tile that goes on into
//! the next.

use crate::english;
use crate::num::nearest_f64;
use crate::style::choice;
use crate::style::drawing::{Area, Loop, Spot};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

choice! {
    /// How what is drawn is there again.
    Symmetry {
        /// Not at all.
        Off "off" english!("Off"),
        /// The other way round, on the other side of the middle.
        // For translators: what is drawn on one side is there on the other side too, the other way round, as in a mirror.
        Mirror "mirror" english!("Left and right"),
        /// Turned round the middle.
        // For translators: what is drawn is there again a few times, turned round the middle as the arms of a windmill are.
        Round "round" english!("Round the middle"),
        /// Turned round the middle, and each the other way round too.
        // For translators: the toy that shows a star of colored pieces: what is drawn is there again a few times, turned
        // and mirrored round the middle.
        Kaleidoscope "kaleidoscope" english!("Kaleidoscope"),
        /// On the next tiles, so that what goes over an edge comes back in at the other one.
        // For translators: a drawing that is repeated in rows and lines without a seam between them.
        Tile "tile" english!("Seamless tile"),
    } default Off
}

/// Where a copy of something is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Copied {
    /// How far a step to the right brings a place.
    right: Spot,
    /// How far a step down brings it.
    down: Spot,
    /// Where the start of the drawing is brought.
    start: Spot,
}

impl Copied {
    /// Where it was drawn.
    const ITSELF: Self = Self {
        right: (1., 0.),
        down: (0., 1.),
        start: (0., 0.),
    };

    /// So much further.
    const fn by(by: Spot) -> Self {
        Self {
            start: by,
            ..Self::ITSELF
        }
    }

    /// Turned round `middle` by `angle`, and the other way round before that if it is `over`.
    fn turned(middle: Spot, angle: f64, over: bool) -> Self {
        let (sin, cos) = angle.sin_cos();
        let side = if over { -1. } else { 1. };
        let (right, down) = ((side * cos, side * sin), (-sin, cos));
        Self {
            right,
            down,
            start: (
                middle.0 - right.0 * middle.0 - down.0 * middle.1,
                middle.1 - right.1 * middle.0 - down.1 * middle.1,
            ),
        }
    }

    /// Where it has the place `spot`.
    #[must_use]
    pub fn bring(self, (x, y): Spot) -> Spot {
        let Self { right, down, start } = self;
        (right.0 * x + down.0 * y + start.0, right.1 * x + down.1 * y + start.1)
    }
}

impl Symmetry {
    /// How often there can be something round the middle.
    pub const TIMES: std::ops::RangeInclusive<u8> = 2..=12;

    /// Whether it goes by how often something is there.
    #[must_use]
    pub const fn is_counted(self) -> bool {
        matches!(self, Self::Round | Self::Kaleidoscope)
    }

    /// Where the copies are of what is drawn in `view`, `times` of them round the middle. The first is where it is drawn.
    #[must_use]
    pub fn copies(self, view: Area, times: u8) -> Vec<Copied> {
        let middle = view.middle();
        let times = times.clamp(*Self::TIMES.start(), *Self::TIMES.end());
        let turns = move |over: bool| {
            (0..times).map(move |nth| Copied::turned(middle, TAU * f64::from(nth) / f64::from(times), over))
        };
        match self {
            Self::Off => vec![Copied::ITSELF],
            Self::Mirror => vec![Copied::ITSELF, Copied::turned(middle, 0., true)],
            Self::Round => turns(false).collect(),
            Self::Kaleidoscope => turns(false).chain(turns(true)).collect(),
            Self::Tile => {
                let near = [0., 1., -1.];
                let all = near
                    .iter()
                    .flat_map(|down| near.map(|across| (across * view.wide, down * view.high)));
                all.map(Copied::by).collect()
            }
        }
    }

    /// What is drawn as `loops`, whose line goes `reach` out over them, in all of its places. Of a tile those are kept
    /// that any of is in `view`.
    #[must_use]
    pub fn places(self, view: Area, times: u8, loops: &[Loop], reach: f64) -> Vec<Vec<Loop>> {
        let around = Area::round(loops.iter().flat_map(Loop::spots)).map(|area| area.wider(reach));
        let is_seen = |copy: &Copied| {
            let there = around.map(|area| Area::between(copy.bring((area.left, area.top)), copy.bring(area.far())));
            self != Self::Tile || there.is_some_and(|area| area.meets(view))
        };
        let copies = self.copies(view, times).into_iter();
        let each = |copy: Copied| loops.iter().map(|one| one.brought(&|spot| copy.bring(spot))).collect();
        copies.filter(is_seen).map(each).collect()
    }

    /// The lines that say where the copies are, from the middle of `view` or through it, to be drawn thin over it: from
    /// where to where.
    #[must_use]
    pub fn lines(self, view: Area, times: u8) -> Vec<(Spot, Spot)> {
        let (middle, far) = (view.middle(), view.far());
        match self {
            Self::Off | Self::Tile => Vec::new(),
            Self::Mirror => vec![((middle.0, view.top), (middle.0, far.1))],
            Self::Round | Self::Kaleidoscope => {
                let times = usize::from(times.clamp(*Self::TIMES.start(), *Self::TIMES.end()));
                let count = if self == Self::Kaleidoscope { 2 * times } else { times };
                let long = view.wide.hypot(view.high) / 2.;
                let ray = |nth: usize| {
                    // The first one goes up, as a mirror does.
                    let (sin, cos) = (TAU * nearest_f64(nth) / nearest_f64(count)).sin_cos();
                    (middle, (middle.0 + long * sin, middle.1 - long * cos))
                };
                (0..count).map(ray).collect()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::drawing::Way;

    const VIEW: Area = Area {
        left: 0.,
        top: 0.,
        wide: 100.,
        high: 60.,
    };

    fn near(one: Spot, other: Spot) -> bool {
        (one.0 - other.0).abs() < 1e-9 && (one.1 - other.1).abs() < 1e-9
    }

    fn line(from: Spot, to: Spot) -> Vec<Loop> {
        vec![Loop {
            from,
            ways: vec![Way::Straight(to)],
            is_closed: false,
        }]
    }

    #[test]
    fn a_copy_is_where_the_symmetry_says() {
        let at = |symmetry: Symmetry, times: u8| -> Vec<Spot> {
            let copies = symmetry.copies(VIEW, times).into_iter();
            copies.map(|copy| copy.bring((60., 30.))).collect()
        };
        assert_eq!(at(Symmetry::Off, 6), [(60., 30.)]);
        assert!(
            at(Symmetry::Mirror, 6)
                .iter()
                .zip([(60., 30.), (40., 30.)])
                .all(|(one, other)| near(*one, other))
        );
        let round = [(60., 30.), (50., 40.), (40., 30.), (50., 20.)];
        assert!(
            at(Symmetry::Round, 4)
                .iter()
                .zip(round)
                .all(|(one, other)| near(*one, other))
        );
        assert_eq!(
            (at(Symmetry::Kaleidoscope, 4).len(), at(Symmetry::Tile, 4).len()),
            (8, 9)
        );
        // It is there twice at least, and twelve times at most.
        assert_eq!((at(Symmetry::Round, 0).len(), at(Symmetry::Round, 200).len()), (2, 12));
    }

    #[test]
    fn a_tile_has_the_copies_that_come_back_in() {
        let count = |from: Spot, to: Spot, reach: f64| Symmetry::Tile.places(VIEW, 6, &line(from, to), reach).len();
        assert_eq!(count((10., 10.), (20., 20.), 1.), 1);
        // Over one edge, over the thickness of its line, and over a corner.
        assert_eq!(count((90., 10.), (110., 20.), 1.), 2);
        assert_eq!(count((90., 10.), (99., 20.), 3.), 2);
        assert_eq!(count((90., 50.), (110., 70.), 1.), 4);
        let there = &Symmetry::Tile.places(VIEW, 6, &line((90., 10.), (110., 20.)), 1.)[1][0];
        assert!(
            near(there.from, (-10., 10.)) && near(there.ways[0].to(), (10., 20.)),
            "{there:?}"
        );
    }

    #[test]
    fn the_lines_go_where_the_copies_meet() {
        assert!(Symmetry::Off.lines(VIEW, 6).is_empty() && Symmetry::Tile.lines(VIEW, 6).is_empty());
        assert_eq!(Symmetry::Mirror.lines(VIEW, 6), [((50., 0.), (50., 60.))]);
        assert_eq!(
            (
                Symmetry::Round.lines(VIEW, 5).len(),
                Symmetry::Kaleidoscope.lines(VIEW, 5).len()
            ),
            (5, 10)
        );
        let up = Symmetry::Round.lines(VIEW, 3)[0];
        assert!(near((up.1.0, 0.), (50., 0.)) && up.1.1 < 0.);
    }
}
