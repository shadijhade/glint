//! Files of rows as the preview's tables: delimited text (CSV, TSV) and JSON Lines. The start of the file is read, in its
//! own encoding, and what kind of values a column has is told from its cells.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::{fsx, said};
use glint_model::cut::Cut;
use glint_model::delimited::{Delimited, Delimiter, Record};
use glint_model::english;
use glint_model::json_tree::{JsonValue, Layout, parse_json, to_json};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// The most of a file that is read as a table, in bytes.
const MOST_READ: usize = 1 << 20;
/// The most rows of a table that are shown.
pub(crate) const MAX_ROWS: usize = 1000;
/// The most columns of a table that are shown.
pub(crate) const MAX_COLS: usize = 200;
/// A cell's text past this many characters isn't shown.
const MAX_CELL: usize = 2000;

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

/// A table, as much of it as the preview shows.
#[derive(Clone, Debug)]
pub struct TablePreview {
    /// What kind of file it is from: "CSV", "Excel"…
    pub format: &'static str,
    /// The columns shown, the first ones there are.
    pub columns: Vec<TableColumn>,
    /// Whether the file names them. Otherwise they go by their letters, as a spreadsheet's do.
    pub named: bool,
    /// The rows shown, the first ones there are, each with a cell per column.
    pub rows: Vec<Vec<String>>,
    /// The number of the first of them: a sheet's rows have the numbers that they have there.
    pub first: u32,
    /// How many rows there are, as far as they were counted.
    pub total_rows: u64,
    /// How many columns there are.
    pub total_columns: u64,
    /// Whether there are more rows than were counted: the file goes on past what was read.
    pub goes_on: bool,
    /// What the file was read as, for one that people write in more than one way.
    pub read_as: Option<ReadAs>,
    /// How long reading took, in milliseconds.
    pub elapsed_ms: f64,
}

/// How to read a file of rows. What isn't chosen is told from the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choices {
    /// The encoding of its text, by its label.
    pub encoding: Option<String>,
    /// What stands between the fields of a record.
    pub delimiter: Option<Delimiter>,
    /// Whether the first record names the columns.
    pub header: Option<bool>,
}

/// What a file of rows was read as.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadAs {
    /// The encoding of its text, when it isn't plain UTF-8.
    pub encoding: Option<String>,
    /// Whether that was a guess.
    pub guessed: bool,
    /// How its records were taken apart. None for JSON Lines, where that is in the text.
    pub split: Option<Split>,
}

/// How the records of a delimited text were taken apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Split {
    /// What stands between their fields.
    pub delimiter: Delimiter,
    /// Whether the first of them names the columns.
    pub header: bool,
}

/// Why a file can't be shown as a table.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file has no content.
    #[error("{}", said(english!("File is empty"), &[]))]
    Empty,
    /// The file isn't text.
    #[error("{}", said(english!("It isn't a table inside, whatever its name says."), &[]))]
    NotText,
    /// No line of a JSON Lines file is a JSON object.
    #[error("{}", said(english!("None of its lines is a JSON object."), &[]))]
    NoObjects,
    /// The file couldn't be opened or read.
    #[error(transparent)]
    Unread(#[from] fsx::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Reads the start of a delimited or JSON Lines file as a table, the way it is `chosen`, on a thread of the engine's.
///
/// # Errors
///
/// When the file can't be opened or read, isn't text, holds no rows, or, as JSON Lines, no objects.
pub async fn inspect_tabular(path: PathBuf, chosen: Choices) -> Result<TablePreview, Error> {
    spawn_blocking(move || read_table(&path, &chosen)).await?
}

/// [`inspect_tabular`], on the calling thread.
///
/// # Errors
///
/// As [`inspect_tabular`]'s, but for the task's own.
fn read_table(path: &Path, chosen: &Choices) -> Result<TablePreview, Error> {
    let started = Instant::now();
    let read = fsx::text_start(path, MOST_READ, chosen.encoding.as_deref())?;
    if read.binary {
        return Err(Error::NotText);
    }
    let named = |wanted: &str| {
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case(wanted))
    };
    let (mut table, split) = if named("jsonl") || named("ndjson") || starts_with_an_object(&read.text) {
        (json_lines(&read.text)?, None)
    } else {
        // In a `.tsv` the tabs are what matters, however many commas there are.
        let tab = (named("tsv") && read.text.contains('\t')).then_some(Delimiter::Tab);
        let text = Delimited::of(&read.text, chosen.delimiter.or(tab), read.truncated);
        let (table, header) = delimited(&text, chosen.header)?;
        let delimiter = text.delimiter();
        (table, Some(Split { delimiter, header }))
    };
    table.goes_on = read.truncated;
    table.read_as = Some(ReadAs {
        encoding: read.encoding,
        guessed: read.guessed,
        split,
    });
    table.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(table)
}

