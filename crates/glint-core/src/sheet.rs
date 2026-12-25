//! Spreadsheets as the preview's tables, without Office: Excel's workbooks (.xlsx, .xlsm, .xlsb, .xls) and
//! OpenDocument's (.ods) through calamine, a sheet at a time. The preview reads the first 1,000 rows and 200
//! columns; an .xlsx or .xlsb sheet is streamed, so a big one isn't read whole. A sheet is saved as a CSV file from a
//! reading of its own (`csv.rs`). Searching inside documents loads a workbook whole (doctext.rs), as typed cells.

mod csv;

pub use csv::{csv_name, save_as_csv};

use crate::data_lens::{ColumnKind, MAX_COLS, MAX_ROWS, TableColumn, TablePreview, cut, letters};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::said;
use calamine::{
    Data, DataRef, Dimensions, ExcelDateTime, Ods, OdsError, Reader, SheetVisible, Xls, XlsError, Xlsb, XlsbError,
    Xlsx, XlsxError,
};
use glint_model::english;
use glint_model::num::saturating_i64;
use quick_xml::events::{BytesStart, Event};
use std::fs::File;
use std::io::{self, BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// .xls and .ods sheets are read whole, so not past this size.
const MAX_WHOLE: u64 = 64 << 20;
/// The most a zip-based workbook may expand to: the memory a document gets in its worker process
/// (`doctext::worker`). A few MB of zip can hold gigabytes, so the declared sizes are checked before
/// the reader loads any of it.
const MAX_UNPACKED: u64 = 1 << 30;
/// The most cells one table of an .ods may hold: the area calamine builds for it, or the cells it keeps while it
/// reads (every row up to its last non-empty cell). A preview shows 1,000 rows and 200 columns, and each cell takes
/// 32 bytes, its formula 24 more.
const MOST_CELLS: u64 = 1_000_000;
/// The most cells all the tables of an .ods may hold together: calamine keeps every table of the workbook, so
/// many tables each just under [`MOST_CELLS`] would still be gigabytes.
const MOST_CELLS_ALL: u64 = 4_000_000;

/// Why a spreadsheet couldn't be read, said in the interface's language with the reader's words in it as it gives
/// them.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file's extension is none that Glint reads as a spreadsheet. Holds the extension.
    #[error("{}", said(english!("Glint doesn't read .{extension} files as spreadsheets."), &[("extension", .0.as_str())]))]
    NotASpreadsheet(String),
    /// The workbook is over the size limit.
    #[error(
        "{}",
        said(english!("This workbook is over {size} MB, too big to preview: open it to read it."), &[("size", &(MAX_WHOLE >> 20).to_string())])
    )]
    TooBig,
    /// The workbook expands to more than `MAX_UNPACKED`.
    #[error(
        "{}",
        said(english!("This workbook expands to more than {size} MB, too big to preview: open it to read it."), &[("size", &(MAX_UNPACKED >> 20).to_string())])
    )]
    TooLarge,
    /// The tables of the workbook cover more cells than a preview reads.
    #[error("{}", said(english!("This workbook has too many cells to preview: open it to read it."), &[]))]
    TooManyCells,
    /// Every sheet is hidden or there are none.
    #[error("{}", said(english!("This workbook has no sheet to show."), &[]))]
    NoSheet,
    /// A row of the sheet comes after a later one, which no program writes.
    #[error("{}", said(english!("The rows of this sheet are out of order, so it can't be saved as a CSV file."), &[]))]
    OutOfOrder,
    /// A cell of the sheet is farther out than any program puts one.
    #[error(
        "{}",
        said(english!("This sheet has a cell farther out than spreadsheets go, so it can't be saved as a CSV file."), &[])
    )]
    OutOfRange,
    /// The sheet has more fields than a CSV file may hold, counted as its lines are written.
    #[error("{}", said(english!("This sheet has too many fields, so it can't be saved as a CSV file."), &[]))]
    TooManyFields,
    /// The `.xlsx` reader failed.
    #[error("{}", unreadable(.0))]
    Xlsx(XlsxError),
    /// The `.xlsb` reader failed.
    #[error("{}", unreadable(.0))]
    Xlsb(XlsbError),
    /// The `.xls` reader failed.
    #[error("{}", unreadable(.0))]
    Xls(XlsError),
    /// The `.ods` reader failed.
    #[error("{}", unreadable(.0))]
    Ods(OdsError),
    /// The file couldn't be read.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

impl Error {
    /// What the reader of the workbook's format says, for one that it couldn't read.
    #[must_use]
    pub fn of_reader(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Xlsx(error) => Some(error),
            Error::Xlsb(error) => Some(error),
            Error::Xls(error) => Some(error),
            Error::Ods(error) => Some(error),
            _ => None,
        }
    }

    /// Whether the workbook opens only with a password, which none of the readers takes.
    #[must_use]
    pub fn wants_password(&self) -> bool {
        matches!(
            self,
            Error::Xlsx(XlsxError::Password) | Error::Xls(XlsError::Password) | Error::Ods(OdsError::Password)
        )
    }
}

/// Why a workbook can't be read, the reader's words (`error`) in a sentence of Glint's.
fn unreadable(error: &dyn std::fmt::Display) -> String {
    said(
        english!("This workbook can't be read: {error}"),
        &[("error", &error.to_string())],
    )
}

/// A sheet of a workbook, as a table.
#[derive(Debug)]
pub struct SheetPreview {
    /// The sheet's cells, up to the preview's limits.
    pub table: TablePreview,
    /// A workbook's sheets that aren't hidden, in order, and the one shown.
    pub sheets: Vec<String>,
    /// The index in `sheets` of the sheet shown.
    pub sheet: usize,
}

