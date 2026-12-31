//! The shapes that a drawing is made of by hand: lines from place to place, and what they are painted in. A drawing is
//! taken apart into these ([`super::Drawing::apart`]), and what is written of them reads as a drawing again.

use super::numbers::write;
use super::paint::{Flat, Named};
use crate::style::{Color, Role};
use crate::wallpaper::Percent;

/// A place in a drawing: how far right and how far down, in its own units.
pub type Spot = (f64, f64);

/// In how many straight lines a curve is gone along.
const LINES_IN_A_CURVE: u8 = 16;

/// One step along the lines of a shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    /// Straight to a place.
    Straight(Spot),
    /// Along a curve to the last of these. It leaves toward the first, and comes in from the second.
    Bent(Spot, Spot, Spot),
}

/// Lines that go on from each other.
#[derive(Debug, Clone, PartialEq)]
pub struct Loop {
    /// Where they begin.
    pub from: Spot,
    /// Where they go.
    pub ways: Vec<Way>,
    /// Whether the last one goes back to where they begin.
    pub is_closed: bool,
}

/// A color of a shape: one that stays what it is, or one that goes with what the drawing is worn by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dye {
    /// This one.
    Is(Color),
    /// One by its name.
    Named(Named),
}

/// What a shape is filled with, or what its line is drawn in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Paint {
    /// Its color.
    pub dye: Dye,
    /// How much of it there is.
    pub much: Percent,
}

/// How the ends of lines and their corners look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ends {
    /// As a round brush leaves them.
    #[default]
    Round,
    /// Cut off straight, and pointed at the corners.
    Flat,
}

/// A shape of a drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct Shape {
    /// Where it is. More than one place is for a shape that is there several times, as a stroke in a kaleidoscope is.
    /// Each has a loop or more: a ring has two.
    pub places: Vec<Vec<Loop>>,
    /// What it is filled with.
    pub fill: Option<Paint>,
    /// What its line is drawn in.
    pub line: Option<Paint>,
    /// How thick its line is.
    pub thick: f64,
    /// How its line ends.
    pub ends: Ends,
    /// Whether a loop in another one is a hole, whichever way round the two go.
    pub has_holes: bool,
    /// Whether its edges stay sharp, as those of pixels do.
    pub is_crisp: bool,
}

/// A box in a drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// Its left side.
    pub left: f64,
    /// Its top.
    pub top: f64,
    /// How wide it is.
    pub wide: f64,
    /// How high it is.
    pub high: f64,
}

impl Dye {
    /// The color of what the drawing is for: a kind of files, or a folder.
    pub const OWN: Self = Self::Named(Named::OWN);
    /// That one, lighter.
    pub const LIGHT: Self = Self::Named(Named::LIGHT);
    /// That one, darker.
    pub const DARK: Self = Self::Named(Named::DARK);

    /// The color of the window that `role` is.
    #[must_use]
    pub const fn of(role: Role) -> Self {
        Self::Named(Named::of(role))
    }

    /// The one that `text` is, as a drawing has it: `@accent`, `@color`, or `#rrggbb`.
    #[must_use]
    pub fn read(text: &str) -> Option<Self> {
        match text.strip_prefix('@') {
            Some(name) => Named::read(name).map(Self::Named),
            None => Color::parse(text).map(Self::Is),
        }
    }

    /// It as [`Self::read`] reads it.
    #[must_use]
    pub fn text(self) -> String {
        Flat::from(self).text()
    }

    /// The color it is where `own` is that of what the drawing is for, and `of` gives the window's.
    #[must_use]
    pub fn color(self, own: Color, of: impl Fn(Role) -> Color) -> Color {
        match self {
            Self::Is(color) => color,
            Self::Named(named) => named.color(own, &of),
        }
    }
}

impl From<Dye> for Flat {
    fn from(dye: Dye) -> Self {
        match dye {
            Dye::Is(color) => Self::Fixed(color, 1.),
            Dye::Named(named) => Self::Named(named),
        }
    }
}

impl From<Dye> for Paint {
    /// All of it.
    fn from(dye: Dye) -> Self {
        Self {
            dye,
            much: Percent::ALL,
        }
    }
}

