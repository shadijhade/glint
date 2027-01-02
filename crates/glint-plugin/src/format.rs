//! Numbers, sizes, times and lists as the person reads them, for a plugin's sentences. In a table or among facts Glint
//! writes them by itself.

use super::js;
use super::now::app;
use super::words::Value;
use super::{run, sides};
use glint_num::{nearest_f64, saturating_i64};
use glint_win::dates::Span;
use glint_win::locale::{Locale, Moment, Seconds, Setting};
use std::fmt::Write as _;
use std::sync::OnceLock;

/// How many digits each group of a number has, from the right, as Windows has it for the person. In a test there are three
/// in each.
static GROUPS: OnceLock<Vec<usize>> = OnceLock::new();

/// From now on numbers are grouped as the person has it set in Windows. The program says so as it starts.
pub(crate) fn use_windows_numbers() {
    let said = Locale::default().setting(Setting::DigitGrouping).unwrap_or_default();
    GROUPS.get_or_init(|| groups_of(&said));
}

/// The groups that Windows has written as "3;2;0": the last one goes on. Nothing is grouped where the first is 0.
fn groups_of(said: &str) -> Vec<usize> {
    let mut groups = Vec::new();
    for group in said.split(';') {
        match group.trim().parse::<usize>() {
            Ok(0) if groups.is_empty() => return Vec::new(),
            Ok(group @ 1..=9) => groups.push(group),
            _ => break,
        }
    }
    if groups.is_empty() { vec![3] } else { groups }
}

/// The digits of a whole number with `mark` between their groups.
fn grouped(digits: &str, groups: &[usize], mark: &str) -> String {
    let mut ends = Vec::new();
    let mut left = digits.len();
    let mut next = groups.iter().copied().chain(groups.last().copied().into_iter().cycle());
    while let Some(group) = next.next().filter(|group| left > *group) {
        left -= group;
        ends.push(left);
    }
    let mut written = String::with_capacity(digits.len() + ends.len() * mark.len());
    for (at, digit) in digits.chars().enumerate() {
        if ends.contains(&at) {
            written.push_str(mark);
        }
        written.push(digit);
    }
    written
}

/// A number as the person's region writes it, with so many `digits` after the point at most: 1,234.5.
#[must_use]
pub fn number(number: f64, digits: usize) -> String {
    if number.is_nan() {
        return "NaN".into();
    }
    if number.is_infinite() {
        return if number > 0.0 { "∞" } else { "-∞" }.into();
    }
    let app = app();
    let (whole, part) = rounded(number.abs(), digits);
    let groups = GROUPS.get().map_or(&[3][..], Vec::as_slice);
    let mut written = String::new();
    if number < 0.0 && (whole != "0" || !part.is_empty()) {
        written.push('-');
    }
    written.push_str(&grouped(&whole, groups, &app.group));
    if !part.is_empty() {
        written.push_str(&app.decimal);
        written.push_str(&part);
    }
    written
}

/// The digits of `number`, which isn't below 0, before and behind its point. There are so many behind it at most, and the
/// last one is rounded by the shortest text that the number has: 1.005 is 1.01, though what is held is a little less.
fn rounded(number: f64, digits: usize) -> (String, String) {
    let written = format!("{number:e}");
    let (all, power) = written.split_once('e').unwrap_or((&written, "0"));
    let mut all: Vec<u8> = all
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|digit| digit - b'0')
        .collect();
    // How many of the digits stand before the point. With a number below 1 it is none, or there are zeros behind it first.
    let mut point = power.parse::<i32>().unwrap_or(0) + 1;
    let keeps = point.saturating_add(i32::try_from(digits).unwrap_or(i32::MAX));
    if let Ok(keeps) = usize::try_from(keeps) {
        let goes_up = all.get(keeps).is_some_and(|next| *next >= 5);
        all.truncate(keeps);
        if goes_up {
            while all.last() == Some(&9) {
                all.pop();
            }
            if let Some(last) = all.last_mut() {
                *last += 1;
            } else {
                all.push(1);
                point += 1;
            }
        }
    } else {
        all.clear();
    }
    let digit = |at: i32| {
        let at = usize::try_from(at).ok();
        char::from(b'0' + at.and_then(|at| all.get(at)).copied().unwrap_or(0))
    };
    let whole: String = if point > 0 {
        (0..point).map(digit).collect()
    } else {
        "0".to_owned()
    };
    let end = i32::try_from(all.len()).unwrap_or(i32::MAX);
    let part: String = (point..end.max(point)).map(digit).collect();
    (whole, part.trim_end_matches('0').to_owned())
}

