//! Opens a `SQLite` database: its tables, its views, and what the person should know of it.

pub mod pages;
pub mod records;
pub mod schema;
pub mod trees;

use crate::data::blocks::Reading;
use crate::data::piece::{Gives, Rows};
use crate::data::table::{Affinity, Holds, Source, Table, View};
use crate::data::values::Cell;
use crate::sql::likeness::is_same;
use crate::sql::mistake::Wrong;
use glint_plugin::fault::Done;
use glint_plugin::{letters, say};
use pages::Database;
use records::{Reads, Stored};
use schema::{Declared, DeclaredColumn, read_table, read_view};
use std::sync::Arc;

/// Opens such a file.
pub fn open_sqlite(file: &Reading) -> Done<Source> {
    let database = Database::open(file)?;
    let mut found = Found::default();
    if database.has_log {
        found.notes.push(say!(
            "While a program has this file open, its newest changes can stand in “{name}” and be missing here",
            name = format!("{}-wal", file.item.name)
        ));
    }
    // The table that has all others: their kind, name, first page and SQL. The third field is of no use.
    let columns = [0, 1, 3, 4].map(|field| Stored {
        field: Some(field),
        ..Stored::default()
    });
    let mut rows = Reads::new(file, database, 1, &columns, false);
    while let Some(piece) = rows.next()? {
        for row in piece.rows() {
            // Indexes and triggers aren't shown, and neither are the tables that SQLite makes for itself.
            let [kind, Cell::Text(name), root, Cell::Text(sql)] = row else {
                continue;
            };
            let is_own = name.get(..7).is_some_and(|begin| begin.eq_ignore_ascii_case("sqlite_"));
            if is_own {
                continue;
            }
            let kind = if let Cell::Text(kind) = kind { kind } else { "" };
            let root = if let Cell::Whole(root) = root {
                u64::try_from(*root).unwrap_or(0)
            } else {
                0
            };
            match found.add(database, kind, name, root, sql) {
                Ok(()) => {}
                Err(Wrong::Mistake(mistake)) => found.notes.push(say!(
                    "“{name}” can't be read. {reason}",
                    name = &**name,
                    reason = mistake.words
                )),
                Err(Wrong::Fault(fault)) => return Err(fault),
            }
        }
    }
    // What an extension keeps for its own use is the last that anybody looks for.
    let Found {
        mut tables,
        views,
        extensions,
        notes,
    } = found;
    let is_kept = |table: &Table| {
        let keeps = |name: &String| {
            table
                .name
                .strip_prefix(&**name)
                .is_some_and(|rest| rest.starts_with('_'))
        };
        extensions.iter().any(keeps)
    };
    tables.sort_by_key(is_kept);
    Ok(Source {
        kind: "SQLite".into(),
        tables,
        views,
        facts: Vec::new(),
        notes,
    })
}

/// What a database has in it.
#[derive(Default)]
struct Found {
    tables: Vec<Table>,
    views: Vec<View>,
    /// The names of the tables that an extension works out.
    extensions: Vec<String>,
    notes: Vec<String>,
}

impl Found {
    fn add(&mut self, database: Database, kind: &str, name: &str, root: u64, sql: &str) -> Result<(), Wrong> {
        if kind == "view" {
            let (question, columns) = read_view(sql)?;
            self.views.push(View::Asked {
                name: name.to_owned(),
                question,
                columns,
            });
        }
        if kind != "table" {
            return Ok(());
        }
        if let Some(extension) = extension_in(sql) {
            self.extensions.push(name.to_owned());
            self.notes.push(say!(
                "“{name}” isn't shown. SQLite needs its extension {extension} for it",
                name = name,
                extension = extension
            ));
            return Ok(());
        }
        let declared = read_table(sql)?;
        let held = table_of(database, name, root, &declared);
        if declared.columns.iter().any(|column| column.formula.is_some()) {
            let columns = declared
                .columns
                .into_iter()
                .map(|column| (column.column, column.formula));
            self.views.push(View::Formulated {
                name: name.to_owned(),
                columns: columns.collect(),
                held,
            });
        } else {
            self.tables.push(held);
        }
        Ok(())
    }
}

