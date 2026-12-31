//! A fill as it is made by hand: which way it goes, the colors on its way, and what a change of one of those makes of
//! it. Whatever is changed, the fill keeps the rest of what it had, and what can't be done leaves it as it was.

use super::super::{Color, ColorSpace, ColorStop, Fill, Mesh, RadialShape, Spread, Stops, choice};
use crate::english;
use crate::wallpaper::Percent;
use serde::{Deserialize, Serialize};

choice! {
    /// The way a fill goes.
    Way {
        /// It is one color.
        Plain "plain" english!("One color"),
        /// From one color to the next along a line.
        // For translators: a way that a color goes over to others: from one side to the other.
        Line "line" english!("Along a line"),
        /// Outwards from a point.
        // For translators: a way that a color goes over to others: outwards from a point, in rings.
        Out "out" english!("Out of a point"),
        /// Round a point, as the hand of a clock goes.
        // For translators: a way that a color goes over to others: round a point, as the hand of a clock goes.
        Round "round" english!("Round a point"),
        /// Between the points of a grid.
        // For translators: a way that colors go over to each other: each from its own point of a grid.
        Grid "grid" english!("Between points"),
    } default Plain
}

/// The middle of what is filled.
const MIDDLE: (Percent, Percent) = (Percent::new(50), Percent::new(50));

/// How far a second color is from the first where there was one alone: lighter, or darker where that is light.
const ON: f64 = 0.28;

impl Way {
    /// The way `fill` goes.
    #[must_use]
    pub fn of(fill: Fill) -> Self {
        match fill.spread() {
            None if fill.second().is_none() => Self::Plain,
            None | Some(Spread::Linear { .. }) => Self::Line,
            Some(Spread::Radial { .. }) => Self::Out,
            Some(Spread::Conic { .. }) => Self::Round,
            Some(Spread::Mesh(_)) => Self::Grid,
        }
    }

    /// Whether a fill that goes this way has colors along it, one after the other.
    #[must_use]
    pub const fn has_stops(self) -> bool {
        matches!(self, Self::Line | Self::Out | Self::Round)
    }
}

/// The colors on the way of `fill`, and how far along each is: one for a fill of one color. A grid has no way: it is
/// its first corner, its middle and its last corner.
#[must_use]
pub fn stops(fill: Fill) -> Vec<ColorStop> {
    let end = |color: Color, at: Percent| ColorStop { color, at };
    match fill.spread() {
        None => {
            let first = std::iter::once(end(fill.first(), Percent::NONE));
            first
                .chain(fill.second().map(|second| end(second, Percent::ALL)))
                .collect()
        }
        Some(Spread::Linear { stops, .. } | Spread::Radial { stops, .. } | Spread::Conic { stops, .. }) => {
            stops.to_vec()
        }
        Some(Spread::Mesh(_)) => [0_u8, 50, 100]
            .into_iter()
            .map(|at| {
                let share = f64::from(at) / 100.;
                end(fill.at(share, share, 1.), Percent::new(at))
            })
            .collect(),
    }
}

/// The colors that `fill` has on its way, as a fill that goes along one has them: two at the least. To one color comes
/// another that is a little lighter or darker.
fn on_the_way(fill: Fill) -> Option<Stops> {
    let stops = stops(fill);
    match stops.as_slice() {
        [only] => {
            let end = if only.color.is_dark() {
                Color::WHITE
            } else {
                Color::BLACK
            };
            Stops::even(&[only.color, only.color.toward(end, ON)])
        }
        more => Stops::new(more.iter().copied()),
    }
}

/// What the colors between two of `fill` are.
#[must_use]
pub fn space(fill: Fill) -> ColorSpace {
    match fill.spread() {
        None => ColorSpace::Srgb,
        Some(Spread::Linear { space, .. } | Spread::Radial { space, .. } | Spread::Conic { space, .. }) => space,
        Some(Spread::Mesh(mesh)) => mesh.space(),
    }
}

/// The point that `fill` goes out of or round: how far across what is filled, and how far down. `None` for one that
/// has no such point.
#[must_use]
pub fn center(fill: Fill) -> Option<(Percent, Percent)> {
    match fill.spread() {
        Some(Spread::Radial { center, .. } | Spread::Conic { center, .. }) => Some(center),
        _ => None,
    }
}

/// The way that `fill` turns to, in degrees round the clock: the way its line goes, or where its way round a point
/// begins. `None` for one that turns nowhere.
#[must_use]
pub fn turn(fill: Fill) -> Option<u16> {
    match fill.spread() {
        None if fill.second().is_none() => None,
        None | Some(Spread::Linear { .. }) => Some(fill.angle()),
        Some(Spread::Conic { from, .. }) => Some(from),
        Some(Spread::Radial { .. } | Spread::Mesh(_)) => None,
    }
}

