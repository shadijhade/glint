//! The clock of a camera. It seldom says in which zone it is, so a time is taken as it stands there.

use glint_num::{nearest_f64, saturating_i64};
use glint_plugin::format::{Clock, ahead_at, date_in_utc};
use glint_plugin::js;
use glint_plugin::letters::trimmed;

/// What a clock shows, as the milliseconds since 1970 of one in Greenwich that shows the same.
pub type ClockTime = f64;

/// How many milliseconds a day has.
pub const DAY: f64 = 86_400_000.0;

/// How many days before this one there were since 1970. The month is from 1 to 12, and the day can be any number.
#[must_use]
pub const fn days_before(year: i64, month: i64, day: i64) -> i64 {
    // A year that begins in March has its odd day at its end.
    let year = if month <= 2 { year - 1 } else { year };
    let (era, month) = (year.div_euclid(400), (month + 9) % 12);
    let year = year.rem_euclid(400);
    let days = year * 365 + year / 4 - year / 100 + (153 * month + 2) / 5 + day - 1;
    era * 146_097 + days - 719_468
}

/// The year, the month and the day that is so many days behind the first one of 1970.
#[must_use]
pub const fn day_of(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let (era, days) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (days - days / 1_460 + days / 36_524 - days / 146_096) / 365;
    let days = days - (365 * year + year / 4 - year / 100);
    let month = (5 * days + 2) / 153;
    let (day, month) = (days - (153 * month + 2) / 5 + 1, (month + 2) % 12 + 1);
    (era * 400 + year + (month <= 2) as i64, month, day)
}

/// A time as it stands in a text: where it begins and ends there, and its numbers.
struct Written<'a> {
    from: usize,
    to: usize,
    year: &'a str,
    month: &'a str,
    day: &'a str,
    /// The hour, the minute and the second. A time can be without them, or without the last.
    time: [&'a str; 3],
    /// The part of a second.
    part: &'a str,
}

/// Reads what stands in a text from a place on.
struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Reader<'a> {
    fn digits(&mut self, count: usize) -> Option<&'a str> {
        let own = self.text.get(self.at..self.at + count)?;
        let are_digits = own.bytes().all(|byte| byte.is_ascii_digit());
        are_digits.then(|| {
            self.at += count;
            own
        })
    }

    /// Goes past one of these signs, if one is there.
    fn skips(&mut self, signs: &[u8]) -> bool {
        let is_there = self
            .text
            .as_bytes()
            .get(self.at)
            .is_some_and(|byte| signs.contains(byte));
        self.at += usize::from(is_there);
        is_there
    }

    /// What `read` gives. Without it, all is as it was.
    fn tries<T>(&mut self, read: impl FnOnce(&mut Self) -> Option<T>) -> Option<T> {
        let at = self.at;
        let found = read(self);
        if found.is_none() {
            self.at = at;
        }
        found
    }

    fn part(&mut self) -> Option<&'a str> {
        let rest = self.text.get(self.at..)?.strip_prefix('.')?;
        let count = rest.bytes().take_while(u8::is_ascii_digit).count();
        self.at += 1 + count;
        rest.get(..count).filter(|digits| !digits.is_empty())
    }

    fn written(&mut self) -> Option<Written<'a>> {
        const SIGNS: &[u8] = b"-:/.";
        let from = self.at;
        let year = self.digits(4)?;
        self.skips(SIGNS);
        let month = self.digits(2)?;
        self.skips(SIGNS);
        let day = self.digits(2)?;
        let mut part = "";
        let time = self.tries(|own| {
            own.skips(b"T ,").then_some(())?;
            while own.skips(b"T ,") {}
            let hour = own.digits(2)?;
            own.skips(b":.");
            let minute = own.digits(2)?;
            let second = own.tries(|own| {
                own.skips(b":.");
                let second = own.digits(2)?;
                part = own.tries(Self::part).unwrap_or_default();
                Some(second)
            });
            Some([hour, minute, second.unwrap_or("00")])
        });
        Some(Written {
            from,
            to: self.at,
            year,
            month,
            day,
            time: time.unwrap_or(["00"; 3]),
            part,
        })
    }
}

/// A time as EXIF has it ("2026:12:23 14:05:06"), as XMP does ("2026-12-23T14:05:06.12+01:00"), or as IPTC's day and time are
/// when they are listed ("20261223, 140506"). Some cameras have their own signs between the numbers, and some photos have only
/// the day.
fn written_in(text: &str) -> Option<Written<'_>> {
    let begins = text.bytes().enumerate().filter(|(_, byte)| byte.is_ascii_digit());
    begins.into_iter().find_map(|(at, _)| Reader { text, at }.written())
}

