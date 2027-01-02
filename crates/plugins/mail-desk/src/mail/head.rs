//! The head of a message or of one of its parts: its fields, and what is described in them (RFC 5322, 2045 and 2231).

use super::encoded::decoded;
use crate::bytes::charsets::{text_in, utf8_in};
use crate::bytes::encodings::from_percents;
use crate::bytes::{end_of_line, next_line, part};
use glint_plugin::letters::{is_space, trimmed};

/// A line of a head.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Field {
    /// As it is written: "Subject".
    pub name: String,
    /// Without the breaks of its lines.
    pub value: String,
}

/// A head.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Head {
    /// All of it, as it came.
    pub text: String,
    /// Its fields, in their order.
    pub fields: Vec<Field>,
}

/// The most bytes that are taken for a head. No program writes nearly as many.
const MOST: usize = 1 << 20;

const fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t')
}

/// Reads the head that is at the start of the `bytes`, and says where the body begins, behind the empty line after it.
#[must_use]
pub fn head_in(bytes: &[u8]) -> (Head, usize) {
    let mut at = 0;
    while at < bytes.len() && at < MOST {
        if end_of_line(bytes, at) == at {
            return (Head::read(part(bytes, 0, at)), next_line(bytes, at));
        }
        // Where the empty line is missing, the text begins with the first line that is no field.
        let is_more = at > 0 && is_blank(bytes[at]);
        if !is_more && !is_field(bytes, at) {
            break;
        }
        at = next_line(bytes, at);
    }
    (Head::read(part(bytes, 0, at)), at)
}

/// Whether the line that is at `at` begins with a name and a colon.
#[must_use]
pub fn is_field(bytes: &[u8], at: usize) -> bool {
    let rest = bytes.get(at..).unwrap_or_default();
    let name = rest
        .iter()
        .take_while(|byte| matches!(byte, 33..=126) && **byte != b':')
        .count();
    let mut rest = rest.iter().skip(name).skip_while(|byte| is_blank(**byte));
    name > 0 && rest.next() == Some(&b':')
}

/// The lines of a text, each without the break behind it: `split(/\r?\n/)`.
pub fn lines_in(text: &str) -> impl Iterator<Item = &str> {
    let mut left = Some(text);
    std::iter::from_fn(move || {
        let text = left?;
        let Some((line, rest)) = text.split_once('\n') else {
            left = None;
            return Some(text);
        };
        left = Some(rest);
        Some(line.strip_suffix('\r').unwrap_or(line))
    })
}

/// A head in which not all lines are UTF-8. Each of them is read by itself, so that one doesn't spoil the others.
fn line_by_line(bytes: &[u8]) -> String {
    let (mut text, mut at) = (String::new(), 0);
    while at < bytes.len() {
        let next = next_line(bytes, at);
        text.push_str(&text_in(part(bytes, at, next), ""));
        at = next;
    }
    text
}

impl Head {
    /// The head that all of these bytes are.
    #[must_use]
    pub fn read(bytes: &[u8]) -> Self {
        let text = utf8_in(bytes).map_or_else(|| line_by_line(bytes), str::to_owned);
        let mut fields: Vec<Field> = Vec::new();
        for line in lines_in(&text) {
            if line.starts_with([' ', '\t']) {
                if let Some(last) = fields.last_mut() {
                    last.value.push_str(line);
                }
            } else if let Some((name, value)) = line.split_once(':').filter(|(name, _)| !name.is_empty()) {
                fields.push(Field {
                    name: trimmed(name).to_owned(),
                    value: value.to_owned(),
                });
            }
        }
        for field in &mut fields {
            field.value = trimmed(&field.value).to_owned();
        }
        Self { text, fields }
    }

    /// What the first field with this name has. Capitals don't matter in names.
    #[must_use]
    pub fn value_of(&self, name: &str) -> Option<&str> {
        self.values_of(name).next()
    }

    /// What each field with this name has.
    pub fn values_of(&self, name: &str) -> impl Iterator<Item = &str> {
        let own = self.fields.iter().filter(move |field| field.is_called(name));
        own.map(|field| field.value.as_str())
    }
}

impl Field {
    /// Whether it has this name.
    #[must_use]
    pub fn is_called(&self, name: &str) -> bool {
        self.name.eq_ignore_ascii_case(name)
    }
}

/// A value with more about it behind it, as in `text/plain; charset=utf-8`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Described {
    /// In small letters.
    pub value: String,
    /// With their names in small letters.
    about: Vec<(String, String)>,
}

impl Described {
    /// What is said of this.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&str> {
        self.about
            .iter()
            .find(|(own, _)| own == name)
            .map(|(_, value)| value.as_str())
    }
}

/// One of the pieces that a long value can stand in: `name*0*=utf-8''Caf%C3; name*1*=%A9.pdf` has two of them.
struct Piece {
    /// It is missing where the value is written the old way: `name="Caf=?utf-8?Q?=C3=A9?=.pdf"`.
    number: Option<u32>,
    is_encoded: bool,
    text: String,
}

