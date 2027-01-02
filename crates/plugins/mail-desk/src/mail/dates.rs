//! The moments in the head of a mail, in all the shapes that programs have written them in since 1982.

use glint_num::{nearest_f64, saturating_i64};
use glint_plugin::js;
use glint_plugin::letters::{is_space, is_word};

/// When something was sent.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sent {
    /// In milliseconds since 1970.
    pub time: f64,
    /// How many minutes the sender's clock was ahead of UTC, if that is known.
    pub offset: Option<i32>,
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// How many minutes a zone is ahead of UTC that is written by its name. The newer rules have numbers for all of them.
fn zone_called(name: &str) -> Option<i32> {
    Some(match name {
        "Z" | "UT" | "UTC" | "GMT" | "WET" => 0,
        "BST" | "CET" | "MET" | "MEZ" | "WEST" => 60,
        "CEST" | "MEST" | "MESZ" | "EET" | "SAST" => 120,
        "EEST" | "MSK" => 180,
        "IST" => 330,
        "HKT" | "SGT" | "AWST" => 480,
        "JST" | "KST" => 540,
        "AEST" => 600,
        "AEDT" => 660,
        "NZST" => 720,
        "NZDT" => 780,
        "AKST" => -540,
        "AKDT" | "PST" => -480,
        "HST" => -600,
        "PDT" | "MST" => -420,
        "MDT" | "CST" => -360,
        "CDT" | "EST" => -300,
        "EDT" => -240,
        _ => return None,
    })
}

struct Day {
    year: i32,
    month: i32,
    /// From 1 on.
    number: i32,
}

impl Day {
    fn checked(year: i32, month: i32, day: i32) -> Option<Self> {
        let is_day = (1..=12).contains(&month) && (1..=31).contains(&day) && year >= 1_900;
        is_day.then_some(Self {
            year,
            month,
            number: day,
        })
    }
}

/// No date is as long as this. What is longer isn't looked at.
const LONGEST: usize = 100;

/// Reads a text sign by sign. What it gives for a shape is behind that.
#[derive(Clone, Copy)]
struct Rest<'a>(&'a str);

impl<'a> Rest<'a> {
    /// A number of at least so many digits and at most so many, as many as there are.
    fn digits(self, least: usize, most: usize) -> Option<(&'a str, Self)> {
        let count = self.0.bytes().take(most).take_while(u8::is_ascii_digit).count();
        (count >= least).then(|| {
            let (digits, rest) = self.0.split_at(count);
            (digits, Self(rest))
        })
    }

    /// One of these signs.
    fn sign(self, signs: &[char]) -> Option<Self> {
        self.0.strip_prefix(signs).map(Self)
    }

    /// As many signs as there are of which `is` says so, and at least so many.
    fn run(self, least: usize, is: impl Fn(char) -> bool) -> Option<(&'a str, Self)> {
        let end = self.0.find(|sign| !is(sign)).unwrap_or(self.0.len());
        let (run, rest) = self.0.split_at(end);
        (run.chars().count() >= least).then_some((run, Self(rest)))
    }

    fn begins_with_digit(self) -> bool {
        self.0.starts_with(|sign: char| sign.is_ascii_digit())
    }
}

fn number(digits: &str) -> i32 {
    digits.parse().unwrap_or(0)
}

/// Every place in a text, with what stands before it and from there on.
fn places(text: &str) -> impl Iterator<Item = (&str, Rest<'_>)> {
    text.char_indices().map(|(at, _)| {
        let (before, rest) = text.split_at(at);
        (before, Rest(rest))
    })
}

/// A time of day, and where it stands.
struct Clock<'a> {
    before: &'a str,
    hours: i32,
    minutes: i32,
    seconds: i32,
    behind: &'a str,
}

impl<'a> Clock<'a> {
    /// The first one in a text: "10:11:12.123 PM", "10.11".
    fn find(text: &'a str) -> Option<Self> {
        places(text).find_map(|(before, rest)| {
            let hour = [2, 1].into_iter().find_map(|count| {
                let (hour, rest) = rest.digits(count, count)?;
                let (minute, rest) = rest.sign(&[':', '.'])?.digits(2, 2)?;
                Some((number(hour), number(minute), rest))
            });
            let (hour, minutes, mut rest) = hour?;
            let mut seconds = 0;
            if let Some((second, behind)) = rest.sign(&[':', '.']).and_then(|rest| rest.digits(2, 2)) {
                (seconds, rest) = (number(second), behind);
            }
            if let Some((_, behind)) = rest.sign(&['.', ',']).and_then(|rest| rest.digits(1, usize::MAX)) {
                rest = behind;
            }
            let (_, behind) = rest.run(0, is_space)?;
            // "am" or "pm", which is a word.
            let half = behind.0.get(..2).filter(|half| {
                let is_half = half.eq_ignore_ascii_case("am") || half.eq_ignore_ascii_case("pm");
                is_half && !behind.0.get(2..).is_some_and(|rest| rest.starts_with(is_word))
            });
            let is_evening = half.is_some_and(|half| half.eq_ignore_ascii_case("pm"));
            Some(Self {
                before,
                hours: hour % if half.is_some() { 12 } else { 24 } + if is_evening { 12 } else { 0 },
                minutes,
                seconds,
                behind: behind.0.get(half.map_or(0, str::len)..).unwrap_or_default(),
            })
        })
    }
}

