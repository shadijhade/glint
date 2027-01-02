//! A moment out of a text, in whatever way people and programs write one, as V8 reads it (`src/date/dateparser-inl.h` there).
//! First it is tried as ISO 8601 has it. What is left of it then is read as browsers always did: words and numbers in nearly
//! any order.

use super::format::ahead_at;
use super::letters::is_space;
use glint_num::saturating_i64;
use std::iter::Peekable;
use std::str::Chars;

const DAY: f64 = 86_400_000.0;

/// The latest moment that a script knows, and the earliest one below 0.
const LATEST: f64 = 8.64e15;

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// Zones, and by how many hours each is ahead of Greenwich.
const ZONES: [(&str, i64); 12] = [
    ("ut", 0),
    ("utc", 0),
    ("z", 0),
    ("gmt", 0),
    ("cdt", -5),
    ("cst", -6),
    ("edt", -4),
    ("est", -5),
    ("mdt", -6),
    ("mst", -7),
    ("pdt", -7),
    ("pst", -8),
];

/// What a word means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Word {
    Month(i64),
    /// The hours that come to those before noon.
    HalfOfDay(i64),
    Zone {
        ahead: i64,
        is_z: bool,
    },
    /// The `T` between a day and its time.
    Time,
    Other,
}

/// A part of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    /// A number, and how many digits it has.
    Number(i64, usize),
    Symbol(char),
    Word(Word),
    Space,
    Unknown,
    End,
}

impl Token {
    /// The number, if it has just so many digits and is between these two.
    fn fixed(self, digits: usize, least: i64, most: i64) -> Option<i64> {
        match self {
            Self::Number(number, length) if length == digits && (least..=most).contains(&number) => Some(number),
            _ => None,
        }
    }

    /// Ahead of Greenwich, or behind it.
    const fn sign(self) -> Option<i64> {
        match self {
            Self::Symbol('+') => Some(1),
            Self::Symbol('-') => Some(-1),
            _ => None,
        }
    }

    const fn is_z(self) -> bool {
        matches!(self, Self::Word(Word::Zone { is_z: true, .. }))
    }
}

/// Takes one part after another out of a text.
struct Tokens<'a> {
    letters: Peekable<Chars<'a>>,
    next: Token,
}

impl<'a> Tokens<'a> {
    fn of(text: &'a str) -> Self {
        // A zero ends a text there.
        let text = text.split('\0').next().unwrap_or_default();
        let mut tokens = Self {
            letters: text.chars().peekable(),
            next: Token::End,
        };
        tokens.next = tokens.scan();
        tokens
    }

    /// What comes next, which stays there.
    const fn peek(&self) -> Token {
        self.next
    }

    fn take(&mut self) -> Token {
        let next = self.scan();
        std::mem::replace(&mut self.next, next)
    }

    fn skip(&mut self, symbol: char) -> bool {
        let is_next = self.next == Token::Symbol(symbol);
        if is_next {
            self.take();
        }
        is_next
    }

    fn scan(&mut self) -> Token {
        let Some(&letter) = self.letters.peek() else {
            return Token::End;
        };
        if letter.is_ascii_digit() {
            return self.number();
        }
        if letter >= 'A' && !is_space(letter) {
            return Token::Word(self.word());
        }
        if letter == '(' {
            self.skip_parentheses();
            return Token::Unknown;
        }
        self.letters.next();
        match letter {
            ':' | '-' | '+' | '.' | ')' => Token::Symbol(letter),
            letter if is_space(letter) => Token::Space,
            _ => Token::Unknown,
        }
    }

    /// Nine digits count at most, after the zeros before them.
    fn number(&mut self) -> Token {
        let (mut number, mut length, mut counted) = (0, 0, 0);
        while let Some(digit) = self.letters.peek().and_then(|letter| letter.to_digit(10)) {
            self.letters.next();
            length += 1;
            if counted < 9 && (counted > 0 || digit > 0) {
                number = number * 10 + i64::from(digit);
                counted += 1;
            }
        }
        Token::Number(number, length)
    }

