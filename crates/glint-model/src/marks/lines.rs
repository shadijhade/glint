//! The text of the homes that are not a file's own streams, and of an export: JSON Lines, UTF-8, `\n`.
//!
//! - `.glint-marks` beside the files: `{"glint-marks":1}`, then one line per item by `"name"`, sorted.
//! - The ledger on this PC: the same lines by `"path"`, with `"why"`.
//! - An export: the labels in the first line, then the lines by path under the folder exported.
//!
//! What comes from outside is data: every reader is capped, refuses a name that leaves its folder, and
//! never panics.

use super::{Label, MAX_LABELS, Marks, TAGS_CAP};
use crate::cut::Cut;
use crate::paths::MAX_NAME_UNITS;
use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Write as _;

/// More is never read of a `.glint-marks`.
pub const BESIDE_MAX_BYTES: usize = 4 << 20;
/// Nor more lines than this.
pub const BESIDE_MAX_LINES: usize = 100_000;

/// More is never read of the ledger or of an export.
pub const LEDGER_MAX_BYTES: usize = 64 << 20;

/// One item's line: whose marks, and what they are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// Beside: the item's name in its folder. The ledger: its full path. An export: its path under the folder.
    pub name: String,
    /// The item's label, tags and comment.
    pub marks: Marks,
    /// When they were set, in Unix seconds (`"at"`; 0 when the line doesn't say).
    pub at: i64,
    /// The ledger's: why the marks are kept on this PC.
    pub why: Option<Why>,
    /// Keys this version doesn't know (a later version's), written back as they were.
    pub rest: serde_json::Map<String, Value>,
}

impl Line {
    /// The key of the item the line names, which the readers give it. Of two lines with one key, the later stands.
    #[must_use]
    pub fn key(&self) -> String {
        key_of(&self.name)
    }
}

/// The key of the item named `name`: the name in lower case.
fn key_of(name: &str) -> String {
    name.to_lowercase()
}

/// Why the ledger keeps an item's marks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// An import waiting for an item that was not there (a drive not connected, a file not found).
    Away,
    /// Neither the item's streams nor its folder can be written (a read-only share, an archive).
    Shut,
}

/// A `.glint-marks` as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Beside {
    /// The format's version, from the first line (1 today).
    pub version: u32,
    /// By name, as the file has them.
    pub lines: Vec<Line>,
    /// Lines left out: not JSON, cut off, past the caps, or a name with `\`, `/` or `..`.
    pub refused: usize,
    /// The lines left out within the caps, as the file has them. Written back ahead of `lines`, so that nothing in the
    /// file is lost and a line Glint writes for an item still comes after them, and wins.
    pub unread: Vec<String>,
    /// Whether the file goes past `BESIDE_MAX_BYTES` or `BESIDE_MAX_LINES`. Written back, it would lose what is past
    /// them.
    pub past_caps: bool,
}

/// A Glint export as read or to be written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Export {
    /// The labels of the PC it came from, in their order (the first line).
    pub labels: Vec<Label>,
    /// By path under the folder exported, with `\` between folders.
    pub lines: Vec<Line>,
}

/// Which file a line is read for: it decides the key of the name and which names are refused.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Beside,
    Ledger,
    Export,
}

/// A name of an item in a folder (beside, and each part of an export's path) is refused when it could leave it.
fn name_ok(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.encode_utf16().count() <= MAX_NAME_UNITS
        && !name.chars().any(|c| c < ' ' || "\\/:*?\"<>|".contains(c))
}

/// The name as the file will hold it (an export's / reads as \), or None when it is refused.
fn checked(kind: Kind, raw: &str) -> Option<String> {
    match kind {
        Kind::Beside => name_ok(raw).then(|| raw.to_string()),
        Kind::Ledger => (!raw.is_empty() && !raw.contains('\0')).then(|| raw.to_string()),
        Kind::Export => {
            let p = raw.replace('/', "\\");
            p.split('\\').all(name_ok).then_some(p)
        }
    }
}

