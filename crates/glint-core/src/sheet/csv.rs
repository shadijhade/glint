//! A workbook's sheet as a CSV file: all of it, where the preview has its first rows and columns.
//!
//! The lines are written as the cells are read, so a big sheet isn't held in memory. It is read twice, the first time to
//! find what its cells are within: a line has a field for every column, as programs that read such files expect.

use super::{Book, Cell, Error, Place, Value, extension};
use crate::archive::tree::clean_name;
use crate::fsx::{self, Transient};
use crate::host::async_runtime::spawn_blocking;
use calamine::Dimensions;
use glint_model::delimited::{Delimiter, push_record};
use glint_model::paths::split_extension;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::PathBuf;

/// What the file starts with. Excel takes one without it for a text in the encoding of the PC's region.
const UTF_8_MARK: &[u8] = "\u{feff}".as_bytes();

/// The most fields a file gets a comma for each of. One stray cell at the end of a sheet would make gigabytes of them.
const MOST_FIELDS: u64 = 100_000_000;

/// The rows of the largest sheet that a spreadsheet program writes: LibreOffice's, with its very large sheets on.
/// Excel's has 1,048,576. A file can name a cell in row four billion, and the empty lines up to it would be gigabytes.
const MOST_ROWS: u32 = 1 << 24;

/// The columns of the largest sheet, Excel's and LibreOffice's alike.
const MOST_COLUMNS: u32 = 1 << 14;

/// Trying again may get past a program that holds the file.
impl Transient for Error {
    fn is_transient(&self) -> bool {
        matches!(self, Error::Io(error) if error.is_transient())
    }
}

/// What the CSV file of a sheet is called: as its `workbook`, and as the `sheet` too where that isn't the only one.
#[must_use]
pub fn csv_name(workbook: &str, sheet: Option<&str>) -> String {
    let (stem, _) = split_extension(workbook, false);
    let name = sheet.map_or_else(|| stem.to_owned(), |sheet| format!("{stem} - {sheet}"));
    // A sheet can be called what no file can.
    let name = clean_name(&name.replace(['/', '\\'], "_")).unwrap_or_default();
    format!("{name}.csv")
}

/// Saves the sheet called `sheet` of the workbook at `path` as the CSV file `to`, in UTF-8. A file that is there is
/// replaced once the new one is whole.
///
/// # Errors
///
/// When the workbook can't be opened or read, the file can't be written, or the task fails.
pub async fn save_as_csv(path: PathBuf, sheet: String, to: PathBuf) -> Result<(), Error> {
    spawn_blocking(move || {
        let mut book = Book::open(&path, &extension(&path))?;
        fsx::replace_with(&to, |file: &mut File| write(&mut book, &sheet, file))
    })
    .await?
}

/// Writes the sheet called `sheet` to `file`.
///
/// # Errors
///
/// When the sheet can't be read, or the file can't be written.
fn write(book: &mut Book, sheet: &str, file: &mut File) -> Result<(), Error> {
    let filled = book.read(
        sheet,
        |_| None,
        |filled, at, value| {
            if !value.is_empty() {
                in_a_sheet(at)?;
                widen(filled, at);
            }
            Ok(true)
        },
    )?;
    let mut out = BufWriter::new(file);
    out.write_all(UTF_8_MARK)?;
    match filled {
        Some(filled) => book.read(sheet, |_| Lines::new(out, filled), Lines::put)?.end(),
        None => Ok(out.flush()?),
    }
}

/// Says whether a cell at `at` is in a sheet as a spreadsheet program writes one.
///
/// # Errors
///
/// [`Error::OutOfRange`] when it is farther out.
fn in_a_sheet((row, column): Place) -> Result<(), Error> {
    if row < MOST_ROWS && column < MOST_COLUMNS {
        Ok(())
    } else {
        Err(Error::OutOfRange)
    }
}

/// Widens the area `filled` to the cell at `at`, which has something in it.
fn widen(filled: &mut Option<Dimensions>, at: Place) {
    let Dimensions { start, end } = filled.get_or_insert(Dimensions { start: at, end: at });
    *start = (start.0.min(at.0), start.1.min(at.1));
    *end = (end.0.max(at.0), end.1.max(at.1));
}

