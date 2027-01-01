//! How SQL takes a value of one kind for another, as `SQLite` does it.

use crate::data::bytes::utf8_from;
use crate::data::long::{whole_from, whole_from_wide};
use crate::data::numbers::rounded;
use crate::data::table::{Affinity, Collation};
use crate::data::values::{Cell, compare, number_in};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::sync::Arc;

/// A number that a value counts as.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Number {
    /// A whole one, which can have more than 64 bits in some files.
    Whole(i128),
    /// A real one.
    Real(f64),
}

impl Number {
    /// The nearest real one.
    #[must_use]
    pub fn real(self) -> f64 {
        match self {
            Self::Whole(number) => i64::try_from(number).map_or_else(|_| number_in(&number.to_string()), nearest_f64),
            Self::Real(number) => number,
        }
    }

    /// The number as a value.
    #[must_use]
    pub fn cell(self) -> Cell {
        match self {
            Self::Whole(number) => whole_from_wide(number),
            Self::Real(number) => Cell::real(number),
        }
    }
}

/// The spaces that SQL passes over before and behind a number.
const fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

/// The text from its first sign on that isn't a space.
fn without_space(text: &str) -> &str {
    let count = text.bytes().take_while(|byte| is_space(*byte)).count();
    text.get(count..).unwrap_or_default()
}

/// How many bytes a number has that the text begins with, and whether it is a whole one.
fn number_length(text: &str) -> (usize, bool) {
    let bytes = text.as_bytes();
    let digits = |from: usize| {
        bytes
            .get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    };
    let begin = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let whole = digits(begin);
    let mut end = begin + whole;
    let mut is_whole = true;
    if bytes.get(end) == Some(&b'.') {
        let behind = digits(end + 1);
        if whole + behind > 0 {
            end += 1 + behind;
            is_whole = false;
        }
    }
    if end == begin {
        return (0, true);
    }
    if let Some(b'e' | b'E') = bytes.get(end) {
        let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let count = digits(end + 1 + sign);
        if count > 0 {
            return (end + 1 + sign + count, false);
        }
    }
    (end, is_whole)
}

/// Whether a text is a number, perhaps with spaces around it.
fn is_number(text: &str) -> bool {
    let text = without_space(text);
    let (length, _) = number_length(text);
    length > 0 && text.bytes().skip(length).all(is_space)
}

/// Whether it is a whole one.
fn is_whole(text: &str) -> bool {
    let text = without_space(text);
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let count = digits.bytes().take_while(u8::is_ascii_digit).count();
    count > 0 && digits.bytes().skip(count).all(is_space)
}

/// The number that a text begins with, or else 0.
fn number_in_text(text: &str) -> Number {
    let text = without_space(text);
    let (length, is_whole) = number_length(text);
    let written = text.get(..length).unwrap_or_default();
    if is_whole {
        if length == 0 {
            return Number::Whole(0);
        }
        if let Ok(number) = written.parse::<i64>() {
            return Number::Whole(number.into());
        }
    }
    Number::Real(number_in(written))
}

/// The number that a value counts as. That of a text is the one it begins with, or else 0.
pub fn number_of(cell: &Cell) -> Done<Number> {
    Ok(match cell {
        Cell::Whole(number) => Number::Whole((*number).into()),
        Cell::Real(number) => Number::Real(*number),
        Cell::Bool(is) => Number::Whole(i128::from(*is)),
        Cell::Decimal(written) => Number::Real(number_in(written)),
        Cell::Long(digits) => digits
            .parse()
            .map_or_else(|_| Number::Real(number_in(digits)), Number::Whole),
        Cell::Text(text) | Cell::Json(text) => number_in_text(text),
        Cell::Bytes(bytes) => number_in_text(&utf8_from(bytes)?),
        Cell::Nothing => Number::Whole(0),
    })
}

/// The real number that a value counts as.
pub fn real_of(cell: &Cell) -> Done<f64> {
    match cell {
        Cell::Real(number) => Ok(*number),
        other => number_of(other).map(Number::real),
    }
}

