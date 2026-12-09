//! Parsing of filter values: numbers with units, ranges, durations and dates.

use crate::filters::{Day, Range, Taken, days_in};
use glint_num::{nearest_f64, saturating_u64};

/// `>1920`, `<=1080` or `1080` (exactly), each number read by `number`.
pub(crate) fn range(value: &str, number: impl Fn(&str) -> Option<u64>) -> Option<Range> {
    let (op, amount) = split_op(value);
    bound(if op.is_empty() { "=" } else { op }, number(amount)?)
}

/// An age, `7d` or `<7d` (less than 7 days ago), `<=7d`, `>1y` (more than a year ago) or `>=1y`, in whole
/// seconds.
pub(crate) fn age(value: &str) -> Option<Range> {
    let (op, amount) = split_op(value);
    age_bound(op, duration(amount)?)
}

/// The range of ages `op secs` names. Without an operator an age is an upper bound. `=` is refused, since an
/// item is seldom exactly so old.
fn age_bound(op: &str, secs: u64) -> Option<Range> {
    match op {
        "" => bound("<", secs),
        "=" => None,
        op => bound(op, secs),
    }
}

/// The range `op n` names: more than `n` (`>`), at least (`>=`), less than (`<`), at most (`<=`) or exactly
/// (`=`). `None` for another operator, for less than 0 and for more than `u64::MAX`.
fn bound(op: &str, n: u64) -> Option<Range> {
    Some(match op {
        ">" => Range {
            min: Some(n.checked_add(1)?),
            max: None,
        },
        ">=" => Range {
            min: Some(n),
            max: None,
        },
        "<" => Range {
            min: None,
            max: Some(n.checked_sub(1)?),
        },
        "<=" => Range {
            min: None,
            max: Some(n),
        },
        "=" => Range {
            min: Some(n),
            max: Some(n),
        },
        _ => return None,
    })
}

/// A width or height in pixels.
pub(crate) fn whole(text: &str) -> Option<u64> {
    digits(text)
}

/// A number written in ASCII digits alone, without a sign, or `None` past `u64::MAX`.
fn digits(text: &str) -> Option<u64> {
    text.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| text.parse().ok())
        .flatten()
}

/// "90" or "90s", "5m", "1.5h", "1:30" or "1:02:03", in seconds, or `None` past `u64::MAX` seconds.
pub(crate) fn seconds(text: &str) -> Option<u64> {
    if text.contains(':') {
        // The first part, minutes or hours, may have more than two digits.
        return text.split(':').enumerate().try_fold(0u64, |total, (i, part)| {
            (i == 0 || part.len() <= 2)
                .then(|| digits(part))
                .flatten()
                .and_then(|n| total.checked_mul(60)?.checked_add(n))
        });
    }
    let at = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(at);
    let unit: u64 = match unit.to_ascii_lowercase().as_str() {
        "" | "s" | "sec" => 1,
        "m" | "min" => 60,
        "h" | "hr" => 3600,
        _ => return None,
    };
    if let Some(n) = digits(number) {
        return n.checked_mul(unit);
    }
    let number: f64 = number.parse().ok()?;
    below_2_64((number * nearest_f64(unit)).round())
}

/// `x` rounded down, or `None` from 2^64 on, where `u64` ends. `x` isn't negative.
fn below_2_64(x: f64) -> Option<u64> {
    // u64::MAX is 2^64 - 1, which an f64 holds as 2^64.
    (x < nearest_f64(u64::MAX)).then(|| saturating_u64(x))
}

/// `2024`, `2024-06` or `2024-06-15`, as the first day of that year, month or day and the first day after it.
fn period(text: &str) -> Option<(Day, Day)> {
    let parts: Vec<&str> = text.split('-').collect();
    let number = |part: &str, digits: usize| {
        (part.len() == digits && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse::<u32>().ok())
            .flatten()
    };
    let year = i32::try_from(number(parts.first()?, 4)?).ok()?;
    let (first, last) = match parts[1..] {
        [] => (Day::new(year, 1, 1)?, Day::new(year, 12, 31)?),
        [month] => {
            let month = number(month, 2)?;
            (Day::new(year, month, 1)?, Day::new(year, month, days_in(year, month))?)
        }
        [month, day] => {
            let day = Day::new(year, number(month, 2)?, number(day, 2)?)?;
            (day, day)
        }
        _ => return None,
    };
    Some((first, last.next()?))
}

/// The value of `taken:`. A period matches inside it, `>` after it, `>=` from its start, `<` before it and
/// `<=` to its end. An age reads as for `dm:`.
pub(crate) fn taken(value: &str) -> Option<Taken> {
    let (op, amount) = split_op(value);
    if let Some(secs) = duration(amount) {
        return age_bound(op, secs).map(Taken::Age);
    }
    let (start, end) = period(amount)?;
    let (from, to) = match op {
        "" | "=" => (Some(start), Some(end)),
        ">" => (Some(end), None),
        ">=" => (Some(start), None),
        "<" => (None, Some(start)),
        "<=" => (None, Some(end)),
        _ => return None,
    };
    Some(Taken::Days { from, to })
}

/// `>=10mb` → (">=", "10mb").
pub(crate) fn split_op(value: &str) -> (&str, &str) {
    value.split_at(
        value
            .find(|c: char| !matches!(c, '<' | '>' | '='))
            .unwrap_or(value.len()),
    )
}

/// "10mb", "1.5gb" or "300" (bytes), in bytes, or `None` past `u64::MAX` bytes. A fraction of a byte is
/// dropped.
pub(crate) fn size(text: &str) -> Option<u64> {
    let at = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(at);
    let unit: u64 = match unit.to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" => 1 << 10,
        "m" | "mb" => 1 << 20,
        "g" | "gb" => 1 << 30,
        "t" | "tb" => 1 << 40,
        _ => return None,
    };
    if let Some(n) = digits(number) {
        return n.checked_mul(unit);
    }
    let number: f64 = number.parse().ok()?;
    below_2_64(number * nearest_f64(unit))
}

/// "12h", "7d", "2w" or "1y", in seconds.
pub(crate) fn duration(text: &str) -> Option<u64> {
    let at = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let (number, unit) = text.split_at(at);
    let number: u64 = number.parse().ok()?;
    let unit = match unit.to_ascii_lowercase().as_str() {
        "h" => 3600,
        "d" => 86_400,
        "w" => 7 * 86_400,
        "y" => 365 * 86_400,
        _ => return None,
    };
    number.checked_mul(unit)
}
