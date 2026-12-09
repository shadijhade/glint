//! Parsing of filter values: numbers with units, ranges, durations and dates.

use crate::filters::{Day, Range, Taken};
use glint_num::{nearest_f64, saturating_u64};

/// `>1920`, `<=1080` or `1080` (exactly), each number read by `number`.
pub(crate) fn range(value: &str, number: impl Fn(&str) -> Option<u64>) -> Option<Range> {
    let (op, amount) = split_op(value);
    let n = number(amount)?;
    Some(match op {
        ">" => Range {
            min: Some(n.saturating_add(1)),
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
        "" | "=" => Range {
            min: Some(n),
            max: Some(n),
        },
        _ => return None,
    })
}

/// A width or height in pixels, parsed as a Rust whole number. A leading `+` is accepted.
pub(crate) fn whole(text: &str) -> Option<u64> {
    text.parse().ok()
}

/// "90" or "90s", "5m", "1.5h", "1:30" or "1:02:03", in seconds, or `None` past `u64::MAX` seconds.
pub(crate) fn seconds(text: &str) -> Option<u64> {
    if text.contains(':') {
        // The first part, minutes or hours, may have more than two digits.
        return text.split(':').enumerate().try_fold(0u64, |total, (i, part)| {
            (i == 0 || part.len() <= 2)
                .then(|| part.parse::<u64>().ok())
                .flatten()
                .and_then(|n| total.checked_mul(60)?.checked_add(n))
        });
    }
    let at = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(at);
    let number: f64 = number.parse().ok()?;
    let unit = match unit.to_ascii_lowercase().as_str() {
        "" | "s" | "sec" => 1.0,
        "m" | "min" => 60.0,
        "h" | "hr" => 3600.0,
        _ => return None,
    };
    Some(saturating_u64((number * unit).round()))
}

fn days_in(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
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
    Some(match parts[1..] {
        [] => ((year, 1, 1), (year + 1, 1, 1)),
        [month] => {
            let month = number(month, 2).filter(|m| (1..=12).contains(m))?;
            (
                (year, month, 1),
                if month == 12 {
                    (year + 1, 1, 1)
                } else {
                    (year, month + 1, 1)
                },
            )
        }
        [month, day] => {
            let month = number(month, 2).filter(|m| (1..=12).contains(m))?;
            let day = number(day, 2).filter(|d| (1..=days_in(year, month)).contains(d))?;
            let next = if day < days_in(year, month) {
                (year, month, day + 1)
            } else if month < 12 {
                (year, month + 1, 1)
            } else {
                (year + 1, 1, 1)
            };
            ((year, month, day), next)
        }
        _ => return None,
    })
}

/// The value of `taken:`. A period matches inside it, `>` after it, `>=` from its start, `<` before it and
/// `<=` to its end. An age works as for `dm:`, `7d` within it and `>1y` before it.
pub(crate) fn taken(value: &str) -> Option<Taken> {
    let (op, amount) = split_op(value);
    if let Some(secs) = duration(amount) {
        return Some(if op.starts_with('>') {
            Taken::Before(secs)
        } else {
            Taken::Within(secs)
        });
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

/// "10mb", "1.5gb" or "300" (bytes), in bytes.
pub(crate) fn size(text: &str) -> Option<u64> {
    let at = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(at);
    let number: f64 = number.parse().ok()?;
    let unit: u64 = match unit.to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" => 1 << 10,
        "m" | "mb" => 1 << 20,
        "g" | "gb" => 1 << 30,
        "t" | "tb" => 1 << 40,
        _ => return None,
    };
    Some(saturating_u64(number * nearest_f64(unit)))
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
