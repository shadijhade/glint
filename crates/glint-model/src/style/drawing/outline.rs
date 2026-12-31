//! The lines a drawing is made of: path data read and written anew, and gone along to measure it.

use super::numbers::{Scan, listed, write};
use super::shape::{Loop, Way};
use crate::num::saturating_u8;
use std::f64::consts::{FRAC_PI_2, TAU};

/// A place in a drawing: how far right and how far down.
pub(super) type Point = (f64, f64);

/// One step of a path: its letter, and the numbers that go with it. Those it doesn't take are 0, and a flag is 0 or 1.
pub(super) type Step = (char, [f64; 7]);

/// How many straight lines a curve is measured in.
const LINES_IN_A_CURVE: u8 = 16;

/// The box round some points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Bounds {
    /// How far left and how far up they go.
    least: Point,
    /// How far right and how far down they go.
    most: Point,
}

impl Bounds {
    /// The one round no point at all.
    pub(super) const NOTHING: Self = Self {
        least: (f64::INFINITY, f64::INFINITY),
        most: (f64::NEG_INFINITY, f64::NEG_INFINITY),
    };

    /// Grows until `point` is in it.
    pub(super) const fn take(&mut self, point: Point) {
        self.least = (self.least.0.min(point.0), self.least.1.min(point.1));
        self.most = (self.most.0.max(point.0), self.most.1.max(point.1));
    }

    /// Its upper left corner and its size. `None` for the one round no point.
    pub(super) fn sized(self) -> Option<(Point, Point)> {
        let size = (self.most.0 - self.least.0, self.most.1 - self.least.1);
        (size.0 >= 0. && size.1 >= 0.).then_some((self.least, size))
    }

    /// How long the longer of its sides is.
    pub(super) fn longest(self) -> f64 {
        self.sized().map_or(0., |(_, (width, height))| width.max(height))
    }

    /// Its four corners. `None` for the one round no point.
    pub(super) fn corners(self) -> Option<[Point; 4]> {
        let ((left, top), (width, height)) = self.sized()?;
        let (right, bottom) = (left + width, top + height);
        Some([(left, top), (right, top), (right, bottom), (left, bottom)])
    }
}

/// How many numbers a step takes, by its small letter. `None` for what is no letter of a path.
const fn taken(kind: char) -> Option<usize> {
    match kind {
        'z' => Some(0),
        'h' | 'v' => Some(1),
        'm' | 'l' | 't' => Some(2),
        's' | 'q' => Some(4),
        'c' => Some(6),
        'a' => Some(7),
        _ => None,
    }
}

/// Whether a step with this letter goes along a curve.
pub(super) const fn bends(letter: char) -> bool {
    matches!(letter.to_ascii_lowercase(), 'c' | 's' | 'q' | 't' | 'a')
}

/// Whether the number at `at` of a step is a flag: an arc has two.
const fn is_flag(kind: char, at: usize) -> bool {
    kind == 'a' && matches!(at, 3 | 4)
}

/// The letter of the step after one with `letter`, when it is written without its own.
const fn implied(letter: char) -> Option<char> {
    match letter {
        'M' => Some('L'),
        'm' => Some('l'),
        'Z' | 'z' => None,
        _ => Some(letter),
    }
}

/// The steps of path data, up to the first thing in it that is none. As SVG has it, what is before a mistake is drawn.
pub(super) fn steps(data: &str) -> impl Iterator<Item = Step> {
    let mut scan = Scan::new(data);
    let mut next = None;
    let mut begun = false;
    std::iter::from_fn(move || {
        let letter = scan.letter().or(next)?;
        let kind = letter.to_ascii_lowercase();
        if !begun && kind != 'm' {
            return None;
        }
        let mut numbers = [0.; 7];
        for (at, number) in numbers.iter_mut().enumerate().take(taken(kind)?) {
            *number = if is_flag(kind, at) {
                f64::from(u8::from(scan.flag()?))
            } else {
                scan.number()?
            };
        }
        begun = true;
        next = implied(letter);
        Some((letter, numbers))
    })
}