/// So many bytes as Glint writes them: "1.5 KB", "12 MB".
#[must_use]
pub fn size(bytes: f64) -> String {
    const UNITS: [&str; 7] = ["B", "KB", "MB", "GB", "TB", "PB", "EB"];
    const RUSSIAN: [&str; 7] = ["Б", "КБ", "МБ", "ГБ", "ТБ", "ПБ", "ЭБ"];
    let app = app();
    let (mut left, mut unit) = (bytes, 0);
    while left >= 1024.0 && unit < UNITS.len() - 1 {
        left /= 1024.0;
        unit += 1;
    }
    let written = if unit == 0 || left >= 10.0 {
        number(js::round(left), 0)
    } else {
        js::fixed(js::round(left * 10.0) / 10.0, 1).replace('.', &app.decimal)
    };
    let units = if app.language == "ru" { RUSSIAN } else { UNITS };
    format!("{written} {}", units[unit])
}

/// So many seconds: "3:07", "1:02:03", and with `digits` of a part of a second, "3:07.4".
#[must_use]
pub fn duration(seconds: f64, digits: usize) -> String {
    let parts = 10_f64.powi(i32::try_from(digits).unwrap_or(0));
    let rounded = js::round(seconds * parts);
    let whole = (rounded / parts).floor();
    let (hours, minutes) = ((whole / 3600.0).floor(), js::text((whole / 60.0).floor() % 60.0));
    let mut written = if hours > 0.0 {
        format!("{}:{minutes:0>2}", js::text(hours))
    } else {
        minutes
    };
    let _ = write!(written, ":{:0>2}", js::text(whole % 60.0));
    if digits > 0 {
        let _ = write!(written, "{}{:0>digits$}", app().decimal, rounded % parts);
    }
    written
}

/// What a date is written with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Clock {
    /// The day alone.
    None,
    /// The hour and the minute too.
    #[default]
    Minutes,
    /// And the second.
    Seconds,
}

/// When something was, so many `milliseconds` since 1970, as Glint writes it: "Oct 3, 2026 4:15 PM". By a clock that stands
/// still it is the time of Greenwich, as it is written in the United States, wherever the PC is.
#[must_use]
pub fn date(milliseconds: f64, clock: Clock) -> String {
    if run::stands_still() {
        return date_in_utc(milliseconds, clock);
    }
    let when = glint_win::time::local_time(saturating_i64(milliseconds));
    when.map(|when| date_of(&(&when).into(), clock)).unwrap_or_default()
}

/// The same as a clock in Greenwich shows it. It is for the time that one somewhere else shows, once that is added.
#[must_use]
pub fn date_in_utc(milliseconds: f64, clock: Clock) -> String {
    let when = glint_win::time::utc_time(saturating_i64(milliseconds));
    when.map(|when| date_of(&(&when).into(), clock)).unwrap_or_default()
}

fn date_of(when: &Moment, clock: Clock) -> String {
    let locale = if run::stands_still() {
        Locale::new(Some("en-US"))
    } else {
        Locale::default()
    };
    let day = locale.date(when, &locale.short_date_picture()).unwrap_or_default();
    let seconds = match clock {
        Clock::None => return day,
        Clock::Minutes => Seconds::Hidden,
        Clock::Seconds => Seconds::Shown,
    };
    match locale.time(when, seconds) {
        // With a mere space between them, as Glint has it in all languages.
        Ok(time) => format!("{day} {time}"),
        Err(_) => day,
    }
}

/// From when to when something is, in the words of the person's region: "Thursday, December 24, 2026, 10:00 – 11:30 AM".
/// Where Windows has none for that it is one date behind the other, and so it is by a clock that stands still: those words
/// aren't the same in all versions of Windows.
#[must_use]
pub fn span(begin: f64, end: f64, style: Span) -> String {
    let words = if run::stands_still() {
        None
    } else {
        style.write(&app().locale, begin, end)
    };
    words.unwrap_or_else(|| {
        let clock = if style.has_time { Clock::Minutes } else { Clock::None };
        let written = if style.is_utc { date_in_utc } else { date };
        let (begin, end) = (written(begin, clock), written(end, clock));
        if begin == end {
            begin
        } else {
            format!("{begin} – {end}")
        }
    })
}

