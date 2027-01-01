//! Dates and times. Files count them from the beginning of 1970, and here they are texts, which sort as they should.

use super::broken::broken;
use super::long::whole_from_wide;
use super::values::Cell;
use glint_plugin::fault::Done;
use std::fmt::Write as _;

/// The seconds of a day.
const DAY: i64 = 86_400;

/// A unit of time, and how many of it are in a second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unit {
    /// What it is called: "ms".
    pub name: &'static str,
    /// How many there are in a second.
    pub per_second: i64,
}

const UNITS: [Unit; 4] = [
    Unit {
        name: "s",
        per_second: 1,
    },
    Unit {
        name: "ms",
        per_second: 1_000,
    },
    Unit {
        name: "µs",
        per_second: 1_000_000,
    },
    Unit {
        name: "ns",
        per_second: 1_000_000_000,
    },
];

/// The unit with this number. Parquet and Arrow have the same numbers for them.
///
/// # Errors
///
/// When none has it.
pub fn unit_of(number: i64) -> Done<Unit> {
    usize::try_from(number)
        .ok()
        .and_then(|number| UNITS.get(number))
        .copied()
        .ok_or_else(broken)
}

/// The year, the month from 1 on and the day that are so many days after the first one of 1970.
#[must_use]
pub fn civil_from(days: i64) -> (i64, u32, u32) {
    // Counted from the first of March of the year 0, in cycles of 400 years.
    let days = days + 719_468;
    let (cycle, of_cycle) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (of_cycle - of_cycle / 1_460 + of_cycle / 36_524 - of_cycle / 146_096) / 365;
    let of_year = of_cycle - (365 * year + year / 4 - year / 100);
    let part = (5 * of_year + 2) / 153;
    let day = of_year - (153 * part + 2) / 5 + 1;
    let month = if part < 10 { part + 3 } else { part - 9 };
    let small = |number: i64| u32::try_from(number).unwrap_or_default();
    (year + cycle * 400 + i64::from(month <= 2), small(month), small(day))
}

/// How many days after the first one of 1970 this date is. The month begins with 1, and both it and the day can lie outside
/// of the year and the month.
#[must_use]
pub fn days_from(year: i64, month: i64, day: i64) -> i64 {
    let (year, month) = (year + (month - 1).div_euclid(12), (month - 1).rem_euclid(12) + 1);
    let year = if month <= 2 { year - 1 } else { year };
    let (cycle, of_cycle) = (year.div_euclid(400), year.rem_euclid(400));
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    cycle * 146_097 + of_cycle * 365 + of_cycle / 4 - of_cycle / 100 + of_year - 719_468
}

/// Writes a date as scripts do: "2026-10-01", and "+012026-10-01" beyond the year 9999.
pub fn write_date(to: &mut String, days: i64) {
    let (year, month, day) = civil_from(days);
    let _ = if let 0..=9_999 = year {
        write!(to, "{year:04}-{month:02}-{day:02}")
    } else {
        let sign = if year < 0 { '-' } else { '+' };
        write!(to, "{sign}{:06}-{month:02}-{day:02}", year.abs())
    };
}

/// Whether there is a date so many days after the first one of 1970. Scripts have none that is farther away, and some
/// programs write such a number for "always" and "never".
fn is_date(days: i64) -> bool {
    days.unsigned_abs() <= 100_000_000
}

/// The date so many days after the first one of 1970: "2026-10-01".
#[must_use]
pub fn date_of(days: i64) -> Cell {
    if !is_date(days) {
        return Cell::Whole(days);
    }
    let mut date = String::with_capacity(10);
    write_date(&mut date, days);
    Cell::text(date)
}

/// Writes the time of the day: "12:34:56.789". There are so many units in a second.
pub fn write_time(to: &mut String, units: i64, per_second: i64) {
    let (seconds, rest) = (units.div_euclid(per_second), units % per_second);
    let (hours, minutes) = (seconds.div_euclid(3_600), seconds.div_euclid(60) % 60);
    let _ = write!(to, "{}:{}:{}", two(hours), two(minutes), two(seconds % 60));
    if rest != 0 {
        to.push('.');
        write_fraction(to, rest, per_second);
    }
}

/// A number with two digits at least, and its sign among them as scripts pad one.
fn two(number: i64) -> String {
    format!("{:0>2}", number.to_string())
}

/// The time of the day.
#[must_use]
pub fn time_of(units: i64, per_second: i64) -> Cell {
    let mut time = String::with_capacity(8);
    write_time(&mut time, units, per_second);
    Cell::text(time)
}

/// Date and time: "2026-10-01 12:34:56.789".
#[must_use]
pub fn moment_of(units: i64, per_second: i64) -> Cell {
    let per_day = per_second * DAY;
    let (days, rest) = (units.div_euclid(per_day), units.rem_euclid(per_day));
    if is_date(days) {
        written(days, rest, per_second)
    } else {
        Cell::Whole(units)
    }
}

