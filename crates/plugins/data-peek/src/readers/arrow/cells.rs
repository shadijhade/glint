//! Reads the cells of an Arrow column from its parts.

use super::buffers::Buffer;
use super::dictionaries::Dictionaries;
use super::flat::number_at;
use super::layout::{Layout, cell_from};
use super::nested::{lists_of, structs_of, union_of};
use super::vectors::Vector;
use crate::data::broken::{broken, too_large};
use crate::data::values::Cell;
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;

/// The most bytes that the texts of some rows can have together. Only a single row has as many.
const LONGEST: u64 = 1 << 27;

/// The cells from one place up to another.
pub fn cells_of(vector: &Vector, from: u64, to: u64, dictionaries: &Dictionaries) -> Done<Vec<Cell>> {
    // Where there is nothing, even the places between the values can be missing.
    if from == to {
        return Ok(Vec::new());
    }
    if from > to || to > vector.length {
        return Err(broken());
    }
    let count = usize_from_u64(to - from);
    let there = if vector.has_gaps {
        Some(bits_of(vector.buffer(0)?, from, count)?)
    } else {
        None
    };
    let values = values_of(vector, from, count, there.as_deref(), dictionaries)?;
    let Some((id, _)) = &vector.field.dictionary else {
        return Ok(values);
    };
    let words = dictionaries.read(*id)?;
    let word = |place: Cell| match place {
        Cell::Nothing => Ok(Cell::Nothing),
        Cell::Whole(place) => usize::try_from(place)
            .ok()
            .and_then(|place| words.get(place))
            .cloned()
            .ok_or_else(broken),
        _ => Err(broken()),
    };
    values.into_iter().map(word).collect()
}

/// The values, without those that aren't `there`.
fn values_of(
    vector: &Vector,
    from: u64,
    count: usize,
    there: Option<&[bool]>,
    dictionaries: &Dictionaries,
) -> Done<Vec<Cell>> {
    let is_there = |index: usize| there.is_none_or(|there| there.get(index) == Some(&true));
    let each = |mut cell: Box<dyn FnMut(usize) -> Done<Cell> + '_>| -> Done<Vec<Cell>> {
        (0..count)
            .map(|index| {
                if is_there(index) {
                    cell(index)
                } else {
                    Ok(Cell::Nothing)
                }
            })
            .collect()
    };
    let cells = match vector.layout() {
        Layout::Nothing => return Ok(vec![Cell::Nothing; count]),
        Layout::Bits => {
            let bits = bits_of(vector.buffer(1)?, from, count)?;
            return each(Box::new(|index| Ok(Cell::Bool(bits.get(index) == Some(&true)))));
        }
        Layout::Fixed(fixed) => {
            let width = fixed.width();
            let (at, length) = (times(from, width)?, times(count as u64, width)?);
            return vector.buffer(1)?.look(at, length, |bytes| {
                each(Box::new(|index| {
                    fixed.cell_of(bytes.get(index * width..(index + 1) * width).ok_or_else(broken)?)
                }))
            });
        }
        Layout::Bytes { width, is_text } => {
            let places = numbers_of(vector.buffer(1)?, *width, from, count + 1)?;
            let (first, last) = (
                places.first().copied().unwrap_or(0),
                places.last().copied().unwrap_or(0),
            );
            let place = |index: usize| {
                let place = places.get(index).and_then(|place| place.checked_sub(first));
                place.and_then(|place| usize::try_from(place).ok()).ok_or_else(broken)
            };
            let start = u64::try_from(first).map_err(|_| broken())?;
            let length = last
                .checked_sub(first)
                .and_then(|length| u64::try_from(length).ok())
                .ok_or_else(broken)?;
            if length > LONGEST {
                return Err(too_large());
            }
            return vector.buffer(2)?.look(start, length, |bytes| {
                each(Box::new(|index| {
                    cell_from(
                        bytes.get(place(index)?..place(index + 1)?).ok_or_else(broken)?,
                        *is_text,
                    )
                }))
            });
        }
        Layout::Views { is_text } => {
            return vector
                .buffer(1)?
                .look(times(from, 16)?, times(count as u64, 16)?, |views| {
                    each(Box::new(|index| {
                        viewed(
                            vector,
                            views.get(index * 16..(index + 1) * 16).unwrap_or_default(),
                            *is_text,
                        )
                    }))
                });
        }
        Layout::Struct => structs_of(&vector.fields, from, count, dictionaries)?,
        Layout::Union { is_dense, numbers } => union_of(vector, *is_dense, numbers, from, count, dictionaries)?,
        Layout::Runs => repeated(&vector.fields, from, count, dictionaries)?,
        Layout::List { .. } | Layout::ListViews { .. } | Layout::FixedList(_) => {
            lists_of(vector, from, count, there, dictionaries)?
        }
    };
    Ok(cells
        .into_iter()
        .enumerate()
        .map(|(index, cell)| if is_there(index) { cell } else { Cell::Nothing })
        .collect())
}

