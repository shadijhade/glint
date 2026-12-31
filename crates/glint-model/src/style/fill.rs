//! What a part of the window is filled with: a color, one that goes to another, or several that go along a line, out of
//! a point, round one, or into each other across a grid.
//!
//! A fill of one color or of two is written as it always was (`#1b1030`, `#1b1030 to #ff4d8d at 90`), so a Glint from
//! before the others reads it. Those are written as a call, `oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135`, which an
//! older Glint doesn't read: a palette writes [`Fill::fallback`] beside one, for it.

use super::space::ColorSpace;
use super::{Color, choice};
use crate::english;
use crate::num::{nearest_f64, saturating_u8};
use crate::wallpaper::Percent;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use std::fmt::Write as _;

mod sampler;
#[cfg(test)]
mod tests;

pub use sampler::{DOTS, Sampler};

/// A color of a fill, and how far along the fill's way it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ColorStop {
    /// The color.
    pub color: Color,
    /// How far along the way it is.
    pub at: Percent,
}

/// The colors a fill goes through, in their order: two at the least, and [`Stops::MOST`] at the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Stops {
    /// How many there are.
    count: u8,
    /// They, and after them what no two fills are told apart by.
    all: [ColorStop; Self::MOST],
}

impl Stops {
    /// The most colors a fill goes through.
    pub const MOST: usize = 8;
    /// What is after the last of them.
    const NONE: ColorStop = ColorStop {
        color: Color::BLACK,
        at: Percent::NONE,
    };

    /// `stops` in their order, each no nearer the start than the one before it. `None` for fewer than two, and for more
    /// than [`Self::MOST`].
    #[must_use]
    pub fn new(stops: impl IntoIterator<Item = ColorStop>) -> Option<Self> {
        let mut all = [Self::NONE; Self::MOST];
        let (mut count, mut least) = (0_u8, Percent::NONE);
        let mut stops = stops.into_iter();
        for (slot, stop) in all.iter_mut().zip(stops.by_ref()) {
            least = stop.at.max(least);
            *slot = ColorStop {
                color: stop.color,
                at: least,
            };
            count += 1;
        }
        (count >= 2 && stops.next().is_none()).then_some(Self { count, all })
    }

    /// `colors`, each as far from the next as the others are.
    #[must_use]
    pub fn even(colors: &[Color]) -> Option<Self> {
        let last = colors.len().saturating_sub(1);
        Self::new(colors.iter().enumerate().map(|(nth, color)| ColorStop {
            color: *color,
            at: evenly(Percent::NONE, Percent::ALL, nth, last),
        }))
    }

    /// These with every color as `change` makes it.
    #[must_use]
    fn map(mut self, change: impl Fn(Color) -> Color) -> Self {
        for stop in self.all.iter_mut().take(usize::from(self.count)) {
            stop.color = change(stop.color);
        }
        self
    }

    /// The first of them and the last.
    fn ends(&self) -> (ColorStop, ColorStop) {
        let first = self.first().copied().unwrap_or(Self::NONE);
        (first, self.last().copied().unwrap_or(first))
    }

    /// Whether they are the two ends of a way and nothing else, as a fill of two colors has them.
    fn are_two_ends(&self) -> bool {
        let (first, last) = self.ends();
        self.count == 2 && first.at == Percent::NONE && last.at == Percent::ALL
    }

    /// They as a file has them: `#1b1030, #7a2060 45%, #ff4d8d`. One says how far along it is where that isn't what
    /// follows from the others: the first at the start, the last at the end, and the rest evenly between.
    fn text(&self) -> String {
        let last = self.len().saturating_sub(1);
        let (start, end) = self.ends();
        let place = |nth: usize| evenly(start.at, end.at, nth, last);
        let even = self.iter().enumerate().all(|(nth, stop)| stop.at == place(nth));
        let said = |(nth, stop): (usize, &ColorStop)| {
            let says = match nth {
                0 => stop.at != Percent::NONE,
                nth if nth == last => stop.at != Percent::ALL,
                _ => !even,
            };
            if says {
                format!("{} {}%", stop.color.hex(), stop.at.get())
            } else {
                stop.color.hex()
            }
        };
        self.iter().enumerate().map(said).collect::<Vec<_>>().join(", ")
    }
}

impl std::ops::Deref for Stops {
    type Target = [ColorStop];

