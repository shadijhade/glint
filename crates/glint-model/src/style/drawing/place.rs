//! Where the parts of a drawing are put: transforms read and written anew, and what of the plane is shown.

use super::numbers::{FARTHEST, Length, Scan, degrees_in, listed, pixels_in, rounded, written};
use super::outline::Point;

/// A function of a transform with all of its numbers: `scale(2)` has two.
type Move = (&'static str, Vec<f64>);

/// The part of the plane that is shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct View {
    /// Its upper left corner.
    pub(super) corner: Point,
    /// How wide and how high it is.
    pub(super) size: Point,
}

impl View {
    /// The one a sign is drawn in.
    pub(super) const SIGN: Self = Self::sized(24., 24.);

    /// One from the start of the plane on, so wide and so high.
    pub(super) const fn sized(width: f64, height: f64) -> Self {
        Self {
            corner: (0., 0.),
            size: (width, height),
        }
    }

    /// The one a `viewBox` says.
    pub(super) fn read(text: &str) -> Option<Self> {
        let mut scan = Scan::new(text);
        let mut number = || scan.number().map(rounded);
        let view = Self {
            corner: (number()?, number()?),
            size: (number()?, number()?),
        };
        (scan.is_over() && view.size.0 > 0. && view.size.1 > 0.).then_some(view)
    }

    /// It as [`Self::read`] reads it.
    pub(super) fn text(self) -> String {
        listed(&[self.corner.0, self.corner.1, self.size.0, self.size.1])
    }

    /// What a length that goes neither across nor down is measured against, where it is a part of the whole.
    pub(super) fn diagonal(self) -> f64 {
        self.size.0.hypot(self.size.1) / 2_f64.sqrt()
    }

    /// What brings what this shows into a box with the corner `corner` and the size `size`, as large as it goes and in
    /// the middle of it. `fit` can say it otherwise, as [`fit`] writes it.
    pub(super) fn into_box(self, corner: Point, size: Point, fit: &str) -> Matrix {
        let (across, down) = (size.0 / self.size.0, size.1 / self.size.1);
        let (across, down) = match fit {
            "none" => (across, down),
            _ if fit.ends_with("slice") => (across.max(down), across.max(down)),
            _ => (across.min(down), across.min(down)),
        };
        let along = |least: &str, most: &str| match fit {
            _ if fit.contains(least) => 0.,
            _ if fit.contains(most) => 1.,
            _ => 0.5,
        };
        let left = corner.0 + (size.0 - self.size.0 * across) * along("xMin", "xMax") - self.corner.0 * across;
        let top = corner.1 + (size.1 - self.size.1 * down) * along("YMin", "YMax") - self.corner.1 * down;
        Matrix {
            right: (across, 0.),
            down: (0., down),
            start: (left, top),
        }
    }
}

/// How what a `viewBox` shows goes into its box, as `preserveAspectRatio` says it. Empty for the usual way.
pub(super) fn fit(text: &str) -> Option<String> {
    const SIDES: [&str; 10] = [
        "none", "xMinYMin", "xMidYMin", "xMaxYMin", "xMinYMid", "xMidYMid", "xMaxYMid", "xMinYMax", "xMidYMax",
        "xMaxYMax",
    ];
    let mut words = text.split_whitespace();
    let side = words.next()?;
    let side = SIDES.into_iter().find(|known| *known == side)?;
    match (side, words.next()) {
        ("xMidYMid", None | Some("meet")) => Some(String::new()),
        ("none", _) | (_, None | Some("meet")) => Some(side.to_owned()),
        (_, Some("slice")) => Some(format!("{side} slice")),
        _ => None,
    }
}

/// The transform `text` is, written anew. Empty when it moves nothing.
pub(super) fn transform(said: &str) -> Option<String> {
    moves(said).map(|moves| text(&moves))
}

/// The transform `text`, written so that it turns round `origin`. `None` when that takes it too far away.
pub(super) fn turned_round(text: &str, origin: Point) -> Option<String> {
    let mut matrix = Matrix::read(text);
    let moved = matrix.bring(origin);
    let start = matrix.start;
    // What moves the origin away moves everything back, but for how far the transform moves it by itself.
    matrix.start = (2. * start.0 + origin.0 - moved.0, 2. * start.1 + origin.1 - moved.1);
    matrix.text()
}