/// The lines of the file, each a row of the sheet.
struct Lines<W> {
    out: W,
    /// The first column with something in it.
    first: u32,
    /// The fewest fields in a line.
    width: usize,
    /// The fields that can still be written before the file passes [`MOST_FIELDS`].
    left: u64,
    /// The row that is being read, and its fields so far.
    row: u32,
    fields: Vec<String>,
    line: String,
}

impl<W: Write> Lines<W> {
    /// The lines of a sheet whose cells with something in them are all in `filled`.
    fn new(out: W, filled: Dimensions) -> Self {
        let columns = (filled.end.1 - filled.start.1) as usize + 1;
        Self {
            out,
            first: filled.start.1,
            width: if filled.len() > MOST_FIELDS { 0 } else { columns },
            left: MOST_FIELDS,
            row: filled.start.0,
            fields: Vec::new(),
            line: String::new(),
        }
    }

    /// Takes a cell of the row that is being read, or of a later one. It takes more, always.
    ///
    /// # Errors
    ///
    /// When the cell is of a row that is written already or is farther out than a sheet goes, or a line can't be
    /// written.
    fn put(&mut self, (row, column): Place, value: Value<'_>) -> Result<bool, Error> {
        if value.is_empty() {
            return Ok(true);
        }
        // The first reading saw none such. Another program may have written the workbook since.
        in_a_sheet((row, column))?;
        // Before the first column there is none, unless another program has written the workbook since.
        let at = column.checked_sub(self.first).filter(|_| row >= self.row);
        let at = at.ok_or(Error::OutOfOrder)? as usize;
        while self.row < row {
            self.write_row()?;
            self.row += 1;
        }
        if self.fields.len() <= at {
            self.fields.resize(at + 1, String::new());
        }
        self.fields[at] = match Cell::whole(value) {
            Cell::Text(text) => text,
            Cell::Float(number) => exact(number),
            cell => cell.display(),
        };
        Ok(true)
    }

    /// Writes the line of the row that was read.
    ///
    /// # Errors
    ///
    /// When it can't be written, or the file would pass [`MOST_FIELDS`].
    fn write_row(&mut self) -> Result<(), Error> {
        self.fields.resize(self.fields.len().max(self.width), String::new());
        self.left = self
            .left
            .checked_sub(self.fields.len() as u64)
            .ok_or(Error::TooManyFields)?;
        self.line.clear();
        push_record(&mut self.line, self.fields.iter().map(String::as_str), Delimiter::Comma);
        self.line.push_str("\r\n");
        self.fields.clear();
        Ok(self.out.write_all(self.line.as_bytes())?)
    }

    /// Writes the last line.
    ///
    /// # Errors
    ///
    /// When it can't be written.
    fn end(mut self) -> Result<(), Error> {
        self.write_row()?;
        Ok(self.out.flush()?)
    }
}

