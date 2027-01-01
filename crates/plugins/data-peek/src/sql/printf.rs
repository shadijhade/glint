//! printf, which writes values into a text: `printf('%.2f %s', price, currency)`.

use super::numbers::{integer_of, real_of, text_of};
use super::operators::LONGEST;
use crate::data::bytes::LARGEST;
use crate::data::memory::shortage;
use crate::data::numbers::rounded;
use crate::data::values::Cell;
use glint_plugin::fault::Done;
use glint_plugin::js;

/// A place in the text that a value is written into.
struct Place<'a> {
    flags: &'a str,
    width: Option<&'a str>,
    digits: Option<&'a str>,
    kind: char,
    /// How many bytes it has itself, with the %.
    length: usize,
}

/// The flags, the least width and the number of decimals of a place.
#[derive(Clone, Copy)]
struct Way<'a> {
    flags: &'a str,
    is_left: bool,
    width: usize,
    digits: Option<usize>,
}

/// The place that a text begins with, which starts with a %.
fn place_at(text: &str) -> Option<Place<'_>> {
    let inside = text.strip_prefix('%')?;
    let end_of = |text: &str, is_part: fn(char) -> bool| text.find(|letter| !is_part(letter)).unwrap_or(text.len());
    let given = |text: &str| {
        if text.starts_with('*') {
            1
        } else {
            end_of(text, |letter| letter.is_ascii_digit())
        }
    };
    let (flags, rest) = inside.split_at(end_of(inside, |letter| {
        matches!(letter, '-' | '+' | ' ' | '0' | ',' | '#' | '!')
    }));
    let (width, rest) = rest.split_at(given(rest));
    let (digits, rest) = match rest.strip_prefix('.') {
        None => (None, rest),
        Some(rest) => {
            let (digits, rest) = rest.split_at(given(rest));
            (Some(digits), rest)
        }
    };
    // One or two letters l say how long a number is in C, unless nothing stands behind them.
    let is_kind = |letter: &char| letter.is_ascii_alphabetic() || *letter == '%';
    let long = end_of(rest, |letter| letter == 'l').min(2);
    let (long, kind) = (0..=long)
        .rev()
        .find_map(|long| Some((long, rest.chars().nth(long).filter(is_kind)?)))?;
    Some(Place {
        flags,
        width: (!width.is_empty()).then_some(width),
        digits,
        kind,
        length: text.len() - rest.len() + long + 1,
    })
}

/// Writes the values into the places that the first of them has. A value that is missing counts as 0 or as empty.
pub fn written(values: &[Cell]) -> Done<Cell> {
    let Some((format, rest)) = values.split_first().filter(|(format, _)| !format.is_nothing()) else {
        return Ok(Cell::Nothing);
    };
    let format = text_of(format)?;
    let mut values = rest.iter();
    let mut text = String::with_capacity(format.len());
    let mut rest = &*format;
    while let Some(at) = rest.find('%') {
        text.push_str(rest.get(..at).unwrap_or_default());
        rest = rest.get(at..).unwrap_or_default();
        let Some(place) = place_at(rest) else {
            text.push('%');
            rest = rest.get(1..).unwrap_or_default();
            continue;
        };
        let own = rest.get(..place.length).unwrap_or_default();
        rest = rest.get(place.length..).unwrap_or_default();
        if place.kind == '%' {
            text.push('%');
        } else if "diufeEgGxXoscqQw".contains(place.kind) {
            // A * stands for the next value.
            let mut given = |written: &str| {
                if written == "*" {
                    integer_of(values.next().unwrap_or(&Cell::Nothing))
                } else {
                    Ok(written.parse().unwrap_or(0))
                }
            };
            let width = given(place.width.unwrap_or("0"))?;
            let digits = place.digits.map(&mut given).transpose()?;
            let short = |number: i128| {
                usize::try_from(number.unsigned_abs())
                    .ok()
                    .filter(|number| *number <= LARGEST)
            };
            let way = Way {
                flags: place.flags,
                // Below 0, a width puts the text at the left, and a number of digits means the same as above it.
                is_left: place.flags.contains('-') || width < 0,
                width: short(width).ok_or_else(shortage)?,
                // Those of a text only cut it.
                digits: match digits {
                    Some(digits) if place.kind == 's' => Some(short(digits).unwrap_or(usize::MAX)),
                    Some(digits) => Some(short(digits).ok_or_else(shortage)?),
                    None => None,
                },
            };
            let value = values.next().unwrap_or(&Cell::Nothing);
            push_padded(&mut text, &shown(value, place.kind, way)?, place.kind, way);
        } else {
            text.push_str(own);
        }
        if text.len() > LONGEST {
            return Err(shortage());
        }
    }
    text.push_str(rest);
    Ok(Cell::text(text))
}

