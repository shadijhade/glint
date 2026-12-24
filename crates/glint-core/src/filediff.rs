//! Compare two files: text side by side, by Difftastic's structural diff when it's installed (what
//! changed in the code, not its layout) or a line diff otherwise; and bytes, a window of each at a
//! time with the next place they differ.

use crate::fsx::ms_since;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::{said, textenc};
use glint_model::cut::Cut;
use glint_model::english;
use glint_model::num::usize_from_u64;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

/// The most of a file compared as text.
const TEXT_BYTES: u64 = 8 << 20;
/// How long Difftastic may take before the line diff answers instead.
const DIFFTASTIC_TIME: Duration = Duration::from_secs(5);
/// The most Difftastic may say.
const DIFFTASTIC_OUTPUT: usize = 8 << 20;

/// Why a file couldn't be read, to compare it or show its bytes.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A file couldn't be opened.
    #[error("{}", said(english!("Couldn't open “{path}”: {error}"), &[("path", .path.as_str()), ("error", &.error.to_string())]))]
    Open {
        /// The file's path.
        path: String,
        /// Why it couldn't be opened.
        error: io::Error,
    },
    /// A file couldn't be read.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Who compared two files as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextEngine {
    /// Difftastic, which reads the files' language.
    Difftastic,
    /// Glint's own comparison, line by line.
    Lines,
}

/// Two files side by side, as text.
#[derive(Debug, Default)]
pub struct TextCompare {
    /// The left file's lines, without line ends.
    pub left: Vec<String>,
    /// The right file's lines, without line ends.
    pub right: Vec<String>,
    /// The rows side by side, by line (from 0) on each side; None where only the other side has one.
    pub rows: Vec<[Option<u32>; 2]>,
    /// The changed lines on each side, with what changed in them: [start, end) in UTF-16 units of the
    /// line; none listed means the whole line.
    pub left_changes: HashMap<u32, Vec<[u32; 2]>>,
    /// The same as `left_changes`, for the right file.
    pub right_changes: HashMap<u32, Vec<[u32; 2]>>,
    /// Who compared them; None when they weren't compared as text (binary, or too big).
    pub engine: Option<TextEngine>,
    /// The language Difftastic read them as ("Rust").
    pub language: Option<String>,
    /// Difftastic was asked and knows no structure in them (notes, a log): Glint's own comparison says more.
    pub plain: bool,
    /// Either isn't text, as the previews tell it: compare the bytes instead.
    pub binary: bool,
    /// Either is over `TEXT_BYTES`.
    pub too_big: bool,
    /// How long the comparison took, in milliseconds.
    pub elapsed: f64,
}

/// Which whitespace differences a comparison ignores.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreWhitespace {
    /// None, so every difference counts.
    #[default]
    None,
    /// Whitespace at the end of a line.
    Trailing,
    /// All whitespace.
    All,
}

/// How two files are compared as text.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CompareOptions {
    /// Which whitespace differences are ignored.
    pub ignore_whitespace: IgnoreWhitespace,
    /// Whether letter case is ignored.
    pub ignore_case: bool,
    /// Compare line by line, without Difftastic.
    pub line_mode: bool,
}

/// Whether `bytes` are text in UTF-8, as Difftastic takes every file to be.
fn is_utf8(bytes: &[u8]) -> bool {
    !bytes[..bytes.len().min(8192)].contains(&0) && std::str::from_utf8(bytes).is_ok()
}

/// A file's text, lines evened out (CRLF or LF); None when it's binary. In an older encoding or UTF-16 it is read as the
/// previews read it. In a text that is UTF-8 but for some bytes these are written out, so that two different ones are a
/// change.
fn text_of(bytes: &[u8]) -> Option<String> {
    let text = if is_utf8(bytes) {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        let read = textenc::decode(bytes, false);
        if read.binary {
            return None;
        }
        if read.encoding == "UTF-8" {
            with_broken_bytes(bytes)
        } else {
            read.text
        }
    };
    Some(text.replace("\r\n", "\n"))
}

/// `bytes` as UTF-8, each one that is no letter as "\u{fffd}" and its number.
fn with_broken_bytes(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len());
    for part in bytes.utf8_chunks() {
        text.push_str(part.valid());
        for byte in part.invalid() {
            let _ = write!(text, "\u{fffd}{byte:02X}");
        }
    }
    text
}

/// The UTF-16 offset of byte `at` in `line`: Difftastic counts bytes, and the spans are in UTF-16 units.
fn utf16_at(line: &str, at: usize) -> u32 {
    let at = (0..=at.min(line.len()))
        .rev()
        .find(|&i| line.is_char_boundary(i))
        .unwrap_or(0);
    u32::try_from(line.cut(..at).encode_utf16().count()).unwrap_or(u32::MAX)
}