    fn deref(&self) -> &[ColorStop] {
        self.all.get(..usize::from(self.count)).unwrap_or(&self.all)
    }
}

/// Where the `nth` of the stops from `from` to `to` is when they are evenly apart, and the last of them is the `last`.
fn evenly(from: Percent, to: Percent, nth: usize, last: usize) -> Percent {
    if last == 0 {
        return from;
    }
    let (from, to) = (f64::from(from.get()), f64::from(to.get()));
    let share = nearest_f64(nth.min(last)) / nearest_f64(last);
    Percent::new(saturating_u8((from + (to - from) * share).round()))
}

choice! {
    /// The shape of a fill that goes out of a point.
    RadialShape {
        /// A circle, whatever the shape of what is filled.
        Circle "circle" english!("Circle"),
        /// As wide and as high as what is filled.
        Ellipse "ellipse" english!("Ellipse"),
    } default Circle
}

/// Colors at the points of a grid, which run into each other across what is filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Mesh {
    /// How many rows of points there are, and how many points in each.
    rows: u8,
    columns: u8,
    /// The colors, row by row, and after them what no two are told apart by.
    colors: [Color; Self::MOST],
    /// How far each point is from its place in the grid, across and down, in percent of what is filled.
    moved: [(i8, i8); Self::MOST],
    /// What the colors between the points are.
    space: ColorSpace,
}

impl Mesh {
    /// The most points one has.
    pub const MOST: usize = 9;
    /// The fewest points a side has, and the most.
    pub const SIDES: std::ops::RangeInclusive<u8> = 2..=3;
    /// How far a point can be from its place in the grid, in percent of what is filled.
    pub const FAR: i8 = 50;

    /// `colors` at the points of a grid of so many `rows` and `columns`, row by row. `None` where a side has too few
    /// points or too many, or there isn't a color for each point.
    #[must_use]
    pub fn new(rows: u8, columns: u8, colors: &[Color], space: ColorSpace) -> Option<Self> {
        let points = usize::from(rows) * usize::from(columns);
        if !Self::SIDES.contains(&rows) || !Self::SIDES.contains(&columns) || colors.len() != points {
            return None;
        }
        let mut all = [Color::BLACK; Self::MOST];
        for (slot, color) in all.iter_mut().zip(colors) {
            *slot = *color;
        }
        Some(Self {
            rows,
            columns,
            colors: all,
            moved: [(0, 0); Self::MOST],
            space,
        })
    }

    /// This with its points as far from their places as `moved` says, each across and down. One that it says nothing of
    /// stays where it is.
    #[must_use]
    pub fn moved_by(mut self, moved: &[(i8, i8)]) -> Self {
        let far = |far: i8| far.clamp(-Self::FAR, Self::FAR);
        let points = self.len();
        for (slot, (across, down)) in self.moved.iter_mut().take(points).zip(moved) {
            *slot = (far(*across), far(*down));
        }
        self
    }

    /// How many points it has.
    const fn len(&self) -> usize {
        self.rows as usize * self.columns as usize
    }

    /// How many rows of points it has, and how many points are in each.
    #[must_use]
    pub const fn sides(&self) -> (u8, u8) {
        (self.rows, self.columns)
    }

    /// What the colors between its points are.
    #[must_use]
    pub const fn space(&self) -> ColorSpace {
        self.space
    }

    /// Its colors, row by row.
    #[must_use]
    pub fn colors(&self) -> &[Color] {
        self.colors.get(..self.len()).unwrap_or(&self.colors)
    }

    /// How far each point is from its place in the grid, across and down, in percent of what is filled.
    #[must_use]
    pub fn moved(&self) -> &[(i8, i8)] {
        self.moved.get(..self.len()).unwrap_or(&self.moved)
    }

