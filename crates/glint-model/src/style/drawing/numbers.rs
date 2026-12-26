//! The numbers of a drawing: read as SVG and CSS write them, and written anew as short as they can be.

use crate::num::saturating_u64;
use std::fmt::Write as _;

/// How far from nothing a number can be. Nobody draws past that.
pub(super) const FARTHEST: f64 = 1e6;
/// The pixels in an inch, which the other units go by.
const INCH: f64 = 96.;
/// Past how many parts a number isn't written digit by digit: an integer holds every whole number up to there, and
/// they have the fifteen digits at most that a number keeps for certain.
const MOST_PARTS: f64 = 1e15;

/// A walk through a text of numbers with words and signs between them.
#[derive(Debug, Clone)]
pub(super) struct Scan<'a>(&'a str);

impl<'a> Scan<'a> {
    /// A walk through `text` from its start.
    pub(super) const fn new(text: &'a str) -> Self {
        Self(text)
    }

    /// Whether nothing but spaces is ahead.
    pub(super) fn is_over(&self) -> bool {
        self.0.trim_start().is_empty()
    }

    /// Goes past `sign` where it is next, with the spaces before it. Whether it was.
    pub(super) fn pass(&mut self, sign: char) -> bool {
        let after = self.0.trim_start().strip_prefix(sign);
        self.0 = after.unwrap_or(self.0);
        after.is_some()
    }

    /// The letter that is next, with the spaces before it.
    pub(super) fn letter(&mut self) -> Option<char> {
        let rest = self.0.trim_start();
        let letter = rest.chars().next().filter(char::is_ascii_alphabetic)?;
        self.0 = rest.strip_prefix(letter)?;
        Some(letter)
    }

    /// The word that is next, with the spaces before it. Empty where there is none.
    pub(super) fn word(&mut self) -> &'a str {
        self.0 = self.0.trim_start();
        self.unit()
    }

    /// The unit of the number that was just read. Empty for one without.
    pub(super) fn unit(&mut self) -> &'a str {
        let in_unit = |c: char| c.is_ascii_alphabetic() || c == '%';
        let end = self.0.find(|c: char| !in_unit(c)).unwrap_or(self.0.len());
        let (unit, rest) = self.0.split_at(end);
        self.0 = rest;
        unit
    }

    /// The number that is next, with a comma before it or none. `None` where there is none, and for one that is past
    /// [`FARTHEST`].
    pub(super) fn number(&mut self) -> Option<f64> {
        self.pass(',');
        let text = self.0.trim_start();
        let (number, rest) = text.split_at(number_end(text)?);
        self.0 = rest;
        number.parse().ok().filter(|number: &f64| number.abs() <= FARTHEST)
    }

    /// The flag that is next, with a comma before it or none: a digit that the next number can follow at once.
    pub(super) fn flag(&mut self) -> Option<bool> {
        self.pass(',');
        if self.pass('0') {
            Some(false)
        } else {
            self.pass('1').then_some(true)
        }
    }
}

/// Where the number ends that `text` starts with. `None` when it starts with none.
fn number_end(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let is = |at: usize, any: &[u8]| bytes.get(at).is_some_and(|byte| any.contains(byte));
    let digits = |from: usize| bytes.iter().skip(from).take_while(|byte| byte.is_ascii_digit()).count();
    let start = usize::from(is(0, b"+-"));
    let whole = digits(start);
    let mut end = start + whole;
    let mut fraction = 0;
    if is(end, b".") {
        fraction = digits(end + 1);
        end += 1 + fraction;
    }
    if whole + fraction == 0 {
        return None;
    }
    if is(end, b"eE") {
        let power = end + 1 + usize::from(is(end + 1, b"+-"));
        // Without a digit it is the start of a unit: `2em`.
        if digits(power) > 0 {
            end = power + digits(power);
        }
    }
    Some(end)
}

/// `number` in parts of one, how many of them make one, and how many digits that puts after the point: a whole number
/// of parts, so that it has seven digits, and no more than seven after the point. More can't be seen in any drawing.
fn in_parts(number: f64) -> (f64, f64, usize) {
    let (mut places, mut after) = (1e7, 7);
    let mut left = number.abs();
    while left >= 1. && places > 1. {
        left /= 10.;
        places /= 10.;
        after -= 1;
    }
    ((number * places).round(), places, after)
}

/// `number` with seven digits, and no more than seven after the point.
pub(super) fn rounded(number: f64) -> f64 {
    let (parts, places, _) = in_parts(number);
    let number = parts / places;
    // Nothing has no sign.
    if number == 0. { 0. } else { number }
}

