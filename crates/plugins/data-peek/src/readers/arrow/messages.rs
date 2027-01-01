//! The messages that an Arrow file is made of: what the columns are, the values of dictionaries, and the rows.

use super::flat::{Flat, number_at};
use crate::data::blocks::Reading;
use crate::data::broken::broken;
use glint_plugin::fault::Done;

/// The kinds of messages, by their numbers in the format.
pub const SCHEMA: i64 = 1;
/// See [`SCHEMA`].
pub const DICTIONARY: i64 = 2;
/// See [`SCHEMA`].
pub const ROWS: i64 = 3;

/// A message.
pub struct Message {
    /// What it is about.
    pub kind: i64,
    /// What it says.
    pub content: Flat,
    /// Where the bytes of the values begin, and where the next message does.
    pub body: u64,
    /// See `body`.
    pub end: u64,
}

/// How many bytes are read at first. They are enough for some hundred columns.
const HEAD: u64 = 1 << 14;

/// The message at a place in the file, or nothing at the end of all of them.
pub fn message_at(file: &Reading, at: u64) -> Done<Option<Message>> {
    let there = file.size().saturating_sub(at);
    if there < 8 {
        return Ok(None);
    }
    let mut bytes = file.part(at, there.min(HEAD))?;
    // Before the length stands a mark. Files from before 2019 have none.
    let start: u8 = if bytes.starts_with(&[0xff; 4]) { 8 } else { 4 };
    let length = number_at(&bytes, usize::from(start) - 4, 4)?;
    if length == 0 {
        return Ok(None);
    }
    let whole = u64::try_from(length).ok().map(|length| u64::from(start) + length);
    let whole = whole.filter(|whole| *whole <= there).ok_or_else(broken)?;
    if whole > bytes.len() as u64 {
        bytes = file.part(at, whole)?;
    }
    let message = Flat::root(bytes.cut(start.into(), usize::try_from(whole).map_err(|_| broken())?)?)?;
    let content = message.table_in(2)?.ok_or_else(broken)?;
    let body = at + whole;
    let length = u64::try_from(message.number_in(3, 8, 0)?).map_err(|_| broken())?;
    let end = body
        .checked_add(length)
        .filter(|end| *end <= file.size())
        .ok_or_else(broken)?;
    Ok(Some(Message {
        kind: message.number_in(1, 1, 0)?,
        content,
        body,
        end,
    }))
}
