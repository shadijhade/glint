//! Writes tables as texts that other programs read.

use super::bytes::hex_of;
use super::json::{write_json, write_text};
use super::names::unique;
use super::numbers::write_digits;
use super::piece::Rows;
use super::table::Column;
use super::values::{Cell, Row};
use glint_plugin::fault::Done;
use glint_plugin::{letters, now};
use std::fmt::Write as _;

/// What a table can be written as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Values with commas between them.
    Csv,
    /// The same as Excel reads it in the person's region.
    Excel,
    /// An array with an object for each row.
    Json,
    /// Each row is JSON on a line of its own.
    JsonLines,
    /// Values with tabs between them.
    Tsv,
}

impl Format {
    /// All of them.
    pub const ALL: [Self; 5] = [Self::Csv, Self::Excel, Self::Json, Self::JsonLines, Self::Tsv];

    /// What it is called where agents ask for it, and in what the plugin stores.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Excel => "excel",
            Self::Json => "json",
            Self::JsonLines => "jsonl",
            Self::Tsv => "tsv",
        }
    }

    /// The one with this name.
    #[must_use]
    pub fn by_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|format| format.name() == name)
    }

    /// What the name of such a file ends in.
    #[must_use]
    pub const fn ending(self) -> &'static str {
        match self {
            Self::Excel => "csv",
            other => other.name(),
        }
    }
}

/// A table as a text, in the pieces in which its rows come.
pub struct Written {
    rows: Rows,
    way: Way,
    /// What stands before the first row: the names of the columns.
    head: Option<String>,
}

/// How each row is written.
enum Way {
    Lines(Signs),
    Objects {
        keys: Vec<String>,
        is_array: bool,
        has_any: bool,
        is_over: bool,
    },
}

/// What stands between values, and before the decimals of a number.
struct Signs {
    separator: char,
    decimal: String,
}

impl Written {
    /// Begins to write rows with these columns.
    #[must_use]
    pub fn new(format: Format, columns: &[Column], rows: Rows) -> Self {
        let names: Vec<&str> = columns.iter().map(|column| &*column.name).collect();
        let lines = |mark: &str, separator: char, decimal: String| {
            let signs = Signs { separator, decimal };
            let mut head = mark.to_owned();
            for (place, name) in names.iter().enumerate() {
                if place > 0 {
                    head.push(separator);
                }
                signs.write_text(&mut head, name);
            }
            head.push_str("\r\n");
            (Way::Lines(signs), Some(head))
        };
        let objects = |is_array: bool| {
            let keys = unique(&names).into_iter().map(|name| {
                let mut key = String::new();
                write_text(&mut key, &name);
                key.push(':');
                key
            });
            let way = Way::Objects {
                keys: keys.collect(),
                is_array,
                has_any: false,
                is_over: false,
            };
            (way, None)
        };
        let (way, head) = match format {
            Format::Csv => lines("", ',', ".".into()),
            Format::Tsv => lines("", '\t', ".".into()),
            // Without the mark, Excel takes the text for one in an old encoding. What stands between the values and before
            // the decimals has to be what the region has.
            Format::Excel => {
                let decimal = now::app().decimal.clone();
                lines("\u{feff}", if decimal == "," { ';' } else { ',' }, decimal)
            }
            Format::Json => objects(true),
            Format::JsonLines => objects(false),
        };
        Self { rows, way, head }
    }

    /// The next part of the text, until there is none. It can be empty.
    ///
    /// # Errors
    ///
    /// When there are no more rows, though there could be.
    pub fn part(&mut self) -> Done<Option<String>> {
        if let Some(head) = self.head.take() {
            return Ok(Some(head));
        }
        let piece = self.rows.next()?;
        match &mut self.way {
            Way::Lines(signs) => Ok(piece.map(|piece| {
                let mut text = String::new();
                for row in piece.rows() {
                    signs.write_row(&mut text, row);
                }
                text
            })),
            Way::Objects {
                keys, is_array: false, ..
            } => Ok(piece.map(|piece| {
                let mut text = String::new();
                for row in piece.rows() {
                    write_object(&mut text, keys, row);
                    text.push('\n');
                }
                text
            })),
            // Each object is on a line of its own, so that people can read it, too.
            Way::Objects {
                keys, has_any, is_over, ..
            } => {
                let Some(piece) = piece else {
                    let end = if *has_any { "\n]\n" } else { "[]\n" };
                    return Ok((!std::mem::replace(is_over, true)).then(|| end.to_owned()));
                };
                let mut text = String::new();
                for row in piece.rows() {
                    text.push_str(if *has_any { ",\n" } else { "[\n" });
                    write_object(&mut text, keys, row);
                    *has_any = true;
                }
                Ok(Some(text))
            }
        }
    }
}

impl Signs {
    /// A row on a line. The rule for quotes and line breaks is that of RFC 4180.
    fn write_row(&self, to: &mut String, row: &Row) {
        // A line with nothing in it would be no row.
        if matches!(row, [Cell::Nothing]) {
            to.push_str("\"\"");
        } else {
            for (place, cell) in row.iter().enumerate() {
                if place > 0 {
                    to.push(self.separator);
                }
                self.write_cell(to, cell);
            }
        }
        to.push_str("\r\n");
    }

