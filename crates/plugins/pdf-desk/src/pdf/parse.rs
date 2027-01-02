//! Reads values from the bytes of a PDF. It takes what other readers take: what is broken gives as much as is left of it.

use super::value::{Dict, Home, Name, Ref, Value, list, text};
use crate::bytes::{find_byte, part};
use glint_num::saturating_u64;
use std::sync::Weak;

/// Where in `bytes` the next value is read from.
pub struct Cursor<'a> {
    /// What is read.
    pub bytes: &'a [u8],
    /// The next byte.
    pub at: usize,
    /// Whose objects the references are for.
    pub home: &'a Weak<dyn Home>,
}

/// A value, or what is none: `obj`, `>>`, or an operator of a page such as `Tj`.
#[derive(Debug)]
pub enum Token<'a> {
    /// A value.
    Value(Value),
    /// Another word.
    Word(&'a [u8]),
}

impl Token<'_> {
    /// Whether it is this word.
    #[must_use]
    pub fn is(&self, word: &str) -> bool {
        matches!(self, Self::Word(own) if *own == word.as_bytes())
    }

    /// The number that it is.
    #[must_use]
    pub const fn as_number(&self) -> Option<f64> {
        match self {
            Self::Value(value) => value.as_number(),
            Self::Word(_) => None,
        }
    }

    /// The value that it is. A word is none.
    #[must_use]
    pub fn into_value(self) -> Value {
        match self {
            Self::Value(value) => value,
            Self::Word(_) => Value::Null,
        }
    }
}

/// How deep lists and dictionaries can be in one another. No program makes more than a few dozen of them.
const MOST_DEPTH: usize = 100;

/// What can only come after an object, and so ends a list or a dictionary whose own end is missing.
const AFTER_OBJECT: [&[u8]; 6] = [b"endobj", b"stream", b"endstream", b"xref", b"trailer", b"startxref"];

