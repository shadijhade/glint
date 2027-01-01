//! Reads flatbuffers, in which an Arrow file says what is in it. Tables have numbered fields, and those that have the value
//! that everybody knows are left out.

use crate::data::blocks::Part;
use crate::data::broken::broken;
use glint_plugin::fault::Done;

/// A table: the bytes in which it is, and where it begins.
#[derive(Debug, Clone)]
pub struct Flat {
    bytes: Part,
    at: usize,
}

/// A whole number of 1, 2, 4 or 8 bytes with a sign.
pub fn number_at(bytes: &[u8], at: usize, width: usize) -> Done<i64> {
    let rest = bytes.get(at..).unwrap_or_default();
    let number = match width {
        1 => rest.first().map(|byte| i64::from(byte.cast_signed())),
        2 => rest.first_chunk().map(|bytes| i64::from(i16::from_le_bytes(*bytes))),
        4 => rest.first_chunk().map(|bytes| i64::from(i32::from_le_bytes(*bytes))),
        _ => rest.first_chunk().map(|bytes| i64::from_le_bytes(*bytes)),
    };
    number.ok_or_else(broken)
}

/// What is long stands elsewhere, and four bytes say how far away.
fn follow(bytes: &[u8], at: usize) -> Done<usize> {
    let far = bytes.get(at..).and_then(<[u8]>::first_chunk).ok_or_else(broken)?;
    let far = usize::try_from(u32::from_le_bytes(*far)).map_err(|_| broken())?;
    at.checked_add(far).ok_or_else(broken)
}

impl Flat {
    /// The table that has all others.
    pub fn root(bytes: Part) -> Done<Self> {
        Ok(Self {
            at: follow(&bytes, 0)?,
            bytes,
        })
    }

    /// The bytes in which it is.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Where a field stands, if it isn't left out.
    fn place(&self, field: usize) -> Done<Option<usize>> {
        let back = number_at(&self.bytes, self.at, 4)?;
        let places = i64::try_from(self.at)
            .ok()
            .and_then(|at| usize::try_from(at - back).ok())
            .ok_or_else(broken)?;
        let short = |at: usize| -> Done<usize> {
            let bytes = self.bytes.get(at..).and_then(<[u8]>::first_chunk).ok_or_else(broken)?;
            Ok(usize::from(u16::from_le_bytes(*bytes)))
        };
        let place = 4 + field * 2;
        let offset = if place < short(places)? {
            short(places + place)?
        } else {
            0
        };
        Ok((offset != 0).then(|| self.at + offset))
    }

    /// A whole number with so many bytes.
    pub fn number_in(&self, field: usize, width: usize, otherwise: i64) -> Done<i64> {
        self.place(field)?
            .map_or(Ok(otherwise), |place| number_at(&self.bytes, place, width))
    }

    /// Another table.
    pub fn table_in(&self, field: usize) -> Done<Option<Self>> {
        let Some(place) = self.place(field)? else {
            return Ok(None);
        };
        Ok(Some(Self {
            at: follow(&self.bytes, place)?,
            bytes: self.bytes.clone(),
        }))
    }

    /// A list: how many things are in it, and where the first one stands.
    pub fn list_in(&self, field: usize) -> Done<(usize, usize)> {
        let Some(place) = self.place(field)? else {
            return Ok((0, 0));
        };
        let at = follow(&self.bytes, place)?;
        let length = follow(&self.bytes, at)? - at;
        if length > self.bytes.len() {
            return Err(broken());
        }
        Ok((length, at + 4))
    }

    /// The tables in a list.
    pub fn tables_in(&self, field: usize) -> Done<Vec<Self>> {
        let (length, start) = self.list_in(field)?;
        let table = |index: usize| {
            Ok(Self {
                at: follow(&self.bytes, start + index * 4)?,
                bytes: self.bytes.clone(),
            })
        };
        (0..length).map(table).collect()
    }

    /// A text, which is empty when there is none.
    pub fn text_in(&self, field: usize) -> Done<String> {
        let (length, start) = self.list_in(field)?;
        let bytes = self
            .bytes
            .get(start..)
            .and_then(|rest| rest.get(..length))
            .ok_or_else(broken)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }
}