    fn write_cell(&self, to: &mut String, cell: &Cell) {
        match cell {
            Cell::Nothing => {}
            Cell::Bool(is) => to.push_str(if *is { "true" } else { "false" }),
            Cell::Whole(number) => {
                let _ = write!(to, "{number}");
            }
            Cell::Long(digits) => to.push_str(digits),
            Cell::Real(number) => {
                let mut digits = String::new();
                write_digits(&mut digits, *number);
                self.write_decimal(to, &digits);
            }
            Cell::Decimal(written) => self.write_decimal(to, written),
            Cell::Text(text) | Cell::Json(text) => self.write_text(to, text),
            Cell::Bytes(bytes) => self.write_text(to, &hex_of(bytes)),
        }
    }

    fn write_decimal(&self, to: &mut String, digits: &str) {
        if self.decimal == "." {
            to.push_str(digits);
        } else {
            self.write_text(to, &digits.replacen('.', &self.decimal, 1));
        }
    }

    /// A text, in quotes where it needs them. Spaces at the ends would be cut off by some programs, and an empty text would
    /// be nothing.
    fn write_text(&self, to: &mut String, text: &str) {
        let is_sign = |letter: char| matches!(letter, '"' | '\r' | '\n') || letter == self.separator;
        let has_space_at_ends = text.starts_with(letters::is_space) || text.ends_with(letters::is_space);
        if text.is_empty() || has_space_at_ends || text.contains(is_sign) {
            to.push('"');
            for (place, part) in text.split('"').enumerate() {
                if place > 0 {
                    to.push_str("\"\"");
                }
                to.push_str(part);
            }
            to.push('"');
        } else {
            to.push_str(text);
        }
    }
}

/// A row as an object. Two of its members can't have the same name.
fn write_object(to: &mut String, keys: &[String], row: &Row) {
    to.push('{');
    for (place, (key, cell)) in keys.iter().zip(row).enumerate() {
        if place > 0 {
            to.push(',');
        }
        to.push_str(key);
        write_json(to, cell);
    }
    to.push('}');
}

#[cfg(test)]
mod tests {
    use super::super::piece::{Piece, in_pieces};
    use super::*;
    use glint_plugin::now::{App, set_app};

    fn written(format: Format, names: &[&str], cells: &[Cell]) -> String {
        let columns: Vec<Column> = names
            .iter()
            .map(|name| Column {
                name: (*name).into(),
                ..Column::default()
            })
            .collect();
        let rows = in_pieces(Piece::of(names.len(), cells.len() / names.len(), cells.to_vec()));
        let mut all = Written::new(format, &columns, rows);
        let parts = std::iter::from_fn(|| all.part().expect("it never fails"));
        parts.collect()
    }

    #[test]
    fn what_has_signs_of_its_own_stands_in_quotes() {
        let cells = [
            Cell::text("a,\"b\""),
            Cell::Nothing,
            Cell::text(""),
            Cell::text(" x"),
            Cell::Real(2.0),
            Cell::Bytes([0xab].into()),
        ];
        let text = "a,\"b \"\"c\"\"\"\r\n\"a,\"\"b\"\"\",\r\n\"\",\" x\"\r\n2.0,AB\r\n";
        assert_eq!(written(Format::Csv, &["a", "b \"c\""], &cells), text);
        assert_eq!(
            written(Format::Tsv, &["a", "b"], &cells[..2]),
            "a\tb\r\n\"a,\"\"b\"\"\"\t\r\n"
        );
        // A line with nothing in it would be no row.
        assert_eq!(written(Format::Csv, &["a"], &[Cell::Nothing]), "a\r\n\"\"\r\n");
    }

    #[test]
    fn excel_reads_the_signs_of_the_region() {
        let cells = [
            Cell::Real(1.5),
            Cell::Decimal("-2.50".into()),
            Cell::text("a;b"),
            Cell::Whole(7),
        ];
        assert_eq!(
            written(Format::Excel, &["a", "b"], &cells),
            "\u{feff}a,b\r\n1.5,-2.50\r\na;b,7\r\n"
        );
        set_app(App {
            decimal: ",".into(),
            ..App::default()
        });
        assert_eq!(
            written(Format::Excel, &["a", "b"], &cells),
            "\u{feff}a;b\r\n1,5;-2,50\r\n\"a;b\";7\r\n"
        );
    }

    #[test]
    fn rows_are_objects() {
        let cells = [
            Cell::Whole(1),
            Cell::Decimal("2.50".into()),
            Cell::text("é\n"),
            Cell::Json("[1]".into()),
        ];
        let lines = ["{\"a\":1,\"a_2\":2.50}", "{\"a\":\"é\\n\",\"a_2\":[1]}"];
        assert_eq!(
            written(Format::JsonLines, &["a", "a"], &cells),
            format!("{}\n{}\n", lines[0], lines[1])
        );
        assert_eq!(
            written(Format::Json, &["a", "a"], &cells),
            format!("[\n{},\n{}\n]\n", lines[0], lines[1])
        );
        assert_eq!(written(Format::Json, &["a"], &[]), "[]\n");
        assert_eq!(written(Format::JsonLines, &["a"], &[]), "");
    }
}