    /// A word is known by its first three letters, and only a month may have more.
    fn word(&mut self) -> Word {
        let (mut begin, mut length) = (String::new(), 0);
        while let Some(letter) = self.letters.next_if(|letter| *letter >= 'A' && !is_space(*letter)) {
            length += letter.len_utf16();
            if begin.len() < 3 {
                begin.push(letter.to_ascii_lowercase());
            }
        }
        if let Some(month) = (1..).zip(MONTHS).find(|(_, name)| *name == begin) {
            return Word::Month(month.0);
        }
        if length > 3 {
            return Word::Other;
        }
        if let Some((name, ahead)) = ZONES.iter().find(|(name, _)| *name == begin) {
            return Word::Zone {
                ahead: *ahead,
                is_z: *name == "z",
            };
        }
        match begin.as_str() {
            "am" => Word::HalfOfDay(0),
            "pm" => Word::HalfOfDay(12),
            "t" => Word::Time,
            _ => Word::Other,
        }
    }

    fn skip_parentheses(&mut self) {
        let mut open = 0_usize;
        for letter in self.letters.by_ref() {
            match letter {
                '(' => open += 1,
                ')' => open -= 1,
                _ => {}
            }
            if open == 0 {
                return;
            }
        }
    }
}

/// The thousandths of a second in the digits behind a point.
fn thousandths(number: i64, length: usize) -> i64 {
    match length {
        1 => number * 100,
        2 => number * 10,
        _ => number / 10_i64.pow(u32::try_from(length.min(9) - 3).unwrap_or(0)),
    }
}

/// The parts of a day, in the order in which they came.
#[derive(Default)]
struct Day {
    parts: Vec<i64>,
    month: Option<i64>,
    is_iso: bool,
}

impl Day {
    fn add(&mut self, number: i64) -> Option<()> {
        (self.parts.len() < 3).then(|| self.parts.push(number))
    }

    /// The year, the month and the day.
    fn read(&self) -> Option<(i64, i64, i64)> {
        let is_day = |number: i64| (1..=31).contains(&number);
        let first = *self.parts.first()?;
        let part = |at: usize| self.parts.get(at).copied().unwrap_or(1);
        let (year, month, day) = match self.month {
            Some(month) if is_day(first) => (part(1), month, first),
            Some(month) => (first, month, part(1)),
            None if self.is_iso || !is_day(first) => (first, part(1), part(2)),
            None => (part(2), first, part(1)),
        };
        let year = match year {
            0..=49 if !self.is_iso => year + 2_000,
            50..=99 if !self.is_iso => year + 1_900,
            _ => year,
        };
        ((1..=12).contains(&month) && is_day(day)).then_some((year, month, day))
    }
}

/// The parts of a time: hours, minutes, seconds and thousandths.
#[derive(Default)]
struct Time {
    parts: Vec<i64>,
    /// The hours that come to those of a clock with twelve.
    half: Option<i64>,
}

impl Time {
    fn add(&mut self, number: i64) -> Option<()> {
        (self.parts.len() < 4).then(|| self.parts.push(number))
    }

    /// The last part that it has. All behind it is 0.
    fn ends_with(&mut self, number: i64) {
        self.parts.push(number);
        self.parts.resize(4, 0);
    }

    /// Whether `number` can be the next part.
    fn expects(&self, number: i64) -> bool {
        match self.parts.len() {
            1 | 2 => (0..60).contains(&number),
            3 => (0..1_000).contains(&number),
            _ => false,
        }
    }

    /// In milliseconds since the day began.
    fn read(&self) -> Option<i64> {
        let part = |at: usize| self.parts.get(at).copied().unwrap_or(0);
        let (mut hour, minute, second, thousandth) = (part(0), part(1), part(2), part(3));
        if let Some(half) = self.half {
            if !(0..=12).contains(&hour) {
                return None;
            }
            hour = hour % 12 + half;
        }
        let is_one = hour < 24 && minute < 60 && second < 60 && thousandth < 1_000;
        let is_end_of_day = (hour, minute, second, thousandth) == (24, 0, 0, 0);
        (is_one || is_end_of_day).then_some(((hour * 60 + minute) * 60 + second) * 1_000 + thousandth)
    }
}

/// How far a zone is ahead of Greenwich.
#[derive(Default)]
struct Zone {
    sign: Option<i64>,
    hour: Option<i64>,
    minute: Option<i64>,
}

