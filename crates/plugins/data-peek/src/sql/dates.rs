//! SQL's functions of dates and times. A moment is in milliseconds since 1970, and in UTC if nothing else is said.

use super::maths::number_in;
use super::numbers::text_of;
use super::scalar::{ANY, Scalar, taking};
use crate::data::moments::{civil_from, days_from};
use crate::data::values::Cell;
use glint_num::{nearest_f64, saturating_i64};
use glint_plugin::fault::Done;
use glint_plugin::format::ahead_at;
use glint_plugin::{js, letters, run};
use std::fmt::Write as _;

/// How many milliseconds a day has.
const DAY: f64 = 86_400_000.0;

/// 1970 in days since noon on 24 November 4714 BC, from which `SQLite` counts.
const DAYS_BEFORE_1970: f64 = 2_440_587.5;

/// The first moment of the year 0 and the last one of 9999. `SQLite` goes no further.
const FIRST: f64 = -62_167_219_200_000.0;
const LAST: f64 = 253_402_300_799_999.0;

/// Where a time is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Zone {
    Utc,
    Here,
}

/// A moment.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Moment {
    ms: f64,
    /// What was given instead of a text, for as long as its meaning is open.
    number: Option<f64>,
    /// Where its time is from, if somebody has said it.
    zone: Option<Zone>,
    with_parts: bool,
}

impl Moment {
    const fn at(ms: f64) -> Self {
        Self {
            ms,
            number: None,
            zone: None,
            with_parts: false,
        }
    }
}

/// A moment as the calendar and the clock have it.
struct Date {
    ms: i64,
    year: i64,
    month: i64,
    day: i64,
    /// How many days it is since the first one of 1970, and how many milliseconds of this one have gone by.
    days: i64,
    of_day: i64,
}

impl Date {
    fn of(ms: f64) -> Self {
        /// How many milliseconds a day has.
        const DAY: i64 = 86_400_000;
        let ms = saturating_i64(ms);
        let (days, of_day) = (ms.div_euclid(DAY), ms.rem_euclid(DAY));
        let (year, month, day) = civil_from(days);
        Self {
            ms,
            year,
            month: month.into(),
            day: day.into(),
            days,
            of_day,
        }
    }

    const fn hours(&self) -> i64 {
        self.of_day / 3_600_000
    }

    const fn minutes(&self) -> i64 {
        self.of_day / 60_000 % 60
    }

    const fn seconds(&self) -> i64 {
        self.of_day / 1_000 % 60
    }

    /// The day of the week, from Monday as 0 on.
    const fn since_monday(&self) -> i64 {
        (self.days + 3).rem_euclid(7)
    }

    /// The same from Sunday as 0 on.
    const fn since_sunday(&self) -> i64 {
        (self.days + 4).rem_euclid(7)
    }

    /// How many days have gone by in the year.
    fn of_year(&self) -> i64 {
        self.days - days_from(self.year, 1, 1)
    }

    /// The Thursday of the same week: a week belongs to the year that this day is in.
    fn thursday(&self) -> Self {
        Self::of(nearest_f64(self.days + 3 - self.since_monday()) * DAY)
    }

    fn write_date(&self, to: &mut String) {
        let _ = write!(to, "{:04}-{:02}-{:02}", self.year, self.month, self.day);
    }

    fn write_time(&self, to: &mut String, with_parts: bool) {
        let _ = write!(to, "{:02}:{:02}:{:02}", self.hours(), self.minutes(), self.seconds());
        if with_parts {
            let _ = write!(to, ".{:03}", self.of_day % 1_000);
        }
    }

    /// The days since noon on 24 November 4714 BC.
    fn julian(&self) -> f64 {
        nearest_f64(self.ms) / DAY + DAYS_BEFORE_1970
    }
}

/// When a day begins. The month can be any number, and so can the day.
fn day_at(year: i64, month: i64, day: i64) -> f64 {
    nearest_f64(days_from(year, month, day)) * DAY
}

/// The moment that a function is given: a date and time, a number of days or "now", and what is changed of that.
fn moment_of(values: &[Cell]) -> Done<Option<Moment>> {
    let now = [Cell::text("now")];
    let (from, changes) = values.split_first().unwrap_or((&now[0], &[]));
    if from.is_nothing() {
        return Ok(None);
    }
    let Some(mut moment) = read_moment(from)? else {
        return Ok(None);
    };
    for change in changes {
        if change.is_nothing() || !applies(&letters::trimmed(&text_of(change)?).to_lowercase(), &mut moment) {
            return Ok(None);
        }
    }
    Ok(Some(moment).filter(|moment| (FIRST..=LAST).contains(&moment.ms)))
}

