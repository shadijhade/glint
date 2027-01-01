//! Reads the values of a page in the ways in which Parquet writes them.

use super::bits::bits_at;
use super::deltas::{ByBeginnings, ByLengths, Deltas};
use super::meaning::{Meaning, Raw, physical};
use super::runs::Runs;
use super::schema::Leaf;
use crate::data::blocks::Part;
use crate::data::broken::broken;
use crate::data::values::Cell;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use std::rc::Rc;

/// The ways by their numbers in the format.
pub const PLAIN: i64 = 0;
const OLD_DICTIONARY: i64 = 2;
const RUNS: i64 = 3;
const DELTAS: i64 = 5;
const LENGTHS: i64 = 6;
const BEGINNINGS: i64 = 7;
const DICTIONARY: i64 = 8;
const SPLIT: i64 = 9;

/// The values of a page, which are read one after another.
pub struct Values {
    meaning: Meaning,
    way: Way,
}

enum Way {
    /// Only the places in a dictionary, which stands before all pages.
    Places(Runs, Rc<Vec<Cell>>),
    /// Values as they are, one behind the other.
    Plain(Plain),
    /// Only yes and no are written like this.
    Runs(Runs),
    Deltas(Deltas),
    ByLengths(ByLengths),
    ByBeginnings(Box<ByBeginnings>),
}

/// Something else than any of those.
#[must_use]
pub fn unknown_way() -> Fault {
    Fault::said(say!("Its values are written in a way that can't be read here"))
}

impl Values {
    /// Begins with the first value of a page.
    pub fn new(bytes: Part, way: i64, leaf: &Leaf, words: &Rc<Vec<Cell>>) -> Done<Self> {
        let way = match way {
            DICTIONARY | OLD_DICTIONARY => {
                let width = u32::from(*bytes.first().ok_or_else(broken)?);
                Way::Places(Runs::new(bytes.behind(1)?, width)?, Rc::clone(words))
            }
            PLAIN => Way::Plain(Plain::new(bytes, leaf)?),
            // How many bytes they take stands in the first four.
            RUNS => Way::Runs(Runs::new(bytes.behind(4)?, 1)?),
            DELTAS => {
                let deltas = Deltas::new(bytes, 0, if leaf.physical == physical::INT32 { 32 } else { 64 })?;
                // All of them have to be there, however many are wanted.
                deltas.end()?;
                Way::Deltas(deltas)
            }
            LENGTHS => Way::ByLengths(ByLengths::new(bytes, 0)?),
            BEGINNINGS => Way::ByBeginnings(Box::new(ByBeginnings::new(bytes)?)),
            SPLIT => Way::Plain(Plain::new(joined(&bytes, width_of(leaf)?).into(), leaf)?),
            _ => return Err(unknown_way()),
        };
        Ok(Self {
            meaning: leaf.meaning,
            way,
        })
    }

    /// Puts the next so many values behind those in `to`.
    pub fn take(&mut self, count: usize, to: &mut Vec<Cell>) -> Done {
        let meaning = self.meaning;
        let mut keep = |raw: Raw<'_>| -> Done {
            to.push(meaning.cell_of(raw)?);
            Ok(())
        };
        match &mut self.way {
            Way::Places(places, words) => {
                let mut numbers = Vec::with_capacity(count);
                places.take(count, &mut numbers)?;
                for number in numbers {
                    let word = usize::try_from(number).ok().and_then(|number| words.get(number));
                    to.push(word.ok_or_else(broken)?.clone());
                }
                Ok(())
            }
            Way::Plain(plain) => plain.take(count, keep),
            Way::Runs(bits) => {
                let mut numbers = Vec::with_capacity(count);
                bits.take(count, &mut numbers)?;
                numbers.into_iter().try_for_each(|bit| keep(Raw::Bool(bit == 1)))
            }
            Way::Deltas(deltas) => deltas.take(count, |number| keep(Raw::Whole(number))),
            Way::ByLengths(texts) => texts.take(count, |bytes| keep(Raw::Bytes(bytes))),
            Way::ByBeginnings(texts) => texts.take(count, |bytes| keep(Raw::Bytes(bytes))),
        }
    }
}