impl Zone {
    fn set(&mut self, ahead: i64) {
        self.sign = Some(if ahead < 0 { -1 } else { 1 });
        (self.hour, self.minute) = (Some(ahead.abs()), Some(0));
    }

    fn is_utc(&self) -> bool {
        (self.hour, self.minute) == (Some(0), Some(0))
    }

    fn expects(&self, number: i64) -> bool {
        self.hour.is_some() && self.minute.is_none() && (0..60).contains(&number)
    }

    /// In milliseconds, and `None` where nothing says a zone.
    fn read(&self) -> Option<i64> {
        let minutes = self.hour.unwrap_or(0) * 60 + self.minute.unwrap_or(0);
        Some(self.sign? * minutes * 60_000)
    }
}

/// How the text ended that was read as ISO 8601 has it.
enum Iso {
    /// It is one, to its end.
    Whole,
    /// It can't be any moment.
    Wrong,
    /// It goes on with this, in another way.
    GoesOn(Token),
}

/// What there is of a moment so far.
#[derive(Default)]
struct Read {
    day: Day,
    time: Time,
    zone: Zone,
}

impl Read {
    /// Reads as much as ISO 8601 has: "2026-12-05T10:11:12.5+09:00".
    fn iso(&mut self, tokens: &mut Tokens<'_>) -> Iso {
        if let Some(sign) = tokens.peek().sign() {
            let token = tokens.take();
            let Some(year) = tokens.peek().fixed(6, 0, i64::MAX) else {
                return Iso::GoesOn(token);
            };
            tokens.take();
            if sign < 0 && year == 0 {
                return Iso::GoesOn(token);
            }
            self.day.parts.push(sign * year);
        } else if let Some(year) = tokens.peek().fixed(4, 0, i64::MAX) {
            tokens.take();
            self.day.parts.push(year);
        } else {
            return Iso::GoesOn(tokens.take());
        }
        for most in [12, 31] {
            if !tokens.skip('-') {
                break;
            }
            let Some(number) = tokens.peek().fixed(2, 1, most) else {
                return Iso::GoesOn(tokens.take());
            };
            tokens.take();
            self.day.parts.push(number);
        }
        if tokens.peek() == Token::Word(Word::Time) {
            tokens.take();
            if self.iso_time(tokens).is_none() {
                return Iso::Wrong;
            }
        } else if tokens.peek() != Token::End {
            return Iso::GoesOn(tokens.take());
        }
        // A day alone is one of Greenwich, and a time without a zone is one of this PC's.
        if self.zone.hour.is_none() && self.time.parts.is_empty() {
            self.zone.set(0);
        }
        self.day.is_iso = true;
        Iso::Whole
    }

