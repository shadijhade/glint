//! Asks the questions that the script was tested with, and some made by chance, and compares the answers with those that
//! the script has given.

use super::ask::{Answer, Asked, answer_to};
use super::mistake::{Understood, Wrong};
use super::plan::Watch;
use crate::data::blocks::Reading;
use crate::data::piece::{Piece, Rows};
use crate::data::table::{Affinity, Collation, Column, Holds, Source, Table};
use crate::data::values::Cell;
use crate::made::{Sample, done_with, lines_in, said_of};
use glint_plugin::fault::Done;
use glint_plugin::js;
use serde_json::{Value as Json, json};
use std::rc::Rc;
use std::sync::Arc;

const TABLES: &[u8] = include_bytes!("../gold/sql/tables.z");
const QUESTIONS: &[u8] = include_bytes!("../gold/sql/questions.z");

/// The one of them whose answer goes by this PC's time zone. `dates` has a test of its own for that.
const BY_THE_ZONE: &str = "SELECT date('2007-05-19', 'utc') AS a";

/// So many rows of a table come at once: there are always some after the others.
const AT_ONCE: usize = 2;

/// The rows of a table of a sample. Behind its columns each has its number.
struct Held(Vec<Vec<Cell>>);

impl Holds for Held {
    fn rows(&self, _: &Reading, columns: &[usize]) -> Done<Rows> {
        let pieces = self.0.chunks(AT_ONCE).enumerate().map(|(at, rows)| {
            let mut piece = Piece::new(columns.len());
            for (place, row) in rows.iter().enumerate() {
                let number = i64::try_from(at * AT_ONCE + place + 1).unwrap_or(0);
                piece.push(
                    columns
                        .iter()
                        .map(|column| row.get(*column).cloned().unwrap_or(Cell::Whole(number))),
                );
            }
            piece
        });
        let mut pieces = pieces.collect::<Vec<_>>().into_iter();
        Ok(Box::new(move || Ok(pieces.next())))
    }
}

/// The value that [`said_of`] says so.
fn cell_of(said: &Json) -> Cell {
    let Some(text) = said.as_str() else {
        return said.as_bool().map_or(Cell::Nothing, Cell::Bool);
    };
    let (kind, rest) = text.split_at(1);
    match kind {
        "i" => rest.parse().map_or_else(|_| Cell::Long(rest.into()), Cell::Whole),
        "r" => Cell::Real(js::number(rest)),
        "t" => Cell::text(rest),
        "j" => Cell::Json(rest.into()),
        "d" => Cell::Decimal(rest.into()),
        _ => Cell::Bytes(crate::data::bytes::bytes_from_hex(rest).unwrap_or_default().into()),
    }
}

const AFFINITIES: [(&str, Affinity); 8] = [
    ("none", Affinity::None),
    ("blob", Affinity::Blob),
    ("text", Affinity::Text),
    ("numeric", Affinity::Numeric),
    ("integer", Affinity::Integer),
    ("real", Affinity::Real),
    ("boolean", Affinity::Boolean),
    ("long", Affinity::Long),
];

const COLLATIONS: [(&str, Collation); 3] = [
    ("BINARY", Collation::Binary),
    ("NOCASE", Collation::NoCase),
    ("RTRIM", Collation::RTrim),
];

fn column_of(said: &Json) -> Column {
    let text = |at: usize| said[at].as_str().unwrap_or_default();
    let affinity = AFFINITIES
        .iter()
        .find(|(name, _)| *name == text(2))
        .expect("there is one");
    Column {
        name: text(0).into(),
        type_name: text(1).into(),
        affinity: affinity.1,
        collation: COLLATIONS
            .iter()
            .find(|(name, _)| *name == text(3))
            .map(|(_, collation)| *collation),
    }
}

fn said_of_column(column: &Column) -> Json {
    let affinity = AFFINITIES
        .iter()
        .find(|(_, affinity)| *affinity == column.affinity)
        .map(|(name, _)| *name);
    let collation = COLLATIONS
        .iter()
        .find(|(_, collation)| Some(*collation) == column.collation)
        .map(|(name, _)| *name);
    json!([column.name, column.type_name, affinity, collation])
}

