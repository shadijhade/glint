//! CSV, TSV and JSON-lines files as the preview's tables: a slice of the file read and its columns' kinds
//! guessed, without external crates.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::{fsx, said};
use glint_model::english;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// What a column's cells read as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColumnKind {
    /// Cells that are all numbers.
    Number,
    /// Cells that are all `true` or `false`.
    Boolean,
    /// Any other cells.
    Text,
}

/// A column of a table.
#[derive(Clone, Debug)]
pub struct TableColumn {
    /// The column's name.
    pub name: String,
    /// What the column's cells read as.
    pub kind: ColumnKind,
}

/// A table read from the start of a file.
#[derive(Clone, Debug)]
pub struct TablePreview {
    /** "CSV", "TSV", "DSV", or "JSONL". */
    pub format: String,
    /// The delimiter, which is "TAB", the character, or `
    /// ` for JSON lines.
    pub delimiter: String,
    /// The columns, in order.
    pub columns: Vec<TableColumn>,
    /// The rows read, each with a cell per column.
    pub rows: Vec<Vec<String>>,
    /// The number of rows in `rows`.
    pub total_rows_sampled: usize,
    /// Whether the file goes on past what was read.
    pub truncated: bool,
    /// How long reading took, in milliseconds.
    pub elapsed_ms: f64,
}

/// Why a file can't be shown as a table.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file has no content.
    #[error("{}", said(english!("File is empty"), &[]))]
    Empty,
    /// No line of a JSON-lines file is a JSON object.
    #[error("{}", said(english!("None of its lines is a JSON object."), &[]))]
    NoObjects,
    /// The file couldn't be opened.
    #[error(transparent)]
    Open(#[from] fsx::Error),
    /// The file couldn't be read.
    #[error(transparent)]
    Read(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Reads the start of a delimited or JSON Lines file as a table, on a thread of the engine's.
///
/// # Errors
///
/// Any error from [`parse_tabular_file`], or from the task that runs it.
pub async fn inspect_tabular(path: PathBuf, max_bytes: usize) -> Result<TablePreview, Error> {
    spawn_blocking(move || parse_tabular_file(&path, max_bytes)).await?
}

fn parse_dsv_line(line: &str, delim: char) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    cur.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(c);
            }
        } else if c == '"' && cur.is_empty() {
            in_quotes = true;
        } else if c == delim {
            out.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    out.push(cur.trim().to_string());
    out
}

fn infer_column_kind(rows: &[Vec<String>], col_idx: usize) -> ColumnKind {
    let mut seen = 0usize;
    let mut all_num = true;
    let mut all_bool = true;
    for row in rows.iter().take(100) {
        let Some(val) = row.get(col_idx) else { continue };
        let trimmed = val.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") || trimmed.eq_ignore_ascii_case("na") {
            continue;
        }
        seen += 1;
        if trimmed.parse::<f64>().is_err() {
            all_num = false;
        }
        if !matches!(trimmed.to_ascii_lowercase().as_str(), "true" | "false") {
            all_bool = false;
        }
    }
    if seen == 0 {
        ColumnKind::Text
    } else if all_bool {
        ColumnKind::Boolean
    } else if all_num {
        ColumnKind::Number
    } else {
        ColumnKind::Text
    }
}

/// Reads the start of a delimited or JSON Lines file (at most `max_bytes`) as a table.
///
/// # Errors
///
/// When `path` can't be opened or read, holds no lines, or, as JSON Lines, no objects.
pub fn parse_tabular_file(path: &Path, max_bytes: usize) -> Result<TablePreview, Error> {
    let start = Instant::now();
    let limit = max_bytes.clamp(16 * 1024, 1024 * 1024);
    let file = File::open(path).map_err(fsx::Error::File)?;
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    let truncated = bytes.len() > limit;
    bytes.truncate(limit);

    let text = String::from_utf8_lossy(&bytes);
    // Excel's "CSV UTF-8" starts with a byte-order mark, which would end up in the first column's name.
    let text = text.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty())
        .collect();

    if lines.is_empty() {
        return Err(Error::Empty);
    }

    let has_extension = |wanted: &str| path.extension().is_some_and(|e| e.eq_ignore_ascii_case(wanted));
    let is_jsonl = has_extension("jsonl")
        || has_extension("ndjson")
        || (lines[0].trim_start().starts_with('{') && lines[0].trim_end().ends_with('}'));

    let mut preview = if is_jsonl {
        jsonl_preview(&lines, truncated)?
    } else {
        delimited_preview(&lines, has_extension("tsv"), truncated)
    };
    preview.elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;
    Ok(preview)
}