fn normalize_line(line: &str, options: CompareOptions) -> String {
    let trimmed = match options.ignore_whitespace {
        IgnoreWhitespace::None => line.to_string(),
        IgnoreWhitespace::Trailing => line.trim_end().to_string(),
        IgnoreWhitespace::All => line.chars().filter(|c| !c.is_whitespace()).collect(),
    };
    if options.ignore_case {
        trimmed.to_lowercase()
    } else {
        trimmed
    }
}

fn tokenize_line(line: &str) -> Vec<(usize, usize)> {
    let mut tokens = Vec::new();
    let mut chars = line.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        let mut end = start + ch.len_utf8();
        if ch.is_alphanumeric() || ch == '_' {
            while let Some(&(_, next)) = chars.peek() {
                if next.is_alphanumeric() || next == '_' {
                    end += next.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
        } else if ch.is_whitespace() {
            while let Some(&(_, next)) = chars.peek() {
                if next.is_whitespace() {
                    end += next.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
        }
        tokens.push((start, end));
    }
    tokens
}

fn chars_eq(a: char, b: char, ignore_case: bool) -> bool {
    a == b || (ignore_case && a.to_lowercase().eq(b.to_lowercase()))
}

fn tokens_eq(a: &str, b: &str, options: CompareOptions) -> bool {
    if options.ignore_whitespace == IgnoreWhitespace::All
        && a.chars().all(char::is_whitespace)
        && b.chars().all(char::is_whitespace)
    {
        return true;
    }
    if options.ignore_case {
        a.chars().count() == b.chars().count() && a.chars().zip(b.chars()).all(|(x, y)| chars_eq(x, y, true))
    } else {
        a == b
    }
}

/// A byte range `[start, end)` in a line.
type Span = (usize, usize);

/// Refines a paired unmatched byte range `(ls..le)` and `(rs..re)` by trimming shared prefix/suffix
/// characters when the two slices are closely related (e.g. a single-character edit inside an identifier).
fn refine_pair(
    left: &str,
    right: &str,
    (ls, le): Span,
    (rs, re): Span,
    ignore_case: bool,
) -> (Option<Span>, Option<Span>, bool) {
    let (lt, rt) = (left.cut(ls..le), right.cut(rs..re));
    let mut p_chars = 0usize;
    let mut p_l = 0usize;
    let mut p_r = 0usize;
    for (lc, rc) in lt.chars().zip(rt.chars()) {
        if chars_eq(lc, rc, ignore_case) {
            p_chars += 1;
            p_l += lc.len_utf8();
            p_r += rc.len_utf8();
        } else {
            break;
        }
    }
    let (lt_rem, rt_rem) = (lt.cut(p_l..), rt.cut(p_r..));
    let mut s_chars = 0usize;
    let mut s_l = 0usize;
    let mut s_r = 0usize;
    for (lc, rc) in lt_rem.chars().rev().zip(rt_rem.chars().rev()) {
        if chars_eq(lc, rc, ignore_case) {
            s_chars += 1;
            s_l += lc.len_utf8();
            s_r += rc.len_utf8();
        } else {
            break;
        }
    }
    let max_chars = lt.chars().count().max(rt.chars().count());
    if max_chars > 0 && (p_chars + s_chars >= 3 || (p_chars + s_chars) * 2 >= max_chars) {
        let nl = (ls + p_l, le - s_l);
        let nr = (rs + p_r, re - s_r);
        (
            (nl.0 < nl.1).then_some(nl),
            (nr.0 < nr.1).then_some(nr),
            p_chars + s_chars > 0,
        )
    } else {
        ((ls < le).then_some((ls, le)), (rs < re).then_some((rs, re)), false)
    }
}

/// Word and character diff spans `[start, end)` in UTF-16 units for two paired modified lines.
/// Returns empty vecs when the whole lines are unrelated (so the whole line is tinted without noisy sub-marks).
fn line_spans(left: &str, right: &str, options: CompareOptions) -> (Vec<[u32; 2]>, Vec<[u32; 2]>) {
    let (left_eff, right_eff) = if options.ignore_whitespace == IgnoreWhitespace::Trailing {
        (left.trim_end(), right.trim_end())
    } else {
        (left, right)
    };
    let (ltoks, rtoks) = (tokenize_line(left_eff), tokenize_line(right_eff));
    if ltoks.is_empty() || rtoks.is_empty() || ltoks.len() * rtoks.len() > 40_000 {
        return (Vec::new(), Vec::new());
    }
    let (left_count, right_count) = (ltoks.len(), rtoks.len());
    let mut dp = vec![0u16; (left_count + 1) * (right_count + 1)];
    let stride = right_count + 1;
    for left_at in (0..left_count).rev() {
        let lt = left_eff.cut(ltoks[left_at].0..ltoks[left_at].1);
        for right_at in (0..right_count).rev() {
            let rt = right_eff.cut(rtoks[right_at].0..rtoks[right_at].1);
            dp[left_at * stride + right_at] = if tokens_eq(lt, rt, options) {
                dp[(left_at + 1) * stride + (right_at + 1)] + 1
            } else {
                dp[(left_at + 1) * stride + right_at].max(dp[left_at * stride + (right_at + 1)])
            };
        }
    }
    let mut matches = Vec::new();
    let (mut left_at, mut right_at) = (0, 0);
    let mut meaningful_match = false;
    while left_at < left_count && right_at < right_count {
        let lt = left_eff.cut(ltoks[left_at].0..ltoks[left_at].1);
        let rt = right_eff.cut(rtoks[right_at].0..rtoks[right_at].1);
        if tokens_eq(lt, rt, options) {
            if !lt.chars().all(char::is_whitespace) {
                meaningful_match = true;
            }
            matches.push((left_at, right_at));
            left_at += 1;
            right_at += 1;
        } else if dp[(left_at + 1) * stride + right_at] >= dp[left_at * stride + (right_at + 1)] {
            left_at += 1;
        } else {
            right_at += 1;
        }
    }
    matches.push((left_count, right_count));

    let mut l_spans: Vec<[u32; 2]> = Vec::new();
    let mut r_spans: Vec<[u32; 2]> = Vec::new();
    let mut prev_l = 0usize;
    let mut prev_r = 0usize;
    for (mi, mj) in matches {
        let l_range = (prev_l < mi).then(|| (ltoks[prev_l].0, ltoks[mi - 1].1));
        let r_range = (prev_r < mj).then(|| (rtoks[prev_r].0, rtoks[mj - 1].1));
        let (l_range, r_range) = match (l_range, r_range) {
            (Some(lr), Some(rr)) => {
                let (nl, nr, refined) = refine_pair(left_eff, right_eff, lr, rr, options.ignore_case);
                if refined {
                    meaningful_match = true;
                }
                (nl, nr)
            }
            other => other,
        };
        let push_span = |spans: &mut Vec<[u32; 2]>, text: &str, range: Option<(usize, usize)>| {
            let Some((from, to)) = range else { return };
            if options.ignore_whitespace == IgnoreWhitespace::All && text.cut(from..to).chars().all(char::is_whitespace)
            {
                return;
            }
            let (u_start, u_end) = (utf16_at(text, from), utf16_at(text, to));
            if u_start < u_end {
                if let Some(last) = spans.last_mut().filter(|last| last[1] >= u_start) {
                    last[1] = last[1].max(u_end);
                } else {
                    spans.push([u_start, u_end]);
                }
            }
        };
        push_span(&mut l_spans, left_eff, l_range);
        push_span(&mut r_spans, right_eff, r_range);
        prev_l = mi + 1;
        prev_r = mj + 1;
    }

    if !meaningful_match {
        return (Vec::new(), Vec::new());
    }
    (l_spans, r_spans)
}

/// The rows and changed lines from a line diff: what's the same pairs up, a change's lines pair up
/// as far as both sides have them.
fn by_lines(left: &str, right: &str, options: CompareOptions, compare: &mut TextCompare) {
    use gix_imara_diff::{Algorithm, Diff, InternedInput};
    if compare.left.is_empty() && !left.is_empty() {
        compare.left = left.lines().map(str::to_string).collect();
    }
    if compare.right.is_empty() && !right.is_empty() {
        compare.right = right.lines().map(str::to_string).collect();
    }
    let norm_a: String;
    let norm_b: String;
    let (a_str, b_str) = if options.ignore_whitespace == IgnoreWhitespace::None && !options.ignore_case {
        (left, right)
    } else {
        let joined = |lines: &[String]| {
            lines.iter().fold(String::new(), |mut out, line| {
                let _ = writeln!(out, "{}", normalize_line(line, options));
                out
            })
        };
        norm_a = joined(&compare.left);
        norm_b = joined(&compare.right);
        (norm_a.as_str(), norm_b.as_str())
    };
    let input = InternedInput::new(a_str, b_str);
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    let (before, mut i, mut j) = (u32::try_from(input.before.len()).unwrap_or(u32::MAX), 0u32, 0u32);
    for hunk in diff.hunks() {
        while i < hunk.before.start {
            compare.rows.push([Some(i), Some(j)]);
            (i, j) = (i + 1, j + 1);
        }
        let (removed, added) = (hunk.before.end - hunk.before.start, hunk.after.end - hunk.after.start);
        for k in 0..removed.max(added) {
            let (l, r) = (
                (k < removed).then_some(hunk.before.start + k),
                (k < added).then_some(hunk.after.start + k),
            );
            let (l_spans, r_spans) = match (l, r) {
                (Some(li), Some(ri)) => match (compare.left.get(li as usize), compare.right.get(ri as usize)) {
                    (Some(lt), Some(rt)) => line_spans(lt, rt, options),
                    _ => (Vec::new(), Vec::new()),
                },
                _ => (Vec::new(), Vec::new()),
            };
            if let Some(l) = l {
                compare.left_changes.insert(l, l_spans);
            }
            if let Some(r) = r {
                compare.right_changes.insert(r, r_spans);
            }
            compare.rows.push([l, r]);
        }
        (i, j) = (hunk.before.end, hunk.after.end);
    }
    while i < before {
        compare.rows.push([Some(i), Some(j)]);
        (i, j) = (i + 1, j + 1);
    }
    compare.engine = Some(TextEngine::Lines);
}

/// Whether `language`, as Difftastic names what it read the files as, is only text to it: a kind of file it doesn't know,
/// or code it gave up on, whose reason follows in brackets.
fn is_plain(language: &str) -> bool {
    language == "Text" || language.starts_with("Text (")
}

/// Difftastic's answer, read into rows and changes: its `aligned_lines` pair lines up, its `chunks`
/// say what changed in each. False when it's not there, took too long, knows no structure in
/// them, or said something else.
fn by_difftastic(left: &Path, right: &Path, compare: &mut TextCompare) -> bool {
    let Ok(mut command) = crate::tools::command("difftastic") else {
        return false;
    };
    command
        .args(["--display", "json", "--color", "never"])
        .arg(left)
        .arg(right)
        .env("DFT_UNSTABLE", "yes")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let Ok(mut child) = command.spawn() else { return false };
    let mut stdout = child.stdout.take();
    let reader = crate::named_thread("difftastic-out", move || {
        let mut out = Vec::new();
        if let Some(stdout) = stdout.as_mut() {
            let _ = stdout.take(DIFFTASTIC_OUTPUT as u64 + 1).read_to_end(&mut out);
        }
        out
    });
    let deadline = Instant::now() + DIFFTASTIC_TIME;
    let finished = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success() || status.code() == Some(1),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let out = reader.join().unwrap_or_default();
    if !finished || out.len() > DIFFTASTIC_OUTPUT {
        return false;
    }
    let Ok(answer) = serde_json::from_slice::<serde_json::Value>(&out) else {
        return false;
    };
    let language = answer.get("language").and_then(|l| l.as_str());
    if language.is_some_and(is_plain) {
        // Of a line of plain text it lists every word as changed, not only those that did.
        compare.plain = true;
        return false;
    }
    let Some(aligned) = answer.get("aligned_lines").and_then(|a| a.as_array()) else {
        return false;
    };
    let (lefts, rights) = (compare.left.len() as u64, compare.right.len() as u64);
    let side =
        |v: &serde_json::Value, count: u64| v.as_u64().filter(|&n| n < count).and_then(|n| u32::try_from(n).ok());
    for pair in aligned {
        let (l, r) = (side(&pair[0], lefts), side(&pair[1], rights));
        if l.is_some() || r.is_some() {
            compare.rows.push([l, r]);
        }
    }
    // Only what its chunks list changed: a line one side has alone that they don't (the same code laid
    // out on more lines) shows as it is, across from nothing.
    for line in answer
        .get("chunks")
        .and_then(|c| c.as_array())
        .into_iter()
        .flatten()
        .filter_map(|c| c.as_array())
        .flatten()
    {
        for (key, lines, changes) in [
            ("lhs", &compare.left, &mut compare.left_changes),
            ("rhs", &compare.right, &mut compare.right_changes),
        ] {
            let Some(side) = line.get(key) else { continue };
            let Some(number) = side
                .get("line_number")
                .and_then(serde_json::Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .filter(|&n| (n as usize) < lines.len())
            else {
                continue;
            };
            let text = &lines[number as usize];
            let spans = changes.entry(number).or_default();
            for change in side.get("changes").and_then(|c| c.as_array()).into_iter().flatten() {
                let at = |key: &str| usize_from_u64(change.get(key).and_then(serde_json::Value::as_u64).unwrap_or(0));
                spans.push([utf16_at(text, at("start")), utf16_at(text, at("end"))]);
            }
        }
    }
    compare.engine = Some(TextEngine::Difftastic);
    compare.language = language.map(str::to_string);
    true
}

/// Opens `path` for reading.
///
/// # Errors
///
/// When `path` can't be opened.
fn open(path: &Path) -> Result<File, Error> {
    File::open(path).map_err(|error| Error::Open {
        path: path.display().to_string(),
        error,
    })
}

/// Reads at most `TEXT_BYTES` of `path`, and whether there was more.
///
/// # Errors
///
/// When `path` can't be opened or read.
fn read_capped(path: &Path) -> Result<(Vec<u8>, bool), Error> {
    let file = open(path)?;
    let size = file.metadata()?.len();
    if size > TEXT_BYTES {
        return Ok((Vec::new(), true));
    }
    let mut bytes = Vec::with_capacity(usize_from_u64(size));
    file.take(TEXT_BYTES).read_to_end(&mut bytes)?;
    Ok((bytes, false))
}

/// Two text files side by side as lines, and which of them changed.
///
/// # Errors
///
/// When either file can't be opened or read.
fn compare_text(left: &Path, right: &Path, options: CompareOptions) -> Result<TextCompare, Error> {
    let started = Instant::now();
    let mut compare = TextCompare::default();
    let ((left_bytes, left_big), (right_bytes, right_big)) = (read_capped(left)?, read_capped(right)?);
    compare.too_big = left_big || right_big;
    let (Some(left_text), Some(right_text)) = (text_of(&left_bytes), text_of(&right_bytes)) else {
        compare.binary = !compare.too_big;
        compare.elapsed = ms_since(started);
        return Ok(compare);
    };
    if compare.too_big {
        compare.elapsed = ms_since(started);
        return Ok(compare);
    }
    let lines_of = |text: &str| text.lines().map(str::to_string).collect();
    (compare.left, compare.right) = (lines_of(&left_text), lines_of(&right_text));
    let use_difftastic = !options.line_mode
        && options.ignore_whitespace == IgnoreWhitespace::None
        && !options.ignore_case
        && is_utf8(&left_bytes)
        && is_utf8(&right_bytes);
    if !use_difftastic || !by_difftastic(left, right, &mut compare) {
        (compare.rows, compare.left_changes, compare.right_changes) = Default::default();
        // The mark at the start of a text says how it is written, and is none of it.
        let unmarked = |text: &str| text.trim_start_matches('\u{feff}').to_owned();
        let (left_text, right_text) = (unmarked(&left_text), unmarked(&right_text));
        (compare.left, compare.right) = (lines_of(&left_text), lines_of(&right_text));
        by_lines(&left_text, &right_text, options, &mut compare);
    }
    compare.elapsed = ms_since(started);
    Ok(compare)
}

/// Two text files side by side; `binary` or `too_big` when they're to be compared by their bytes.
///
/// # Errors
///
/// Any error from reading the files, or from the task that runs it.
pub async fn compare_text_files(
    left: PathBuf,
    right: PathBuf,
    options: Option<CompareOptions>,
) -> Result<TextCompare, Error> {
    spawn_blocking(move || compare_text(&left, &right, options.unwrap_or_default())).await?
}

/// Reads `len` bytes of `path` from `offset`, and the file's size.
///
/// # Errors
///
/// When `path` can't be opened, sought in or read.
fn read_at(path: &Path, offset: u64, len: usize) -> Result<(u64, Vec<u8>), Error> {
    let mut file = open(path)?;
    let size = file.metadata()?.len();
    file.seek(SeekFrom::Start(offset.min(size)))?;
    let mut bytes = Vec::with_capacity(len);
    file.take(len as u64).read_to_end(&mut bytes)?;
    Ok((size, bytes))
}

/// A window of both files' bytes: their sizes, and their bytes from the same offset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BytesWindow {
    /// The left file's size in bytes.
    pub left_size: u64,
    /// The right file's size in bytes.
    pub right_size: u64,
    /// The left file's bytes from the offset. Fewer than asked for at the end of the file.
    pub left: Vec<u8>,
    /// The right file's bytes from the offset.
    pub right: Vec<u8>,
}

/// `len` bytes of each file from `offset` (at most 1 MB), for the hex view.
///
/// # Errors
///
/// When either file can't be opened or read, or from the task that runs it.
pub async fn compare_bytes(left: PathBuf, right: PathBuf, offset: u64, len: u32) -> Result<BytesWindow, Error> {
    spawn_blocking(move || {
        let len = len.min(1 << 20) as usize;
        let ((left_size, left), (right_size, right)) = (read_at(&left, offset, len)?, read_at(&right, offset, len)?);
        Ok(BytesWindow {
            left_size,
            right_size,
            left,
            right,
        })
    })
    .await?
}

/// `len` bytes of a file from `offset` (at most 1 MB), for the preview's hex view, and its size.
///
/// # Errors
///
/// When `path` can't be opened or read, or from the task that runs it.
pub async fn file_bytes(path: PathBuf, offset: u64, len: u32) -> Result<(u64, Vec<u8>), Error> {
    spawn_blocking(move || read_at(&path, offset, len.min(1 << 20) as usize)).await?
}

/// The first offset at or after `from` where the files differ (a byte, or one ending before the
/// other); None when they're the same from there on.
///
/// # Errors
///
/// When either file can't be opened, sought in or read.
fn next_difference(left: &Path, right: &Path, from: u64) -> Result<Option<u64>, Error> {
    let open_at = |path: &Path| -> Result<File, Error> {
        let mut file = open(path)?;
        file.seek(SeekFrom::Start(from))?;
        Ok(file)
    };
    let (mut left_file, mut right_file) = (open_at(left)?, open_at(right)?);
    let (mut left_buf, mut right_buf) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    let mut at = from;
    loop {
        let fill = |file: &mut File, buf: &mut [u8]| -> io::Result<usize> {
            let mut got = 0;
            while got < buf.len() {
                match file.read(&mut buf[got..])? {
                    0 => break,
                    read => got += read,
                }
            }
            Ok(got)
        };
        let (left_read, right_read) = (
            fill(&mut left_file, &mut left_buf)?,
            fill(&mut right_file, &mut right_buf)?,
        );
        let common = left_read.min(right_read);
        if let Some(offset) = left_buf[..common]
            .iter()
            .zip(&right_buf[..common])
            .position(|(left_byte, right_byte)| left_byte != right_byte)
        {
            return Ok(Some(at + offset as u64));
        }
        if left_read != right_read {
            return Ok(Some(at + common as u64));
        }
        if left_read == 0 {
            return Ok(None);
        }
        at += left_read as u64;
    }
}

/// The last offset before `before` where the files differ (the first differing byte in that 16-byte
/// row); None when they're the same up to `before`.
///
/// # Errors
///
/// When either file can't be opened, sought in or read.
fn prev_difference(left: &Path, right: &Path, before: u64) -> Result<Option<u64>, Error> {
    if before == 0 {
        return Ok(None);
    }
    let (mut left_file, mut right_file) = (open(left)?, open(right)?);
    let (size_a, size_b) = (left_file.metadata()?.len(), right_file.metadata()?.len());
    let max_size = size_a.max(size_b);
    let mut end = before.min(max_size);
    if end == 0 {
        return Ok(None);
    }
    let chunk_size = 1usize << 20;
    let (mut left_buf, mut right_buf) = (vec![0u8; chunk_size], vec![0u8; chunk_size]);
    let fill = |file: &mut File, size: u64, start: u64, len: usize, buf: &mut [u8]| -> io::Result<usize> {
        if start >= size {
            return Ok(0);
        }
        file.seek(SeekFrom::Start(start))?;
        let want = len.min(usize_from_u64(size - start));
        let mut got = 0;
        while got < want {
            match file.read(&mut buf[got..want])? {
                0 => break,
                read => got += read,
            }
        }
        Ok(got)
    };
    while end > 0 {
        // The start of a row, rounded up. Rounded down, the read could be up to 15 bytes longer than the buffers.
        let start = end.saturating_sub(chunk_size as u64).next_multiple_of(16);
        let len = usize_from_u64(end - start);
        let (left_read, right_read) = (
            fill(&mut left_file, size_a, start, len, &mut left_buf)?,
            fill(&mut right_file, size_b, start, len, &mut right_buf)?,
        );
        let limit = len.min(left_read.max(right_read));
        if let Some(at) = (0..limit)
            .rev()
            .find(|&at| left_buf.get(at).filter(|_| at < left_read) != right_buf.get(at).filter(|_| at < right_read))
        {
            let row_start = at & !15;
            let first_in_row = (row_start..=at)
                .find(|&row_at| {
                    left_buf.get(row_at).filter(|_| row_at < left_read)
                        != right_buf.get(row_at).filter(|_| row_at < right_read)
                })
                .unwrap_or(at);
            return Ok(Some(start + first_in_row as u64));
        }
        end = start;
    }
    Ok(None)
}

/// Finds the first byte at or after `from` where the files differ, on a thread of the engine's.
///
/// # Errors
///
/// Any error from `next_difference`, or from the task that runs it.
pub async fn next_byte_difference(left: PathBuf, right: PathBuf, from: u64) -> Result<Option<u64>, Error> {
    spawn_blocking(move || next_difference(&left, &right, from)).await?
}

/// Finds the last row before `before` where the files differ, on a thread of the engine's.
///
/// # Errors
///
/// Any error from `prev_difference`, or from the task that runs it.
pub async fn prev_byte_difference(left: PathBuf, right: PathBuf, before: u64) -> Result<Option<u64>, Error> {
    spawn_blocking(move || prev_difference(&left, &right, before)).await?
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn lines_up_two_texts_by_their_lines() {
        let mut compare = TextCompare::default();
        by_lines(
            "a\nb\nc\nd\n",
            "a\nB\nc\nd\ne\n",
            CompareOptions::default(),
            &mut compare,
        );
        assert_eq!(
            compare.rows,
            [
                [Some(0), Some(0)],
                [Some(1), Some(1)],
                [Some(2), Some(2)],
                [Some(3), Some(3)],
                [None, Some(4)]
            ]
        );
        assert_eq!(compare.left_changes.keys().copied().collect::<Vec<_>>(), [1]);
        let mut right: Vec<u32> = compare.right_changes.keys().copied().collect();
        right.sort_unstable();
        assert_eq!(right, [1, 4]);
    }

    /// Bug: letters of an older encoding were all one replacement character, so files that differ in them had "The same
    /// text", and one in UTF-16 was no text at all.
    #[test]
    fn a_text_in_an_older_encoding_or_utf_16_is_compared_as_the_previews_read_it() {
        let dir = crate::testing::Scratch::new("filediff-encodings");
        let put = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            fs::write(&path, bytes).unwrap();
            path
        };
        let compared = |left: &Path, right: &Path| compare_text(left, right, CompareOptions::default()).unwrap();
        let greetings = put("a.txt", b"Viele Gr\xfc\xdfe aus M\xfcnchen\r\nbis bald\r\n");
        let changed = put("b.txt", b"Viele Gr\xf6\xdfe aus M\xfcnchen\r\nbis bald\r\n");
        let found = compared(&greetings, &changed);
        assert_eq!(found.left, ["Viele Grüße aus München", "bis bald"]);
        assert_eq!(found.right[0], "Viele Größe aus München");
        assert_eq!(found.left_changes.keys().collect::<Vec<_>>(), [&0]);
        assert_eq!((found.engine, found.binary), (Some(TextEngine::Lines), false));

        let wide: Vec<u8> = "\u{feff}Viele Grüße aus München\r\nbis bald\r\n"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        // Bug: the mark at the start of a text was a change of its first line.
        let marked = "\u{feff}Viele Grüße aus München\r\nbis bald\r\n";
        for other in [put("wide.txt", &wide), put("marked.txt", marked.as_bytes())] {
            let found = compared(&greetings, &other);
            assert!(!found.binary && found.left == found.right, "{found:?}");
            assert!(
                found.left_changes.is_empty() && found.right_changes.is_empty(),
                "{found:?}"
            );
        }
        // Bug: one that was cut within a letter was read as an older encoding, and each of its letters was a change.
        let whole = put("whole.txt", "Viele Grüße\naus München\n".as_bytes());
        let found = compared(&whole, &put("cut.txt", b"Viele Gr\xc3\xbc\xc3\x9fe\naus M\xc3"));
        assert_eq!(found.right, ["Viele Grüße", "aus M\u{fffd}C3"]);
        assert_eq!(found.right_changes.keys().collect::<Vec<_>>(), [&1]);
        // Bug: two that differ in nothing but such a byte were "The same text".
        let [one, other] = [b"\xe9", b"\xe8"].map(|byte| [b"Gr\xc3\xb6\xc3\x9fe: caf".as_slice(), byte].concat());
        let found = compared(&put("e1.txt", &one), &put("e2.txt", &other));
        assert_eq!(found.left, ["Größe: caf\u{fffd}E9"]);
        assert_eq!(found.left_changes.len(), 1, "{found:?}");
        assert!(
            compared(
                &greetings,
                &put("c.bin", b"PK\x03\x04\x00\x00\x00\x01\x02\x00\xff\xfe\x00")
            )
            .binary
        );
    }

    #[test]
    fn marks_changed_words_and_characters_within_paired_lines() {
        let mut compare = TextCompare::default();
        by_lines(
            "let name = \"world\";\nlet version = \"v0.8.1\";\n",
            "let name = \"Glint\";\nlet version = \"v0.8.2\";\n",
            CompareOptions::default(),
            &mut compare,
        );
        // "world" vs "Glint" at UTF-16 [12..17]
        assert_eq!(compare.left_changes.get(&0), Some(&vec![[12, 17]]));
        assert_eq!(compare.right_changes.get(&0), Some(&vec![[12, 17]]));
        // "1" vs "2" at UTF-16 [20..21]
        assert_eq!(compare.left_changes.get(&1), Some(&vec![[20, 21]]));
        assert_eq!(compare.right_changes.get(&1), Some(&vec![[20, 21]]));
    }

    #[test]
    fn ignores_whitespace_and_case_when_asked() {
        let mut compare = TextCompare::default();
        by_lines(
            "Hello World   \nfoo  bar\n",
            "hello world\nfoo bar\n",
            CompareOptions {
                ignore_whitespace: IgnoreWhitespace::All,
                ignore_case: true,
                line_mode: true,
            },
            &mut compare,
        );
        assert!(compare.left_changes.is_empty() && compare.right_changes.is_empty());
    }

    #[test]
    fn counts_difftastics_bytes_as_the_page_does() {
        assert_eq!(utf16_at("let été = 1;", 4), 4);
        // "été" is 5 bytes and 3 UTF-16 units; U+1F600 is 4 bytes and 2 units.
        assert_eq!(utf16_at("let été = 1;", 9), 7);
        assert_eq!(utf16_at("\u{1F600}x", 4), 2);
        assert_eq!(utf16_at("ab", 99), 2);
    }

    #[test]
    fn finds_where_bytes_differ() {
        let dir = std::env::temp_dir().join(format!("glint-filediff-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b, c) = (dir.join("a.bin"), dir.join("b.bin"), dir.join("c.bin"));
        let mut big = vec![7u8; 3 << 20];
        fs::write(&a, &big).unwrap();
        big[(2 << 20) + 5] = 8;
        fs::write(&b, &big).unwrap();
        fs::write(&c, &big[..100]).unwrap();
        assert_eq!(next_difference(&a, &b, 0).unwrap(), Some((2 << 20) + 5));
        assert_eq!(next_difference(&a, &b, (2 << 20) + 6).unwrap(), None);
        assert_eq!(prev_difference(&a, &b, 3 << 20).unwrap(), Some((2 << 20) + 5));
        assert_eq!(prev_difference(&a, &b, (2 << 20) & !15).unwrap(), None);
        assert_eq!(next_difference(&a, &c, 0).unwrap(), Some(100));
        assert_eq!(prev_difference(&a, &c, 112).unwrap(), Some(100));
        assert_eq!(next_difference(&a, &a, 0).unwrap(), None);
        assert_eq!(prev_difference(&a, &a, 3 << 20).unwrap(), None);
        // Whichever file can't be opened is the one named.
        let missing = dir.join("missing.bin");
        let missing_text = missing.to_string_lossy().into_owned();
        for failed in [
            next_difference(&a, &missing, 0),
            prev_difference(&missing, &a, 1),
            read_at(&missing, 0, 1).map(|_| None),
            compare_text(&a, &missing, CompareOptions::default()).map(|_| None),
        ] {
            let error = failed.unwrap_err();
            assert!(
                matches!(&error, Error::Open { path, .. } if *path == missing_text),
                "{error:?}"
            );
            assert!(
                error
                    .to_string()
                    .starts_with(&format!("Couldn't open “{missing_text}”: ")),
                "{error}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn looks_back_from_an_end_inside_a_row() {
        let dir = std::env::temp_dir().join(format!("glint-filediff-back-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.bin"), dir.join("b.bin"));
        let bytes = vec![7u8; (2 << 20) + 5];
        fs::write(&a, &bytes).unwrap();
        // The window asks past the end when both files got shorter after it read their sizes. Each of these bytes is
        // at an end of the file, or beside where one read ends and the next starts.
        for at in [0, 15, 16, (1 << 20) + 15, (1 << 20) + 16, (2 << 20) + 4] {
            let mut changed = bytes.clone();
            changed[at] = 8;
            fs::write(&b, changed).unwrap();
            assert_eq!(prev_difference(&a, &b, u64::MAX).unwrap(), Some(at as u64));
        }
        fs::write(&b, &bytes[..2 << 20]).unwrap();
        assert_eq!(prev_difference(&a, &b, u64::MAX).unwrap(), Some(2 << 20));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn compares_code_by_its_structure_with_difftastic() {
        if crate::proc::locate("difft").is_none() {
            eprintln!("Difftastic isn't installed: skipped");
            return;
        }
        let dir = std::env::temp_dir().join(format!("glint-difftastic-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.rs"), dir.join("b.rs"));
        fs::write(
            &a,
            "fn main() {\n    let name = \"world\";\n    for i in 0..3 {\n        println!(\"{i}\");\n    }\n}\n",
        )
        .unwrap();
        fs::write(
            &b,
            "fn main() {\n    let name = \"Glint\";\n    for i in 0..3 { println!(\"{i}\"); }\n}\n",
        )
        .unwrap();
        let compare = compare_text(&a, &b, CompareOptions::default()).unwrap();
        assert_eq!(
            (compare.engine, compare.language.as_deref()),
            (Some(TextEngine::Difftastic), Some("Rust"))
        );
        // Only the string changed; the loop on one line is the same code.
        assert_eq!(compare.left_changes.get(&1), Some(&vec![[15, 22]]));
        assert_eq!(compare.right_changes.get(&1), Some(&vec![[15, 22]]));
        assert!(!compare.left_changes.contains_key(&2) && !compare.right_changes.contains_key(&2));
        assert!(
            !compare.left_changes.contains_key(&3),
            "the loop's body, on a line of its own on the left, is the same code"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// Notes have no structure to go by: the words that changed are marked, not the whole of their lines, whether or not
    /// Difftastic is installed.
    #[test]
    fn plain_text_is_marked_word_by_word_with_difftastic_too() {
        assert!(is_plain("Text") && is_plain("Text (exceeded DFT_GRAPH_LIMIT)"));
        assert!(!is_plain("Rust") && !is_plain("TeX"));
        let dir = std::env::temp_dir().join(format!("glint-plain-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
        fs::write(&a, "The film opens before dawn.\nThe end\n").unwrap();
        fs::write(&b, "The film opens just before dawn.\nThe end\n").unwrap();
        let compare = compare_text(&a, &b, CompareOptions::default()).unwrap();
        assert_eq!(
            (compare.engine, compare.language.as_deref()),
            (Some(TextEngine::Lines), None)
        );
        assert_eq!(
            compare.right_changes.get(&0),
            Some(&vec![[15, 20]]),
            "only the new word"
        );
        assert_eq!(compare.plain, crate::proc::locate("difft").is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    /// Why a file couldn't be compared is said in the interface's language; its path and Windows' words go in as
    /// they are.
    #[test]
    fn why_a_file_was_not_compared_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let open = Error::Open {
            path: r"C:\a.txt".into(),
            error: io::Error::other("Access is denied."),
        };
        let said = speaking(Language::Pseudo, || open.to_string());
        assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        assert!(
            said.contains(r"C:\a.txt") && said.contains("Access is denied."),
            "{said}"
        );
    }
}
