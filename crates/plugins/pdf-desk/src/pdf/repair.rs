//! Finds the objects of a PDF whose table is missing or wrong, by looking through the whole file.

use super::objects::{object_at, read_from};
use super::parse::is_space;
use super::source::{PART, Source};
use super::table::{Entries, Entry, Table};
use super::value::{Dict, Home, Value};
use crate::bytes::part;
use glint_num::usize_from_u64;
use glint_plugin::fault::Done;
use memchr::memmem;
use std::sync::Weak;

/// A table that was put together from what was found.
pub struct Rebuilt {
    /// The table.
    pub table: Table,
    /// The numbers of those that have others packed into them, in the order in which they stand in the file.
    pub packs: Vec<u64>,
    /// The last catalog that stands by itself: its number, and where it is. A newer one can be in a pack.
    pub catalog: Option<(u64, u64)>,
}

/// Where an object begins, where a trailer does, and what says that an object is one of those that matter here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    Object(u64),
    Trailer,
    Packs,
    Table,
    Catalog,
}

/// Longer than any of these marks.
const LONGEST_MARK: usize = 64;

/// What of a trailer matters.
const KEYS: [&str; 4] = ["Root", "Info", "Encrypt", "ID"];

/// The names that tell what an object is.
const TYPES: [(&[u8], Mark); 3] = [
    (b"/ObjStm", Mark::Packs),
    (b"/XRef", Mark::Table),
    (b"/Catalog", Mark::Catalog),
];

/// Looks through a file for its objects.
pub fn rebuilt_table(source: &Source, home: &Weak<dyn Home>) -> Done<Rebuilt> {
    let (mut entries, mut packs, mut trailer) = (Entries::default(), Vec::new(), Dict::default());
    // What stands further behind is newer.
    let mut add = |newer: Option<Value>| {
        let Some(Value::Dict(newer)) = newer else { return };
        for key in KEYS {
            if let Some(value) = newer.get(key) {
                trailer.set(key, value.clone());
            }
        }
    };
    let (mut catalog, mut object) = (None, (0, 0));
    for (at, mark) in marks_in(source)? {
        match mark {
            Mark::Object(number) => {
                object = (number, at);
                entries.set(number, Entry::At(at));
            }
            Mark::Packs if packs.last() == Some(&object) => {}
            Mark::Packs => packs.push(object),
            Mark::Catalog => catalog = Some(object),
            Mark::Table => add(object_at(source, home, object.1)?.map(|found| found.value)),
            Mark::Trailer => add(dict_after_word(source, home, at)?),
        }
    }
    // Another object with the same number can stand further behind.
    packs.retain(|(number, at)| entries.get(*number) == Some(Entry::At(*at)));
    Ok(Rebuilt {
        table: Table { entries, trailer },
        packs: packs.into_iter().map(|(number, _)| number).collect(),
        catalog,
    })
}

/// Where each mark stands in the file, and what it says.
fn marks_in(source: &Source) -> Done<Vec<(u64, Mark)>> {
    let (mut marks, mut at, mut tail) = (Vec::new(), 0, Vec::with_capacity(usize_from_u64(PART) + LONGEST_MARK));
    source.parts(0, source.size, &mut |bytes| {
        let before = tail.len();
        tail.extend_from_slice(bytes);
        for (from, to, mark) in marks_of(&tail) {
            // What is all in the tail was found with the part before.
            if to > before {
                marks.push((at + from as u64 - before as u64, mark));
            }
        }
        at += bytes.len() as u64;
        tail.drain(..tail.len().saturating_sub(LONGEST_MARK));
        Ok(true)
    })?;
    Ok(marks)
}

/// The marks in a text: where each begins and ends, and what it says.
fn marks_of(text: &[u8]) -> Vec<(usize, usize, Mark)> {
    let objects = memmem::find_iter(text, b"obj").filter_map(|at| {
        let (begin, number) = object_before(text, at)?;
        let is_word = text.get(at + 3).is_some_and(u8::is_ascii_lowercase);
        (!is_word).then_some((begin, at + 3, Mark::Object(number)))
    });
    let trailers = memmem::find_iter(text, b"trailer").map(|at| (at, at + 7, Mark::Trailer));
    let mut marks: Vec<_> = objects.chain(trailers).collect();
    for (name, mark) in TYPES {
        let found = memmem::find_iter(text, name).map(|at| (at, at + name.len(), mark));
        marks.extend(found.filter(|(_, to, _)| !text.get(*to).is_some_and(u8::is_ascii_alphabetic)));
    }
    marks.sort_unstable_by_key(|(from, _, _)| *from);
    marks
}

/// The number of the object whose `obj` stands at `at`, and where that number begins: `12 0 obj`.
fn object_before(text: &[u8], at: usize) -> Option<(usize, u64)> {
    let run =
        |to: usize, is_in: fn(u8) -> bool| part(text, 0, to).iter().rev().take_while(|byte| is_in(**byte)).count();
    let is_digit = |byte: u8| byte.is_ascii_digit();
    let mut from = at;
    // At most so many spaces and digits, and so many of both before these.
    for (most, is_in) in [(9, is_space as fn(u8) -> bool), (5, is_digit), (9, is_space)] {
        let length = run(from, is_in);
        if length == 0 || length > most {
            return None;
        }
        from -= length;
    }
    let digits = run(from, is_digit).min(10);
    let number = part(text, from - digits, from);
    let number = str::from_utf8(number).ok()?.parse().ok()?;
    Some((from - digits, number))
}

fn dict_after_word(source: &Source, home: &Weak<dyn Home>, at: u64) -> Done<Option<Value>> {
    read_from(source, home, at, |cursor| {
        cursor.read();
        cursor.read().map(super::parse::Token::into_value)
    })
}