    /// Each point: how far across and down what is filled it is, from 0 to 1 where nothing moved it, and its color.
    pub fn points(&self) -> impl Iterator<Item = (f64, f64, Color)> + '_ {
        let along = |nth: usize, of: u8| nearest_f64(nth) / f64::from(of.saturating_sub(1).max(1));
        let places = self.colors().iter().zip(self.moved()).enumerate();
        places.map(move |(nth, (color, (across, down)))| {
            let (row, column) = (nth / usize::from(self.columns), nth % usize::from(self.columns));
            let x = along(column, self.columns) + f64::from(*across) / 100.;
            let y = along(row, self.rows) + f64::from(*down) / 100.;
            (x, y, *color)
        })
    }

    /// This with every color as `change` makes it.
    #[must_use]
    fn map(mut self, change: impl Fn(Color) -> Color) -> Self {
        let points = self.len();
        for color in self.colors.iter_mut().take(points) {
            *color = change(*color);
        }
        self
    }

    /// The mesh that the inside of `mesh(…)` writes: `3x3: #…, #… +10 -5, …`.
    fn parse(inside: &str) -> Option<Self> {
        let (size, points) = inside.split_once(':')?;
        let mut size = size.split_whitespace();
        let (rows, columns) = size.next()?.split_once('x')?;
        let space = match size.next() {
            Some(name) => ColorSpace::named(name)?,
            None => ColorSpace::Oklab,
        };
        if size.next().is_some() {
            return None;
        }
        let (mut colors, mut moved) = (Vec::new(), Vec::new());
        for point in points.split(',') {
            let mut words = point.split_whitespace();
            colors.push(Color::parse(words.next()?)?);
            moved.push(match (words.next(), words.next(), words.next()) {
                (None, ..) => (0, 0),
                (Some(across), Some(down), None) => (across.parse().ok()?, down.parse().ok()?),
                _ => return None,
            });
        }
        let mesh = Self::new(rows.parse().ok()?, columns.parse().ok()?, &colors, space)?;
        Some(mesh.moved_by(&moved))
    }

    /// The mesh as [`Fill::parse`] reads it.
    fn text(&self) -> String {
        let mut text = format!("mesh({}x{}", self.rows, self.columns);
        if self.space != ColorSpace::Oklab {
            text.extend([" ", self.space.slot()]);
        }
        text.push(':');
        for (nth, (color, (across, down))) in self.colors().iter().zip(self.moved()).enumerate() {
            text.extend([if nth == 0 { " " } else { ", " }, &color.hex()]);
            if (*across, *down) != (0, 0) {
                // Writing to a String can't fail.
                let _ = write!(text, " {across:+} {down:+}");
            }
        }
        text.push(')');
        text
    }
}

/// The way a fill of more than two colors goes, or of two that an older Glint could not draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Spread {
    /// Along a line, the way [`Fill::angle`] says.
    Linear {
        /// The colors on the way.
        stops: Stops,
        /// What the colors between them are.
        space: ColorSpace,
    },
    /// Out of a point, to the corner that is the farthest from it.
    Radial {
        /// The colors on the way out.
        stops: Stops,
        /// Where the point is: how far across what is filled, and how far down.
        center: (Percent, Percent),
        /// Whether it is a circle everywhere.
        shape: RadialShape,
        /// What the colors between them are.
        space: ColorSpace,
    },
    /// Round a point, as the hand of a clock goes.
    Conic {
        /// The colors on the way round.
        stops: Stops,
        /// Where the point is.
        center: (Percent, Percent),
        /// Where the way round begins, in degrees round the clock: 0 is up.
        from: u16,
        /// What the colors between them are.
        space: ColorSpace,
    },
    /// Into each other across a grid.
    Mesh(Mesh),
}

/// A color, or one that goes to another across what it fills: `#1b1030`, `#1b1030 to #ff4d8d` or
/// `#1b1030 to #ff4d8d at 90` in a file. One of more colors, or that goes another way than along a line, is written as
/// [`Self::parse`] says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fill {
    /// The color, or the one it begins with.
    first: Color,
    /// The one it goes to.
    second: Option<Color>,
    /// The way it goes there, in degrees round the clock: 0 is up, 90 to the right and [`Self::DOWN`] down.
    angle: u16,
    /// How it goes there, where that is more than a line from the first to the second can say. The three above are
    /// then what is nearest to it of the fills that an older Glint draws.
    spread: Option<Spread>,
}

/// The middle of what is filled.
const MIDDLE: (Percent, Percent) = (Percent::new(50), Percent::new(50));

impl Fill {
    /// The way a fill goes that doesn't say.
    pub const DOWN: u16 = 180;
    /// The way a mesh is drawn by a Glint that has none: from its first corner to its last.
    const ACROSS: u16 = 135;

    /// One color.
    #[must_use]
    pub const fn plain(color: Color) -> Self {
        Self {
            first: color,
            second: None,
            angle: Self::DOWN,
            spread: None,
        }
    }