/// Whether the first line of `text` is a JSON object, whatever its file is called.
fn starts_with_an_object(text: &str) -> bool {
    let first = text.lines().find(|line| !line.trim().is_empty());
    first.is_some_and(|line| matches!(parse_json(line), Ok(JsonValue::Object(_))))
}

/// A table of the objects of a JSON Lines text, a column for each of their keys. A line that is something else is left
/// out.
///
/// # Errors
///
/// When none of the lines is a JSON object.
fn json_lines(text: &str) -> Result<TablePreview, Error> {
    let objects = text.lines().filter_map(|line| match parse_json(line) {
        Ok(JsonValue::Object(pairs)) => Some(pairs),
        _ => None,
    });
    // The column of each key, in the order they come in.
    let mut places: HashMap<Arc<str>, usize> = HashMap::new();
    let mut rows = Vec::new();
    let mut total_rows = 0;
    for pairs in objects {
        total_rows += 1;
        if rows.len() == MAX_ROWS {
            continue;
        }
        let mut row = Vec::new();
        for (key, value) in pairs {
            let next = places.len();
            let place = *places.entry(key).or_insert(next);
            if place < MAX_COLS {
                if row.len() <= place {
                    row.resize(place + 1, String::new());
                }
                row[place] = json_cell(&value);
            }
        }
        rows.push(row);
    }
    if total_rows == 0 {
        return Err(Error::NoObjects);
    }
    let total_columns = places.len();
    let mut names = vec![String::new(); total_columns];
    for (name, place) in places {
        names[place] = name.to_string();
    }
    Ok(table_of("JSONL", names, rows, total_rows, total_columns))
}

/// A JSON value as a cell: a text without its quotes, and an object or a list as JSON.
fn json_cell(value: &JsonValue) -> String {
    match value {
        JsonValue::Null => String::new(),
        JsonValue::String(text) => text.clone(),
        value => to_json(value, Layout::OneLine),
    }
}

/// The table of a delimited text, and whether its first record names the columns, which it does when it has text in it
/// unless `header` says otherwise.
///
/// # Errors
///
/// When there is no record in it.
fn delimited(text: &Delimited<'_>, header: Option<bool>) -> Result<(TablePreview, bool), Error> {
    let mut records = text.records().peekable();
    let first = records.peek().ok_or(Error::Empty)?;
    let header = header.unwrap_or_else(|| first.fields.iter().any(|cell| kind_of(cell) == Some(ColumnKind::Text)));
    let names = if header { records.next() } else { None };
    let names = names.map_or_else(Vec::new, |Record { fields, .. }| fields);
    let names: Vec<String> = names.into_iter().map(|name| cut(&name)).collect();

    let mut widest = names.len();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut total_rows = 0;
    for record in records {
        if record.cut && total_rows > 0 {
            break;
        }
        total_rows += 1;
        if rows.len() < MAX_ROWS {
            widest = widest.max(record.fields.len());
            rows.push(record.fields.into_iter().take(MAX_COLS).map(Cow::into_owned).collect());
        }
    }
    let format = match text.delimiter() {
        Delimiter::Tab => "TSV",
        Delimiter::Bar | Delimiter::Semicolon | Delimiter::Comma => "CSV",
    };
    Ok((table_of(format, names, rows, total_rows, widest), header))
}

/// The table of `rows`, whose `total_columns` are called by `names`, or by their letters where they have none.
fn table_of(
    format: &'static str,
    names: Vec<String>,
    mut rows: Vec<Vec<String>>,
    total_rows: u64,
    total_columns: usize,
) -> TablePreview {
    let width = total_columns.min(MAX_COLS);
    for row in &mut rows {
        row.resize(width, String::new());
    }
    let has_header = !names.is_empty();
    let names = names.into_iter().map(Some).chain(std::iter::repeat(None));
    let columns = names
        .zip(0..)
        .take(width)
        .enumerate()
        .map(|(at, (name, column))| TableColumn {
            name: name.filter(|name| !name.is_empty()).unwrap_or_else(|| letters(column)),
            kind: kind_of_all(rows.iter().map(|row| row[at].as_str())),
        });
    TablePreview {
        format,
        columns: columns.collect(),
        named: has_header,
        rows,
        first: 1,
        total_rows,
        total_columns: total_columns as u64,
        goes_on: false,
        read_as: None,
        elapsed_ms: 0.,
    }
}

