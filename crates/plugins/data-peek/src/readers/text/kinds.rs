//! What the values of a column are, where a file has all of them only as texts.

use crate::data::json::is_whole;
use crate::data::long;
use crate::data::numbers::real_from;
use crate::data::table::Affinity;
use crate::data::values::Cell;
use glint_plugin::letters;

/// What all values of a column are. One that doesn't look like the others stays a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Anything.
    Text,
    /// Whole numbers.
    Whole,
    /// Numbers with decimals.
    Real,
    /// The same, with a comma before the decimals.
    RealWithComma,
    /// Yes or no, as words.
    Boolean,
    /// Dates.
    Date,
    /// Dates with times.
    Moment,
}

/// The first one counts that all values of a column look like.
const KINDS: [Kind; 6] = [
    Kind::Whole,
    Kind::Real,
    Kind::RealWithComma,
    Kind::Boolean,
    Kind::Date,
    Kind::Moment,
];

impl Kind {
    /// What the type is called.
    #[must_use]
    pub const fn type_name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Whole => "integer",
            Self::Real | Self::RealWithComma => "real",
            Self::Boolean => "boolean",
            Self::Date => "date",
            Self::Moment => "timestamp",
        }
    }

    /// What the type does to comparisons.
    #[must_use]
    pub const fn affinity(self) -> Affinity {
        match self {
            Self::Text | Self::Date | Self::Moment => Affinity::Text,
            Self::Whole => Affinity::Integer,
            Self::Real | Self::RealWithComma => Affinity::Real,
            Self::Boolean => Affinity::Boolean,
        }
    }

    /// Whether a value looks like all of this kind. Of a text nobody can say that.
    #[must_use]
    pub fn has_look_of(self, value: &str) -> bool {
        match self {
            Self::Text => false,
            Self::Whole => is_plain_whole(value),
            Self::Real => is_number(value),
            Self::RealWithComma => {
                let (whole, behind) = value
                    .split_once(',')
                    .map_or((value, None), |(whole, behind)| (whole, Some(behind)));
                is_plain_whole(whole) && behind.is_none_or(are_digits)
            }
            Self::Boolean => yes_or_no(value).is_some(),
            Self::Date => is_date(value),
            Self::Moment => is_moment(value),
        }
    }

    /// What a text of this column is as a value.
    #[must_use]
    pub fn cell_of(self, text: &str) -> Cell {
        let short = letters::trimmed(text);
        let real = |text: &str| is_number(text).then(|| real_from(text));
        let found = match self {
            Self::Text => return Cell::text(text),
            // Only the beginning of the file has been looked at, so that there can be numbers with decimals further down.
            Self::Whole if is_plain_whole(short) => Some(long::whole_from(short)),
            Self::Whole | Self::Real => real(short),
            Self::RealWithComma => real(&short.replacen(',', ".", 1)),
            Self::Boolean => yes_or_no(short).map(Cell::Bool),
            Self::Date => is_date(short).then(|| Cell::text(short)),
            Self::Moment => is_moment(short).then(|| Cell::text(short)),
        };
        found.unwrap_or_else(|| {
            if is_missing(short) {
                Cell::Nothing
            } else {
                Cell::text(text)
            }
        })
    }
}

fn are_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// What begins with a 0 or a + is a code or a phone number, and has to stay as it is.
fn is_plain_whole(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    is_whole(text) && (digits == "0" || !digits.starts_with('0'))
}

fn is_number(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    let (number, power) = digits
        .split_once(['e', 'E'])
        .map_or((digits, None), |(number, power)| (number, Some(power)));
    let is_power = power.is_none_or(|power| are_digits(power.strip_prefix(['+', '-']).unwrap_or(power)));
    let is_good = match number.split_once('.') {
        Some(("", behind)) => are_digits(behind),
        Some((before, behind)) => is_plain_whole(before) && !before.starts_with('-') && are_digits(behind),
        None => is_plain_whole(number) && !number.starts_with('-'),
    };
    is_good && is_power
}

fn yes_or_no(text: &str) -> Option<bool> {
    match text {
        "true" | "True" | "TRUE" => Some(true),
        "false" | "False" | "FALSE" => Some(false),
        _ => None,
    }
}

/// Whether a text has just these signs, where 0 stands for any digit.
fn is_like(text: &[u8], pattern: &[u8]) -> bool {
    let fits = |(byte, sign): (&u8, &u8)| {
        if *sign == b'0' {
            byte.is_ascii_digit()
        } else {
            byte == sign
        }
    };
    text.len() == pattern.len() && text.iter().zip(pattern).all(fits)
}

fn is_date(text: &str) -> bool {
    is_like(text.as_bytes(), b"0000-00-00")
}

