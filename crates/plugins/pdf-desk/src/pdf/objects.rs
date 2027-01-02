//! Reads an object from where it stands in the file.

use super::parse::{Cursor, is_space};
use super::source::Source;
use super::stream::Body;
use super::value::{Home, Value};
use crate::bytes::{part, rest};
use glint_num::{saturating_u64, usize_from_u64};
use glint_plugin::fault::Done;
use memchr::memmem;
use std::sync::{Arc, OnceLock, Weak};

/// An object as it stands in the file: `12 0 obj … endobj`.
pub struct Found {
    /// Its number.
    pub number: f64,
    /// How often another one with that number was deleted before.
    pub generation: f64,
    /// What it is.
    pub value: Value,
    /// Where the bytes of a stream begin, if it is one. `value` is its dictionary then.
    pub start: Option<u64>,
}

/// A stream as it stands in the file, where its bytes begin at `start`.
pub struct Standing {
    /// The file.
    pub source: Arc<Source>,
    /// Where they begin.
    pub start: u64,
    /// How many the stream says that there are.
    says: Box<Says>,
    size: OnceLock<u64>,
}

/// Gives the length that a stream has by its own words.
pub type Says = dyn Fn() -> Done<Value> + Send + Sync;

impl Standing {
    /// The bytes from `start` on, of which there are as many as it `says`, if that is right.
    #[must_use]
    pub fn new(source: &Arc<Source>, start: u64, says: Box<Says>) -> Self {
        Self {
            source: Arc::clone(source),
            start,
            says,
            size: OnceLock::new(),
        }
    }
}

impl Body for Standing {
    fn size(&self) -> Done<u64> {
        if let Some(size) = self.size.get() {
            return Ok(*size);
        }
        let size = length_from(&self.source, self.start, &(self.says)()?)?;
        Ok(*self.size.get_or_init(|| size))
    }

    fn parts(&self, each: &mut dyn FnMut(&[u8]) -> Done) -> Done {
        let size = self.size()?;
        self.source
            .parts(self.start, size, &mut |part| each(part).map(|()| true))
    }
}

/// How much is read for an object at first, as hardly any is longer, and how much at most.
const WINDOW: u64 = 4 << 10;
const MOST_WINDOW: u64 = 128 << 20;

/// Has `reads` read from `at` on, with as many bytes as it needs.
pub fn read_from<T>(source: &Source, home: &Weak<dyn Home>, at: u64, reads: impl Fn(&mut Cursor<'_>) -> T) -> Done<T> {
    let mut length = WINDOW;
    loop {
        let bytes = source.read(at, length)?;
        let mut cursor = Cursor::new(&bytes, home);
        let read = reads(&mut cursor);
        // What ends just where the bytes do may go on behind them.
        if cursor.at < bytes.len() || (bytes.len() as u64) < length || length >= MOST_WINDOW {
            return Ok(read);
        }
        length *= 8;
    }
}

/// The object that begins at `at`. There is nothing when none does.
pub fn object_at(source: &Source, home: &Weak<dyn Home>, at: u64) -> Done<Option<Found>> {
    read_from(source, home, at, |cursor| {
        let (number, generation, word) = (cursor.read(), cursor.read(), cursor.read());
        if !word.is_some_and(|word| word.is("obj")) {
            return None;
        }
        let (number, generation) = (number?.as_number()?, generation?.as_number()?);
        let value = cursor.read().map(super::parse::Token::into_value).unwrap_or_default();
        let is_dict = matches!(value, Value::Dict(_));
        let is_stream = is_dict && cursor.read().is_some_and(|next| next.is("stream"));
        Some(Found {
            number,
            generation,
            value,
            start: is_stream.then(|| at + start_of_line(cursor)),
        })
    })
}

/// How many bytes a stream has that begins at `start`. The length it `says` counts if the stream ends there. Otherwise it is as
/// long as it takes to come to its end.
pub fn length_from(source: &Source, start: u64, says: &Value) -> Done<u64> {
    if let Value::Number(length) = says
        && *length >= 0.0
    {
        let length = saturating_u64(*length);
        let after = source.read(start.saturating_add(length), 32)?;
        let words = rest(&after, after.iter().take_while(|byte| is_space(**byte)).count());
        if words.starts_with(b"endstream") || words.starts_with(b"endobj") {
            return Ok(length);
        }
    }
    Ok(end_from(source, start)?.saturating_sub(start))
}

/// Goes past the end of the line that says `stream`, and tells where that is.
fn start_of_line(cursor: &mut Cursor<'_>) -> u64 {
    let ahead = part(cursor.bytes, cursor.at, cursor.at + 16);
    let spaces = ahead.iter().take_while(|byte| **byte == b' ').count();
    let line = match rest(ahead, spaces) {
        [b'\r', b'\n', ..] => 2,
        [b'\r' | b'\n', ..] => 1,
        _ => 0,
    };
    cursor.at += spaces + line;
    cursor.at as u64
}

/// How many bytes of a part are looked at once more with the next one: what is looked for can begin in one and end in the other.
const TAIL: usize = 16;

/// Where a stream ends that has begun at `at`: before the word that says so, and the end of the line before that. Without such a
/// word it ends with the file.
fn end_from(source: &Source, at: u64) -> Done<u64> {
    let (mut end, mut at, mut tail) = (source.size, at, Vec::new());
    source.parts(at, source.size.saturating_sub(at), &mut |bytes| {
        let text = [&tail, bytes].concat();
        if let Some(found) = end_in(&text) {
            end = at - tail.len() as u64 + found as u64;
            return Ok(false);
        }
        at += bytes.len() as u64;
        tail = rest(bytes, bytes.len().saturating_sub(TAIL)).to_vec();
        Ok(true)
    })?;
    Ok(end)
}

fn end_in(text: &[u8]) -> Option<usize> {
    let words = ["endstream", "endobj"].map(|word| memmem::find(text, word.as_bytes()));
    let found = words.into_iter().flatten().min()?;
    let before = part(text, 0, found);
    Some(if before.ends_with(b"\r\n") {
        found - 2
    } else if before.ends_with(b"\n") || before.ends_with(b"\r") {
        found - 1
    } else {
        found
    })
}

/// A place in the file that stands in it as a number. There is none before its beginning.
#[must_use]
pub fn place_of(number: f64) -> Option<u64> {
    (number >= 0.0).then(|| saturating_u64(number))
}

/// A place in bytes.
#[must_use]
pub fn place_in(number: f64) -> Option<usize> {
    place_of(number).map(usize_from_u64)
}