/// What a cell reads as. None for one that says there is no value.
fn kind_of(cell: &str) -> Option<ColumnKind> {
    let is = |word: &str| cell.eq_ignore_ascii_case(word);
    if cell.trim().is_empty() || ["null", "na", "n/a", "nan"].into_iter().any(is) {
        return None;
    }
    // Rust reads "infinity" as a number too.
    let is_number = cell.contains(|c: char| c.is_ascii_digit()) && cell.trim().parse::<f64>().is_ok();
    Some(if is_number {
        ColumnKind::Number
    } else if is("true") || is("false") {
        ColumnKind::Boolean
    } else {
        ColumnKind::Text
    })
}

/// What a column's cells read as: text where some differ from others, or none has a value.
fn kind_of_all<'a>(cells: impl Iterator<Item = &'a str>) -> ColumnKind {
    let mut kinds = cells.filter_map(kind_of);
    let first = kinds.next().unwrap_or(ColumnKind::Text);
    if kinds.all(|kind| kind == first) {
        first
    } else {
        ColumnKind::Text
    }
}

/// As much of a cell's text as there is room to show: its first 2,000 characters. The cells of a [`TablePreview`] are
/// whole, to be copied, all but the longest ones of a workbook.
#[must_use]
pub fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_CELL) {
        Some((at, _)) => format!("{}…", text.cut(..at)),
        None => text.to_string(),
    }
}

