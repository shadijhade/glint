//! The lines that contacts and calendars are made of (RFC 6350 and 5545): "TEL;TYPE=work:+49 30 1234".

use crate::bytes::charsets::text_in;
use crate::bytes::encodings::from_quoted_printable;
use crate::bytes::{characters, end_of_line, next_line, part};
use glint_plugin::letters::{is_space, trimmed};

/// A line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    /// In capital letters: "TEL".
    pub name: String,
    /// What joins some lines of a contact, as "item1" in "item1.TEL" and in "item1.X-ABLABEL".
    pub group: String,
    /// What is said about the value, by names in capital letters.
    about: Vec<(String, Vec<String>)>,
    /// As it stands there: a "," or ";" that is no sign between two values has a "\" before it.
    pub value: String,
    /// Where the line begins in the bytes, and where the next one does.
    pub at: usize,
    /// See `at`.
    pub end: usize,
}

impl Line {
    /// All that is said about the value under this name.
    #[must_use]
    pub fn all(&self, name: &str) -> &[String] {
        let own = self.about.iter().find(|(own, _)| own == name);
        own.map_or(&[], |(_, values)| values)
    }

    /// The first of that.
    #[must_use]
    pub fn first(&self, name: &str) -> Option<&str> {
        self.all(name).first().map(String::as_str)
    }
}

/// The lines in the bytes, one after another.
pub fn lines_in(bytes: &[u8]) -> impl Iterator<Item = Line> {
    let mut at = 0;
    std::iter::from_fn(move || {
        while at < bytes.len() {
            let begin = at;
            let (text, end) = unfolded(bytes, at);
            at = end;
            if let Some(colon) = colon_in(&text).filter(|colon| *colon > 0) {
                return Some(line_of(
                    part(&text, 0, colon),
                    part(&text, colon + 1, usize::MAX),
                    begin,
                    end,
                ));
            }
        }
        None
    })
}

/// How a value is written down.
#[derive(Clone, Copy)]
struct Encoding {
    is_quoted_printable: bool,
    is_base64: bool,
}

impl Encoding {
    /// What the head of a line says of it: ";ENCODING=BASE64", or the same without its name.
    fn of(head: &[u8]) -> Self {
        let head = head.to_ascii_uppercase();
        let parts = || {
            let parts = head.split(|byte| *byte == b';').skip(1);
            parts.map(|part| part.strip_prefix(b"ENCODING=").unwrap_or(part))
        };
        let is_base64 = |part: &[u8]| {
            let plain = part.strip_prefix(b"\"").unwrap_or(part);
            matches!(plain.strip_suffix(b"\"").unwrap_or(plain), b"B" | b"BASE64")
        };
        Self {
            is_quoted_printable: parts().any(|part| part.starts_with(b"QUOTED-PRINTABLE")),
            is_base64: parts().any(is_base64),
        }
    }
}

/// The line at `at` with those that it goes on in, and where the next one begins.
fn unfolded(bytes: &[u8], at: usize) -> (Vec<u8>, usize) {
    let mut text = part(bytes, at, end_of_line(bytes, at)).to_vec();
    let mut end = next_line(bytes, at);
    let encoding = Encoding::of(text.split(|byte| *byte == b':').next().unwrap_or_default());
    // Where the last of its pieces begins.
    let mut last = 0;
    while let Some(first) = bytes.get(end) {
        let skipped = if encoding.is_quoted_printable && text.get(last..).is_some_and(|last| last.ends_with(b"=")) {
            text.pop();
            0
        } else if matches!(first, b' ' | b'\t') {
            1
        } else if encoding.is_base64 && has_only_base64(part(bytes, end, end_of_line(bytes, end))) {
            // Version 2.1 lets Base64 go on at the start of the next line, up to an empty one.
            0
        } else {
            break;
        };
        last = text.len();
        text.extend_from_slice(part(bytes, end + skipped, end_of_line(bytes, end)));
        end = next_line(bytes, end);
    }
    (text, end)
}

fn has_only_base64(line: &[u8]) -> bool {
    let end = line.len() - line.iter().rev().take_while(|byte| **byte == b'=').count();
    let signs = part(line, 0, end);
    !signs.is_empty()
        && signs
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
}

/// Where the first colon is that doesn't stand in quotes.
fn colon_in(line: &[u8]) -> Option<usize> {
    /// The most signs before the colon of a line. What has more of them is something else.
    const LONGEST_HEAD: usize = 10_000;
    let mut is_quoted = false;
    line.iter().take(LONGEST_HEAD).position(|byte| {
        is_quoted ^= *byte == b'"';
        *byte == b':' && !is_quoted
    })
}

