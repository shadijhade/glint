//! JSON is read only as far as it is needed. What is nested stays the text that it is in the file, to the last digit.

use super::bytes::hex_of;
use super::long;
use super::numbers::{real_from, write_digits};
use super::values::Cell;
use std::borrow::Cow;
use std::fmt::Write as _;

/// A member of an object, or an element of an array, which has no name.
#[derive(Debug, Clone, PartialEq)]
pub struct Part<'a> {
    /// What the member is called.
    pub name: Cow<'a, str>,
    /// Its value, as the text that it is.
    pub json: &'a str,
}

/// The bytes of a text from one place to another, which both stand beside a sign of JSON.
fn part(text: &str, from: usize, to: usize) -> &str {
    text.get(from..to).unwrap_or_default()
}

/// What stands in an object or an array, each as the text that it is. The JSON has no spaces around it, and is known to be
/// right ([`is_json`]).
pub fn parts_of(json: &str) -> impl Iterator<Item = Part<'_>> {
    let bytes = json.as_bytes();
    let is_object = bytes.first() == Some(&b'{');
    let mut at = skip_space(bytes, 1);
    std::iter::from_fn(move || {
        if at + 1 >= bytes.len() {
            return None;
        }
        let mut name = Cow::Borrowed("");
        if is_object {
            let end = end_of_text(bytes, at);
            name = text_from(part(json, at, end));
            // Behind the colon.
            at = skip_space(bytes, skip_space(bytes, end) + 1);
        }
        let end = end_of_value(bytes, at);
        let value = part(json, at, end);
        // Behind the comma. It goes on in any case, also in what is no JSON.
        at = skip_space(bytes, skip_space(bytes, end) + 1);
        Some(Part { name, json: value })
    })
}

/// The value of a cell that is written as JSON. What is nested stays JSON.
#[must_use]
pub fn cell_from(json: &str) -> Cell {
    match json.as_bytes().first() {
        Some(b'"') => Cell::text(text_from(json)),
        Some(b'{' | b'[') => Cell::Json(json.into()),
        Some(b't') => Cell::Bool(true),
        Some(b'f') => Cell::Bool(false),
        Some(b'n') => Cell::Nothing,
        _ if is_whole(json) => long::whole_from(json),
        _ => real_from(json),
    }
}