/// Path data on its way out, with a letter or a space only where it couldn't be told otherwise what is meant.
#[derive(Debug, Default)]
struct Pen {
    /// What is written.
    text: String,
    /// The letter the next step can go without.
    implied: Option<char>,
    /// What a number can follow the last thing written with, and no space between them.
    joins: &'static [u8],
    /// Whether anything can follow it so.
    free: bool,
}

impl Pen {
    /// Writes a step.
    fn step(&mut self, (letter, numbers): Step) {
        if self.implied != Some(letter) {
            self.text.push(letter);
            self.free = true;
        }
        self.implied = implied(letter);
        let kind = letter.to_ascii_lowercase();
        for (at, number) in numbers.iter().enumerate().take(taken(kind).unwrap_or_default()) {
            self.number(*number);
            // A flag is one digit: whatever is next can stand right after it.
            self.free = is_flag(kind, at);
        }
    }

    /// Writes a number.
    fn number(&mut self, number: f64) {
        let start = self.text.len();
        write(&mut self.text, number);
        let written = self.text.as_bytes().get(start..).unwrap_or_default();
        let joined = written.first().is_some_and(|first| self.joins.contains(first));
        self.joins = if written.contains(&b'.') { b"-." } else { b"-" };
        if !self.free && !joined {
            self.text.insert(start, ' ');
        }
    }
}

/// The path data `text` has, written anew. `None` when it draws nothing.
pub(super) fn path(text: &str) -> Option<String> {
    // What is written is about as long as what is read: it grows once.
    let mut pen = Pen {
        text: String::with_capacity(text.len()),
        ..Pen::default()
    };
    let mut draws = false;
    for step in steps(text) {
        draws |= !step.0.eq_ignore_ascii_case(&'m');
        pen.step(step);
    }
    draws.then_some(pen.text)
}

/// The corners `text` lists, written anew, up to the first thing in it that is none. `None` for fewer than two.
pub(super) fn corners(text: &str) -> Option<String> {
    let mut scan = Scan::new(text);
    let mut all = Vec::new();
    while let Some(x) = scan.number()
        && let Some(y) = scan.number()
    {
        all.extend([x, y]);
    }
    (all.len() >= 4).then(|| listed(&all))
}

/// Goes along a path and tells `see` of each point it comes to, and whether it draws a line there from the one before.
/// A curve goes by in short straight lines.
pub(super) fn walk(steps: impl IntoIterator<Item = Step>, mut see: impl FnMut(Point, bool)) {
    let mut at = (0., 0.);
    let mut start = at;
    // Where the last curve came in from, by its kind: one that goes on smoothly goes on from there.
    let mut bend: Option<(char, Point)> = None;
    for (letter, numbers) in steps {
        let kind = letter.to_ascii_lowercase();
        let (left, top) = if letter.is_ascii_lowercase() { at } else { (0., 0.) };
        let pair = |first: usize| (left + numbers[first], top + numbers[first + 1]);
        let smooth = |kind: char| match bend {
            Some((last, (x, y))) if last == kind => (2. * at.0 - x, 2. * at.1 - y),
            _ => at,
        };
        let (to, bends) = match kind {
            'z' => (start, None),
            'h' => ((left + numbers[0], at.1), None),
            'v' => ((at.0, top + numbers[0]), None),
            'c' => (pair(4), Some((pair(0), pair(2)))),
            's' => (pair(2), Some((smooth('c'), pair(0)))),
            'q' => (pair(2), Some((pair(0), pair(0)))),
            't' => (pair(0), Some((smooth('q'), smooth('q')))),
            'a' => (pair(5), None),
            _ => (pair(0), None),
        };
        bend = bends.map(|(_, last)| (if matches!(kind, 'q' | 't') { 'q' } else { 'c' }, last));
        match (kind, bends) {
            ('m', _) => {
                start = to;
                see(to, false);
            }
            ('a', _) => arc(at, numbers, to).for_each(|point| see(point, true)),
            (_, Some(bends)) => curve(at, bends, to, matches!(kind, 'q' | 't')).for_each(|point| see(point, true)),
            _ => see(to, true),
        }
        at = to;
    }
}