/// A spreadsheet's sheet (the first one not hidden, unless `sheet` says which), as a table.
///
/// # Errors
///
/// When the workbook can't be opened or read, or the task fails.
pub async fn inspect_sheet(path: PathBuf, sheet: Option<usize>) -> Result<SheetPreview, Error> {
    spawn_blocking(move || {
        let started = Instant::now();
        let ext = extension(&path);
        let mut preview = workbook_preview(&path, &ext, sheet)?;
        preview.table.elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok(preview)
    })
    .await?
}

pub(crate) fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// A cell as calamine hands it over, either way.
enum Value<'a> {
    Empty,
    Text(&'a str),
    Iso(&'a str),
    Int(i64),
    Float(f64),
    Bool(bool),
    Date(ExcelDateTime),
    Error(String),
}

impl Value<'_> {
    /// Whether there is nothing to see in the cell. It can be there for its look, or for a formula that gives no text.
    fn is_empty(&self) -> bool {
        matches!(self, Value::Empty | Value::Text(""))
    }
}

/// A cell's row and column in its sheet, from zero.
type Place = (u32, u32);

impl<'a> From<&'a DataRef<'a>> for Value<'a> {
    fn from(d: &'a DataRef<'a>) -> Self {
        match d {
            DataRef::Empty => Value::Empty,
            DataRef::String(s) => Value::Text(s),
            DataRef::DateTimeIso(s) | DataRef::DurationIso(s) => Value::Iso(s),
            DataRef::SharedString(s) => Value::Text(s),
            DataRef::Int(i) => Value::Int(*i),
            DataRef::Float(f) => Value::Float(*f),
            DataRef::Bool(b) => Value::Bool(*b),
            DataRef::DateTime(d) => Value::Date(*d),
            DataRef::Error(e) => Value::Error(e.to_string()),
        }
    }
}

impl<'a> From<&'a Data> for Value<'a> {
    fn from(d: &'a Data) -> Self {
        match d {
            Data::Empty => Value::Empty,
            Data::String(s) => Value::Text(s),
            Data::DateTimeIso(s) | Data::DurationIso(s) => Value::Iso(s),
            Data::Int(i) => Value::Int(*i),
            Data::Float(f) => Value::Float(*f),
            Data::Bool(b) => Value::Bool(*b),
            Data::DateTime(d) => Value::Date(*d),
            Data::Error(e) => Value::Error(e.to_string()),
        }
    }
}

/// A cell, typed: what the table shows and what SQL gets. Dates are their text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Cell {
    Empty,
    Text(String),
    Int(i64),
    Float(f64),
    Bool(bool),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Empty,
    Number,
    Boolean,
    Text,
}

impl Cell {
    /// The cell, its text no longer than one of the preview has room for.
    fn of(value: Value<'_>) -> Cell {
        match value {
            Value::Text(s) if !s.is_empty() => Cell::Text(cut(s)),
            value => Cell::whole(value),
        }
    }

    /// The cell, however long its text is.
    fn whole(value: Value<'_>) -> Cell {
        match value {
            Value::Empty | Value::Text("") => Cell::Empty,
            Value::Text(s) => Cell::Text(s.to_owned()),
            // 2026-01-02T00:00:00 as 2026-01-02, a time after the date with a space.
            Value::Iso(s) => Cell::Text(
                s.strip_suffix("T00:00:00")
                    .map_or_else(|| s.replacen('T', " ", 1), str::to_string),
            ),
            Value::Int(i) => Cell::Int(i),
            Value::Float(f) => Cell::Float(f),
            Value::Bool(b) => Cell::Bool(b),
            Value::Date(d) => Cell::Text(date(&d)),
            Value::Error(e) => Cell::Text(e),
        }
    }

    pub(crate) fn kind(&self) -> Kind {
        match self {
            Cell::Empty => Kind::Empty,
            Cell::Int(_) | Cell::Float(_) => Kind::Number,
            Cell::Bool(_) => Kind::Boolean,
            Cell::Text(_) => Kind::Text,
        }
    }

    pub(crate) fn display(&self) -> String {
        match self {
            Cell::Empty => String::new(),
            Cell::Text(s) => s.clone(),
            Cell::Int(i) => i.to_string(),
            Cell::Float(f) => number(*f),
            Cell::Bool(b) => (if *b { "TRUE" } else { "FALSE" }).to_string(),
        }
    }
}

/// A number as a sheet shows it: whole ones without a point, others to 10 places without trailing zeros.
pub(crate) fn number(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e15 {
        return format!("{}", saturating_i64(f));
    }
    if f != 0.0 && (f.abs() < 1e-6 || f.abs() >= 1e15) {
        return format!("{f:e}");
    }
    let fixed = format!("{f:.10}");
    fixed.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A date as 2026-10-23, a time as 14:05:00, both when both are there; a duration as hours.
fn date(d: &ExcelDateTime) -> String {
    if d.is_duration() {
        let seconds = saturating_i64((d.as_f64() * 86400.0).round());
        return format!("{}:{:02}:{:02}", seconds / 3600, seconds % 3600 / 60, seconds % 60);
    }
    let (y, mo, da, h, mi, s, _) = d.to_ymd_hms_milli();
    let has_time = h != 0 || mi != 0 || s != 0;
    if d.as_f64() < 1.0 && has_time {
        format!("{h:02}:{mi:02}:{s:02}")
    } else if has_time {
        format!("{y:04}-{mo:02}-{da:02} {h:02}:{mi:02}:{s:02}")
    } else {
        format!("{y:04}-{mo:02}-{da:02}")
    }
}

/// The kind of a column's cells: numbers, booleans, or (mixed, or text) text.
pub(crate) fn kind_of<'a>(cells: impl Iterator<Item = &'a Cell>) -> Kind {
    cells
        .map(Cell::kind)
        .filter(|k| *k != Kind::Empty)
        .fold(Kind::Empty, |seen, k| match seen {
            Kind::Empty => k,
            s if s == k => s,
            _ => Kind::Text,
        })
}