/// How many days lie between the first one of 1970 and another one.
fn days_from_1970(year: i32, month: i32, day: i32) -> i64 {
    // Years are counted from March on, so that a day more or less is at their end.
    let year = i64::from(year) - i64::from(month <= 2);
    let (era, in_era) = (year.div_euclid(400), year.rem_euclid(400));
    let of_year = (153 * i64::from((month + 9) % 12) + 2) / 5 + i64::from(day) - 1;
    era * 146_097 + in_era * 365 + in_era / 4 - in_era / 100 + of_year - 719_468
}

/// How many days that month has.
fn days_in(year: i32, month: i32) -> i64 {
    let (next_year, next) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    days_from_1970(next_year, next, 1) - days_from_1970(year, month, 1)
}

/// The moment that a field names: "Thu, 24 Dec 2026 10:11:12 +0100 (CET)", "Thu Dec 24 10:11:12 2026", "24 Dec 26 10:11
/// EST" or "2026-12-24T10:11:12Z". Without a zone it is taken for UTC.
#[must_use]
pub fn moment_in(field: &str) -> Option<Sent> {
    let text = without_dots(js::first(field, LONGEST));
    let clock = Clock::find(&text);
    let before = clock.as_ref().map_or(text.as_str(), |clock| clock.before);
    let behind = clock.as_ref().map_or("", |clock| clock.behind);
    let day = day_in(&format!("{before} {}", year_behind(behind)))?;
    let (hours, minutes, seconds) = clock
        .as_ref()
        .map_or((0, 0, 0), |clock| (clock.hours, clock.minutes, clock.seconds));
    let seconds = i64::from(hours) * 3_600 + i64::from(minutes) * 60 + i64::from(seconds);
    // Too many days for a month lead into the next one, and so do too many minutes.
    if i64::from(day.number) > days_in(day.year, day.month) || seconds >= 86_400 {
        return None;
    }
    let local = days_from_1970(day.year, day.month, day.number) * 86_400 + seconds;
    let offset = clock.and_then(|clock| zone_in(clock.behind));
    Some(Sent {
        time: nearest_f64((local - i64::from(offset.unwrap_or(0)) * 60) * 1_000),
        offset,
    })
}

/// Some programs write dots into a date, and others into a time: "2026.12.24 10:11:12" and "24 Dec 2026 10.11.12".
fn without_dots(text: &str) -> String {
    let found = places(text).find_map(|(before, rest)| {
        let (year, rest) = rest.digits(4, 4)?;
        let (month, rest) = rest.sign(&['.'])?.digits(1, 2)?;
        let (day, rest) = rest.sign(&['.'])?.digits(1, 2)?;
        Some(format!("{before}{year}-{month}-{day}{}", rest.0))
    });
    found.unwrap_or_else(|| text.to_owned())
}

/// The year that stands behind the time, as in "Thu Dec 24 10:11:12 CET 2026".
fn year_behind(text: &str) -> &str {
    let found = places(text).find_map(|(before, rest)| {
        let is_alone = before.is_empty() || before.ends_with(is_space);
        let (year, rest) = rest.digits(4, 4).filter(|_| is_alone)?;
        let is_year = (year.starts_with("19") || year.starts_with("20")) && !rest.begins_with_digit();
        is_year.then_some(year)
    });
    found.unwrap_or_default()
}