/// A non-empty string, else none.
fn text_of(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_string)
}

/// The tags a line keeps: all of them when they add up to `TAGS_CAP` bytes at most. A `.glint-marks` line is
/// refused whole (it is written back as it was); a ledger's or an export's line keeps the tags that fit, as it
/// has no way back.
///
/// # Errors
///
/// When a `.glint-marks` line's tags add up to more than `TAGS_CAP` bytes.
fn tags_within(tags: Vec<String>, kind: Kind) -> Result<Vec<String>, ()> {
    let mut total: usize = 0;
    for (i, tag) in tags.iter().enumerate() {
        total = total.saturating_add(tag.len());
        if total > TAGS_CAP {
            return match kind {
                Kind::Beside => Err(()),
                Kind::Ledger | Kind::Export => Ok(tags.into_iter().take(i).collect()),
            };
        }
    }
    Ok(tags)
}

/// One line read: Err when refused, else its name and the line (None when it has no marks and nothing else).
///
/// # Errors
///
/// When `s` isn't a JSON object, its name is missing or isn't allowed for `kind`, or its tags add up to
/// more than `TAGS_CAP` bytes beside the files.
fn parse_line(s: &str, kind: Kind) -> Result<(String, Option<Line>), ()> {
    let Ok(Value::Object(mut o)) = serde_json::from_str::<Value>(s) else {
        return Err(());
    };
    let key = if kind == Kind::Beside { "name" } else { "path" };
    let name = match o.remove(key) {
        Some(Value::String(n)) => checked(kind, &n).ok_or(())?,
        _ => return Err(()),
    };
    let label = text_of(o.remove("label").as_ref());
    let tags = match o.remove("tags") {
        Some(Value::Array(a)) => tags_within(a.iter().filter_map(|t| text_of(Some(t))).collect(), kind)?,
        _ => Vec::new(),
    };
    let comment = text_of(o.remove("comment").as_ref());
    let at = o.remove("at").and_then(|v| v.as_i64()).filter(|n| *n >= 0).unwrap_or(0);
    let why = match o.remove("why").as_ref().and_then(Value::as_str) {
        Some("away") => Some(Why::Away),
        Some("shut") => Some(Why::Shut),
        _ => None,
    };
    let marks = Marks { label, tags, comment };
    let kept = !marks.is_empty() || !o.is_empty();
    Ok((
        key_of(&name),
        kept.then_some(Line {
            name,
            marks,
            at,
            why,
            rest: o,
        }),
    ))
}

/// Where a text longer than the cap `max` is cut: after the last line end within its first `max` bytes, so the line
/// that runs past the cap is left out whole. None when the text is within the cap.
fn cut_end(bytes: &[u8], max: usize) -> Option<usize> {
    let within = bytes.get(..max).filter(|_| bytes.len() > max)?;
    Some(within.iter().rposition(|b| *b == b'\n').map_or(0, |at| at + 1))
}

/// The text up to the byte cap ([`cut_end`]), and whether it was cut.
fn capped(text: &str, max: usize) -> (&str, bool) {
    match cut_end(text.as_bytes(), max) {
        Some(end) => (text.cut(..end), true),
        None => (text, false),
    }
}

/// The lines of a text that aren't empty, without their line ends.
fn nonempty(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .filter(|l| !l.trim().is_empty())
}

/// The version in a first line (1 or more) under the key, when it is that line.
fn version_in(line: &str, key: &str) -> Option<u32> {
    let Ok(Value::Object(o)) = serde_json::from_str::<Value>(line) else {
        return None;
    };
    let n = o.get(key)?.as_u64().filter(|n| *n >= 1)?;
    Some(u32::try_from(n).unwrap_or(u32::MAX))
}