/// A table read whole for SQL: its name, columns and typed rows.
pub(crate) struct Loaded {
    pub name: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
    /// The sheet's number for the first row of `rows` (1-based), and whether the row above it named the
    /// columns, for Documents search's labels.
    pub first: u32,
    pub header: bool,
}

/// The text that is kept of the cells of a sheet, in bytes. The long ones past it are cut.
const MOST_TEXT: usize = 8 << 20;

/// Cells gathered into rows (relative to the sheet's used range), at most `limit` rows (and a header)
/// and the first 200 columns.
struct Grid {
    start: Place,
    limit: usize,
    rows: Vec<Vec<Cell>>,
    /// How many columns those rows have, with the ones that aren't kept.
    columns: usize,
    /// A row came after those.
    goes_on: bool,
    /// How much more text there is room for.
    room: usize,
}

impl Grid {
    fn new(start: Place, limit: usize) -> Self {
        Grid {
            start,
            limit,
            rows: Vec::new(),
            columns: 0,
            goes_on: false,
            room: MOST_TEXT,
        }
    }

    /// Takes a cell; false once it's past the rows kept (cells come row by row). A cell before the
    /// sheet's start (a crafted dimension) is left out rather than taken for the first one.
    fn put(&mut self, (row, col): Place, value: Value<'_>) -> bool {
        if row < self.start.0 || col < self.start.1 {
            return true;
        }
        let (r, c) = ((row - self.start.0) as usize, (col - self.start.1) as usize);
        if r > self.limit {
            self.goes_on = true;
            return false;
        }
        self.columns = self.columns.max(c + 1);
        if c >= MAX_COLS {
            return true;
        }
        if self.rows.len() <= r {
            self.rows.resize_with(r + 1, Vec::new);
        }
        let line = &mut self.rows[r];
        if line.len() <= c {
            line.resize(c + 1, Cell::Empty);
        }
        line[c] = match value {
            Value::Text(text) if text.len() <= self.room => {
                self.room -= text.len();
                Cell::whole(value)
            }
            value => Cell::of(value),
        };
        true
    }

    /// Its column names and rows: the first row is the header when it's all text, else the columns are
    /// named A, B, C… Every row is as wide as the widest.
    fn split(self) -> (Vec<String>, Vec<Vec<Cell>>, bool) {
        let width = self.rows.iter().map(Vec::len).max().unwrap_or(0);
        let header = self.rows.first().is_some_and(|first| {
            first.iter().any(|c| c.kind() == Kind::Text)
                && first.iter().all(|c| matches!(c.kind(), Kind::Text | Kind::Empty))
        });
        let mut rows = self.rows.into_iter();
        let names = match header.then(|| rows.next()).flatten() {
            Some(first) => (0..width)
                .zip(self.start.1..)
                .map(|(c, column)| {
                    first
                        .get(c)
                        .map(|name| cut(&name.display()))
                        .filter(|t| !t.is_empty())
                        .unwrap_or_else(|| letters(column))
                })
                .collect(),
            None => (self.start.1..).take(width).map(letters).collect(),
        };
        let rows = rows
            .take(self.limit)
            .map(|mut r| {
                r.resize(width, Cell::Empty);
                r
            })
            .collect();
        (names, rows, header)
    }

    /// The table, of a sheet that says it has so many rows and columns. Some say fewer than they have, or nothing: then
    /// what was read counts.
    fn table(self, format: &'static str, (said_rows, said_columns): (u64, u64)) -> TablePreview {
        let (read_rows, read_columns, goes_on) = (self.rows.len() as u64, self.columns as u64, self.goes_on);
        let start = self.start.0;
        let (names, rows, header) = self.split();
        let columns = names
            .into_iter()
            .enumerate()
            .map(|(c, name)| TableColumn {
                name,
                kind: column_kind(kind_of(rows.iter().map(|r| &r[c]))),
            })
            .collect();
        let [said_rows, read_rows] = [said_rows, read_rows].map(|rows| rows.saturating_sub(u64::from(header)));
        TablePreview {
            format,
            columns,
            named: header,
            rows: rows.iter().map(|r| r.iter().map(Cell::display).collect()).collect(),
            first: first_row(start, header),
            total_rows: said_rows.max(read_rows),
            total_columns: said_columns.max(read_columns),
            goes_on: goes_on && said_rows <= read_rows,
            read_as: None,
            elapsed_ms: 0.0,
        }
    }
}

fn column_kind(kind: Kind) -> ColumnKind {
    match kind {
        Kind::Number => ColumnKind::Number,
        Kind::Boolean => ColumnKind::Boolean,
        _ => ColumnKind::Text,
    }
}

fn rows_in(d: &Dimensions) -> (u64, u64) {
    // An .xlsb's BrtWsDim is read raw, so its start can come after its end.
    let d = Dimensions::new(d.start, d.end);
    (u64::from(d.end.0 - d.start.0) + 1, u64::from(d.end.1 - d.start.1) + 1)
}

/// A workbook open, whichever kind.
enum Book {
    Xlsx(Xlsx<BufReader<File>>),
    Xlsb(Xlsb<BufReader<File>>),
    Xls(Xls<BufReader<File>>),
    Ods(Ods<BufReader<File>>),
}