/// The day in one of the orders that mail has them in: "24 Dec 2026", "24-Dec-26", "December 24, 2026", "2026-12-24".
fn day_in(text: &str) -> Option<Day> {
    let marks = ['-', '/', '.'];
    let in_numbers = places(text).find_map(|(_, rest)| {
        let (year, rest) = rest.digits(4, 4)?;
        let (month, rest) = rest.sign(&marks)?.digits(1, 2)?;
        let (day, _) = rest.sign(&marks)?.digits(1, 2)?;
        Some((number(year), number(month), number(day)))
    });
    if let Some((year, month, day)) = in_numbers {
        return Day::checked(year, month, day);
    }
    let is_letter = |sign: char| sign.is_ascii_alphabetic();
    let between = |sign: char| is_space(sign) || matches!(sign, '.' | '-');
    let day_first = places(text).find_map(|(_, rest)| {
        let (day, rest) = [2, 1].into_iter().find_map(|count| {
            let (day, rest) = rest.digits(count, count)?;
            Some((day, rest.run(1, between)?.1))
        })?;
        let (word, rest) = rest.run(3, is_letter)?;
        let (_, rest) = rest.run(1, |sign| between(sign) || sign == ',')?;
        let (year, rest) = rest.digits(2, 4)?;
        (!rest.begins_with_digit()).then_some((day, word, year))
    });
    if let Some((day, word, year)) = day_first {
        return Day::checked(whole_year(year), month_of(word), number(day));
    }
    let (word, day, year) = places(text).find_map(|(before, rest)| {
        let (word, rest) = rest.run(3, is_letter).filter(|_| !before.ends_with(is_word))?;
        let rest = rest.sign(&['.']).unwrap_or(rest);
        let (_, rest) = rest.run(1, is_space)?;
        let (day, rest) = rest.digits(1, 2)?;
        let (blanks, rest) = rest.run(0, is_space)?;
        let rest = match rest.sign(&[',']) {
            Some(rest) => rest.run(1, is_space)?.1,
            None if blanks.is_empty() => return None,
            None => rest,
        };
        let (year, rest) = rest.digits(4, 4)?;
        (!rest.begins_with_digit()).then_some((word, day, year))
    })?;
    Day::checked(number(year), month_of(word), number(day))
}

/// Which month a word stands for, and 0 for none.
fn month_of(word: &str) -> i32 {
    let begin = word.get(..3).unwrap_or_default();
    let found = MONTHS
        .iter()
        .zip(1..)
        .find(|(month, _)| month.eq_ignore_ascii_case(begin));
    found.map_or(0, |(_, number)| number)
}

/// By RFC 5322, years of two digits are from 1950 to 2049, and those of three are counted from 1900.
fn whole_year(digits: &str) -> i32 {
    match (digits.len(), number(digits)) {
        (2, year) if year < 50 => year + 2_000,
        (2 | 3, year) => year + 1_900,
        (_, year) => year,
    }
}

/// The zone behind the time, by its number or else by its name. "-0000" says that it isn't known.
fn zone_in(text: &str) -> Option<i32> {
    let found = places(text).find_map(|(before, rest)| {
        let begins =
            before.is_empty() || before.ends_with(is_space) || before.ends_with("GMT") || before.ends_with("UTC");
        let is_ahead = rest.0.starts_with('+');
        let (hours, rest) = rest.sign(&['+', '-']).filter(|_| begins)?.digits(2, 2)?;
        let colon = rest.sign(&[':']);
        let ways = [
            colon.and_then(|rest| rest.digits(2, 2)),
            colon.map(|rest| ("0", rest)),
            rest.digits(2, 2),
        ];
        let way = ways.into_iter().flatten().chain([("0", rest)]);
        let (minutes, _) = { way }.find(|(_, rest)| !rest.begins_with_digit())?;
        let offset = number(hours) * 60 + number(minutes);
        Some(if is_ahead {
            Some(offset)
        } else {
            Some(-offset).filter(|offset| *offset != 0)
        })
    });
    if let Some(offset) = found {
        return offset;
    }
    let text = text.trim_start_matches(|sign| is_space(sign) || sign == '(');
    let end = text.find(|sign: char| !sign.is_ascii_uppercase()).unwrap_or(text.len());
    let (name, rest) = text.split_at(end);
    (!rest.starts_with(is_word)).then(|| zone_called(name)).flatten()
}

/// A moment as a clock in UTC shows it, in the words that mail has for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    /// "Thu".
    pub weekday: &'static str,
    /// "04".
    pub day: String,
    /// "Dec".
    pub month: &'static str,
    /// "2026".
    pub year: String,
    /// "10:11:12".
    pub time: String,
}

/// What a clock in UTC shows at a moment, which is so many milliseconds after 1970.
#[must_use]
pub fn in_utc(time: f64) -> Option<Shown> {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let whole = js::iso(time)?;
    let (date, clock) = whole.split_once('T')?;
    let (rest, day) = date.rsplit_once('-')?;
    let (year, month) = rest.rsplit_once('-')?;
    let weekday = saturating_i64((time / 86_400_000.0).floor()).rem_euclid(7);
    Some(Shown {
        weekday: DAYS.get(usize::try_from(weekday).ok()?)?,
        day: day.to_owned(),
        month: MONTHS.get(month.parse::<usize>().ok()?.checked_sub(1)?)?,
        // Those of more than four digits have a sign before them.
        year: year
            .strip_prefix('+')
            .map_or(year, |year| year.trim_start_matches('0'))
            .to_owned(),
        time: clock.get(..8)?.to_owned(),
    })
}
