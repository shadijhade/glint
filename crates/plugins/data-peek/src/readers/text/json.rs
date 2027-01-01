//! Opens JSON files: one value a line, several of them, or a single one that has the rows of tables in it.

use super::decode::{LONGEST_ROW, Texts, Written, beginning_of};
use super::walk::{BELOW, Found, Walk, Walker};
use crate::data::blocks::Reading;
use crate::data::json::{Part, cell_from, end_of_value, parts_of, skip_space};
use crate::data::names::{name_at, unique};
use crate::data::numbers::real_from;
use crate::data::piece::{Piece, Rows};
use crate::data::table::{Affinity, Column, Holds, Source, Table};
use crate::data::values::Cell;
use glint_num::saturating_usize;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::{letters, say};
use std::borrow::Cow;
use std::collections::HashMap;

/// The most names that lead to an array whose elements are rows. What is deeper belongs to something else.
const DEEPEST: usize = 2;

/// The kinds of values that a column has, one bit for each.
const WHOLE: u8 = 1;
const REAL: u8 = 2;
const YES_OR_NO: u8 = 4;
const TEXT: u8 = 8;
const NESTED: u8 = 16;

/// How far a file is looked through for its columns. Any row can have one that no other has.
#[derive(Clone, Copy)]
pub struct Search<'a> {
    /// The number of rows after which it is enough.
    pub most: usize,
    /// Hears how many more rows have been looked at, and can stop it.
    pub watch: &'a dyn Fn(usize) -> Done,
}

/// What a table has: how many rows, and the kinds of values by the names of their columns, in the order in which they came.
#[derive(Default)]
struct Seen {
    count: usize,
    has_parts: bool,
    kinds: Vec<(String, u8)>,
    places: HashMap<String, usize>,
}

/// What was found in a file: tables by their paths, and lines that aren't JSON.
struct Looked {
    tables: Vec<(String, Seen)>,
    bad_lines: Vec<usize>,
    is_all: bool,
}

/// How the rows of a file are found again.
#[derive(Clone, Copy)]
struct Way {
    written: Written,
    walk: Walk,
}

/// Opens such a file.
///
/// # Errors
///
/// When it can't be read, isn't JSON, or has no rows in it.
pub fn open_json(file: &Reading, search: Search<'_>) -> Done<Source> {
    let (written, text) = beginning_of(file)?;
    let way = Way {
        written,
        walk: walk_of(&file.item.kind(), &text),
    };
    let looked = look(file, way, search)?;
    if !looked.tables.is_empty() {
        return Ok(source_of(way, looked));
    }
    if !looked.bad_lines.is_empty() {
        return Err(Fault::said(say!("It isn't JSON")));
    }
    // An object without rows in it is one itself.
    let whole = Way {
        walk: Walk::Values,
        ..way
    };
    let is_short = saturating_usize(file.item.size) <= LONGEST_ROW;
    let alone = if way.walk == Walk::Elements && is_short {
        look(file, whole, search)?
    } else {
        looked
    };
    let has_columns = alone
        .tables
        .iter()
        .any(|(path, seen)| path.is_empty() && !seen.kinds.is_empty());
    if has_columns {
        Ok(source_of(whole, alone))
    } else {
        Err(Fault::said(say!("There are no tables in it")))
    }
}

fn walk_of(kind: &str, head: &str) -> Walk {
    if kind != "json" {
        return Walk::Lines;
    }
    let bytes = head.as_bytes();
    let start = skip_space(bytes, 0);
    let is_nested = matches!(bytes.get(start), Some(b'{' | b'['));
    // Where the first value isn't the only one, each is a row.
    let is_alone = is_nested && skip_space(bytes, end_of_value(bytes, start)) >= bytes.len();
    if is_alone { Walk::Elements } else { Walk::Values }
}