    /// From `first` to `second` along a line that goes the way `angle` says, as screens mix colors.
    #[must_use]
    pub const fn two(first: Color, second: Color, angle: u16) -> Self {
        Self {
            first,
            second: Some(second),
            angle: angle % 360,
            spread: None,
        }
    }

    /// Through `stops` along a line that goes the way `angle` says.
    #[must_use]
    pub fn linear(stops: Stops, angle: u16, space: ColorSpace) -> Self {
        let (first, last) = stops.ends();
        let two = Self::two(first.color, last.color, angle);
        // Two colors from end to end, mixed as screens do, are what a fill always was.
        if stops.are_two_ends() && space == ColorSpace::Srgb {
            return two;
        }
        Self {
            spread: Some(Spread::Linear { stops, space }),
            ..two
        }
    }

    /// Through `stops` out of the point `center`.
    #[must_use]
    pub fn radial(stops: Stops, center: (Percent, Percent), shape: RadialShape, space: ColorSpace) -> Self {
        let (first, last) = stops.ends();
        Self {
            spread: Some(Spread::Radial {
                stops,
                center,
                shape,
                space,
            }),
            ..Self::two(first.color, last.color, Self::DOWN)
        }
    }

    /// Through `stops` round the point `center`, beginning the way `from` says.
    #[must_use]
    pub fn conic(stops: Stops, center: (Percent, Percent), from: u16, space: ColorSpace) -> Self {
        let (first, last) = stops.ends();
        // Round a point the last color is often the first again: what is half way round tells more of it.
        let across = stops.get(stops.len() / 2).filter(|_| stops.len() > 2).unwrap_or(&last);
        Self {
            spread: Some(Spread::Conic {
                stops,
                center,
                from: from % 360,
                space,
            }),
            ..Self::two(first.color, across.color, Self::DOWN)
        }
    }

    /// The colors of `mesh`, into each other.
    #[must_use]
    pub fn mesh(mesh: Mesh) -> Self {
        let colors = mesh.colors();
        let first = colors.first().copied().unwrap_or(Color::BLACK);
        let last = colors.last().copied().unwrap_or(first);
        Self {
            spread: Some(Spread::Mesh(mesh)),
            ..Self::two(first, last, Self::ACROSS)
        }
    }

    /// The color, or the one it begins with.
    #[must_use]
    pub const fn first(self) -> Color {
        self.first
    }

    /// The color it goes to. `None` where it is one color.
    #[must_use]
    pub const fn second(self) -> Option<Color> {
        self.second
    }

    /// The way it goes from its first color to its second, in degrees round the clock: 0 is up and 90 to the right.
    #[must_use]
    pub const fn angle(self) -> u16 {
        self.angle
    }

    /// How it goes, where that is more than a line from its first color to its second.
    #[must_use]
    pub const fn spread(self) -> Option<Spread> {
        self.spread
    }

    /// Whether it is one color.
    #[must_use]
    pub const fn is_plain(self) -> bool {
        self.second.is_none() && self.spread.is_none()
    }

    /// Whether it is more than a Glint from before such fills draws: [`Self::fallback`] is what that one is given.
    #[must_use]
    pub const fn is_rich(self) -> bool {
        self.spread.is_some()
    }

    /// What is nearest to it of the fills that every Glint draws: its first color, or that to its last along a line.
    #[must_use]
    pub const fn fallback(self) -> Self {
        Self { spread: None, ..self }
    }

    /// This beginning with `color`.
    #[must_use]
    pub fn with_first(self, color: Color) -> Self {
        let mut nth = 0_usize;
        self.map_each(|own| {
            nth += 1;
            if nth == 1 { color } else { own }
        })
    }

    /// This going to `color`, or one color where there is none: its first.
    #[must_use]
    pub fn with_second(self, color: Option<Color>) -> Self {
        let Some(color) = color else {
            return Self::plain(self.first);
        };
        let last = self.colors().len();
        if self.spread.is_none() || last < 2 {
            return Self::two(self.first, color, self.angle);
        }
        let mut nth = 0_usize;
        self.map_each(|own| {
            nth += 1;
            if nth == last { color } else { own }
        })
    }