/// The whole number that a value counts as: what follows the point is cut off, and so is what goes beyond 64 bits. Only one
/// that is whole already can have more.
pub fn integer_of(cell: &Cell) -> Done<i128> {
    let cut = |number: f64| -> i128 {
        #[expect(clippy::cast_possible_truncation, reason = "what goes beyond 64 bits is cut off")]
        i128::from(number as i64)
    };
    let in_text = |text: &str| -> i128 {
        let text = without_space(text);
        let begin = usize::from(text.starts_with(['+', '-']));
        let count = text.bytes().skip(begin).take_while(u8::is_ascii_digit).count();
        let digits = text.get(..begin + count).filter(|_| count > 0).unwrap_or("0");
        let limit = || if digits.starts_with('-') { i64::MIN } else { i64::MAX };
        digits.parse::<i64>().unwrap_or_else(|_| limit()).into()
    };
    Ok(match cell {
        Cell::Whole(number) => (*number).into(),
        Cell::Real(number) => cut(*number),
        Cell::Decimal(written) => cut(number_in(written)),
        Cell::Text(text) | Cell::Json(text) => in_text(text),
        Cell::Bytes(bytes) => in_text(&utf8_from(bytes)?),
        Cell::Long(digits) => {
            let limit = || if digits.starts_with('-') { i128::MIN } else { i128::MAX };
            digits.parse().unwrap_or_else(|_| limit())
        }
        Cell::Bool(_) | Cell::Nothing => i128::from(matches!(cell, Cell::Bool(true))),
    })
}

/// Whether a condition holds. Where nobody knows, there is no answer.
pub fn is_true(cell: &Cell) -> Done<Option<bool>> {
    Ok(match cell {
        Cell::Nothing => None,
        Cell::Whole(number) => Some(*number != 0),
        Cell::Long(_) => Some(true),
        other => Some(real_of(other)? != 0.0),
    })
}

/// The text that a value counts as. That of nothing is empty.
pub fn text_of(cell: &Cell) -> Done<Cow<'_, str>> {
    Ok(match cell {
        Cell::Nothing => Cow::Borrowed(""),
        Cell::Text(text) | Cell::Json(text) | Cell::Decimal(text) | Cell::Long(text) => Cow::Borrowed(text),
        Cell::Bool(is) => Cow::Borrowed(if *is { "1" } else { "0" }),
        Cell::Whole(number) => Cow::Owned(number.to_string()),
        Cell::Real(number) => Cow::Owned(real_text(*number)),
        Cell::Bytes(bytes) => Cow::Owned(utf8_from(bytes)?.to_string()),
    })
}

/// The same as a value.
pub fn as_text(cell: &Cell) -> Done<Cell> {
    Ok(match cell {
        Cell::Text(text) | Cell::Json(text) | Cell::Decimal(text) | Cell::Long(text) => Cell::Text(Arc::clone(text)),
        Cell::Bytes(bytes) => Cell::Text(utf8_from(bytes)?),
        other => Cell::text(&*text_of(other)?),
    })
}

/// A number with 15 digits and a point, as `SQLite` writes it: 0.1 + 0.2 is "0.3", and 3 is "3.0".
#[must_use]
pub fn real_text(number: f64) -> String {
    /// How many digits it has.
    const DIGITS: usize = 15;
    if number.is_infinite() {
        return if number > 0.0 { "Inf" } else { "-Inf" }.into();
    }
    let sign = if number < 0.0 { "-" } else { "" };
    let (digits, power) = rounded(number.abs(), DIGITS - 1);
    let with_point = |before: &str, behind: &str| {
        let behind = behind.trim_end_matches('0');
        format!("{sign}{before}.{}", if behind.is_empty() { "0" } else { behind })
    };
    let cut = |at: usize| digits.split_at_checked(at).unwrap_or((&digits, ""));
    match usize::try_from(power) {
        Ok(power) if power < DIGITS => {
            let (before, behind) = cut(power + 1);
            with_point(before, behind)
        }
        Err(_) if power >= -4 => {
            let zeros = "0".repeat(usize::try_from(-power - 1).unwrap_or(0));
            with_point("0", &format!("{zeros}{digits}"))
        }
        _ => {
            let (before, behind) = cut(1);
            let sign = if power < 0 { '-' } else { '+' };
            format!("{}e{sign}{:02}", with_point(before, behind), power.abs())
        }
    }
}