/// Whether a text is digits, and perhaps a minus before them.
#[must_use]
pub fn is_whole(text: &str) -> bool {
    let digits = text.strip_prefix('-').unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// A value as JSON.
#[must_use]
pub fn json_of(cell: &Cell) -> String {
    let mut json = String::new();
    write_json(&mut json, cell);
    json
}

/// Writes a value as JSON at the end of a text. Bytes are a text of two digits for each, as there is nothing better for
/// them.
pub fn write_json(to: &mut String, cell: &Cell) {
    match cell {
        Cell::Nothing => to.push_str("null"),
        Cell::Bool(is) => to.push_str(if *is { "true" } else { "false" }),
        Cell::Whole(number) => {
            let _ = write!(to, "{number}");
        }
        Cell::Long(digits) => to.push_str(digits),
        // JSON has no word for what is greater than all numbers, but this is read as such everywhere.
        Cell::Real(number) if number.is_infinite() => to.push_str(if *number < 0.0 { "-9e999" } else { "9e999" }),
        Cell::Real(number) => write_digits(to, *number),
        Cell::Text(text) => write_text(to, text),
        Cell::Bytes(bytes) => {
            let _ = write!(to, "\"{}\"", hex_of(bytes));
        }
        Cell::Json(json) => to.push_str(json),
        // A number has to begin with a digit there: ".5" doesn't.
        Cell::Decimal(written) => {
            let (sign, number) = written
                .strip_prefix('-')
                .map_or(("", &**written), |number| ("-", number));
            to.push_str(sign);
            to.push_str(if number.starts_with('.') { "0" } else { "" });
            to.push_str(number);
        }
    }
}

/// Writes a text between quotes at the end of another, as `JSON.stringify` does.
pub fn write_text(to: &mut String, text: &str) {
    to.push('"');
    let mut from = 0;
    for (at, byte) in text.bytes().enumerate() {
        let escape = match byte {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            0x08 => "\\b",
            0x0c => "\\f",
            b'\n' => "\\n",
            b'\r' => "\\r",
            b'\t' => "\\t",
            0..0x20 => "",
            _ => continue,
        };
        to.push_str(part(text, from, at));
        to.push_str(escape);
        if escape.is_empty() {
            let _ = write!(to, "\\u{byte:04x}");
        }
        from = at + 1;
    }
    to.push_str(part(text, from, text.len()));
    to.push('"');
}

/// A value in JSON as the name of a member, which is always a text.
#[must_use]
pub fn as_key(json: String) -> String {
    if json.starts_with('"') {
        return json;
    }
    let mut key = String::with_capacity(json.len() + 2);
    write_text(&mut key, &json);
    key
}

/// Where the value ends that begins at `at`. It is the end of the text when it goes on behind that.
#[must_use]
pub fn end_of_value(json: &[u8], at: usize) -> usize {
    let rest = |from: usize| json.get(from..).unwrap_or_default();
    match json.get(at) {
        Some(b'"') => end_of_text(json, at),
        Some(b'{' | b'[') => {
            let mut depth = 0_usize;
            let mut at = at;
            while let Some(found) = rest(at)
                .iter()
                .position(|byte| matches!(byte, b'"' | b'{' | b'}' | b'[' | b']'))
            {
                at += found;
                match json.get(at) {
                    Some(b'"') => {
                        at = end_of_text(json, at);
                        continue;
                    }
                    Some(b'{' | b'[') => depth += 1,
                    _ => depth = depth.saturating_sub(1),
                }
                at += 1;
                if depth == 0 {
                    return at;
                }
            }
            json.len()
        }
        _ => {
            let is_end = |byte: &u8| matches!(byte, b' ' | b'\t'..=b'\r' | b',' | b']' | b'}');
            rest(at).iter().position(is_end).map_or(json.len(), |end| at + end)
        }
    }
}

/// Where something else than a space stands from `at` on.
#[must_use]
pub fn skip_space(json: &[u8], at: usize) -> usize {
    let rest = json.get(at..).unwrap_or_default();
    let end = rest
        .iter()
        .position(|byte| !matches!(byte, b' ' | b'\t' | b'\r' | b'\n'));
    end.map_or_else(|| json.len().max(at), |end| at + end)
}

/// JSON without the spaces and line breaks that stand between its parts.
#[must_use]
pub fn without_spaces(json: &str) -> Cow<'_, str> {
    let bytes = json.as_bytes();
    let mut kept = String::new();
    let (mut from, mut at) = (0, 0);
    while let Some(byte) = bytes.get(at) {
        match byte {
            b'"' => at = end_of_text(bytes, at),
            b' ' | b'\t' | b'\r' | b'\n' => {
                kept.push_str(part(json, from, at));
                at = skip_space(bytes, at);
                from = at;
            }
            _ => at += 1,
        }
    }
    if from == 0 && kept.is_empty() {
        return Cow::Borrowed(json);
    }
    kept.push_str(part(json, from, json.len()));
    Cow::Owned(kept)
}

/// Where the text in quotes ends that begins at `at`.
fn end_of_text(json: &[u8], at: usize) -> usize {
    let mut from = at + 1;
    while let Some(found) = memchr::memchr2(b'"', b'\\', json.get(from..).unwrap_or_default()) {
        let found = from + found;
        if json.get(found) == Some(&b'"') {
            return found + 1;
        }
        // Whatever stands behind a \ belongs to that.
        from = found + 2;
    }
    json.len()
}

/// The text that is written in quotes.
#[must_use]
pub fn text_from(json: &str) -> Cow<'_, str> {
    let inside = part(json, 1, json.len().saturating_sub(1));
    if memchr::memchr(b'\\', inside.as_bytes()).is_none() {
        return Cow::Borrowed(inside);
    }
    let mut text = String::with_capacity(inside.len());
    let mut rest = inside.chars();
    // The first half of a character that is written in two.
    let mut half: Option<u32> = None;
    while let Some(letter) = rest.next() {
        let code = if letter == '\\' {
            match rest.next() {
                Some('u') => rest
                    .by_ref()
                    .take(4)
                    .try_fold(0, |code, digit| Some(code * 16 + digit.to_digit(16)?)),
                Some('n') => Some(0x0a),
                Some('t') => Some(0x09),
                Some('r') => Some(0x0d),
                Some('b') => Some(0x08),
                Some('f') => Some(0x0c),
                other => other.map(u32::from),
            }
        } else {
            Some(u32::from(letter))
        };
        let code = code.unwrap_or(0xfffd);
        let first = half.take();
        if let (Some(first), 0xdc00..=0xdfff) = (first, code) {
            let whole = 0x10000 + ((first - 0xd800) << 10) + (code - 0xdc00);
            text.push(char::from_u32(whole).unwrap_or('\u{fffd}'));
            continue;
        }
        // An escape such as \ud800 can stand for half a character, which no text holds.
        if first.is_some() {
            text.push('\u{fffd}');
        }
        if (0xd800..=0xdbff).contains(&code) {
            half = Some(code);
        } else {
            text.push(char::from_u32(code).unwrap_or('\u{fffd}'));
        }
    }
    if half.is_some() {
        text.push('\u{fffd}');
    }
    Cow::Owned(text)
}