impl Area {
    /// The one from one corner to the one across from it, whichever they are.
    #[must_use]
    pub fn between(one: Spot, other: Spot) -> Self {
        Self {
            left: one.0.min(other.0),
            top: one.1.min(other.1),
            wide: (one.0 - other.0).abs(),
            high: (one.1 - other.1).abs(),
        }
    }

    /// The smallest one that has all of `spots` in it. `None` of none.
    #[must_use]
    pub fn round(spots: impl IntoIterator<Item = Spot>) -> Option<Self> {
        let ends = spots.into_iter().fold(None, |ends: Option<(Spot, Spot)>, (x, y)| {
            let ((left, top), (right, bottom)) = ends.unwrap_or(((x, y), (x, y)));
            Some(((left.min(x), top.min(y)), (right.max(x), bottom.max(y))))
        });
        ends.map(|(first, last)| Self::between(first, last))
    }

    /// Its middle.
    #[must_use]
    pub fn middle(self) -> Spot {
        (self.left + self.wide / 2., self.top + self.high / 2.)
    }

    /// Its corner across from the upper left one.
    #[must_use]
    pub fn far(self) -> Spot {
        (self.left + self.wide, self.top + self.high)
    }

    /// It with this much more on every side.
    #[must_use]
    pub fn wider(self, by: f64) -> Self {
        Self {
            left: self.left - by,
            top: self.top - by,
            wide: self.wide + 2. * by,
            high: self.high + 2. * by,
        }
    }

    /// The line round it, whose corners are so far round, across and down. With all the room there is that is an oval.
    #[must_use]
    pub fn outline(self, (across, down): Spot) -> Loop {
        /// How far along the lines at a corner the places are that a curve there is bent by.
        const FAR: f64 = 0.552_284_75;
        let (right, bottom) = self.far();
        let (left, top) = (self.left, self.top);
        let (across, down) = (across.clamp(0., self.wide / 2.), down.clamp(0., self.high / 2.));
        let corners = [(right, top), (right, bottom), (left, bottom), (left, top)];
        if across <= 0. || down <= 0. {
            let ways = corners.iter().take(3).map(|corner| Way::Straight(*corner));
            return Loop {
                from: (left, top),
                ways: ways.collect(),
                is_closed: true,
            };
        }
        let (kept_across, kept_down) = (across * (1. - FAR), down * (1. - FAR));
        let (is_wide, is_high) = (self.wide > 2. * across, self.high > 2. * down);
        let mut ways = Vec::new();
        let mut side = |to: Spot, is_long: bool| ways.extend(is_long.then_some(Way::Straight(to)));
        side((right - across, top), is_wide);
        ways.push(Way::Bent(
            (right - kept_across, top),
            (right, top + kept_down),
            (right, top + down),
        ));
        let mut side = |to: Spot, is_long: bool| ways.extend(is_long.then_some(Way::Straight(to)));
        side((right, bottom - down), is_high);
        ways.push(Way::Bent(
            (right, bottom - kept_down),
            (right - kept_across, bottom),
            (right - across, bottom),
        ));
        let mut side = |to: Spot, is_long: bool| ways.extend(is_long.then_some(Way::Straight(to)));
        side((left + across, bottom), is_wide);
        ways.push(Way::Bent(
            (left + kept_across, bottom),
            (left, bottom - kept_down),
            (left, bottom - down),
        ));
        let mut side = |to: Spot, is_long: bool| ways.extend(is_long.then_some(Way::Straight(to)));
        side((left, top + down), is_high);
        ways.push(Way::Bent(
            (left, top + kept_down),
            (left + kept_across, top),
            (left + across, top),
        ));
        Loop {
            from: (left + across, top),
            ways,
            is_closed: true,
        }
    }

    /// Whether any of `other` is in it.
    #[must_use]
    pub fn meets(self, other: Self) -> bool {
        let ((right, bottom), (other_right, other_bottom)) = (self.far(), other.far());
        self.left < other_right && other.left < right && self.top < other_bottom && other.top < bottom
    }