fn read_moment(from: &Cell) -> Done<Option<Moment>> {
    if let Some(number) = number_in(from)? {
        let number = number.real();
        return Ok(Some(Moment {
            number: Some(number),
            ..Moment::at(js::round((number - DAYS_BEFORE_1970) * DAY))
        }));
    }
    let text = text_of(from)?;
    let text = letters::trimmed(&text);
    if text.eq_ignore_ascii_case("now") {
        return Ok(Some(Moment {
            zone: Some(Zone::Utc),
            ..Moment::at(run::date())
        }));
    }
    Ok(read_text(text))
}

/// The number that so many digits are at the beginning of a text, and what stands behind them.
fn digits(text: &str, count: usize) -> Option<(i64, &str)> {
    let (digits, rest) = text.split_at_checked(count)?;
    let is_number = digits.bytes().all(|byte| byte.is_ascii_digit());
    Some((digits.parse().ok().filter(|_| is_number)?, rest))
}

/// The number with two digits behind a sign.
fn two_behind(text: &str, sign: char) -> Option<(i64, &str)> {
    digits(text.strip_prefix(sign)?, 2)
}

/// A date such as 2026-10-01, and what stands behind it, which has to be a time.
fn read_date(text: &str) -> Option<([i64; 3], &str)> {
    let (year, rest) = digits(text, 4)?;
    let (month, rest) = two_behind(rest, '-')?;
    let (day, rest) = two_behind(rest, '-')?;
    let time = rest.trim_start_matches([' ', 'T', 't']);
    let is_right =
        rest.is_empty() || (time.len() < rest.len() && time.starts_with(|first: char| first.is_ascii_digit()));
    is_right.then_some(([year, month, day], time))
}

/// A time such as 12:30, 12:30:05.25Z or 12:30+02:00 in milliseconds of the day, and whether it says where it is from.
fn read_time(text: &str) -> Option<(f64, bool)> {
    let (hours, rest) = digits(text, 2)?;
    let (minutes, mut rest) = two_behind(rest, ':')?;
    let (mut seconds, mut thousandths) = (0, 0.0);
    if let Some((found, behind)) = two_behind(rest, ':') {
        (seconds, rest) = (found, behind);
        let count = rest
            .strip_prefix('.')
            .map_or(0, |parts| parts.bytes().take_while(u8::is_ascii_digit).count());
        if count > 0 {
            let (parts, behind) = rest.split_at(count + 1);
            // The end of a second isn't rounded up: 23:59:59.9999 is still on the same day.
            thousandths = js::round(format!("0{parts}").parse::<f64>().unwrap_or(0.0).min(0.999) * 1_000.0);
            rest = behind;
        }
    }
    let zone = rest.trim_start_matches(letters::is_space);
    let ahead = if rest.is_empty() || zone.eq_ignore_ascii_case("z") {
        0
    } else {
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let (hours, behind) = two_behind(zone, '+').or_else(|| two_behind(zone, '-'))?;
        let (minutes, behind) = two_behind(behind, ':')?;
        if !behind.is_empty() {
            return None;
        }
        sign * (hours * 60 + minutes)
    };
    if hours > 24 || minutes > 59 || seconds > 59 {
        return None;
    }
    let ms = ((hours * 60 + minutes - ahead) * 60 + seconds) * 1_000;
    Some((nearest_f64(ms) + thousandths, !rest.is_empty()))
}

fn read_text(text: &str) -> Option<Moment> {
    let date = read_date(text);
    let ([year, month, day], rest) = date.unwrap_or(([2000, 1, 1], text));
    let (of_day, has_zone) = match read_time(rest) {
        Some(time) => time,
        None if rest.is_empty() && date.is_some() => (0.0, false),
        None => return None,
    };
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(Moment {
        zone: has_zone.then_some(Zone::Utc),
        ..Moment::at(day_at(year, month, day) + of_day)
    })
}

