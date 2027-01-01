//! Reads Thrift's compact protocol, in which a Parquet file says what is in it. Its fields have numbers and no names.
//!
//! What a struct has is only looked at once somebody asks for it: a file can have a million of them, and most of what they
//! say is of no use here.

use crate::data::broken::broken;
use glint_plugin::fault::Done;

/// A struct: for each of its fields the number, the type, and where its value stands.
#[derive(Debug, Clone)]
pub struct Struct<'a> {
    bytes: &'a [u8],
    fields: Vec<(i64, u8, usize)>,
}

/// How deep structs and lists can stand in one another. No format has as many, and a broken file could go on for ever.
const DEEPEST: usize = 100;

const BINARY: u8 = 8;
const LIST: u8 = 9;
const SET: u8 = 10;
const STRUCT: u8 = 12;

impl<'a> Struct<'a> {
    /// Reads a struct from a place on, and gives where the bytes go on.
    pub fn read(bytes: &'a [u8], at: usize) -> Done<(Self, usize)> {
        let mut walk = Walk { bytes, at };
        let mut fields = Vec::new();
        walk.fields(|walk, field, kind| {
            fields.push((field, kind, walk.at));
            walk.skip(kind, false, 1)
        })?;
        Ok((Self { bytes, fields }, walk.at))
    }

    /// The type of the field with this number, and its value. Of two with the same one, the last one counts.
    fn field(&self, number: i64) -> Option<(u8, Walk<'a>)> {
        let found = self.fields.iter().rfind(|(own, ..)| *own == number);
        found.map(|(_, kind, at)| {
            let walk = Walk {
                bytes: self.bytes,
                at: *at,
            };
            (*kind, walk)
        })
    }

    /// Whether it has the field.
    #[must_use]
    pub fn has(&self, field: i64) -> bool {
        self.field(field).is_some()
    }

    /// The number of its first field.
    #[must_use]
    pub fn first(&self) -> Option<i64> {
        self.fields.first().map(|(field, ..)| *field)
    }

    /// The whole number in a field.
    pub fn number_in(&self, field: i64) -> Done<Option<i64>> {
        match self.field(field) {
            Some((3, mut walk)) => Ok(Some(i64::from(walk.byte()?))),
            Some((4..=6, mut walk)) => Ok(Some(walk.signed()?)),
            _ => Ok(None),
        }
    }

    /// Whether a field is true or false. Its type says that.
    #[must_use]
    pub fn truth_in(&self, field: i64) -> Option<bool> {
        match self.field(field) {
            Some((1, _)) => Some(true),
            Some((2, _)) => Some(false),
            _ => None,
        }
    }

    /// The bytes in a field.
    pub fn bytes_in(&self, field: i64) -> Done<Option<&'a [u8]>> {
        match self.field(field) {
            Some((BINARY, mut walk)) => walk.binary().map(Some),
            _ => Ok(None),
        }
    }

    /// The text in a field, which is empty when there is none.
    pub fn text_in(&self, field: i64) -> Done<String> {
        let bytes = self.bytes_in(field)?.unwrap_or_default();
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    /// The struct in a field.
    pub fn struct_in(&self, field: i64) -> Done<Option<Self>> {
        match self.field(field) {
            Some((STRUCT, walk)) => Ok(Some(Self::read(walk.bytes, walk.at)?.0)),
            _ => Ok(None),
        }
    }

    /// Has `take` look at each struct in the list of a field.
    pub fn each_in(&self, field: i64, mut take: impl FnMut(Self) -> Done) -> Done {
        let Some((LIST | SET, mut walk)) = self.field(field) else {
            return Ok(());
        };
        let (kind, length) = walk.list()?;
        for _ in 0..length {
            if kind == STRUCT {
                let (found, end) = Self::read(walk.bytes, walk.at)?;
                walk.at = end;
                take(found)?;
            } else {
                walk.skip(kind, true, 1)?;
            }
        }
        Ok(())
    }
}

