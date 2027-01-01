//! Puts the nested values of an Arrow file together as JSON.

use super::cells::{cells_of, numbers_of};
use super::dictionaries::Dictionaries;
use super::layout::Layout;
use super::vectors::Vector;
use crate::data::broken::{broken, too_large};
use crate::data::json::{as_key, json_of, write_json, write_text};
use crate::data::values::Cell;
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;
use std::ops::Range;

/// How many items a list can have. All of them become one text.
const MOST: u64 = 1 << 21;

/// How many bytes the lists of some rows can have as JSON. Only the items that a broken file has again and again are more.
const LONGEST: usize = 1 << 28;

/// The values of some fields, one list for each.
fn parts_of(fields: &[Vector], from: u64, to: u64, dictionaries: &Dictionaries) -> Done<Vec<Vec<Cell>>> {
    fields
        .iter()
        .map(|field| cells_of(field, from, to, dictionaries))
        .collect()
}

/// Values that have one in each of the fields.
pub fn structs_of(fields: &[Vector], from: u64, count: usize, dictionaries: &Dictionaries) -> Done<Vec<Cell>> {
    let keys: Vec<String> = fields
        .iter()
        .map(|vector| {
            let mut key = String::new();
            write_text(&mut key, &vector.field.name);
            key.push(':');
            key
        })
        .collect();
    let parts = parts_of(fields, from, from + count as u64, dictionaries)?;
    let mut json = String::new();
    let cells = (0..count).map(|index| {
        json.clear();
        json.push('{');
        for (place, (key, part)) in keys.iter().zip(&parts).enumerate() {
            json.push_str(if place > 0 { "," } else { "" });
            json.push_str(key);
            write_json(&mut json, part.get(index).unwrap_or(&Cell::Nothing));
        }
        json.push('}');
        Cell::Json((&*json).into())
    });
    Ok(cells.collect())
}

/// Lists, and maps, whose items have two fields: a key and a value.
pub fn lists_of(
    vector: &Vector,
    from: u64,
    count: usize,
    there: Option<&[bool]>,
    dictionaries: &Dictionaries,
) -> Done<Vec<Cell>> {
    let spans = spans_of(vector, from, count, there)?;
    let filled = || spans.iter().filter(|own| own.start != own.end);
    let first = filled().map(|span| span.start).min().unwrap_or(0);
    let last = filled().map(|span| span.end).max().unwrap_or(first);
    let items = vector.fields.first().ok_or_else(broken)?;
    // Several rows are never so long together, only a single one can be.
    if last - first > MOST {
        return Err(too_large());
    }
    let is_map = matches!(vector.layout(), Layout::List { is_map: true, .. });
    let parts = if is_map {
        parts_of(&items.fields, first, last, dictionaries)?
    } else {
        vec![cells_of(items, first, last, dictionaries)?]
    };
    let (mut json, mut length) = (String::new(), 0);
    let written = |own: &Range<u64>| {
        json.clear();
        json.push(if is_map { '{' } else { '[' });
        for place in own.clone() {
            let item = usize_from_u64(place - first);
            let mut values = parts.iter().map(|part| part.get(item).unwrap_or(&Cell::Nothing));
            json.push_str(if place > own.start { "," } else { "" });
            if is_map {
                json.push_str(&as_key(json_of(values.next().unwrap_or(&Cell::Nothing))));
                json.push(':');
            }
            write_json(&mut json, values.next().unwrap_or(&Cell::Nothing));
            if length + json.len() > LONGEST {
                return Err(too_large());
            }
        }
        length += json.len();
        json.push(if is_map { '}' } else { ']' });
        Ok(Cell::Json((&*json).into()))
    };
    spans.iter().map(written).collect()
}

/// Where each list begins and ends among the items.
fn spans_of(vector: &Vector, from: u64, count: usize, there: Option<&[bool]>) -> Done<Vec<Range<u64>>> {
    let place = |number: i64| u64::try_from(number).map_err(|_| broken());
    let span = |(index, (start, length)): (usize, (i64, Option<i64>))| -> Done<Range<u64>> {
        // Where no list is, there can be anything.
        if there.is_some_and(|there| there.get(index) != Some(&true)) {
            return Ok(0..0);
        }
        let start = place(start)?;
        Ok(start
            ..start
                .checked_add(place(length.ok_or_else(broken)?.max(0))?)
                .ok_or_else(broken)?)
    };
    match vector.layout() {
        Layout::FixedList(length) => (from..)
            .take(count)
            .map(|index| {
                let start = index.checked_mul(*length).ok_or_else(broken)?;
                Ok(start..start.checked_add(*length).ok_or_else(broken)?)
            })
            .collect(),
        Layout::ListViews { width } => {
            let starts = numbers_of(vector.buffer(1)?, *width, from, count)?;
            let lengths = numbers_of(vector.buffer(2)?, *width, from, count)?;
            starts
                .into_iter()
                .zip(lengths.into_iter().map(Some))
                .enumerate()
                .map(span)
                .collect()
        }
        Layout::List { width, .. } => {
            let places = numbers_of(vector.buffer(1)?, *width, from, count + 1)?;
            places
                .windows(2)
                .map(|two| (two[0], two[1].checked_sub(two[0])))
                .enumerate()
                .map(span)
                .collect()
        }
        _ => Err(broken()),
    }
}

/// Values of which each is in one of the fields. The first part says in which, and the second where.
pub fn union_of(
    vector: &Vector,
    is_dense: bool,
    numbers: &[i64],
    from: u64,
    count: usize,
    dictionaries: &Dictionaries,
) -> Done<Vec<Cell>> {
    let kinds = numbers_of(vector.buffer(0)?, 1, from, count)?;
    let places: Vec<u64> = if is_dense {
        let places = numbers_of(vector.buffer(1)?, 4, from, count)?;
        places
            .into_iter()
            .map(|place| u64::try_from(place).map_err(|_| broken()))
            .collect::<Done<_>>()?
    } else {
        (from..).take(count).collect()
    };
    let mut cells = vec![Cell::Nothing; count];
    for (number, field) in numbers.iter().zip(&vector.fields) {
        let own = || {
            kinds
                .iter()
                .zip(&places)
                .filter(|(kind, _)| *kind == number)
                .map(|(_, place)| *place)
        };
        let (Some(first), Some(last)) = (own().min(), own().max()) else {
            continue;
        };
        if last - first > MOST {
            return Err(too_large());
        }
        let values = cells_of(field, first, last + 1, dictionaries)?;
        for ((cell, place), _) in cells
            .iter_mut()
            .zip(&places)
            .zip(&kinds)
            .filter(|(_, kind)| *kind == number)
        {
            *cell = values.get(usize_from_u64(place - first)).cloned().unwrap_or_default();
        }
    }
    Ok(cells)
}