fn written(days: i64, rest: i64, per_second: i64) -> Cell {
    let mut moment = String::with_capacity(29);
    write_date(&mut moment, days);
    moment.push(' ');
    write_time(&mut moment, rest, per_second);
    Cell::text(moment)
}

/// The same for units of which there can be more than 64 bits hold.
#[must_use]
pub fn moment_of_wide(units: i128, per_second: i64) -> Cell {
    if let Ok(units) = i64::try_from(units) {
        return moment_of(units, per_second);
    }
    let per_day = i128::from(per_second * DAY);
    match (
        i64::try_from(units.div_euclid(per_day)),
        i64::try_from(units.rem_euclid(per_day)),
    ) {
        (Ok(days), Ok(rest)) if is_date(days) => written(days, rest, per_second),
        _ => whole_from_wide(units),
    }
}

/// A length of time as ISO 8601 writes it: "P1M2DT3.5S" is a month, two days and three and a half seconds.
#[must_use]
pub fn span_of(months: i64, days: i64, units: i128, per_second: i64) -> Cell {
    let wide = i128::from(per_second);
    let (seconds, rest) = (units / wide, units % wide);
    let mut span = String::from("P");
    for (count, letter) in [(months, 'M'), (days, 'D')] {
        if count != 0 {
            let _ = write!(span, "{count}{letter}");
        }
    }
    if units == 0 && span.len() > 1 {
        return Cell::text(span);
    }
    let sign = if units < 0 && seconds == 0 { "-" } else { "" };
    let _ = write!(span, "T{sign}{seconds}");
    if rest != 0 {
        span.push('.');
        write_fraction(&mut span, i64::try_from(rest.abs()).unwrap_or_default(), per_second);
    }
    span.push('S');
    Cell::text(span)
}

/// The digits behind the point, without the zeros at their end.
fn write_fraction(to: &mut String, rest: i64, per_second: i64) {
    let width = usize::try_from(per_second.ilog10()).unwrap_or_default();
    let digits = format!("{:0>width$}", rest.to_string());
    to.push_str(digits.trim_end_matches('0'));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(cell: Cell) -> String {
        match cell {
            Cell::Text(text) => text.to_string(),
            other => format!("{other:?}"),
        }
    }

    #[test]
    fn days_are_dates_and_back() {
        for (days, date) in [
            (0, "1970-01-01"),
            (-1, "1969-12-31"),
            (20_727, "2026-10-01"),
            (11_016, "2000-02-29"),
            (-719_528, "0000-01-01"),
            (-719_529, "-000001-12-31"),
            (2_932_897, "+010000-01-01"),
            (100_000_000, "+275760-09-13"),
            (-100_000_000, "-271821-04-20"),
        ] {
            assert_eq!(text(date_of(days)), date);
            let (year, month, day) = civil_from(days);
            assert_eq!(days_from(year, i64::from(month), i64::from(day)), days);
        }
        assert_eq!(date_of(100_000_001), Cell::Whole(100_000_001));
        // The 31st of a shorter month is a day of the next one.
        assert_eq!(text(date_of(days_from(2026, 14, 31))), "2027-03-03");
    }

    #[test]
    fn moments_have_as_many_digits_as_they_need() {
        assert_eq!(text(moment_of(1_790_858_096_789, 1_000)), "2026-10-01 12:34:56.789");
        assert_eq!(text(moment_of(-1, 1_000_000_000)), "1969-12-31 23:59:59.999999999");
        assert_eq!(text(moment_of(0, 1)), "1970-01-01 00:00:00");
        assert_eq!(moment_of(i64::MAX, 1), Cell::Whole(i64::MAX));
        let year_3000 = 32_503_680_000_i128 * 1_000_000_000;
        assert_eq!(
            text(moment_of_wide(year_3000 + 5, 1_000_000_000)),
            "3000-01-01 00:00:00.000000005"
        );
        assert_eq!(
            moment_of_wide(i128::from(i64::MAX) + 1, 1),
            Cell::Long("9223372036854775808".into())
        );
        assert_eq!(text(time_of(45_296_500, 1_000)), "12:34:56.5");
        assert_eq!(text(time_of(90_000, 1)), "25:00:00");
    }

    #[test]
    fn a_length_of_time_has_months_days_and_seconds() {
        assert_eq!(text(span_of(1, 2, 3_500, 1_000)), "P1M2DT3.5S");
        assert_eq!(text(span_of(0, 0, 0, 1)), "PT0S");
        assert_eq!(text(span_of(0, 3, 0, 1)), "P3D");
        assert_eq!(text(span_of(0, 0, -250, 1_000)), "PT-0.25S");
        assert_eq!(text(span_of(-2, 0, -1_500, 1_000)), "P-2MT-1.5S");
        assert!(unit_of(3).is_ok_and(|unit| unit.name == "ns") && unit_of(4).is_err());
    }
}