/// A value as a place of this kind shows it.
fn shown(value: &Cell, kind: char, way: Way<'_>) -> Done<String> {
    let text = || text_of(value);
    Ok(match kind {
        'd' | 'i' => {
            let number = integer_of(value)?;
            let digits = filled_up(&number.unsigned_abs().to_string(), way);
            format!("{}{}", sign_of(number < 0, way), grouped(&digits, way))
        }
        'u' => unsigned(value, way, |number| number.to_string())?,
        'x' => format!(
            "{}{}",
            if way.flags.contains('#') { "0x" } else { "" },
            unsigned(value, way, |number| format!("{number:x}"))?
        ),
        'X' => shown(value, 'x', way)?.to_uppercase().replacen("0X", "0x", 1),
        'o' => unsigned(value, way, |number| format!("{number:o}"))?,
        'f' => signed(real_of(value)?, way, |number| {
            grouped(&fixed(number, way.digits.unwrap_or(6)), way)
        }),
        'e' => signed(real_of(value)?, way, |number| {
            scientific(number, way.digits.unwrap_or(6))
        }),
        'g' => signed(real_of(value)?, way, |number| shortest(number, way)),
        'E' | 'G' => shown(value, kind.to_ascii_lowercase(), way)?.to_uppercase(),
        's' => text()?.chars().take(way.digits.unwrap_or(usize::MAX)).collect(),
        // The digits say how often the character stands there.
        'c' => {
            let first: String = text()?.chars().take(1).collect();
            first.repeat(way.digits.unwrap_or(1).max(1))
        }
        'Q' if value.is_nothing() => "NULL".into(),
        'q' | 'w' if value.is_nothing() => "(NULL)".into(),
        'Q' => format!("'{}'", text()?.replace('\'', "''")),
        'q' => text()?.replace('\'', "''"),
        _ => text()?.replace('"', "\"\""),
    })
}

/// A number of 64 bits without a sign.
fn unsigned(value: &Cell, way: Way<'_>, write: impl Fn(u64) -> String) -> Done<String> {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "only the lowest 64 bits are shown"
    )]
    let number = integer_of(value)? as u64;
    Ok(filled_up(&write(number), way))
}

/// Digits behind as many zeros as it takes to have so many in all.
fn filled_up(digits: &str, way: Way<'_>) -> String {
    let missing = way.digits.unwrap_or(1).saturating_sub(digits.len());
    format!("{}{digits}", "0".repeat(missing))
}

fn signed(number: f64, way: Way<'_>, write: impl FnOnce(f64) -> String) -> String {
    let text = if number.is_finite() {
        write(number.abs())
    } else {
        "Inf".into()
    };
    format!("{}{text}", sign_of(number < 0.0, way))
}