/// Whether a text is JSON, as `JSON.parse` has it.
#[must_use]
pub fn is_json(text: &str) -> bool {
    let json = text.as_bytes();
    // For each object and array that is open, whether it is an object. So nothing stands in itself for ever.
    let mut open: Vec<bool> = Vec::new();
    let mut at = skip_space(json, 0);
    loop {
        // A value begins here.
        match json.get(at) {
            Some(b'{') => {
                at = skip_space(json, at + 1);
                if json.get(at) == Some(&b'}') {
                    at += 1;
                } else {
                    open.push(true);
                    let Some(value) = behind_name(json, at) else {
                        return false;
                    };
                    at = value;
                    continue;
                }
            }
            Some(b'[') => {
                at = skip_space(json, at + 1);
                if json.get(at) == Some(&b']') {
                    at += 1;
                } else {
                    open.push(false);
                    continue;
                }
            }
            _ => match end_of_scalar(json, at) {
                Some(end) => at = end,
                None => return false,
            },
        }
        // A value has ended, and perhaps what it stands in too.
        loop {
            at = skip_space(json, at);
            let Some(is_object) = open.last() else {
                return at == json.len();
            };
            match (json.get(at), is_object) {
                (Some(b','), true) => {
                    let Some(value) = behind_name(json, skip_space(json, at + 1)) else {
                        return false;
                    };
                    at = value;
                    break;
                }
                (Some(b','), false) => {
                    at = skip_space(json, at + 1);
                    break;
                }
                (Some(b'}'), true) | (Some(b']'), false) => {
                    open.pop();
                    at += 1;
                }
                _ => return false,
            }
        }
    }
}

/// Where the value of a member begins whose name is at `at`.
fn behind_name(json: &[u8], at: usize) -> Option<usize> {
    let end = (json.get(at) == Some(&b'"')).then(|| end_of_right_text(json, at))??;
    let colon = skip_space(json, end);
    (json.get(colon) == Some(&b':')).then(|| skip_space(json, colon + 1))
}

/// Where a text, a number or a word ends that is right.
fn end_of_scalar(json: &[u8], at: usize) -> Option<usize> {
    let rest = json.get(at..)?;
    for word in [&b"true"[..], b"false", b"null"] {
        if rest.starts_with(word) {
            return Some(at + word.len());
        }
    }
    if rest.first()? == &b'"' {
        return end_of_right_text(json, at);
    }
    let digits = |from: usize| {
        json.get(from..)
            .unwrap_or_default()
            .iter()
            .take_while(|byte| byte.is_ascii_digit())
            .count()
    };
    let begin = at + usize::from(rest.first()? == &b'-');
    let count = digits(begin);
    if count == 0 || (count > 1 && json.get(begin) == Some(&b'0')) {
        return None;
    }
    let mut end = begin + count;
    if json.get(end) == Some(&b'.') {
        let count = digits(end + 1);
        if count == 0 {
            return None;
        }
        end += 1 + count;
    }
    if let Some(b'e' | b'E') = json.get(end) {
        let sign = usize::from(matches!(json.get(end + 1), Some(b'+' | b'-')));
        let count = digits(end + 1 + sign);
        if count == 0 {
            return None;
        }
        end += 1 + sign + count;
    }
    Some(end)
}

