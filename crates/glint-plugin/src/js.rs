//! Numbers and texts as JavaScript has them. The plugin was a script first, and what it made of a seed or a name is
//! to stay what it was: a number is rounded, cut and written here as it was there.

use super::format::ahead_at;
use super::letters;
use glint_num::{nearest_f64, saturating_i64};
use serde_json::{Map, Value as Json};
use std::cmp::Ordering;
use std::fmt::Write as _;

/// 2 to the power of 32.
const WRAPS: f64 = 4_294_967_296.0;

/// `Math.round`: the nearest whole number, and the larger one of two that are as near.
#[must_use]
pub fn round(number: f64) -> f64 {
    // Not the floor of the number and a half: that sum is rounded itself, and what is just below a half would go up.
    let up = number.ceil();
    if up - 0.5 <= number { up } else { up - 1.0 }
}

/// `Math.min` of two: the smaller one, and no number where one of them is none.
#[must_use]
pub fn smaller(one: f64, other: f64) -> f64 {
    if one.is_nan() || other.is_nan() {
        f64::NAN
    } else {
        one.min(other)
    }
}

/// `Math.max` of two: the larger one, and no number where one of them is none.
#[must_use]
pub fn larger(one: f64, other: f64) -> f64 {
    if one.is_nan() || other.is_nan() {
        f64::NAN
    } else {
        one.max(other)
    }
}

/// What a number is for `|`, `^`, `>>` and `Math.imul`: its whole part, wrapped into 32 bits.
#[must_use]
pub fn to_uint32(number: f64) -> u32 {
    if !number.is_finite() {
        return 0;
    }
    let wrapped = number.trunc().rem_euclid(WRAPS);
    u32::try_from(saturating_i64(wrapped)).unwrap_or(0)
}

/// The same as a number with a sign.
#[must_use]
pub fn to_int32(number: f64) -> i32 {
    i32::from_ne_bytes(to_uint32(number).to_ne_bytes())
}

/// `Uint8Array.fromBase64(text)`: the bytes that are written so, or nothing when it isn't that. Blanks count for nothing, and
/// the signs at its end that fill it up can be missing.
#[must_use]
pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    let value = |sign: u8| match sign {
        b'A'..=b'Z' => Some(sign - b'A'),
        b'a'..=b'z' => Some(sign - b'a' + 26),
        b'0'..=b'9' => Some(sign - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let signs = text.bytes();
    let mut signs = signs.filter(|sign| !matches!(sign, b'\t' | b'\n' | 0x0c | b'\r' | b' '));
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut four, mut count) = (0_u32, 0);
    for sign in signs.by_ref() {
        if sign == b'=' {
            // Two of them fill up two signs, and one three.
            let is_full = count == 3 || (count == 2 && signs.next() == Some(b'='));
            if !is_full || signs.next().is_some() {
                return None;
            }
            break;
        }
        four = (four << 6) | u32::from(value(sign)?);
        count += 1;
        if count == 4 {
            bytes.extend_from_slice(&four.to_be_bytes()[1..]);
            (four, count) = (0, 0);
        }
    }
    let filled = (four << (6 * (4 - count))).to_be_bytes();
    match count {
        0 => {}
        2 => bytes.extend_from_slice(&filled[1..2]),
        3 => bytes.extend_from_slice(&filled[1..3]),
        _ => return None,
    }
    Some(bytes)
}

