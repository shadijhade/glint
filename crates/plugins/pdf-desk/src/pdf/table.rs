//! The table of a PDF that says where each object is. A file that was changed has one for each time, and the newest leads to the
//! one before it. Older files have it as text, newer ones as a packed stream, and some have both.

use super::filters::unpacked;
use super::objects::{Standing, object_at, place_in, place_of, read_from};
use super::parse::Cursor;
use super::source::Source;
use super::stream::Stream;
use super::value::{Dict, Home, Value};
use crate::bytes::{number_at, part, rest};
use glint_num::{nearest_f64, saturating_u64};
use glint_plugin::fault::Done;
use memchr::memmem;
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

/// Where an object is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry {
    /// At a place in the file.
    At(u64),
    /// In this object, with others.
    Pack(u64),
    /// Nowhere: it was deleted.
    Gone,
}

/// Where the objects are, by their numbers and in the order in which they were found.
#[derive(Clone, Debug, Default)]
pub struct Entries {
    all: HashMap<u64, Entry>,
    order: Vec<u64>,
}

impl Entries {
    /// Where the object with this number is.
    #[must_use]
    pub fn get(&self, number: u64) -> Option<Entry> {
        self.all.get(&number).copied()
    }

    /// Has it there from now on.
    pub fn set(&mut self, number: u64, entry: Entry) {
        if self.all.insert(number, entry).is_none() {
            self.order.push(number);
        }
    }

    /// Adds those that aren't there yet: what a newer table says of an object counts.
    fn add(&mut self, older: &Self) {
        for number in &older.order {
            if let Some(entry) = older.get(*number)
                && !self.all.contains_key(number)
            {
                self.set(*number, entry);
            }
        }
    }

    /// The numbers of all objects.
    #[must_use]
    pub fn numbers(&self) -> &[u64] {
        &self.order
    }
}

/// Where the objects are, and what leads to everything else.
#[derive(Clone, Debug, Default)]
pub struct Table {
    /// Where they are.
    pub entries: Entries,
    /// Leads to everything else, from `Root` on.
    pub trailer: Dict,
}

/// How far from the end the word can be that says where the newest table is.
const TAIL: u64 = 4 << 10;

/// The table of a file. There is nothing when it, or one that it leads to, isn't where it should be.
pub fn read_table(source: &Arc<Source>, home: &Weak<dyn Home>) -> Done<Option<Table>> {
    let (mut entries, mut trailer, mut seen) = (Entries::default(), None, HashSet::new());
    let mut next = newest_at(source)?;
    while let Some(at) = next.filter(|at| *at > 0 && seen.insert(*at)) {
        let table = match text_table_at(source, home, at)? {
            Some(table) => Some(table),
            None => packed_table_at(source, home, at)?,
        };
        let Some(table) = table else { return Ok(None) };
        // The text of such a file calls deleted what only newer readers can find: that is in a stream beside it.
        if let Some(beside) = place_by(&table.trailer, "XRefStm").filter(|beside| *beside > 0)
            && let Some(more) = packed_table_at(source, home, beside)?
        {
            entries.add(&more.entries);
        }
        entries.add(&table.entries);
        next = place_by(&table.trailer, "Prev");
        trailer.get_or_insert(table.trailer);
    }
    Ok(trailer.map(|trailer| Table { entries, trailer }))
}

/// Where the newest table is, as the end of the file says.
fn newest_at(source: &Source) -> Done<Option<u64>> {
    const WORD: &[u8] = b"startxref";
    let tail = source.read(source.size.saturating_sub(TAIL), TAIL)?;
    let Some(at) = memmem::rfind(&tail, WORD) else {
        return Ok(None);
    };
    let behind = rest(&tail, at + WORD.len());
    let spaces = behind.iter().take_while(|byte| super::parse::is_space(**byte)).count();
    let digits = rest(behind, spaces).iter().take_while(|byte| byte.is_ascii_digit());
    let digits: Vec<u8> = digits.copied().collect();
    let number = str::from_utf8(&digits)
        .ok()
        .and_then(|digits| digits.parse::<f64>().ok());
    Ok(number.filter(|_| spaces > 0).and_then(place_of))
}

fn place_by(trailer: &Dict, key: &str) -> Option<u64> {
    trailer.get(key).and_then(Value::as_number).and_then(place_of)
}

fn text_table_at(source: &Source, home: &Weak<dyn Home>, at: u64) -> Done<Option<Table>> {
    read_from(source, home, at, |cursor| {
        if is_next("xref", cursor) {
            read_text(cursor)
        } else {
            None
        }
    })
}

