//! Reads the statements that made a database's tables and views. `SQLite` keeps them as they were written.

use crate::data::table::{Affinity, Collation, Column};
use crate::data::values::Cell;
use crate::sql::cursor::Cursor;
use crate::sql::expressions::{collation_by, read_unary};
use crate::sql::mistake::{Read, Understood, Wrong};
use crate::sql::numbers::{Number, affinity_of, cast, kept, number_of};
use crate::sql::syntax::{Expression, Kind, Sign};
use crate::sql::tokens;
use glint_plugin::letters;

/// What a statement says of a table.
#[derive(Debug, Clone, PartialEq)]
pub struct Declared {
    /// Its columns.
    pub columns: Vec<DeclaredColumn>,
    /// The names of the columns in PRIMARY KEY.
    pub key: Vec<String>,
    /// Whether its rows have numbers.
    pub has_rowid: bool,
}

/// What a statement says of a column.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct DeclaredColumn {
    /// The column.
    pub column: Column,
    /// Its value in rows that were written before there was the column.
    pub preset: Cell,
    /// Whether PRIMARY KEY stands behind it, or even PRIMARY KEY DESC.
    pub is_key: bool,
    /// See `is_key`.
    pub is_falling: bool,
    /// What its values are worked out by, if they don't stand in the file.
    pub formula: Option<String>,
}

/// The words behind the name and the type of a column.
const CONSTRAINTS: [&str; 11] = [
    "CONSTRAINT",
    "PRIMARY",
    "NOT",
    "NULL",
    "UNIQUE",
    "CHECK",
    "DEFAULT",
    "COLLATE",
    "REFERENCES",
    "GENERATED",
    "AS",
];

/// The words that begin a rule for the whole table.
const RULES: [&str; 5] = ["CONSTRAINT", "PRIMARY", "UNIQUE", "CHECK", "FOREIGN"];

/// What `CREATE TABLE name (…)` says.
pub fn read_table(sql: &str) -> Understood<Declared> {
    let mut cursor = Cursor::over(sql)?;
    while !cursor.is("(") && cursor.kind() != tokens::Kind::End {
        cursor.take();
    }
    let mut columns: Vec<DeclaredColumn> = Vec::new();
    let mut key = Vec::new();
    let mut wrong = None;
    cursor.inside(|cursor| {
        cursor.list(|cursor| {
            if !RULES.iter().any(|rule| cursor.is(rule)) {
                match read_column(cursor) {
                    Ok(column) => columns.push(column),
                    Err(Wrong::Mistake(mistake)) => return Err(mistake),
                    Err(fault) => wrong = Some(fault),
                }
            }
            // Rules can follow one another without a comma.
            while !is_end_of_part(cursor) {
                if cursor.takes_all(&["PRIMARY", "KEY"]) {
                    key = cursor.inside(|cursor| cursor.list(|cursor| Ok(read_key_column(cursor))))?;
                } else {
                    skip(cursor)?;
                }
            }
            Ok(())
        })
    })?;
    if let Some(wrong) = wrong {
        return Err(wrong);
    }
    let (mut has_rowid, mut is_strict) = (true, false);
    while cursor.kind() != tokens::Kind::End {
        if cursor.takes_all(&["WITHOUT", "ROWID"]) {
            has_rowid = false;
        } else if cursor.takes("STRICT") {
            is_strict = true;
        } else {
            cursor.take();
        }
    }
    for DeclaredColumn { column, preset, .. } in &mut columns {
        // A strict table keeps every value of ANY as it is.
        let is_any = is_strict && column.type_name.eq_ignore_ascii_case("any");
        column.affinity = if is_any {
            Affinity::Blob
        } else {
            affinity_of(&column.type_name)
        };
        *preset = kept(preset, column.affinity)?;
    }
    let in_place: Vec<String> = columns
        .iter()
        .filter(|column| column.is_key)
        .map(|column| column.column.name.clone())
        .collect();
    Ok(Declared {
        columns,
        key: if in_place.is_empty() { key } else { in_place },
        has_rowid,
    })
}

/// The question and the columns of `CREATE VIEW name (…) AS SELECT …`.
pub fn read_view(sql: &str) -> Read<(String, Option<Vec<String>>)> {
    let mut cursor = Cursor::over(sql)?;
    while !cursor.is("(") && !cursor.is("AS") && cursor.kind() != tokens::Kind::End {
        cursor.take();
    }
    let columns = if cursor.is("(") {
        Some(cursor.inside(|cursor| cursor.list(|cursor| Ok(cursor.take().text)))?)
    } else {
        None
    };
    cursor.expects("AS")?;
    Ok((sql.get(cursor.at()..).unwrap_or_default().to_owned(), columns))
}