/// Whether a byte only stands between others.
#[must_use]
pub const fn is_space(byte: u8) -> bool {
    matches!(byte, 0 | b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

const fn is_delimiter(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

const fn is_regular(byte: u8) -> bool {
    !is_space(byte) && !is_delimiter(byte)
}

/// The names with their signs, where `#20` stands for one.
#[must_use]
pub fn plain_name(written: &[u8]) -> Name {
    if !written.contains(&b'#') {
        return written.into();
    }
    let (mut plain, mut at) = (Vec::with_capacity(written.len()), 0);
    while let Some(&byte) = written.get(at) {
        let code = match part(written, at + 1, at + 3) {
            [high, low] if byte == b'#' => digit_of(*high).zip(digit_of(*low)),
            _ => None,
        };
        plain.push(code.map_or(byte, |(high, low)| high * 16 + low));
        at += if code.is_some() { 3 } else { 1 };
    }
    plain.into()
}

/// The digit of 16 that a byte is.
#[must_use]
pub fn digit_of(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).and_then(|digit| u8::try_from(digit).ok())
}

impl<'a> Cursor<'a> {
    /// At the beginning of `bytes`.
    #[must_use]
    pub const fn new(bytes: &'a [u8], home: &'a Weak<dyn Home>) -> Self {
        Self { bytes, at: 0, home }
    }

    fn now(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    /// Reads the next value or word. There is nothing at the end.
    pub fn read(&mut self) -> Option<Token<'a>> {
        self.read_at(0)
    }

    fn read_at(&mut self, depth: usize) -> Option<Token<'a>> {
        self.skip_space();
        let (begin, sign) = (self.at, self.now()?);
        if is_regular(sign) {
            return Some(self.read_regular());
        }
        let is_pair = matches!(sign, b'<' | b'>') && self.bytes.get(begin + 1) == Some(&sign);
        self.at += if is_pair { 2 } else { 1 };
        let word = part(self.bytes, begin, self.at);
        Some(match (sign, is_pair) {
            (b'/', _) => Token::Value(Value::Name(plain_name(self.read_run()))),
            (b'(', _) => Token::Value(text(self.read_text())),
            (b'<', false) => Token::Value(text(self.read_hex())),
            (b'[', _) if depth < MOST_DEPTH => {
                let mut values = Vec::new();
                self.read_until(b"]", depth, |value| values.push(value));
                Token::Value(list(values))
            }
            (b'<', true) if depth < MOST_DEPTH => Token::Value(Value::Dict(self.read_dict(depth))),
            _ => Token::Word(word),
        })
    }

    /// Goes past spaces and comments.
    fn skip_space(&mut self) {
        while let Some(byte) = self.now() {
            if byte == b'%' {
                let comment = self.bytes.get(self.at..).unwrap_or_default();
                let end = memchr::memchr2(b'\n', b'\r', comment);
                self.at += end.map_or(comment.len(), |end| end + 1);
            } else if is_space(byte) {
                self.at += 1;
            } else {
                return;
            }
        }
    }

    /// The bytes up to the next space or delimiter.
    fn read_run(&mut self) -> &'a [u8] {
        let left = self.bytes.get(self.at..).unwrap_or_default();
        let length = left.iter().take_while(|byte| is_regular(**byte)).count();
        self.at += length;
        part(left, 0, length)
    }

    /// Reads a number, a reference, `true`, `false`, `null` or another word.
    fn read_regular(&mut self) -> Token<'a> {
        let word = self.read_run();
        if let Some((number, is_plain)) = number_of(word) {
            let found = if is_plain { self.read_reference(number) } else { None };
            return Token::Value(found.map_or(Value::Number(number), Value::Ref));
        }
        match word {
            b"true" => Token::Value(Value::Bool(true)),
            b"false" => Token::Value(Value::Bool(false)),
            b"null" => Token::Value(Value::Null),
            _ => Token::Word(word),
        }
    }

    /// The reference that `number` begins, when `0 R` comes after it.
    fn read_reference(&mut self, number: f64) -> Option<Ref> {
        let before = self.at;
        self.skip_space();
        if self.now().is_some_and(|byte| byte.is_ascii_digit()) && self.read_run().iter().all(u8::is_ascii_digit) {
            self.skip_space();
            if self.now() == Some(b'R') && self.read_run() == b"R" {
                return Some(Ref {
                    home: Weak::clone(self.home),
                    number: saturating_u64(number),
                });
            }
        }
        self.at = before;
        None
    }

    /// Reads the values up to the word that `ends` them. Words between them mean nothing.
    fn read_until(&mut self, ends: &[u8], depth: usize, mut take: impl FnMut(Value)) {
        loop {
            let before = self.at;
            match self.read_at(depth + 1) {
                None => return,
                Some(Token::Value(value)) => take(value),
                Some(Token::Word(word)) if word == ends => return,
                Some(Token::Word(word)) if word == b">>" || AFTER_OBJECT.contains(&word) => {
                    self.at = before;
                    return;
                }
                Some(Token::Word(_)) => {}
            }
        }
    }

    fn read_dict(&mut self, depth: usize) -> Dict {
        let (mut dict, mut key) = (Dict::default(), None);
        self.read_until(b">>", depth, |value| match (key.take(), value) {
            (Some(own), value) => dict.set_by(own, value),
            (None, Value::Name(name)) => key = Some(name),
            (None, _) => {}
        });
        dict
    }

    /// Reads a text up to the `)` that ends it. There can be others in it, in pairs.
    fn read_text(&mut self) -> Vec<u8> {
        let (mut text, mut open) = (Vec::new(), 1);
        while let Some(byte) = self.now() {
            self.at += 1;
            match byte {
                b'(' => open += 1,
                b')' => open -= 1,
                _ => {}
            }
            if open == 0 {
                break;
            }
            match byte {
                b'\\' => text.extend(self.read_escape()),
                b'\r' => {
                    // However a line ends in the file, it does so with a single byte in the text.
                    if self.now() == Some(b'\n') {
                        self.at += 1;
                    }
                    text.push(b'\n');
                }
                _ => text.push(byte),
            }
        }
        text
    }

    /// What stands behind a `\` in a text: a letter, up to three octal digits, or the end of a line, which isn't in the text.
    fn read_escape(&mut self) -> Option<u8> {
        let ahead = part(self.bytes, self.at, self.at + 3);
        let digits = ahead.iter().take_while(|byte| matches!(byte, b'0'..=b'7')).count();
        if digits > 0 {
            self.at += digits;
            let code = part(ahead, 0, digits)
                .iter()
                .fold(0_u32, |code, digit| code * 8 + u32::from(digit - b'0'));
            return u8::try_from(code & 255).ok();
        }
        self.at += if ahead.starts_with(b"\r\n") {
            2
        } else {
            ahead.len().min(1)
        };
        Some(match *ahead.first()? {
            b'\r' | b'\n' => return None,
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'b' => 8,
            b'f' => 12,
            other => other,
        })
    }

    fn read_hex(&mut self) -> Vec<u8> {
        let end = find_byte(self.bytes, b'>', self.at);
        let written = part(self.bytes, self.at, end.unwrap_or(self.bytes.len()));
        self.at = end.map_or(self.bytes.len(), |end| end + 1);
        let digits: Vec<u8> = written.iter().filter_map(|byte| digit_of(*byte)).collect();
        // The last digit can be missing. It is 0 then.
        digits
            .chunks(2)
            .map(|pair| pair.first().unwrap_or(&0) * 16 + pair.get(1).unwrap_or(&0))
            .collect()
    }
}

/// The number that a word begins with, and whether it is nothing but digits. `--5` and `1.2.3` are found too: what comes first
/// is what other readers take.
fn number_of(word: &[u8]) -> Option<(f64, bool)> {
    let signs = word.iter().take_while(|byte| matches!(byte, b'+' | b'-')).count();
    let left = part(word, signs, word.len());
    let whole = left.iter().take_while(|byte| byte.is_ascii_digit()).count();
    let has_point = left.get(whole) == Some(&b'.');
    let behind = part(left, whole + 1, left.len());
    let parts = if has_point {
        behind.iter().take_while(|byte| byte.is_ascii_digit()).count() + 1
    } else {
        0
    };
    let digits = part(left, 0, whole + parts);
    if signs == 0 && digits.is_empty() {
        return None;
    }
    let number = str::from_utf8(digits)
        .ok()
        .and_then(|digits| digits.parse().ok())
        .unwrap_or(0.0);
    let is_below = part(word, 0, signs).contains(&b'-');
    Some((if is_below { -number } else { number }, whole == word.len()))
}