/// Reads the parts of a table, each with the number of its first object and how many there are, up to the `trailer`.
fn read_text(cursor: &mut Cursor<'_>) -> Option<Table> {
    let mut entries = Entries::default();
    while !is_next("trailer", cursor) {
        let (first, count) = (cursor.read(), cursor.read());
        let (first, count) = (first?.as_number()?, count?.as_number()?);
        let mut number = first;
        while number < first + count {
            let (at, _, kind) = (cursor.read(), cursor.read(), cursor.read());
            let (at, kind) = (at?.as_number()?, kind?);
            let super::parse::Token::Word(kind) = kind else {
                return None;
            };
            if let Some(own) = place_of(number) {
                let entry = place_of(at).filter(|_| kind == b"n").map_or(Entry::Gone, Entry::At);
                entries.set(own, entry);
            }
            number += 1.0;
        }
    }
    match cursor.read()?.into_value() {
        Value::Dict(trailer) => Some(Table { entries, trailer }),
        _ => None,
    }
}

/// Goes past `word` if that is what comes next.
fn is_next(word: &str, cursor: &mut Cursor<'_>) -> bool {
    let at = cursor.at;
    let is_it = cursor.read().is_some_and(|next| next.is(word));
    if !is_it {
        cursor.at = at;
    }
    is_it
}

fn packed_table_at(source: &Arc<Source>, home: &Weak<dyn Home>, at: u64) -> Done<Option<Table>> {
    let Some(found) = object_at(source, home, at)? else {
        return Ok(None);
    };
    let (Some(start), Value::Dict(trailer)) = (found.start, found.value) else {
        return Ok(None);
    };
    let length = trailer.value("Length");
    let body = Standing::new(source, start, Box::new(move || Ok(length.clone())));
    let rows = unpacked(&Stream::with(trailer.clone(), body))?;
    let widths: Vec<usize> = numbers_of(trailer.get("W")).into_iter().filter_map(place_in).collect();
    let (Some(rows), [kinds, firsts, seconds, ..]) = (rows, &*widths) else {
        return Ok(None);
    };
    if kinds.saturating_add(*firsts).saturating_add(*seconds) == 0 {
        return Ok(None);
    }
    let parts = if trailer.has("Index") {
        numbers_of(trailer.get("Index"))
    } else {
        vec![0.0, trailer.get("Size").and_then(Value::as_number).unwrap_or(0.0)]
    };
    let entries = entries_in(&rows, [*kinds, *firsts, *seconds], &parts);
    Ok(Some(Table { entries, trailer }))
}

/// The entries of a packed table, whose rows have three numbers of so many bytes each.
fn entries_in(rows: &[u8], [kinds, firsts, seconds]: [usize; 3], parts: &[f64]) -> Entries {
    let mut entries = Entries::default();
    let width = kinds.saturating_add(firsts).saturating_add(seconds);
    let mut rows = rows.chunks_exact(width);
    for part in parts.as_chunks::<2>().0 {
        let [first, count] = *part;
        let mut number = first;
        while number < first + count {
            let Some(row) = rows.next() else { return entries };
            let kind = if kinds > 0 { number_at(row, 0, kinds) } else { 1.0 };
            let place = saturating_u64(number_at(row, kinds, firsts));
            // The third number, which place it has in the pack or how often it was deleted, tells nothing new.
            let entry = match kind {
                1.0 => Entry::At(place),
                2.0 => Entry::Pack(place),
                _ => Entry::Gone,
            };
            if let Some(number) = place_of(number) {
                entries.set(number, entry);
            }
            number += 1.0;
        }
    }
    entries
}

fn numbers_of(list: Option<&Value>) -> Vec<f64> {
    let Some(Value::List(list)) = list else {
        return Vec::new();
    };
    let numbers: Option<Vec<f64>> = list.iter().map(Value::as_number).collect();
    numbers.unwrap_or_default()
}

/// How many bytes it takes for numbers up to this one.
#[must_use]
pub fn width_of(most: u64) -> usize {
    let bits = nearest_f64(most + 1).log2().ceil();
    glint_num::saturating_usize((bits / 8.0).ceil())
}

/// A number as so many bytes, the greatest first.
#[must_use]
pub fn bytes_of(number: u64, width: usize) -> Vec<u8> {
    let bytes = number.to_be_bytes();
    part(&bytes, bytes.len().saturating_sub(width), bytes.len()).to_vec()
}
