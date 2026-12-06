//! Text inside documents, for Text mode's Documents search: a PDF's pages (pdf-extract), Word's,
//! PowerPoint's and OpenDocument's paragraphs and slides (their XML), spreadsheets' rows (calamine) and
//! an EPUB's chapters, each line with where it is in its document ("p. 3", "slide 2", "Sales, row 7").
//!
//! A document can be anything, and a PDF reader can panic, overflow its stack or loop on a bad one, so
//! they're read in workers: Glint itself, started with --doc-worker, each in a job object (1 GB, no
//! child processes), a file at a time, given up on after 30 seconds. Their text is kept in memory for
//! the session (256 MB of it), by path, size and date, so searching the same documents again reads
//! none, and nothing of it is written to disk.

use crate::proc::Job;
use crate::sheet::extension;
use glint_model::num::usize_from_u64;
use glint_model::store::MatchOptions;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};
use zip::result::ZipError;

const WORKER_ARG: &str = "--doc-worker";
/// What the Documents search reads.
pub const DOCUMENTS: &[&str] = &[
    "pdf", "docx", "docm", "dotx", "dotm", "pptx", "pptm", "ppsx", "potx", "xlsx", "xlsm", "xlsb", "xls", "ods", "odt",
    "ott", "odp", "epub",
];
/// A document bigger than this isn't read.
const MAX_FILE: u64 = 256 << 20;
/// A part of a document (an XML file in its zip) bigger than this isn't read.
const MAX_PART: u64 = 64 << 20;
/// A document's text past this is left out.
const MAX_TEXT: usize = 32 << 20;
/// A sheet's rows past this are left out.
const MAX_SHEET_ROWS: usize = 100_000;
/// A line longer than this is cut into lines this long (Results show a line's first 2,000 characters).
const MAX_LINE: usize = 2000;
const FILE_TIMEOUT: Duration = Duration::from_secs(30);
const MEMORY: usize = 1 << 30;
const CACHE_BUDGET: usize = 256 << 20;
/// Cloud placeholders (`FILE_ATTRIBUTE_OFFLINE` | `FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS)`: reading one
/// would download it, so the search leaves them.
const ONLINE_ONLY: u32 = 0x0000_1000 | 0x0040_0000;

/// A document's text: its lines, each with where it is in it.
pub type Lines = Vec<(String, String)>;