/// The points along the curve from `from` to `to`, which leaves the one toward the first of `bends` and comes to the
/// other from the second. Where it is `simple` the two are one, and it is a curve with a single bend.
fn curve(from: Point, bends: (Point, Point), to: Point, simple: bool) -> impl Iterator<Item = Point> {
    let along = move |start: f64, first: f64, second: f64, end: f64, way: f64| {
        let left = 1. - way;
        if simple {
            left * left * start + 2. * left * way * first + way * way * end
        } else {
            let bent = 3. * left * way * (left * first + way * second);
            left * left * left * start + bent + way * way * way * end
        }
    };
    let (first, second) = bends;
    ways().map(move |way| {
        let x = along(from.0, first.0, second.0, to.0, way);
        (x, along(from.1, first.1, second.1, to.1, way))
    })
}

/// The points along the arc from `from` to `to`, whose `numbers` are those of [`Arc::of`].
fn arc(from: Point, numbers: [f64; 7], to: Point) -> impl Iterator<Item = Point> {
    let arc = Arc::of(from, numbers, to);
    ways().map(move |way| arc.map_or(to, |arc| arc.at(way)))
}

/// A part of an ellipse that is gone along.
#[derive(Debug, Clone, Copy)]
struct Arc {
    /// How wide and how high the ellipse is, from its middle on.
    sides: Point,
    /// The sine and the cosine of how far it is turned.
    turned: (f64, f64),
    /// Its middle, on a sheet that is stretched so that the ellipse is a circle.
    middle: Point,
    /// How large that circle is.
    radius: f64,
    /// The angle it begins at, and how far it goes round from there.
    angles: (f64, f64),
}

impl Arc {
    /// The one from `from` to `to`, `numbers` being its two radii, how far it is turned, and its flags: whether it is
    /// the longer way round, and whether it goes round the clock. `None` for a straight line, which one without a radius
    /// is, and for nothing, which one between a point and itself is.
    fn of(from: Point, numbers: [f64; 7], to: Point) -> Option<Self> {
        let [wide, high, turned, longer, clockwise, ..] = numbers;
        let (wide, high) = (wide.abs(), high.abs());
        let (sin, cos) = turned.to_radians().sin_cos();
        // On a sheet that is stretched so that the ellipse is a circle, with its radius for 1.
        let stretched = |(x, y): Point| ((cos * x + sin * y) / wide, (cos * y - sin * x) / high);
        let (start, end) = (stretched(from), stretched(to));
        let half = ((end.0 - start.0) / 2., (end.1 - start.1) / 2.);
        let reach = half.0.hypot(half.1);
        if !(wide > 0. && high > 0. && reach > 0.) {
            return None;
        }
        // One that is too small to reach from the one point to the other grows until it does.
        let radius = reach.max(1.);
        let aside = ((radius - reach) * (radius + reach)).sqrt() / reach;
        let aside = if (longer > 0.) == (clockwise > 0.) {
            -aside
        } else {
            aside
        };
        let middle = (start.0 + half.0 - aside * half.1, start.1 + half.1 + aside * half.0);
        let angle = |(x, y): Point| (y - middle.1).atan2(x - middle.0);
        let first = angle(start);
        let turn = (angle(end) - first).rem_euclid(TAU);
        let turn = if clockwise > 0. { turn } else { turn - TAU };
        Some(Self {
            sides: (wide, high),
            turned: (sin, cos),
            middle,
            radius,
            angles: (first, turn),
        })
    }

    /// The point on the ellipse at an angle, with so much more of the way that it goes there: 0 for the point itself.
    fn point(self, angle: f64, more: f64) -> Point {
        let (sine, cosine) = angle.sin_cos();
        let (sin, cos) = self.turned;
        let x = (self.middle.0 + self.radius * (cosine - more * sine)) * self.sides.0;
        let y = (self.middle.1 + self.radius * (sine + more * cosine)) * self.sides.1;
        (cos * x - sin * y, sin * x + cos * y)
    }

    /// The point so much of the `way` along it, from 0 to 1.
    fn at(self, way: f64) -> Point {
        self.point(self.angles.0 + self.angles.1 * way, 0.)
    }

