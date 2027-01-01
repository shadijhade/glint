//! Numbers as they stand in the bytes of a file, and how they become those that a cell has.

use super::broken::broken;
use super::long;
use super::values::Cell;
use glint_plugin::fault::Done;
use glint_plugin::js;
use std::fmt::Write as _;

/// No format has numbers with more digits. A broken file can say that there are millions.
const MOST_DIGITS: usize = 80;

/// A decimal number from all its digits, of which so many stand behind the point.
///
/// # Errors
///
/// When no format has so many.
pub fn decimal_of(whole: &Cell, behind_point: i64) -> Done<Cell> {
    let count = usize::try_from(behind_point.unsigned_abs())
        .ok()
        .filter(|count| *count <= MOST_DIGITS);
    let count = count.ok_or_else(broken)?;
    if behind_point <= 0 {
        return Ok(if count == 0 {
            whole.clone()
        } else {
            long::times_ten(whole, count)
        });
    }
    let digits = long::digits_of(whole);
    let (sign, digits) = digits.strip_prefix('-').map_or(("", &*digits), |digits| ("-", digits));
    let digits = format!("{digits:0>width$}", width = count + 1);
    let (before, behind) = digits.split_at(digits.len() - count);
    Ok(real_from(&format!("{sign}{before}.{behind}")))
}

/// A number with decimals as it is written. It stays a text when a real one would be written in another way: "1.50".
#[must_use]
pub fn real_from(written: &str) -> Cell {
    let number = js_number(written);
    if is_written_so(written, number) {
        Cell::Real(number)
    } else {
        Cell::Decimal(written.into())
    }
}

/// The number that a text is which looks like one.
fn js_number(written: &str) -> f64 {
    written.parse().unwrap_or_else(|_| js::number(written))
}

/// Whether the shortest text of a `number` is what is `written`.
fn is_written_so(written: &str, number: f64) -> bool {
    /// As many digits tell any two numbers apart, and a number that is written with them is written so again.
    const SAFE: usize = 15;
    let digits = written.strip_prefix('-').unwrap_or(written);
    let is_usual = number != 0.0 && (1e-6..1e21).contains(&number.abs());
    if let Some((before, behind)) = digits.split_once('.').filter(|_| is_usual && digits.len() <= SAFE) {
        let are_digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        let begins_well = before == "0" || !before.starts_with('0');
        if are_digits(before) && are_digits(behind) {
            return begins_well && (behind == "0" || !behind.ends_with('0'));
        }
    }
    digits_of(number) == written
}

/// A number in as few digits as say exactly which one it is. Without decimals it shows that it isn't whole: "3.0".
#[must_use]
pub fn digits_of(number: f64) -> String {
    let mut digits = String::new();
    write_digits(&mut digits, number);
    digits
}

/// Writes the same at the end of a text.
pub fn write_digits(to: &mut String, number: f64) {
    let from = to.len();
    write_shortest(to, number);
    let is_whole = to.bytes().skip(from).all(|byte| byte.is_ascii_digit() || byte == b'-');
    if is_whole {
        to.push_str(".0");
    }
}

/// Writes `String(number)`, as a script has it, at the end of a text.
pub fn write_shortest(to: &mut String, number: f64) {
    let from = to.len();
    if number != 0.0 && (1e-6..1e21).contains(&number.abs()) {
        // In these limits no power of ten is written, and Rust finds the same digits, unless there are very many.
        let _ = write!(to, "{number}");
        if to.len() - from <= 15 {
            return;
        }
        to.truncate(from);
    }
    to.push_str(&js::text(number));
}

/// A number of 32 bits, which has about seven digits. It is the shortest one with this value: 0.1 and no more digits.
#[must_use]
pub fn single_of(number: f32) -> Cell {
    /// Whole numbers below it are exact.
    const EXACT: f32 = 16_777_216.0;
    if number.is_nan() {
        return Cell::Nothing;
    }
    if !number.is_finite() || (number.fract() == 0.0 && number.abs() < EXACT) {
        return Cell::Real(f64::from(number));
    }
    Cell::Real(number.to_string().parse().unwrap_or_else(|_| f64::from(number)))
}

/// A number of 16 bits: a sign, five bits for the power of two and ten for the digits.
#[must_use]
pub fn half_of(bits: u16) -> Cell {
    let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
    let (power, digits) = ((bits >> 10) & 31, f64::from(bits & 1023));
    match power {
        31 if digits == 0.0 => Cell::Real(sign * f64::INFINITY),
        31 => Cell::Nothing,
        0 => Cell::Real(sign * digits * 2.0_f64.powi(-24)),
        _ => Cell::Real(sign * (1024.0 + digits) * 2.0_f64.powi(i32::from(power) - 25)),
    }
}

