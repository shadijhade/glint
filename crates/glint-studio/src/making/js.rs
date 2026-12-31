//! Numbers and texts as JavaScript has them. The studio was a script first, and what it made of a seed or a name is
//! to stay what it was: a number is rounded, cut and written here as it was there.

use glint_model::num::{nearest_f64, saturating_i64};
use serde_json::{Map, Value as Json};
use std::cmp::Ordering;
use std::fmt::Write as _;

/// 2 to the power of 32.
const WRAPS: f64 = 4_294_967_296.0;

/// `Math.round`: the nearest whole number, and the larger one of two that are as near.
#[must_use]
pub fn round(number: f64) -> f64 {
    (number + 0.5).floor()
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
    let is_nothing = rounded.bytes().all(|sign| sign == b'0' || sign == b'.');
    if number < 0.0 && !is_nothing {
        format!("-{rounded}")
    } else {
        rounded
    }
}

/// `Number(text)`: the number that is written in `text`, or `NaN`.
#[must_use]
pub fn number(text: &str) -> f64 {
    let text = text.trim();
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
            return u64::from_str_radix(digits, radix).map_or(f64::NAN, nearest_f64);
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

/// `Number.parseInt(text, 16)`: the number that the hexadecimal digits at the beginning of `text` are, or `NaN`.
#[must_use]
pub fn parse_hex(text: &str) -> f64 {
    let digits: String = text
        .trim_start()
        .chars()
        .take_while(char::is_ascii_hexdigit)
        .take(13)
        .collect();
    u64::from_str_radix(&digits, 16).map_or(f64::NAN, nearest_f64)
}

/// `text.length`: how long a text is as JavaScript counts, where a sign beyond the first 65,536 counts twice.
#[must_use]
pub fn length(text: &str) -> usize {
    text.encode_utf16().count()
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
    fn a_number_is_rounded_and_wrapped_as_a_script_does_it() {
        assert_eq!(
            [round(2.5), round(-2.5), round(-2.51), round(0.49), round(-0.2)],
            [3.0, -2.0, -3.0, 0.0, -0.0]
        );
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
            (-0.000_1, 2, "0.00"),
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
        assert!(number("90deg").is_nan() && number("nan").is_nan() && number("inf").is_nan() && number("e").is_nan());
        assert_eq!([parse_hex("1b2430"), parse_hex("ffzz")], [1_778_736.0, 255.0]);
        assert!(parse_hex("zz").is_nan());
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