impl Book {
    /// Opens the workbook at `path`, as its extension says.
    ///
    /// # Errors
    ///
    /// When the file is too big for its format, can't be opened, or isn't the format its extension says.
    fn open(path: &Path, ext: &str) -> Result<Book, Error> {
        let file = || File::open(path).map(BufReader::new);
        // Every workbook is capped by its size on disk, and the zip-based ones by what they declare inside.
        let small = || match std::fs::metadata(path) {
            Ok(m) if m.len() > MAX_WHOLE => Err(Error::TooBig),
            _ => Ok(()),
        };
        Ok(match ext {
            "xlsx" | "xlsm" | "xltx" | "xltm" | "xlam" => {
                small()?;
                within_unpacked(path)?;
                Book::Xlsx(Xlsx::new(file()?).map_err(Error::Xlsx)?)
            }
            "xlsb" => {
                small()?;
                within_unpacked(path)?;
                Book::Xlsb(Xlsb::new(file()?).map_err(Error::Xlsb)?)
            }
            "xls" | "xla" | "xlt" => {
                small()?;
                Book::Xls(Xls::new(file()?).map_err(Error::Xls)?)
            }
            "ods" => {
                small()?;
                within_unpacked(path)?;
                Book::Ods(Ods::new(file()?).map_err(Error::Ods)?)
            }
            other => return Err(Error::NotASpreadsheet(other.to_string())),
        })
    }

    fn format(&self) -> &'static str {
        match self {
            Book::Xlsx(_) => "Excel",
            Book::Xlsb(_) => "Excel binary",
            Book::Xls(_) => "Excel 97–2003",
            Book::Ods(_) => "OpenDocument",
        }
    }

    /// Its sheets one can see, as Excel shows them (hidden ones aren't offered).
    fn sheets(&self) -> Vec<String> {
        let metadata = match self {
            Book::Xlsx(b) => b.sheets_metadata(),
            Book::Xlsb(b) => b.sheets_metadata(),
            Book::Xls(b) => b.sheets_metadata(),
            Book::Ods(b) => b.sheets_metadata(),
        };
        metadata
            .iter()
            .filter(|s| s.visible == SheetVisible::Visible)
            .map(|s| s.name.clone())
            .collect()
    }

    /// A sheet's first `limit` rows (and a header), and its rows and columns in all.
    ///
    /// # Errors
    ///
    /// When the sheet can't be read.
    fn grid(&mut self, name: &str, limit: usize) -> Result<(Grid, u64, u64), Error> {
        let mut said = (0, 0);
        let begin = |area: Dimensions| {
            said = rows_in(&area);
            Grid::new(Dimensions::new(area.start, area.end).start, limit)
        };
        let grid = self.read(name, begin, |grid, at, value| Ok(grid.put(at, value)))?;
        Ok((grid, said.0, said.1))
    }

    /// Reads a sheet into what `begin` makes of the area that it says its cells are in. `put` takes one cell after the
    /// other, row by row, and says whether it takes more.
    ///
    /// # Errors
    ///
    /// When the sheet can't be read, or `put` fails.
    fn read<T>(
        &mut self,
        name: &str,
        begin: impl FnOnce(Dimensions) -> T,
        put: impl Fn(&mut T, Place, Value<'_>) -> Result<bool, Error>,
    ) -> Result<T, Error> {
        macro_rules! streamed {
            ($book:expr, $error:path) => {{
                let mut cells = $book.worksheet_cells_reader(name).map_err($error)?;
                let mut taken = begin(cells.dimensions());
                while let Some(cell) = cells.next_cell().map_err($error)? {
                    if !put(&mut taken, cell.get_position(), Value::from(cell.get_value()))? {
                        break;
                    }
                }
                taken
            }};
        }
        macro_rules! whole {
            ($book:expr, $error:path) => {{
                let range = $book.worksheet_range(name).map_err($error)?;
                let [start, end] = [range.start(), range.end()].map(Option::unwrap_or_default);
                let mut taken = begin(Dimensions { start, end });
                'cells: for (cells, row) in range.rows().zip(start.0..) {
                    for (value, column) in cells.iter().zip(start.1..) {
                        if !put(&mut taken, (row, column), Value::from(value))? {
                            break 'cells;
                        }
                    }
                }
                taken
            }};
        }
        Ok(match self {
            Book::Xlsx(b) => streamed!(b, Error::Xlsx),
            Book::Xlsb(b) => streamed!(b, Error::Xlsb),
            Book::Xls(b) => whole!(b, Error::Xls),
            Book::Ods(b) => whole!(b, Error::Ods),
        })
    }
}

/// Refuses a zip-based workbook whose entries declare more than [`MAX_UNPACKED`] bytes between them, before
/// any of it is read. A file that isn't a zip is left for the reader to refuse in its own words.
///
/// # Errors
///
/// [`Error::TooLarge`] when the declared sizes add up past the cap.
fn within_unpacked(path: &Path) -> Result<(), Error> {
    let Ok(file) = File::open(path) else {
        return Ok(());
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return Ok(());
    };
    let mut total = 0u64;
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index_raw(index) else {
            continue;
        };
        total = total.saturating_add(entry.size());
        if total > MAX_UNPACKED {
            return Err(Error::TooLarge);
        }
    }
    Ok(())
}

