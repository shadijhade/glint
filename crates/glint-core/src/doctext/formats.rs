//! Each kind of document read as lines, each labelled with its place: PDF pages, Word and OpenDocument paragraphs,
//! PowerPoint and OpenDocument slides, workbook rows and EPUB chapters.

use super::pdf::Pdf;
use super::{Error, Lines, reading};
use glint_model::num::usize_from_u64;
use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::io::Read;
use std::ops::Range;
use std::path::Path;

/// A part of a document (an XML file in its zip) bigger than this isn't read.
pub(super) const MAX_PART: u64 = 64 << 20;
/// A sheet's rows past this are left out.
const MAX_SHEET_ROWS: usize = 100_000;
/// What stands between the cells of a sheet's row in its line.
const BETWEEN_CELLS: &str = "  ";

/// Where in its document a line stands, all of it counted from 1. The line's label is this, written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    /// A PDF's page: "p. 3".
    Page(usize),
    /// A slide: "slide 2".
    Slide(usize),
    /// A paragraph of a text: "¶ 12".
    Paragraph(usize),
    /// A book's chapter: "chapter 4".
    Chapter(usize),
    /// A line of the text in a picture: "line 5".
    Line(usize),
    /// A row of a workbook, by its number there: "Sales, row 7".
    Row {
        /// The name of its sheet.
        sheet: &'a str,
        /// Its number in the sheet.
        row: u32,
    },
}

impl<'a> Place<'a> {
    /// The place that a line with this `label` stands at.
    #[must_use]
    pub fn of(label: &'a str) -> Option<Self> {
        if let Some((sheet, row)) = label.rsplit_once(", row ") {
            return Some(Self::Row {
                sheet,
                row: row.parse().ok()?,
            });
        }
        let (kind, number) = label.split_once(' ')?;
        let number = number.parse().ok()?;
        Some(match kind {
            "p." => Self::Page(number),
            "slide" => Self::Slide(number),
            "¶" => Self::Paragraph(number),
            "chapter" => Self::Chapter(number),
            "line" => Self::Line(number),
            _ => return None,
        })
    }
}

impl fmt::Display for Place<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Page(number) => write!(f, "p. {number}"),
            Self::Slide(number) => write!(f, "slide {number}"),
            Self::Paragraph(number) => write!(f, "¶ {number}"),
            Self::Chapter(number) => write!(f, "chapter {number}"),
            Self::Line(number) => write!(f, "line {number}"),
            Self::Row { sheet, row } => write!(f, "{sheet}, row {row}"),
        }
    }
}

/// The one of a sheet's row of `cells` that has what is at `place` in the row's line, and the place in that cell.
pub fn cell_in<'a>(cells: impl IntoIterator<Item = &'a str>, place: &Range<usize>) -> Option<(usize, Range<usize>)> {
    let mut start = 0;
    for (column, cell) in cells.into_iter().enumerate().filter(|(_, cell)| !cell.is_empty()) {
        let begins = place.start.checked_sub(start)?;
        if begins < cell.len() {
            return Some((column, begins..place.end - start));
        }
        start += cell.len() + BETWEEN_CELLS.len();
    }
    None
}

/// Reads a PDF's pages as lines.
///
/// # Errors
///
/// When the file can't be read or the PDF's text can't be extracted.
pub(super) fn pdf(path: &Path) -> Result<Lines, Error> {
    let mut lines = Lines::new();
    for (i, page) in Pdf::open(path, "")?.pages().enumerate() {
        let label = Place::Page(i + 1).to_string();
        lines.extend(page.text.as_str().lines().map(|line| (label.clone(), line.to_owned())));
    }
    Ok(lines)
}

/// A zip-based document, opened once for the parts read from it.
pub(super) type Zip = zip::ZipArchive<std::fs::File>;

/// Opens the file of a zip-based document.
///
/// # Errors
///
/// When `path` can't be opened, or is what Office has in place of a zip ([`Error::Locked`]).
pub(super) fn open_file(path: &Path) -> Result<std::fs::File, Error> {
    /// What the files begin with that Office locks, and those of before 2007.
    const COMPOUND: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
    let mut file = std::fs::File::open(path)?;
    let mut start = Vec::new();
    (&mut file).take(8).read_to_end(&mut start)?;
    if start == COMPOUND {
        Err(Error::Locked)
    } else {
        Ok(file)
    }
}

/// Opens a zip-based document.
///
/// # Errors
///
/// When `path` can't be opened or isn't a zip.
pub(super) fn open_zip(path: &Path) -> Result<Zip, Error> {
    Ok(zip::ZipArchive::new(open_file(path)?)?)
}

/// A file inside a zip-based document, as text.
///
/// # Errors
///
/// When the zip can't be opened or has no `member`.
pub(super) fn part(path: &Path, member: &str) -> Result<String, Error> {
    part_in(&mut open_zip(path)?, member)
}