/// The affinity of a type as it is declared in a database.
#[must_use]
pub fn affinity_of(type_name: &str) -> Affinity {
    let name = type_name.to_ascii_lowercase();
    let has = |parts: &[&str]| parts.iter().any(|part| name.contains(part));
    if has(&["int"]) {
        Affinity::Integer
    } else if has(&["char", "clob", "text"]) {
        Affinity::Text
    } else if name.is_empty() || has(&["blob"]) {
        Affinity::Blob
    } else if has(&["real", "floa", "doub"]) {
        Affinity::Real
    } else {
        Affinity::Numeric
    }
}

/// Whether values of this affinity are numbers.
#[must_use]
pub const fn is_numeric(affinity: Affinity) -> bool {
    !matches!(affinity, Affinity::None | Affinity::Blob | Affinity::Text)
}

/// The affinity for both sides of a comparison: that of a column goes before an expression, and numbers before texts.
#[must_use]
pub fn shared_affinity(first: Affinity, second: Affinity) -> Affinity {
    match (first, second) {
        (Affinity::None, other) | (other, Affinity::None) => other,
        (Affinity::Boolean, _) | (_, Affinity::Boolean) => Affinity::Boolean,
        _ if is_numeric(first) => first,
        _ if is_numeric(second) => second,
        _ => Affinity::Blob,
    }
}

/// What `CAST(cell AS …)` gives for a type with this affinity.
pub fn cast(cell: &Cell, affinity: Affinity) -> Done<Cell> {
    if cell.is_nothing() {
        return Ok(Cell::Nothing);
    }
    Ok(match affinity {
        Affinity::Text => as_text(cell)?,
        Affinity::Blob => match cell {
            Cell::Bytes(_) => cell.clone(),
            other => Cell::Bytes(text_of(other)?.as_bytes().into()),
        },
        Affinity::Integer => whole_from_wide(integer_of(cell)?),
        Affinity::Real => Cell::Real(real_of(cell)?),
        _ if matches!(cell, Cell::Real(_) | Cell::Decimal(_)) => cell.clone(),
        _ => whole_if_it_is(number_of(cell)?),
    })
}

/// A number as a whole one if it has no decimals: a text such as "12.0" is 12 in a column for numbers.
fn whole_if_it_is(number: Number) -> Cell {
    /// Above it there are no whole numbers of 64 bits.
    const ABOVE: f64 = 9.223_372_036_854_776e18;
    match number {
        Number::Real(real) if real.fract() == 0.0 && real.abs() < ABOVE =>
        {
            #[expect(clippy::cast_possible_truncation, reason = "it is whole, and within 64 bits")]
            Cell::Whole(real as i64)
        }
        other => other.cell(),
    }
}

/// What a column with this affinity makes of a value to keep it: a number of the text '5', or a text of the number.
pub fn kept(cell: &Cell, affinity: Affinity) -> Done<Cell> {
    match cell {
        Cell::Nothing | Cell::Bytes(_) => return Ok(cell.clone()),
        _ if affinity == Affinity::Text => return as_text(cell),
        Cell::Text(text) | Cell::Json(text) if !is_number(text) => return Ok(cell.clone()),
        _ if !is_numeric(affinity) => return Ok(cell.clone()),
        _ => {}
    }
    let number = number_of(cell)?;
    Ok(if affinity == Affinity::Real {
        Cell::Real(number.real())
    } else {
        whole_if_it_is(number)
    })
}

/// How two values are compared: by the types of their columns, and by a collation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Comparing {
    /// What the types do to the values.
    pub affinity: Affinity,
    /// How texts compare.
    pub collation: Collation,
}