/// The time that a text says. A camera whose clock isn't set writes zeros or blanks, and that is none.
#[must_use]
pub fn clock_time_in(text: &str) -> Option<ClockTime> {
    let written = written_in(text)?;
    let number = |digits: &str| digits.parse::<i64>().unwrap_or(0);
    let (year, month, day) = (number(written.year), number(written.month), number(written.day));
    let [hour, minute, second] = written.time.map(number);
    if year == 0 || !(1..=12).contains(&month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    let days = days_before(year, month, day);
    // The 31st of June would be the 1st of July.
    if day_of(days) != (year, month, day) {
        return None;
    }
    let seconds = ((days * 24 + hour) * 60 + minute) * 60 + second;
    let part = (js::number(&format!(
        "0.{}",
        if written.part.is_empty() { "0" } else { written.part }
    )) * 1000.0)
        .floor();
    Some(nearest_f64(seconds * 1000) + part)
}

/// The time that a person has typed. It is none when more than a zone stands beside it: "2026-05-03 7:14" doesn't mean midnight.
#[must_use]
pub fn typed_time_in(text: &str) -> Option<ClockTime> {
    let written = written_in(text)?;
    let (before, after) = (text.get(..written.from)?, text.get(written.to..)?);
    let beside = format!("{before}{after}");
    is_zone(trimmed(&beside)).then(|| clock_time_in(text))?
}

/// Whether a text is a zone, as "Z" or "+01:00", or nothing.
fn is_zone(text: &str) -> bool {
    let Some(digits) = text.strip_prefix(['+', '-']) else {
        return matches!(text, "" | "Z");
    };
    let are_digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    match digits.len() {
        4 => are_digits(digits),
        5 => digits
            .split_once(':')
            .is_some_and(|(hours, minutes)| hours.len() == 2 && are_digits(hours) && are_digits(minutes)),
        _ => false,
    }
}

/// A time as a script writes it: "2026-12-23T14:05:06.000Z". A year of more than four digits, or one before the first, has a sign
/// and six.
fn iso(time: ClockTime) -> String {
    let whole = saturating_i64(time.floor());
    let (days, rest) = (whole.div_euclid(86_400_000), whole.rem_euclid(86_400_000));
    let (year, month, day) = day_of(days);
    let (seconds, part) = (rest / 1000, rest % 1000);
    let (hour, minute, second) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    let year = match year {
        0..=9999 => format!("{year:04}"),
        _ if year < 0 => format!("-{:06}", -year),
        _ => format!("+{year:06}"),
    };
    format!("{year}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{part:03}Z")
}

/// `text` with another time in the place of the one it says. All else in it stays, and it is as long as before.
#[must_use]
pub fn with_time(text: &str, time: ClockTime) -> String {
    let Some(written) = written_in(text) else {
        return text.to_owned();
    };
    let digits = iso(time);
    let mut digits = digits.chars().filter(char::is_ascii_digit).take(14);
    let mut moved = String::with_capacity(text.len());
    for (at, sign) in text.char_indices() {
        let is_moved = (written.from..written.to).contains(&at) && sign.is_ascii_digit();
        // The part of a second that can follow is as it was.
        let sign = if is_moved { digits.next().unwrap_or(sign) } else { sign };
        moved.push(sign);
    }
    moved
}

/// "2026-12-23 14:05:06", which is the same everywhere and is in order when it is sorted.
#[must_use]
pub fn iso_text(time: ClockTime) -> String {
    js::first(&iso(time), 19).replacen('T', " ", 1)
}

/// The time as it is written in the person's region, with seconds.
#[must_use]
pub fn long_text(time: ClockTime) -> String {
    let written = date_in_utc(time, Clock::Seconds);
    // Windows knows no day before the year 1601. Some programs write the first day of the year 1 when they know none.
    if written.is_empty() { iso_text(time) } else { written }
}

/// What a clock on this PC shows at a moment.
#[must_use]
pub fn clock_time_of(moment: f64) -> ClockTime {
    moment + ahead_at(moment)
}

/// The moment at which a clock on this PC shows `time`, for a column of dates.
#[must_use]
pub fn date_of(time: ClockTime) -> f64 {
    let whole = (time / 1000.0).floor() * 1000.0;
    let (year, month, day) = day_of(saturating_i64((whole / DAY).floor()));
    // A year of two digits is one of the last century, as scripts have it.
    let at = if (0..100).contains(&year) {
        nearest_f64(days_before(year + 1900, month, day)) * DAY + whole.rem_euclid(DAY)
    } else {
        whole
    };
    at - ahead_at(at - ahead_at(at))
}