    /// This with `color` as the one of this number among those it names ([`Self::colors`]).
    #[must_use]
    pub fn with_color(self, nth: usize, color: Color) -> Self {
        let mut at = 0_usize;
        self.map_each(|own| {
            at += 1;
            if at == nth + 1 { color } else { own }
        })
    }

    /// This going the way `angle` says: along its line, or round its point from there.
    #[must_use]
    pub fn with_angle(self, angle: u16) -> Self {
        let angle = angle % 360;
        match self.spread {
            None | Some(Spread::Linear { .. }) => Self { angle, ..self },
            Some(Spread::Conic {
                stops, center, space, ..
            }) => Self::conic(stops, center, angle, space),
            Some(Spread::Radial { .. } | Spread::Mesh(_)) => self,
        }
    }

    /// The fill `text` writes. `None` for anything else.
    ///
    /// - `#1b1030`: one color.
    /// - `#1b1030 to #ff4d8d at 90`: from one to another, the way the angle says, [`Self::DOWN`] where it says none.
    /// - `oklch(#1b1030, #7a2060 45%, #ff4d8d) at 135`: through several, each as far along as it says, or evenly
    ///   apart. What it is called is what the colors between are ([`ColorSpace`]): `srgb`, `oklab` or `oklch`.
    /// - `radial(#ff4d8d, #1b1030 at 25% 20% ellipse in oklab)`: out of a point.
    /// - `conic(#ff4d8d, #40c9ff, #ff4d8d at 50% 50% from 45 in oklch)`: round one.
    /// - `mesh(3x3: #…, #… +10 -5, …)`: the colors at the points of a grid, row by row, each moved as far as it says.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let Some((name, rest)) = text.split_once('(') else {
            return Self::parse_two(text);
        };
        let (inside, after) = rest.rsplit_once(')')?;
        let (name, after) = (name.trim(), after.trim());
        if name == "mesh" {
            return Mesh::parse(inside).filter(|_| after.is_empty()).map(Self::mesh);
        }
        let said = Said::read(inside)?;
        match name {
            "radial" if after.is_empty() => Some(Self::radial(
                said.stops,
                said.center,
                said.shape,
                said.space.unwrap_or_default(),
            )),
            "conic" if after.is_empty() => Some(Self::conic(
                said.stops,
                said.center,
                said.from,
                said.space.unwrap_or_default(),
            )),
            "linear" | "srgb" | "oklab" | "oklch" => {
                let angle = match after {
                    "" => Self::DOWN,
                    after => angle_of(after.strip_prefix("at")?)?,
                };
                let space = ColorSpace::named(name).or(said.space).unwrap_or_default();
                Some(Self::linear(said.stops, angle, space))
            }
            _ => None,
        }
    }

    /// The fill of one color or of two that `text` writes.
    fn parse_two(text: &str) -> Option<Self> {
        let (colors, angle) = match text.split_once(" at ") {
            Some((colors, angle)) => (colors, angle_of(angle)?),
            None => (text, Self::DOWN),
        };
        Some(match colors.split_once(" to ") {
            Some((first, second)) => Self::two(Color::parse(first)?, Color::parse(second)?, angle),
            None => Self::plain(Color::parse(colors)?),
        })
    }

    /// The fill as [`Self::parse`] reads it.
    #[must_use]
    pub fn text(self) -> String {
        let place = |center: (Percent, Percent)| {
            if center == MIDDLE {
                String::new()
            } else {
                format!(" at {}% {}%", center.0.get(), center.1.get())
            }
        };
        let mixed = |space: ColorSpace| {
            if space == ColorSpace::default() {
                String::new()
            } else {
                format!(" in {}", space.slot())
            }
        };
        match self.spread {
            None => self.text_of_two(),
            Some(Spread::Linear { stops, space }) if self.angle == Self::DOWN => {
                format!("{}({})", space.slot(), stops.text())
            }
            Some(Spread::Linear { stops, space }) => {
                format!("{}({}) at {}", space.slot(), stops.text(), self.angle)
            }
            Some(Spread::Radial {
                stops,
                center,
                shape,
                space,
            }) => {
                let shape = if shape == RadialShape::Ellipse { " ellipse" } else { "" };
                format!("radial({}{}{shape}{})", stops.text(), place(center), mixed(space))
            }
            Some(Spread::Conic {
                stops,
                center,
                from,
                space,
            }) => {
                let from = if from == 0 {
                    String::new()
                } else {
                    format!(" from {from}")
                };
                format!("conic({}{}{from}{})", stops.text(), place(center), mixed(space))
            }
            Some(Spread::Mesh(mesh)) => mesh.text(),
        }
    }

    /// A fill of one color or of two, as a file always had it.
    fn text_of_two(self) -> String {
        let first = self.first.hex();
        match self.second {
            None => first,
            Some(second) if self.angle == Self::DOWN => format!("{first} to {}", second.hex()),
            Some(second) => format!("{first} to {} at {}", second.hex(), self.angle),
        }
    }

    /// The color it begins with and the one it ends with: the same, where it is one color.
    #[must_use]
    pub fn ends(self) -> (Color, Color) {
        (self.first, self.second.unwrap_or(self.first))
    }

    /// The color half way. A window is told by it.
    #[must_use]
    pub fn middle(self) -> Color {
        match self.spread {
            None => {
                let (first, second) = self.ends();
                first.toward(second, 0.5)
            }
            Some(Spread::Mesh(mesh)) => {
                let space = mesh.space.for_many();
                let all = mesh.colors().iter().map(|color| (space.parts(*color), 1.));
                space.color(sampler::weighed(all))
            }
            Some(
                Spread::Linear { stops, space }
                | Spread::Radial { stops, space, .. }
                | Spread::Conic { stops, space, .. },
            ) => sampler::Ramp::new(&stops, space).color(0.5),
        }
    }

    /// All its colors as `change` makes them.
    #[must_use]
    pub fn map(self, change: impl Fn(Color) -> Color) -> Self {
        Self {
            first: change(self.first),
            second: self.second.map(&change),
            angle: self.angle,
            spread: self.spread.map(|spread| match spread {
                Spread::Linear { stops, space } => Spread::Linear {
                    stops: stops.map(&change),
                    space,
                },
                Spread::Radial {
                    stops,
                    center,
                    shape,
                    space,
                } => Spread::Radial {
                    stops: stops.map(&change),
                    center,
                    shape,
                    space,
                },
                Spread::Conic {
                    stops,
                    center,
                    from,
                    space,
                } => Spread::Conic {
                    stops: stops.map(&change),
                    center,
                    from,
                    space,
                },
                Spread::Mesh(mesh) => Spread::Mesh(mesh.map(&change)),
            }),
        }
    }

    /// Its colors in their order, each as `change` makes it, which is asked for one after the other. What an older Glint
    /// draws of it follows from them again.
    fn map_each(self, mut change: impl FnMut(Color) -> Color) -> Self {
        let Some(spread) = self.spread else {
            let first = change(self.first);
            return Self {
                first,
                second: self.second.map(change),
                ..self
            };
        };
        let mut stops_of = |stops: Stops| {
            let changed = stops.iter().map(|stop| ColorStop {
                color: change(stop.color),
                at: stop.at,
            });
            Stops::new(changed.collect::<Vec<_>>()).unwrap_or(stops)
        };
        match spread {
            Spread::Linear { stops, space } => Self::linear(stops_of(stops), self.angle, space),
            Spread::Radial {
                stops,
                center,
                shape,
                space,
            } => Self::radial(stops_of(stops), center, shape, space),
            Spread::Conic {
                stops,
                center,
                from,
                space,
            } => Self::conic(stops_of(stops), center, from, space),
            Spread::Mesh(mesh) => {
                let colors: Vec<Color> = mesh.colors().iter().map(|color| change(*color)).collect();
                let changed = Mesh::new(mesh.rows, mesh.columns, &colors, mesh.space);
                Self::mesh(changed.map_or(mesh, |changed| changed.moved_by(mesh.moved())))
            }
        }
    }

    /// The colors it names, in their order.
    #[must_use]
    pub fn colors(self) -> Vec<Color> {
        match &self.spread {
            None => std::iter::once(self.first).chain(self.second).collect(),
            Some(Spread::Mesh(mesh)) => mesh.colors().to_vec(),
            Some(Spread::Linear { stops, .. } | Spread::Radial { stops, .. } | Spread::Conic { stops, .. }) => {
                stops.iter().map(|stop| stop.color).collect()
            }
        }
    }

    /// Every color that what is written on it has to be read on: the ones it names, and the ones half way between each
    /// two of them that are beside each other, which can be lighter or darker than both.
    #[must_use]
    pub fn extremes(self) -> Vec<Color> {
        let Some(spread) = &self.spread else {
            return self.colors();
        };
        let mut all = self.colors();
        match spread {
            Spread::Mesh(mesh) => {
                let (colors, columns) = (mesh.colors(), usize::from(mesh.columns));
                let space = mesh.space.for_many();
                for (nth, color) in colors.iter().enumerate() {
                    let beside = colors.get(nth + 1).filter(|_| (nth + 1) % columns != 0);
                    for other in [beside, colors.get(nth + columns)].into_iter().flatten() {
                        all.push(space.mix(*color, *other, 0.5));
                    }
                }
            }
            Spread::Linear { stops, space }
            | Spread::Radial { stops, space, .. }
            | Spread::Conic { stops, space, .. } => {
                let pairs = stops.iter().zip(stops.iter().skip(1));
                all.extend(pairs.map(|(one, next)| space.mix(one.color, next.color, 0.5)));
            }
        }
        all
    }

    /// How badly `color` reads on it at the worst (WCAG's contrast).
    #[must_use]
    pub fn contrast(self, color: Color) -> f64 {
        let each = self.extremes().into_iter().map(|ground| color.contrast(ground));
        each.fold(f64::INFINITY, f64::min)
    }

    /// Whether what is on it has to be light.
    #[must_use]
    pub fn is_dark(self) -> bool {
        self.contrast(Color::WHITE) >= self.contrast(Color::BLACK)
    }

    /// `color` where it reads on all of it at least as well as `least` asks, and else the nearest to it that does.
    /// Where none does, the better of white and black.
    #[must_use]
    pub fn readable(self, color: Color, least: f64) -> Color {
        color.readable_on_each(&self.extremes(), least)
    }

    /// It made ready to be asked for its color at many points of something `aspect` times as wide as it is high.
    #[must_use]
    pub fn sampler(self, aspect: f64) -> Sampler {
        Sampler::new(&self, aspect)
    }

    /// The fill that the object `said` describes, as a file can have one in place of a text:
    /// `{"kind": "mesh", "rows": 3, "cols": 3, "colors": […]}`, and so the other kinds, with `stops`, `angle`, `center`,
    /// `shape`, `from` and `space`.
    fn of_object(said: &Map<String, Value>) -> Option<Self> {
        let text = |key: &str| said.get(key).and_then(Value::as_str);
        let number = |value: &Value| value.as_u64().and_then(|number| u16::try_from(number).ok());
        let space = match text("space") {
            Some(name) => Some(ColorSpace::named(name)?),
            None => None,
        };
        let colors = |key: &str| {
            let all = said.get(key)?.as_array()?.iter();
            all.map(|color| Color::parse(color.as_str()?))
                .collect::<Option<Vec<_>>>()
        };
        let kind = text("kind")?;
        if kind == "mesh" {
            let side = |key: &str| {
                said.get(key)
                    .and_then(Value::as_u64)
                    .and_then(|side| u8::try_from(side).ok())
            };
            let mesh = Mesh::new(
                side("rows")?,
                side("cols")?,
                &colors("colors")?,
                space.unwrap_or(ColorSpace::Oklab),
            )?;
            let far = |value: &Value| value.as_i64().and_then(|far| i8::try_from(far).ok());
            let moved = said.get("warp").and_then(Value::as_array).map(|all| {
                let pair = |point: &Value| Some((far(point.get(0)?)?, far(point.get(1)?)?));
                all.iter().map(pair).collect::<Option<Vec<_>>>()
            });
            return Some(Self::mesh(match moved {
                Some(moved) => mesh.moved_by(&moved?),
                None => mesh,
            }));
        }
        let stops = said.get("stops")?.as_array()?.iter().map(|stop| match stop {
            Value::String(color) => Some((Color::parse(color)?, None)),
            Value::Object(stop) => {
                let at = match stop.get("at") {
                    Some(at) => Some(Percent::new(u8::try_from(at.as_u64()?).ok()?)),
                    None => None,
                };
                Some((Color::parse(stop.get("color")?.as_str()?)?, at))
            }
            _ => None,
        });
        let stops = placed(&stops.collect::<Option<Vec<_>>>()?)?;
        let share = |value: &Value| Some(Percent::new(u8::try_from(value.as_u64()?).ok()?));
        let center = match said.get("center") {
            Some(center) => (share(center.get(0)?)?, share(center.get(1)?)?),
            None => MIDDLE,
        };
        let angle = |key: &str, usual: u16| said.get(key).map_or(Some(usual), number);
        let space = space.unwrap_or_default();
        match kind {
            "linear" => Some(Self::linear(stops, angle("angle", Self::DOWN)? % 360, space)),
            "radial" => {
                let form = match text("shape") {
                    Some("ellipse") => RadialShape::Ellipse,
                    Some("circle") | None => RadialShape::Circle,
                    Some(_) => return None,
                };
                Some(Self::radial(stops, center, form, space))
            }
            "conic" => Some(Self::conic(stops, center, angle("from", 0)?, space)),
            _ => None,
        }
    }
}