/// `String(number)`: the shortest text that is this number and no other.
#[must_use]
pub fn text(number: f64) -> String {
    if number.is_nan() {
        return "NaN".into();
    }
    if number.is_infinite() {
        return if number > 0.0 {
            "Infinity".into()
        } else {
            "-Infinity".into()
        };
    }
    if number == 0.0 {
        return "0".into();
    }
    // The digits and where the point is among them: 1.2345e-7 is "12345" with the point 6 places before them.
    let written = format!("{:e}", number.abs());
    let (digits, power) = written.split_once('e').unwrap_or((&written, "0"));
    let digits: String = digits.chars().filter(char::is_ascii_digit).collect();
    let digits = evened(digits, number.abs());
    let point = power.parse::<i32>().unwrap_or(0) + 1;
    let count = i32::try_from(digits.len()).unwrap_or(i32::MAX);
    let mut text = String::new();
    if number < 0.0 {
        text.push('-');
    }
    if (count..=21).contains(&point) {
        text.push_str(&digits);
        text.extend((count..point).map(|_| '0'));
    } else if (1..=21).contains(&point) {
        let (whole, part) = digits.split_at(usize::try_from(point).unwrap_or(0));
        let _ = write!(text, "{whole}.{part}");
    } else if (-5..=0).contains(&point) {
        text.push_str("0.");
        text.extend((point..0).map(|_| '0'));
        text.push_str(&digits);
    } else {
        let (first, rest) = digits.split_at(1);
        text.push_str(first);
        if !rest.is_empty() {
            let _ = write!(text, ".{rest}");
        }
        let _ = write!(text, "e{}{}", if point > 0 { '+' } else { '-' }, (point - 1).abs());
    }
    text
}

/// The shortest `digits` of a `number` above 0 as a script has them. Where the number lies right between two that are as
/// short, as 2.37107086181640625 does, Rust takes the upper one, and a script the even one.
fn evened(digits: String, number: f64) -> String {
    /// A number right between two others with up to 17 digits ends with the next one.
    const BEHIND: usize = 40;
    let mut even = digits.clone().into_bytes();
    let Some(last) = even.last_mut().filter(|last| **last % 2 == 1 && digits.len() > 15) else {
        return digits;
    };
    *last -= 1;
    let exact = format!("{number:.BEHIND$e}");
    let (exact, power) = exact.split_once('e').unwrap_or((&exact, "0"));
    let exact: Vec<u8> = exact.bytes().filter(u8::is_ascii_digit).collect();
    let is_between = match exact.strip_prefix(&*even) {
        Some([b'5', rest @ ..]) => rest.iter().all(|digit| *digit == b'0'),
        _ => false,
    };
    let even = String::from_utf8(even).unwrap_or_default();
    // It has to be the same number.
    let is_same = || {
        let (first, rest) = even.split_at_checked(1)?;
        let other: f64 = format!("{first}.{rest}e{power}").parse().ok()?;
        (other.to_bits() == number.to_bits()).then_some(())
    };
    if is_between && is_same().is_some() {
        even
    } else {
        digits
    }
}

/// `Number(number.toPrecision(digits))`: a number with so many digits in all, and the one that is farther from 0 of two that
/// are as near.
#[must_use]
pub fn precise(number: f64, digits: usize) -> f64 {
    /// As many digits as tell whether a number lies right between two others.
    const ALL: usize = 60;
    if !number.is_finite() || number == 0.0 || digits == 0 {
        return number;
    }
    let exact = format!("{:.ALL$e}", number.abs());
    let (exact, power) = exact.split_once('e').unwrap_or((&exact, "0"));
    let (kept, rest): (String, String) = {
        let all: String = exact.chars().filter(char::is_ascii_digit).collect();
        let (kept, rest) = all.split_at_checked(digits).unwrap_or((&all, ""));
        (kept.to_owned(), rest.to_owned())
    };
    let whole: u128 = kept.parse().unwrap_or(0);
    let whole = whole + u128::from(rest.starts_with(['5', '6', '7', '8', '9']));
    let power = power.parse::<i32>().unwrap_or(0) + 1 - i32::try_from(digits).unwrap_or(0);
    let near: f64 = format!("{whole}e{power}").parse().unwrap_or(number);
    near.copysign(number)
}