fn times(number: u64, width: usize) -> Done<u64> {
    number.checked_mul(width as u64).ok_or_else(broken)
}

/// Bits, of which the lowest one in a byte comes first.
fn bits_of(buffer: &Buffer, from: u64, count: usize) -> Done<Vec<bool>> {
    let first = from >> 3;
    let skipped = usize_from_u64(from & 7);
    buffer.look(first, (skipped + count).div_ceil(8) as u64, |bytes| {
        let bit = |at: usize| bytes.get(at >> 3).is_some_and(|byte| (byte >> (at & 7)) & 1 == 1);
        Ok((skipped..skipped + count).map(bit).collect())
    })
}

/// Whole numbers with so many bytes each.
pub fn numbers_of(buffer: &Buffer, width: usize, from: u64, count: usize) -> Done<Vec<i64>> {
    buffer.look(times(from, width)?, times(count as u64, width)?, |bytes| {
        (0..count).map(|index| number_at(bytes, index * width, width)).collect()
    })
}

/// A text or bytes of which there are 16 bytes here: its length, and either itself or the part and the place where it is.
fn viewed(vector: &Vector, view: &[u8], is_text: bool) -> Done<Cell> {
    let number = |at: usize| number_at(view, at, 4);
    let length = usize::try_from(number(0)?).map_err(|_| broken())?;
    if length <= 12 {
        return cell_from(view.get(4..4 + length).ok_or_else(broken)?, is_text);
    }
    let part = usize::try_from(number(8)?).map_err(|_| broken())?;
    let at = u64::try_from(number(12)?).map_err(|_| broken())?;
    // The first two parts aren't for what is long.
    vector
        .buffer(part + 2)?
        .look(at, length as u64, |bytes| cell_from(bytes, is_text))
}

/// Values that come several times in a row. The first field says where the last one of each is, and the second has it.
fn repeated(fields: &[Vector], from: u64, count: usize, dictionaries: &Dictionaries) -> Done<Vec<Cell>> {
    let [ends, values] = fields else { return Err(broken()) };
    let ends_of = |run: u64, next: u64| -> Done<Vec<u64>> {
        let end = |cell: Cell| match cell {
            Cell::Whole(end) => u64::try_from(end).map_err(|_| broken()),
            _ => Err(broken()),
        };
        cells_of(ends, run, next, dictionaries)?.into_iter().map(end).collect()
    };
    let run_of = |row: u64| -> Done<u64> {
        let (mut low, mut high) = (0, ends.length);
        while low < high {
            let middle = low + (high - low) / 2;
            if ends_of(middle, middle + 1)?.first().is_some_and(|end| *end > row) {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        Ok(low)
    };
    let (first, last) = (run_of(from)?, run_of(from + count as u64 - 1)?);
    if first > last || last >= ends.length || last - first > count as u64 {
        return Err(broken());
    }
    let all = ends_of(first, last + 1)?;
    let cells = cells_of(values, first, last + 1, dictionaries)?;
    let mut run = 0;
    (from..)
        .take(count)
        .map(|row| {
            while all.get(run).is_some_and(|end| *end <= row) {
                run += 1;
            }
            cells.get(run).cloned().ok_or_else(broken)
        })
        .collect()
}