/// By how many milliseconds this PC's clock is ahead of UTC at a moment, which is so many `milliseconds` since 1970. It is below
/// 0 west of Greenwich, and 0 by a clock that stands still. Before the year 1601, which Windows knows nothing of, it is as it
/// was then.
#[must_use]
pub fn ahead_at(milliseconds: f64) -> f64 {
    /// The second day of 1601.
    const FIRST: f64 = -11_644_387_200_000.0;
    if run::stands_still() {
        return 0.0;
    }
    let when = glint_win::time::local_time(saturating_i64(milliseconds.max(FIRST)));
    when.ok()
        .and_then(|when| glint_win::time::utc_offset_ms(&when).ok())
        .map_or(0.0, nearest_f64)
}

/// Those of `values` that say something, as they stand in a sentence.
fn given(values: &[Value]) -> Vec<String> {
    let values = values.iter().filter(|value| match value {
        Value::Text(text) => !text.is_empty(),
        Value::Number(number) => !number.is_nan(),
    });
    values.map(|value| value.written(false)).collect()
}

/// Several things in a sentence: "a, b, and c". Empty ones are left out.
#[must_use]
pub fn list<V: Into<Value>>(things: impl IntoIterator<Item = V>) -> String {
    let things: Vec<Value> = things.into_iter().map(Into::into).collect();
    let things = given(&things);
    let Some((last, before)) = things.split_last() else {
        return String::new();
    };
    let Some((first, rest)) = before.split_first() else {
        return sides::from_its_side(last);
    };
    let app = app();
    let code = app.language.split('-').next().unwrap_or_default();
    let (comma, and) = match code {
        "ar" => (" و", " و".to_owned()),
        "zh" => ("、", "和".to_owned()),
        "de" => (", ", " und ".to_owned()),
        "es" => (", ", if is_said_with_i(last) { " e " } else { " y " }.to_owned()),
        "he" => {
            let is_hebrew = last
                .chars()
                .next()
                .is_some_and(|first| ('\u{590}'..='\u{5ff}').contains(&first));
            (", ", if is_hebrew { " ו" } else { " ו-" }.to_owned())
        }
        "pl" => (", ", " i ".to_owned()),
        "pt" => (", ", " e ".to_owned()),
        "ru" => (", ", " и ".to_owned()),
        "tr" => (", ", " ve ".to_owned()),
        "uk" => (", ", " і ".to_owned()),
        "vi" => (", ", " và ".to_owned()),
        // Of two things there is no comma before the "and".
        _ => (", ", if rest.is_empty() { " and " } else { ", and " }.to_owned()),
    };
    let mut line = first.clone();
    for thing in rest {
        line.push_str(comma);
        line.push_str(thing);
    }
    line.push_str(&and);
    line.push_str(last);
    sides::from_its_side(&line)
}

/// Whether a Spanish word begins with the sound of an "i", before which there is an "e" and no "y": "e Italia", "e historia",
/// but "y hielo".
fn is_said_with_i(word: &str) -> bool {
    let mut letters = word.chars().map(|letter| letter.to_ascii_lowercase());
    match letters.next() {
        Some('i') => true,
        Some('h') => letters.next() == Some('i') && !matches!(letters.next(), Some('a' | 'e')),
        _ => false,
    }
}