impl Comparing {
    /// What is compared of a value, so that those that are equal for SQL are equal.
    pub fn convert(self, cell: &Cell) -> Done<Cow<'_, Cell>> {
        let is_plain = !matches!(cell, Cell::Bool(_) | Cell::Json(_) | Cell::Decimal(_));
        if self.affinity == Affinity::Text {
            return match cell {
                Cell::Nothing | Cell::Bytes(_) => Ok(Cow::Borrowed(cell)),
                Cell::Text(text) => Ok(self.collated(text).map_or(Cow::Borrowed(cell), Cow::Owned)),
                other => {
                    let text = as_text(other)?;
                    let collated = if let Cell::Text(text) = &text {
                        self.collated(text)
                    } else {
                        None
                    };
                    Ok(Cow::Owned(collated.unwrap_or(text)))
                }
            };
        }
        let value = if is_plain {
            Cow::Borrowed(cell)
        } else {
            Cow::Owned(cell.plain())
        };
        let Cell::Text(text) = &*value else { return Ok(value) };
        let changed = if self.affinity == Affinity::Long && is_whole(text) {
            let digits = without_space(text).trim_end_matches(|letter: char| !letter.is_ascii_digit());
            Some(whole_from(digits))
        } else if is_numeric(self.affinity) && is_number(text) {
            Some(number_in_text(text).cell())
        } else if self.affinity == Affinity::Boolean && text.eq_ignore_ascii_case("true") {
            Some(Cell::Whole(1))
        } else if self.affinity == Affinity::Boolean && text.eq_ignore_ascii_case("false") {
            Some(Cell::Whole(0))
        } else {
            self.collated(text)
        };
        Ok(changed.map_or(value, Cow::Owned))
    }

    /// What is compared of a value that has no type of its own.
    #[must_use]
    pub fn by(collation: Collation, cell: &Cell) -> Cow<'_, Cell> {
        let comparing = Self {
            affinity: Affinity::None,
            collation,
        };
        match cell {
            Cell::Text(text) | Cell::Json(text) => match comparing.collated(text) {
                Some(collated) => Cow::Owned(collated),
                None if matches!(cell, Cell::Json(_)) => Cow::Owned(cell.plain()),
                None => Cow::Borrowed(cell),
            },
            Cell::Bool(_) | Cell::Decimal(_) => Cow::Owned(cell.plain()),
            _ => Cow::Borrowed(cell),
        }
    }

    /// A text as the collation compares it, if that is another one.
    fn collated(self, text: &str) -> Option<Cell> {
        match self.collation {
            // Only the letters from A to Z, as in SQLite.
            Collation::NoCase if text.bytes().any(|byte| byte.is_ascii_uppercase()) => {
                Some(Cell::text(text.to_ascii_lowercase()))
            }
            Collation::RTrim if text.ends_with(' ') => Some(Cell::text(text.trim_end_matches(' '))),
            _ => None,
        }
    }

    /// The order of two values, if none of them is missing.
    pub fn order(self, first: &Cell, second: &Cell) -> Done<Option<Ordering>> {
        if first.is_nothing() || second.is_nothing() {
            return Ok(None);
        }
        let (first, second) = (self.convert(first)?, self.convert(second)?);
        Ok(Some(compare(&first, &second)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_counts_as_the_number_that_it_begins_with() {
        for (text, number, integer) in [
            (" 12abc", Number::Whole(12), 12),
            ("-1.5e2x", Number::Real(-150.0), -1),
            ("1e", Number::Whole(1), 1),
            (".5", Number::Real(0.5), 0),
            ("5.", Number::Real(5.0), 5),
            (".", Number::Whole(0), 0),
            ("abc", Number::Whole(0), 0),
            ("", Number::Whole(0), 0),
            (
                "9223372036854775808",
                Number::Real(9.223_372_036_854_776e18),
                i128::from(i64::MAX),
            ),
            ("-99999999999999999999", Number::Real(-1e20), i128::from(i64::MIN)),
        ] {
            assert_eq!(number_of(&Cell::text(text)), Ok(number), "{text}");
            assert_eq!(integer_of(&Cell::text(text)), Ok(integer), "{text}");
        }
        assert_eq!(integer_of(&Cell::Real(-1.9)), Ok(-1));
        assert_eq!(integer_of(&Cell::Real(1e300)), Ok(i64::MAX.into()));
        assert_eq!(
            integer_of(&Cell::Long("18446744073709551615".into())),
            Ok(u64::MAX.into())
        );
    }

    #[test]
    fn a_real_number_has_fifteen_digits_as_a_text() {
        for (number, text) in [
            (0.1 + 0.2, "0.3"),
            (3.0, "3.0"),
            (-0.0, "0.0"),
            (1e15, "1.0e+15"),
            (123_456_789_012_345.0, "123456789012345.0"),
            (0.000_123_4, "0.0001234"),
            (0.000_012_34, "1.234e-05"),
            (-1.5e300, "-1.5e+300"),
            (2.0 / 3.0, "0.666666666666667"),
            (f64::INFINITY, "Inf"),
        ] {
            assert_eq!(real_text(number), text);
        }
    }

    #[test]
    fn a_column_makes_its_own_kind_of_a_value() {
        for (cell, affinity, is) in [
            (Cell::text(" 5.0 "), Affinity::Integer, Cell::Whole(5)),
            (Cell::text("5x"), Affinity::Integer, Cell::text("5x")),
            (Cell::Whole(5), Affinity::Text, Cell::text("5")),
            (Cell::Whole(5), Affinity::Real, Cell::Real(5.0)),
            (Cell::Real(2.5), Affinity::Numeric, Cell::Real(2.5)),
            (Cell::text("5"), Affinity::Blob, Cell::text("5")),
        ] {
            assert_eq!(kept(&cell, affinity), Ok(is));
        }
        assert_eq!(cast(&Cell::text("12.5kg"), Affinity::Integer), Ok(Cell::Whole(12)));
        assert_eq!(cast(&Cell::text("12.0kg"), Affinity::Numeric), Ok(Cell::Whole(12)));
        assert_eq!(
            cast(&Cell::Real(1.5), Affinity::Blob),
            Ok(Cell::Bytes(b"1.5"[..].into()))
        );
        let types = [
            "BIGINT",
            "varchar(20)",
            "",
            "DOUBLE PRECISION",
            "DECIMAL(10, 2)",
            "BLOB",
        ];
        let affinities = [
            Affinity::Integer,
            Affinity::Text,
            Affinity::Blob,
            Affinity::Real,
            Affinity::Numeric,
            Affinity::Blob,
        ];
        assert_eq!(types.map(affinity_of), affinities);
    }

    #[test]
    fn values_compare_as_their_columns_say() {
        let order =
            |affinity, collation, first: &Cell, second: &Cell| Comparing { affinity, collation }.order(first, second);
        let (number, text) = (Cell::Whole(10), Cell::text("9"));
        assert_eq!(
            order(Affinity::Integer, Collation::Binary, &number, &text),
            Ok(Some(Ordering::Greater))
        );
        assert_eq!(
            order(Affinity::Text, Collation::Binary, &number, &text),
            Ok(Some(Ordering::Less))
        );
        assert_eq!(
            order(Affinity::None, Collation::Binary, &number, &text),
            Ok(Some(Ordering::Less))
        );
        assert_eq!(
            order(
                Affinity::Boolean,
                Collation::Binary,
                &Cell::Bool(true),
                &Cell::text("True")
            ),
            Ok(Some(Ordering::Equal))
        );
        assert_eq!(
            order(
                Affinity::Text,
                Collation::NoCase,
                &Cell::text("ABC"),
                &Cell::text("abc")
            ),
            Ok(Some(Ordering::Equal))
        );
        assert_eq!(
            order(Affinity::Text, Collation::RTrim, &Cell::text("a  "), &Cell::text("a")),
            Ok(Some(Ordering::Equal))
        );
        let long = Cell::Long("18446744073709551615".into());
        assert_eq!(
            order(
                Affinity::Long,
                Collation::Binary,
                &long,
                &Cell::text(" 18446744073709551615 ")
            ),
            Ok(Some(Ordering::Equal))
        );
        assert_eq!(
            order(Affinity::Integer, Collation::Binary, &Cell::Nothing, &number),
            Ok(None)
        );
    }
}