/// Item lines read, the later of two for the same item standing.
fn read_items<'a>(lines: impl Iterator<Item = &'a str>, kind: Kind, refused: &mut Vec<&'a str>) -> Vec<Line> {
    let mut slots: Vec<Option<Line>> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for l in lines {
        match parse_line(l, kind) {
            Err(()) => refused.push(l),
            Ok((k, line)) => {
                if let Some(slot) = at.get(&k).and_then(|&i| slots.get_mut(i)) {
                    *slot = line;
                } else {
                    at.insert(k, slots.len());
                    slots.push(line);
                }
            }
        }
    }
    slots.into_iter().flatten().collect()
}

/// A .glint-marks's text, read as far as it can be.
#[must_use]
pub fn read_beside(text: &str) -> Beside {
    let (text, cut) = capped(text, BESIDE_MAX_BYTES);
    let mut it = nonempty(text).peekable();
    let version = it.peek().and_then(|l| version_in(l, "glint-marks"));
    if version.is_some() {
        it.next();
    }
    let mut unread = Vec::new();
    let lines = read_items(it.by_ref().take(BESIDE_MAX_LINES), Kind::Beside, &mut unread);
    let past_lines = it.count();
    Beside {
        version: version.unwrap_or(0),
        lines,
        refused: usize::from(cut) + unread.len() + past_lines,
        unread: unread.into_iter().map(str::to_owned).collect(),
        past_caps: cut || past_lines > 0,
    }
}

/// One line as text: the known keys in order, then the rest sorted by key (a Map's own order can't be relied on).
fn line_text(l: &Line, key: &str) -> String {
    let mut s = format!("{{\"{key}\":{}", Value::String(l.name.clone()));
    let mut put = |k: &str, v: Value| {
        let _ = write!(s, ",{}:{v}", Value::from(k));
    };
    if let Some(x) = &l.marks.label {
        put("label", Value::String(x.clone()));
    }
    if !l.marks.tags.is_empty() {
        put(
            "tags",
            Value::Array(l.marks.tags.iter().cloned().map(Value::String).collect()),
        );
    }
    if let Some(x) = &l.marks.comment {
        put("comment", Value::String(x.clone()));
    }
    if l.at != 0 {
        put("at", Value::from(l.at));
    }
    match l.why {
        Some(Why::Away) => put("why", Value::from("away")),
        Some(Why::Shut) => put("why", Value::from("shut")),
        None => {}
    }
    let mut rest: Vec<(&String, &Value)> = l.rest.iter().filter(|(k, _)| k.as_str() != key).collect();
    rest.sort_unstable_by_key(|&(k, _)| k);
    for (k, v) in rest {
        put(k, v.clone());
    }
    s.push('}');
    s
}

/// The lines to write, sorted by name without regard to case, each ended by a line end.
fn lines_text(lines: &[Line], key: &str) -> String {
    let mut v: Vec<&Line> = lines
        .iter()
        .filter(|l| !l.marks.is_empty() || !l.rest.is_empty())
        .collect();
    v.sort_by_cached_key(|l| (l.name.to_lowercase(), l.name.clone()));
    let mut text = String::new();
    for line in v {
        text.push_str(&line_text(line, key));
        text.push('\n');
    }
    text
}

/// The text of a .glint-marks: the first line, the lines it couldn't read as the file had them, then the lines sorted
/// by name. Empty when there is nothing to keep.
#[must_use]
pub fn write_beside(b: &Beside) -> String {
    let body = lines_text(&b.lines, "name");
    if body.is_empty() && b.unread.is_empty() {
        return body;
    }
    let mut text = format!("{{\"glint-marks\":{}}}\n", b.version.max(1));
    for line in &b.unread {
        text.push_str(line);
        text.push('\n');
    }
    text.push_str(&body);
    text
}

/// A ledger's text as read: its lines, and whether the text goes past what is read of it.
#[must_use = "a text cut short holds lines that weren't read, so its file is to be neither written over nor removed"]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LedgerRead {
    /// The whole text was read.
    Whole(Vec<Line>),
    /// The text is longer than the cap, and only its lines that end within the cap were read.
    Cut {
        /// The lines read.
        lines: Vec<Line>,
        /// How many bytes of the text were read, up to and with the line end of the last line read.
        read: usize,
    },
}