    /// It in curves, none longer than a quarter of the way round, which is as near as nobody could tell.
    fn bends(self) -> impl Iterator<Item = [Point; 3]> {
        let (first, turn) = self.angles;
        let count = saturating_u8((turn.abs() / FRAC_PI_2 - 1e-9).ceil()).max(1);
        let part = turn / f64::from(count);
        // How far the places are along the lines that a curve leaves by and comes in by.
        let far = 4. / 3. * (part / 4.).tan();
        (0..count).map(move |nth| {
            let from = first + part * f64::from(nth);
            let to = from + part;
            [self.point(from, far), self.point(to, -far), self.point(to, 0.)]
        })
    }
}

/// The lines of a path as they are gone along, each loop by itself, in nothing but straight lines and curves of two
/// bends.
pub(super) fn loops(steps: impl IntoIterator<Item = Step>) -> Vec<Loop> {
    let mut all: Vec<Loop> = Vec::new();
    let mut at = (0., 0.);
    let mut start = at;
    // Where the last curve came in from, by its kind.
    let mut bend: Option<(char, Point)> = None;
    // Whether the lines go on from the last loop there is.
    let mut goes_on = false;
    for (letter, numbers) in steps {
        let kind = letter.to_ascii_lowercase();
        let (left, top) = if letter.is_ascii_lowercase() { at } else { (0., 0.) };
        let pair = |first: usize| (left + numbers[first], top + numbers[first + 1]);
        let smooth = |kind: char| match bend {
            Some((last, (x, y))) if last == kind => (2. * at.0 - x, 2. * at.1 - y),
            _ => at,
        };
        // A curve with one bend is one with two that are two thirds of the way to it.
        let simple = |bend: Point, to: Point| {
            let toward = |from: Point| {
                (
                    from.0 + (bend.0 - from.0) * 2. / 3.,
                    from.1 + (bend.1 - from.1) * 2. / 3.,
                )
            };
            Way::Bent(toward(at), toward(to), to)
        };
        if kind == 'm' {
            (at, start) = (pair(0), pair(0));
            (bend, goes_on) = (None, false);
            continue;
        }
        if kind == 'z' {
            if let Some(last) = all.last_mut().filter(|_| goes_on) {
                last.is_closed = true;
            }
            at = start;
            (bend, goes_on) = (None, false);
            continue;
        }
        let (ways, next) = match kind {
            'h' => (vec![Way::Straight((left + numbers[0], at.1))], None),
            'v' => (vec![Way::Straight((at.0, top + numbers[0]))], None),
            'c' => (vec![Way::Bent(pair(0), pair(2), pair(4))], Some(('c', pair(2)))),
            's' => (vec![Way::Bent(smooth('c'), pair(0), pair(2))], Some(('c', pair(0)))),
            'q' => (vec![simple(pair(0), pair(2))], Some(('q', pair(0)))),
            't' => (vec![simple(smooth('q'), pair(0))], Some(('q', smooth('q')))),
            'a' => match Arc::of(at, numbers, pair(5)) {
                Some(arc) => {
                    let bends = arc.bends().map(|[first, second, to]| Way::Bent(first, second, to));
                    (bends.collect(), None)
                }
                None => (vec![Way::Straight(pair(5))], None),
            },
            _ => (vec![Way::Straight(pair(0))], None),
        };
        if !std::mem::replace(&mut goes_on, true) {
            all.push(Loop {
                from: at,
                ways: Vec::new(),
                is_closed: false,
            });
        }
        at = ways.last().map_or(at, |way| way.to());
        bend = next;
        if let Some(last) = all.last_mut() {
            last.ways.extend(ways);
        }
    }
    all
}

/// How far along a curve each of the lines ends that it is measured in, from more than 0 to 1.
fn ways() -> impl Iterator<Item = f64> {
    (1..=LINES_IN_A_CURVE).map(|line| f64::from(line) / f64::from(LINES_IN_A_CURVE))
}

/// How long the lines of a path are together.
pub(super) fn length(steps: impl IntoIterator<Item = Step>) -> f64 {
    let mut last = (0., 0.);
    let mut length = 0.;
    walk(steps, |to, drawn| {
        if drawn {
            length += (to.0 - last.0).hypot(to.1 - last.1);
        }
        last = to;
    });
    length
}
