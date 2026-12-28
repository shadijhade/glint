//! Text inside documents, for the search inside files: a PDF's pages (pdf-extract), Word's,
//! PowerPoint's and OpenDocument's paragraphs and slides (their XML), spreadsheets' rows (calamine) and
//! an EPUB's chapters, each line with where it is in its document ("p. 3", "slide 2", "Sales, row 7").
//!
//! A document can be anything, and a PDF reader can panic, overflow its stack or loop on a bad one, so
//! they're read in workers: Glint itself, started with --doc-worker, each in a job object (1 GB, no
//! child processes), a file at a time, given up on after 30 seconds. Their text is kept in memory
//! (256 MB of it, until no search has asked for it for a quarter of an hour), by path, size and date,
//! so searching the same documents again reads none, and nothing of it is written to disk.

mod cache;
pub(crate) mod formats;
pub(crate) mod pdf;
mod reading;
mod search;
mod walk;
mod worker;

use crate::host::async_runtime::JoinError;
use crate::said;
use crate::sheet::extension;
pub use formats::{Place, cell_in};
use formats::{epub, numbered, odf_slides, paragraphs, part, pdf, sheets, slides};
use glint_model::english;
use glint_model::file_types::NOTES;
pub use reading::{INSIDE, READABLE, Reading, picture};
pub(crate) use search::{pattern, search};
use std::io::{self, Read};
use std::path::Path;
pub use worker::{PdfPages, WorkerError, read_markdown, worker};
use zip::result::ZipError;

/// The documents that a search inside files can read, by extension.
const DOCUMENTS: &[&str] = &[
    "pdf", "docx", "docm", "dotx", "dotm", "pptx", "pptm", "ppsx", "potx", "xlsx", "xlsm", "xlsb", "xls", "ods", "odt",
    "ott", "odp", "epub",
];

/// The kinds of files, by extension, whose text is read here: documents, and with `pictures` those that Windows' OCR reads
/// (ocr.rs).
#[must_use]
pub fn kinds(pictures: bool) -> Vec<&'static str> {
    let pictures = if pictures { crate::ocr::PICTURES } else { &[] };
    [DOCUMENTS, pictures].concat()
}

/// A document bigger than this isn't read.
const MAX_FILE: u64 = 256 << 20;
/// A document's text past this is left out.
const MAX_TEXT: usize = 32 << 20;
/// A line longer than this is cut into lines this long (Results show a line's first 2,000 characters).
const MAX_LINE: usize = 2000;

/// A document's text: its lines, each with where it is in it.
pub type Lines = Vec<(String, String)>;

/// Why a document couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file is over the size limit.
    #[error(
        "{}",
        said(english!("The document is over {size} MB, too big to read."), &[("size", &(MAX_FILE >> 20).to_string())])
    )]
    TooBig,
    /// It is locked with a password, or from an Office of before 2007.
    #[error("{}", said(english!("The document is locked with a password, or in an older format of Office."), &[]))]
    Locked,
    /// The extension is none of the document types Glint reads. Holds the extension.
    #[error("not a document Glint reads: .{0}")]
    NotADocument(String),
    /// The EPUB names no package file.
    #[error("no package file named in META-INF/container.xml")]
    NoPackage,
    /// A file inside a zip-based document couldn't be found or opened.
    #[error("{member}: {error}")]
    Part {
        /// The file's path inside the zip.
        member: String,
        /// Why it couldn't be read.
        error: ZipError,
    },
    /// The zip couldn't be read.
    #[error(transparent)]
    Zip(#[from] ZipError),
    /// The PDF couldn't be read.
    #[error(transparent)]
    Pdf(#[from] pdf_extract::OutputError),
    /// The spreadsheet couldn't be read.
    #[error(transparent)]
    Sheet(#[from] crate::sheet::Error),
    /// The process that reads documents wasn't started, ended on it or couldn't read it.
    #[error(transparent)]
    Worker(#[from] WorkerError),
    /// The task that waits for that process panicked or was stopped.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// Windows' OCR couldn't read the picture.
    #[error(transparent)]
    Ocr(#[from] crate::ocr::Error),
    /// The file couldn't be read.
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// A document's lines, read as its kind is.
///
/// # Errors
///
/// When `path` can't be read, is over the size limit ([`Error::TooBig`]), or can't be read as its kind.
pub fn read(path: &Path) -> Result<Lines, Error> {
    match std::fs::metadata(path)?.len() {
        // Office's own blank documents (its New menu's) are empty files.
        0 => return Ok(Vec::new()),
        n if n > MAX_FILE => return Err(Error::TooBig),
        _ => {}
    }
    let lines = match extension(path).as_str() {
        "pdf" => pdf(path)?,
        "docx" | "docm" | "dotx" | "dotm" => {
            numbered(paragraphs(&part(path, "word/document.xml")?, &["p"], Some(&["t"])))
        }
        "pptx" | "pptm" | "ppsx" | "potx" => slides(path)?,
        "odt" | "ott" => numbered(paragraphs(&part(path, "content.xml")?, &["p", "h"], None)),
        "odp" => odf_slides(&part(path, "content.xml")?),
        "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" => sheets(path)?,
        "epub" => epub(path)?,
        // Images too (OCR): the text Windows reads in a picture, a line each.
        ext if crate::ocr::PICTURES.contains(&ext) => crate::ocr::lines(path)?
            .into_iter()
            .enumerate()
            .map(|(i, line)| (Place::Line(i + 1).to_string(), line))
            .collect(),
        // Notes, when a worker is handed one (ripgrep searches their words): their lines as they are, each with its
        // number in the file.
        ext if NOTES.contains(&ext) => {
            let mut file = std::fs::File::open(path)?;
            let mut bytes = Vec::new();
            (&mut file).take(MAX_TEXT as u64).read_to_end(&mut bytes)?;
            crate::textenc::decode(&bytes, true)
                .text
                .lines()
                .enumerate()
                .filter(|(_, l)| !l.trim().is_empty())
                .map(|(i, l)| (Place::Line(i + 1).to_string(), l.trim().to_string()))
                .collect()
        }
        other => return Err(Error::NotADocument(other.to_string())),
    };
    let mut total = 0;
    Ok(lines
        .into_iter()
        .flat_map(|(label, text)| cut(label, text))
        .take_while(|(label, text)| {
            total += label.len() + text.len();
            total <= MAX_TEXT
        })
        .collect())
}

/// A long line, cut into lines Results can show.
fn cut(label: String, text: String) -> Vec<(String, String)> {
    if text.len() <= MAX_LINE {
        return vec![(label, text)];
    }
    let mut parts = Vec::new();
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let mut at = rest.floor_char_boundary(MAX_LINE);
        // At a space, where there's one near the end.
        if at < rest.len()
            && let Some(space) = rest.split_at(at).0.rfind(' ').filter(|&s| s > at / 2)
        {
            at = space + 1;
        }
        let (part, after) = rest.split_at(at);
        parts.push((label.clone(), part.trim().to_string()));
        rest = after;
    }
    parts
}

#[cfg(test)]
pub(crate) mod tests;
