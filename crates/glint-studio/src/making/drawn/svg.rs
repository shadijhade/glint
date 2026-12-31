//! Writes drawings as SVG, in few letters: a theme has 64 KB of room for one, and Glint reads it anew each time.

use crate::making::js;

/// A place in a drawing: how far right it is, and how far down.
pub type Point = [f64; 2];

/// What is said of an element under one of the names that SVG has for it.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// As it is.
    Text(String),
    /// A number, which is written with three decimals at most.
    Number(f64),
    /// Nothing: it is left out.
    Unsaid,
}

impl From<f64> for Value {
    fn from(number: f64) -> Self {
        Self::Number(number)
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<&String> for Value {
    fn from(text: &String) -> Self {
        Self::Text(text.clone())
    }
}

impl<Of: Into<Self>> From<Option<Of>> for Value {
    fn from(value: Option<Of>) -> Self {
        value.map_or(Self::Unsaid, Into::into)
    }
}

/// What is said of an element, by the names that SVG has for it: `says!["cx": x, "fill": "@accent"]`. A value is a
/// text, a number, or an `Option` of one, which is left out where it is `None`.
#[macro_export]
macro_rules! says {
    ($($name:literal: $value:expr),* $(,)?) => {
        [$(($name, $crate::making::drawn::svg::Value::from($value))),*]
    };
}

/// `first` with all of `then` said too, as `{ ...first, ...then }` is in a script: what both say is said where
/// `first` says it, as `then` has it.
#[must_use]
pub fn both<'name>(first: &[(&'name str, Value)], then: &[(&'name str, Value)]) -> Vec<(&'name str, Value)> {
    let mut all = first.to_vec();
    for (name, value) in then {
        match all.iter_mut().find(|(said, _)| said == name) {
            Some(said) => said.1 = value.clone(),
            None => all.push((name, value.clone())),
        }
    }
    all
}

/// Writes the lines of a path. Each step goes on from where the last one ended, and all numbers have one decimal.
#[derive(Clone, Debug, Default)]
pub struct Pen {
    text: String,
    last: char,
    /// Whether the last number has a point: then a next one that begins with a point needs no space before it.
    has_point: bool,
    // Where the pen is and where its line began, in tenths. Nothing that is rounded adds up like this.
    x: f64,
    y: f64,
    start_x: f64,
    start_y: f64,
}

/// A pen with nothing written yet.
#[must_use]
pub fn pen() -> Pen {
    Pen::default()
}

impl Pen {
    /// All that is written so far. Empty where nothing is.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    fn number(&mut self, tenths: f64, is_first: bool) {
        let written = short(tenths / 10.0, 1);
        let is_apart = is_first || written.starts_with('-') || (self.has_point && written.starts_with('.'));
        if !is_apart {
            self.text.push(' ');
        }
        self.has_point = written.contains('.');
        self.text.push_str(&written);
    }

    fn step(&mut self, letter: char, numbers: &[f64]) {
        let is_new = letter != self.last;
        if is_new {
            self.text.push(letter);
        }
        for (at, tenths) in numbers.iter().enumerate() {
            self.number(*tenths, at == 0 && is_new);
        }
        self.last = if letter == 'm' { 'l' } else { letter };
    }

    fn to(&mut self, next_x: f64, next_y: f64) -> &mut Self {
        (self.x, self.y) = (next_x, next_y);
        self
    }

    /// Goes to a place without a line.
    pub fn move_to(&mut self, to_x: f64, to_y: f64) -> &mut Self {
        let (next_x, next_y) = (tenths(to_x), tenths(to_y));
        self.step('m', &[next_x - self.x, next_y - self.y]);
        (self.start_x, self.start_y) = (next_x, next_y);
        self.to(next_x, next_y)
    }

    /// A straight line to a place.
    #[expect(
        clippy::float_cmp,
        reason = "both are whole tenths: a line that ends where it began is none"
    )]
    pub fn line(&mut self, to_x: f64, to_y: f64) -> &mut Self {
        let (next_x, next_y) = (tenths(to_x), tenths(to_y));
        if next_x == self.x && next_y == self.y {
            return self;
        }
        if next_y == self.y {
            self.step('h', &[next_x - self.x]);
        } else if next_x == self.x {
            self.step('v', &[next_y - self.y]);
        } else {
            self.step('l', &[next_x - self.x, next_y - self.y]);
        }
        self.to(next_x, next_y)
    }

    /// A line that bends once, toward `by`.
    pub fn bend(&mut self, by: Point, to_x: f64, to_y: f64) -> &mut Self {
        let (next_x, next_y) = (tenths(to_x), tenths(to_y));
        let (x, y) = (self.x, self.y);
        self.step('q', &[tenths(by[0]) - x, tenths(by[1]) - y, next_x - x, next_y - y]);
        self.to(next_x, next_y)
    }

    /// A line that leaves toward `first` and comes in from `second`.
    pub fn curve(&mut self, first: Point, second: Point, to_x: f64, to_y: f64) -> &mut Self {
        let (next_x, next_y) = (tenths(to_x), tenths(to_y));
        let between = [first[0], first[1], second[0], second[1]].map(tenths);
        let (x, y) = (self.x, self.y);
        let numbers = [
            between[0] - x,
            between[1] - y,
            between[2] - x,
            between[3] - y,
            next_x - x,
            next_y - y,
        ];
        self.step('c', &numbers);
        self.to(next_x, next_y)
    }

    /// A part of a circle, the shorter way round unless `is_long`.
    pub fn arc(&mut self, radius: f64, to_x: f64, to_y: f64, is_clockwise: bool, is_long: bool) -> &mut Self {
        let (next_x, next_y) = (tenths(to_x), tenths(to_y));
        let wide = tenths(radius);
        let flag = |is_set: bool| if is_set { 10.0 } else { 0.0 };
        let numbers = [
            wide,
            wide,
            0.0,
            flag(is_long),
            flag(is_clockwise),
            next_x - self.x,
            next_y - self.y,
        ];
        self.step('a', &numbers);
        self.to(next_x, next_y)
    }

    /// Goes back to where the line began.
    pub fn close(&mut self) -> &mut Self {
        self.text.push('z');
        self.last = 'z';
        self.to(self.start_x, self.start_y)
    }

    /// A soft line along `points`, which only comes near those in the middle.
    pub fn soft(&mut self, points: &[Point], is_closed: bool) -> &mut Self {
        if points.len() < 3 {
            return self.straight(points, false);
        }
        let corners: Vec<Point> = points.iter().map(|[x, y]| [tenths(*x), tenths(*y)]).collect();
        let at = |nth: usize| corners[nth % corners.len()];
        let (first, second) = (at(0), at(1));
        let begin = if is_closed {
            [half(first[0] + second[0]), half(first[1] + second[1])]
        } else {
            first
        };
        self.move_to(begin[0] / 10.0, begin[1] / 10.0);
        // Each bend but the first goes on as smoothly as the last one ended, and that says where it bends to.
        let [mut bend_x, mut bend_y] = second;
        let count = if is_closed { corners.len() } else { corners.len() - 2 };
        for nth in 1..=count {
            let next = at(nth + 1);
            let is_end = !is_closed && nth == count;
            let end_x = if is_end { next[0] } else { half(bend_x + next[0]) };
            let end_y = if is_end { next[1] } else { half(bend_y + next[1]) };
            let (x, y) = (self.x, self.y);
            if nth == 1 {
                self.step('q', &[bend_x - x, bend_y - y, end_x - x, end_y - y]);
            } else {
                self.step('t', &[end_x - x, end_y - y]);
            }
            (bend_x, bend_y) = (2.0 * end_x - bend_x, 2.0 * end_y - bend_y);
            self.to(end_x, end_y);
        }
        if is_closed { self.close() } else { self }
    }

    /// Straight lines from each of the `points` to the next.
    pub fn straight(&mut self, points: &[Point], is_closed: bool) -> &mut Self {
        for (nth, [x, y]) in points.iter().enumerate() {
            if nth == 0 {
                self.move_to(*x, *y);
            } else {
                self.line(*x, *y);
            }
        }
        if is_closed { self.close() } else { self }
    }

    /// A whole circle round a place.
    pub fn circle(&mut self, x: f64, y: f64, radius: f64) -> &mut Self {
        self.move_to(x - radius, y)
            .arc(radius, x + radius, y, true, false)
            .arc(radius, x - radius, y, true, false)
            .close()
    }

    /// A dot as wide as the line, where that has round ends.
    pub fn dot(&mut self, x: f64, y: f64) -> &mut Self {
        self.move_to(x, y).line(x + 0.1, y)
    }
}

