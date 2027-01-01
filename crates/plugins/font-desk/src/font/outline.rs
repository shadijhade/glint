//! The drawing of a glyph: lines and curves in the units of its font, in which up is more.

/// A step of a drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    /// The pen goes there without a line.
    Move(Point),
    /// A line to there.
    Line(Point),
    /// A curve to the second one, which bends towards the first.
    Quad(Point, Point),
    /// A curve to the third one, which bends towards the two others.
    Cubic(Point, Point, Point),
    /// Back to where it began.
    Close,
}

/// A place in a drawing.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    /// How far to the right.
    pub x: f64,
    /// How far up.
    pub y: f64,
}

/// The place that is so far to the right and up.
#[must_use]
pub const fn at(x: f64, y: f64) -> Point {
    Point { x, y }
}

impl Point {
    /// What is in the middle of this and the `other`.
    fn middle(self, other: Self) -> Self {
        at(f64::midpoint(self.x, other.x), f64::midpoint(self.y, other.y))
    }
}

/// How far a drawing goes to each side.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Bounds {
    /// Its left.
    pub left: f64,
    /// Its lowest.
    pub low: f64,
    /// Its right.
    pub right: f64,
    /// Its highest.
    pub high: f64,
}

impl Bounds {
    /// Those of these `steps`, with the places that their curves bend towards.
    #[must_use]
    pub fn of(steps: &[Step]) -> Self {
        let mut bounds: Option<Self> = None;
        let mut include = |point: Point| {
            let now = bounds.get_or_insert(Self {
                left: point.x,
                low: point.y,
                right: point.x,
                high: point.y,
            });
            now.left = now.left.min(point.x);
            now.low = now.low.min(point.y);
            now.right = now.right.max(point.x);
            now.high = now.high.max(point.y);
        };
        for step in steps {
            match *step {
                Step::Move(to) | Step::Line(to) => include(to),
                Step::Quad(bend, to) => [bend, to].into_iter().for_each(&mut include),
                Step::Cubic(one, other, to) => [one, other, to].into_iter().for_each(&mut include),
                Step::Close => {}
            }
        }
        bounds.unwrap_or_default()
    }

    /// How wide it is.
    #[must_use]
    pub fn width(&self) -> f64 {
        self.right - self.left
    }

    /// How high it is.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.high - self.low
    }
}

/// The drawing of a glyph.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outline {
    /// How far it goes, as the font says it where it does.
    pub bounds: Bounds,
    /// What it is made of. A space has nothing.
    pub steps: Vec<Step>,
}

impl Outline {
    /// Whether anything of it is seen.
    #[must_use]
    pub fn is_drawn(&self) -> bool {
        !self.steps.is_empty()
    }
}

/// A place on a line of TrueType's, and whether the line goes through it or only bends towards it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Knot {
    /// Where it is.
    pub at: Point,
    /// Whether the line goes through it.
    pub is_on: bool,
}

/// The steps of TrueType's closed lines. Between two places that a line only bends towards it goes through their middle,
/// which the font doesn't say.
#[must_use]
pub fn steps_of(lines: &[Vec<Knot>]) -> Vec<Step> {
    let mut steps = Vec::new();
    for line in lines {
        let (Some(first), Some(last)) = (line.first(), line.last()) else {
            continue;
        };
        // It begins with a place that it goes through: the first one, the last one, or what is between them.
        let (start, from, count) = if first.is_on {
            (first.at, 1, line.len() - 1)
        } else if last.is_on {
            (last.at, 0, line.len() - 1)
        } else {
            (last.at.middle(first.at), 0, line.len())
        };
        steps.push(Step::Move(start));
        let knot = |nth: usize| line.get((from + nth) % line.len()).filter(|_| nth < count);
        let mut nth = 0;
        while let Some(knot_here) = knot(nth) {
            nth += 1;
            if knot_here.is_on {
                steps.push(Step::Line(knot_here.at));
                continue;
            }
            let to = match knot(nth) {
                Some(next) if next.is_on => {
                    nth += 1;
                    next.at
                }
                Some(next) => knot_here.at.middle(next.at),
                None => start,
            };
            steps.push(Step::Quad(knot_here.at, to));
        }
        steps.push(Step::Close);
    }
    steps
}

/// How a part of a glyph is put into it: made larger, turned, and moved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Put {
    /// What of x and of y goes to x, and the same for y.
    pub turn: [f64; 4],
    /// How far it is moved then.
    pub by: Point,
}

impl Put {
    /// Where `point` is after that.
    fn point(&self, point: Point) -> Point {
        let [a, b, c, d] = self.turn;
        at(
            a * point.x + c * point.y + self.by.x,
            b * point.x + d * point.y + self.by.y,
        )
    }

    /// The `step` after that.
    #[must_use]
    pub fn step(&self, step: Step) -> Step {
        match step {
            Step::Move(to) => Step::Move(self.point(to)),
            Step::Line(to) => Step::Line(self.point(to)),
            Step::Quad(bend, to) => Step::Quad(self.point(bend), self.point(to)),
            Step::Cubic(one, other, to) => Step::Cubic(self.point(one), self.point(other), self.point(to)),
            Step::Close => Step::Close,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(x: f64, y: f64) -> Knot {
        Knot {
            at: at(x, y),
            is_on: true,
        }
    }

    fn off(x: f64, y: f64) -> Knot {
        Knot {
            at: at(x, y),
            is_on: false,
        }
    }

    #[test]
    fn a_line_goes_through_the_middle_of_two_places_that_it_bends_towards() {
        let lines = [
            vec![on(0.0, 0.0), off(10.0, 0.0), off(10.0, 20.0), on(0.0, 20.0)],
            vec![off(0.0, 0.0), on(4.0, 0.0), off(4.0, 4.0), on(0.0, 4.0)],
            vec![off(0.0, 0.0), off(8.0, 0.0)],
            vec![],
        ];
        assert_eq!(
            steps_of(&lines),
            [
                Step::Move(at(0.0, 0.0)),
                Step::Quad(at(10.0, 0.0), at(10.0, 10.0)),
                Step::Quad(at(10.0, 20.0), at(0.0, 20.0)),
                Step::Close,
                Step::Move(at(0.0, 4.0)),
                Step::Quad(at(0.0, 0.0), at(4.0, 0.0)),
                Step::Quad(at(4.0, 4.0), at(0.0, 4.0)),
                Step::Close,
                Step::Move(at(4.0, 0.0)),
                Step::Quad(at(0.0, 0.0), at(4.0, 0.0)),
                Step::Quad(at(8.0, 0.0), at(4.0, 0.0)),
                Step::Close,
            ]
        );
    }

    #[test]
    fn a_drawing_goes_as_far_as_what_its_curves_bend_towards() {
        let steps = [
            Step::Move(at(1.0, 2.0)),
            Step::Quad(at(9.0, -3.0), at(4.0, 5.0)),
            Step::Close,
        ];
        let bounds = Bounds::of(&steps);
        assert_eq!(
            (bounds.left, bounds.low, bounds.right, bounds.high),
            (1.0, -3.0, 9.0, 5.0)
        );
        assert_eq!(Bounds::of(&[Step::Close]), Bounds::default());
        let put = Put {
            turn: [0.0, 2.0, -2.0, 0.0],
            by: at(10.0, 0.0),
        };
        assert_eq!(put.step(Step::Line(at(1.0, 3.0))), Step::Line(at(4.0, 2.0)));
    }
}
