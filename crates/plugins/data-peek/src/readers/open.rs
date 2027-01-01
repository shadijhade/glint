//! Opens any file that has tables in it, and says of others what is wrong with them.

use super::arrow::open_arrow;
use super::parquet::open_parquet;
use super::sqlite::open_sqlite;
use super::text::csv::open_csv;
use super::text::json::{Search, open_json};
use crate::data::blocks::Reading;
use crate::data::bytes::is_no_text;
use crate::data::names::short_name;
use crate::data::table::Source;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;

/// How many bytes tell what kind of file it is, and whether it can be one that is encrypted.
const HEAD: u64 = 4096;

/// Opens a file. If it has a single table without a name, that is called as the file is.
pub fn open_source(file: &Reading, search: Search<'_>) -> Done<Source> {
    open_as(file, search, &short_name(file.item.stem()))
}

/// The same with another name for such a table.
pub fn open_as(file: &Reading, search: Search<'_>, name: &str) -> Done<Source> {
    if file.size() == 0 {
        return Err(Fault::said(say!("There is nothing in this file")));
    }
    let head = file.part(0, file.size().min(HEAD))?;
    let mut source = match kind_of(&file.item.kind(), &head)? {
        Kind::Sqlite => open_sqlite(file),
        Kind::Parquet => open_parquet(file),
        Kind::Arrow => open_arrow(file),
        Kind::Csv => open_csv(file),
        Kind::Json => open_json(file, search),
    }?;
    source.tables.retain(|table| !table.columns.is_empty());
    if source.tables.is_empty() && source.views.is_empty() {
        // A note says why something in it isn't shown.
        let why = source.notes.pop();
        return Err(Fault::said(why.unwrap_or_else(|| say!("There are no tables in it"))));
    }
    for table in source.tables.iter_mut().filter(|table| table.name.is_empty()) {
        name.clone_into(&mut table.name);
    }
    Ok(source)
}

/// The kinds of files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Sqlite,
    Parquet,
    Arrow,
    Csv,
    Json,
}

/// What is in the file goes before what it is called, as people rename files. Its name ends in the type `named`.
fn kind_of(named: &str, head: &[u8]) -> Done<Kind> {
    if head.starts_with(b"SQLite format 3\0") {
        return Ok(Kind::Sqlite);
    }
    // The first column of a text can be called PARENT. In Parquet and Arrow files, bytes that no text has follow.
    let has_text = !head.iter().take(16).any(|byte| is_no_text(char::from(*byte)));
    let is_text = has_text && matches!(named, "csv" | "tsv" | "json" | "jsonl" | "ndjson");
    if !is_text && (head.starts_with(b"PAR1") || head.starts_with(b"PARE")) {
        return Ok(Kind::Parquet);
    }
    // A stream begins with a mark of four bytes, or with the length of its first message in older ones.
    let is_stream = head.len() > 8 && head.starts_with(&[0xff; 4]);
    if is_stream || (!is_text && (head.starts_with(b"ARROW1") || head.starts_with(b"FEA1"))) {
        return Ok(Kind::Arrow);
    }
    match named {
        "csv" | "tsv" => Ok(Kind::Csv),
        "jsonl" | "ndjson" | "json" => Ok(Kind::Json),
        "parquet" => Err(Fault::said(say!("This is no {kind} file", kind = "Parquet"))),
        "arrow" | "feather" | "ipc" => Ok(Kind::Arrow),
        _ if is_random(head) => Err(Fault::said(say!(
            "This SQLite database is encrypted, or it is something else"
        ))),
        _ => Err(Fault::said(say!("This is no SQLite database"))),
    }
}

/// Whether every byte comes about as often as the others. Such a beginning is encrypted, or packed.
fn is_random(bytes: &[u8]) -> bool {
    let mut seen = [false; 256];
    for byte in bytes {
        seen[usize::from(*byte)] = true;
    }
    seen.iter().filter(|is_seen| **is_seen).count() > 240
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_in_a_file_goes_before_its_name() {
        for (named, head, kind) in [
            ("csv", &b"SQLite format 3\0"[..], Kind::Sqlite),
            ("csv", b"PARENT,CHILD\n1,2\n", Kind::Csv),
            ("csv", b"PAR1\x15\x04\x15\x10\x15\x14", Kind::Parquet),
            ("db", b"ARROW1\0\0", Kind::Arrow),
            ("db", b"\xff\xff\xff\xff\x10\0\0\0\0", Kind::Arrow),
            ("json", b"{}", Kind::Json),
            ("feather", b"?", Kind::Arrow),
        ] {
            assert_eq!(kind_of(named, head), Ok(kind), "{named}");
        }
        let all: Vec<u8> = (0..=255).collect();
        let why = |named: &str, head: &[u8]| {
            kind_of(named, head)
                .err()
                .map(|fault| fault.to_string())
                .unwrap_or_default()
        };
        assert!(why("db", &all).contains("encrypted") && why("db", b"text").contains("no SQLite database"));
        assert!(why("parquet", b"text").contains("Parquet"));
    }
}