/// Why a document couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("over {} MB", MAX_FILE >> 20)]
    TooBig,
    #[error("not a document Glint reads: .{0}")]
    NotADocument(String),
    #[error("no package file named in META-INF/container.xml")]
    NoPackage,
    /// A file inside a zip-based document couldn't be found or opened.
    #[error("{member}: {error}")]
    Part { member: String, error: ZipError },
    #[error(transparent)]
    Zip(#[from] ZipError),
    #[error(transparent)]
    Pdf(#[from] pdf_extract::OutputError),
    #[error(transparent)]
    Sheet(#[from] crate::sheet::Error),
    #[error(transparent)]
    Ocr(#[from] crate::ocr::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}

// The worker: reads a path a line on its standard input, answers a line of JSON for each.

#[derive(Serialize, Deserialize, Default)]
struct Answer {
    #[serde(default)]
    lines: Lines,
    #[serde(default)]
    error: Option<String>,
}

/// Glint started as a document reader: answers each path on its standard input with the document's
/// lines, until its input ends; before anything of the app starts (main.rs).
pub fn worker() -> Option<i32> {
    if std::env::args_os().nth(1).as_deref() != Some(OsStr::new(WORKER_ARG)) {
        return None;
    }
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for path in stdin.lock().lines().map_while(Result::ok) {
        let answer = match read(Path::new(path.trim())) {
            Ok(lines) => Answer { lines, error: None },
            Err(e) => Answer {
                lines: Vec::new(),
                error: Some(e.to_string()),
            },
        };
        let mut json = serde_json::to_vec(&answer).unwrap_or_else(|_| b"{}".to_vec());
        json.push(b'\n');
        if out.write_all(&json).and_then(|()| out.flush()).is_err() {
            break;
        }
    }
    Some(0)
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
            .map(|(i, line)| (format!("line {}", i + 1), line))
            .collect(),
        // Notes: their lines as they are (each with its number in the file).
        ext if NOTES.contains(&ext) => {
            let mut file = std::fs::File::open(path)?;
            let mut bytes = Vec::new();
            (&mut file).take(MAX_TEXT as u64).read_to_end(&mut bytes)?;
            crate::textenc::decode(&bytes, true)
                .text
                .lines()
                .enumerate()
                .filter(|(_, l)| !l.trim().is_empty())
                .map(|(i, l)| (format!("line {}", i + 1), l.trim().to_string()))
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

/// Reads a PDF's pages as lines.
///
/// # Errors
///
/// When the file can't be read or the PDF's text can't be extracted.
fn pdf(path: &Path) -> Result<Lines, Error> {
    let bytes = std::fs::read(path)?;
    let pages = pdf_extract::extract_text_from_mem_by_pages(&bytes)?;
    Ok(pages
        .iter()
        .enumerate()
        .flat_map(|(i, page)| {
            page.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(move |l| (format!("p. {}", i + 1), l.to_string()))
        })
        .collect())
}

/// A zip-based document, opened once for the parts read from it.
type Zip = zip::ZipArchive<std::fs::File>;

/// Opens a zip-based document.
///
/// # Errors
///
/// When `path` can't be opened or isn't a zip.
fn open_zip(path: &Path) -> Result<Zip, Error> {
    Ok(zip::ZipArchive::new(std::fs::File::open(path)?)?)
}

/// A file inside a zip-based document, as text.
///
/// # Errors
///
/// When the zip can't be opened or has no `member`.
fn part(path: &Path, member: &str) -> Result<String, Error> {
    part_in(&mut open_zip(path)?, member)
}

/// A file inside an open zip-based document, as text: a deck's slides and a book's chapters are read from the one
/// opening (each opening reads the zip's whole directory again).
///
/// # Errors
///
/// When the zip has no `member` or it can't be read.
fn part_in(archive: &mut Zip, member: &str) -> Result<String, Error> {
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
fn entity(name: &str) -> Option<String> {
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
/// and line breaks as spaces.
fn paragraphs(xml: &str, paras: &[&str], texts: Option<&[&str]>) -> Vec<String> {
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
                if paras.contains(&name) {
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
fn numbered(paragraphs: Vec<String>) -> Lines {
    paragraphs
        .into_iter()
        .enumerate()
        .map(|(i, p)| (format!("¶ {}", i + 1), p))
        .collect()
}

/// Reads a deck's slides in order.
///
/// # Errors
///
/// When the file isn't a readable zip or a slide can't be read.
fn slides(path: &Path) -> Result<Lines, Error> {
    let mut archive = open_zip(path)?;
    let mut numbers: Vec<u32> = archive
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
    let mut lines = Vec::new();
    for n in numbers {
        let xml = part_in(&mut archive, &format!("ppt/slides/slide{n}.xml"))?;
        lines.extend(
            paragraphs(&xml, &["p"], Some(&["t"]))
                .into_iter()
                .map(|p| (format!("slide {n}"), p)),
        );
    }
    Ok(lines)
}

/// An OpenDocument presentation's paragraphs, by the page (slide) they're on.
fn odf_slides(xml: &str) -> Lines {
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
                            .map(|p| (format!("slide {page}"), p)),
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
fn sheets(path: &Path) -> Result<Lines, Error> {
    let mut lines = Vec::new();
    for table in crate::sheet::load_workbook(path, MAX_SHEET_ROWS)? {
        let label = |row: u32| format!("{}, row {row}", table.name);
        if table.header {
            lines.push((label(table.first - 1), table.columns.join("  ")));
        }
        for (row, number) in table.rows.iter().zip(table.first..) {
            let text = row
                .iter()
                .map(crate::sheet::Cell::display)
                .filter(|t| !t.is_empty())
                .collect::<Vec<_>>()
                .join("  ");
            if !text.is_empty() {
                lines.push((label(number), text));
            }
        }
    }
    Ok(lines)
}

/// An attribute's value, by its local name.
fn attribute(e: &quick_xml::events::BytesStart<'_>, name: &str) -> Option<String> {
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
fn epub(path: &Path) -> Result<Lines, Error> {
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
                .map(|p| (format!("chapter {}", n + 1), p)),
        );
    }
    Ok(lines)
}

/// %XX escapes in a URL path, decoded.
fn unescape_url(href: &str) -> String {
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

// The search: documents found in a folder, read by workers (or from memory), matched here.

/// A Documents search as Text mode asks for it.
#[derive(Debug, Clone)]
pub struct DocSearch {
    pub query: String,
    pub path: String,
    pub matching: MatchOptions,
    pub exclusions: Vec<String>,
    pub everything: bool,
    /// Pictures too: their text, read by Windows' OCR (ocr.rs).
    pub ocr: bool,
}

/// Notes, read as text when a worker is handed one (ripgrep searches their words).
const NOTES: &[&str] = &["txt", "md", "markdown", "rst", "org", "adoc"];

/// The pattern as ripgrep would take it: smart case unless case-sensitive, a literal unless a regular
/// expression, whole words when asked.
///
/// # Errors
///
/// When the query isn't a valid regular expression, or is too large to compile.
pub fn pattern(search: &DocSearch) -> Result<regex::Regex, regex::Error> {
    let body = if search.matching.regex {
        search.query.clone()
    } else {
        regex::escape(&search.query)
    };
    let body = if search.matching.whole_word {
        format!(r"\b(?:{body})\b")
    } else {
        body
    };
    let insensitive = !search.matching.case_sensitive && !search.query.chars().any(char::is_uppercase);
    regex::RegexBuilder::new(&body)
        .case_insensitive(insensitive)
        .size_limit(16 << 20)
        .build()
}

/// Whether a name matches a pattern with * and ?, ignoring case, as an exclusion does.
fn glob(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.chars().flat_map(char::to_lowercase).collect();
    let n: Vec<char> = name.chars().flat_map(char::to_lowercase).collect();
    let (mut pi, mut ni) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ni < n.len() {
        if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ni));
            pi += 1;
        } else if pi < p.len() && (p[pi] == '?' || p[pi] == n[ni]) {
            pi += 1;
            ni += 1;
        } else if let Some((s, mark)) = star {
            // The star takes one more character.
            star = Some((s, mark + 1));
            pi = s + 1;
            ni = mark + 1;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|&c| c == '*')
}

type Key = (String, u64, Option<SystemTime>);

/// Texts read this session, by path, size and date, the least recently used dropped past the budget.
struct Cache {
    texts: HashMap<Key, (Arc<Lines>, u64)>,
    bytes: usize,
    clock: u64,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn key_of(path: &Path) -> Option<Key> {
    let meta = std::fs::metadata(path).ok()?;
    Some((path.to_string_lossy().to_lowercase(), meta.len(), meta.modified().ok()))
}

fn weight(lines: &Lines) -> usize {
    lines.iter().map(|(l, t)| l.len() + t.len() + 48).sum()
}

fn cached(key: &Key) -> Option<Arc<Lines>> {
    let mut guard = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    let cache = guard.as_mut()?;
    cache.clock += 1;
    let clock = cache.clock;
    cache.texts.get_mut(key).map(|(lines, used)| {
        *used = clock;
        lines.clone()
    })
}

fn remember(key: Key, lines: Arc<Lines>) {
    let mut guard = CACHE.lock().unwrap_or_else(PoisonError::into_inner);
    let cache = guard.get_or_insert_with(|| Cache {
        texts: HashMap::new(),
        bytes: 0,
        clock: 0,
    });
    cache.clock += 1;
    cache.bytes += weight(&lines);
    if let Some((old, _)) = cache.texts.insert(key, (lines, cache.clock)) {
        cache.bytes = cache.bytes.saturating_sub(weight(&old));
    }
    while cache.bytes > CACHE_BUDGET && cache.texts.len() > 1 {
        let Some(oldest) = cache
            .texts
            .iter()
            .min_by_key(|(_, (_, used))| *used)
            .map(|(k, _)| k.clone())
        else {
            break;
        };
        if let Some((lines, _)) = cache.texts.remove(&oldest) {
            cache.bytes = cache.bytes.saturating_sub(weight(&lines));
        }
    }
}

/// Bumped by each Documents search and Stop: an older search's workers stop.
static RUN: AtomicU64 = AtomicU64::new(0);

/// Starts a Documents search: the one before stops.
pub fn begin() -> u64 {
    RUN.fetch_add(1, Ordering::SeqCst) + 1
}

/// Stops the Documents search running, if any.
pub fn cancel() {
    RUN.fetch_add(1, Ordering::SeqCst);
}

fn current(run: u64) -> bool {
    RUN.load(Ordering::SeqCst) == run
}

/// Stops `run`, unless a newer search already did.
fn stop(run: u64) {
    let _ = RUN.compare_exchange(run, run + 1, Ordering::SeqCst, Ordering::SeqCst);
}

/// Whether a search reads a file of this name: a document (Office's ~$ owner files aren't), and a
/// picture with OCR.
fn is_document(name: &str, search: &DocSearch) -> bool {
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    let of = |list: &[&str]| list.iter().any(|d| d.eq_ignore_ascii_case(ext));
    (of(DOCUMENTS) || (search.ocr && of(crate::ocr::PICTURES))) && !name.starts_with("~$")
}

/// The exclusions as a search applies them: exact names (lowercase), and patterns with * or ?, which
/// only folders are matched against.
struct Skips {
    names: std::collections::HashSet<String>,
    patterns: Vec<String>,
}

impl Skips {
    fn of(search: &DocSearch) -> Self {
        let mut skips = Skips {
            names: std::collections::HashSet::default(),
            patterns: Vec::new(),
        };
        if !search.everything {
            for x in search
                .exclusions
                .iter()
                .map(|x| x.trim().to_lowercase())
                .filter(|x| !x.is_empty())
            {
                if x.contains(['*', '?']) {
                    skips.patterns.push(x);
                } else {
                    skips.names.insert(x);
                }
            }
        }
        skips
    }

    fn skip(&self, name: &str, is_dir: bool) -> bool {
        if self.names.is_empty() && (!is_dir || self.patterns.is_empty()) {
            return false;
        }
        let name = name.to_lowercase();
        self.names.contains(&name) || (is_dir && self.patterns.iter().any(|p| glob(p, &name)))
    }
}

/// Sends the documents under `folder` to `paths` as it finds them, not going into links, hidden
/// folders or the excluded ones, unless `everything`. File patterns among the exclusions (*.pdf, there
/// to keep binary files out of text searches) don't apply to documents; their exact names do. Cloud
/// placeholders are left, so the search downloads nothing. Other files cost a name check each. Four
/// threads read folders, as fd does (a single one takes three times as long on a big folder).
fn walk(folder: &Path, search: &DocSearch, run: u64, paths: &mpsc::SyncSender<PathBuf>) {
    let skips = Skips::of(search);
    if folder.is_file() {
        if folder
            .file_name()
            .is_some_and(|n| is_document(&n.to_string_lossy(), search))
        {
            let _ = paths.send(folder.to_path_buf());
        }
        return;
    }
    // The folders still to read, and how many are being read: the walk is done when both are none.
    let work = Mutex::new((vec![folder.to_path_buf()], 0usize));
    let changed = std::sync::Condvar::new();
    let next = || {
        let mut work = work.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if !current(run) {
                return None;
            }
            if let Some(dir) = work.0.pop() {
                work.1 += 1;
                return Some(dir);
            }
            if work.1 == 0 {
                return None;
            }
            work = changed
                .wait_timeout(work, Duration::from_millis(100))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..4 {
            let (paths, next, skips, work, changed) = (paths.clone(), &next, &skips, &work, &changed);
            scope.spawn(move || {
                while let Some(dir) = next() {
                    let mut subfolders = Vec::new();
                    for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                        let Ok(kind) = entry.file_type() else { continue };
                        let name = entry.file_name();
                        let name = name.to_string_lossy();
                        let is_dir = kind.is_dir();
                        if kind.is_symlink() || (!is_dir && !is_document(&name, search)) || skips.skip(&name, is_dir) {
                            continue;
                        }
                        let attributes = {
                            use std::os::windows::fs::MetadataExt;
                            entry.metadata().map_or(0, |m| m.file_attributes())
                        };
                        if (name.starts_with('.') || attributes & 0x2 != 0) && !search.everything {
                            continue;
                        }
                        if is_dir {
                            subfolders.push(entry.path());
                        } else if attributes & ONLINE_ONLY == 0 && paths.send(entry.path()).is_err() {
                            // Nobody reads them anymore: the search stopped.
                            break;
                        }
                    }
                    let mut work = work.lock().unwrap_or_else(PoisonError::into_inner);
                    work.0.extend(subfolders);
                    work.1 -= 1;
                    changed.notify_all();
                }
            });
        }
    });
}

/// Why a worker process gave no lines for a document.
#[derive(Debug, thiserror::Error)]
pub enum WorkerError {
    #[error(transparent)]
    Start(io::Error),
    /// The worker couldn't read the document. It sends its [`Error`] as text.
    #[error("{0}")]
    Unread(String),
    /// The worker ended, took too long, or its search stopped.
    #[error("The document reader couldn't read it")]
    Ended,
}

/// A document's lines, read by a worker process of its own (kept for the next one), as Documents search
/// reads them: the way to read a document without risking the app on a hostile one (the PDF preview's too).
///
/// # Errors
///
/// When the worker can't be started ([`WorkerError::Start`]), ends before answering ([`WorkerError::Ended`]), or
/// can't read the document ([`WorkerError::Unread`]).
pub fn read_isolated(path: &Path) -> Result<Lines, WorkerError> {
    static READER: Mutex<Option<Reader>> = Mutex::new(None);
    let mut slot = READER.lock().unwrap_or_else(PoisonError::into_inner);
    for _ in 0..2 {
        if slot.is_none() {
            *slot = Some(Reader::start().map_err(WorkerError::Start)?);
        }
        match slot.as_mut().map(|r| r.read(path, None)) {
            // It died on that one, or took too long: a new one for the next.
            None | Some(Err(WorkerError::Ended)) => *slot = None,
            Some(read) => return read,
        }
    }
    Err(WorkerError::Ended)
}

/// A worker process and its pipes; dropping it (its job) ends it.
struct Reader {
    _job: Job,
    child: Child,
    stdin: ChildStdin,
    answers: mpsc::Receiver<String>,
}

impl Reader {
    /// Starts a worker process for reading documents.
    ///
    /// # Errors
    ///
    /// When this program can't be found or started, or the worker can't be talked to.
    fn start() -> io::Result<Self> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
        let mut child = Command::new(std::env::current_exe()?)
            .arg(WORKER_ARG)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS)
            .spawn()?;
        // In its job before it's given a document (it reads nothing until then).
        let job = match Job::new(MEMORY).and_then(|job| job.assign(&child).map(|()| job)) {
            Ok(job) => job,
            Err(e) => {
                let _ = child.kill();
                return Err(io::Error::other(e));
            }
        };
        let (Some(stdout), Some(stdin)) = (child.stdout.take(), child.stdin.take()) else {
            let _ = child.kill();
            return Err(io::Error::other("Couldn't talk to the document reader."));
        };
        let (tx, answers) = mpsc::channel();
        crate::named_thread("doc-reader", move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok(Reader {
            _job: job,
            child,
            stdin,
            answers,
        })
    }

    /// A document's lines, or why not; `Ended` when the worker died on it, took too long or `run`
    /// stopped (then it's ended, and a new one reads the next).
    ///
    /// # Errors
    ///
    /// [`WorkerError::Ended`] when the worker died, took too long or `run` stopped; [`WorkerError::Unread`] when it
    /// can't read the document.
    fn read(&mut self, path: &Path, run: Option<u64>) -> Result<Lines, WorkerError> {
        let mut line = path.to_string_lossy().into_owned();
        line.push('\n');
        self.stdin
            .write_all(line.as_bytes())
            .and_then(|()| self.stdin.flush())
            .map_err(|_| WorkerError::Ended)?;
        let started = Instant::now();
        loop {
            match self.answers.recv_timeout(Duration::from_millis(100)) {
                // Only the worker's answers are lines of JSON.
                Ok(answer) => {
                    let Ok(answer) = serde_json::from_str::<Answer>(&answer) else {
                        continue;
                    };
                    return match answer.error {
                        Some(e) => Err(WorkerError::Unread(e)),
                        None => Ok(answer.lines),
                    };
                }
                Err(RecvTimeoutError::Timeout) if started.elapsed() < FILE_TIMEOUT && run.is_none_or(current) => {}
                Err(_) => return Err(WorkerError::Ended),
            }
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// A document read, and its lines.
struct Document {
    path: PathBuf,
    lines: Arc<Lines>,
}

/// Reads the documents coming from `queue` (from memory, or with up to four workers), sending each to
/// `found` as it's read, until there are no more or `run` stops; how many couldn't be read.
fn read_all(queue: mpsc::Receiver<PathBuf>, run: u64, found: &mpsc::Sender<Document>) -> usize {
    let queue = Mutex::new(queue);
    let failed = AtomicUsize::new(0);
    let workers = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4));
    let next = || loop {
        let received = queue
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv_timeout(Duration::from_millis(100));
        match received {
            Ok(path) => return Some(path),
            Err(RecvTimeoutError::Timeout) if current(run) => {}
            Err(_) => return None,
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..workers {
            let (found, next, failed) = (found.clone(), &next, &failed);
            scope.spawn(move || {
                let mut reader: Option<Reader> = None;
                while let Some(path) = next() {
                    if !current(run) {
                        break;
                    }
                    let key = key_of(&path);
                    if let Some(lines) = key.as_ref().and_then(cached) {
                        let _ = found.send(Document { path, lines });
                        continue;
                    }
                    if reader.is_none() {
                        reader = Reader::start().ok();
                    }
                    let Some(r) = reader.as_mut() else {
                        failed.fetch_add(1, Ordering::Relaxed);
                        break;
                    };
                    match r.read(&path, Some(run)) {
                        Ok(lines) => {
                            let lines = Arc::new(lines);
                            if let Some(key) = key {
                                remember(key, lines.clone());
                            }
                            let _ = found.send(Document { path, lines });
                        }
                        Err(why) => {
                            if current(run) {
                                failed.fetch_add(1, Ordering::Relaxed);
                            }
                            // The worker is gone, or stuck on it: a new one for the next file.
                            if matches!(why, WorkerError::Ended) {
                                reader = None;
                            }
                        }
                    }
                }
            });
        }
    });
    failed.into_inner()
}

/// A line of a document that matched: its number, the place in the document as its label ("p. 3"; none for a
/// plain text file's line, which the window then shows by its number), and the hits, byte ranges of `text`.
pub(crate) fn text_match(
    path: &Path,
    line: usize,
    label: &str,
    text: &str,
    spans: &[(usize, usize)],
) -> crate::TextMatch {
    crate::TextMatch {
        path: path.to_string_lossy().into_owned(),
        text: Some(format!("{text}\n")),
        line_number: Some(line as u64),
        hits: spans.to_vec(),
        label: (!label.is_empty()).then(|| label.to_string()),
    }
}

/// Runs Documents search `run` (from `begin`): finds the documents under `folder`, reads them, and sends what
/// matches (`send`, in batches), then how long it took; until all are read, `max` matches came, or another search
/// started.
pub fn search(
    run: u64,
    folder: &Path,
    request: &DocSearch,
    pattern: &regex::Regex,
    max: usize,
    send: impl Fn(crate::TextSaid),
) {
    use crate::TextSaid;
    let started = Instant::now();
    let (paths, queue) = mpsc::sync_channel(256);
    let (found, documents) = mpsc::channel();
    let mut batch = Vec::new();
    let mut matches = 0usize;
    std::thread::scope(|scope| {
        scope.spawn(move || walk(folder, request, run, &paths));
        let readers = scope.spawn(move || read_all(queue, run, &found));
        let mut last_sent = Instant::now();
        for document in documents {
            if !current(run) {
                break;
            }
            for (i, (label, text)) in document.lines.iter().enumerate() {
                let spans: Vec<_> = pattern.find_iter(text).map(|m| (m.start(), m.end())).collect();
                if !spans.is_empty() {
                    batch.push(text_match(&document.path, i + 1, label, text, &spans));
                    matches += 1;
                    if matches >= max {
                        break;
                    }
                }
            }
            if !batch.is_empty() && (batch.len() >= 1000 || last_sent.elapsed() >= Duration::from_millis(50)) {
                send(TextSaid::Matches(std::mem::take(&mut batch)));
                last_sent = Instant::now();
            }
            if matches >= max {
                stop(run);
                break;
            }
        }
        let _ = readers.join();
    });
    if !batch.is_empty() {
        send(TextSaid::Matches(batch));
    }
    send(TextSaid::Summary {
        elapsed_ms: Some(started.elapsed().as_secs_f64() * 1000.),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_model::cut::Cut;
    use std::io::Write;

    fn zip(path: &Path, files: &[(&str, &str)]) {
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, body) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(body.as_bytes()).unwrap();
        }
        z.finish().unwrap();
    }

    fn pairs(lines: &[(&str, &str)]) -> Lines {
        lines.iter().map(|(l, t)| (l.to_string(), t.to_string())).collect()
    }

    #[test]
    fn reads_word_powerpoint_opendocument_and_epub() {
        let dir = std::env::temp_dir().join(format!("glint-doctext-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read = |name: &str| read(&dir.join(name));

        zip(
            &dir.join("a.docx"),
            &[(
                "word/document.xml",
                r#"<w:document xmlns:w="w"><w:body><w:p><w:r><w:t>Hello</w:t></w:r><w:r><w:tab/><w:t xml:space="preserve"> brave &amp; </w:t></w:r><w:r><w:t>new world</w:t></w:r></w:p><w:p/><w:tbl><w:tr><w:tc><w:p><w:r><w:t>In a table</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>"#,
            )],
        );
        assert_eq!(
            read("a.docx").unwrap(),
            pairs(&[("¶ 1", "Hello brave & new world"), ("¶ 2", "In a table")])
        );

        zip(
            &dir.join("b.pptx"),
            &[
                (
                    "ppt/slides/slide10.xml",
                    r#"<p:sld xmlns:a="a" xmlns:p="p"><a:p><a:r><a:t>Tenth</a:t></a:r></a:p></p:sld>"#,
                ),
                (
                    "ppt/slides/slide2.xml",
                    r#"<p:sld xmlns:a="a" xmlns:p="p"><a:p><a:r><a:t>Second </a:t></a:r><a:r><a:t>slide</a:t></a:r></a:p></p:sld>"#,
                ),
            ],
        );
        assert_eq!(
            read("b.pptx").unwrap(),
            pairs(&[("slide 2", "Second slide"), ("slide 10", "Tenth")]),
            "in the slides' order, not the zip's"
        );

        zip(
            &dir.join("c.odt"),
            &[(
                "content.xml",
                r#"<office:document-content xmlns:text="t" xmlns:office="o"><office:body><text:h>Title</text:h><text:p>Some <text:span>styled</text:span><text:s/>text</text:p></office:body></office:document-content>"#,
            )],
        );
        assert_eq!(
            read("c.odt").unwrap(),
            pairs(&[("¶ 1", "Title"), ("¶ 2", "Some styled text")])
        );

        zip(
            &dir.join("d.odp"),
            &[(
                "content.xml",
                r#"<office:document-content xmlns:draw="d" xmlns:text="t"><draw:page><text:p>One</text:p></draw:page><draw:page><text:p>Two</text:p></draw:page></office:document-content>"#,
            )],
        );
        assert_eq!(read("d.odp").unwrap(), pairs(&[("slide 1", "One"), ("slide 2", "Two")]));

        zip(
            &dir.join("e.epub"),
            &[
                (
                    "META-INF/container.xml",
                    r#"<container><rootfiles><rootfile full-path="OEBPS/book.opf"/></rootfiles></container>"#,
                ),
                (
                    "OEBPS/book.opf",
                    r#"<package><manifest><item id="c1" href="one.xhtml"/><item id="c2" href="Chapter%20two.xhtml#top"/></manifest><spine><itemref idref="c2"/><itemref idref="c1"/></spine></package>"#,
                ),
                (
                    "OEBPS/one.xhtml",
                    "<html><body><p>Chapter one&#8217;s text</p></body></html>",
                ),
                (
                    "OEBPS/Chapter two.xhtml",
                    "<html><body><h1>Prologue</h1><p>It&nbsp;begins.<br/>Again.</p></body></html>",
                ),
            ],
        );
        assert_eq!(
            read("e.epub").unwrap(),
            pairs(&[
                ("chapter 1", "Prologue"),
                ("chapter 1", "It begins. Again."),
                ("chapter 2", "Chapter one’s text")
            ])
        );

        assert!(matches!(read("missing.pdf"), Err(Error::Io(_))));
        std::fs::write(dir.join("broken.docx"), b"not a zip").unwrap();
        assert!(matches!(read("broken.docx"), Err(Error::Zip(_))));
        std::fs::write(dir.join("blank.docx"), b"").unwrap();
        assert_eq!(
            read("blank.docx").unwrap(),
            pairs(&[]),
            "Office's New menu makes empty files: no text, not unreadable"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn matches_as_ripgrep_would() {
        let search = |query: &str, case_sensitive, whole_word, regex| DocSearch {
            query: query.into(),
            path: String::new(),
            matching: MatchOptions {
                case_sensitive,
                whole_word,
                regex,
            },
            exclusions: vec![],
            everything: false,
            ocr: false,
        };
        assert!(
            pattern(&search("glint", false, false, false))
                .unwrap()
                .is_match("GLINT rocks"),
            "smart case: lowercase ignores case"
        );
        assert!(
            !pattern(&search("Glint", false, false, false))
                .unwrap()
                .is_match("glint"),
            "an uppercase letter matches exactly"
        );
        assert!(!pattern(&search("glint", true, false, false)).unwrap().is_match("Glint"));
        let dot = pattern(&search("a.b", false, false, false)).unwrap();
        assert!(
            dot.is_match("a.b") && !dot.is_match("axb"),
            "a literal unless a regular expression"
        );
        assert!(!pattern(&search("cat", false, true, false)).unwrap().is_match("concat"));
        assert!(
            pattern(&search("c.t|dog", false, true, true))
                .unwrap()
                .is_match("the dog")
        );
        assert!(pattern(&search("[", false, false, true)).is_err());

        let found = text_match(Path::new(r"C:\d\a.pdf"), 7, "p. 2", "find é here", &[(5, 7)]);
        assert_eq!(
            found,
            crate::TextMatch {
                path: r"C:\d\a.pdf".into(),
                text: Some("find é here\n".into()),
                line_number: Some(7),
                hits: vec![(5, 7)],
                label: Some("p. 2".into())
            }
        );
        assert_eq!(found.text.as_deref().unwrap().cut(5..7), "é");
        // A text file's line has no label: the window shows its number.
        let plain = text_match(Path::new(r"C:\d\a.txt"), 3, "", "the needle", &[(4, 10)]);
        assert_eq!((plain.label, plain.line_number), (None, Some(3)));
    }

    #[test]
    fn long_lines_are_cut_and_exclusions_match_names() {
        let parts = cut("p. 1".into(), "word ".repeat(1000).trim().to_string());
        assert!(
            parts.len() >= 3
                && parts
                    .iter()
                    .all(|(l, t)| l == "p. 1" && t.len() <= MAX_LINE && !t.ends_with(' '))
        );
        let wide = cut("¶ 1".into(), "é".repeat(1500));
        assert!(
            wide.len() == 2 && wide.iter().all(|(_, t)| t.len() <= MAX_LINE),
            "cut between characters"
        );

        let plain = DocSearch {
            query: String::new(),
            path: String::new(),
            matching: MatchOptions::default(),
            exclusions: vec![],
            everything: false,
            ocr: false,
        };
        let ocr = DocSearch {
            ocr: true,
            ..plain.clone()
        };
        assert!(
            is_document("Report.PDF", &plain)
                && is_document("a.b.xlsx", &plain)
                && !is_document("~$Report.docx", &plain)
                && !is_document("pdf", &plain)
                && !is_document("notes.txt", &plain)
        );
        assert!(
            !is_document("scan.png", &plain) && is_document("scan.PNG", &ocr) && !is_document("notes.txt", &ocr),
            "pictures with OCR only"
        );
        assert!(glob("node_modules", "Node_Modules"));
        assert!(glob("*.pdf", "Report.PDF") && !glob("*.pdf", "report.pdf.bak"));
        assert!(glob("img_????.jpg", "IMG_0042.jpg") && !glob("img_????.jpg", "IMG_42.jpg"));
        assert!(glob("*a*b*c*", "xxAyyBzzC") && !glob("*a*b*c*", "xxCyyBzzA"));
        assert!(glob("*", "") && !glob("a", ""));
        assert_eq!(unescape_url("Chapter%201%2Fend.xhtml"), "Chapter 1/end.xhtml");
        assert_eq!(unescape_url("100%.xhtml"), "100%.xhtml");
    }

    #[test]
    fn walks_to_documents_only() {
        let dir = std::env::temp_dir().join(format!("glint-docwalk-{}", std::process::id()));
        for folder in ["sub", "node_modules", ".hidden"] {
            std::fs::create_dir_all(dir.join(folder)).unwrap();
        }
        for file in [
            "a.pdf",
            "sub/b.DOCX",
            "sub/notes.txt",
            "sub/~$b.docx",
            "node_modules/c.pdf",
            ".hidden/d.pdf",
            "skip.xlsx",
        ] {
            std::fs::write(dir.join(file), b"x").unwrap();
        }
        let request = |everything| DocSearch {
            query: String::new(),
            path: String::new(),
            matching: MatchOptions::default(),
            exclusions: vec!["node_modules".into(), "*.pdf".into(), "skip.xlsx".into()],
            everything,
            ocr: false,
        };
        let found = |everything| {
            let run = begin();
            let (tx, rx) = mpsc::sync_channel(64);
            walk(&dir, &request(everything), run, &tx);
            drop(tx);
            let mut names: Vec<String> = rx
                .iter()
                .map(|p| p.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/"))
                .collect();
            names.sort();
            names
        };
        assert_eq!(
            found(false),
            ["a.pdf", "sub/b.DOCX"],
            "*.pdf doesn't hide documents; the folder, the exact name and Office's owner file do"
        );
        assert_eq!(
            found(true),
            [
                ".hidden/d.pdf",
                "a.pdf",
                "node_modules/c.pdf",
                "skip.xlsx",
                "sub/b.DOCX"
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