/// Writes `number` after `text`: rounded, and without the zero before the point. A path has thousands of them, so
/// none gets a text of its own on the way, and its digits are those of its parts: the shortest text that reads back
/// as the number, which is what a number is written as by itself.
pub(super) fn write(text: &mut String, number: f64) {
    let (parts, places, after) = in_parts(number);
    if parts.is_nan() || parts.abs() >= MOST_PARTS {
        let _ = write!(text, "{}", rounded(number));
        return;
    }
    let (all, places) = (saturating_u64(parts.abs()), saturating_u64(places));
    let (whole, part) = (all / places, all % places);
    if parts < 0. && all > 0 {
        text.push('-');
    }
    if whole > 0 || part == 0 {
        digits(text, whole, 1);
    }
    if part > 0 {
        text.push('.');
        digits(text, part, after);
        // Zeros at the end say nothing.
        while text.ends_with('0') {
            text.pop();
        }
    }
}

/// Writes the digits of `number` after `text`, with zeros before them where it has fewer than `least`.
fn digits(text: &mut String, mut number: u64, least: usize) {
    // A number of this kind has twenty at most.
    let mut all = [b'0'; 20];
    let mut count = 0;
    for digit in all.iter_mut().rev() {
        if number == 0 && count >= least {
            break;
        }
        *digit = b'0' + u8::try_from(number % 10).unwrap_or_default();
        number /= 10;
        count += 1;
    }
    text.extend(all.iter().skip(all.len() - count).map(|digit| char::from(*digit)));
}

/// `number` as it is written.
pub(super) fn written(number: f64) -> String {
    let mut text = String::new();
    write(&mut text, number);
    text
}

/// `numbers` as they are written, with a space between them.
pub(super) fn listed(numbers: &[f64]) -> String {
    let mut all = String::new();
    for (at, number) in numbers.iter().enumerate() {
        if at > 0 {
            all.push(' ');
        }
        write(&mut all, *number);
    }
    all
}

/// How long something is, or how far away.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Length {
    /// So many pixels.
    Pixels(f64),
    /// So many hundredths of what it is in.
    Percent(f64),
}

impl Length {
    /// The length `text` says.
    pub(super) fn read(text: &str) -> Option<Self> {
        let mut scan = Scan::new(text);
        let (number, unit) = (scan.number()?, scan.unit());
        let length = match unit {
            "%" => Self::Percent(number),
            _ => Self::Pixels(number * pixels_in(unit)?),
        };
        (scan.is_over() && length.number().abs() <= FARTHEST).then_some(length)
    }

    /// Its number, of pixels or of hundredths.
    const fn number(self) -> f64 {
        match self {
            Self::Pixels(number) | Self::Percent(number) => number,
        }
    }

    /// It in pixels, in something that is `whole` of them long.
    pub(super) fn within(self, whole: f64) -> f64 {
        match self {
            Self::Pixels(pixels) => pixels,
            Self::Percent(hundredths) => hundredths / 100. * whole,
        }
    }

    /// It as [`Self::read`] reads it.
    pub(super) fn text(self) -> String {
        match self {
            Self::Pixels(pixels) => written(pixels),
            Self::Percent(hundredths) => format!("{}%", written(hundredths)),
        }
    }
}

/// The pixels in one of `unit`. `None` for what is no unit, and for one that goes by a font.
pub(super) fn pixels_in(unit: &str) -> Option<f64> {
    let units = [
        ("", 1.),
        ("px", 1.),
        ("pt", INCH / 72.),
        ("pc", INCH / 6.),
        ("mm", INCH / 25.4),
        ("cm", INCH / 2.54),
        ("in", INCH),
        ("q", INCH / 101.6),
    ];
    amount_in(unit, &units)
}

/// The degrees in one of `unit`. `None` for what isn't one of a turn.
pub(super) fn degrees_in(unit: &str) -> Option<f64> {
    let units = [
        ("", 1.),
        ("deg", 1.),
        ("grad", 0.9),
        ("rad", 1_f64.to_degrees()),
        ("turn", 360.),
    ];
    amount_in(unit, &units)
}

/// What `units` has for `unit`, in any case.
fn amount_in(unit: &str, units: &[(&str, f64)]) -> Option<f64> {
    let known = units.iter().find(|(name, _)| name.eq_ignore_ascii_case(unit));
    known.map(|(_, amount)| *amount)
}

/// How much of a whole `text` says, from 0 to 1: `.5`, or `50%`.
pub(super) fn share(text: &str) -> Option<f64> {
    match Length::read(text)? {
        Length::Pixels(share) => Some(share.clamp(0., 1.)),
        Length::Percent(hundredths) => Some((hundredths / 100.).clamp(0., 1.)),
    }
}