/// The name of a piece, which one it is, and whether it is encoded: "name*0*".
fn piece_of(key: &str) -> Option<(&str, Option<u32>, bool)> {
    let (name, rest) = key.find('*').map_or((key, ""), |at| key.split_at(at));
    let (number, is_encoded) = match rest {
        "" => (None, false),
        "*" => (None, true),
        rest => {
            let rest = rest.strip_prefix('*')?;
            let (digits, is_encoded) = rest.strip_suffix('*').map_or((rest, false), |digits| (digits, true));
            let is_number = (1..=4).contains(&digits.len()) && digits.bytes().all(|digit| digit.is_ascii_digit());
            (Some(is_number.then(|| digits.parse().ok()).flatten()?), is_encoded)
        }
    };
    (!name.is_empty()).then_some((name, number, is_encoded))
}

/// Reads such a value.
#[must_use]
pub fn described(field: &str) -> Described {
    let mut parts = parts_of(field).into_iter();
    let value = parts.next().unwrap_or_default().to_lowercase();
    let mut all: Vec<(String, Vec<Piece>)> = Vec::new();
    for part in parts {
        let Some((key, text)) = part.split_once('=') else {
            continue;
        };
        let key = trimmed(key).to_lowercase();
        let Some((name, number, is_encoded)) = piece_of(&key) else {
            continue;
        };
        let piece = Piece {
            number: number.or_else(|| is_encoded.then_some(0)),
            is_encoded,
            text: unquoted(text),
        };
        match all.iter_mut().find(|(own, _)| own == name) {
            Some((_, pieces)) => pieces.push(piece),
            None => all.push((name.to_owned(), vec![piece])),
        }
    }
    let about = all.into_iter().map(|(name, pieces)| (name, together(pieces))).collect();
    Described { value, about }
}

/// The parts between the semicolons, but for those that stand in quotes.
#[must_use]
pub fn parts_of(field: &str) -> Vec<&str> {
    let (mut parts, mut begin, mut is_quoted) = (Vec::new(), 0, false);
    let mut signs = field.char_indices();
    while let Some((at, sign)) = signs.next() {
        match sign {
            '\\' if is_quoted => {
                signs.next();
            }
            '"' => is_quoted = !is_quoted,
            ';' if !is_quoted => {
                parts.push(trimmed(field.get(begin..at).unwrap_or_default()));
                begin = at + 1;
            }
            _ => {}
        }
    }
    parts.push(trimmed(field.get(begin..).unwrap_or_default()));
    parts
}

/// A text without the "\" before signs that mean themselves.
#[must_use]
pub fn without_slashes(text: &str) -> String {
    let (mut plain, mut signs) = (String::with_capacity(text.len()), text.chars());
    while let Some(sign) = signs.next() {
        let next = signs.clone().next();
        let is_mark = sign == '\\' && next.is_some_and(|next| !matches!(next, '\n' | '\r' | '\u{2028}' | '\u{2029}'));
        plain.push(if is_mark { signs.next().unwrap_or(sign) } else { sign });
    }
    plain
}

/// What stands in quotes, or else all of it but for a comment at its end.
fn unquoted(text: &str) -> String {
    let plain = trimmed(text);
    if let Some(rest) = plain.strip_prefix('"') {
        return without_slashes(rest.rsplit_once('"').map_or(rest, |(inside, _)| inside));
    }
    let comment = plain
        .ends_with(')')
        .then(|| plain.rfind('('))
        .flatten()
        .filter(|at| *at > 0);
    let plain = comment.map_or(plain, |at| {
        plain.get(..at).unwrap_or_default().trim_end_matches(is_space)
    });
    plain.to_owned()
}

fn together(mut pieces: Vec<Piece>) -> String {
    // Many programs write the old way beside the new one, for programs that don't know that yet.
    if pieces.iter().all(|piece| piece.number.is_none()) {
        return pieces.first().map(|piece| decoded(&piece.text)).unwrap_or_default();
    }
    pieces.retain(|piece| piece.number.is_some());
    pieces.sort_by_key(|piece| piece.number);
    let Some(start) = pieces.first_mut() else {
        return String::new();
    };
    // Only an encoded one begins with its charset and its language: "utf-8'en'Caf%C3%A9". In others "'" is just a sign.
    let mut charset = String::new();
    let about = start
        .text
        .split_once('\'')
        .and_then(|(charset, rest)| Some((charset, rest.split_once('\'')?.1)));
    if let Some((own, first)) = about.filter(|_| start.is_encoded) {
        (charset, start.text) = (own.to_owned(), first.to_owned());
    }
    // A character can be cut in two between the pieces, so their bytes are joined first.
    let bytes = pieces.iter().flat_map(|piece| {
        if piece.is_encoded {
            from_percents(&piece.text)
        } else {
            piece.text.as_bytes().to_vec()
        }
    });
    text_in(&bytes.collect::<Vec<u8>>(), &charset)
}