/// A file inside an open zip-based document, as text: a deck's slides and a book's chapters are read from the one
/// opening (each opening reads the zip's whole directory again).
///
/// # Errors
///
/// When the zip has no `member` or it can't be read.
pub(super) fn part_in(archive: &mut Zip, member: &str) -> Result<String, Error> {
    let mut entry = archive.by_name(member).map_err(|error| Error::Part {
        member: member.to_string(),
        error,
    })?;
    let mut text = String::new();
    (&mut entry).take(MAX_PART).read_to_string(&mut text)?;
    Ok(text)
}

/// The text an entity reference stands for: a character's, XML's own five, or a space for HTML's
/// no-break space (EPUBs use it).
pub(super) fn entity(name: &str) -> Option<String> {
    if let Ok(Some(c)) = quick_xml::events::BytesRef::new(name).resolve_char_ref() {
        return Some(c.to_string());
    }
    let text = match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        _ => return None,
    };
    Some(text.to_string())
}

/// The text of each paragraph (`paras`, by local name) in XML, the text taken from inside `texts`
/// elements (Word's w:t, PowerPoint's a:t) or, without them, all of it (OpenDocument's, XHTML's); tabs
/// and line breaks as spaces. What Office writes a second time for older programs (mc:Fallback, a text box's
/// text) is left out.
pub(super) fn paragraphs(xml: &str, paras: &[&str], texts: Option<&[&str]>) -> Vec<String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().check_end_names = false;
    let mut out = Vec::new();
    // The paragraph being read, and how deep in paragraphs (a table cell's inside another's).
    let mut current = String::new();
    let mut depth = 0usize;
    let mut inside_text = 0usize;
    let taken = |inside: usize| texts.is_none() || inside > 0;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let name = e.local_name().into_inner();
                if name == "Fallback" {
                    if reader.read_to_end(e.name()).is_err() {
                        break;
                    }
                } else if paras.contains(&name) {
                    depth += 1;
                } else if texts.is_some_and(|t| t.contains(&name)) {
                    inside_text += 1;
                }
            }
            Ok(Event::Empty(e)) => {
                // Word's w:tab and w:br, OpenDocument's text:s, text:tab and text:line-break, XHTML's br.
                if depth > 0 && matches!(e.local_name().into_inner(), "tab" | "br" | "s" | "line-break") {
                    current.push(' ');
                }
            }
            Ok(Event::End(e)) => {
                let name = e.local_name().into_inner();
                if paras.contains(&name) && depth > 0 {
                    depth -= 1;
                    let text = current.split_whitespace().collect::<Vec<_>>().join(" ");
                    if !text.is_empty() {
                        out.push(text);
                    }
                    current.clear();
                } else if texts.is_some_and(|t| t.contains(&name)) {
                    inside_text = inside_text.saturating_sub(1);
                }
            }
            Ok(Event::Text(t)) if depth > 0 && taken(inside_text) => current.push_str(&t.into_inner()),
            Ok(Event::CData(t)) if depth > 0 && taken(inside_text) => current.push_str(&t.into_inner()),
            Ok(Event::GeneralRef(r)) if depth > 0 && taken(inside_text) => {
                if let Some(s) = entity(&r.into_inner()) {
                    current.push_str(&s);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// Paragraphs labelled by their number ("¶ 12").
pub(super) fn numbered(paragraphs: Vec<String>) -> Lines {
    paragraphs
        .into_iter()
        .enumerate()
        .map(|(i, p)| (Place::Paragraph(i + 1).to_string(), p))
        .collect()
}

/// The slides of a deck by their numbers, each with the part it is in. In a deck that doesn't say which slides it shows,
/// they are the numbers in the names of their files.
fn numbered_slides(archive: &mut Zip) -> Vec<(usize, String)> {
    let shown = reading::slide_parts(archive).unwrap_or_default();
    if !shown.is_empty() {
        return (1..).zip(shown).collect();
    }
    let mut numbers: Vec<usize> = archive
        .file_names()
        .filter_map(|name| {
            let name = name.ok()?;
            name.strip_prefix("ppt/slides/slide")?
                .strip_suffix(".xml")?
                .parse()
                .ok()
        })
        .collect();
    numbers.sort_unstable();
    let part = |n| (n, format!("ppt/slides/slide{n}.xml"));
    numbers.into_iter().map(part).collect()
}

/// Reads a deck's slides in the order they are shown in. One that isn't there is passed over.
///
/// # Errors
///
/// When the file isn't a readable zip.
pub(super) fn slides(path: &Path) -> Result<Lines, Error> {
    let mut archive = open_zip(path)?;
    let mut lines = Vec::new();
    for (n, part) in numbered_slides(&mut archive) {
        let Ok(xml) = part_in(&mut archive, &part) else {
            continue;
        };
        lines.extend(
            paragraphs(&xml, &["p"], Some(&["t"]))
                .into_iter()
                .map(|p| (Place::Slide(n).to_string(), p)),
        );
    }
    Ok(lines)
}

/// An OpenDocument presentation's paragraphs, by the page (slide) they're on.
pub(super) fn odf_slides(xml: &str) -> Lines {
    use quick_xml::events::Event;
    // Each page's own XML, so `paragraphs` reads one at a time.
    let mut lines = Vec::new();
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().check_end_names = false;
    let (mut page, mut start) = (0, None);
    loop {
        let before = usize_from_u64(reader.buffer_position());
        match reader.read_event() {
            Ok(Event::Start(e)) if e.local_name().into_inner() == "page" => {
                page += 1;
                start = Some(before);
            }
            Ok(Event::End(e)) if e.local_name().into_inner() == "page" => {
                if let Some(from) = start.take() {
                    let slice = xml.get(from..usize_from_u64(reader.buffer_position())).unwrap_or("");
                    lines.extend(
                        paragraphs(slice, &["p", "h"], None)
                            .into_iter()
                            .map(|p| (Place::Slide(page).to_string(), p)),
                    );
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    lines
}

/// A workbook's rows, a line each: its cells with two spaces between, labelled "Sheet, row 7".
///
/// # Errors
///
/// When the workbook can't be opened or read.
pub(super) fn sheets(path: &Path) -> Result<Lines, Error> {
    let mut lines = Vec::new();
    for table in crate::sheet::load_workbook(path, MAX_SHEET_ROWS)? {
        let label = |row| {
            let sheet = &table.name;
            Place::Row { sheet, row }.to_string()
        };
        if table.header {
            lines.push((label(table.first - 1), table.columns.join(BETWEEN_CELLS)));
        }
        for (row, number) in table.rows.iter().zip(table.first..) {
            let text = row
                .iter()
                .map(crate::sheet::Cell::display)
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join(BETWEEN_CELLS);
            if !text.is_empty() {
                lines.push((label(number), text));
            }
        }
    }
    Ok(lines)
}

/// An attribute's value, by its local name.
pub(crate) fn attribute(e: &quick_xml::events::BytesStart<'_>, name: &str) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.local_name().into_inner() == name)
        .and_then(|a| a.normalized_value(quick_xml::XmlVersion::Implicit1_0).ok())
        .map(Cow::into_owned)
}

/// An EPUB's chapters in reading order: the package file META-INF/container.xml names, its manifest
/// (id → file) and spine (the order).
///
/// # Errors
///
/// When the file isn't a readable zip, or holds no package file ([`Error::NoPackage`]) or a part that can't be read.
pub(super) fn epub(path: &Path) -> Result<Lines, Error> {
    use quick_xml::events::Event;
    // A div's own text too (some books have no paragraphs); the paragraphs in it are their own.
    const BLOCKS: &[&str] = &[
        "p",
        "div",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "li",
        "dt",
        "dd",
        "pre",
        "td",
        "th",
        "figcaption",
        "caption",
    ];
    let mut archive = open_zip(path)?;
    let container = part_in(&mut archive, "META-INF/container.xml")?;
    let mut reader = quick_xml::Reader::from_str(&container);
    let mut package = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().into_inner() == "rootfile" => {
                package = attribute(&e, "full-path");
                break;
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let package = package.ok_or(Error::NoPackage)?;
    let base = package
        .rsplit_once('/')
        .map(|(dir, _)| format!("{dir}/"))
        .unwrap_or_default();
    let opf = part_in(&mut archive, &package)?;
    let (mut manifest, mut spine) = (HashMap::new(), Vec::new());
    let mut reader = quick_xml::Reader::from_str(&opf);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => match e.local_name().into_inner() {
                "item" => {
                    if let (Some(id), Some(href)) = (attribute(&e, "id"), attribute(&e, "href")) {
                        manifest.insert(id, href);
                    }
                }
                "itemref" => spine.extend(attribute(&e, "idref")),
                _ => {}
            },
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let mut lines = Vec::new();
    for (n, id) in spine.iter().enumerate() {
        let Some(href) = manifest.get(id) else { continue };
        let href = href.split('#').next().unwrap_or(href);
        // Hrefs are URLs: "Chapter%201.xhtml" is "Chapter 1.xhtml" in the zip.
        let Ok(xhtml) = part_in(&mut archive, &format!("{base}{}", unescape_url(href))) else {
            continue;
        };
        lines.extend(
            paragraphs(&xhtml, BLOCKS, None)
                .into_iter()
                .map(|p| (Place::Chapter(n + 1).to_string(), p)),
        );
    }
    Ok(lines)
}

/// %XX escapes in a URL path, decoded.
pub(super) fn unescape_url(href: &str) -> String {
    let bytes = href.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        match (
            bytes[i],
            bytes.get(i + 1).copied().and_then(hex),
            bytes.get(i + 2).copied().and_then(hex),
        ) {
            (b'%', Some(hi), Some(lo)) => {
                out.push((hi * 16 + lo).to_le_bytes()[0]);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