/// Refuses an .ods whose tables hold more cells than a preview reads ([`MOST_CELLS`], [`MOST_CELLS_ALL`]), before
/// calamine builds them. A file that isn't a zip, or that has no `content.xml`, is left for the reader to refuse in
/// its own words.
///
/// # Errors
///
/// [`Error::TooManyCells`] when the tables' area is over the cap.
fn within_ods_cells(path: &Path) -> Result<(), Error> {
    let Ok(file) = File::open(path) else {
        return Ok(());
    };
    let Ok(mut archive) = zip::ZipArchive::new(file) else {
        return Ok(());
    };
    let Ok(content) = archive.by_name("content.xml") else {
        return Ok(());
    };
    // Past what a workbook may expand to, the reader refuses it anyway: no more of it is decompressed here.
    let mut reader = quick_xml::Reader::from_reader(BufReader::new(content.take(MAX_UNPACKED)));
    // As calamine reads it: a workbook cut short is refused there, not here.
    reader.config_mut().check_end_names = false;
    let mut buf = Vec::new();
    let mut tables = Tables::default();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => tables.start(&e),
            Ok(Event::Empty(e)) => {
                tables.start(&e);
                tables.end(e.local_name().into_inner());
            }
            Ok(Event::End(e)) => tables.end(e.local_name().into_inner()),
            Ok(Event::Text(t)) => tables.text(&t.into_inner()),
            // A reference stands for a character, which is text.
            Ok(Event::GeneralRef(_)) => tables.holds_text(),
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
        if tables.over {
            return Err(Error::TooManyCells);
        }
        buf.clear();
    }
    Ok(())
}

/// An attribute's value as a number, by its local name: 1 when it's not there or isn't one. A repeat past
/// [`MOST_CELLS`] is taken as that: it is over the cap whatever it is repeated with.
fn repeated(e: &BytesStart<'_>, name: &str) -> u64 {
    e.attributes()
        .flatten()
        .find(|a| a.key.local_name().into_inner() == name)
        .and_then(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok())
        .and_then(|value| value.parse().ok())
        .unwrap_or(1)
        .clamp(1, MOST_CELLS)
}

/// Whether a cell's attributes alone hold something: a value of any kind, a type, or a formula. What is written
/// inside the cell is taken as it is read (`Tables::text`).
fn holds_a_value(e: &BytesStart<'_>) -> bool {
    e.attributes().flatten().any(|a| {
        matches!(
            a.key.local_name().into_inner(),
            "value" | "boolean-value" | "date-value" | "time-value" | "string-value" | "value-type" | "formula"
        )
    })
}

/// The dense area calamine would build for each table of an .ods, counted as its rows and cells are read.
///
/// A table's area is the rows from its first to its last row that hold something (the empty rows between them
/// too) times the columns up to its farthest cell that holds something, counted from 0: calamine keeps every
/// row's cells up to its last non-empty one, the empty cells before it too, before it makes the area dense.
/// Repeats count expanded, up to [`MOST_CELLS`].
#[derive(Default)]
struct Tables {
    /// How deep in tables the scan is (a table inside a cell).
    depth: usize,
    /// The rows before the row being read, and how many rows it repeats.
    rows: u64,
    repeat: u64,
    /// The first and last row that hold something.
    first: Option<u64>,
    last: u64,
    /// The column reached in the row being read.
    column: u64,
    /// The last column that holds something, in the table.
    col_max: u64,
    /// The first and last column that hold something, in the row being read.
    row_min: Option<u64>,
    row_max: u64,
    /// The cells being read, innermost last: where each starts, how many columns it repeats, and whether it holds
    /// something.
    cells: Vec<(u64, u64, bool)>,
    /// The cells of every table before this one.
    total: u64,
    /// A table was found with more cells than a preview reads.
    over: bool,
}

impl Tables {
    /// Takes a start or empty element.
    fn start(&mut self, e: &BytesStart<'_>) {
        match e.local_name().into_inner() {
            "table" => {
                if self.depth == 0 {
                    (self.rows, self.first, self.col_max) = (0, None, 0);
                }
                self.depth += 1;
            }
            "table-row" if self.depth > 0 => {
                self.repeat = repeated(e, "number-rows-repeated");
                (self.row_min, self.row_max, self.column) = (None, 0, 0);
            }
            "table-cell" | "covered-table-cell" if self.depth > 0 => {
                let repeats = repeated(e, "number-columns-repeated");
                self.cells.push((self.column, repeats, holds_a_value(e)));
                self.column = self.column.saturating_add(repeats);
            }
            _ => {}
        }
    }

    /// Takes an end element, by its local name.
    fn end(&mut self, name: &str) {
        match name {
            "table" if self.depth > 0 => {
                self.depth -= 1;
                if self.depth == 0 {
                    self.count_table();
                }
            }
            "table-row" if self.depth > 0 => self.count_row(),
            "table-cell" | "covered-table-cell" if self.depth > 0 => self.count_cell(),
            _ => {}
        }
    }

    /// Text inside the cell being read: any that isn't only spaces means it holds something.
    fn text(&mut self, text: &str) {
        if text.bytes().any(|b| !b.is_ascii_whitespace()) {
            self.holds_text();
        }
    }

    /// The cell being read holds something.
    fn holds_text(&mut self) {
        if let Some((_, _, holds)) = self.cells.last_mut() {
            *holds = true;
        }
    }

    /// The row read: its repeats are counted, and so is its place in the table's area.
    fn count_row(&mut self) {
        // A row that ends with a cell still open (a file cut short) keeps what it had.
        while !self.cells.is_empty() {
            self.count_cell();
        }
        if self.row_min.is_some() {
            self.first.get_or_insert(self.rows);
            self.last = self.rows.saturating_add(self.repeat).saturating_sub(1);
            self.col_max = self.col_max.max(self.row_max);
        }
        self.rows = self.rows.saturating_add(self.repeat);
    }

    /// The cell read: one that holds something widens its row.
    fn count_cell(&mut self) {
        if let Some((at, repeats, true)) = self.cells.pop() {
            self.row_min.get_or_insert(at);
            self.row_max = self.row_max.max(at.saturating_add(repeats).saturating_sub(1));
        }
    }