fn tenths(value: f64) -> f64 {
    js::round(value * 10.0)
}

fn half(value: f64) -> f64 {
    js::round(value / 2.0)
}

/// `value` as short as it can be written with so many `decimals`, which are four at most.
#[must_use]
pub fn short(value: f64, decimals: u32) -> String {
    let times = match decimals {
        0 => 1.0,
        1 => 10.0,
        2 => 100.0,
        3 => 1000.0,
        _ => 10_000.0,
    };
    // What is nearly nothing is 0 and not -0.
    let text = js::text(js::round(value * times) / times + 0.0);
    if let Some(rest) = text.strip_prefix("0.") {
        format!(".{rest}")
    } else if let Some(rest) = text.strip_prefix("-0.") {
        format!("-.{rest}")
    } else {
        text
    }
}

/// An element with what is `inside` of it.
#[must_use]
pub fn tag(name: &str, says: &[(&str, Value)], inside: &str) -> String {
    let said: String = says
        .iter()
        .map(|(key, value)| match value {
            Value::Text(text) => format!(" {key}='{text}'"),
            Value::Number(number) => format!(" {key}='{}'", short(*number, 3)),
            Value::Unsaid => String::new(),
        })
        .collect();
    if inside.is_empty() {
        format!("<{name}{said}/>")
    } else {
        format!("<{name}{said}>{inside}</{name}>")
    }
}