/// The extension that works out a table: `fts5` in `CREATE VIRTUAL TABLE notes USING fts5(text)`.
fn extension_in(sql: &str) -> Option<&str> {
    let word = |text: &'_ str, word: &str| -> Option<usize> {
        text.get(..word.len())
            .filter(|begin| begin.eq_ignore_ascii_case(word))
            .map(str::len)
    };
    let rest = sql.get(word(sql, "create")?..)?;
    let named = rest.trim_start_matches(letters::is_space);
    if named.len() == rest.len() {
        return None;
    }
    let rest = named.get(word(named, "virtual")?..)?;
    let mut rest = rest.strip_prefix(letters::is_space)?;
    loop {
        let at = rest.find(letters::is_space)?;
        rest = rest.get(at..)?.trim_start_matches(letters::is_space);
        let Some(length) = word(rest, "using") else { continue };
        let behind = rest.get(length..)?;
        let name = behind.trim_start_matches(letters::is_space);
        let end = name.find(|letter| !letters::is_word(letter)).unwrap_or(name.len());
        if name.len() < behind.len() && end > 0 {
            return name.get(..end);
        }
    }
}

/// The columns of a table that stand in the file, and where.
fn table_of(database: Database, name: &str, root: u64, declared: &Declared) -> Table {
    let Declared {
        columns,
        key,
        has_rowid,
    } = declared;
    let held: Vec<&DeclaredColumn> = columns.iter().filter(|column| column.formula.is_none()).collect();
    let named = |name: &str| held.iter().position(|column| is_same(&column.column.name, name));
    // Without a rowid, those of PRIMARY KEY come first in the file.
    let first = if *has_rowid { &[][..] } else { &key[..] };
    let mut in_file: Vec<usize> = Vec::with_capacity(held.len());
    for column in first.iter().filter_map(|name| named(name)).chain(0..held.len()) {
        if !in_file.contains(&column) {
            in_file.push(column);
        }
    }
    // The only column of a key that is an INTEGER is the number of the row by another name.
    let number = match &key[..] {
        [only] if *has_rowid => named(only).filter(|column| {
            held.get(*column)
                .is_some_and(|column| column.column.type_name.eq_ignore_ascii_case("integer") && !column.is_falling)
        }),
        _ => None,
    };
    let stored = held.iter().enumerate().map(|(place, column)| Stored {
        field: if number == Some(place) {
            None
        } else {
            in_file.iter().position(|own| *own == place)
        },
        is_real: column.column.affinity == Affinity::Real,
        preset: column.preset.clone(),
    });
    let stored = Sqlite {
        database,
        root,
        stored: stored.collect(),
        is_index: !has_rowid,
    };
    Table {
        name: name.to_owned(),
        columns: held.iter().map(|column| column.column.clone()).collect(),
        count: None,
        has_rowid: *has_rowid,
        has_sql_numbers: true,
        is_by_columns: false,
        held: Arc::new(stored),
    }
}

/// A table of a database.
struct Sqlite {
    database: Database,
    root: u64,
    stored: Vec<Stored>,
    is_index: bool,
}

impl Holds for Sqlite {
    fn rows(&self, file: &Reading, columns: &[usize]) -> Done<Rows> {
        // Behind the last column stands the number of the row.
        let stored: Vec<Stored> = columns
            .iter()
            .map(|column| self.stored.get(*column).cloned().unwrap_or_default())
            .collect();
        Ok(Box::new(Reads::new(
            file,
            self.database,
            self.root,
            &stored,
            self.is_index,
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_can_be_worked_out_by_an_extension() {
        for (sql, extension) in [
            ("CREATE VIRTUAL TABLE notes USING fts5(text)", Some("fts5")),
            ("create  virtual table \"using this\"\nusing  rtree (a)", Some("rtree")),
            ("CREATE TABLE virtual (using text)", None),
            ("CREATE VIRTUAL TABLE a USING", None),
            ("CREATE", None),
            ("", None),
        ] {
            assert_eq!(extension_in(sql), extension, "{sql}");
        }
    }
}