    /// The table read: over the cap when its rows times its columns is, or all the tables' cells are.
    fn count_table(&mut self) {
        if let Some(first) = self.first {
            let rows = self.last - first + 1;
            // From 0: calamine keeps a row's empty cells up to its last non-empty one, so a value far to
            // the right costs the whole width of its row, not only the columns between values.
            let columns = self.col_max.saturating_add(1);
            let area = rows.saturating_mul(columns);
            self.total = self.total.saturating_add(area);
            self.over |= area > MOST_CELLS || self.total > MOST_CELLS_ALL;
        }
    }
}

/// A sheet's table (the first one not hidden, unless `sheet` says which) and the workbook's sheet names.
///
/// # Errors
///
/// When the workbook can't be opened, has no such sheet, or the sheet can't be read.
fn workbook_preview(path: &Path, ext: &str, sheet: Option<usize>) -> Result<SheetPreview, Error> {
    // An .ods is read whole, every table of it, into a dense range: a few KB of repeated rows and columns can
    // ask for millions of cells. Its area is counted before it is built.
    if ext == "ods" {
        within_ods_cells(path)?;
    }
    let mut book = Book::open(path, ext)?;
    let sheets = book.sheets();
    let at = sheet.unwrap_or(0).min(sheets.len().saturating_sub(1));
    let name = sheets.get(at).cloned().ok_or(Error::NoSheet)?;
    let (grid, rows, columns) = book.grid(&name, MAX_ROWS)?;
    Ok(SheetPreview {
        table: grid.table(book.format(), (rows, columns)),
        sheets,
        sheet: at,
    })
}

/// The sheet's number of its first row kept (1-based), and of its first row of data when a header is above it.
/// The start comes from the file's dimension, so it saturates rather than wraps.
fn first_row(start: u32, header: bool) -> u32 {
    start.saturating_add(1).saturating_add(u32::from(header))
}