/// The shapes that `drawn` is, or nothing where it has none.
#[must_use]
pub fn path(drawn: &Pen, says: &[(&str, Value)]) -> String {
    if drawn.text().is_empty() {
        return String::new();
    }
    tag("path", &both(&says!["d": drawn.text()], says), "")
}

/// A color in a gradient: how far on the way it is, from 0 to 1, the color, and how much of it there is.
pub type Stop<'color> = (f64, &'color str, Option<f64>);

fn stops_of(stops: &[Stop]) -> String {
    stops
        .iter()
        .map(|(at, color, much)| {
            tag(
                "stop",
                &says!["offset": short(*at, 2), "stop-color": *color, "stop-opacity": *much],
                "",
            )
        })
        .collect()
}

/// The way from one color to another.
#[must_use]
pub fn blend<'color>(first: &'color str, second: &'color str) -> [Stop<'color>; 2] {
    [(0.0, first, None), (1.0, second, None)]
}

/// A gradient called `id` along the `way` from one place to another, or else from the top of each shape to its foot.
#[must_use]
pub fn graded(id: &str, stops: &[Stop], way: Option<(Point, Point)>) -> String {
    let way = match way {
        Some((from, to)) => {
            says!["x1": from[0], "y1": from[1], "x2": to[0], "y2": to[1], "gradientUnits": "userSpaceOnUse"].to_vec()
        }
        None => says!["x2": 0.0, "y2": 1.0].to_vec(),
    };
    tag("linearGradient", &both(&says!["id": id], &way), &stops_of(stops))
}

/// A gradient called `id` from the middle of a circle outward, or else from the middle of each shape.
#[must_use]
pub fn radiant(id: &str, stops: &[Stop], middle: Option<Point>, radius: Option<f64>) -> String {
    let place = match middle {
        Some(middle) => {
            says!["cx": middle[0], "cy": middle[1], "r": radius, "gradientUnits": "userSpaceOnUse"].to_vec()
        }
        None => Vec::new(),
    };
    tag("radialGradient", &both(&says!["id": id], &place), &stops_of(stops))
}

/// The light round something that shines, as a gradient called `id`: `much` in its middle, and none at its edge.
#[must_use]
pub fn glow(id: &str, color: &str, much: f64) -> String {
    radiant(
        id,
        &[
            (0.0, color, Some(much)),
            (0.3, color, Some(much * 0.4)),
            (1.0, color, Some(0.0)),
        ],
        None,
        None,
    )
}

/// A whole drawing, so wide and so high.
#[must_use]
pub fn drawing<Part: AsRef<str>>(wide: f64, high: f64, parts: &[Part]) -> String {
    let inside: String = parts.iter().map(AsRef::as_ref).collect();
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {} {}'>{inside}</svg>",
        js::text(wide),
        js::text(high)
    )
}