fn sign_of(is_below: bool, way: Way<'_>) -> &'static str {
    if is_below {
        "-"
    } else if way.flags.contains('+') {
        "+"
    } else if way.flags.contains(' ') {
        " "
    } else {
        ""
    }
}

/// How many digits behind the point there can be.
const MOST: usize = 100;

fn fixed(number: f64, digits: usize) -> String {
    // From there on there are no decimals, and a script would write "1e+21".
    if number >= 1e21 {
        return format!("{number:.0}{}{}", if digits > 0 { "." } else { "" }, "0".repeat(digits));
    }
    js::fixed(number, digits.min(MOST))
}

fn scientific(number: f64, digits: usize) -> String {
    let (digits, power) = rounded(number, digits.min(MOST));
    let (before, behind) = digits.split_at(1);
    let point = if behind.is_empty() { "" } else { "." };
    format!(
        "{before}{point}{behind}e{}{:02}",
        if power < 0 { '-' } else { '+' },
        power.abs()
    )
}

/// The shorter one of the two ways, without zeros at the end.
fn shortest(number: f64, way: Way<'_>) -> String {
    let precision = way.digits.unwrap_or(6).clamp(1, MOST);
    let (_, power) = rounded(number, precision - 1);
    let place = usize::try_from(power).unwrap_or(0);
    let is_long = power < -4 || place >= precision;
    let digits = usize::try_from(i32::try_from(precision).unwrap_or(1) - 1 - power).unwrap_or(0);
    let text = if is_long {
        scientific(number, precision - 1)
    } else {
        fixed(number, digits)
    };
    if way.flags.contains('#') {
        return text;
    }
    let (number, power) = text.split_at(text.find('e').unwrap_or(text.len()));
    let number = if number.contains('.') {
        number.trim_end_matches('0').trim_end_matches('.')
    } else {
        number
    };
    format!("{number}{power}")
}

/// With a comma between each three digits before the point.
fn grouped(digits: &str, way: Way<'_>) -> String {
    if !way.flags.contains(',') {
        return digits.to_owned();
    }
    let before = digits.find('.').unwrap_or(digits.len());
    let mut grouped = String::with_capacity(digits.len() * 4 / 3);
    for (place, digit) in digits.chars().enumerate() {
        if place > 0 && place < before && (before - place).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

/// As wide as it has to be: with spaces, or with zeros behind the sign of a number.
fn push_padded(to: &mut String, text: &str, kind: char, way: Way<'_>) {
    let spare = way.width.saturating_sub(js::length(text));
    if way.is_left {
        to.push_str(text);
        to.extend(std::iter::repeat_n(' ', spare));
    } else if !way.flags.contains('0') || "scqQw".contains(kind) {
        to.extend(std::iter::repeat_n(' ', spare));
        to.push_str(text);
    } else {
        let (sign, number) = text.split_at(usize::from(text.starts_with(['-', '+', ' '])));
        to.push_str(sign);
        to.extend(std::iter::repeat_n('0', spare));
        to.push_str(number);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_written_into_a_text() {
        let text = |text: &str| Cell::text(text);
        for (values, is) in [
            (
                vec![
                    text("%d of %i, %05d|%-5d|%+d|% d"),
                    3.into(),
                    4.into(),
                    (-42).into(),
                    7.into(),
                    8.into(),
                    9.into(),
                ],
                "3 of 4, -0042|7    |+8| 9",
            ),
            (
                vec![
                    text("%.2f %f %,.1f"),
                    Cell::Real(1.005),
                    Cell::Real(2.5),
                    Cell::Real(1_234_567.89),
                ],
                "1.00 2.500000 1,234,567.9",
            ),
            (vec![text("%,d %,d"), 1_234_567.into(), (-123).into()], "1,234,567 -123"),
            (
                vec![
                    text("%e %.1E %g %g %G"),
                    12_345.into(),
                    Cell::Real(0.05),
                    Cell::Real(0.0001),
                    1e10.into(),
                    1e-5.into(),
                ],
                "1.234500e+04 5.0E-02 0.0001 1e+10 1E-05",
            ),
            // Only the zeros behind the point say nothing.
            (
                vec![text("%g|%g|%#g"), 1.234_567_89e20.into(), 100.into(), Cell::Real(1.5)],
                "1.23457e+20|100|1.50000",
            ),
            (
                vec![
                    text("%x %X %#x %o %u"),
                    255.into(),
                    255.into(),
                    255.into(),
                    8.into(),
                    (-1).into(),
                ],
                "ff FF 0xff 10 18446744073709551615",
            ),
            (
                vec![text("%s|%5s|%-5s|%.2s"), text("a"), text("b"), text("c"), text("😀éx")],
                "a|    b|c    |😀é",
            ),
            (vec![text("%c%.3c"), text("xyz"), text("-")], "x---"),
            (
                vec![
                    text("%q %Q %w %Q"),
                    text("it's"),
                    text("it's"),
                    text("a\"b"),
                    Cell::Nothing,
                ],
                "it''s 'it''s' a\"\"b NULL",
            ),
            (
                vec![text("%*d|%.*f"), 5.into(), 42.into(), 1.into(), Cell::Real(2.25)],
                "   42|2.3",
            ),
            (vec![text("100%% %y %ld %lld %"), 1.into(), 2.into()], "100% %y 1 2 %"),
            (vec![text("%d %s")], "0 "),
            (
                vec![text("%f %d"), f64::INFINITY.into(), Cell::Real(1e300)],
                "Inf 9223372036854775807",
            ),
            (vec![text("%.0f"), 1e22.into()], "10000000000000000000000"),
            (
                vec![text("%.4d %.6x %.1u"), (-5).into(), 255.into(), 12.into()],
                "-0005 0000ff 12",
            ),
        ] {
            assert_eq!(written(&values), Ok(text(is)));
        }
        assert_eq!(written(&[Cell::Nothing]), Ok(Cell::Nothing));
        assert!(written(&[text("%999999999d"), 1.into()]).is_err());
        let Ok(Cell::Text(long)) = written(&[text("%.99999d"), 1.into()]) else {
            panic!("there is room for it")
        };
        assert_eq!(long.len(), 99_999);
    }

    impl From<i32> for Cell {
        fn from(number: i32) -> Self {
            Self::Whole(number.into())
        }
    }

    impl From<f64> for Cell {
        fn from(number: f64) -> Self {
            Self::Real(number)
        }
    }
}