    /// Where a place of it is in `to`, when it is drawn out to that.
    #[must_use]
    pub fn drawn_out(self, to: Self, (x, y): Spot) -> Spot {
        let along = |at: f64, start: f64, long: f64, to: f64, to_long: f64| {
            // A line that goes straight up has nothing to be drawn out across.
            let share = if long > 1e-9 { (at - start) / long } else { 0.5 };
            to + share * to_long
        };
        (
            along(x, self.left, self.wide, to.left, to.wide),
            along(y, self.top, self.high, to.top, to.high),
        )
    }
}

impl Way {
    /// Where it goes to.
    #[must_use]
    pub const fn to(self) -> Spot {
        match self {
            Self::Straight(to) | Self::Bent(_, _, to) => to,
        }
    }

    /// It with each of its places brought to where `bring` says.
    fn brought(self, bring: &impl Fn(Spot) -> Spot) -> Self {
        match self {
            Self::Straight(to) => Self::Straight(bring(to)),
            Self::Bent(first, second, to) => Self::Bent(bring(first), bring(second), bring(to)),
        }
    }
}

impl Loop {
    /// It with each of its places brought to where `bring` says.
    #[must_use]
    pub fn brought(&self, bring: &impl Fn(Spot) -> Spot) -> Self {
        Self {
            from: bring(self.from),
            ways: self.ways.iter().map(|way| way.brought(bring)).collect(),
            is_closed: self.is_closed,
        }
    }

    /// The places along it, near enough to each other that straight lines between them are what it is. Where it is
    /// closed the last one is where it begins.
    #[must_use]
    pub fn spots(&self) -> Vec<Spot> {
        let mut spots = vec![self.from];
        let mut at = self.from;
        for way in &self.ways {
            match *way {
                Way::Straight(to) => spots.push(to),
                Way::Bent(first, second, to) => spots.extend((1..=LINES_IN_A_CURVE).map(|line| {
                    let way = f64::from(line) / f64::from(LINES_IN_A_CURVE);
                    along((at, first, second, to), way)
                })),
            }
            at = way.to();
        }
        if self.is_closed && at != self.from {
            spots.push(self.from);
        }
        spots
    }

    /// Writes it as the data of a path, rounded to `places` after the point.
    fn write(&self, out: &mut String, round: f64) {
        let mut step = |letter: char, spots: &[Spot]| {
            out.push(letter);
            let numbers = spots.iter().flat_map(|(x, y)| [*x, *y]);
            for (at, number) in numbers.enumerate() {
                if at > 0 {
                    out.push(' ');
                }
                write(out, (number * round).round() / round);
            }
        };
        step('M', &[self.from]);
        for way in &self.ways {
            match *way {
                Way::Straight(to) => step('L', &[to]),
                Way::Bent(first, second, to) => step('C', &[first, second, to]),
            }
        }
        if self.is_closed {
            out.push('Z');
        }
    }
}

/// The place so much of the `way` along a curve: from 0, where it begins, to 1.
fn along((from, first, second, to): (Spot, Spot, Spot, Spot), way: f64) -> Spot {
    let left = 1. - way;
    let part = |from: f64, first: f64, second: f64, to: f64| {
        left * left * left * from + 3. * left * way * (left * first + way * second) + way * way * way * to
    };
    (
        part(from.0, first.0, second.0, to.0),
        part(from.1, first.1, second.1, to.1),
    )
}

/// How far `at` is from the line between `from` and `to`.
fn far_from((x, y): Spot, from: Spot, to: Spot) -> f64 {
    let (across, down) = (to.0 - from.0, to.1 - from.1);
    let long = across * across + down * down;
    let share = if long > 0. {
        (((x - from.0) * across + (y - from.1) * down) / long).clamp(0., 1.)
    } else {
        0.
    };
    (x - from.0 - share * across).hypot(y - from.1 - share * down)
}