fn is_moment(text: &str) -> bool {
    let bytes = text.as_bytes();
    let Some((date, rest)) = bytes.split_at_checked(10) else {
        return false;
    };
    let Some((b'T' | b' ', rest)) = rest.split_first() else {
        return false;
    };
    let Some((time, mut rest)) = rest.split_at_checked(5) else {
        return false;
    };
    if !is_like(date, b"0000-00-00") || !is_like(time, b"00:00") {
        return false;
    }
    if let Some((seconds, behind)) = rest.split_at_checked(3).filter(|(seconds, _)| is_like(seconds, b":00")) {
        debug_assert_eq!(seconds.len(), 3);
        rest = behind;
        if let Some((b'.', parts)) = rest.split_first() {
            let count = parts.iter().take_while(|byte| byte.is_ascii_digit()).count();
            if count == 0 {
                return false;
            }
            rest = parts.get(count..).unwrap_or_default();
        }
    }
    let is_zone = |zone: &[u8]| {
        matches!(zone.first(), Some(b'+' | b'-')) && {
            let ahead = zone.get(1..).unwrap_or_default();
            is_like(ahead, b"00:00") || is_like(ahead, b"0000")
        }
    };
    rest.is_empty() || rest == b"Z" || is_zone(rest)
}

/// Whether it is what programs write between numbers and dates where there is none. Between texts it can mean something.
fn is_missing(text: &str) -> bool {
    matches!(
        text,
        "" | "-" | "NA" | "N/A" | "n/a" | "NaN" | "nan" | "NULL" | "null" | "None" | "\\N"
    )
}

/// The type of a column with these values. In some files, a comma is what stands before the decimals.
pub fn kind_of<'a>(values: impl Iterator<Item = Option<&'a str>>, has_commas: bool) -> Kind {
    let known: Vec<&str> = values
        .flatten()
        .map(letters::trimmed)
        .filter(|value| !is_missing(value))
        .collect();
    if known.is_empty() {
        return Kind::Text;
    }
    // Elsewhere, 1,234 can be more than a thousand.
    let is_clear = has_commas || known.iter().any(|value| has_odd_end(value));
    let mut all = KINDS.iter().filter(|kind| is_clear || **kind != Kind::RealWithComma);
    let kind = all.find(|kind| known.iter().all(|value| kind.has_look_of(value)));
    kind.copied().unwrap_or(Kind::Text)
}

/// Whether as many digits stand behind the last comma as never do behind one that only parts the thousands.
fn has_odd_end(value: &str) -> bool {
    let end = value.rsplit_once(',').map(|(_, end)| end);
    end.is_some_and(|end| are_digits(end) && end.len() != 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(values: &[&str], has_commas: bool) -> Kind {
        kind_of(values.iter().map(|value| Some(*value)).chain([None]), has_commas)
    }

    #[test]
    fn a_column_is_what_all_of_its_values_look_like() {
        for (values, is) in [
            (&["1", "-20", " 3 ", "NA"][..], Kind::Whole),
            (&["007", "1"], Kind::Text),
            (&["1", "2.5", ".5", "1e9", "-1.5E-3"], Kind::Real),
            (&["1,5", "2"], Kind::RealWithComma),
            (&["1,234", "5"], Kind::Text),
            (&["true", "FALSE"], Kind::Boolean),
            (&["tRue"], Kind::Text),
            (&["2026-10-01", "null"], Kind::Date),
            (
                &[
                    "2026-10-01 12:30",
                    "2026-10-01T12:30:05.25Z",
                    "2026-10-01 12:30:00+02:00",
                ],
                Kind::Moment,
            ),
            (&["2026-10-01 12:30:", "x"], Kind::Text),
            (&["", "-"], Kind::Text),
        ] {
            assert_eq!(kind(values, false), is, "{values:?}");
        }
        assert_eq!(kind(&["1,234", "5"], true), Kind::RealWithComma);
    }

    #[test]
    fn what_looks_otherwise_stays_a_text() {
        for (kind, text, cell) in [
            (Kind::Whole, " 12 ", Cell::Whole(12)),
            (Kind::Whole, "1.50", Cell::Decimal("1.50".into())),
            (Kind::Whole, "n/a", Cell::Nothing),
            (Kind::Whole, " many ", Cell::text(" many ")),
            (Kind::RealWithComma, "1,5", Cell::Real(1.5)),
            (Kind::Boolean, "True", Cell::Bool(true)),
            (Kind::Date, " 2026-10-01", Cell::text("2026-10-01")),
            (Kind::Text, " NA ", Cell::text(" NA ")),
        ] {
            assert_eq!(kind.cell_of(text), cell, "{text}");
        }
    }
}