/// Goes through the bytes.
#[derive(Debug, Clone, Copy)]
struct Walk<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Walk<'a> {
    fn byte(&mut self) -> Done<u8> {
        let byte = self.bytes.get(self.at).ok_or_else(broken)?;
        self.at += 1;
        Ok(*byte)
    }

    fn pass(&mut self, length: u64) -> Done<&'a [u8]> {
        let length = usize::try_from(length).map_err(|_| broken())?;
        let bytes = self
            .bytes
            .get(self.at..)
            .and_then(|rest| rest.get(..length))
            .ok_or_else(broken)?;
        self.at += length;
        Ok(bytes)
    }

    /// A number in groups of seven bits, the lowest first.
    fn whole(&mut self) -> Done<u64> {
        let (mut number, mut shift) = (0, 0);
        loop {
            let next = self.byte()?;
            number |= u64::from(next & 127).checked_shl(shift).unwrap_or(0);
            if next < 128 {
                return Ok(number);
            }
            shift += 7;
        }
    }

    /// The numbers 0, 1, 2, 3 and 4 stand for 0, -1, 1, -2 and 2.
    fn signed(&mut self) -> Done<i64> {
        let number = self.whole()?;
        Ok((number >> 1).cast_signed() ^ -(number & 1).cast_signed())
    }

    fn binary(&mut self) -> Done<&'a [u8]> {
        let length = self.whole()?;
        self.pass(length)
    }

    /// The type of the things in a list, and how many there are.
    fn list(&mut self) -> Done<(u8, u64)> {
        let head = self.byte()?;
        let length = if head >> 4 == 15 {
            self.whole()?
        } else {
            u64::from(head >> 4)
        };
        Ok((head & 15, length))
    }

    /// Goes through the fields of a struct. `take` gets the number and the type of each, and goes past its value.
    fn fields(&mut self, mut take: impl FnMut(&mut Self, i64, u8) -> Done) -> Done {
        let mut field = 0_i64;
        loop {
            let head = self.byte()?;
            if head == 0 {
                return Ok(());
            }
            // The number of a field is written as what it is above the last one, if that is less than 16.
            field = if head >> 4 == 0 {
                self.signed()?
            } else {
                field.wrapping_add(i64::from(head >> 4))
            };
            take(self, field, head & 15)?;
        }
    }

    /// Goes past a value of one of the format's types. In a field, the type already says whether it is true or false.
    fn skip(&mut self, kind: u8, is_in_list: bool, depth: usize) -> Done {
        if depth > DEEPEST {
            return Err(broken());
        }
        match kind {
            1 | 2 if !is_in_list => Ok(()),
            1..=3 => self.byte().map(|_| ()),
            4..=6 => self.whole().map(|_| ()),
            7 => self.pass(8).map(|_| ()),
            BINARY => self.binary().map(|_| ()),
            LIST | SET => {
                let (kind, length) = self.list()?;
                (0..length).try_for_each(|_| self.skip(kind, true, depth + 1))
            }
            // Pairs of keys and values, one after the other. Parquet has none yet, and newer files may have some.
            11 => {
                let length = self.whole()?;
                let kinds = if length == 0 { 0 } else { self.byte()? };
                (0..length).try_for_each(|_| {
                    self.skip(kinds >> 4, true, depth + 1)?;
                    self.skip(kinds & 15, true, depth + 1)
                })
            }
            STRUCT => self.fields(|walk, _, kind| walk.skip(kind, false, depth + 1)),
            13 => self.pass(16).map(|_| ()),
            _ => Err(broken()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_struct_has_fields_by_their_numbers() {
        // 1: -3, 2: true, 4: "ab", 100: [{1: 5}, {}], 101: false, 102: {1 -> 2}, 1: 7
        let bytes = [
            0x15, 5, 0x11, 0x28, 2, b'a', b'b', 0x09, 0xc8, 1, 0x2c, 0x15, 10, 0, 0, 0x12, 0x1b, 1, 0x55, 2, 4, 0x05,
            2, 14, 0, 9,
        ];
        let (found, end) = Struct::read(&bytes, 0).expect("it is right");
        assert_eq!(end, bytes.len() - 1);
        assert_eq!(found.number_in(1), Ok(Some(7)));
        assert_eq!(
            (found.truth_in(2), found.truth_in(101), found.truth_in(1)),
            (Some(true), Some(false), None)
        );
        assert_eq!(found.text_in(4).as_deref(), Ok("ab"));
        assert_eq!((found.first(), found.has(102), found.has(3)), (Some(1), true, false));
        let mut numbers = Vec::new();
        let read = found.each_in(100, |inside| {
            numbers.push(inside.number_in(1)?);
            Ok(())
        });
        assert_eq!((read, numbers), (Ok(()), vec![Some(5), None]));
        // Wherever it is cut off, it is broken.
        for cut in 0..end {
            assert!(Struct::read(&bytes[..cut], 0).is_err(), "{cut}");
        }
    }

    #[test]
    fn what_stands_in_itself_for_ever_is_broken() {
        assert!(Struct::read(&[0x1c].repeat(100_000), 0).is_err());
        assert!(Struct::read(&[0x19].repeat(100_000), 0).is_err());
        assert!(Struct::read(&[0x1e, 0], 0).is_err());
    }
}
