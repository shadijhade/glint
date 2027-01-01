//! Goes through the tags of an XML as bytes. That of a 3MF can have hundreds of megabytes, which nobody wants as a text or as
//! a tree.

use super::broken;
use super::text::{Words, text_of};
use crate::memory::extend;
use glint_plugin::fault::Done;
use glint_plugin::letters;
use memchr::memchr;
use std::ops::Range;

/// The most attributes of a tag that are looked at.
const MOST: usize = 32;

/// The most bytes from the end of a tag to that of the next. Where there are more, a sign is missing that ends one.
const LONGEST: usize = 4 << 20;

/// An XML that comes in parts.
#[derive(Debug, Default)]
pub struct Xml {
    /// What is left of the parts before.
    held: Vec<u8>,
}

impl Xml {
    /// Has `take` look at each tag that ends in the next `part`.
    pub fn go_on(&mut self, part: &[u8], mut take: impl FnMut(&Tags<'_>) -> Done) -> Done {
        extend(&mut self.held, part)?;
        let mut tags = Tags::of(&self.held);
        while tags.next() {
            take(&tags)?;
        }
        let done = tags.before;
        self.held.drain(..done);
        if self.held.len() > LONGEST {
            return Err(broken());
        }
        Ok(())
    }
}

/// An attribute: where its name stands, and its value.
type Attribute = (Range<usize>, Range<usize>);

/// One tag after another. The names of tags and attributes are looked at without what stands before a colon.
#[derive(Debug)]
pub struct Tags<'a> {
    /// Whether it is one such as `</mesh>`.
    pub is_end: bool,
    bytes: &'a [u8],
    /// Where the tag before ends, and this one begins and ends.
    before: usize,
    from: usize,
    to: usize,
    name: Range<usize>,
    attributes: [Attribute; MOST],
    count: usize,
}

impl<'a> Tags<'a> {
    fn of(bytes: &'a [u8]) -> Self {
        Self {
            is_end: false,
            bytes,
            before: 0,
            from: 0,
            to: 0,
            name: 0..0,
            attributes: [const { (0..0, 0..0) }; MOST],
            count: 0,
        }
    }

    /// Goes to the next tag. It is false when there is none that is whole.
    fn next(&mut self) -> bool {
        self.before = self.to;
        let mut at = self.to;
        loop {
            let Some(ahead) = self.bytes.get(at..).and_then(|rest| memchr(b'<', rest)) else {
                return false;
            };
            at += ahead;
            match self.bytes.get(at + 1) {
                None => return false,
                Some(b'!' | b'?') => {}
                Some(_) => return self.read(at),
            }
            match self.end_of_other(at) {
                Some(end) => at = end,
                None => return false,
            }
        }
    }

    /// Where a comment or something else ends that is no tag.
    fn end_of_other(&self, at: usize) -> Option<usize> {
        let end_from = |from: usize| Some(from + memchr(b'>', self.bytes.get(from..)?)?);
        if !self.bytes[at + 2..].starts_with(b"--") {
            return Some(end_from(at + 2)? + 1);
        }
        let mut end = end_from(at + 6)?;
        while !self.bytes[..end].ends_with(b"--") {
            end = end_from(end + 1)?;
        }
        Some(end + 1)
    }

    /// Reads the tag that begins at `from`, and where its attributes are.
    fn read(&mut self, from: usize) -> bool {
        let bytes = self.bytes;
        self.is_end = bytes[from + 1] == b'/';
        self.name = name_at(bytes, if self.is_end { from + 2 } else { from + 1 });
        self.count = 0;
        let mut at = self.name.end;
        loop {
            match bytes.get(at) {
                None => return false,
                Some(b'>') => break,
                Some(0..=b' ') => {
                    at += 1;
                    continue;
                }
                Some(_) => {}
            }
            let name = name_at(bytes, at);
            if name.end == at {
                at += 1;
                continue;
            }
            let Some(ahead) = bytes[name.end..]
                .iter()
                .position(|sign| matches!(sign, b'"' | b'\'' | b'>'))
            else {
                return false;
            };
            at = name.end + ahead;
            if bytes[at] == b'>' {
                break;
            }
            let value = at + 1;
            let Some(length) = memchr(bytes[at], &bytes[value..]) else {
                return false;
            };
            at = value + length;
            if let Some(attribute) = self.attributes.get_mut(self.count) {
                *attribute = (name, value..at);
                self.count += 1;
            }
            at += 1;
        }
        self.from = from;
        self.to = at + 1;
        true
    }

    /// Whether the tag is called `name`.
    #[must_use]
    pub fn is(&self, name: &str) -> bool {
        self.bytes[self.name.clone()] == *name.as_bytes()
    }

    /// Where the value of the attribute called `name` stands.
    fn find(&self, name: &str) -> Option<Range<usize>> {
        let attributes = self.attributes.iter().take(self.count);
        let mut named = attributes.filter(|(own, _)| self.bytes[own.clone()] == *name.as_bytes());
        named.next().map(|(_, value)| value.clone())
    }

    /// The number that an attribute has. It is NaN when it isn't there.
    #[must_use]
    pub fn number(&self, name: &str) -> f64 {
        let Some(value) = self.find(name) else { return f64::NAN };
        let mut words = Words {
            bytes: self.bytes,
            at: value.start,
        };
        words.number()
    }

    /// What an attribute says, or nothing when it isn't there.
    #[must_use]
    pub fn text(&self, name: &str) -> Option<String> {
        Some(plain_text(&text_of(&self.bytes[self.find(name)?])))
    }

    /// The text between the tag before this one and this one.
    #[must_use]
    pub fn text_before(&self) -> String {
        letters::trimmed(&plain_text(&text_of(&self.bytes[self.before..self.from]))).to_owned()
    }
}

/// The name that begins at `from`, without what stands before a colon.
fn name_at(bytes: &[u8], from: usize) -> Range<usize> {
    let mut local = from;
    let mut at = from;
    while let Some(sign) = bytes.get(at) {
        match sign {
            0..=b' ' | b'=' | b'>' | b'/' => break,
            b':' => local = at + 1,
            _ => {}
        }
        at += 1;
    }
    local.min(at)..at
}

/// A text with the signs in it that XML writes in another way, such as `&lt;` and `&#228;`.
fn plain_text(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, behind)) = rest.split_once('&') {
        plain.push_str(before);
        let sign = behind
            .split_once(';')
            .and_then(|(name, left)| Some((sign_of(name)?, left)));
        if let Some((sign, left)) = sign {
            plain.push(sign);
            rest = left;
        } else {
            plain.push('&');
            rest = behind;
        }
    }
    plain.push_str(rest);
    plain
}

/// The sign that XML calls `name`: "lt", "#228", "#xE4".
fn sign_of(name: &str) -> Option<char> {
    let code = match name {
        "lt" => return Some('<'),
        "gt" => return Some('>'),
        "amp" => return Some('&'),
        "quot" => return Some('"'),
        "apos" => return Some('\''),
        _ => name.strip_prefix('#')?,
    };
    let (digits, radix) = match code.strip_prefix(['x', 'X']) {
        Some(digits) => (digits, 16),
        None => (code, 10),
    };
    if digits.is_empty() {
        return None;
    }
    let code = digits.chars().try_fold(0_u32, |code, digit| {
        Some(code.saturating_mul(radix).saturating_add(digit.to_digit(radix)?))
    })?;
    // Half a letter is none.
    (code <= u32::from(char::MAX)).then(|| char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER))
}