    fn iso_time(&mut self, tokens: &mut Tokens<'_>) -> Option<()> {
        let mut takes = |tokens: &mut Tokens<'_>, most: i64| {
            let number = tokens.peek().fixed(2, 0, most)?;
            tokens.take();
            self.time.parts.push(number);
            Some(number)
        };
        // A day can end at 24:00.
        let is_24 = takes(tokens, 24)? == 24;
        let most = if is_24 { 0 } else { 59 };
        if !tokens.skip(':') {
            return None;
        }
        takes(tokens, most)?;
        if tokens.skip(':') {
            takes(tokens, most)?;
            if tokens.skip('.') {
                let Token::Number(number, length) = tokens.peek() else {
                    return None;
                };
                if is_24 && number > 0 {
                    return None;
                }
                tokens.take();
                self.time.parts.push(thousandths(number, length));
            }
        }
        if tokens.peek().is_z() {
            tokens.take();
            self.zone.set(0);
        } else if let Some(sign) = tokens.peek().sign() {
            tokens.take();
            let (hour, minute) = if let Some(both) = tokens.peek().fixed(4, 0, i64::MAX) {
                tokens.take();
                (both / 100, both % 100)
            } else {
                let hour = tokens.peek().fixed(2, 0, 23)?;
                tokens.take();
                if !tokens.skip(':') {
                    return None;
                }
                let minute = tokens.peek().fixed(2, 0, 59)?;
                tokens.take();
                (hour, minute)
            };
            if hour > 23 || minute > 59 {
                return None;
            }
            (self.zone.sign, self.zone.hour, self.zone.minute) = (Some(sign), Some(hour), Some(minute));
        }
        (tokens.peek() == Token::End).then_some(())
    }

    /// Reads the rest as browsers always did, from `token` on.
    fn legacy(&mut self, mut token: Token, tokens: &mut Tokens<'_>) -> Option<()> {
        let mut has_number = !self.day.parts.is_empty();
        while token != Token::End {
            match token {
                Token::Number(number, _) => {
                    has_number = true;
                    self.number(number, tokens)?;
                }
                Token::Word(Word::HalfOfDay(half)) if !self.time.parts.is_empty() => self.time.half = Some(half),
                Token::Word(Word::Month(month)) => {
                    self.day.month = Some(month);
                    tokens.skip('-');
                }
                Token::Word(Word::Zone { ahead, .. }) if has_number => self.zone.set(ahead),
                // Any word may stand before the first number, if it is apart from that.
                Token::Word(_) if has_number || matches!(tokens.peek(), Token::Number(..)) => return None,
                Token::Symbol('+' | '-') if self.zone.is_utc() || !self.time.parts.is_empty() => {
                    self.zone.sign = token.sign();
                    self.ahead(tokens)?;
                    has_number = true;
                }
                Token::Symbol('+' | '-' | ')') if has_number => return None,
                _ => {}
            }
            token = tokens.take();
        }
        Some(())
    }

    fn number(&mut self, number: i64, tokens: &mut Tokens<'_>) -> Option<()> {
        if tokens.skip(':') {
            if tokens.skip(':') {
                // "10::20" has no minutes.
                if !self.time.parts.is_empty() {
                    return None;
                }
                self.time.parts.extend([number, 0]);
                return Some(());
            }
            self.time.add(number)?;
            tokens.skip('.');
            return Some(());
        }
        if tokens.skip('.') && self.time.expects(number) {
            self.time.parts.push(number);
            let Token::Number(part, length) = tokens.take() else {
                return None;
            };
            self.time.ends_with(thousandths(part, length));
        } else if self.zone.expects(number) {
            self.zone.minute = Some(number);
        } else if self.time.expects(number) {
            self.time.ends_with(number);
            let next = tokens.peek();
            if !(matches!(next, Token::End | Token::Space) || next.is_z() || next.sign().is_some()) {
                return None;
            }
        } else {
            self.day.add(number)?;
            tokens.skip('-');
        }
        Some(())
    }

    /// How far a zone is ahead, behind its sign: "+9", "+0900" or "+09:00", of which the minutes are still to come.
    fn ahead(&mut self, tokens: &mut Tokens<'_>) -> Option<()> {
        let (number, length) = match tokens.peek() {
            Token::Number(number, length) => {
                tokens.take();
                (number, length)
            }
            _ => (0, 0),
        };
        (self.zone.hour, self.zone.minute) = match length {
            _ if tokens.peek() == Token::Symbol(':') => (Some(number), None),
            1 | 2 => (Some(number), Some(0)),
            3 | 4 => (Some(number / 100), Some(number % 100)),
            _ => return None,
        };
        Some(())
    }
}

/// The days from the first one of 1970 to this one. The 30th of February is one of March.
fn days_until(year: i64, month: i64, day: i64) -> i64 {
    // Counted from March on, the leap day is the last of a year.
    let (years, months) = if month > 2 {
        (year, month - 3)
    } else {
        (year - 1, month + 9)
    };
    let leaps = years.div_euclid(4) - years.div_euclid(100) + years.div_euclid(400);
    years * 365 + leaps + (months * 153 + 2) / 5 + day - 1 - 719_468
}