fn source_of(said: &Json) -> Arc<Source> {
    let list = |said: &Json| said.as_array().cloned().unwrap_or_default();
    let tables = list(said).into_iter().map(|table| Table {
        has_rowid: table["hasRowid"] == true,
        has_sql_numbers: table["hasSqlNumbers"] == true,
        ..Table::new(
            table["name"].as_str().unwrap_or_default(),
            list(&table["columns"]).iter().map(column_of).collect(),
            Held(
                list(&table["rows"])
                    .iter()
                    .map(|row| list(row).iter().map(cell_of).collect())
                    .collect(),
            ),
        )
    });
    Arc::new(Source {
        kind: String::new(),
        tables: tables.collect(),
        views: Vec::new(),
        facts: Vec::new(),
        notes: Vec::new(),
    })
}

/// The columns of an answer and its rows.
fn told(question: &str, asked: &[Rc<Asked>], watch: &Watch) -> Understood<(Json, Json)> {
    let Answer { columns, mut rows } = answer_to(question, asked, watch)?;
    let mut all = Vec::new();
    while let Some(piece) = rows.next()? {
        all.extend(piece.rows().map(|row| row.iter().map(said_of).collect::<Json>()));
    }
    Ok((columns.iter().map(said_of_column).collect(), all.into()))
}

/// The answer to a question as the samples have it.
fn answered(question: &str, source: &Arc<Source>, file: Reading) -> Json {
    let asked = Asked {
        name: "shop".into(),
        source: Arc::clone(source),
        file,
    };
    match told(question, &[Rc::new(asked)], &(Rc::new(|_| Ok(())) as Watch)) {
        Ok((columns, rows)) => json!({ "columns": columns, "rows": rows }),
        Err(Wrong::Mistake(mistake)) => {
            json!({ "failed": mistake.words, "at": js::length(question.get(..mistake.at).unwrap_or(question)) })
        }
        Err(Wrong::Fault(fault)) => json!({ "failed": fault.to_string() }),
    }
}

/// Whether two answers are the same. The rows may come in another order where the question doesn't say one.
fn is_same(question: &str, one: &Json, other: &Json) -> bool {
    let sorted = |answer: &Json| {
        let mut rows: Vec<String> = answer["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(Json::to_string)
            .collect();
        rows.sort_unstable();
        rows
    };
    one == other
        || (!question.contains("LIMIT")
            && one["columns"] == other["columns"]
            && sorted(one) == sorted(other)
            && one["failed"] == other["failed"])
}

#[test]
fn every_question_has_the_answer_that_the_script_has_given() {
    let file = Sample {
        about: json!({ "name": "a.db", "region": "en-US", "decimal": "." }),
        bytes: vec![0],
    };
    let found = done_with(&file, |item, home| {
        let sources: Vec<Arc<Source>> = lines_in(TABLES).iter().map(source_of).collect();
        let (mut different, mut count) = (Vec::new(), 0);
        for wanted in lines_in(QUESTIONS) {
            let question = wanted["question"].as_str().unwrap_or_default();
            if question == BY_THE_ZONE {
                continue;
            }
            let source = wanted["tables"]
                .as_u64()
                .and_then(|at| sources.get(usize::try_from(at).ok()?))
                .expect("it is there");
            let is = answered(question, source, Reading::new(item, home));
            // One can fail only once its rows are read. The script has said the columns by then.
            let keys = if wanted["failed"].is_null() {
                ["columns", "rows"]
            } else {
                ["failed", "at"]
            };
            let keys = keys.into_iter().filter(|key| !wanted[*key].is_null());
            let only: Json = keys
                .map(|key| (key.to_owned(), wanted[key].clone()))
                .collect::<serde_json::Map<_, _>>()
                .into();
            if !is_same(question, &is, &only) {
                different.push(format!("{question}\n  script  {only}\n  program {is}"));
            }
            count += 1;
        }
        Ok((different, count))
    });
    let (different, count) = found.expect("nothing stops it");
    assert!(count > 1_800);
    assert!(
        different.is_empty(),
        "{} of {count} are different:\n{}",
        different.len(),
        different.join("\n")
    );
}