/// What the inside of a call says: its colors, and after any of them where the point is, where the way round begins,
/// its shape and what the colors between are.
struct Said {
    stops: Stops,
    center: (Percent, Percent),
    shape: RadialShape,
    from: u16,
    space: Option<ColorSpace>,
}

impl Said {
    /// What `inside` says. `None` where it doesn't read.
    fn read(inside: &str) -> Option<Self> {
        // More than all of the way is all of it.
        let share = |word: &str| {
            let share = word.strip_suffix('%')?.parse::<u16>().ok()?;
            Some(Percent::new(u8::try_from(share).unwrap_or(u8::MAX)))
        };
        let mut said = Self {
            stops: Stops::even(&[Color::BLACK, Color::BLACK])?,
            center: MIDDLE,
            shape: RadialShape::Circle,
            from: 0,
            space: None,
        };
        let mut colors: Vec<(Color, Option<Percent>)> = Vec::new();
        for item in inside.split(',') {
            let mut words = item.split_whitespace();
            let (color, mut at) = (Color::parse(words.next()?)?, None);
            while let Some(word) = words.next() {
                match word {
                    "at" => said.center = (share(words.next()?)?, share(words.next()?)?),
                    "from" => said.from = angle_of(words.next()?)?,
                    "in" => said.space = Some(ColorSpace::named(words.next()?)?),
                    "circle" => said.shape = RadialShape::Circle,
                    "ellipse" => said.shape = RadialShape::Ellipse,
                    place => at = Some(share(place)?),
                }
            }
            colors.push((color, at));
        }
        said.stops = placed(&colors)?;
        Some(said)
    }
}