/// A ledger's text, read as far as its first `max` bytes go, or `LEDGER_MAX_BYTES` when that is less. Bytes that
/// aren't UTF-8 read as U+FFFD.
pub fn read_ledger(bytes: &[u8], max: usize) -> LedgerRead {
    let end = cut_end(bytes, max.min(LEDGER_MAX_BYTES));
    let head = String::from_utf8_lossy(end.and_then(|end| bytes.get(..end)).unwrap_or(bytes));
    let mut it = nonempty(&head).peekable();
    if it.peek().is_some_and(|l| version_in(l, "glint-ledger").is_some()) {
        it.next();
    }
    let lines = read_items(it, Kind::Ledger, &mut Vec::new());
    match end {
        Some(read) => LedgerRead::Cut { lines, read },
        None => LedgerRead::Whole(lines),
    }
}

/// The key of the item a line of a ledger's text names ([`Line::key`]), whether or not the line holds marks. None
/// when the line names no item.
#[must_use]
pub fn ledger_key(line: &str) -> Option<String> {
    parse_line(line, Kind::Ledger).ok().map(|(key, _)| key)
}

/// The ledger's text: one line per item, by path.
#[must_use]
pub fn write_ledger(lines: &[Line]) -> String {
    let body = lines_text(lines, "path");
    if body.is_empty() {
        return body;
    }
    format!("{{\"glint-ledger\":1}}\n{body}")
}

/// The text isn't a Glint export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Not a Glint export")]
pub struct NotAnExport;

/// Reads a Glint export's text.
///
/// # Errors
///
/// When `text` is empty, or its first line isn't the header of a Glint export.
pub fn read_export(text: &str) -> Result<Export, NotAnExport> {
    let (text, _) = capped(text, LEDGER_MAX_BYTES);
    let mut it = nonempty(text);
    let first = it.next().ok_or(NotAnExport)?;
    let Ok(Value::Object(o)) = serde_json::from_str::<Value>(first) else {
        return Err(NotAnExport);
    };
    o.get("glint-export")
        .and_then(Value::as_u64)
        .filter(|n| *n >= 1)
        .ok_or(NotAnExport)?;
    let labels = match o.get("labels") {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|v| serde_json::from_value::<Label>(v.clone()).ok())
            .take(MAX_LABELS)
            .collect(),
        _ => Vec::new(),
    };
    let lines = read_items(it, Kind::Export, &mut Vec::new());
    Ok(Export { labels, lines })
}

/// The text of a Glint export.
#[must_use]
pub fn write_export(export: &Export) -> String {
    let labels = serde_json::to_string(&export.labels).unwrap_or_else(|_| "[]".into());
    format!(
        "{{\"glint-export\":1,\"labels\":{labels}}}\n{}",
        lines_text(&export.lines, "path")
    )
}

/// One item's marks as a line of text for the clipboard (Copy marks): the line a `.glint-marks` would hold
/// for it, so that what is copied can be read, kept and pasted back. Empty when there are no marks.
#[must_use]
pub fn clip_text(name: &str, marks: &Marks) -> String {
    let one = Beside {
        version: 1,
        lines: vec![Line {
            name: name.to_string(),
            marks: marks.clone(),
            ..Default::default()
        }],
        ..Beside::default()
    };
    write_beside(&one).lines().nth(1).unwrap_or_default().to_string()
}