/// The point that `text` says a transform turns round, in a box with the corner `corner` and the size `size`.
pub(super) fn origin(text: &str, corner: Point, size: Point) -> Option<Point> {
    let mut words = text.split_whitespace();
    let (first, second) = (words.next()?, words.next().unwrap_or("center"));
    // The two can be the other way round when they are words.
    let down_first = matches!(first, "top" | "bottom") || matches!(second, "left" | "right");
    let (across, down) = if down_first { (second, first) } else { (first, second) };
    let along = |word: &str, whole: f64| match word {
        "left" | "top" => Some(0.),
        "center" => Some(whole / 2.),
        "right" | "bottom" => Some(whole),
        _ => Length::read(word).map(|length| length.within(whole)),
    };
    Some((corner.0 + along(across, size.0)?, corner.1 + along(down, size.1)?))
}

/// The functions of the transform `text`, in the names SVG has for them. `None` when it isn't one.
fn moves(text: &str) -> Option<Vec<Move>> {
    let mut scan = Scan::new(text);
    let mut moves = Vec::new();
    if text.trim() == "none" {
        return Some(moves);
    }
    while !scan.is_over() {
        scan.pass(',');
        let name = scan.word().to_ascii_lowercase();
        let mut numbers = Vec::new();
        if !scan.pass('(') {
            return None;
        }
        while !scan.pass(')') {
            numbers.push((scan.number()?, scan.unit()));
            if numbers.len() > 6 {
                return None;
            }
        }
        moves.push(one_move(&name, &numbers)?);
    }
    Some(moves)
}

/// The function called `name` with `numbers`, each of which has a unit or none.
fn one_move(name: &str, numbers: &[(f64, &str)]) -> Option<Move> {
    let plain = |(number, unit): (f64, &str)| unit.is_empty().then_some(number);
    let far = |(number, unit): (f64, &str)| Some(number * pixels_in(unit)?);
    let turn = |(number, unit): (f64, &str)| Some(number * degrees_in(unit)?);
    Some(match (name, numbers) {
        ("matrix", &[_, _, _, _, right, down]) => {
            let shape = numbers.iter().take(4).copied().map(plain);
            ("matrix", shape.chain([far(right), far(down)]).collect::<Option<_>>()?)
        }
        ("translate" | "translatex", &[x]) => ("translate", vec![far(x)?, 0.]),
        ("translatey", &[y]) => ("translate", vec![0., far(y)?]),
        ("translate", &[x, y]) => ("translate", vec![far(x)?, far(y)?]),
        ("scale", &[both]) => ("scale", vec![plain(both)?, plain(both)?]),
        ("scalex", &[x]) => ("scale", vec![plain(x)?, 1.]),
        ("scaley", &[y]) => ("scale", vec![1., plain(y)?]),
        ("scale", &[x, y]) => ("scale", vec![plain(x)?, plain(y)?]),
        ("rotate", &[angle]) => ("rotate", vec![turn(angle)?, 0., 0.]),
        ("rotate", &[angle, x, y]) => ("rotate", vec![turn(angle)?, far(x)?, far(y)?]),
        ("skewx", &[angle]) => ("skewX", vec![turn(angle)?]),
        ("skewy", &[angle]) => ("skewY", vec![turn(angle)?]),
        _ => return None,
    })
}

/// `moves` as they are written, without those that move nothing.
fn text(moves: &[Move]) -> String {
    let mut all = Vec::new();
    for (name, numbers) in moves {
        let numbers: Vec<String> = numbers.iter().copied().map(written).collect();
        let numbers: Vec<&str> = numbers.iter().map(String::as_str).collect();
        // A matrix that only moves is better said so.
        let (name, numbers) = match (*name, &*numbers) {
            ("matrix", ["1", "0", "0", "1", far @ ..]) => ("translate", far),
            (name, numbers) => (name, numbers),
        };
        let numbers = match (name, numbers) {
            ("translate", ["0", "0"]) | ("scale", ["1", "1"]) | ("rotate", ["0", ..]) | ("skewX" | "skewY", ["0"]) => {
                continue;
            }
            ("translate", [x, "0"]) => &[*x][..],
            ("scale", [x, y]) if x == y => &[*x][..],
            ("rotate", [angle, "0", "0"]) => &[*angle][..],
            (_, numbers) => numbers,
        };
        all.push(format!("{name}({})", numbers.join(" ")));
    }
    all.join(" ")
}