/// `number.toExponential(digits)` taken apart: its digits, of which the first stands before the point, and the power of ten.
/// Of two that are as near it is the one that is farther from 0. The number is finite and not below 0.
#[must_use]
pub fn rounded(number: f64, digits: usize) -> (String, i32) {
    /// As many digits as tell whether a number lies right between two others.
    const BEHIND: usize = 780;
    let count = digits + 1;
    let written = format!("{number:.digits$e}");
    let (near, power) = written.split_once('e').unwrap_or((&written, "0"));
    let plain = |text: &str| -> String { text.chars().filter(char::is_ascii_digit).collect() };
    let (near, power) = (plain(near), power.parse().unwrap_or(0));
    // Rust takes the even one of two that are as near. Only what ends right behind these digits can be so.
    if near.ends_with(['0', '2', '4', '6', '8']) && number != 0.0 {
        let exact = format!("{number:.BEHIND$e}");
        let (exact, own) = exact.split_once('e').unwrap_or((&exact, "0"));
        let exact = plain(exact);
        let rest = exact.get(count..).unwrap_or_default();
        if own.parse() == Ok(power)
            && exact.get(..count) == Some(&near)
            && rest.starts_with('5')
            && rest.bytes().skip(1).all(|digit| digit == b'0')
        {
            let mut up = near.into_bytes();
            // It ends with an even digit, so nothing is carried.
            if let Some(last) = up.last_mut() {
                *last += 1;
            }
            return (String::from_utf8(up).unwrap_or_default(), power);
        }
    }
    (near, power)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_stays_as_it_is_written_when_it_would_read_in_another_way() {
        for written in [
            "0.1",
            "-12.5",
            "3.0",
            "1e+21",
            "1e-7",
            "0.000001",
            "123456789.123456",
            "1.7976931348623157e+308",
        ] {
            assert!(matches!(real_from(written), Cell::Real(_)), "{written}");
            assert_eq!(digits_of(js_number(written)), written);
        }
        for written in [
            "1.50",
            "01.5",
            ".5",
            "1e5",
            "-0.0",
            "0.10",
            "1.00",
            "3",
            "0.1234567890123456789",
            "1E+21",
        ] {
            assert_eq!(real_from(written), Cell::Decimal(written.into()));
        }
    }

    #[test]
    fn decimals_are_cut_off_the_digits() {
        let of = |whole: i64, behind| decimal_of(&Cell::Whole(whole), behind).expect("it isn't too long");
        assert_eq!(of(12_345, 2), Cell::Real(123.45));
        assert_eq!(of(-5, 3), Cell::Real(-0.005));
        assert_eq!(of(1_250, 2), Cell::Decimal("12.50".into()));
        assert_eq!(of(0, 2), Cell::Decimal("0.00".into()));
        assert_eq!(of(7, 0), Cell::Whole(7));
        assert_eq!(of(7, -2), Cell::Whole(700));
        assert_eq!(of(7, -20), Cell::Long("700000000000000000000".into()));
        assert!(decimal_of(&Cell::Whole(1), 81).is_err() && decimal_of(&Cell::Whole(1), i64::MIN).is_err());
    }

    #[test]
    fn short_numbers_have_few_digits() {
        assert_eq!(single_of(0.1), Cell::Real(0.1));
        assert_eq!(single_of(16_777_216.0), Cell::Real(16_777_216.0));
        assert_eq!(single_of(3.402_823_5e38), Cell::Real(3.402_823_5e38));
        assert_eq!(single_of(f32::NAN), Cell::Nothing);
        assert_eq!(half_of(0x3c00), Cell::Real(1.0));
        assert_eq!(half_of(0xc000), Cell::Real(-2.0));
        assert_eq!(half_of(0x0001), Cell::Real(2.0_f64.powi(-24)));
        assert_eq!(
            [half_of(0xfc00), half_of(0x7e00)],
            [Cell::Real(f64::NEG_INFINITY), Cell::Nothing]
        );
    }

    #[test]
    fn a_number_right_between_two_goes_away_from_0() {
        // As `toExponential` writes them.
        assert_eq!(rounded(562_949_953_421_312.5, 14), ("562949953421313".into(), 14));
        assert_eq!(rounded(2.5, 0), ("3".into(), 0));
        assert_eq!(rounded(3.5, 0), ("4".into(), 0));
        assert_eq!(rounded(0.1, 2), ("100".into(), -1));
        assert_eq!(rounded(9.96, 1), ("10".into(), 1));
        assert_eq!(rounded(0.0, 3), ("0000".into(), 0));
        assert_eq!(rounded(5e-324, 2), ("494".into(), -324));
    }
}