fn read_column(cursor: &mut Cursor<'_>) -> Understood<DeclaredColumn> {
    let name = cursor.take().text;
    let type_name = read_type(cursor)?;
    let affinity = affinity_of(&type_name);
    let mut found = DeclaredColumn {
        column: Column {
            name,
            type_name,
            affinity,
            collation: Some(Collation::Binary),
        },
        ..DeclaredColumn::default()
    };
    while !is_end_of_part(cursor) {
        if cursor.takes_all(&["PRIMARY", "KEY"]) {
            found.is_key = true;
            found.is_falling = cursor.takes("DESC");
        } else if cursor.takes("COLLATE") {
            // What programs add to the three collations that SQLite has isn't in the file.
            found.column.collation = Some(collation_by(&cursor.take().text.to_uppercase()).unwrap_or_default());
        } else if cursor.takes("DEFAULT") {
            found.preset = read_preset(cursor, affinity)?;
        } else if cursor.takes("AS") {
            let at = cursor.at();
            skip(cursor)?;
            let written = cursor.text_from(at).to_owned();
            found.formula = (!cursor.takes("STORED")).then_some(written);
        } else {
            skip(cursor)?;
        }
    }
    Ok(found)
}

/// The type of a column: any words, and maybe a length in brackets. Behind one in quotes, nothing counts.
fn read_type(cursor: &mut Cursor<'_>) -> Read<String> {
    let first = cursor.peek().clone();
    let mut type_name = "";
    while !is_end_of_part(cursor) && !CONSTRAINTS.iter().any(|word| cursor.is(word)) {
        skip(cursor)?;
        type_name = cursor.text_from(first.at);
    }
    let is_quoted = matches!(first.kind, tokens::Kind::Name | tokens::Kind::Text);
    Ok(if is_quoted { first.text } else { type_name.to_owned() })
}

/// What stands behind DEFAULT, if that is a value, which can be in brackets.
fn read_preset(cursor: &mut Cursor<'_>, affinity: Affinity) -> Understood<Cell> {
    if !cursor.is("(") {
        return preset_from(cursor, affinity);
    }
    let at = cursor.at();
    skip(cursor)?;
    let inside = Cursor::over(cursor.text_from(at)).map_err(Wrong::from);
    match inside.and_then(|mut inside| preset_from(&mut inside, affinity)) {
        // SQLite adds a column with such a default only while a table is empty, so that no row is without it.
        Err(Wrong::Mistake(_)) => Ok(Cell::Nothing),
        other => other,
    }
}

fn preset_from(cursor: &mut Cursor<'_>, affinity: Affinity) -> Understood<Cell> {
    let at = cursor.at();
    let value = constant_of(&read_unary(cursor)?)?;
    if affinity != Affinity::Text || !matches!(value, Cell::Real(_)) {
        return Ok(value);
    }
    // As a text, such a number keeps all that was written, as in 1.10.
    Ok(written_number(cursor.text_from(at)).map_or(value, Cell::text))
}

/// A number with its sign, which can be in brackets.
fn written_number(text: &str) -> Option<String> {
    let text = text.trim_start_matches(|letter| letters::is_space(letter) || matches!(letter, '(' | '+'));
    let (sign, text) = match text.strip_prefix('-') {
        Some(rest) => (
            "-",
            rest.trim_start_matches(|letter| letters::is_space(letter) || letter == '('),
        ),
        None => ("", text),
    };
    if !text.starts_with(|first: char| first == '.' || first.is_ascii_digit()) {
        return None;
    }
    let mut end = text
        .find(|letter| !letters::is_word(letter) && letter != '.')
        .unwrap_or(text.len());
    let (number, rest) = text.split_at(end);
    if number.ends_with(['e', 'E'])
        && let Some(power) = rest.strip_prefix(['+', '-'])
    {
        let digits = power.bytes().take_while(u8::is_ascii_digit).count();
        end += if digits > 0 { digits + 1 } else { 0 };
    }
    Some(format!("{sign}{}", text.get(..end)?.replace('_', "")))
}

/// A column in `PRIMARY KEY (a, b COLLATE NOCASE DESC)`.
fn read_key_column(cursor: &mut Cursor<'_>) -> String {
    let name = cursor.take().text;
    while !is_end_of_part(cursor) {
        cursor.take();
    }
    name
}

fn is_end_of_part(cursor: &Cursor<'_>) -> bool {
    cursor.is(",") || cursor.is(")") || cursor.kind() == tokens::Kind::End
}

