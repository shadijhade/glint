//! How something comes again and again: "FREQ=MONTHLY;BYDAY=2TU;COUNT=10" (RFC 5545, 3.3.10).

use super::days::{DayTime, day_of_year, day_time_in, month_name, own_moment, start_of, weekday_at, weekday_name};
use glint_num::{nearest_f64, saturating_i64, saturating_usize};
use glint_plugin::format::{self, Clock};
use glint_plugin::letters::trimmed;
use glint_plugin::{js, say};

/// A day of the week, and which one of them in a month.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Weekday {
    /// 2 for the second one, and -1 for the last. 0 means each.
    pub nth: f64,
    /// From 0 for Sunday.
    pub weekday: usize,
}

/// How something comes again.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    /// "WEEKLY", and the like.
    pub each: String,
    /// 2 is for every second week.
    pub interval: f64,
    /// On which days of the week.
    pub weekdays: Vec<Weekday>,
    /// On which days of a month. -1 is the last one.
    pub month_days: Vec<f64>,
    /// In which months.
    pub months: Vec<f64>,
    /// How many times.
    pub count: Option<f64>,
    /// Up to when.
    pub until: Option<DayTime>,
}

const WEEKDAYS: [&str; 7] = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];

/// The rule that a value is.
#[must_use]
pub fn rule_in(value: &str) -> Option<Rule> {
    let value = value.to_uppercase();
    let parts: Vec<(&str, &str)> = value
        .split(';')
        .map(|part| {
            let mut pieces = part.split('=');
            (pieces.next().unwrap_or_default(), pieces.next().unwrap_or_default())
        })
        .collect();
    // The last one of two with the same name counts.
    let of = |name: &str| {
        parts
            .iter()
            .rev()
            .find(|(own, _)| *own == name)
            .map(|(_, value)| *value)
    };
    let numbers = |name: &str| {
        let numbers = of(name).into_iter().flat_map(|value| value.split(',')).map(js::number);
        numbers
            .filter(|number| *number != 0.0 && !number.is_nan())
            .collect::<Vec<f64>>()
    };
    let each = of("FREQ").filter(|each| !each.is_empty())?;
    let position = numbers("BYSETPOS").first().copied().unwrap_or(0.0);
    let weekdays = of("BYDAY")
        .into_iter()
        .flat_map(|value| value.split(','))
        .filter_map(|part| {
            let (nth, weekday) = weekday_in(part)?;
            let nth = if nth == 0.0 || nth.is_nan() { position } else { nth };
            Some(Weekday { nth, weekday })
        });
    Some(Rule {
        each: each.to_owned(),
        interval: numbers("INTERVAL").first().copied().unwrap_or(1.0),
        weekdays: weekdays.collect(),
        month_days: numbers("BYMONTHDAY"),
        months: numbers("BYMONTH")
            .into_iter()
            .filter(|month| (1.0..=12.0).contains(month))
            .collect(),
        count: numbers("COUNT").first().copied(),
        until: day_time_in(of("UNTIL").unwrap_or_default()),
    })
}

/// "2TU": which one, and the day.
fn weekday_in(part: &str) -> Option<(f64, usize)> {
    let part = trimmed(part);
    let at = part.len().checked_sub(2)?;
    let weekday = WEEKDAYS.iter().position(|own| Some(*own) == part.get(at..))?;
    let nth = part.get(..at)?;
    let digits = nth.strip_prefix(['+', '-']).unwrap_or(nth);
    let is_number = digits.len() <= 2 && digits.bytes().all(|digit| digit.is_ascii_digit());
    is_number.then(|| (js::number(nth), weekday))
}