/// How many bytes each value takes.
fn width_of(leaf: &Leaf) -> Done<usize> {
    match leaf.physical {
        physical::FIXED_BYTES if leaf.length == 0 => Err(broken()),
        physical::FIXED_BYTES => Ok(leaf.length),
        physical::INT96 => Ok(12),
        physical::INT64 | physical::DOUBLE => Ok(8),
        _ => Ok(4),
    }
}

/// Values as they are, one behind the other.
struct Plain {
    bytes: Part,
    physical: i64,
    width: usize,
    /// Where the next one begins, in bits if it is yes or no.
    at: usize,
}

impl Plain {
    fn new(bytes: Part, leaf: &Leaf) -> Done<Self> {
        Ok(Self {
            bytes,
            physical: leaf.physical,
            width: width_of(leaf)?,
            at: 0,
        })
    }

    fn take(&mut self, count: usize, mut take: impl FnMut(Raw<'_>) -> Done) -> Done {
        let bytes = &*self.bytes;
        match self.physical {
            physical::BOOLEAN => {
                let from = self.at;
                self.at += count;
                if self.at > bytes.len() * 8 {
                    return Err(broken());
                }
                (from..self.at).try_for_each(|at| take(Raw::Bool(bits_at(bytes, at, 1) == 1)))
            }
            physical::BYTES => {
                for _ in 0..count {
                    let length = bytes.get(self.at..).and_then(<[u8]>::first_chunk).ok_or_else(broken)?;
                    let from = self.at + 4;
                    let length = usize::try_from(u32::from_le_bytes(*length)).map_err(|_| broken())?;
                    self.at = from.checked_add(length).ok_or_else(broken)?;
                    take(Raw::Bytes(bytes.get(from..self.at).ok_or_else(broken)?))?;
                }
                Ok(())
            }
            physical::INT32..=physical::FIXED_BYTES => {
                let all = count
                    .checked_mul(self.width)
                    .and_then(|length| length.checked_add(self.at))
                    .ok_or_else(broken)?;
                let some = bytes.get(self.at..all).ok_or_else(broken)?;
                self.at = all;
                let four = |bytes: &[u8]| bytes.first_chunk::<4>().copied().unwrap_or_default();
                let eight = |bytes: &[u8]| bytes.first_chunk::<8>().copied().unwrap_or_default();
                let mut values = some.chunks_exact(self.width);
                match self.physical {
                    physical::INT32 => {
                        values.try_for_each(|value| take(Raw::Whole(i32::from_le_bytes(four(value)).into())))
                    }
                    physical::INT64 => values.try_for_each(|value| take(Raw::Whole(i64::from_le_bytes(eight(value))))),
                    physical::FLOAT => values.try_for_each(|value| take(Raw::Single(f32::from_le_bytes(four(value))))),
                    physical::DOUBLE => {
                        values.try_for_each(|value| take(Raw::Double(f64::from_le_bytes(eight(value)))))
                    }
                    _ => values.try_for_each(|value| take(Raw::Bytes(value))),
                }
            }
            _ => Err(broken()),
        }
    }
}

/// Values of which the file has first all first bytes, then all second ones, and so on, as they were before that.
fn joined(bytes: &[u8], width: usize) -> Vec<u8> {
    let count = bytes.len() / width;
    let mut values = vec![0; count * width];
    if count == 0 {
        return values;
    }
    for (place, all) in bytes.chunks_exact(count).take(width).enumerate() {
        for (value, byte) in values.chunks_exact_mut(width).zip(all) {
            if let Some(to) = value.get_mut(place) {
                *to = *byte;
            }
        }
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes_that_stood_apart_come_together() {
        assert_eq!(joined(&[1, 2, 3, 11, 12, 13, 9], 2), [1, 11, 2, 12, 3, 13]);
        assert_eq!(joined(&[1], 2), Vec::<u8>::new());
    }
}
