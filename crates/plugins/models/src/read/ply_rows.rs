//! The rows of a PLY: the numbers of one point or one face after another, whether they stand there as text or as bytes.

use super::ply_head::{Element, Head, Property, Written};
use super::text::{Lines, Words};
use super::{Source, broken};
use crate::memory::{extend, push};
use crate::pause::Pause;
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::files::PiecesAhead;

/// The numbers of a row, each where its property stands in the head. Those of a list are in `lists`.
#[derive(Debug, Default)]
pub struct Row {
    /// One for each property, and 0 for a list.
    pub values: Vec<f64>,
    /// One for each property, and empty for a number.
    pub lists: Vec<Vec<f64>>,
}

impl Row {
    /// The number in a `column`. Where there is no such column, it is none.
    #[must_use]
    pub fn value(&self, column: Option<usize>) -> f64 {
        column
            .and_then(|column| self.values.get(column))
            .copied()
            .unwrap_or(f64::NAN)
    }

    /// The list in a `column`.
    #[must_use]
    pub fn list(&self, column: Option<usize>) -> Option<&[f64]> {
        column.and_then(|column| self.lists.get(column)).map(Vec::as_slice)
    }
}

/// Reads one row after another.
pub struct Rows<'a> {
    from: From<'a>,
    /// How far what has been read of the file is gone through.
    at: usize,
}

/// Where the rows come from.
enum From<'a> {
    Text(Lines<'a>),
    Bytes(Bytes<'a>),
}

/// The bytes of a file, as far as they are read and not gone through.
struct Bytes<'a> {
    pieces: PiecesAhead<'a>,
    pause: Pause<'a>,
    size: f64,
    done: u64,
    held: Vec<u8>,
    is_little: bool,
}

impl<'a> Rows<'a> {
    /// The rows behind the `head` of a file.
    pub fn of(source: &Source<'a>, head: &Head) -> Done<Self> {
        let from = if head.written == Written::Text {
            From::Text(Lines::of(source, head.size)?)
        } else {
            From::Bytes(Bytes {
                pieces: source.home.pieces(source.item, head.size),
                pause: source.pause,
                size: source.item.size,
                done: head.size,
                held: Vec::new(),
                is_little: head.written == Written::Little,
            })
        };
        Ok(Self { from, at: 0 })
    }

    /// Reads the rows of the next `element`, and has `take` look at each. It says whether all of them were there.
    pub fn each(&mut self, element: &Element, mut take: impl FnMut(&Row) -> Done) -> Done<bool> {
        let mut row = Row {
            values: vec![0.0; element.properties.len()],
            lists: vec![Vec::new(); element.properties.len()],
        };
        for _ in 0..element.count {
            loop {
                let is_read = match &self.from {
                    From::Text(lines) => read_text(lines.part(), &mut self.at, &element.properties, &mut row)?,
                    From::Bytes(bytes) => read_bytes(bytes, &mut self.at, &element.properties, &mut row)?,
                };
                if is_read {
                    break;
                }
                if !self.read_more()? {
                    return Ok(false);
                }
            }
            take(&row)?;
        }
        Ok(true)
    }

    fn read_more(&mut self) -> Done<bool> {
        let is_more = match &mut self.from {
            From::Text(lines) => lines.read()?,
            From::Bytes(bytes) => {
                let Some(piece) = bytes.pieces.next()? else {
                    return Ok(false);
                };
                bytes.done += piece.len() as u64;
                (bytes.pause)(nearest_f64(bytes.done), bytes.size)?;
                bytes.held.drain(..self.at);
                extend(&mut bytes.held, &piece)?;
                true
            }
        };
        if is_more {
            self.at = 0;
        }
        Ok(is_more)
    }
}

/// Reads one row of a `text`. It is false when there is none left in what has been read of the file.
fn read_text(text: &[u8], at: &mut usize, properties: &[Property], row: &mut Row) -> Done<bool> {
    let mut words = Words { bytes: text, at: *at };
    while !words.is_at_end() && words.is_at_line_end() {
        words.next_line();
    }
    if words.is_at_end() {
        *at = words.at;
        return Ok(false);
    }
    for (number, property) in properties.iter().enumerate() {
        if property.length.is_none() {
            row.values[number] = words.number();
            continue;
        }
        let list = &mut row.lists[number];
        list.clear();
        let mut left = words.number();
        while left > 0.0 && !words.is_at_line_end() {
            push(list, words.number())?;
            left -= 1.0;
        }
    }
    words.next_line();
    *at = words.at;
    Ok(true)
}

/// The same with bytes. What isn't there as a whole is read again once there is more.
fn read_bytes(bytes: &Bytes<'_>, begin: &mut usize, properties: &[Property], row: &mut Row) -> Done<bool> {
    let (held, is_little) = (&bytes.held, bytes.is_little);
    let mut at = *begin;
    for (number, property) in properties.iter().enumerate() {
        let size = property.kind.size();
        let Some(length) = property.length else {
            let Some(value) = property.kind.read(held, at, is_little) else {
                return Ok(false);
            };
            row.values[number] = value;
            at += size;
            continue;
        };
        let Some(count) = length.read(held, at, is_little) else {
            return Ok(false);
        };
        at += length.size();
        if count.is_nan() {
            return Err(broken());
        }
        let count = count.max(0.0);
        if nearest_f64(at) + count * nearest_f64(size) > nearest_f64(held.len()) {
            return Ok(false);
        }
        if count.fract() > 0.0 {
            return Err(broken());
        }
        let list = &mut row.lists[number];
        list.clear();
        for _ in 0..saturating_usize(count) {
            push(list, property.kind.read(held, at, is_little).ok_or_else(broken)?)?;
            at += size;
        }
    }
    *begin = at;
    Ok(true)
}
