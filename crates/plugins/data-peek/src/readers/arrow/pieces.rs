//! Finds out how many rows of an Arrow file make a piece. The places between texts and between lists tell how long they are
//! before they are read.

use super::cells::numbers_of;
use super::layout::Layout;
use super::vectors::Vector;
use crate::data::broken::broken;
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;

/// How many bytes a value takes in memory beside those that it has in the file.
const VALUE: usize = 32;

/// Up to where the values of a column take so many bytes in memory, more or less. At least one is always among them.
pub fn end_of_piece(vector: &Vector, from: u64, to: u64, most: usize) -> Done<u64> {
    if to.saturating_sub(from) <= 1 {
        return Ok(to);
    }
    let last = to.min(from + (most / VALUE).max(1) as u64);
    let count = usize_from_u64(last - from);
    let most_bytes = i64::try_from(most).unwrap_or(i64::MAX);
    // The first values of which the numbers aren't above this one.
    let within = |numbers: &[i64], end: i64| {
        let first = numbers.iter().position(|number| *number > end);
        first.map_or(last, |first| from + first.max(1) as u64)
    };
    match vector.layout() {
        Layout::Fixed(fixed) => Ok(last.min(from + (most / (VALUE + fixed.width())).max(1) as u64)),
        Layout::Bytes { width, .. } => {
            let places = numbers_of(vector.buffer(1)?, *width, from, count + 1)?;
            let (start, ends) = places.split_first().ok_or_else(broken)?;
            Ok(within(ends, start.saturating_add(most_bytes)))
        }
        Layout::Views { .. } => {
            let numbers = numbers_of(vector.buffer(1)?, 4, from * 4, count * 4)?;
            let lengths = numbers.chunks(4).map(|view| view.first().copied().unwrap_or(0));
            Ok(within(&sums_of(lengths), most_bytes))
        }
        Layout::ListViews { width } => {
            let lengths = numbers_of(vector.buffer(2)?, *width, from, count)?;
            Ok(within(&sums_of(lengths.into_iter()), most_bytes / 32))
        }
        Layout::List { width, .. } => {
            let places = numbers_of(vector.buffer(1)?, *width, from, count + 1)?;
            let (start, ends) = places.split_first().ok_or_else(broken)?;
            let place = |number: i64| u64::try_from(number).map_err(|_| broken());
            let items = vector.fields.first().ok_or_else(broken)?;
            let end = ends.last().copied().unwrap_or(*start);
            let end = end_of_piece(items, place(*start)?, place(end)?, most)?;
            Ok(within(ends, i64::try_from(end).unwrap_or(i64::MAX)))
        }
        Layout::FixedList(length) if *length > 0 => {
            let items = vector.fields.first().ok_or_else(broken)?;
            let place = |row: u64| row.checked_mul(*length).ok_or_else(broken);
            let end = end_of_piece(items, place(from)?, place(last)?, most)?;
            Ok(last.min((end / length).max(from + 1)))
        }
        Layout::Struct => {
            let most = most / vector.fields.len().max(1);
            vector
                .fields
                .iter()
                .try_fold(last, |end, field| end_of_piece(field, from, end, most))
        }
        Layout::Nothing | Layout::Bits | Layout::FixedList(_) | Layout::Union { .. } | Layout::Runs => Ok(last),
    }
}

fn sums_of(numbers: impl Iterator<Item = i64>) -> Vec<i64> {
    let mut sum = 0_i64;
    let added = numbers.map(|number| {
        sum = sum.saturating_add(number);
        sum
    });
    added.collect()
}