/// Changes the moment as a text says, such as "+1 month" or "start of year". Says whether it has understood that.
fn applies(change: &str, moment: &mut Moment) -> bool {
    let number = moment.number.take();
    if matches!(change, "unixepoch" | "auto" | "julianday") {
        let Some(number) = number else { return false };
        // With "auto", small numbers are days.
        let are_days = change == "julianday" || (change == "auto" && (0.0..5_373_484.5).contains(&number));
        if !are_days {
            moment.ms = js::round(number * 1_000.0);
        }
        return true;
    }
    // What is beyond all dates has none that could be changed.
    if moment.ms.abs() > 8.64e15 {
        return false;
    }
    let date = Date::of(moment.ms);
    match change {
        "start of day" => moment.ms = day_at(date.year, date.month, date.day),
        "start of month" => moment.ms = day_at(date.year, date.month, 1),
        "start of year" => moment.ms = day_at(date.year, 1, 1),
        "localtime" => {
            if moment.zone != Some(Zone::Here) {
                moment.ms += ahead_at(moment.ms);
            }
            moment.zone = Some(Zone::Here);
        }
        "utc" => {
            if moment.zone != Some(Zone::Utc) {
                // By how much UTC is behind when it is this time here.
                moment.ms -= ahead_at(moment.ms - ahead_at(moment.ms));
            }
            moment.zone = Some(Zone::Utc);
        }
        "subsec" | "subsecond" => moment.with_parts = true,
        _ => return moves(change, moment, &date) || goes_to_weekday(change, moment, &date),
    }
    true
}

/// Goes on or back in time: by "-3 days", or by "+02:30".
fn moves(change: &str, moment: &mut Moment, date: &Date) -> bool {
    if let Some(by) = clock_in(change) {
        moment.ms += by;
        return true;
    }
    let digits = change.strip_prefix(['+', '-']).unwrap_or(change);
    let whole = digits.bytes().take_while(u8::is_ascii_digit).count();
    let parts = digits
        .get(whole..)
        .and_then(|rest| rest.strip_prefix('.'))
        .map_or(0, |parts| parts.bytes().take_while(u8::is_ascii_digit).count());
    let length = change.len() - digits.len() + whole + if parts > 0 { parts + 1 } else { 0 };
    let (written, unit) = change.split_at(length);
    let Some(by) = written.parse::<f64>().ok().filter(|_| whole > 0) else {
        return false;
    };
    let unit = unit.trim_start_matches(letters::is_space);
    let months = match unit.strip_suffix('s').unwrap_or(unit) {
        "second" => {
            moment.ms += js::round(by * 1_000.0);
            return true;
        }
        "minute" => {
            moment.ms += js::round(by * 60_000.0);
            return true;
        }
        "hour" => {
            moment.ms += js::round(by * 3_600_000.0);
            return true;
        }
        "day" => {
            moment.ms += js::round(by * DAY);
            return true;
        }
        "month" => 1.0,
        "year" => 12.0,
        _ => return false,
    };
    // 31 January and a month is 2 or 3 March, as in SQLite. A part of a month has 30 days to go by.
    let month = saturating_i64((by.trunc() * months).clamp(-1e9, 1e9)) + date.month;
    let of_day = moment.ms - day_at(date.year, date.month, date.day);
    moment.ms = day_at(date.year, month, date.day) + of_day;
    moment.ms += js::round(by % 1.0 * if months > 1.0 { 365.0 } else { 30.0 } * DAY);
    true
}

/// How many milliseconds a change such as "+02:30" or "-00:00:01.5" goes on.
fn clock_in(change: &str) -> Option<f64> {
    let sign = if change.starts_with('-') { -1.0 } else { 1.0 };
    let (hours, rest) = two_behind(change, '+').or_else(|| two_behind(change, '-'))?;
    let (minutes, rest) = two_behind(rest, ':')?;
    let seconds = if rest.is_empty() {
        0.0
    } else {
        let (whole, parts) = two_behind(rest, ':')?;
        let is_right = parts.is_empty()
            || (parts.len() > 1 && parts.starts_with('.') && parts.bytes().skip(1).all(|byte| byte.is_ascii_digit()));
        format!("{whole}{parts}").parse().ok().filter(|_| is_right)?
    };
    Some(sign * (nearest_f64((hours * 60 + minutes) * 60) + seconds) * 1_000.0)
}

/// Goes on to the next Sunday, which is "weekday 0", or to another day of the week.
fn goes_to_weekday(change: &str, moment: &mut Moment, date: &Date) -> bool {
    let weekday = change
        .strip_prefix("weekday ")
        .and_then(|day| digits(day, 1))
        .filter(|(day, rest)| *day < 7 && rest.is_empty());
    let Some((weekday, _)) = weekday else { return false };
    moment.ms += nearest_f64((weekday - date.since_sunday() + 7) % 7) * DAY;
    true
}

