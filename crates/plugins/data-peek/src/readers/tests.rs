//! Reads the files that the script was tested with, and some that other programs have made, and compares what is in them
//! with what the script has found there.

use super::open::open_source;
use super::text::json::Search;
use crate::data::blocks::Reading;
use crate::data::piece::Rows;
use crate::data::table::{Affinity, Collation, Table, View};
use crate::made::{Sample, done_with, files_in, lines_in, said_of};
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::unpack::Crc32;
use serde_json::{Value as Json, json};

const FILES: &[u8] = include_bytes!("../gold/readers/files.z");
const FOUND: &[u8] = include_bytes!("../gold/readers/found.z");

/// How many rows stand there, and how many letters of each.
const SHOWN: usize = 3;
const LONGEST: usize = 600;

/// How many rows there are, the sum of all, and the first of them.
fn rows_in(rows: Done<Rows>) -> Json {
    let (mut count, mut sum, mut first) = (0, Crc32::default(), Vec::new());
    let end = rows.and_then(|mut rows| {
        while let Some(piece) = rows.next()? {
            for row in piece.rows() {
                let line = row.iter().map(said_of).collect::<Json>().to_string();
                sum.add(line.as_bytes());
                sum.add(b"\n");
                if count < SHOWN {
                    let length = js::length(&line);
                    first.push(if length > LONGEST {
                        format!("{}… {length}", js::first(&line, LONGEST))
                    } else {
                        line
                    });
                }
                count += 1;
            }
        }
        Ok(())
    });
    let mut found = json!({ "count": count, "crc": format!("{:x}", sum.sum()), "first": first });
    if let Err(fault) = end {
        found["failed"] = json!(fault.to_string());
    }
    found
}

fn table_in(table: &Table, file: &Reading) -> Json {
    let columns = table.columns.iter().map(|column| {
        let affinity = match column.affinity {
            Affinity::None => "none",
            Affinity::Blob => "blob",
            Affinity::Text => "text",
            Affinity::Numeric => "numeric",
            Affinity::Integer => "integer",
            Affinity::Real => "real",
            Affinity::Boolean => "boolean",
            Affinity::Long => "long",
        };
        let collation = column.collation.map(|collation| match collation {
            Collation::Binary => "BINARY",
            Collation::NoCase => "NOCASE",
            Collation::RTrim => "RTRIM",
        });
        json!([column.name, column.type_name, affinity, collation])
    });
    let width = table.columns.len();
    let all: Vec<usize> = (0..width).collect();
    let some = if table.has_rowid {
        vec![width - 1, width, 0]
    } else {
        vec![width - 1, 0]
    };
    json!({
        "name": table.name,
        "columns": columns.collect::<Json>(),
        "count": table.count,
        "hasRowid": table.has_rowid,
        "hasSqlNumbers": table.has_sql_numbers,
        "isByColumns": table.is_by_columns,
        "all": rows_in(table.held.rows(file, &all)),
        "some": rows_in(table.held.rows(file, &some)),
        "none": rows_in(table.held.rows(file, &[])),
    })
}

fn found_in(file: &Sample) -> Json {
    let found = done_with(file, |item, home| {
        let file = Reading::new(item, home);
        let search = Search {
            most: 1_000_000,
            watch: &|_| Ok(()),
        };
        let source = open_source(&file, search)?;
        let facts = source
            .facts
            .iter()
            .map(|(name, value)| json!([name, said_of(value).as_str().and_then(|said| said.get(1..))]));
        Ok(json!({
            "kind": source.kind,
            "facts": facts.filter(|fact| fact[1] != "").collect::<Json>(),
            "notes": source.notes,
            "views": source.views.iter().map(View::name).collect::<Json>(),
            "tables": source.tables.iter().map(|table| table_in(table, &file)).collect::<Json>(),
        }))
    });
    found.unwrap_or_else(|fault| json!({ "failed": fault.to_string() }))
}

#[test]
fn every_file_has_in_it_what_the_script_has_found_there() {
    let (files, found) = (files_in(FILES), lines_in(FOUND));
    assert_eq!(files.len(), found.len());
    assert!(files.len() > 1_200);
    for (at, (file, wanted)) in files.iter().zip(&found).enumerate() {
        assert_eq!(found_in(file), *wanted, "file {at}: {}", file.about);
    }
}