/// How often the lines along `spots`, closed, go round `at`, and how often they are crossed on the way out from there.
fn rounds(spots: &[Spot], (x, y): Spot) -> (i32, i32) {
    let next = spots.iter().skip(1).chain(spots.first());
    let mut rounds = (0, 0);
    for (from, to) in spots.iter().zip(next) {
        if (from.1 <= y) == (to.1 <= y) {
            continue;
        }
        let crossed = from.0 + (y - from.1) / (to.1 - from.1) * (to.0 - from.0);
        if crossed > x {
            rounds.0 += if to.1 > from.1 { 1 } else { -1 };
            rounds.1 += 1;
        }
    }
    rounds
}

/// How much room there is inside of `spots`, with a sign for the way round that they go.
pub(super) fn room_in(spots: &[Spot]) -> f64 {
    let next = spots.iter().skip(1).chain(spots.first());
    let twice: f64 = spots
        .iter()
        .zip(next)
        .map(|(from, to)| from.0 * to.1 - to.0 * from.1)
        .sum();
    twice / 2.
}

impl Shape {
    /// One in one place, which is painted in nothing yet.
    #[must_use]
    pub fn new(loops: Vec<Loop>) -> Self {
        Self {
            places: vec![loops],
            fill: None,
            line: None,
            thick: 1.,
            ends: Ends::Round,
            has_holes: false,
            is_crisp: false,
        }
    }

    /// Whether it is painted as `other` is, wherever the two are.
    #[must_use]
    pub fn looks_like(&self, other: &Self) -> bool {
        let look = |shape: &Self| (shape.fill, shape.line, shape.ends, shape.has_holes, shape.is_crisp);
        look(self) == look(other) && (self.thick - other.thick).abs() < 1e-3
    }

    /// The box round it, without what its line takes outside of it.
    #[must_use]
    pub fn area(&self) -> Option<Area> {
        Area::round(self.places.iter().flatten().flat_map(Loop::spots))
    }

    /// It with each of its places brought to where `bring` says. Its line stays as thick as it is.
    #[must_use]
    pub fn brought(&self, bring: &impl Fn(Spot) -> Spot) -> Self {
        let place = |place: &Vec<Loop>| place.iter().map(|one| one.brought(bring)).collect();
        Self {
            places: self.places.iter().map(place).collect(),
            ..self.clone()
        }
    }

    /// How far its line goes out over its outline.
    #[must_use]
    pub fn reach(&self) -> f64 {
        if self.line.is_some() { self.thick / 2. } else { 0. }
    }

    /// Whether it is at `at`, or so `near` to it. One that isn't filled is only where its line is.
    #[must_use]
    pub fn is_at(&self, at: Spot, near: f64) -> bool {
        self.places.iter().any(|place| {
            let loops: Vec<Vec<Spot>> = place.iter().map(Loop::spots).collect();
            let inside = self.fill.is_some() && {
                let all = loops.iter().map(|spots| rounds(spots, at));
                let (round, crossed) = all.fold((0, 0), |all, one| (all.0 + one.0, all.1 + one.1));
                if self.has_holes { crossed % 2 != 0 } else { round != 0 }
            };
            let near = near.max(self.reach());
            inside
                || loops.iter().any(|spots| {
                    let next = spots.iter().skip(1);
                    spots
                        .iter()
                        .zip(next)
                        .any(|(from, to)| far_from(at, *from, *to) <= near)
                })
        })
    }

    /// Writes it as elements of an SVG, with numbers rounded so that `1 / round` is the least step of one.
    pub(in crate::style) fn write(&self, out: &mut String, round: f64) {
        let mut look = String::new();
        let mut says = |name: &str, value: &str| look.extend([" ", name, "=\"", value, "\""]);
        let share = |much: Percent| (much < Percent::ALL).then(|| short(f64::from(much.get()) / 100.));
        match self.fill {
            Some(paint) => {
                says("fill", &paint.dye.text());
                if let Some(share) = share(paint.much) {
                    says("fill-opacity", &share);
                }
            }
            None => says("fill", "none"),
        }
        if let Some(paint) = self.line {
            says("stroke", &paint.dye.text());
            if let Some(share) = share(paint.much) {
                says("stroke-opacity", &share);
            }
            says("stroke-width", &short((self.thick * round).round() / round));
            if self.ends == Ends::Round {
                says("stroke-linecap", "round");
                says("stroke-linejoin", "round");
            }
        }
        if self.has_holes {
            says("fill-rule", "evenodd");
        }
        if self.is_crisp {
            says("shape-rendering", "crispEdges");
        }
        let path = |out: &mut String, look: &str, place: &[Loop]| {
            out.extend(["<path", look, " d=\""]);
            for one in place {
                one.write(out, round);
            }
            out.push_str("\"/>");
        };
        if let [place] = &*self.places {
            path(out, &look, place);
            return;
        }
        out.extend(["<g", &look, ">"]);
        for place in &self.places {
            path(out, "", place);
        }
        out.push_str("</g>");
    }
}