/// Writes what strftime has for a letter behind a %. Whether it has something.
fn write_letter(to: &mut String, letter: char, date: &Date) -> bool {
    let hour_of_12 = (date.hours() + 11) % 12 + 1;
    let _ = match letter {
        'd' => write!(to, "{:02}", date.day),
        'e' => write!(to, "{:2}", date.day),
        'f' => write!(to, "{:02}.{:03}", date.seconds(), date.of_day % 1_000),
        'F' => {
            date.write_date(to);
            Ok(())
        }
        'G' => write!(to, "{:04}", date.thursday().year),
        'g' => write!(to, "{:02}", date.thursday().year % 100),
        'H' => write!(to, "{:02}", date.hours()),
        'I' => write!(to, "{hour_of_12:02}"),
        'j' => write!(to, "{:03}", date.of_year() + 1),
        'J' => write!(to, "{}", js::text(date.julian())),
        'k' => write!(to, "{:2}", date.hours()),
        'l' => write!(to, "{hour_of_12:2}"),
        'm' => write!(to, "{:02}", date.month),
        'M' => write!(to, "{:02}", date.minutes()),
        'p' => write!(to, "{}", if date.hours() < 12 { "AM" } else { "PM" }),
        'P' => write!(to, "{}", if date.hours() < 12 { "am" } else { "pm" }),
        'R' => write!(to, "{:02}:{:02}", date.hours(), date.minutes()),
        's' => write!(to, "{}", date.ms.div_euclid(1_000)),
        'S' => write!(to, "{:02}", date.seconds()),
        'T' => {
            date.write_time(to, false);
            Ok(())
        }
        'u' => write!(to, "{}", date.since_monday() + 1),
        'U' => write!(to, "{:02}", (date.of_year() - date.since_sunday() + 7) / 7),
        'V' => write!(to, "{:02}", date.thursday().of_year() / 7 + 1),
        'w' => write!(to, "{}", date.since_sunday()),
        'W' => write!(to, "{:02}", (date.of_year() - date.since_monday() + 7) / 7),
        'Y' => write!(to, "{:04}", date.year),
        '%' => write!(to, "%"),
        _ => return false,
    };
    true
}

fn strftime(values: &[Cell]) -> Done<Cell> {
    let Some((format, values)) = values.split_first() else {
        return Ok(Cell::Nothing);
    };
    let moment = moment_of(values)?;
    let Some(moment) = moment.filter(|_| !format.is_nothing()) else {
        return Ok(Cell::Nothing);
    };
    let (format, date) = (text_of(format)?, Date::of(moment.ms));
    let mut text = String::new();
    let mut letters = format.chars();
    while let Some(letter) = letters.next() {
        if letter != '%' {
            text.push(letter);
        } else if !letters
            .next()
            .is_some_and(|letter| write_letter(&mut text, letter, &date))
        {
            return Ok(Cell::Nothing);
        }
    }
    Ok(Cell::text(text))
}

/// What `say` says of the moment that is given.
fn of_moment(values: &[Cell], say: impl FnOnce(&Date, bool) -> Cell) -> Done<Cell> {
    let moment = moment_of(values)?;
    Ok(moment.map_or(Cell::Nothing, |moment| say(&Date::of(moment.ms), moment.with_parts)))
}

/// The text that `write` writes.
fn written(write: impl FnOnce(&mut String)) -> Cell {
    let mut text = String::with_capacity(23);
    write(&mut text);
    Cell::text(text)
}

/// All of them.
pub const DATES: &[Scalar] = &[
    taking("date", 0, ANY, |values, _| {
        of_moment(values, |date, _| written(|to| date.write_date(to)))
    }),
    taking("time", 0, ANY, |values, _| {
        of_moment(values, |date, with_parts| written(|to| date.write_time(to, with_parts)))
    }),
    taking("datetime", 0, ANY, |values, _| {
        of_moment(values, |date, with_parts| {
            written(|to| {
                date.write_date(to);
                to.push(' ');
                date.write_time(to, with_parts);
            })
        })
    }),
    taking("julianday", 0, ANY, |values, _| {
        of_moment(values, |date, _| Cell::Real(date.julian()))
    }),
    taking("unixepoch", 0, ANY, |values, _| {
        of_moment(values, |date, with_parts| {
            if with_parts {
                Cell::Real(nearest_f64(date.ms) / 1_000.0)
            } else {
                Cell::Whole(date.ms.div_euclid(1_000))
            }
        })
    }),
    taking("strftime", 1, ANY, |values, _| strftime(values)),
];