fn line_of(head: &[u8], value: &[u8], at: usize, end: usize) -> Line {
    let encoding = Encoding::of(head);
    let head = characters(head);
    let mut parts = pieces_of(&head, ';').into_iter();
    let path = parts.next().unwrap_or_default();
    let (group, name) = path.rsplit_once('.').unwrap_or(("", path));
    let mut about: Vec<(String, Vec<String>)> = Vec::new();
    for part in parts {
        let (key, values) = named(part);
        let values = quotes_of(values).into_iter().map(plain);
        match about.iter_mut().find(|(own, _)| *own == key) {
            Some((_, all)) => all.extend(values),
            None => about.push((key, values.collect())),
        }
    }
    let mut line = Line {
        name: trimmed(name).to_uppercase(),
        group: trimmed(group).to_lowercase(),
        about,
        value: String::new(),
        at,
        end,
    };
    let charset = line.first("CHARSET").unwrap_or_default();
    line.value = if encoding.is_base64 {
        characters(value)
    } else if encoding.is_quoted_printable {
        text_in(&from_quoted_printable(value, false), charset)
    } else {
        text_in(value, charset)
    };
    line
}

/// The pieces of a text between those `sign`s that don't stand in quotes. Empty ones are left out, and so is a quote that
/// never ends.
fn pieces_of(text: &str, sign: char) -> Vec<&str> {
    let (mut pieces, mut begin, mut at) = (Vec::new(), 0, 0);
    while let Some(rest) = text.get(at..)
        && let Some(own) = rest.chars().next()
    {
        let quote = (own == '"').then(|| rest.get(1..)?.find('"')).flatten();
        let next = at + quote.map_or_else(|| own.len_utf8(), |end| end + 2);
        if own == sign || (own == '"' && quote.is_none()) {
            pieces.push(text.get(begin..at).unwrap_or_default());
            begin = next;
        }
        at = next;
    }
    pieces.push(text.get(begin..).unwrap_or_default());
    pieces.retain(|piece| !piece.is_empty());
    pieces
}

/// The values of a list, each in quotes or not.
fn quotes_of(text: &str) -> Vec<&str> {
    let (mut values, mut left) = (Vec::new(), text);
    while let Some(first) = left.chars().next() {
        let end = match first {
            '"' => left.get(1..).and_then(|rest| rest.find('"')).map(|end| end + 2),
            ',' => None,
            _ => Some(left.find([',', '"']).unwrap_or(left.len())),
        };
        if let Some(value) = end.and_then(|end| left.get(..end)) {
            values.push(value);
        }
        left = left.get(end.unwrap_or(1)..).unwrap_or_default();
    }
    values
}

/// What is said of a value, and under which name. Version 2.1 has some that are said without one: "TEL;HOME;VOICE" and
/// "PHOTO;JPEG;BASE64".
fn named(part: &str) -> (String, &str) {
    if let Some((name, values)) = part.split_once('=') {
        let name = trimmed(name);
        if !name.is_empty() && !name.contains(|sign| is_space(sign) || sign == '"') {
            return (name.to_uppercase(), values);
        }
    }
    let bare = trimmed(part).to_ascii_lowercase();
    let is_encoding = matches!(bare.as_str(), "quoted-printable" | "base64" | "7bit" | "8bit");
    (if is_encoding { "ENCODING" } else { "TYPE" }.to_owned(), part)
}

/// A value before the colon. A "^" stands there for signs that can't (RFC 6868).
fn plain(value: &str) -> String {
    let bytes: Vec<u8> = value
        .chars()
        .filter(|sign| *sign != '"')
        .filter_map(|sign| u8::try_from(sign).ok())
        .collect();
    let text = text_in(&bytes, "");
    let (mut plain, mut signs) = (String::with_capacity(text.len()), text.chars().peekable());
    while let Some(sign) = signs.next() {
        let meant = signs.peek().filter(|_| sign == '^').and_then(|next| match next {
            'n' => Some('\n'),
            '\'' => Some('"'),
            '^' => Some('^'),
            _ => None,
        });
        if meant.is_some() {
            signs.next();
        }
        plain.push(meant.unwrap_or(sign));
    }
    trimmed(&plain).to_owned()
}

/// The parts of a value between those `sign`s that have no "\" before them.
#[must_use]
pub fn parts_of(value: &str, sign: char) -> Vec<String> {
    let (mut parts, mut begin, mut signs) = (Vec::new(), 0, value.char_indices());
    while let Some((at, own)) = signs.next() {
        if own == '\\' {
            signs.next();
        } else if own == sign {
            parts.push(unescaped(value.get(begin..at).unwrap_or_default()));
            begin = at + 1;
        }
    }
    parts.push(unescaped(value.get(begin..).unwrap_or_default()));
    parts
}

/// A value as a text. "\n" begins a new line in it.
#[must_use]
pub fn unescaped(value: &str) -> String {
    let (mut plain, mut signs) = (String::with_capacity(value.len()), value.chars());
    while let Some(sign) = signs.next() {
        let meant = if sign == '\\' { signs.next() } else { None };
        plain.push(match meant {
            Some('n' | 'N') => '\n',
            Some(meant) => meant,
            None => sign,
        });
    }
    if plain.contains('\r') {
        plain.replace("\r\n", "\n").replace('\r', "\n")
    } else {
        plain
    }
}