/// The color so far along the way of `fill`, from 0 at its first color to 1 at its last.
#[must_use]
pub fn along(fill: Fill, share: f64) -> Color {
    let stops = stops(fill);
    match Stops::new(stops.iter().copied()) {
        // To the right, the way is the width.
        Some(stops) => Fill::linear(stops, 90, space(fill)).at(share, 0.5, 1.),
        None => fill.first(),
    }
}

/// `fill` going `way`, with the colors that it has.
#[must_use]
pub fn turned(fill: Fill, way: Way) -> Fill {
    if Way::of(fill) == way {
        return fill;
    }
    if way == Way::Plain {
        return Fill::plain(fill.first());
    }
    let Some(stops) = on_the_way(fill) else {
        return fill;
    };
    // A grid mixes as the eye does, and what comes of one goes on so.
    let mixed = space(fill);
    let middle = center(fill).unwrap_or(MIDDLE);
    match way {
        Way::Plain => Fill::plain(fill.first()),
        Way::Line => Fill::linear(stops, turn(fill).unwrap_or(Fill::DOWN), mixed),
        Way::Out => Fill::radial(stops, middle, RadialShape::default(), mixed),
        Way::Round => Fill::conic(stops, middle, 0, mixed),
        Way::Grid => {
            // The colors that it has at the corners now.
            let from = if fill.is_plain() {
                Fill::linear(stops, 135, mixed)
            } else {
                fill
            };
            gridded(from, 2, 2, ColorSpace::Oklab).unwrap_or(fill)
        }
    }
}

/// A grid of so many rows and columns, each point the color that `fill` has there.
fn gridded(fill: Fill, rows: u8, columns: u8, space: ColorSpace) -> Option<Fill> {
    let sampler = fill.sampler(1.);
    let along = |nth: u8, of: u8| f64::from(nth) / f64::from(of.saturating_sub(1).max(1));
    let mut colors = Vec::with_capacity(Mesh::MOST);
    for row in 0..rows {
        for column in 0..columns {
            colors.push(sampler.at(along(column, columns), along(row, rows)));
        }
    }
    Mesh::new(rows, columns, &colors, space).map(Fill::mesh)
}

/// `fill` going its way through `stops`. A grid, which has no way, stays as it is.
#[must_use]
pub fn through(fill: Fill, stops: Stops) -> Fill {
    match fill.spread() {
        None | Some(Spread::Linear { .. }) => Fill::linear(stops, fill.angle(), space(fill)),
        Some(Spread::Radial {
            center, shape, space, ..
        }) => Fill::radial(stops, center, shape, space),
        Some(Spread::Conic {
            center, from, space, ..
        }) => Fill::conic(stops, center, from, space),
        Some(Spread::Mesh(_)) => fill,
    }
}

/// `fill` with one more color on its way, `at` so far along it: the color that it has there, so that nothing looks
/// other than before. With it the number of that color. `None` where it has as many as a fill can have, or no way.
#[must_use]
pub fn added(fill: Fill, at: Percent) -> Option<(Fill, usize)> {
    if !Way::of(fill).has_stops() {
        return None;
    }
    let mut all = stops(fill);
    let nth = all.iter().take_while(|stop| stop.at <= at).count();
    let color = along(fill, f64::from(at.get()) / 100.);
    all.insert(nth.min(all.len()), ColorStop { color, at });
    Some((through(fill, Stops::new(all)?), nth))
}

/// `fill` without the color of this number on its way. `None` where two are left, which a way needs, or there is no
/// such color.
#[must_use]
pub fn removed(fill: Fill, nth: usize) -> Option<Fill> {
    let mut all = stops(fill);
    if !Way::of(fill).has_stops() || all.len() <= 2 || nth >= all.len() {
        return None;
    }
    all.remove(nth);
    Some(through(fill, Stops::new(all)?))
}

/// `fill` with the color of this number `at` so far along its way: no further than the one after it, and no less far
/// than the one before, so that they stay in their order.
#[must_use]
pub fn moved(fill: Fill, nth: usize, at: Percent) -> Fill {
    let mut all = stops(fill);
    if !Way::of(fill).has_stops() || nth >= all.len() {
        return fill;
    }
    let least = nth
        .checked_sub(1)
        .and_then(|before| all.get(before))
        .map_or(Percent::NONE, |stop| stop.at);
    let most = all.get(nth + 1).map_or(Percent::ALL, |stop| stop.at);
    if let Some(stop) = all.get_mut(nth) {
        stop.at = at.clamp(least, most);
    }
    Stops::new(all).map_or(fill, |stops| through(fill, stops))
}