/// `colors` as the stops of a fill. One that doesn't say how far along it is, is at the start where it is the first, at
/// the end where it is the last, and else evenly between the ones beside it that say.
fn placed(colors: &[(Color, Option<Percent>)]) -> Option<Stops> {
    let last = colors.len().checked_sub(1)?;
    let said = |nth: usize| match colors.get(nth)? {
        (_, Some(at)) => Some(*at),
        (_, None) if nth == 0 => Some(Percent::NONE),
        (_, None) if nth == last => Some(Percent::ALL),
        (_, None) => None,
    };
    let stops = colors.iter().enumerate().map(|(nth, (color, _))| {
        let at = said(nth).unwrap_or_else(|| {
            // The nearest that say, before it and after it: the first and the last always do.
            let before = (0..nth).rev().find_map(|other| Some((other, said(other)?)));
            let after = (nth + 1..=last).find_map(|other| Some((other, said(other)?)));
            match (before, after) {
                (Some((from, start)), Some((to, end))) => evenly(start, end, nth - from, to - from),
                _ => Percent::NONE,
            }
        });
        ColorStop { color: *color, at }
    });
    Stops::new(stops.collect::<Vec<_>>())
}

/// The angle `text` writes, in degrees round the clock.
fn angle_of(text: &str) -> Option<u16> {
    Some(text.trim().trim_end_matches("deg").parse::<u16>().ok()? % 360)
}

impl From<Color> for Fill {
    fn from(color: Color) -> Self {
        Self::plain(color)
    }
}

impl Serialize for Fill {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text())
    }
}

impl<'de> Deserialize<'de> for Fill {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fill = match Value::deserialize(deserializer)? {
            Value::String(text) => Self::parse(&text),
            Value::Object(said) => Self::of_object(&said),
            _ => None,
        };
        fill.ok_or_else(|| {
            serde::de::Error::custom("not a fill: #rrggbb, #rrggbb to #rrggbb, or a call such as oklch(…)")
        })
    }
}