/// `Date.parse(text)`: the moment that a text says, in milliseconds since 1970. "2026-12-05T10:11:12.5+09:00" is one, and so
/// are "Sat, 05 Dec 2026 10:11:12 GMT" and "5 December 2026, 10:11 PM". A time without a zone is one of this PC's.
#[must_use]
pub fn date(text: &str) -> Option<f64> {
    let mut tokens = Tokens::of(text);
    let mut read = Read::default();
    match read.iso(&mut tokens) {
        Iso::Whole => {}
        Iso::Wrong => return None,
        Iso::GoesOn(token) => read.legacy(token, &mut tokens)?,
    }
    let (year, month, day) = read.day.read()?;
    let time = read.time.read()?;
    // No larger number has more than nine digits, so that all is exact.
    #[expect(clippy::cast_precision_loss, reason = "a float has room for it")]
    let at = days_until(year, month, day) as f64 * DAY + time as f64;
    let at = match read.zone.read() {
        #[expect(clippy::cast_precision_loss, reason = "a float has room for it")]
        Some(ahead) => at - ahead as f64,
        // What a clock here says is by so much ahead of Greenwich as it is then.
        None => at - ahead_at(at - ahead_at(at)),
    };
    (at.abs() <= LATEST).then_some(at)
}

/// The year, the month and the day that is so many days behind the first one of 1970.
const fn day_of(days: i64) -> (i64, i64, i64) {
    // Counted from a first of March on, the leap day is the last of a year, and that of 400 the last of all.
    let from_march = days + 719_468;
    let (age, day) = (from_march.div_euclid(146_097), from_march.rem_euclid(146_097));
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (day, month) = (day - (153 * month + 2) / 5 + 1, (month + 2) % 12 + 1);
    (age * 400 + year + (month <= 2) as i64, month, day)
}

/// The year, the month and the day that this PC's clock has at a moment, which is so many `milliseconds` since 1970.
#[must_use]
pub fn day(milliseconds: f64) -> (i64, i64, i64) {
    let here = saturating_i64((milliseconds + ahead_at(milliseconds)).floor());
    day_of(here.div_euclid(86_400_000))
}