/// `fill` with the colors between two of its own being those of `space`.
#[must_use]
pub fn mixed_in(fill: Fill, space: ColorSpace) -> Fill {
    match fill.spread() {
        None if fill.second().is_none() => fill,
        None => on_the_way(fill).map_or(fill, |stops| Fill::linear(stops, fill.angle(), space)),
        Some(Spread::Linear { stops, .. }) => Fill::linear(stops, fill.angle(), space),
        Some(Spread::Radial {
            stops, center, shape, ..
        }) => Fill::radial(stops, center, shape, space),
        Some(Spread::Conic {
            stops, center, from, ..
        }) => Fill::conic(stops, center, from, space),
        Some(Spread::Mesh(mesh)) => {
            let (rows, columns) = mesh.sides();
            let again = Mesh::new(rows, columns, mesh.colors(), space);
            again.map_or(fill, |again| Fill::mesh(again.moved_by(mesh.moved())))
        }
    }
}

/// `fill` going out of the point `center`, or round it. One that has no such point stays as it is.
#[must_use]
pub fn centered(fill: Fill, center: (Percent, Percent)) -> Fill {
    match fill.spread() {
        Some(Spread::Radial {
            stops, shape, space, ..
        }) => Fill::radial(stops, center, shape, space),
        Some(Spread::Conic { stops, from, space, .. }) => Fill::conic(stops, center, from, space),
        _ => fill,
    }
}

/// The shape of a `fill` that goes out of a point. `None` for one that doesn't.
#[must_use]
pub fn shape(fill: Fill) -> Option<RadialShape> {
    match fill.spread() {
        Some(Spread::Radial { shape, .. }) => Some(shape),
        _ => None,
    }
}

/// `fill` going out of its point in the shape `shape`. One that goes another way stays as it is.
#[must_use]
pub fn shaped(fill: Fill, shape: RadialShape) -> Fill {
    match fill.spread() {
        Some(Spread::Radial {
            stops, center, space, ..
        }) => Fill::radial(stops, center, shape, space),
        _ => fill,
    }
}

/// A grid of so many rows and columns that looks as `fill` does where its points are. One that is no grid stays as it
/// is, and so does a grid that can't have so many.
#[must_use]
pub fn with_sides(fill: Fill, rows: u8, columns: u8) -> Fill {
    match fill.spread() {
        Some(Spread::Mesh(mesh)) if mesh.sides() != (rows, columns) => {
            gridded(fill, rows, columns, mesh.space()).unwrap_or(fill)
        }
        _ => fill,
    }
}

