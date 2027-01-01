//! Opens files in which a table is written as a text, as CSV and TSV.

use super::decode::{Texts, Written, beginning_of};
use super::dialect::{dialect_of, usual_in};
use super::kinds::{Kind, kind_of};
use super::records::{Dialect, Records, Value};
use crate::data::blocks::Reading;
use crate::data::names::{name_at, unique};
use crate::data::piece::{Piece, Rows};
use crate::data::table::{Column, Holds, Source, Table};
use crate::data::values::Cell;
use glint_plugin::fault::Done;
use glint_plugin::{js, letters, say};
use std::borrow::Cow;
use std::collections::HashSet;

/// How many characters at the beginning tell how the table is written, and how many bytes what its columns are.
const LINES: usize = 1 << 16;
const ROWS: usize = 1 << 20;

/// A row of the beginning.
type Values = Vec<Option<String>>;

/// What the first rows say of the table.
struct Layout {
    names: Vec<String>,
    kinds: Vec<Kind>,
    has_names: bool,
    /// How many rows stand above its values, and how many of them are titles.
    above: usize,
    titles: usize,
}

/// A table that is written as a text.
struct Csv {
    written: Written,
    dialect: Dialect,
    kinds: Vec<Kind>,
    above: usize,
}

/// Opens such a file.
///
/// # Errors
///
/// When it can't be read, or is no text.
pub fn open_csv(file: &Reading) -> Done<Source> {
    let (written, text) = beginning_of(file)?;
    // The first line of some files is for Excel, and says what stands between the values.
    let (told, separator) = told_separator(&text).map_or((0, None), |(length, separator)| (length, Some(separator)));
    let is_all = js::length(&text) <= LINES;
    let lines = js::first(&text, LINES).get(told..).unwrap_or_default();
    let mut dialect = dialect_of(lines, is_all, &file.item.kind());
    if let Some(separator) = separator {
        separator.clone_into(&mut dialect.separator);
    }
    let before = usize::from(told > 0);
    let rows = first_rows(file, written, &dialect)?;
    let layout = layout_of(rows.get(before..).unwrap_or_default(), &dialect, before);
    let columns = layout.names.iter().zip(&layout.kinds).map(|(name, kind)| Column {
        name: name.clone(),
        type_name: kind.type_name().into(),
        affinity: kind.affinity(),
        collation: None,
    });
    let mut notes = Vec::new();
    if layout.titles > 0 {
        notes.push(say!("{n} lines above the table are left out", n = layout.titles));
    }
    if !layout.has_names {
        notes.push(say!(
            "The first line has no names, so the columns are called by their numbers"
        ));
    }
    Ok(Source {
        kind: if dialect.separator == "\t" { "TSV" } else { "CSV" }.into(),
        facts: vec![
            (say!("Separator"), Cell::text(name_of(&dialect.separator))),
            (say!("Encoding"), Cell::text(written.title())),
        ],
        tables: vec![Table::new(
            "",
            columns.collect(),
            Csv {
                written,
                dialect,
                kinds: layout.kinds,
                above: layout.above,
            },
        )],
        views: Vec::new(),
        notes,
    })
}

/// How long the line `sep=;` is that a file begins with, and the separator that it says.
fn told_separator(text: &str) -> Option<(usize, &str)> {
    let rest = text
        .get(4..)
        .filter(|_| text.get(..4).is_some_and(|begin| begin.eq_ignore_ascii_case("sep=")))?;
    let sign = rest
        .chars()
        .next()
        .filter(|sign| !letters::is_word(*sign) && !matches!(sign, '"' | '\''))?;
    let (separator, behind) = rest.split_at(sign.len_utf8());
    let end = behind.strip_prefix('\r').unwrap_or(behind).strip_prefix('\n')?;
    Some((text.len() - end.len(), separator))
}

/// The rows that tell what the columns are. There is more than one, however long they are.
fn first_rows(file: &Reading, written: Written, dialect: &Dialect) -> Done<Vec<Values>> {
    let mut records = Records::new(Texts::of(file, written), dialect.clone());
    let (mut rows, mut length) = (Vec::new(), 0);
    loop {
        let has_more = records.read(|values| {
            length += values
                .iter()
                .map(|value| value.as_ref().map_or(0, |value| value.len()) + 1)
                .sum::<usize>();
            rows.push(
                values
                    .iter()
                    .map(|value| value.as_ref().map(|value| value.clone().into_owned()))
                    .collect(),
            );
            Ok(())
        })?;
        if !has_more || (length >= ROWS && rows.len() > 1) {
            return Ok(rows);
        }
    }
}

fn name_of(separator: &str) -> String {
    match letters::trimmed(separator) {
        "" => say!("Tab"),
        ";" => say!("Semicolon"),
        "|" => say!("Vertical bar"),
        "," => say!("Comma"),
        _ => separator.to_owned(),
    }
}

fn value_in(row: &Values, column: usize) -> Option<&str> {
    row.get(column).and_then(Option::as_deref)
}