/// The marks in a line [`clip_text`] made (Paste marks); None when the text is not such a line or holds no marks.
#[must_use]
pub fn clip_marks(text: &str) -> Option<Marks> {
    let line = text.lines().find(|l| !l.trim().is_empty())?;
    read_beside(line)
        .lines
        .into_iter()
        .next()
        .map(|l| l.marks)
        .filter(|m| !m.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!(
            "{}/../../tests/fixtures/marks/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap_or_default()
    }

    fn line(name: &str, label: &str) -> Line {
        Line {
            name: name.into(),
            marks: Marks {
                label: Some(label.into()),
                ..Marks::default()
            },
            ..Line::default()
        }
    }

    fn names(lines: &[Line]) -> Vec<&str> {
        lines.iter().map(|l| l.name.as_str()).collect()
    }

    /// A ledger's text read whole.
    fn whole(text: &str) -> Vec<Line> {
        match read_ledger(text.as_bytes(), LEDGER_MAX_BYTES) {
            LedgerRead::Whole(lines) => lines,
            LedgerRead::Cut { read, .. } => panic!("cut after {read} bytes"),
        }
    }

    #[test]
    fn a_later_versions_keys_are_kept_and_written_back() {
        let text = fixture("later-version.glint-marks");
        let b = read_beside(&text);
        assert_eq!((b.version, b.lines.len(), b.refused), (2, 2, 0));
        let a = &b.lines[0];
        assert_eq!(a.marks.label.as_deref(), Some("Important"));
        assert_eq!(a.marks.tags, ["x"]);
        assert_eq!((a.marks.comment.as_deref(), a.at), (Some("c"), 1_795_436_917));
        assert_eq!(
            a.rest.keys().cloned().collect::<std::collections::BTreeSet<_>>().len(),
            2
        );
        assert_eq!(a.rest["rating"], 4);
        assert!(a.rest.contains_key("color"));
        assert!(b.lines[1].rest["future"]["nested"].is_array());
        let out = write_beside(&b);
        let mut ls = out.lines();
        assert_eq!(ls.next(), Some("{\"glint-marks\":2}"));
        assert_eq!(
            ls.next(),
            Some(
                "{\"name\":\"a.txt\",\"label\":\"Important\",\"tags\":[\"x\"],\"comment\":\"c\",\"at\":1795436917,\"color\":\"#ff8800\",\"rating\":4}"
            )
        );
    }

    #[test]
    fn names_that_leave_the_folder_are_refused() {
        let b = read_beside(&fixture("leaves-folder.glint-marks"));
        assert_eq!((names(&b.lines), b.refused), (vec!["ok.txt"], 6));
    }

    /// A line Glint can't read is kept as it is, ahead of the lines it writes, so a later Glint that reads it loses
    /// nothing and still sees this one's line for the same item last.
    #[test]
    fn a_line_it_cannot_read_is_written_back_as_it_was() {
        let text = "{\"glint-marks\":1}\n{\"name\":\"a.txt\",\"label\":\"Red\"}\n{\"name\":\"b.txt\",\"label\":\n{\"name\":\"../up.txt\"}\n";
        let mut b = read_beside(text);
        assert_eq!(b.unread, ["{\"name\":\"b.txt\",\"label\":", "{\"name\":\"../up.txt\"}"]);
        assert_eq!(b.refused, 2);
        b.lines[0].marks.label = Some("Blue".into());
        let again = write_beside(&b);
        assert_eq!(
            again,
            "{\"glint-marks\":1}\n{\"name\":\"b.txt\",\"label\":\n{\"name\":\"../up.txt\"}\n{\"name\":\"a.txt\",\"label\":\"Blue\"}\n"
        );
        assert_eq!(
            read_beside(&again).unread,
            b.unread,
            "and they stay through the next write"
        );
        // With no item left, the lines it can't read still keep the file.
        b.lines.clear();
        assert_eq!(
            write_beside(&b),
            "{\"glint-marks\":1}\n{\"name\":\"b.txt\",\"label\":\n{\"name\":\"../up.txt\"}\n"
        );
    }

    #[test]
    fn a_file_cut_off_keeps_what_was_whole() {
        let b = read_beside(&fixture("cut.glint-marks"));
        assert_eq!((names(&b.lines), b.refused), (vec!["whole.txt"], 1));
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        let mut l1 = line("تقرير.pdf", "Red");
        l1.marks.comment = Some("one\ntwo\r\nthree".into());
        l1.marks.tags = vec!["a \"q\"".into(), "back\\slash".into()];
        l1.at = 5;
        let b = Beside {
            version: 1,
            lines: vec![line("a.txt", "Blue"), l1],
            ..Beside::default()
        };
        assert_eq!(read_beside(&write_beside(&b)), b);
    }

    #[test]
    fn lines_are_written_sorted_without_regard_to_case() {
        let b = Beside {
            version: 0,
            lines: vec![line("b.txt", "x"), line("C.txt", "x"), line("a.txt", "x")],
            ..Beside::default()
        };
        assert_eq!(
            names(&read_beside(&write_beside(&b)).lines),
            ["a.txt", "b.txt", "C.txt"]
        );
        assert_eq!(write_beside(&Beside::default()), "");
        let empty = Beside {
            version: 1,
            lines: vec![line("e.txt", "x")],
            ..Beside::default()
        };
        let mut empty = empty;
        empty.lines[0].marks = Marks::default();
        assert_eq!(write_beside(&empty), "");
    }

    #[test]
    fn bad_names_are_refused_and_the_later_of_two_stands() {
        let one = |n: &str| read_beside(&format!("{{\"name\":{},\"label\":\"x\"}}", Value::from(n)));
        for n in ["a:b", "a*b", "a\tb", &"x".repeat(256)] {
            assert_eq!(one(n).refused, 1, "{n:?}");
        }
        assert_eq!(one(&"x".repeat(255)).lines.len(), 1);
        let b = read_beside("{\"name\":\"A.txt\",\"label\":\"one\"}\n{\"name\":\"a.TXT\",\"label\":\"two\"}\n");
        assert_eq!((b.lines.len(), b.lines[0].marks.label.as_deref()), (1, Some("two")));
    }

    #[test]
    fn a_file_with_no_first_line_of_its_own_is_version_zero() {
        let b = read_beside("{\"name\":\"a.txt\",\"label\":\"x\"}\r\n\r\n{\"name\":\"b.txt\",\"label\":\"y\"}");
        assert_eq!((b.version, b.lines.len(), b.refused), (0, 2, 0));
    }

    #[test]
    fn nothing_that_is_not_a_line_panics() {
        let braces = "{".repeat(1000);
        for t in ["", "null", "42", "\"x\"", "[]", "{", braces.as_str(), "{\"name\":7}"] {
            let b = read_beside(t);
            assert!(b.lines.is_empty(), "{t:?}");
            assert_eq!(b.refused, usize::from(!t.is_empty()), "{t:?}");
            assert_eq!(whole(t), []);
        }
    }

    #[test]
    fn the_caps_hold_and_say_so() {
        let text = (0..100_001).fold(String::new(), |mut text, i| {
            let _ = writeln!(text, "{{\"name\":\"{i}\",\"label\":\"x\"}}");
            text
        });
        assert!(text.len() < BESIDE_MAX_BYTES);
        let b = read_beside(&text);
        assert_eq!((b.lines.len(), b.refused, b.past_caps), (100_000, 1, true));
        let with_version = format!("{{\"glint-marks\":1}}\n{text}");
        let b = read_beside(&with_version);
        assert_eq!((b.lines.len(), b.refused, b.past_caps), (100_000, 1, true));
        let at_the_cap = text.split_inclusive('\n').skip(1).collect::<String>();
        let b = read_beside(&at_the_cap);
        assert_eq!((b.lines.len(), b.refused, b.past_caps), (100_000, 0, false));
        let big = format!("{{\"name\":\"{}\"}}", "x".repeat(5 << 20));
        let b = read_beside(&big);
        assert_eq!((b.lines.len(), b.refused, b.past_caps), (0, 1, true));
        let damaged = read_beside("{\"name\":\"a.txt\",\"label\":\"x\"}\n{\"name\":");
        assert_eq!((damaged.lines.len(), damaged.refused, damaged.past_caps), (1, 1, false));
    }

    /// A line's tags are capped: beside the files a line over it is refused whole and kept as it was,
    /// a ledger's keeps the tags that fit, and a line at the cap reads all of them.
    #[test]
    fn a_lines_tags_are_capped() {
        let tags = |n: usize| -> String {
            (0..n)
                .map(|i| format!("\"{}\"", char::from(b'a' + u8::try_from(i % 26).unwrap_or(0))))
                .collect::<Vec<_>>()
                .join(",")
        };
        let item_line = |n: usize| format!("{{\"name\":\"a.txt\",\"tags\":[{}]}}", tags(n));
        let at_cap = read_beside(&item_line(TAGS_CAP));
        assert_eq!((at_cap.lines.len(), at_cap.refused), (1, 0));
        assert_eq!(at_cap.lines[0].marks.tags.len(), TAGS_CAP);
        let over = item_line(TAGS_CAP + 1);
        let b = read_beside(&over);
        assert_eq!((b.lines.len(), b.refused), (0, 1));
        assert_eq!(b.unread, std::slice::from_ref(&over), "kept as it was");
        assert_eq!(write_beside(&b), format!("{{\"glint-marks\":1}}\n{over}\n"));
        // The ledger keeps its line, with the tags that fit: a cut is better than a lost line.
        let ledger = format!(
            "{{\"path\":\"C:\\\\a.txt\",\"label\":\"Red\",\"tags\":[{}]}}",
            tags(TAGS_CAP + 1)
        );
        let lines = whole(&ledger);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].marks.tags.len(), TAGS_CAP);
        assert_eq!(lines[0].marks.label.as_deref(), Some("Red"));
        let export = format!(
            "{{\"glint-export\":1}}\n{{\"path\":\"a.txt\",\"tags\":[{}]}}",
            tags(TAGS_CAP + 1)
        );
        assert_eq!(read_export(&export).map(|e| e.lines[0].marks.tags.len()), Ok(TAGS_CAP));
    }

    #[test]
    fn the_ledger_keeps_why_and_its_own_key() {
        let text = "{\"glint-ledger\":1}\n{\"path\":\"C:\\\\a\",\"label\":\"x\",\"why\":\"away\"}\n{\"path\":\"C:\\\\b\",\"label\":\"x\",\"why\":\"shut\"}\n{\"path\":\"C:\\\\c\",\"label\":\"x\",\"why\":\"other\"}\n{\"name\":\"d\",\"label\":\"x\"}\n{\"path\":\"C:\\\\E\",\"label\":\"old\"}\n{\"path\":\"c:\\\\e\",\"label\":\"new\"}\n";
        let ls = whole(text);
        assert_eq!(names(&ls), ["C:\\a", "C:\\b", "C:\\c", "c:\\e"]);
        assert_eq!(
            (ls[0].why, ls[1].why, ls[2].why),
            (Some(Why::Away), Some(Why::Shut), None)
        );
        assert_eq!(ls[3].marks.label.as_deref(), Some("new"));
        let out = write_ledger(&ls);
        assert!(out.starts_with("{\"glint-ledger\":1}\n"));
        assert_eq!(whole(&out), ls);
        assert_eq!(write_ledger(&[]), "");
    }

    /// A ledger's text past the cap says so, with the lines that end within the cap and how many bytes they take. The
    /// cut was dropped, so a caller couldn't tell a part of the text from the whole of it.
    #[test]
    fn a_ledger_past_the_cap_says_how_much_of_it_was_read() {
        let lines = [line("C:\\a", "x"), line("C:\\b", "y"), line("C:\\c", "z")];
        let text = write_ledger(&lines);
        let bytes = text.as_bytes();
        // Where each line ends, the header's first.
        let ends: Vec<usize> = text.match_indices('\n').map(|(at, _)| at + 1).collect();
        let cut = |n: usize, read: usize| LedgerRead::Cut {
            lines: lines[..n].to_vec(),
            read,
        };
        // The cap ends in the middle of the third item's line.
        assert_eq!(read_ledger(bytes, ends[3] - 2), cut(2, ends[2]));
        // The second item's line end is the last byte within the cap, and one byte less leaves the line out.
        assert_eq!(read_ledger(bytes, ends[2]), cut(2, ends[2]));
        assert_eq!(read_ledger(bytes, ends[2] - 1), cut(1, ends[1]));
        assert_eq!(read_ledger(bytes, text.len() - 1), cut(2, ends[2]));
        assert_eq!(read_ledger(bytes, text.len()), LedgerRead::Whole(lines.to_vec()));
        assert_eq!(read_ledger(bytes, usize::MAX), LedgerRead::Whole(lines.to_vec()));
        // No line ends within the cap, so nothing is read.
        assert_eq!(read_ledger(bytes, 5), cut(0, 0));
        // What was read is counted in the text's bytes, which a byte that isn't UTF-8 doesn't change.
        let first = b"{\"path\":\"C:\\\\a\",\"label\":\"\xFF\"}\n";
        let damaged = [first.as_slice(), b"{\"path\":\"C:\\\\b\",\"label\":\"y\"}\n"].concat();
        assert_eq!(
            read_ledger(&damaged, damaged.len() - 1),
            LedgerRead::Cut {
                lines: vec![line("C:\\a", "\u{FFFD}")],
                read: first.len(),
            }
        );
    }

    #[test]
    fn a_ledger_lines_key_is_its_items_whether_or_not_it_holds_marks() {
        assert_eq!(
            ledger_key("{\"path\":\"C:\\\\Docs\\\\A.txt\",\"label\":\"x\"}").as_deref(),
            Some("c:\\docs\\a.txt")
        );
        assert_eq!(
            ledger_key("{\"path\":\"C:\\\\Docs\\\\A.txt\"}"),
            Some(line("c:\\DOCS\\a.TXT", "x").key())
        );
        for not_an_item in [
            "",
            "{\"glint-import\":1}",
            "{\"name\":\"a.txt\"}",
            "{\"path\":\"\"}",
            "{\"path\":",
        ] {
            assert_eq!(ledger_key(not_an_item), None, "{not_an_item:?}");
        }
    }

    #[test]
    fn an_export_reads_back_as_written_and_leaves_out_paths_that_escape() {
        let e = Export {
            labels: vec![Label {
                name: "Red".into(),
                color: 0x00ff_0000,
                was: vec!["Rot".into()],
            }],
            lines: vec![line("a\\b.txt", "Red"), line("c.txt", "Red")],
        };
        let out = write_export(&e);
        assert_eq!(read_export(&out), Ok(e));
        assert_eq!(read_export(&fixture("later-version.glint-marks")), Err(NotAnExport));
        assert_eq!(read_export(""), Err(NotAnExport));
        assert_eq!(NotAnExport.to_string(), "Not a Glint export");
        let none = write_export(&Export::default());
        assert_eq!(none, "{\"glint-export\":1,\"labels\":[]}\n");
        let mut text = none;
        for p in [
            "C:\\\\x",
            "\\\\\\\\server\\\\share\\\\x",
            "..\\\\x",
            "a\\\\..\\\\b",
            "\\\\abs",
            "a:b",
            "sub/notes.md",
        ] {
            let _ = writeln!(text, "{{\"path\":\"{p}\",\"label\":\"x\"}}");
        }
        let x = read_export(&text).unwrap_or_default();
        assert_eq!(names(&x.lines), ["sub\\notes.md"]);
    }

    #[test]
    fn marks_copied_as_a_line_paste_back_the_same() {
        let marks = Marks {
            label: Some("Important".into()),
            tags: vec!["bond".into(), "تقرير".into()],
            comment: Some("mode 4\nLACP \"fast\"".into()),
        };
        let text = clip_text("bond0.conf", &marks);
        assert!(
            text.starts_with(r#"{"name":"bond0.conf","label":"Important""#),
            "{text}"
        );
        assert_eq!(clip_marks(&text), Some(marks));
        assert_eq!(clip_text("a.txt", &Marks::default()), "");
        for odd in ["", "hello", "{}", "42", r#"{"name":"a.txt"}"#, "\u{0}"] {
            assert_eq!(clip_marks(odd), None, "{odd:?}");
        }
    }
}