/// Where a transform brings each point.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Matrix {
    /// How far a step to the right brings a point.
    right: Point,
    /// How far a step down brings it.
    down: Point,
    /// Where the start of the plane is brought.
    start: Point,
}

impl Matrix {
    /// Everything stays where it is.
    pub(super) const STILL: Self = Self {
        right: (1., 0.),
        down: (0., 1.),
        start: (0., 0.),
    };

    /// The one that brings the start of the plane to `corner`, and everything with it.
    pub(super) const fn to(corner: Point) -> Self {
        Self {
            start: corner,
            ..Self::STILL
        }
    }

    /// The one of the transform `text`.
    pub(super) fn read(text: &str) -> Self {
        let moves = moves(text).unwrap_or_default();
        moves
            .iter()
            .fold(Self::STILL, |all, (name, numbers)| all.after(Self::of(name, numbers)))
    }

    /// The one of a function of a transform.
    fn of(name: &str, numbers: &[f64]) -> Self {
        let still = Self::STILL;
        match (name, numbers) {
            ("matrix", &[across, up, aslant, along, x, y]) => Self {
                right: (across, up),
                down: (aslant, along),
                start: (x, y),
            },
            ("translate", &[x, y]) => Self::to((x, y)),
            ("scale", &[x, y]) => Self {
                right: (x, 0.),
                down: (0., y),
                ..still
            },
            ("rotate", &[angle, x, y]) => {
                let (sin, cos) = angle.to_radians().sin_cos();
                Self {
                    right: (cos, sin),
                    down: (-sin, cos),
                    start: (x - cos * x + sin * y, y - sin * x - cos * y),
                }
            }
            ("skewX", &[angle]) => Self {
                down: (angle.to_radians().tan(), 1.),
                ..still
            },
            ("skewY", &[angle]) => Self {
                right: (1., angle.to_radians().tan()),
                ..still
            },
            _ => still,
        }
    }

    /// The transform that it is. `None` for one with a number that is too large to be written.
    pub(super) fn text(self) -> Option<String> {
        let Self { right, down, start } = self;
        let near = [right, down, start]
            .iter()
            .all(|(x, y)| x.abs().max(y.abs()) <= FARTHEST);
        let is_turned = rounded(right.1).abs().max(rounded(down.0).abs()) > 0.;
        near.then(|| {
            if is_turned {
                text(&[("matrix", vec![right.0, right.1, down.0, down.1, start.0, start.1])])
            } else {
                text(&[("translate", vec![start.0, start.1]), ("scale", vec![right.0, down.1])])
            }
        })
    }

    /// This one done to what `first` was done to.
    pub(super) fn after(self, first: Self) -> Self {
        let turned = Self {
            start: (0., 0.),
            ..self
        };
        Self {
            right: turned.bring(first.right),
            down: turned.bring(first.down),
            start: self.bring(first.start),
        }
    }

    /// How many times as long as it is it makes a line at most.
    pub(super) fn stretch(self) -> f64 {
        let Self { right, down, .. } = self;
        let turned = (right.0 + down.1).hypot(right.1 - down.0);
        let mirrored = (right.0 - down.1).hypot(right.1 + down.0);
        f64::midpoint(turned, mirrored)
    }

    /// How many times as long as it is it makes every line, whichever way that goes. `None` where some get longer than
    /// others.
    pub(super) fn scale(self) -> Option<f64> {
        let Self { right, down, .. } = self;
        let (long, other) = (right.0.hypot(right.1), down.0.hypot(down.1));
        let aslant = (right.0 * down.0 + right.1 * down.1).abs();
        ((long - other).abs() <= 1e-5 * long && aslant <= 1e-5 * long * long).then_some(long)
    }

    /// Where it brings a point.
    pub(super) fn bring(self, (x, y): Point) -> Point {
        let Self { right, down, start } = self;
        (right.0 * x + down.0 * y + start.0, right.1 * x + down.1 * y + start.1)
    }
}