/// Finds the table in the first rows. Before them, there are some more that are no part of it.
fn layout_of(rows: &[Values], dialect: &Dialect, before: usize) -> Layout {
    let lengths: Vec<usize> = rows.iter().map(Vec::len).collect();
    let usual = usual_in(&lengths).length;
    let titles = if usual > 1 {
        rows.iter().position(|row| !is_title(row)).unwrap_or(0)
    } else {
        0
    };
    let nothing = Values::new();
    let (first, others) = rows
        .get(titles..)
        .and_then(<[Values]>::split_first)
        .unwrap_or((&nothing, &[]));
    let width = usual.max(first.len());
    let has_commas = dialect.separator == ";";
    let kinds_of = |some: &[&Values]| -> Vec<Kind> {
        (0..width)
            .map(|column| kind_of(some.iter().map(|row| value_in(row, column)), has_commas))
            .collect()
    };
    let others: Vec<&Values> = others.iter().collect();
    let kinds = kinds_of(&others);
    let has_names = is_head(first, &others, &kinds);
    // R begins each row with the row's own name, and has no name for that column.
    let shift = usize::from(first.len() + 1 == usual);
    let names: Vec<String> = (0..width)
        .map(|column| {
            let own = column
                .checked_sub(shift)
                .filter(|_| has_names)
                .and_then(|column| value_in(first, column));
            let name = own.map(letters::spaced);
            name.filter(|name| !name.is_empty()).unwrap_or_else(|| name_at(column))
        })
        .collect();
    let kinds = if has_names {
        kinds
    } else {
        kinds_of(&[&[first][..], &others].concat())
    };
    Layout {
        names: unique(&names),
        kinds,
        has_names,
        above: before + titles + usize::from(has_names),
        titles,
    }
}

/// A title above a table is a text in the first place of a row that has nothing else. Below it, there can be empty rows.
fn is_title(row: &Values) -> bool {
    let begins_as_number =
        value_in(row, 0).is_some_and(|first| first.starts_with(|sign: char| sign == '-' || sign.is_ascii_digit()));
    !begins_as_number && row.iter().skip(1).all(Option::is_none)
}

fn is_year(text: &str) -> bool {
    text.len() == 4
        && (text.starts_with("19") || text.starts_with("20"))
        && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether a row has the names of the columns. Then it looks other than what is below it.
fn is_head(first: &Values, others: &[&Values], kinds: &[Kind]) -> bool {
    let names: Vec<&str> = first.iter().filter_map(Option::as_deref).collect();
    if others.is_empty() {
        let is_number = |name: &str| {
            name.strip_prefix('-')
                .unwrap_or(name)
                .starts_with(|sign: char| sign.is_ascii_digit())
        };
        return !names.iter().any(|name| is_number(name));
    }
    let typed = kinds.iter().enumerate().filter(|(_, kind)| **kind != Kind::Text);
    let typed: Vec<(usize, &str, bool)> = typed
        .filter_map(|(column, kind)| {
            let name = value_in(first, column)?;
            Some((column, name, kind.has_look_of(letters::trimmed(name))))
        })
        .collect();
    if typed.iter().any(|(.., fits)| !fits) {
        return true;
    }
    if !typed.is_empty() {
        // Years can be names of columns with other numbers.
        let are_years = typed.len() > 1 && typed.iter().all(|(_, name, _)| is_year(name));
        let has_only_years = |row: &&Values| {
            typed
                .iter()
                .all(|(column, ..)| value_in(row, *column).is_some_and(is_year))
        };
        return are_years && !others.iter().all(has_only_years);
    }
    // Where all is text, nobody can know. But names differ, and no name stands below itself.
    let different: HashSet<&&str> = names.iter().collect();
    if names.is_empty() || different.len() < names.len() {
        return false;
    }
    let is_below = |column: usize| {
        let name = value_in(first, column);
        name.is_some() && others.iter().any(|row| value_in(row, column) == name)
    };
    !(0..first.len()).any(is_below)
}

impl Holds for Csv {
    fn rows(&self, file: &Reading, columns: &[usize]) -> Done<Rows> {
        let mut records = Records::new(Texts::of(file, self.written), self.dialect.clone());
        let wanted: Vec<(usize, Kind)> = columns
            .iter()
            .map(|column| (*column, self.kinds.get(*column).copied().unwrap_or(Kind::Text)))
            .collect();
        let (last, separator) = (self.kinds.len().saturating_sub(1), self.dialect.separator.clone());
        let mut above = self.above;
        let mut is_over = false;
        Ok(Box::new(move || {
            if is_over {
                return Ok(None);
            }
            let mut piece = Piece::new(wanted.len());
            let has_more = records.read(|values| {
                if above > 0 {
                    above -= 1;
                    return Ok(());
                }
                piece.push(wanted.iter().map(|(column, kind)| {
                    let value = if *column == last {
                        last_value(values, last, &separator)
                    } else {
                        values.get(*column).cloned().flatten()
                    };
                    value.map_or(Cell::Nothing, |value| kind.cell_of(&value))
                }));
                Ok(())
            })?;
            is_over = !has_more;
            Ok(Some(piece))
        }))
    }
}

/// The value of the last column. A separator that isn't in quotes, though it belongs to the text: the last column gets all
/// that is too much.
fn last_value<'a>(values: &[Value<'a>], last: usize, separator: &str) -> Value<'a> {
    let rest = values.get(last..).unwrap_or_default();
    if rest.iter().skip(1).all(Option::is_none) {
        return rest.first().cloned().flatten();
    }
    let all: Vec<&str> = rest.iter().map(|value| value.as_deref().unwrap_or_default()).collect();
    Some(Cow::Owned(all.join(separator)))
}