/// `fill`, a grid, with its point of this number so far from its place: across and down, in percent of what is
/// filled.
#[must_use]
pub fn with_point(fill: Fill, nth: usize, moved: (i8, i8)) -> Fill {
    let Some(Spread::Mesh(mesh)) = fill.spread() else {
        return fill;
    };
    let mut all = mesh.moved().to_vec();
    match all.get_mut(nth) {
        Some(own) => *own = moved,
        None => return fill,
    }
    Fill::mesh(mesh.moved_by(&all))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fill(text: &str) -> Fill {
        Fill::parse(text).expect(text)
    }

    #[test]
    fn a_fill_turns_to_every_way_with_its_colors() {
        let two = fill("#102030 to #f0e0d0 at 90");
        assert_eq!(Way::of(two), Way::Line);
        assert_eq!(turned(two, Way::Line), two, "it goes so already");
        assert_eq!(turned(two, Way::Plain).text(), "#102030");
        assert_eq!(turned(two, Way::Out).text(), "radial(#102030, #f0e0d0)");
        assert_eq!(turned(two, Way::Round).text(), "conic(#102030, #f0e0d0)");
        // A grid has the colors at its corners that the fill has there: nothing looks other than before.
        assert_eq!(
            turned(two, Way::Grid).text(),
            "mesh(2x2: #102030, #f0e0d0, #102030, #f0e0d0)"
        );
        // One color gets a second, which is lighter where it is dark.
        let plain = fill("#102030");
        let line = turned(plain, Way::Line);
        assert_eq!(line.first(), plain.first());
        assert!(
            line.second()
                .is_some_and(|second| !second.is_dark() || second != plain.first())
        );
        assert!(matches!(turned(plain, Way::Grid).spread(), Some(Spread::Mesh(_))));
        // Back and forth, a way keeps where it turned to and what mixes it.
        let rich = fill("oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135");
        let round = turned(rich, Way::Round);
        assert_eq!(round.text(), "conic(#1b1030, #7a2060 45%, #ff4d8d in oklch)");
        assert_eq!(
            turned(turned(rich, Way::Out), Way::Line).text(),
            "oklch(#1b1030, #7a2060 45%, #ff4d8d)"
        );
        assert_eq!(
            stops(turned(turned(rich, Way::Grid), Way::Line)).len(),
            3,
            "a grid's corners and middle"
        );
    }

    #[test]
    fn colors_come_to_a_way_and_go_from_it() {
        let two = fill("#000000 to #ffffff at 90");
        let (three, nth) = added(two, Percent::new(50)).expect("room for one");
        assert_eq!(
            (nth, three.text().as_str()),
            (1, "srgb(#000000, #808080, #ffffff) at 90")
        );
        for share in [0., 0.2, 0.5, 0.9, 1.] {
            assert_eq!(along(three, share), along(two, share), "{share}");
        }
        // At a place where one is already, the new one is after it.
        let (four, nth) = added(three, Percent::new(50)).expect("room for one");
        assert_eq!((nth, stops(four).len()), (2, 4));
        assert_eq!(removed(three, 1), Some(two));
        assert_eq!(removed(two, 0), None, "a way has two ends");
        assert_eq!(removed(three, 7), None);
        assert_eq!(added(fill("#102030"), Percent::new(50)), None);
        let mut full = two;
        while let Some((more, _)) = added(full, Percent::new(30)) {
            full = more;
        }
        assert_eq!(stops(full).len(), Stops::MOST);
    }

    #[test]
    fn a_color_on_the_way_stays_between_the_ones_beside_it() {
        let three = fill("srgb(#000000, #808080 40%, #ffffff) at 90");
        let at = |fill: Fill| stops(fill).iter().map(|stop| stop.at.get()).collect::<Vec<_>>();
        assert_eq!(at(moved(three, 1, Percent::new(70))), [0, 70, 100]);
        assert_eq!(at(moved(three, 0, Percent::new(70))), [40, 40, 100]);
        assert_eq!(at(moved(three, 2, Percent::new(10))), [0, 40, 40]);
        assert_eq!(moved(three, 5, Percent::new(10)), three);
        // The ends of two colors move too, and it is more than a fill of two then.
        let two = fill("#000000 to #ffffff");
        assert_eq!(moved(two, 0, Percent::new(25)).text(), "srgb(#000000 25%, #ffffff)");
        assert_eq!(moved(two, 0, Percent::NONE), two);
    }

    #[test]
    fn what_mixes_a_fill_and_where_its_point_is_change_alone() {
        let two = fill("#102030 to #f0e0d0 at 45");
        assert_eq!(mixed_in(two, ColorSpace::Oklab).text(), "oklab(#102030, #f0e0d0) at 45");
        assert_eq!(mixed_in(mixed_in(two, ColorSpace::Oklch), ColorSpace::Srgb), two);
        assert_eq!(mixed_in(fill("#102030"), ColorSpace::Oklab), fill("#102030"));
        let out = fill("radial(#ff4d8d, #1b1030)");
        let moved = centered(out, (Percent::new(25), Percent::new(20)));
        assert_eq!(moved.text(), "radial(#ff4d8d, #1b1030 at 25% 20%)");
        assert_eq!(center(moved), Some((Percent::new(25), Percent::new(20))));
        assert_eq!(
            shaped(moved, RadialShape::Ellipse).text(),
            "radial(#ff4d8d, #1b1030 at 25% 20% ellipse)"
        );
        assert_eq!(
            (centered(two, MIDDLE), shaped(two, RadialShape::Ellipse), center(two)),
            (two, two, None)
        );
        assert_eq!(
            (turn(two), turn(out), turn(fill("conic(#ff4d8d, #40c9ff from 45)"))),
            (Some(45), None, Some(45))
        );
    }

    #[test]
    fn a_grid_gets_more_points_and_they_move() {
        let grid = fill("mesh(2x2: #ff0000, #00ff00, #0000ff, #ffffff)");
        let more = with_sides(grid, 3, 3);
        let Some(Spread::Mesh(mesh)) = more.spread() else {
            panic!("a grid")
        };
        assert_eq!((mesh.sides(), mesh.colors().len()), ((3, 3), 9));
        // Its corners are the ones that it had.
        let corners = [0, 2, 6, 8].map(|nth| mesh.colors()[nth]);
        assert_eq!(corners.to_vec(), grid.colors());
        assert_eq!(with_sides(grid, 2, 2), grid);
        assert_eq!(with_sides(grid, 4, 2), grid, "no grid has so many");
        let pulled = with_point(grid, 3, (-20, 90));
        assert_eq!(pulled.text(), "mesh(2x2: #ff0000, #00ff00, #0000ff, #ffffff -20 +50)");
        assert_eq!(with_point(grid, 4, (1, 1)), grid);
        assert_eq!(
            mixed_in(pulled, ColorSpace::Oklch).text(),
            "mesh(2x2 oklch: #ff0000, #00ff00, #0000ff, #ffffff -20 +50)"
        );
        assert_eq!(pulled.with_color(1, Color::BLACK).colors()[1], Color::BLACK);
    }
}