/// `number.toFixed(digits)`: with so many digits after the point, and the one that is farther from 0 of two that
/// are as near.
#[must_use]
pub fn fixed(number: f64, digits: usize) -> String {
    if !number.is_finite() || number.abs() >= 1e21 {
        return text(number);
    }
    // Rust takes the even one of two that are as near. They are, when a 5 and then nothing comes after the digits.
    let long = format!("{:.*}", digits + 30, number.abs());
    let cut = long.len() - 30;
    let is_half = long
        .get(cut..)
        .is_some_and(|rest| rest.starts_with('5') && rest.bytes().skip(1).all(|digit| digit == b'0'));
    let rounded = if is_half {
        let mut kept: Vec<u8> = long.bytes().take(cut).collect();
        // One more in the last place, carried on for as long as there are nines.
        let mut at = kept.len();
        let mut carries = true;
        while carries && at > 0 {
            at -= 1;
            match kept[at] {
                b'.' => {}
                b'9' => kept[at] = b'0',
                digit => {
                    kept[at] = digit + 1;
                    carries = false;
                }
            }
        }
        if carries {
            kept.insert(0, b'1');
        }
        let kept = String::from_utf8(kept).unwrap_or_default();
        kept.strip_suffix('.').map_or_else(|| kept.clone(), str::to_owned)
    } else {
        format!("{:.*}", digits, number.abs())
    };
    // One below 0 keeps its sign, even where nothing is left of it.
    if number < 0.0 { format!("-{rounded}") } else { rounded }
}