/// "A", "Z", "AA"…: a column's letters, from its index.
pub(crate) fn letters(mut col: u32) -> String {
    let mut name = Vec::new();
    loop {
        name.push(b'A' + (col % 26) as u8);
        if col < 26 {
            break;
        }
        col = col / 26 - 1;
    }
    name.reverse();
    String::from_utf8(name).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;
    use std::fs::{self, File};
    use std::io::Write as _;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// What `read` says of a folder of its own, which is gone afterwards.
    fn in_a_folder<T>(read: impl FnOnce(&Path) -> T) -> T {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("glint-tables-{}-{next}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let read = read(&dir);
        fs::remove_dir_all(&dir).unwrap();
        read
    }

    /// Reads `bytes` from a file called `name`, the way it is `chosen`.
    ///
    /// # Errors
    ///
    /// As [`read_table`].
    fn read_as(name: &str, bytes: &[u8], chosen: &Choices) -> Result<TablePreview, Error> {
        in_a_folder(|dir| {
            fs::write(dir.join(name), bytes).unwrap();
            read_table(&dir.join(name), chosen)
        })
    }

    fn read(name: &str, bytes: &[u8]) -> TablePreview {
        read_as(name, bytes, &Choices::default()).unwrap()
    }

    fn names(table: &TablePreview) -> Vec<&str> {
        table.columns.iter().map(|column| column.name.as_str()).collect()
    }

    fn kinds(table: &TablePreview) -> Vec<ColumnKind> {
        table.columns.iter().map(|column| column.kind).collect()
    }

    /// How its records were taken apart.
    fn split(table: &TablePreview) -> Split {
        table.read_as.as_ref().and_then(|read| read.split).unwrap()
    }

    #[test]
    fn a_csv_is_a_table_with_the_kinds_of_its_columns() {
        let table = read(
            "metrics.csv",
            b"service,latency_ms,healthy,note\nindex,4.8,true,\nrg,NA,false,\n",
        );
        assert_eq!((table.format, table.total_rows, table.total_columns), ("CSV", 2, 4));
        assert_eq!(names(&table), ["service", "latency_ms", "healthy", "note"]);
        assert_eq!(
            kinds(&table),
            [
                ColumnKind::Text,
                ColumnKind::Number,
                ColumnKind::Boolean,
                ColumnKind::Text
            ]
        );
        assert_eq!(table.rows[1], ["rg", "NA", "false", ""]);
        assert!(!table.goes_on);
        let comma = Split {
            delimiter: Delimiter::Comma,
            header: true,
        };
        assert_eq!(split(&table), comma);
    }

    /// Excel writes a line break within a cell as it is, in quotes, and a list separator of the PC's own.
    #[test]
    fn a_cell_of_several_lines_is_one_cell() {
        let table = read(
            "notes.csv",
            "\u{feff}name;note\r\nAda;\"two\r\nlines; and \"\"quotes\"\"\"\r\nBob;x\r\n".as_bytes(),
        );
        assert_eq!(
            names(&table),
            ["name", "note"],
            "without the mark at the start of the file"
        );
        assert_eq!(table.rows, [["Ada", "two\r\nlines; and \"quotes\""], ["Bob", "x"]]);
        assert_eq!(split(&table).delimiter, Delimiter::Semicolon);
    }

    #[test]
    fn a_csv_is_read_in_its_own_encoding() {
        // "المدينة;السكان" and "عمان;4007000" as an Arabic Windows' Excel writes them.
        let (arabic, _, _) = encoding_rs::WINDOWS_1256.encode("المدينة;السكان\r\nعمان;4007000\r\nإربد;502714\r\n");
        let table = read("cities.csv", &arabic);
        assert_eq!(names(&table), ["المدينة", "السكان"]);
        assert_eq!(table.rows[0], ["عمان", "4007000"]);
        let read = table.read_as.unwrap();
        assert_eq!((read.encoding.as_deref(), read.guessed), (Some("windows-1256"), true));

        let utf16: Vec<u8> = "\u{feff}a\tb\r\n1\t2\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let table = self::read("unicode.csv", &utf16);
        assert_eq!((names(&table), table.format), (vec!["a", "b"], "TSV"));
    }

    #[test]
    fn what_is_chosen_goes_before_what_the_file_looks_like() {
        let bytes = "name,a;b\n1,2;3\n".as_bytes();
        assert_eq!(split(&read("a.csv", bytes)).delimiter, Delimiter::Semicolon);
        let chosen = Choices {
            delimiter: Some(Delimiter::Comma),
            header: Some(false),
            ..Choices::default()
        };
        let table = read_as("a.csv", bytes, &chosen).unwrap();
        assert_eq!(names(&table), ["A", "B"]);
        assert_eq!(table.rows, [["name", "a;b"], ["1", "2;3"]]);
        let latin = Choices {
            encoding: Some("windows-1252".into()),
            ..Choices::default()
        };
        let table = read_as("a.csv", "né,x\n".as_bytes(), &latin).unwrap();
        assert_eq!(names(&table), ["nÃ©", "x"]);
        assert_eq!(table.read_as.unwrap().encoding.as_deref(), Some("windows-1252"));
    }

    #[test]
    fn a_tsv_is_split_at_its_tabs() {
        let table = read("a.tsv", b"city, country\tin, of\nAmman, Jordan\t1, 2\n");
        assert_eq!((table.format, table.total_columns), ("TSV", 2));
        assert_eq!(table.rows, [["Amman, Jordan", "1, 2"]]);
        // One that has none is read as what it is.
        assert_eq!(read("b.tsv", b"a,b\n1,2\n").rows, [["1", "2"]]);
    }

    #[test]
    fn a_columns_letters_are_a_workbooks() {
        let columns = [0, 25, 26, 701, 702];
        assert_eq!(columns.map(letters), ["A", "Z", "AA", "ZZ", "AAA"]);
        assert_eq!(letters(u32::MAX), "MWLQKWV");
    }

    /// A column without a name is called as a workbook calls it, and a row longer than the first one loses nothing.
    #[test]
    fn columns_without_a_name_have_their_letters() {
        let table = read("a.csv", b"name,,size\na,b,1,d\n");
        assert_eq!(names(&table), ["name", "B", "size", "D"]);
        assert_eq!(table.rows, [["a", "b", "1", "d"]]);
        let table = read("b.csv", b"1,2\n3,4\n");
        assert_eq!((names(&table), table.total_rows), (vec!["A", "B"], 2), "no names there");
        assert!(!split(&table).header);
    }

    /// What isn't shown is counted: nobody is told that a table ends where the preview does.
    #[test]
    fn a_table_past_the_limits_says_how_large_it_is() {
        let mut csv = "n,x\n".to_owned();
        for n in 0..2 * MAX_ROWS {
            writeln!(csv, "{n},x").unwrap();
        }
        let table = read("long.csv", csv.as_bytes());
        assert_eq!((table.rows.len(), table.total_rows), (MAX_ROWS, 2 * MAX_ROWS as u64));
        assert!(!table.goes_on, "the whole file was read");

        let wide = vec!["1"; MAX_COLS + 50].join(",");
        let table = read("wide.csv", format!("{wide}\n{wide}\n").as_bytes());
        assert_eq!((table.columns.len(), table.rows[0].len()), (MAX_COLS, MAX_COLS));
        assert_eq!(table.total_columns, MAX_COLS as u64 + 50);

        let long = "x".repeat(MAX_CELL + 1);
        let table = read("cell.csv", format!("{long}\n{long}\n").as_bytes());
        assert_eq!(table.rows[0][0], long, "a cell is whole");
        assert_eq!(names(&table)[0], format!("{}…", "x".repeat(MAX_CELL)));
    }

    #[test]
    fn a_file_that_goes_on_past_what_is_read_says_so() {
        let row = format!("{},x\n", "y".repeat(1000));
        let table = read("big.csv", row.repeat(MOST_READ / row.len() + 10).as_bytes());
        assert!(table.goes_on);
        // The first row names the columns, and the one that was cut isn't there.
        assert_eq!(table.total_rows, (MOST_READ / row.len()) as u64 - 1);
        assert!(table.rows.iter().all(|cells| cells[1] == "x"));
    }

    #[test]
    fn json_lines_are_a_table_of_their_objects() {
        let lines = concat!(
            "{\"id\": 12345678901234567890, \"name\": \"Ada\", \"price\": 1.50}\r\n",
            "\n[1, 2]\n",
            "{\"name\": null, \"tags\": [\"a\", {\"b\": true}], \"id\": 2}\n",
            "{\"cut\": "
        );
        for name in ["a.jsonl", "a.NDJSON", "a.csv"] {
            let table = read(name, lines.as_bytes());
            assert_eq!((table.format, table.total_rows), ("JSONL", 2), "{name}");
            assert_eq!(names(&table), ["id", "name", "price", "tags"]);
            assert_eq!(
                table.rows,
                [
                    ["12345678901234567890", "Ada", "1.50", ""],
                    ["2", "", "", "[\"a\",{\"b\":true}]"]
                ],
                "numbers as they are written"
            );
            assert_eq!(table.read_as.unwrap().split, None);
        }
        assert!(matches!(
            read_as("b.jsonl", b"1\n[2]\n", &Choices::default()),
            Err(Error::NoObjects)
        ));
        let braces = read("braces.csv", b"{a},{b}\n{1},{2}\n");
        assert_eq!(names(&braces), ["{a}", "{b}"], "no object, whatever it looks like");
    }

    #[test]
    fn many_objects_of_many_keys_are_counted_past_what_is_shown() {
        let mut lines = String::new();
        for n in 0..MAX_ROWS + 5 {
            writeln!(lines, "{{\"key {}\": {n}}}", n % 300).unwrap();
        }
        let table = read("many.jsonl", lines.as_bytes());
        assert_eq!((table.rows.len(), table.total_rows), (MAX_ROWS, MAX_ROWS as u64 + 5));
        assert_eq!((table.columns.len(), table.total_columns), (MAX_COLS, 300));
        assert!(table.rows.iter().all(|row| row.len() == MAX_COLS));
        assert_eq!(table.rows[MAX_COLS - 1][MAX_COLS - 1], "199");
    }

    #[test]
    fn a_table_in_an_archive_is_read_out_of_it() {
        let table = in_a_folder(|dir| {
            let archive = dir.join("pack.zip");
            let mut zip = zip::ZipWriter::new(File::create(&archive).unwrap());
            zip.start_file("data/a.tsv", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"x\ty\n1\t2\n").unwrap();
            zip.finish().unwrap();
            read_table(&archive.join("data").join("a.tsv"), &Choices::default())
        });
        let table = table.unwrap();
        assert_eq!((names(&table), table.format), (vec!["x", "y"], "TSV"));
        assert_eq!(table.rows, [["1", "2"]]);
    }

    #[test]
    fn what_is_no_table_says_so() {
        let read = |name, bytes| read_as(name, bytes, &Choices::default());
        assert!(matches!(read("a.csv", b""), Err(Error::Empty)));
        assert!(matches!(read("a.csv", b" \r\n\n"), Err(Error::Empty)));
        assert!(matches!(
            read("a.csv", b"PK\x03\x04\0\0\0\0\x01\x02\0"),
            Err(Error::NotText)
        ));
        let missing = Path::new("C:\\no such folder\\a.csv");
        assert!(matches!(
            read_table(missing, &Choices::default()),
            Err(Error::Unread(fsx::Error::File(_)))
        ));
    }

    /// Why a file can't be shown as a table is said in the interface's language.
    #[test]
    fn why_a_file_is_not_a_table_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [Error::Empty, Error::NotText, Error::NoObjects].map(|error| error.to_string())
        });
        for text in said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
    }
}