/// `new Date(milliseconds).toISOString()`: a moment as ISO 8601 has it, in Greenwich: "2026-12-05T10:11:12.500Z". `None` for
/// one that a script doesn't know.
#[must_use]
pub fn iso(milliseconds: f64) -> Option<String> {
    let moment = saturating_i64(milliseconds.trunc());
    if milliseconds.is_nan() || milliseconds.abs() > LATEST {
        return None;
    }
    let (days, time) = (moment.div_euclid(86_400_000), moment.rem_euclid(86_400_000));
    let (year, month, day) = day_of(days);
    let year = match year {
        0..=9_999 => format!("{year:04}"),
        _ => format!("{year:+07}"),
    };
    let (hours, minutes, seconds) = (time / 3_600_000, time / 60_000 % 60, time / 1_000 % 60);
    let parts = time % 1_000;
    Some(format!(
        "{year}-{month:02}-{day:02}T{hours:02}:{minutes:02}:{seconds:02}.{parts:03}Z"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moment_is_read_as_a_script_reads_it() {
        const FIFTH: f64 = 1_796_428_800_000.0;
        let at = |hour: f64, minute: f64, second: f64| FIFTH + ((hour * 60.0 + minute) * 60.0 + second) * 1_000.0;
        for (text, when) in [
            ("2026-12-05", Some(FIFTH)),
            ("2026-12", Some(at(-96.0, 0.0, 0.0))),
            ("2026-12-05T10:11:12.000000Z", Some(at(10.0, 11.0, 12.0))),
            ("2026-12-05T10:11:12.123456789Z", Some(at(10.0, 11.0, 12.123))),
            ("2026-12-05T10:11:12.5+0900", Some(at(1.0, 11.0, 12.5))),
            ("2026-12-05T10:11:12-09:30", Some(at(19.0, 41.0, 12.0))),
            ("2026-12-05t10:11z", Some(at(10.0, 11.0, 0.0))),
            ("2026-12-05T24:00:00Z", Some(at(24.0, 0.0, 0.0))),
            ("1904-01-01T00:00:00.000000Z", Some(-2_082_844_800_000.0)),
            // The 30th of February is one of March.
            ("2026-02-30T00:00Z", date("2026-03-02")),
            ("2000-02-29", Some(951_782_400_000.0)),
            ("+002026-12-05", Some(FIFTH)),
            ("-000001-01-01", Some(-62_198_755_200_000.0)),
        ] {
            assert_eq!(date(text), when, "{text}");
        }
        for text in [
            "",
            "2026-13-05T10:11:12Z",
            "2026-12-32",
            "0000-00-00T00:00:00Z",
            "2026-12-05T",
            "2026-12-05T10",
            "2026-12-05T1:2:3",
            "2026-12-05T10:60:00Z",
            "2026-12-05T10:11:60Z",
            "2026-12-05T24:00:01Z",
            "2026-12-05T10:11:12.Z",
            "2026-12-05T10:11.5Z",
            "2026-12-05T10:11:12 UTC",
            "2026-12-05T10:11:12+09",
            "2026-12-05T10:11:12+2500",
            "2026-12-05T10:11:12+09:60",
            "2026-12-05T10:11:12Zx",
            "gestern",
        ] {
            assert_eq!(date(text), None, "{text}");
        }
        // Without a zone it is one of this PC's, whichever that is.
        let here = date("2026-12-05T10:11:12").expect("a moment");
        assert_eq!(here + ahead_at(here), at(10.0, 11.0, 12.0));
    }

    #[test]
    fn a_moment_is_written_as_a_script_writes_it() {
        for text in [
            "2026-12-05T10:11:12.500Z",
            "2000-02-29T23:59:59.999Z",
            "1999-12-31T00:00:00.000Z",
            "2100-03-01T00:00:00.001Z",
            "1969-12-31T23:59:59.999Z",
            "0001-01-01T00:00:00.000Z",
            "-000001-02-28T12:00:00.000Z",
            "+275760-09-13T00:00:00.000Z",
        ] {
            assert_eq!(date(text).and_then(iso).as_deref(), Some(text));
        }
        assert_eq!((iso(f64::NAN), iso(8.64e15 + 1.0)), (None, None));
    }

    #[test]
    fn a_moment_can_be_written_in_many_ways() {
        const FIFTH: f64 = 1_796_428_800_000.0;
        let ten_past = FIFTH + 36_600_000.0;
        for text in [
            "Sat, 05 Dec 2026 10:10:00 GMT",
            "Saturday, 05-Dec-26 10:10:00 GMT",
            "Sat Dec  5 10:10:00 2026 Z",
            "5 December 2026 10:10 UTC",
            "12/5/2026 10:10 UTC",
            "2026/12/5 10:10 AM UTC",
            "Dec 5, 2026, 12:10:00 PM +0200",
            "5 Dec 2026 05:10 est (in New York)",
            "5 Dec 2026 10:10:00.000 UTC+0",
            "2026-12-05 19:10:00 GMT+09:00",
        ] {
            assert_eq!(date(text), Some(ten_past), "{text}");
        }
        for (text, same) in [
            // A year of two digits, and none at all.
            ("5 Dec 49 UTC", "2049-12-05"),
            ("5 Dec 50 UTC", "1950-12-05"),
            ("5 Dec UTC", "2001-12-05"),
            ("1 UTC", "2001-01-01"),
            ("1 Jan 2020 12:30 am UTC", "2020-01-01T00:30Z"),
            ("1 Jan 2020 24:00 UTC", "2020-01-02"),
            ("1 Jan 2020 UTC+2", "2019-12-31T22:00Z"),
            ("1 Jan 2020 1:2:3.4567Z", "2020-01-01T01:02:03.456Z"),
        ] {
            assert!(date(same).is_some(), "{same}");
            assert_eq!(date(text), date(same), "{text}");
        }
        for text in [
            "x1",
            "1 a",
            "1e3",
            "10:20",
            "32 Dec 2026",
            "5 Dec 2026 25:00",
            "5 Dec 2026 13:00 PM",
            "5 Dec 2026 10:10x",
            "5 Dec 2026 +12345",
            "1 2 3 4",
            "5 Dec 999999",
            "5 Dec 2026)",
            "\u{0}5 Dec 2026",
        ] {
            assert_eq!(date(text), None, "{text:?}");
        }
        // Without a zone it is one of this PC's here, too.
        assert_eq!(date("5 Dec 2026 10:10"), date("2026-12-05T10:10"));
        assert_eq!(date("5 Dec 2026"), date("2026-12-05T00:00"));
    }
}