fn look(file: &Reading, way: Way, search: Search<'_>) -> Done<Looked> {
    let mut walker = Walker::new(way.walk, Texts::of(file, way.written));
    let (mut all, mut places) = (Vec::<(String, Seen)>::new(), HashMap::<String, usize>::new());
    let (mut bad_lines, mut count) = (Vec::new(), 0);
    let mut is_all = true;
    while let Some(more) = walker.read(|found| {
        match found {
            Found::BadLine(line) => bad_lines.push(line),
            Found::Value { path, json } => {
                let place = places.get(path).copied().unwrap_or_else(|| {
                    places.insert(path.to_owned(), all.len());
                    all.push((path.to_owned(), Seen::default()));
                    all.len() - 1
                });
                if let Some((_, seen)) = all.get_mut(place) {
                    seen.note(json);
                }
            }
        }
        Ok(())
    })? {
        count += more;
        (search.watch)(more)?;
        is_all = count < search.most;
        if !is_all {
            break;
        }
    }
    // The elements of the outermost array are rows, whatever they are. Further in, a list of names is no table.
    all.retain(|(path, seen)| path.is_empty() || (seen.has_parts && path.split(BELOW).count() <= DEEPEST));
    Ok(Looked {
        tables: all,
        bad_lines,
        is_all,
    })
}

impl Seen {
    fn note(&mut self, json: &str) {
        self.count += 1;
        self.has_parts |= json.starts_with(['{', '[']);
        for part in parts_in(json) {
            let kind = kind_of(part.json);
            if let Some((_, kinds)) = self
                .places
                .get(&*part.name)
                .and_then(|place| self.kinds.get_mut(*place))
            {
                *kinds |= kind;
                continue;
            }
            self.places.insert(part.name.clone().into_owned(), self.kinds.len());
            self.kinds.push((part.name.into_owned(), kind));
        }
    }
}

/// What a row has, by the names of the columns.
fn parts_in(json: &str) -> Box<dyn Iterator<Item = Part<'_>> + '_> {
    match json.as_bytes().first() {
        Some(b'{') => Box::new(parts_of(json)),
        Some(b'[') => Box::new(parts_of(json).enumerate().map(|(place, part)| Part {
            name: Cow::Owned(name_at(place)),
            ..part
        })),
        _ => Box::new(std::iter::once(Part {
            name: Cow::Borrowed("value"),
            json,
        })),
    }
}

fn kind_of(json: &str) -> u8 {
    match json.as_bytes().first() {
        Some(b'n') => 0,
        Some(b't' | b'f') => YES_OR_NO,
        Some(b'"') => TEXT,
        Some(b'{' | b'[') => NESTED,
        _ if json.contains(['.', 'e', 'E']) => REAL,
        _ => WHOLE,
    }
}

const fn type_of(kinds: u8) -> (&'static str, Affinity) {
    match kinds {
        WHOLE => ("integer", Affinity::Integer),
        REAL | 3 => ("real", Affinity::Real),
        YES_OR_NO => ("boolean", Affinity::Boolean),
        TEXT => ("text", Affinity::Text),
        NESTED => ("json", Affinity::Text),
        0 => ("null", Affinity::None),
        _ => ("mixed", Affinity::None),
    }
}

fn source_of(way: Way, looked: Looked) -> Source {
    let last = |path: &String| path.rsplit(BELOW).next().unwrap_or_default().to_owned();
    let names = unique(&looked.tables.iter().map(|(path, _)| last(path)).collect::<Vec<_>>());
    let mut notes = Vec::new();
    if let Some(line) = looked.bad_lines.first() {
        notes.push(say!(
            "{n} lines aren't JSON and are left out. The first one is line {line}",
            n = looked.bad_lines.len(),
            line = *line
        ));
    }
    if !looked.is_all {
        notes.push(say!(
            "Columns that no row at the beginning of the file has are missing here"
        ));
    }
    let tables = looked.tables.into_iter().zip(names);
    Source {
        kind: if way.walk == Walk::Lines {
            say!("JSON lines")
        } else {
            "JSON".into()
        },
        facts: vec![(say!("Encoding"), Cell::text(way.written.name.to_uppercase()))],
        tables: tables
            .map(|((path, seen), name)| table_of(way, name, path, &seen, looked.is_all))
            .collect(),
        views: Vec::new(),
        notes,
    }
}