/// `number` as it is written in a drawing.
pub(in crate::style) fn short(number: f64) -> String {
    let mut text = String::new();
    write(&mut text, number);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square from `from` to `to`, one way round or the other.
    fn square(from: f64, to: f64, turned: bool) -> Loop {
        let mut corners = [(to, from), (to, to), (from, to)];
        if turned {
            corners.reverse();
        }
        Loop {
            from: (from, from),
            ways: corners.map(Way::Straight).to_vec(),
            is_closed: true,
        }
    }

    #[test]
    fn a_shape_is_where_it_is_filled_and_where_its_line_is() {
        let red = Paint::from(Dye::Is(Color([255, 0, 0])));
        let mut shape = Shape::new(vec![square(0., 10., false)]);
        shape.line = Some(red);
        shape.thick = 2.;
        assert!(shape.is_at((0.9, 5.), 0.) && !shape.is_at((5., 5.), 0.) && shape.is_at((5., 5.), 5.));
        shape.fill = Some(red);
        assert!(shape.is_at((5., 5.), 0.) && !shape.is_at((11.5, 5.), 0.));
        assert_eq!(shape.area(), Some(Area::between((0., 0.), (10., 10.))));
        let moved = shape.brought(&|(x, y)| (x + 5., 2. * y));
        assert_eq!(moved.area(), Some(Area::between((5., 0.), (15., 20.))));
    }

    #[test]
    fn a_loop_in_another_is_a_hole_where_it_goes_the_other_way_round_or_where_the_shape_has_holes() {
        let ring = |turned: bool, has_holes: bool| {
            let mut shape = Shape::new(vec![square(0., 10., false), square(4., 6., turned)]);
            shape.fill = Some(Dye::OWN.into());
            shape.has_holes = has_holes;
            shape.is_at((5., 5.), 0.)
        };
        assert_eq!(
            [
                ring(false, false),
                ring(true, false),
                ring(false, true),
                ring(true, true)
            ],
            [true, false, false, false]
        );
        assert!((room_in(&square(0., 10., false).spots()) - 100.).abs() < 1e-9);
        assert!((room_in(&square(0., 10., true).spots()) + 100.).abs() < 1e-9);
    }

    #[test]
    fn a_curve_is_gone_along_in_short_lines_and_ends_where_it_ends() {
        let bent = Loop {
            from: (0., 0.),
            ways: vec![Way::Bent((0., 5.), (10., 5.), (10., 0.))],
            is_closed: false,
        };
        let spots = bent.spots();
        assert_eq!((spots.len(), spots.last()), (17, Some(&(10., 0.))));
        assert!((spots[8].0 - 5.).abs() < 1e-9 && (spots[8].1 - 3.75).abs() < 1e-9);
    }

    #[test]
    fn a_color_is_read_as_it_is_written() {
        for text in ["@accent", "@color", "@light", "@dark", "@folder-60", "#10fe07"] {
            assert_eq!(Dye::read(text).expect(text).text(), text);
        }
        assert_eq!((Dye::read("@nothing"), Dye::read("red")), (None, None));
        let of = |role: Role| if role == Role::Pink { Color::WHITE } else { Color::BLACK };
        assert_eq!(Dye::of(Role::Pink).color(Color::BLACK, of), Color::WHITE);
        assert_eq!(Dye::OWN.color(Color([1, 2, 3]), of), Color([1, 2, 3]));
    }
}