#[cfg(test)]
mod tests {
    use super::super::functions::scalar_by;
    use super::*;
    use crate::data::table::Collation;

    fn of(name: &str, values: &[&str]) -> Cell {
        let cells: Vec<Cell> = values
            .iter()
            .map(|value| value.parse().map_or_else(|_| Cell::text(*value), Cell::Real))
            .collect();
        scalar_by(name)
            .expect("there is one")
            .run(&cells, Collation::Binary)
            .expect("it never fails")
    }

    #[test]
    fn a_moment_is_read_and_changed() {
        for (name, values, is) in [
            ("date", &["2026-10-01 23:59:59.9999"][..], "2026-10-01"),
            ("datetime", &["2026-10-01T12:30"], "2026-10-01 12:30:00"),
            ("datetime", &["2026-10-01 12:30:05+02:00"], "2026-10-01 10:30:05"),
            ("datetime", &["12:30"], "2000-01-01 12:30:00"),
            ("datetime", &["2026-01-31", "+1 month"], "2026-03-03 00:00:00"),
            ("date", &["2024-02-29", "+1 year"], "2025-03-01"),
            ("date", &["2026-10-15", "start of month", "-1 day"], "2026-09-30"),
            ("date", &["2026-10-01", "weekday 0"], "2026-10-04"),
            ("datetime", &["2026-10-01", "+1.5 hours"], "2026-10-01 01:30:00"),
            ("datetime", &["2026-10-01", "-00:00:01"], "2026-09-30 23:59:59"),
            ("datetime", &["1790858096", "unixepoch"], "2026-10-01 12:34:56"),
            (
                "datetime",
                &["1790858096", "unixepoch", "+1 day"],
                "2026-10-02 12:34:56",
            ),
            ("datetime", &["1790858096", "auto"], "2026-10-01 12:34:56"),
            ("datetime", &["2461315.0"], "2026-10-01 12:00:00"),
            ("time", &["12:34:56.789", "subsec"], "12:34:56.789"),
            ("date", &["0000-01-01"], "0000-01-01"),
            ("date", &["9999-12-31"], "9999-12-31"),
            (
                "strftime",
                &["%Y %j %H:%M:%f %w %u %W %U %V %G %I %p %s %%", "2027-01-03 14:05:06.25"],
                "2027 003 14:05:06.250 0 7 00 01 53 2026 02 PM 1798985106 %",
            ),
            (
                "strftime",
                &["%J|%e|%k|%l|%P|%R|%T|%F|%g", "2026-10-01 00:00"],
                "2461314.5| 1| 0|12|am|00:00|00:00:00|2026-10-01|26",
            ),
        ] {
            assert_eq!(of(name, values), Cell::text(is), "{name} {values:?}");
        }
        for values in [
            &["2026-13-01"][..],
            &["2026-10-01 25:00"],
            &["x"],
            &["2026-10-01", "+1 week"],
            &["9999-12-31", "+1 day"],
            &["2026-1-1"],
            &["12:30", "unixepoch"],
            &["1790858096"],
            &["1790858096", "+1 day", "unixepoch"],
        ] {
            assert_eq!(of("date", values), Cell::Nothing, "{values:?}");
        }
        assert_eq!(of("strftime", &["%x", "2026-10-01"]), Cell::Nothing);
        assert_eq!(of("julianday", &["2026-10-01 12:00"]), Cell::Real(2_461_315.0));
        assert_eq!(of("unixepoch", &["1970-01-02"]), Cell::Whole(86_400));
    }

    #[test]
    fn this_pcs_time_and_back_is_the_same() {
        let there = of("datetime", &["2026-07-01 12:00", "localtime"]);
        let Cell::Text(there) = there else {
            panic!("it is a text")
        };
        assert_eq!(of("datetime", &[&there, "utc"]), Cell::text("2026-07-01 12:00:00"));
        // What is in UTC already stays so.
        assert_eq!(
            of("datetime", &["2026-07-01 12:00Z", "utc"]),
            Cell::text("2026-07-01 12:00:00")
        );
    }
}