/// `Number(text)`: the number that is written in `text`, or `NaN`.
#[must_use]
pub fn number(text: &str) -> f64 {
    let text = letters::trimmed(text);
    if text.is_empty() {
        return 0.0;
    }
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if unsigned == "Infinity" {
        return if text.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(digits) = text.strip_prefix(prefix) {
            let is_whole = !digits.is_empty() && digits.chars().all(|digit| digit.is_digit(radix));
            return if is_whole { whole_of(digits, radix) } else { f64::NAN };
        }
    }
    let is_written = unsigned
        .bytes()
        .all(|sign| sign.is_ascii_digit() || matches!(sign, b'.' | b'e' | b'E' | b'+' | b'-'))
        && unsigned.bytes().any(|sign| sign.is_ascii_digit());
    if is_written {
        text.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// `Number.parseInt(text, 16)`: the number that the hexadecimal digits at the beginning of `text` are, or `NaN`. A
/// sign and "0x" may stand before them.
#[must_use]
pub fn parse_hex(text: &str) -> f64 {
    let text = text.trim_start_matches(letters::is_space);
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    let digits = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
        .unwrap_or(unsigned);
    let digits: String = digits.chars().take_while(char::is_ascii_hexdigit).collect();
    if digits.is_empty() {
        return f64::NAN;
    }
    let size = whole_of(&digits, 16);
    if text.starts_with('-') { -size } else { size }
}

/// The number nearest to the whole one that these digits are, however many there are. `radix` is 2, 8 or 16.
fn whole_of(digits: &str, radix: u32) -> f64 {
    let bits = radix.ilog2();
    // The bits from the first one that is set on: as many as are left of a u64 beside one that says whether anything
    // comes after them. That one settles which way a half goes.
    let (mut head, mut goes_on, mut left) = (0_u64, false, 0_u32);
    for digit in digits.chars().filter_map(|digit| digit.to_digit(radix)) {
        if head >> (62 - bits) == 0 {
            head = (head << bits) | u64::from(digit);
        } else {
            goes_on |= digit != 0;
            left = left.saturating_add(bits);
        }
    }
    let head = nearest_f64((head << 1) | u64::from(goes_on)) / 2.0;
    // Each step is exact, up to where the number is larger than any float.
    (0..left.min(2048)).fold(head, |size, _| size * 2.0)
}

/// `Date.parse(text)` of a day or a moment as ISO 8601 has it, in milliseconds since 1970: "2026-12-05T10:11:12.5+09:00". A
/// day is one of Greenwich, and a time without a zone is one of this PC's.
#[must_use]
pub fn date(text: &str) -> Option<f64> {
    let (day, time) = match text.split_once(['T', 't']) {
        Some((day, time)) => (day, Some(time)),
        None => (text, None),
    };
    let day = day_in(day)? * 86_400_000.0;
    let Some(time) = time else { return Some(day) };
    let (clock, ahead) = match time.find(['Z', 'z', '+', '-']) {
        Some(at) => (time.get(..at)?, Some(zone_in(time.get(at..)?)?)),
        None => (time, None),
    };
    let at = day + clock_in(clock)?;
    Some(match ahead {
        Some(ahead) => at - ahead,
        // What a clock here says is by so much ahead of Greenwich as it is then.
        None => at - ahead_at(at - ahead_at(at)),
    })
}

/// So many digits, and nothing else, as a number.
fn digits(text: &str, count: usize) -> Option<f64> {
    let is_right = text.len() == count && text.bytes().all(|byte| byte.is_ascii_digit());
    text.parse().ok().filter(|_| is_right)
}

/// The days from the first one of 1970 to "2026-12-05", "2026-12" or "2026". The 30th of February is one of March.
fn day_in(text: &str) -> Option<f64> {
    let mut parts = text.split('-');
    let year = digits(parts.next()?, 4)?;
    let month = parts.next().map_or(Some(1.0), |part| digits(part, 2))?;
    let day = parts.next().map_or(Some(1.0), |part| digits(part, 2))?;
    if parts.next().is_some() || !(1.0..=12.0).contains(&month) || !(1.0..=31.0).contains(&day) {
        return None;
    }
    // Counted from March on, the leap day is the last of a year.
    let (years, months) = if month > 2.0 {
        (year, month - 3.0)
    } else {
        (year - 1.0, month + 9.0)
    };
    let leaps = (years / 4.0).floor() - (years / 100.0).floor() + (years / 400.0).floor();
    Some(years * 365.0 + leaps + ((months * 153.0 + 2.0) / 5.0).floor() + day - 1.0 - 719_468.0)
}

/// The milliseconds of a day until "10:11:12.5" or "10:11".
fn clock_in(text: &str) -> Option<f64> {
    let (whole, part) = match text.split_once('.') {
        Some((whole, part)) => (whole, Some(part)),
        None => (text, None),
    };
    let mut parts = whole.split(':');
    let hour = digits(parts.next()?, 2)?;
    let minute = digits(parts.next()?, 2)?;
    let second = parts.next().map(|part| digits(part, 2));
    // Only a second has parts.
    if parts.next().is_some() || (part.is_some() && second.is_none()) {
        return None;
    }
    let second = second.unwrap_or(Some(0.0))?;
    let part = match part {
        Some(part) if !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) => {
            // All behind the third digit is less than there is room for.
            format!("{part:0<3}").get(..3)?.parse().ok()?
        }
        Some(_) => return None,
        None => 0.0,
    };
    let at = ((hour * 60.0 + minute) * 60.0 + second) * 1_000.0 + part;
    // A day can end at 24:00.
    (minute < 60.0 && second < 60.0 && at <= 86_400_000.0).then_some(at)
}

/// By how many milliseconds "Z", "+09:00" or "-0930" is ahead of Greenwich.
fn zone_in(text: &str) -> Option<f64> {
    if text.eq_ignore_ascii_case("z") {
        return Some(0.0);
    }
    let (sign, rest) = if let Some(rest) = text.strip_prefix('-') {
        (-1.0, rest)
    } else {
        (1.0, text.strip_prefix('+')?)
    };
    let (hours, minutes) = match rest.split_once(':') {
        Some(both) => both,
        None => rest.split_at_checked(2)?,
    };
    let (hours, minutes) = (digits(hours, 2)?, digits(minutes, 2)?);
    (hours < 24.0 && minutes < 60.0).then_some(sign * (hours * 60.0 + minutes) * 60_000.0)
}

/// `text.length`: how long a text is as JavaScript counts, where a sign beyond the first 65,536 counts twice.
#[must_use]
pub fn length(text: &str) -> usize {
    text.encode_utf16().count()
}

/// `text.slice(0, most)`: as much of a text as is so long at the most. It never ends within a character.
#[must_use]
pub fn first(text: &str, most: usize) -> &str {
    let mut long = 0;
    let end = text.char_indices().find(|(_, letter)| {
        long += letter.len_utf16();
        long > most
    });
    end.map_or(text, |(at, _)| text.split_at(at).0)
}

/// Which of two texts comes first for `<`: by their UTF-16 units, as `sort()` has them too.
#[must_use]
pub fn order(one: &str, other: &str) -> Ordering {
    one.encode_utf16().cmp(other.encode_utf16())
}

/// A number as JSON has it: one without a fraction is a whole number, as every number of a script is. Two values
/// that are the same number are then the same value, and Glint reads a count where it wants one.
#[must_use]
pub fn num(number: f64) -> Json {
    /// Up to here every whole number is one that a float holds exactly.
    const EXACT: f64 = 9_007_199_254_740_992.0;
    if number.fract() == 0.0 && number.abs() < EXACT {
        Json::from(saturating_i64(number))
    } else {
        serde_json::Number::from_f64(number).map_or(Json::Null, Json::Number)
    }
}

/// `value` with every number in it as [`num`] has it.
#[must_use]
pub fn tidy(mut value: Json) -> Json {
    fn tidied(value: &mut Json) {
        match value {
            Json::Number(number) if number.is_f64() => *value = num(number.as_f64().unwrap_or(0.0)),
            Json::Array(list) => list.iter_mut().for_each(tidied),
            Json::Object(map) => map.values_mut().for_each(tidied),
            _ => {}
        }
    }
    tidied(&mut value);
    value
}

/// Whether two values are the same as JSON, however their numbers are held and in whatever order their keys are.
#[must_use]
pub fn same(one: &Json, other: &Json) -> bool {
    match (one, other) {
        (Json::Number(one), Json::Number(other)) => one.as_f64() == other.as_f64(),
        (Json::Array(one), Json::Array(other)) => {
            one.len() == other.len() && one.iter().zip(other).all(|(one, other)| same(one, other))
        }
        (Json::Object(one), Json::Object(other)) => {
            one.len() == other.len()
                && one
                    .iter()
                    .all(|(key, value)| other.get(key).is_some_and(|there| same(value, there)))
        }
        _ => one == other,
    }
}

/// `JSON.stringify(value)`: on one line, with each number as [`text`] writes it.
#[must_use]
pub fn stringify(value: &Json) -> String {
    let mut written = String::new();
    write_json(value, None, 0, &mut written);
    written
}

/// `JSON.stringify(value, null, indent)`: on many lines, each level so many spaces further in.
#[must_use]
pub fn stringify_pretty(value: &Json, indent: usize) -> String {
    let mut written = String::new();
    write_json(value, Some(indent), 0, &mut written);
    written
}

fn write_json(value: &Json, indent: Option<usize>, depth: usize, written: &mut String) {
    let line = |written: &mut String, depth: usize| {
        if let Some(indent) = indent {
            written.push('\n');
            written.extend(std::iter::repeat_n(' ', indent * depth));
        }
    };
    match value {
        Json::Number(number) => match number.as_f64() {
            Some(float) if number.is_f64() => {
                written.push_str(&if float.is_finite() { text(float) } else { "null".into() });
            }
            _ => written.push_str(&number.to_string()),
        },
        Json::Array(list) if list.is_empty() => written.push_str("[]"),
        Json::Array(list) => {
            written.push('[');
            for (at, item) in list.iter().enumerate() {
                if at > 0 {
                    written.push(',');
                }
                line(written, depth + 1);
                write_json(item, indent, depth + 1, written);
            }
            line(written, depth);
            written.push(']');
        }
        Json::Object(map) if map.is_empty() => written.push_str("{}"),
        Json::Object(map) => {
            written.push('{');
            for (at, (key, item)) in map.iter().enumerate() {
                if at > 0 {
                    written.push(',');
                }
                line(written, depth + 1);
                written.push_str(&Json::from(key.as_str()).to_string());
                written.push_str(if indent.is_some() { ": " } else { ":" });
                write_json(item, indent, depth + 1, written);
            }
            line(written, depth);
            written.push('}');
        }
        other => written.push_str(&other.to_string()),
    }
}

/// An object of these keys, in this order. One that has nothing (`None`) is left out, as a key is that is
/// `undefined` in a script.
#[must_use]
pub fn object<Key: Into<String>>(entries: impl IntoIterator<Item = (Key, Option<Json>)>) -> Map<String, Json> {
    let known = entries
        .into_iter()
        .filter_map(|(key, value)| Some((key.into(), value?)));
    known.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
    fn a_number_can_have_only_so_many_digits() {
        for (number, near) in [
            (999_950.0, 1_000_000.0),
            (999_949.0, 999_900.0),
            (999.999_94, 1_000.0),
            (-12_345.0, -12_350.0),
            (0.000_123_45, 0.000_123_4),
            (7.0, 7.0),
            (0.0, 0.0),
        ] {
            assert_eq!(precise(number, 4).to_bits(), f64::to_bits(near), "{number}");
        }
    }

    #[test]
    fn a_number_between_two_that_are_as_short_ends_with_an_even_digit() {
        for (number, written) in [
            (2.371_070_861_816_406_2, "2.3710708618164062"),
            (-2.371_070_861_816_406_2, "-2.3710708618164062"),
            (0.100_000_001_490_116_12, "0.10000000149011612"),
            (5e-324, "5e-324"),
            (9_007_199_254_740_992.0, "9007199254740992"),
            (1.0 / 3.0, "0.3333333333333333"),
        ] {
            assert_eq!(text(number), written);
        }
        // A float of 32 bits often ends with a 5 that one digit less has no room for. What each of these is in a script:
        // `new Float32Array([…]).map(String)`.
        let floats = [
            (0x4017_bfa0_u32, "2.3710708618164062"),
            (0x3e12_3457, "0.14277778565883636"),
            (0x41c8_0001, "25.000001907348633"),
            (0x4217_0003, "37.75001144409180"),
        ];
        for (bits, written) in floats {
            let float = f64::from(f32::from_bits(bits));
            let own: f64 = written.parse().expect("a number");
            assert_eq!(own.to_bits(), float.to_bits());
            assert_eq!(text(float), written.trim_end_matches('0'));
        }
    }

    #[test]
    fn base64_is_read_as_a_script_reads_it() {
        let read = |text: &str| from_base64(text).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        for (text, bytes) in [
            ("", ""),
            ("TWFu", "Man"),
            ("TWE=", "Ma"),
            ("TWE", "Ma"),
            ("TQ==", "M"),
            (" T W\n\tF\ru TQ = = ", "ManM"),
        ] {
            assert_eq!(read(text).as_deref(), Some(bytes), "{text:?}");
        }
        for wrong in [
            "T", "TWFuT", "TQ=", "T===", "TWE==", "TWFu=", "TQ==TQ==", "TW-_", "TWFü",
        ] {
            assert_eq!(from_base64(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn a_number_is_rounded_and_wrapped_as_a_script_does_it() {
        assert_eq!(
            [round(2.5), round(-2.5), round(-2.51), round(0.49), round(-0.2)],
            [3.0, -2.0, -3.0, 0.0, -0.0]
        );
        // The largest one below a half, and one so large that a half more is rounded up.
        assert_eq!(
            [
                round(0.5_f64.next_down()),
                round(4_503_599_627_370_497.0),
                round(4_503_599_627_370_495.5)
            ],
            [0.0, 4_503_599_627_370_497.0, 4_503_599_627_370_496.0]
        );
        assert!(round(f64::NAN).is_nan() && round(f64::INFINITY) == f64::INFINITY);
        assert_eq!(
            [to_uint32(-1.0), to_uint32(4_294_967_297.9), to_uint32(f64::NAN)],
            [4_294_967_295, 1, 0]
        );
        assert_eq!(
            [to_int32(2_654_435_769.0), to_int32(-5.9), to_int32(2_147_483_648.0)],
            [-1_640_531_527, -5, i32::MIN]
        );
    }

    #[test]
    fn what_is_no_number_is_neither_the_smaller_nor_the_larger_one() {
        assert_eq!((smaller(1.0, 2.0), larger(1.0, 2.0)), (1.0, 2.0));
        assert!(smaller(1.0, f64::NAN).is_nan() && larger(f64::NAN, 1.0).is_nan());
    }

    #[test]
    fn a_number_is_written_as_a_script_writes_it() {
        for (number, written) in [
            (0.0, "0"),
            (-0.0, "0"),
            (1.0, "1"),
            (-12.5, "-12.5"),
            (0.1 + 0.2, "0.30000000000000004"),
            (123_456_789_012_345_680_000.0, "123456789012345680000"),
            (1e21, "1e+21"),
            (1.5e300, "1.5e+300"),
            (0.000_001, "0.000001"),
            (0.000_000_123, "1.23e-7"),
            (1e-7, "1e-7"),
            (100.0, "100"),
            (f64::NAN, "NaN"),
            (f64::NEG_INFINITY, "-Infinity"),
        ] {
            assert_eq!(text(number), written);
        }
        for (number, digits, written) in [
            (0.125, 2, "0.13"),
            (-0.125, 2, "-0.13"),
            (2.5, 0, "3"),
            (0.5, 0, "1"),
            (1.005, 2, "1.00"),
            (9.995, 1, "10.0"),
            (0.999_5, 3, "1.000"),
            (99.5, 0, "100"),
            (-0.000_1, 2, "-0.00"),
            (-0.0, 2, "0.00"),
            (7.123_45, 3, "7.123"),
            (12.0, 2, "12.00"),
        ] {
            assert_eq!(fixed(number, digits), written, "{number} with {digits}");
        }
    }

    #[test]
    fn a_text_is_read_as_a_number_as_a_script_reads_it() {
        assert_eq!(
            [
                number(" 90 "),
                number(""),
                number("0x1f"),
                number("-1.5e2"),
                number(".5")
            ],
            [90.0, 0.0, 31.0, -150.0, 0.5]
        );
        for text in ["90deg", "nan", "inf", "e", "0x", "0x+5", "-0x5", "0b12"] {
            assert!(number(text).is_nan(), "{text}");
        }
        // What is blank to a script is no other set than its `\s`.
        assert_eq!(
            [number("\u{feff} 90\u{a0}"), number("0b101"), number("0O17")],
            [90.0, 5.0, 15.0]
        );
        assert!(number("90\u{85}").is_nan());
        assert_eq!(
            [
                parse_hex("1b2430"),
                parse_hex("ffzz"),
                parse_hex(" -0xFFg"),
                parse_hex("+a"),
                parse_hex("00000000000000000ff")
            ],
            [1_778_736.0, 255.0, -255.0, 10.0, 255.0]
        );
        // With more digits than a float holds, it is the nearest one, and the even one of two that are as near.
        assert_eq!(
            [
                parse_hex("20000000000001"),
                parse_hex("20000000000003"),
                parse_hex("200000000000010000000001"),
                number("0xffffffffffffffffff"),
                parse_hex(&"f".repeat(400))
            ]
            .map(text),
            [
                "9007199254740992",
                "9007199254740996",
                "9.903520314283044e+27",
                "4.722366482869645e+21",
                "Infinity"
            ]
        );
        assert!(parse_hex("zz").is_nan() && parse_hex("-").is_nan() && parse_hex("0x").is_nan());
        assert_eq!(
            (length("a\u{1f600}"), order("\u{1f600}", "\u{ff5e}")),
            (3, Ordering::Less)
        );
    }

    #[test]
    fn json_is_written_and_compared_with_numbers_as_a_script_has_them() {
        let value = json!({"b": [1.0, 2.5, {"c": null}], "a": "x\"\n", "n": 1e21, "e": {}, "l": []});
        assert_eq!(
            stringify(&value),
            r#"{"b":[1,2.5,{"c":null}],"a":"x\"\n","n":1e+21,"e":{},"l":[]}"#
        );
        assert_eq!(
            stringify_pretty(&json!({"a": [1, {"b": 2.0}], "e": []}), 2),
            "{\n  \"a\": [\n    1,\n    {\n      \"b\": 2\n    }\n  ],\n  \"e\": []\n}"
        );
        assert_eq!((num(50.0), num(0.5), num(-0.0)), (json!(50), json!(0.5), json!(0)));
        assert_eq!(tidy(json!({"a": [50.0, 0.5]})), json!({"a": [50, 0.5]}));
        assert!(same(&json!({"a": 1, "b": [2.0]}), &json!({"b": [2], "a": 1.0})));
        assert!(!same(&json!({"a": 1}), &json!({"a": 1, "b": 2})));
        let made = object([("a", Some(json!(1))), ("b", None), ("c", Some(json!("x")))]);
        assert_eq!(Json::Object(made).to_string(), r#"{"a":1,"c":"x"}"#);
    }
}