/// Where a text in quotes ends, if each sign in it can stand there.
fn end_of_right_text(json: &[u8], at: usize) -> Option<usize> {
    let mut at = at + 1;
    loop {
        match json.get(at)? {
            b'"' => return Some(at + 1),
            b'\\' => match json.get(at + 1)? {
                b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => at += 2,
                b'u' => {
                    let digits = json.get(at + 2..at + 6)?;
                    if !digits.iter().all(u8::is_ascii_hexdigit) {
                        return None;
                    }
                    at += 6;
                }
                _ => return None,
            },
            0..0x20 => return None,
            _ => at += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_stands_in_json_stays_as_it_is() {
        let json = r#"{ "a" : 1.50, "b\n" :[1, {"c": "]}\""}] ,"d":{}, "":null }"#;
        let parts: Vec<(String, &str)> = parts_of(json).map(|part| (part.name.into_owned(), part.json)).collect();
        let said = [
            ("a", "1.50"),
            ("b\n", r#"[1, {"c": "]}\""}]"#),
            ("d", "{}"),
            ("", "null"),
        ];
        assert_eq!(parts, said.map(|(name, json)| (name.to_owned(), json)));
        let elements: Vec<&str> = parts_of("[1 , \"a,b\",[2]]").map(|part| part.json).collect();
        assert_eq!(elements, ["1", "\"a,b\"", "[2]"]);
        assert_eq!(parts_of("[ ]").count() + parts_of("{}").count(), 0);
        // What is no JSON comes to an end, too.
        for broken in ["{", "[", "{\"", "[1,,2", "{a", "[\"\\", "{\"a\":", "}", ""] {
            assert!(parts_of(broken).count() < 9, "{broken}");
        }
    }

    #[test]
    fn a_value_is_read_and_written() {
        for (json, cell) in [
            ("null", Cell::Nothing),
            ("true", Cell::Bool(true)),
            ("12", Cell::Whole(12)),
            ("123456789012345678901", Cell::Long("123456789012345678901".into())),
            ("1.5", Cell::Real(1.5)),
            ("1.50", Cell::Decimal("1.50".into())),
            (r#""a\"\\\b\f\n\r\t\u0001é""#, Cell::text("a\"\\\u{8}\u{c}\n\r\t\u{1}é")),
            (r#"{"a":1}"#, Cell::Json(r#"{"a":1}"#.into())),
        ] {
            assert_eq!(cell_from(json), cell);
            assert_eq!(json_of(&cell), json);
        }
        assert_eq!(json_of(&Cell::Real(3.0)), "3.0");
        assert_eq!(json_of(&Cell::Real(f64::NEG_INFINITY)), "-9e999");
        assert_eq!(json_of(&Cell::Decimal("-.50".into())), "-0.50");
        assert_eq!(json_of(&Cell::Decimal(".50".into())), "0.50");
        assert_eq!(json_of(&Cell::Bytes([1, 255].into())), "\"01FF\"");
        assert_eq!(as_key("1".into()), "\"1\"");
        assert_eq!(
            text_from(r#""\ud83d\ude00 \ud83d \ude00\u0041\/""#),
            "😀 \u{fffd} \u{fffd}A/"
        );
    }

    #[test]
    fn json_is_told_from_what_is_none() {
        for json in [
            "1",
            " -0.5e+3 ",
            "[]",
            "[ 1 , [ ] , { } ]",
            r#"{"a":{"b":[true,false,null]}}"#,
            r#""\u00e9""#,
            "0",
            "1E5",
        ] {
            assert!(is_json(json), "{json}");
        }
        for other in [
            "",
            "01",
            "1.",
            ".5",
            "+1",
            "-",
            "1e",
            "[1,]",
            "{\"a\"}",
            "{\"a\":}",
            "{a:1}",
            "[1 2]",
            "nul",
            "\"a",
            "\"\\x\"",
            "\"\\u12g4\"",
            "\"a\nb\"",
            "1 2",
            "{}}",
            "[",
            "NaN",
            "'a'",
            "{\"a\":1,}",
            "\u{a0}1",
        ] {
            assert!(!is_json(other), "{other}");
        }
        // It can be as deep as it likes.
        let deep = 200_000;
        assert!(is_json(&format!("{}{}", "[".repeat(deep), "]".repeat(deep))));
    }

    #[test]
    fn spaces_between_the_parts_go() {
        assert_eq!(without_spaces("{ \"a b\" : [ 1,\n 2 ] }"), "{\"a b\":[1,2]}");
        assert!(matches!(without_spaces("[1,\"a b\"]"), Cow::Borrowed(_)));
        assert_eq!(without_spaces(" 1 "), "1");
    }
}