/// The rows of a file that stand in one of its arrays.
struct Elements {
    way: Way,
    path: String,
    /// What the columns are called in the file, and whether all numbers in them are to be read as ones with decimals.
    keys: Vec<(String, bool)>,
}

fn table_of(way: Way, name: String, path: String, seen: &Seen, is_all: bool) -> Table {
    let columns = seen.kinds.iter().enumerate().map(|(place, (key, kinds))| {
        let (type_name, affinity) = type_of(*kinds);
        let is_named = !letters::trimmed(key).is_empty();
        Column {
            name: if is_named { key.clone() } else { name_at(place) },
            type_name: type_name.into(),
            affinity,
            collation: None,
        }
    });
    let columns: Vec<Column> = columns.collect();
    let is_real = columns.iter().map(|column| column.affinity == Affinity::Real);
    let keys = seen.kinds.iter().map(|(key, _)| key.clone()).zip(is_real).collect();
    let mut table = Table::new(name, columns, Elements { way, path, keys });
    table.count = is_all.then_some(seen.count as u64);
    table
}

/// What is nested, without line breaks. They only stand between the parts of JSON, as those in a text are written \\n.
fn on_one_line(json: &str) -> Cow<'_, str> {
    if json.contains('\n') {
        Cow::Owned(joined_lines(json))
    } else {
        Cow::Borrowed(json)
    }
}

fn joined_lines(json: &str) -> String {
    let is_space = |letter: char| letters::is_space(letter);
    let mut lines = json.split('\n');
    let mut all = lines.next().unwrap_or_default().trim_end_matches(is_space).to_owned();
    for line in lines {
        all.truncate(all.trim_end_matches(is_space).len());
        all.push_str(line.trim_start_matches(is_space));
    }
    all
}

impl Holds for Elements {
    fn rows(&self, file: &Reading, columns: &[usize]) -> Done<Rows> {
        let mut walker = Walker::new(self.way.walk, Texts::of(file, self.way.written));
        let wanted = columns.iter().enumerate();
        let places: HashMap<String, (usize, bool)> = wanted
            .filter_map(|(place, column)| {
                let (key, is_real) = self.keys.get(*column)?;
                Some((key.clone(), (place, *is_real)))
            })
            .collect();
        let (path, width) = (self.path.clone(), columns.len());
        let mut row = vec![Cell::Nothing; width];
        Ok(Box::new(move || {
            let mut piece = Piece::new(width);
            let found = walker.read(|found| {
                let Found::Value { path: own, json } = found else {
                    return Ok(());
                };
                if own != path {
                    return Ok(());
                }
                for part in parts_in(json) {
                    let Some((place, is_real)) = places.get(&*part.name) else {
                        continue;
                    };
                    let json = on_one_line(part.json);
                    let is_number = json.starts_with(|sign: char| sign == '-' || sign.is_ascii_digit());
                    // Only the beginning of the file has been looked at, so that there can be anything further down.
                    let cell = if *is_real && is_number {
                        real_from(&json)
                    } else {
                        cell_from(&json)
                    };
                    if let Some(to) = row.get_mut(*place) {
                        *to = cell;
                    }
                }
                piece.push(row.iter_mut().map(std::mem::take));
                Ok(())
            })?;
            // There are none while it goes past other tables, and somebody can stop it then, too.
            Ok(found.map(|_| std::mem::take(&mut piece)))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_breaks_between_the_parts_go_with_the_spaces_around_them() {
        assert_eq!(
            on_one_line("{\n  \"a\": 1,  \n\n  \"b\": [ 2 ]\n}"),
            "{\"a\": 1,\"b\": [ 2 ]}"
        );
        assert!(matches!(on_one_line("[1, 2]"), Cow::Borrowed(_)));
    }
}