/// A table of the first objects of a JSON Lines file, one column per key.
///
/// # Errors
///
/// When none of the lines is a JSON object.
fn jsonl_preview(lines: &[&str], truncated: bool) -> Result<TablePreview, Error> {
    let mut col_names: Vec<String> = Vec::new();
    let mut parsed_objs: Vec<serde_json::Map<String, serde_json::Value>> = Vec::new();
    for line in lines.iter().take(300) {
        if let Ok(serde_json::Value::Object(map)) = serde_json::from_str::<serde_json::Value>(line) {
            for k in map.keys() {
                if !col_names.contains(k) && col_names.len() < 48 {
                    col_names.push(k.clone());
                }
            }
            parsed_objs.push(map);
        }
    }
    if col_names.is_empty() {
        return Err(Error::NoObjects);
    }
    let rows: Vec<Vec<String>> = parsed_objs
        .into_iter()
        .map(|map| {
            col_names
                .iter()
                .map(|k| match map.get(k) {
                    None | Some(serde_json::Value::Null) => String::new(),
                    Some(serde_json::Value::String(s)) => s.clone(),
                    Some(v) => v.to_string(),
                })
                .collect()
        })
        .collect();
    let columns = col_names
        .into_iter()
        .enumerate()
        .map(|(i, name)| TableColumn {
            name,
            kind: infer_column_kind(&rows, i),
        })
        .collect();
    let total_rows_sampled = rows.len();
    Ok(TablePreview {
        format: "JSONL".into(),
        delimiter: "\\n".into(),
        columns,
        rows,
        total_rows_sampled,
        truncated,
        elapsed_ms: 0.0,
    })
}

/// A table of a delimited file, split at the first line's most frequent delimiter (a tab for `.tsv`).
fn delimited_preview(lines: &[&str], tsv: bool, truncated: bool) -> TablePreview {
    // Auto-detect delimiter from the first line (preferring \t for .tsv, otherwise most frequent of `,`, `\t`, `;`,
    // `|`).
    let first = lines[0];
    let delim = if tsv || first.contains('\t') {
        '\t'
    } else {
        [',', ';', '|']
            .into_iter()
            .max_by_key(|&d| first.chars().filter(|&c| c == d).count())
            .unwrap_or(',')
    };

    let raw_headers = parse_dsv_line(first, delim);
    let col_count = raw_headers.len().clamp(1, 64);
    let body_lines = if truncated && lines.len() > 2 {
        &lines[1..lines.len() - 1]
    } else {
        &lines[1..]
    };
    let rows: Vec<Vec<String>> = body_lines
        .iter()
        .take(400)
        .map(|l| {
            let mut r = parse_dsv_line(l, delim);
            r.resize(col_count, String::new());
            r
        })
        .collect();

    let columns: Vec<TableColumn> = raw_headers
        .into_iter()
        .take(col_count)
        .enumerate()
        .map(|(i, name)| TableColumn {
            name: if name.is_empty() {
                format!("col_{}", i + 1)
            } else {
                name
            },
            kind: infer_column_kind(&rows, i),
        })
        .collect();

    let total_rows_sampled = rows.len();
    TablePreview {
        format: if delim == '\t' { "TSV".into() } else { "CSV".into() },
        delimiter: if delim == '\t' { "TAB".into() } else { delim.to_string() },
        columns,
        rows,
        total_rows_sampled,
        truncated,
        elapsed_ms: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_csv_and_infers_column_types() {
        let dir = std::env::temp_dir().join(format!("glint-data-lens-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let csv = dir.join("metrics.csv");
        std::fs::write(&csv, "service,latency_ms,healthy\nindex,4.8,true\nrg,12.1,false\n").unwrap();

        let preview = parse_tabular_file(&csv, 65536).unwrap();
        assert_eq!(preview.format, "CSV");
        assert_eq!(preview.columns.len(), 3);
        assert_eq!(preview.columns[0].kind, ColumnKind::Text);
        assert_eq!(preview.columns[1].kind, ColumnKind::Number);
        assert_eq!(preview.columns[2].kind, ColumnKind::Boolean);
        assert_eq!(preview.rows.len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Why a file can't be shown as a table is said in the interface's language.
    #[test]
    fn why_a_file_is_not_a_table_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [Error::Empty, Error::NoObjects].map(|error| error.to_string())
        });
        for text in said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
    }
}