/// A number with the 15 digits that a spreadsheet keeps of it. The preview shows fewer of a small one's.
fn exact(number: f64) -> String {
    // Cut to them, 0.1 + 0.2 is 0.3 again.
    let kept = format!("{number:.14e}").parse().unwrap_or(number);
    match kept.abs() {
        0. => "0".to_owned(),
        size if (1e-6..1e15).contains(&size) => kept.to_string(),
        _ => format!("{kept:e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::archive::extract::testing::Scratch;
    use crate::data_lens::{MAX_COLS, MAX_ROWS};
    use crate::sheet::workbook_preview;
    use glint_model::delimited::Delimited;
    use std::fmt::Write as _;
    use std::fs;
    use std::path::Path;

    /// The lines of the cells that `put` puts, in a sheet whose cells are all in `filled`.
    ///
    /// # Errors
    ///
    /// As [`Lines::put`].
    fn lines(filled: Dimensions, cells: Vec<(Place, Value<'_>)>) -> Result<String, Error> {
        let mut out = Vec::new();
        let mut lines = Lines::new(&mut out, filled);
        for (at, value) in cells {
            assert!(lines.put(at, value)?, "it takes every cell");
        }
        lines.end()?;
        Ok(String::from_utf8(out).unwrap())
    }

    /// Writes a zip file of `parts` to `path`.
    fn write_zip(path: &Path, parts: &[(&str, &str)]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, text) in parts {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    /// Writes an .xlsx workbook of `sheets`, each with a name and the XML of its rows.
    fn write_workbook(path: &Path, sheets: &[(&str, &str)]) {
        const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
        const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        const PACKAGE: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
        let (mut named, mut related, mut parts) = (String::new(), String::new(), Vec::new());
        for (id, (name, rows)) in (1..).zip(sheets) {
            write!(named, r#"<sheet name="{name}" sheetId="{id}" r:id="rId{id}"/>"#).unwrap();
            write!(
                related,
                r#"<Relationship Id="rId{id}" Type="{OFFICE}/worksheet" Target="worksheets/sheet{id}.xml"/>"#
            )
            .unwrap();
            parts.push((
                format!("xl/worksheets/sheet{id}.xml"),
                format!(r#"<worksheet xmlns="{MAIN}"><sheetData>{rows}</sheetData></worksheet>"#),
            ));
        }
        parts.push((
            "xl/workbook.xml".to_owned(),
            format!(r#"<workbook xmlns="{MAIN}" xmlns:r="{OFFICE}"><sheets>{named}</sheets></workbook>"#),
        ));
        let book = format!(r#"<Relationship Id="rId1" Type="{OFFICE}/officeDocument" Target="xl/workbook.xml"/>"#);
        for (part, related) in [("_rels/.rels", &book), ("xl/_rels/workbook.xml.rels", &related)] {
            parts.push((
                part.to_owned(),
                format!(r#"<Relationships xmlns="{PACKAGE}">{related}</Relationships>"#),
            ));
        }
        let parts: Vec<_> = parts
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str()))
            .collect();
        write_zip(path, &parts);
    }

    /// Saves the sheet of a workbook as the file, as [`save_as_csv`] does.
    ///
    /// # Errors
    ///
    /// As [`save_as_csv`].
    fn save(workbook: &Path, sheet: &str, to: &Path) -> Result<(), Error> {
        crate::host::async_runtime::block_on(save_as_csv(workbook.to_owned(), sheet.to_owned(), to.to_owned()))
    }

    /// The records of a CSV file that starts with the mark of UTF-8.
    fn records(file: &Path) -> Vec<Vec<String>> {
        let text = fs::read_to_string(file).unwrap();
        let text = text.strip_prefix('\u{feff}').expect("Excel needs the mark");
        Delimited::of(text, Some(Delimiter::Comma), false)
            .records()
            .map(|record| record.fields.into_iter().map(Into::into).collect())
            .collect()
    }

    #[test]
    fn a_rows_line_has_a_field_for_every_column_from_the_first_with_something_in_it() {
        let filled = Dimensions {
            start: (3, 2),
            end: (6, 4),
        };
        let cells = vec![
            ((3, 2), Value::Text("name")),
            ((3, 3), Value::Text("غاما, \"two\"")),
            ((3, 4), Value::Text("line\nbreak")),
            ((4, 2), Value::Empty),
            ((4, 3), Value::Int(7)),
            // Nothing is in row 5, and an empty cell says nothing of one.
            ((5, 900), Value::Text("")),
            ((6, 2), Value::Bool(true)),
            ((6, 4), Value::Float(0.1 + 0.2)),
        ];
        assert_eq!(
            lines(filled, cells).unwrap(),
            "name,\"غاما, \"\"two\"\"\",\"line\nbreak\"\r\n,7,\r\n,,\r\nTRUE,,0.3\r\n"
        );
    }

    /// A stray cell at the end of the sheet doesn't give each of a million rows sixteen thousand commas.
    #[test]
    fn the_lines_of_a_sheet_with_a_cell_far_out_end_with_their_last_field() {
        let filled = Dimensions {
            start: (0, 0),
            end: (1_048_575, 16_383),
        };
        let written = lines(filled, vec![((0, 0), Value::Int(1)), ((2, 1), Value::Int(2))]).unwrap();
        assert_eq!(written, "1\r\n\"\"\r\n,2\r\n", "a blank line would be no row");
    }

    #[test]
    fn a_row_after_a_later_one_is_an_error_and_not_left_out() {
        let filled = Dimensions {
            start: (0, 1),
            end: (2, 2),
        };
        let swapped = vec![((2, 1), Value::Int(3)), ((1, 1), Value::Int(2))];
        assert!(matches!(lines(filled, swapped), Err(Error::OutOfOrder)));
        // As in a workbook that was written between the two readings.
        let before = vec![((0, 0), Value::Int(1))];
        assert!(matches!(lines(filled, before), Err(Error::OutOfOrder)));
    }

    /// A file of a few hundred bytes can name a cell in row four billion.
    #[test]
    fn a_cell_farther_out_than_a_sheet_goes_is_refused_before_anything_is_written() {
        let filled = Dimensions {
            start: (0, 0),
            end: (0, 0),
        };
        for far in [(MOST_ROWS, 0), (0, MOST_COLUMNS), (u32::MAX, u32::MAX)] {
            let cells = vec![((0, 0), Value::Int(1)), (far, Value::Int(2))];
            assert!(matches!(lines(filled, cells), Err(Error::OutOfRange)), "{far:?}");
            // A cell with nothing in it is no cell there.
            assert!(lines(filled, vec![(far, Value::Empty)]).is_ok(), "{far:?}");
        }
        let last = (MOST_ROWS - 1, MOST_COLUMNS - 1);
        assert!(in_a_sheet(last).is_ok());

        // An .xlsx's reader refuses such a cell itself, the others' readers take it. Whoever does, no file is written.
        let dir = Scratch::new("sheet-csv-far");
        let (book, csv) = (dir.join("far.xlsx"), dir.join("far.csv"));
        let rows =
            r#"<row r="1"><c r="A1"><v>1</v></c></row><row r="4000000000"><c r="A4000000000"><v>2</v></c></row>"#;
        write_workbook(&book, &[("Far", rows)]);
        fs::write(&csv, "kept").unwrap();
        assert!(save(&book, "Far", &csv).is_err());
        assert_eq!(fs::read_to_string(&csv).unwrap(), "kept");
    }

    #[test]
    fn a_number_keeps_the_digits_a_spreadsheet_does() {
        for (number, written) in [
            (0., "0"),
            (-0., "0"),
            (3., "3"),
            (-2.5, "-2.5"),
            (0.1 + 0.2, "0.3"),
            (1. / 3., "0.333333333333333"),
            (0.000_012_345_678_9, "0.0000123456789"),
            (1.5e-9, "1.5e-9"),
            (123_456_789_012_345., "123456789012345"),
            (1e20, "1e20"),
        ] {
            assert_eq!(exact(number), written);
        }
    }

    /// The whole sheet is saved, with the rows, the columns and the ends of texts that the preview leaves out.
    #[test]
    fn a_sheet_is_saved_whole() {
        let dir = Scratch::new("sheet-csv-whole");
        let (rows, columns) = (MAX_ROWS + 5, MAX_COLS + 3);
        let long = "a long text, ".repeat(400);
        let mut xml = String::new();
        for row in 0..rows {
            write!(xml, "<row>").unwrap();
            for column in 0..columns {
                write!(xml, "<c><v>{}</v></c>", row * 1000 + column).unwrap();
            }
            write!(xml, r#"<c t="str"><v>{long}</v></c></row>"#).unwrap();
        }
        let (workbook, saved) = (dir.join("ملف.xlsx"), dir.join("out.csv"));
        write_workbook(&workbook, &[("Summary", ""), ("All", &xml)]);
        let shown = workbook_preview(&workbook, "xlsx", Some(1)).unwrap().table;
        assert_eq!((shown.rows.len(), shown.columns.len()), (MAX_ROWS, MAX_COLS));
        assert!(!shown.named);

        save(&workbook, "All", &saved).unwrap();
        let read = records(&saved);
        assert_eq!(read.len(), rows);
        for (row, cells) in read.iter().enumerate() {
            assert_eq!(cells.len(), columns + 1, "row {row}");
            assert_eq!(cells[0], (row * 1000).to_string());
            assert_eq!(cells[columns - 1], (row * 1000 + columns - 1).to_string());
            assert_eq!(cells[columns], long);
        }
        save(&workbook, "Summary", &saved).unwrap();
        assert_eq!(fs::read(&saved).unwrap(), UTF_8_MARK, "nothing is in this one");
    }

    /// A workbook of OpenDocument's is read whole first, and saved the same.
    #[test]
    fn an_opendocument_sheet_is_saved_too() {
        let dir = Scratch::new("sheet-csv-ods");
        let workbook = dir.join("book.ods");
        let space = "urn:oasis:names:tc:opendocument:xmlns";
        let text = |text: &str| {
            format!(r#"<table:table-cell office:value-type="string"><text:p>{text}</text:p></table:table-cell>"#)
        };
        let content = format!(
            r#"<?xml version="1.0"?><office:document-content xmlns:office="{space}:office:1.0"
            xmlns:table="{space}:table:1.0" xmlns:text="{space}:text:1.0"><office:body><office:spreadsheet>
            <table:table table:name="One"><table:table-row>{}{}</table:table-row><table:table-row>{}
            <table:table-cell office:value-type="float" office:value="2.5"/></table:table-row></table:table>
            </office:spreadsheet></office:body></office:document-content>"#,
            text("name"),
            text("size"),
            text("beta")
        );
        write_zip(
            &workbook,
            &[
                ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
                ("META-INF/manifest.xml", "<manifest:manifest/>"),
                ("content.xml", &content),
            ],
        );
        let shown = workbook_preview(&workbook, "ods", None).unwrap().table;
        assert!(shown.named);
        assert_eq!((shown.total_rows, shown.total_columns), (1, 2));
        let saved = dir.join("out.csv");
        save(&workbook, "One", &saved).unwrap();
        assert_eq!(records(&saved), [["name", "size"], ["beta", "2.5"]]);
    }

    /// The file that is there stays as it is until the new one is whole, and a failed save leaves nothing beside it.
    #[test]
    fn a_save_that_fails_leaves_the_file_that_was_there() {
        let dir = Scratch::new("sheet-csv-fails");
        let (workbook, saved) = (dir.join("book.xlsx"), dir.join("out.csv"));
        let row = |number: usize| format!(r#"<row r="{number}"><c r="A{number}"><v>{number}</v></c></row>"#);
        let swapped = format!("{}{}{}", row(1), row(3), row(2));
        write_workbook(&workbook, &[("Good", &row(1)), ("Swapped", &swapped)]);
        fs::write(&saved, "from before").unwrap();
        assert!(matches!(save(&workbook, "Swapped", &saved), Err(Error::OutOfOrder)));
        assert!(matches!(save(&workbook, "None such", &saved), Err(Error::Xlsx(_))));
        assert_eq!(fs::read_to_string(&saved).unwrap(), "from before");
        assert_eq!(
            fs::read_dir(&*dir).unwrap().count(),
            2,
            "no file that was begun is left"
        );

        save(&workbook, "Good", &saved).unwrap();
        assert_eq!(records(&saved), [["1"]]);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2);
    }

    /// One far cell in every row is not a file of gigabytes: the fields are counted as they are written, and the
    /// save stops at the cap.
    #[test]
    fn a_workbook_whose_lines_pass_the_cap_is_refused_and_leaves_no_file() {
        let dir = Scratch::new("sheet-csv-cap");
        let (workbook, saved) = (dir.join("cap.xlsx"), dir.join("cap.csv"));
        let mut rows = String::new();
        for row in 1..=6105 {
            write!(
                rows,
                r#"<row r="{row}"><c r="A{row}"><v>1</v></c><c r="XFD{row}"><v>2</v></c></row>"#
            )
            .unwrap();
        }
        write_workbook(&workbook, &[("All", &rows)]);
        assert!(matches!(save(&workbook, "All", &saved), Err(Error::TooManyFields)));
        assert!(!saved.exists());
        assert_eq!(
            fs::read_dir(&*dir).unwrap().count(),
            1,
            "no file that was begun is left"
        );
    }

    #[test]
    fn the_file_is_called_as_the_workbook_and_as_the_sheet_where_there_are_others() {
        assert_eq!(csv_name("Budget 2026.xlsx", None), "Budget 2026.csv");
        assert_eq!(csv_name("a.b.xlsx", Some("Q1")), "a.b - Q1.csv");
        assert_eq!(csv_name("ملف.ods", Some("المبيعات")), "ملف - المبيعات.csv");
        assert_eq!(csv_name("Book.ods", Some(r#"in/out\"<x>|"#)), "Book - in_out___x__.csv");
        assert_eq!(csv_name("Book.ods", Some("ends with. ")), "Book - ends with.csv");
    }
}