/// Every sheet one can see, whole (up to `limit` rows each), for SQL.
///
/// # Errors
///
/// When the workbook can't be opened or a sheet can't be read.
pub(crate) fn load_workbook(path: &Path, limit: usize) -> Result<Vec<Loaded>, Error> {
    let mut book = Book::open(path, &extension(path))?;
    let mut tables = Vec::new();
    for name in book.sheets() {
        let (grid, _, _) = book.grid(&name, limit)?;
        let start = grid.start.0;
        let (columns, rows, header) = grid.split();
        tables.push(Loaded {
            name,
            columns,
            rows,
            first: first_row(start, header),
            header,
        });
    }
    Ok(tables)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_numbers_and_dates_as_a_sheet_does() {
        use calamine::ExcelDateTimeType::{DateTime, TimeDelta};
        assert_eq!(number(3.0), "3");
        assert_eq!(number(0.1 + 0.2), "0.3");
        assert_eq!(number(1234.5678), "1234.5678");
        assert_eq!(number(-2.5), "-2.5");
        assert_eq!(number(1e20), "1e20");
        assert_eq!(number(1.5e-9), "1.5e-9");
        assert_eq!(date(&ExcelDateTime::new(45943.0, DateTime, false)), "2025-10-13");
        assert_eq!(
            date(&ExcelDateTime::new(45943.5, DateTime, false)),
            "2025-10-13 12:00:00"
        );
        assert_eq!(date(&ExcelDateTime::new(0.25, DateTime, false)), "06:00:00");
        assert_eq!(date(&ExcelDateTime::new(1.5, TimeDelta, false)), "36:00:00");
        assert_eq!(
            Cell::of(Value::Iso("2026-01-02T00:00:00")),
            Cell::Text("2026-01-02".into())
        );
        assert_eq!(
            Cell::of(Value::Iso("2026-01-02T08:30:00")),
            Cell::Text("2026-01-02 08:30:00".into())
        );
    }

    #[test]
    fn says_why_a_workbook_cannot_be_read() {
        let dir = std::env::temp_dir().join(format!("glint-sheet-errors-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let open = |name: &str| workbook_preview(&dir.join(name), &extension(Path::new(name)), None);
        for name in ["bad.xlsx", "bad.xlsb", "bad.xls", "bad.ods"] {
            std::fs::write(dir.join(name), "not a workbook").unwrap();
            let error = open(name).err().unwrap().to_string();
            assert!(error.starts_with("This workbook can't be read: "), "{name}: {error}");
        }
        let big = File::create(dir.join("big.xls")).unwrap();
        big.set_len(MAX_WHOLE + 1).unwrap();
        assert!(matches!(open("big.xls"), Err(Error::TooBig)));
        assert!(matches!(open("missing.xlsx"), Err(Error::Io(_))));
        assert!(matches!(open("notes.txt"), Err(Error::NotASpreadsheet(ext)) if ext == "txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Writes a zip file of `parts` to `path`.
    fn write_zip(path: &Path, parts: &[(&str, &str)]) {
        use std::io::Write as _;
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, text) in parts {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    /// A table repeated past what a preview reads is refused before calamine builds it: a few hundred bytes of
    /// XML would be more than a million cells.
    #[test]
    fn a_workbook_with_more_cells_than_a_preview_reads_is_refused_before_it_is_built() {
        let dir = std::env::temp_dir().join(format!("glint-sheet-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("many.ods");
        let space = "urn:oasis:names:tc:opendocument:xmlns";
        // One row of a thousand columns, repeated twelve hundred times: 1.2 million cells of area.
        let content = format!(
            r#"<?xml version="1.0"?><office:document-content xmlns:office="{space}:office:1.0"
            xmlns:table="{space}:table:1.0"><office:body><office:spreadsheet>
            <table:table table:name="One">
            <table:table-row table:number-rows-repeated="1200">
            <table:table-cell office:value="1"/>
            <table:table-cell office:value="2" table:number-columns-repeated="999"/>
            </table:table-row></table:table>
            </office:spreadsheet></office:body></office:document-content>"#
        );
        write_zip(
            &path,
            &[
                ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
                ("META-INF/manifest.xml", "<manifest:manifest/>"),
                ("content.xml", &content),
            ],
        );
        let refused = workbook_preview(&path, "ods", None);
        let _ = std::fs::remove_dir_all(&dir);
        let read = refused
            .as_ref()
            .map(|preview| (preview.table.total_rows, preview.table.total_columns))
            .unwrap_or_default();
        assert!(matches!(refused, Err(Error::TooManyCells)), "it was read: {read:?}");
    }

    /// A row that keeps thousands of empty cells before its one value is refused too: calamine keeps every cell
    /// up to a row's last non-empty one before it makes the area dense, so the columns count from 0.
    #[test]
    fn a_row_that_keeps_many_empty_cells_before_one_value_is_refused() {
        let dir = std::env::temp_dir().join(format!("glint-sheet-far-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("far.ods");
        let space = "urn:oasis:names:tc:opendocument:xmlns";
        // A hundred rows of 16,384 cells each, only the last one holding a value: the area between the values
        // is one column wide, but calamine keeps 1.6 million cells before it builds it.
        let row = r#"<table:table-row><table:table-cell table:number-columns-repeated="16383"/><table:table-cell office:value="1"/></table:table-row>"#;
        let content = format!(
            r#"<?xml version="1.0"?><office:document-content xmlns:office="{space}:office:1.0"
            xmlns:table="{space}:table:1.0"><office:body><office:spreadsheet>
            <table:table table:name="One">{rows}</table:table>
            </office:spreadsheet></office:body></office:document-content>"#,
            rows = row.repeat(100)
        );
        write_zip(
            &path,
            &[
                ("mimetype", "application/vnd.oasis.opendocument.spreadsheet"),
                ("META-INF/manifest.xml", "<manifest:manifest/>"),
                ("content.xml", &content),
            ],
        );
        let refused = workbook_preview(&path, "ods", None);
        let _ = std::fs::remove_dir_all(&dir);
        let read = refused
            .as_ref()
            .map(|preview| (preview.table.total_rows, preview.table.total_columns))
            .unwrap_or_default();
        assert!(matches!(refused, Err(Error::TooManyCells)), "it was read: {read:?}");
    }

    /// Every table of a workbook adds to one budget: calamine keeps them all, so four just under the cap leave
    /// no room for a fifth.
    #[test]
    fn the_tables_of_a_workbook_share_one_cell_budget() {
        let mut tables = Tables {
            first: Some(0),
            last: 999,
            col_max: 999,
            ..Tables::default()
        };
        for _ in 0..4 {
            tables.count_table();
        }
        assert!(!tables.over, "four tables of a million cells are the budget");
        tables.count_table();
        assert!(tables.over, "a fifth is past it");
    }

    /// What the preview takes for a workbook by its extension, this module opens as one.
    #[test]
    fn every_workbook_the_preview_shows_has_a_reader() {
        let missing = std::env::temp_dir().join("glint-sheet-no-such-workbook");
        for extension in glint_model::file_types::WORKBOOKS {
            let opened = Book::open(&missing, extension);
            assert!(matches!(opened, Err(Error::Io(_))), "{extension}");
        }
    }

    /// A workbook whose entries say they expand past the cap is refused before the reader loads any of it:
    /// a few MB of zip can hold gigabytes.
    #[test]
    fn a_workbook_that_expands_too_far_is_refused_before_it_is_read() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("glint-sheet-bomb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bomb.xlsx");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        zip.start_file("xl/sharedStrings.xml", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"<sst/>").unwrap();
        zip.finish().unwrap();
        // Both size fields say the entry expands to 2 GB, as a bomb's do.
        let mut bytes = std::fs::read(&path).unwrap();
        let declared = 2u32 << 30;
        let local = bytes.windows(4).position(|w| w == b"PK\x03\x04").unwrap();
        let central = bytes.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        bytes[local + 22..local + 26].copy_from_slice(&declared.to_le_bytes());
        bytes[central + 24..central + 28].copy_from_slice(&declared.to_le_bytes());
        std::fs::write(&path, &bytes).unwrap();
        assert!(matches!(Book::open(&path, "xlsx"), Err(Error::TooLarge)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A cell is whole, to be copied. A sheet of nothing but long ones doesn't fill the memory for it.
    #[test]
    fn long_cells_are_whole_while_there_is_room_for_them() {
        let mut grid = Grid::new((0, 0), MAX_ROWS);
        let long = "x".repeat(3000);
        grid.room = long.len();
        for row in 0..2 {
            assert!(grid.put((row, 0), Value::Text(&long)));
        }
        let kept = |row: usize| &grid.rows[row][0];
        assert_eq!(kept(0), &Cell::Text(long.clone()));
        assert_eq!(kept(1), &Cell::Text(cut(&long)));
    }

    #[test]
    fn makes_a_header_of_a_first_row_of_text() {
        let mut grid = Grid::new((0, 0), MAX_ROWS);
        for (pos, value) in [
            ((0, 0), Value::Text("Name")),
            ((0, 1), Value::Text("Size")),
            ((1, 0), Value::Text("a.txt")),
            ((1, 1), Value::Int(12)),
            ((2, 0), Value::Text("b.png")),
            ((2, 1), Value::Float(3.5)),
        ] {
            assert!(grid.put(pos, value));
        }
        let table = grid.table("Excel", (3, 2));
        assert_eq!(table.total_rows, 2, "the rows of data, without the header");
        assert_eq!(table.first, 2, "the header is the sheet's first row");
        assert_eq!(
            table
                .columns
                .iter()
                .map(|c| (c.name.as_str(), c.kind))
                .collect::<Vec<_>>(),
            [("Name", ColumnKind::Text), ("Size", ColumnKind::Number)]
        );
        assert_eq!(table.rows, [["a.txt", "12"], ["b.png", "3.5"]]);

        let mut grid = Grid::new((4, 2), MAX_ROWS);
        grid.put((4, 2), Value::Int(1));
        grid.put((5, 3), Value::Bool(true));
        let table = grid.table("Excel", (900, 2));
        assert_eq!((table.total_rows, table.goes_on), (900, false));
        assert_eq!(table.first, 5);
        assert_eq!(
            table.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["C", "D"],
            "no header: the columns' letters"
        );
        assert_eq!(table.rows, [["1", ""], ["", "TRUE"]]);
    }

    /// Programs that write a sheet row by row leave its size out, or say it is one cell.
    #[test]
    fn a_sheet_that_does_not_say_its_size_is_as_large_as_what_was_read() {
        let mut grid = Grid::new((0, 0), 3);
        let most = u32::try_from(MAX_COLS).unwrap();
        let last = most + 4;
        for row in 0..=3 {
            for column in [0, most - 1, last] {
                assert!(grid.put((row, column), Value::Int(1)));
            }
        }
        let table = grid.table("Excel", (1, 1));
        assert_eq!((table.rows.len(), table.total_rows, table.goes_on), (3, 4, false));
        assert_eq!(
            (table.columns.len(), table.total_columns),
            (MAX_COLS, u64::from(last) + 1)
        );

        let mut grid = Grid::new((0, 0), 3);
        let put = (0..9).take_while(|&row| grid.put((row, 0), Value::Int(1))).count();
        assert_eq!(put, 4, "a header may be one of them");
        let table = grid.table("Excel", (0, 0));
        assert_eq!((table.rows.len(), table.total_rows, table.goes_on), (3, 4, true));
    }

    /// An .xlsb's dimension record is read raw: one whose columns end before they start must not underflow.
    #[test]
    fn a_reversed_dimension_is_read_as_a_range() {
        let raw = Dimensions {
            start: (0, 5),
            end: (1, 2),
        };
        assert_eq!(rows_in(&raw), (2, 4));
    }

    /// A cell before the sheet's declared start is not the sheet's first cell: it is left out, not
    /// folded into row 0 or column 0.
    #[test]
    fn a_cell_before_the_dimensions_start_is_left_out() {
        let mut grid = Grid::new((0, 5), MAX_ROWS);
        assert!(grid.put((0, 4), Value::Text("before")));
        assert!(grid.put((0, 5), Value::Int(1)));
        assert!(grid.put((0, 6), Value::Int(2)));
        let table = grid.table("Excel", (1, 2));
        assert_eq!(
            table.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(),
            ["F", "G"]
        );
        assert_eq!(table.rows, [["1", "2"]]);

        let mut grid = Grid::new((4, 2), MAX_ROWS);
        assert!(grid.put((3, 3), Value::Text("before")));
        assert!(grid.put((4, 2), Value::Int(1)));
        assert!(grid.put((5, 3), Value::Int(2)));
        let table = grid.table("Excel", (2, 2));
        assert_eq!(table.rows, [["1", ""], ["", "2"]]);
    }

    /// A crafted dimension that starts at the last row must not overflow the row label.
    #[test]
    fn a_dimension_at_the_last_row_does_not_overflow() {
        assert_eq!(first_row(u32::MAX, false), u32::MAX);
        assert_eq!(first_row(u32::MAX, true), u32::MAX);
        assert_eq!(first_row(0, false), 1);
        assert_eq!(first_row(4, true), 6);
    }

    #[test]
    fn stops_after_the_rows_it_keeps() {
        let mut grid = Grid::new((0, 0), MAX_ROWS);
        let kept = (0..5000u32)
            .take_while(|&r| grid.put((r, 0), Value::Int(i64::from(r))))
            .count();
        assert_eq!(kept, MAX_ROWS + 1);
        assert!(
            grid.put((0, u32::try_from(MAX_COLS).unwrap() + 5), Value::Int(1)),
            "columns past the cap are skipped, not the end"
        );
    }

    #[test]
    fn a_workbook_with_a_password_is_told_from_one_that_cannot_be_read() {
        for error in [
            Error::Xlsx(XlsxError::Password),
            Error::Xls(XlsError::Password),
            Error::Ods(OdsError::Password),
        ] {
            assert!(error.wants_password() && error.of_reader().is_some(), "{error}");
        }
        let broken = Error::Xlsx(XlsxError::FileNotFound("xl/workbook.xml".into()));
        assert!(!broken.wants_password());
        assert_eq!(
            broken.of_reader().map(ToString::to_string),
            Some(XlsxError::FileNotFound("xl/workbook.xml".into()).to_string())
        );
        for error in [Error::TooBig, Error::NoSheet, Error::Io(io::Error::other("gone"))] {
            assert!(!error.wants_password() && error.of_reader().is_none(), "{error}");
        }
    }

    /// Why a workbook can't be shown is said in the interface's language; the reader's words go in as it gives them.
    #[test]
    fn why_a_workbook_is_not_shown_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [
                Error::NotASpreadsheet("txt".into()),
                Error::TooBig,
                Error::TooLarge,
                Error::NoSheet,
                Error::Xlsx(XlsxError::FileNotFound("xl/workbook.xml".into())),
            ]
            .map(|error| error.to_string())
        });
        for text in &said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
    }
}