/// Goes past a token, or past all that stands in brackets.
fn skip(cursor: &mut Cursor<'_>) -> Read {
    if !cursor.is("(") {
        cursor.take();
        return Ok(());
    }
    cursor.inside(|cursor| {
        while !cursor.is(")") && cursor.kind() != tokens::Kind::End {
            skip(cursor)?;
        }
        Ok(())
    })
}

/// The value of what stands behind DEFAULT. A word without quotes is a text there.
fn constant_of(expression: &Expression) -> Understood<Cell> {
    Ok(match &expression.kind {
        Kind::Value { value, .. } => value.clone(),
        Kind::Column(column) => Cell::text(&*column.name),
        Kind::Cast(of, to) => cast(&constant_of(of)?, affinity_of(to))?,
        Kind::Signed(sign, of) => match constant_of(of)? {
            value if value.is_nothing() || *sign != Sign::Minus => value,
            value => match number_of(&value)? {
                Number::Whole(number) => Number::Whole(-number).cell(),
                Number::Real(number) => Cell::Real(-number),
            },
        },
        _ => Cell::Nothing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(sql: &str) -> Declared {
        read_table(sql).unwrap_or_else(|wrong| panic!("{sql}: {wrong:?}"))
    }

    #[test]
    fn a_statement_says_what_the_columns_are() {
        let table = read(
            "CREATE TABLE \"a (b\" (id INTEGER PRIMARY KEY, \"two words\" VARCHAR(20) COLLATE nocase NOT NULL, n DECIMAL(10, 2) DEFAULT 1.10, \
             t text DEFAULT (1.10), u TEXT DEFAULT -1.5e+3, d DEFAULT 'x', e DEFAULT (random()), f GENERATED ALWAYS AS (n * 2), \
             g INT AS (n) STORED, CHECK (n > 0), UNIQUE (n))",
        );
        let columns: Vec<(&str, &str, Affinity)> = table
            .columns
            .iter()
            .map(|one| (&*one.column.name, &*one.column.type_name, one.column.affinity))
            .collect();
        assert_eq!(
            columns,
            [
                ("id", "INTEGER", Affinity::Integer),
                ("two words", "VARCHAR(20)", Affinity::Text),
                ("n", "DECIMAL(10, 2)", Affinity::Numeric),
                ("t", "text", Affinity::Text),
                ("u", "TEXT", Affinity::Text),
                ("d", "", Affinity::Blob),
                ("e", "", Affinity::Blob),
                ("f", "", Affinity::Blob),
                ("g", "INT", Affinity::Integer),
            ]
        );
        let presets: Vec<Cell> = table
            .columns
            .iter()
            .skip(2)
            .take(5)
            .map(|column| column.preset.clone())
            .collect();
        assert_eq!(
            presets,
            [
                Cell::Real(1.1),
                Cell::text("1.10"),
                Cell::text("-1.5e+3"),
                Cell::text("x"),
                Cell::Nothing
            ]
        );
        assert_eq!(table.columns[1].column.collation, Some(Collation::NoCase));
        let formulas: Vec<Option<&str>> = table
            .columns
            .iter()
            .skip(7)
            .map(|column| column.formula.as_deref())
            .collect();
        assert_eq!(formulas, [Some("(n * 2)"), None]);
        assert_eq!((&*table.key, table.has_rowid), (&["id".to_owned()][..], true));
    }

    #[test]
    fn a_key_can_stand_behind_the_columns() {
        let table = read("create table t (a, b any, primary key (b collate nocase desc, a)) strict, without rowid");
        assert_eq!(
            (&*table.key, table.has_rowid),
            (&["b".to_owned(), "a".to_owned()][..], false)
        );
        assert_eq!(table.columns[1].column.affinity, Affinity::Blob);
        assert!(read("CREATE TABLE t (a INTEGER PRIMARY KEY DESC)").columns[0].is_falling);
        assert!(read_table("CREATE TABLE t (a INTEGER").is_err() && read_table("CREATE TABLE t").is_err());
    }

    #[test]
    fn a_view_has_a_question_and_perhaps_columns() {
        assert_eq!(
            read_view("CREATE VIEW v AS SELECT 1 AS a"),
            Ok(("SELECT 1 AS a".into(), None))
        );
        let columns = Some(vec!["a".to_owned(), "b c".to_owned()]);
        assert_eq!(
            read_view("create view v (a, \"b c\") as\nselect 1, 2"),
            Ok(("select 1, 2".into(), columns))
        );
        assert!(read_view("CREATE VIEW v").is_err());
    }
}
