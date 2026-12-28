//! Documents as Markdown, for a preview that shows what is in one whether the program it was made with is there or not.
//!
//! What is written is kept, with its headings, lists, tables, notes, links and pictures. How it is laid out on the
//! pages isn't.

mod formula;
mod markdown;
mod numbers;
mod office;
mod open_document;
mod slides;
mod symbols;
mod word;
mod word_lists;
mod xml;

use super::formats::{MAX_PART, open_file, open_zip};
use super::{Error, MAX_FILE};
use crate::sheet::extension;
use markdown::Markdown;
use serde::{Deserialize, Serialize};
pub(super) use slides::slide_parts;
use std::io::{self, Read};
use std::path::Path;

/// The documents that [`read_markdown`](super::read_markdown) reads, by their extensions.
pub const READABLE: &[&str] = &[
    "docx", "docm", "dotx", "dotm", "pptx", "pptm", "ppsx", "ppsm", "potx", "potm", "odt", "ott", "odp", "otp",
];
/// What the address of a picture begins with that is in the document. Which part of it follows.
pub const INSIDE: &str = "part:";
/// A document's Markdown past this is left out. As much is shown of a text file: all of it is laid out in one frame.
const MAX_MARKDOWN: usize = 256 * 1024;

/// A document as Markdown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reading {
    /// The Markdown. The addresses of the pictures in the document begin with [`INSIDE`].
    pub text: String,
    /// The document goes on after it.
    pub more: bool,
    /// Where in `text` each slide of a presentation begins, in bytes.
    #[serde(default)]
    pub slides: Vec<usize>,
}

/// Whether there is something in the document at `path`, as far as that is known without a look into it.
///
/// # Errors
///
/// When its file can't be opened, or is one that is never read: it is too big, or locked.
pub(super) fn has_something(path: &Path) -> Result<bool, Error> {
    match std::fs::metadata(path)?.len() {
        // As Office's New menu makes them.
        0 => Ok(false),
        size if size > MAX_FILE => Err(Error::TooBig),
        _ => open_file(path).map(|_| true),
    }
}

/// Reads the document at `path`.
///
/// # Errors
///
/// When it can't be read, is too big, or isn't one that is read.
pub(super) fn read(path: &Path) -> Result<Reading, Error> {
    if !has_something(path)? {
        return Ok(Reading::default());
    }
    let read = match extension(path).as_str() {
        "docx" | "docm" | "dotx" | "dotm" => word::read,
        "pptx" | "pptm" | "ppsx" | "ppsm" | "potx" | "potm" => slides::read,
        "odt" | "ott" | "odp" | "otp" => open_document::read,
        other => return Err(Error::NotADocument(other.to_owned())),
    };
    let mut markdown = Markdown::new(MAX_MARKDOWN);
    read(&mut open_zip(path)?, &mut markdown)?;
    Ok(markdown.finish())
}

/// The picture that is `part` of the document at `path`, as it is in a file of its own.
///
/// # Errors
///
/// When the document can't be read, or has no such part or one that is too big.
pub fn picture(path: &Path, part: &str) -> Result<Vec<u8>, Error> {
    let mut zip = open_zip(path)?;
    let picture = zip.by_name(part).map_err(|error| Error::Part {
        member: part.to_owned(),
        error,
    })?;
    let mut bytes = Vec::new();
    if picture.take(MAX_PART + 1).read_to_end(&mut bytes)? as u64 > MAX_PART {
        return Err(io::Error::from(io::ErrorKind::FileTooLarge).into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests;
