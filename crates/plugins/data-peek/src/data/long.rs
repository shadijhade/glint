//! Whole numbers that are too long for 64 bits, by their digits. Files can have them, and nobody calculates with them: for
//! SQL they are real.

use super::values::Cell;
use std::cmp::Ordering;
use std::sync::Arc;

/// The whole number that is written in decimal digits, with a sign before them or without.
#[must_use]
pub fn whole_from(written: &str) -> Cell {
    if let Ok(number) = written.parse() {
        return Cell::Whole(number);
    }
    let digits = written.trim_start_matches(['-', '+']).trim_start_matches('0');
    let sign = if written.starts_with('-') { "-" } else { "" };
    match format!("{sign}{digits}").parse() {
        Ok(number) => Cell::Whole(number),
        Err(_) if digits.is_empty() => Cell::Whole(0),
        Err(_) => Cell::Long(format!("{sign}{digits}").into()),
    }
}

/// The most bytes of a whole number. No format has longer ones than 32.
pub const MOST_BYTES: usize = 64;

/// The whole number in these bytes, of which the first one has the highest digits, and the sign. Of too many it is nothing.
#[must_use]
pub fn whole_from_bytes(bytes: &[u8]) -> Option<Cell> {
    const NINE: u64 = 1_000_000_000;
    let is_below = bytes.first().is_some_and(|first| *first >= 0x80);
    let fill = if is_below { 0xff } else { 0 };
    // Bytes that only repeat the sign say nothing.
    let spare = bytes.iter().take_while(|byte| **byte == fill).count();
    let needed = bytes.get(spare..).unwrap_or_default();
    if needed.len() < 16 {
        let mut all = [fill; 16];
        all.iter_mut()
            .rev()
            .zip(needed.iter().rev())
            .for_each(|(to, from)| *to = *from);
        return Some(whole_from_wide(i128::from_be_bytes(all)));
    }
    if needed.len() > MOST_BYTES {
        return None;
    }
    // The number without its sign, which is one more than all bytes turned about where it is below 0.
    let mut all: Vec<u8> = needed.iter().map(|byte| byte ^ fill).collect();
    if is_below {
        for byte in all.iter_mut().rev() {
            let (next, is_over) = byte.overflowing_add(1);
            *byte = next;
            if !is_over {
                break;
            }
        }
    }
    // In parts of nine digits, the lowest first.
    let mut parts: Vec<u64> = Vec::new();
    for byte in all {
        let mut carried = u64::from(byte);
        for part in &mut parts {
            let sum = *part * 256 + carried;
            *part = sum % NINE;
            carried = sum / NINE;
        }
        if carried > 0 {
            parts.push(carried);
        }
    }
    let mut digits = String::from(if is_below { "-" } else { "" });
    let mut highest = parts.iter().rev();
    digits.extend(highest.next().map(u64::to_string));
    digits.extend(highest.map(|part| format!("{part:09}")));
    Some(whole_from(&digits))
}

/// A whole number of up to 128 bits.
#[must_use]
pub fn whole_from_wide(number: i128) -> Cell {
    i64::try_from(number).map_or_else(|_| Cell::Long(number.to_string().into()), Cell::Whole)
}

/// A whole number of 64 bits without a sign.
#[must_use]
pub fn whole_from_unsigned(number: u64) -> Cell {
    i64::try_from(number).map_or_else(|_| Cell::Long(number.to_string().into()), Cell::Whole)
}

/// So many times ten of a whole number.
#[must_use]
pub fn times_ten(whole: &Cell, zeros: usize) -> Cell {
    let digits: Arc<str> = digits_of(whole);
    whole_from(&format!("{digits}{}", "0".repeat(zeros)))
}

/// The digits of a whole number with its sign.
#[must_use]
pub fn digits_of(whole: &Cell) -> Arc<str> {
    match whole {
        Cell::Whole(number) => number.to_string().into(),
        Cell::Long(digits) => Arc::clone(digits),
        _ => "0".into(),
    }
}

/// The order of two long numbers.
#[must_use]
pub fn compare(one: &str, other: &str) -> Ordering {
    match (one.strip_prefix('-'), other.strip_prefix('-')) {
        (Some(one), Some(other)) => compare(other, one),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => one.len().cmp(&other.len()).then_with(|| one.cmp(other)),
    }
}

/// The order of a long number and any of 64 bits.
#[must_use]
pub fn beside_short(long: &str) -> Ordering {
    if long.starts_with('-') {
        Ordering::Less
    } else {
        Ordering::Greater
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_number_is_as_long_as_it_has_to_be() {
        for (written, digits) in [
            ("007", "7"),
            ("-0", "0"),
            ("+9223372036854775807", "9223372036854775807"),
            ("9223372036854775808", "9223372036854775808"),
            ("-00009223372036854775809", "-9223372036854775809"),
            ("-9223372036854775808", "-9223372036854775808"),
        ] {
            let whole = whole_from(written);
            assert_eq!(&*digits_of(&whole), digits);
            assert_eq!(matches!(whole, Cell::Long(_)), digits.parse::<i64>().is_err());
        }
        assert_eq!(
            times_ten(&Cell::Whole(-12), 20),
            Cell::Long("-1200000000000000000000".into())
        );
    }

    #[test]
    fn bytes_are_a_number_with_a_sign() {
        let whole = |bytes: &[u8]| digits_of(&whole_from_bytes(bytes).expect("it isn't too long")).to_string();
        assert_eq!(whole(&[]), "0");
        assert_eq!(whole(&[0xff]), "-1");
        assert_eq!(whole(&[0x80]), "-128");
        assert_eq!(whole(&[0, 0x80]), "128");
        assert_eq!(whole(&[0xff; 40]), "-1");
        assert_eq!(
            whole(&[0x7f, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]),
            "2361183241434822606847"
        );
        let mut wide = [0; 32];
        wide[0] = 0x80;
        let least = "-57896044618658097711785492504343953926634992332820282019728792003956564819968";
        assert_eq!(whole(&wide), least);
        wide[31] = 1;
        assert!(whole(&wide).ends_with("819967"));
        assert_eq!(whole_from_bytes(&[1; 65]), None);
    }
}