/// Several facts about one thing: "Bold, 700, OFL". Empty ones are left out.
#[must_use]
pub fn facts<V: Into<Value>>(facts: impl IntoIterator<Item = V>) -> String {
    let facts: Vec<Value> = facts.into_iter().map(Into::into).collect();
    let app = app();
    // `Intl` knows none for some languages.
    let comma = match app.language.split('-').next().unwrap_or_default() {
        "ar" => "، ",
        "zh" => "，",
        _ => ", ",
    };
    sides::from_its_side(&given(&facts).join(comma))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::now::{App, set_app};

    fn speaks(language: &str) {
        set_app(App {
            language: language.into(),
            is_right_to_left: matches!(language, "ar" | "he"),
            ..App::default()
        });
    }

    #[test]
    fn a_number_is_rounded_and_grouped_as_the_region_has_it() {
        set_app(App::default());
        let written = [
            (1234.0, 3, "1,234"),
            (12_345.678_9, 3, "12,345.679"),
            (1_234_567.0, 0, "1,234,567"),
            (-0.000_1, 3, "0"),
            (1.005, 2, "1.01"),
            (0.000_5, 3, "0.001"),
            (0.000_4, 3, "0"),
            (2.5, 0, "3"),
            (0.5, 0, "1"),
            (999.999_6, 3, "1,000"),
            (9.96, 1, "10"),
            (0.096, 2, "0.1"),
            (0.007, 1, "0"),
            (1e21, 3, "1,000,000,000,000,000,000,000"),
            (-1234.5, 3, "-1,234.5"),
            (0.0, 3, "0"),
            (100.0, 3, "100"),
            (f64::INFINITY, 3, "∞"),
        ];
        for (held, digits, text) in written {
            assert_eq!(number(held, digits), text, "{held} with {digits}");
        }
        set_app(App {
            decimal: ",".into(),
            group: ".".into(),
            ..App::default()
        });
        assert_eq!(
            (number(12_345.67, 1), size(1_536.0)),
            ("12.345,7".into(), "1,5 KB".into())
        );
        assert_eq!(grouped("1234567", &groups_of("3;2;0"), ","), "12,34,567");
        assert_eq!(grouped("1234567", &groups_of("0"), ","), "1234567");
        assert_eq!(grouped("1234567", &groups_of("3;0"), "."), "1.234.567");
        assert_eq!(groups_of(""), [3]);
    }

    #[test]
    fn sizes_and_times_are_written_as_the_module_of_a_script_writes_them() {
        set_app(App::default());
        for (bytes, text) in [
            (0.0, "0 B"),
            (1_023.0, "1,023 B"),
            (1_024.0, "1.0 KB"),
            (10_240.0, "10 KB"),
            (1_048_575.0, "1,024 KB"),
            (12_345_678.0, "12 MB"),
            (1.5e9, "1.4 GB"),
            (3e21, "2,602 EB"),
        ] {
            assert_eq!(size(bytes), text);
        }
        for (seconds, digits, text) in [
            (0.0, 0, "0:00"),
            (187.4, 0, "3:07"),
            (187.4, 1, "3:07.4"),
            (3_723.0, 0, "1:02:03"),
            (59.96, 1, "1:00.0"),
            (7_200.5, 3, "2:00:00.500"),
        ] {
            assert_eq!(duration(seconds, digits), text);
        }
        speaks("ru");
        assert_eq!(size(2_048.0), "2.0 КБ");
    }

    #[test]
    fn several_things_are_one_after_another_in_every_language() {
        let two_and_four = |language: &str| {
            speaks(language);
            (list(["A", "B"]), list(["A", "", "B", "C", "D"]))
        };
        for (language, two, four) in [
            ("en", "A and B", "A, B, C, and D"),
            ("de", "A und B", "A, B, C und D"),
            ("es", "A y B", "A, B, C y D"),
            ("pl", "A i B", "A, B, C i D"),
            ("pt-BR", "A e B", "A, B, C e D"),
            ("ru", "A и B", "A, B, C и D"),
            ("tr", "A ve B", "A, B, C ve D"),
            ("uk", "A і B", "A, B, C і D"),
            ("vi", "A và B", "A, B, C và D"),
            ("zh-CN", "A和B", "A、B、C和D"),
        ] {
            assert_eq!(two_and_four(language), (two.to_owned(), four.to_owned()), "{language}");
        }
        speaks("es");
        for (word, and) in [
            ("Italia", "e"),
            ("hielo", "y"),
            ("historia", "e"),
            ("hi", "e"),
            ("yogur", "y"),
            ("hígado", "y"),
        ] {
            assert_eq!(list(["A", word]), format!("A {and} {word}"));
        }
        speaks("en");
        assert_eq!((list(["A"]), list([""; 2])), ("A".to_owned(), String::new()));
        assert_eq!(facts(["Bold", "", "OFL"]), "Bold, OFL");
        assert_eq!(facts([Value::from("Bold"), Value::from(1_700)]), "Bold, 1,700");
        speaks("zh-CN");
        assert_eq!(facts(["Bold", "OFL"]), "Bold，OFL");
    }

    #[test]
    fn a_date_is_written_as_windows_has_it() {
        let day = date(1_700_000_000_000.0, Clock::None);
        assert!(day.contains("2023"), "{day}");
        let minutes = date(1_700_000_000_000.0, Clock::Minutes);
        let seconds = date(1_700_000_000_000.0, Clock::Seconds);
        assert!(
            minutes.starts_with(&format!("{day} ")) && seconds.len() > minutes.len(),
            "{seconds}"
        );
        assert_eq!(date(f64::MAX, Clock::None), "");
    }
}