/// The day of a month that is the first or the last one of its kind there, as a clock in UTC has its start.
#[must_use]
pub fn nth_weekday(year: i64, month: i64, Weekday { nth, weekday }: Weekday) -> f64 {
    let (nth, weekday) = (saturating_i64(nth), i64::try_from(weekday).unwrap_or(0));
    let day_at = |clock: f64| i64::try_from(weekday_at(clock)).unwrap_or(0);
    // From the first day of the month on, or for the last one back from the day before the next month.
    if nth < 0 {
        let edge = start_of(year + i64::from(month == 12), month % 12 + 1, 1) - super::days::DAY;
        let away = (weekday - day_at(edge) - 7) % 7;
        return edge + nearest_f64(away + 7 * (nth + 1)) * super::days::DAY;
    }
    let edge = start_of(year, month, 1);
    let away = (weekday - day_at(edge) + 7) % 7;
    edge + nearest_f64(away + 7 * (nth.max(1) - 1)) * super::days::DAY
}

/// The rule in words, for something that begins then. What isn't said of it is empty.
#[must_use]
pub fn in_words(rule: &Rule, begin: Option<&DayTime>) -> Vec<(String, String)> {
    let weekdays = rule.weekdays.iter().map(|weekday| weekday_in_words(*weekday));
    let on_days: Vec<String> = weekdays
        .chain(rule.month_days.iter().map(|day| month_day_in_words(*day)))
        .collect();
    let usual = begin
        .filter(|_| on_days.is_empty())
        .map(|begin| usual_day(rule, begin))
        .unwrap_or_default();
    let on_days = format::list(on_days);
    vec![
        (say!("Repeats"), each_in_words(rule)),
        (say!("On"), if on_days.is_empty() { usual } else { on_days }),
        (
            say!("In"),
            format::list(rule.months.iter().map(|month| month_name(saturating_usize(*month)))),
        ),
        (
            say!("Times"),
            rule.count.map(|count| format::number(count, 3)).unwrap_or_default(),
        ),
        (say!("Until"), rule.until.as_ref().map(last_day).unwrap_or_default()),
    ]
}

fn last_day(until: &DayTime) -> String {
    let clock = until.clock();
    format::date(if until.is_utc { clock } else { own_moment(clock) }, Clock::None)
}

/// On which day it is if the rule doesn't say it.
fn usual_day(rule: &Rule, begin: &DayTime) -> String {
    match rule.each.as_str() {
        "WEEKLY" => weekday_name(weekday_at(begin.clock())),
        "MONTHLY" => month_day_in_words(nearest_f64(begin.day)),
        "YEARLY" if rule.months.is_empty() => day_of_year(begin),
        _ => String::new(),
    }
}

fn each_in_words(rule: &Rule) -> String {
    let n = rule.interval;
    let is_each = n <= 1.0;
    match rule.each.as_str() {
        "DAILY" if is_each => say!("Every day"),
        "DAILY" => say!("Every {n} days", n = n),
        "WEEKLY" if is_each => say!("Every week"),
        "WEEKLY" => say!("Every {n} weeks", n = n),
        "MONTHLY" if is_each => say!("Every month"),
        "MONTHLY" => say!("Every {n} months", n = n),
        "YEARLY" if is_each => say!("Every year"),
        "YEARLY" => say!("Every {n} years", n = n),
        _ => say!("Several times a day"),
    }
}

fn weekday_in_words(Weekday { nth, weekday }: Weekday) -> String {
    let day = weekday_name(weekday);
    // It is a whole number but for nonsense.
    match if nth.fract() == 0.0 {
        saturating_i64(nth)
    } else {
        i64::MAX
    } {
        0 => day,
        1 => say!("the first {weekday}", weekday = day),
        2 => say!("the second {weekday}", weekday = day),
        3 => say!("the third {weekday}", weekday = day),
        4 => say!("the fourth {weekday}", weekday = day),
        -1 => say!("the last {weekday}", weekday = day),
        _ => say!("{weekday} number {n}", weekday = day, n = nth),
    }
}

fn month_day_in_words(day: f64) -> String {
    if day > 0.0 {
        say!("day {n} of the month", n = day)
    } else if (-1.0..0.0).contains(&day) {
        say!("the last day of the month")
    } else {
        say!("{n} days before the end of the month", n = -1.0 - day)
    }
}
