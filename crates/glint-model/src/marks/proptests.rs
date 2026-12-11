//! Property tests over the readers of what comes from outside: a folder's `.glint-marks`, the ledger, an export,
//! XYplorer's `tag.dat` and a line pasted as marks. No text or bytes make one panic, each keeps to what it promises,
//! and what one reads its writer writes back the same.

use super::lines::{
    BESIDE_MAX_BYTES, Beside, LedgerRead, Line, clip_marks, read_beside, read_export, read_ledger, write_beside,
    write_export, write_ledger,
};
use super::{MAX_LABELS, xyplorer};
use proptest::prelude::*;
use proptest::sample::Index;
use serde_json::Value;
use std::collections::HashSet;
use std::fmt::Write as _;

/// Pieces of the lines a reader is given: the files' first lines and keys, JSON's signs, escapes and values of each
/// kind, separators and names that leave a folder, line ends, and letters of one to four bytes, among them some whose
/// lower case has another length.
const PIECES: &[&str] = &[
    "{",
    "}",
    "[",
    "]",
    ",",
    ":",
    "\"",
    " ",
    "\t",
    "\n",
    "\r\n",
    "\r",
    r"\",
    "/",
    "..",
    ".",
    r#"{"glint-marks":1}"#,
    r#"{"glint-ledger":1}"#,
    r#"{"glint-export":1,"labels":["#,
    r#"{"glint-marks":0}"#,
    r#"{"glint-marks":99999999999}"#,
    r#"{"name":""#,
    r#"{"path":""#,
    r#""label":"Red""#,
    r#""label":"#,
    r#""tags":["a","A",""]"#,
    r#""tags":"#,
    r#""comment":""#,
    r#""at":"#,
    r#""why":"away""#,
    r#""why":"shut""#,
    r#""why":"#,
    r#""later":{"n":3}"#,
    r#"{"name":"Red","color":15680580}"#,
    "null",
    "true",
    "0",
    "-1",
    "1e400",
    "-0",
    "18446744073709551616",
    "1.5",
    r"\n",
    r#"\""#,
    r"\\",
    r"\u0000",
    r"\ud800",
    r"\ud83d\ude00",
    r"\u00e9",
    r"C:\\",
    r"\\\\nas\\",
    "a.txt",
    "公司",
    "ملف",
    "é",
    "İ",
    "ẞ",
    "\u{212A}",
    "😀",
    "e\u{301}",
    "\u{0}",
    "\u{FEFF}",
];

/// Text of [`PIECES`] and short runs of letters and digits.
fn any_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        1 => "[a-zA-Z0-9]{1,3}",
        3 => prop::sample::select(PIECES).prop_map(str::to_string),
    ];
    prop::collection::vec(piece, 0..12).prop_map(|pieces| pieces.concat())
}

/// A JSON string that holds any text.
fn json_string() -> impl Strategy<Value = String> {
    any_text().prop_map(|text| Value::String(text).to_string())
}

/// A name, or a path of names between `\` or `/`, each plain or any text.
fn any_path() -> impl Strategy<Value = String> {
    let part = prop_oneof![3 => "[a-zA-Z0-9 ._-]{1,8}", 1 => any_text()];
    (prop::collection::vec(part, 1..4), prop::sample::select(vec![r"\", "/"]))
        .prop_map(|(parts, between)| parts.join(between))
}

/// A line as Glint writes one under `key`, with any of its fields, each holding any text, and a key a later version
/// adds.
fn item_line(key: &'static str) -> impl Strategy<Value = String> {
    (
        any_path(),
        prop::option::of(json_string()),
        prop::option::of(prop::collection::vec(json_string(), 0..3)),
        prop::option::of(json_string()),
        prop::option::of(any::<i64>()),
        prop::option::of(prop::sample::select(vec![r#""away""#, r#""shut""#, r#""gone""#, "7"])),
        any::<bool>(),
    )
        .prop_map(move |(name, label, tags, comment, at, why, later)| {
            let mut line = format!(r#"{{"{key}":{}"#, Value::String(name));
            if let Some(label) = label {
                let _ = write!(line, r#","label":{label}"#);
            }
            if let Some(tags) = tags {
                let _ = write!(line, r#","tags":[{}]"#, tags.join(","));
            }
            if let Some(comment) = comment {
                let _ = write!(line, r#","comment":{comment}"#);
            }
            if let Some(at) = at {
                let _ = write!(line, r#","at":{at}"#);
            }
            if let Some(why) = why {
                let _ = write!(line, r#","why":{why}"#);
            }
            if later {
                line.push_str(r#","later":{"n":[1,2.5,null]}"#);
            }
            line.push('}');
            line
        })
}

/// A line a reader may be given: one Glint wrote under `key`, the same cut short, or pieces put together.
fn any_line(key: &'static str) -> impl Strategy<Value = String> {
    prop_oneof![
        3 => item_line(key),
        1 => (item_line(key), any::<Index>()).prop_map(|(line, at)| {
            let keep = at.index(line.chars().count() + 1);
            line.chars().take(keep).collect()
        }),
        2 => any_text(),
    ]
}

/// Lines under `key`, each ended by `\n`, `\r\n`, a blank line or nothing.
fn any_lines(key: &'static str) -> impl Strategy<Value = String> {
    let ended = (any_line(key), prop::sample::select(vec!["\n", "\r\n", "\n\n", ""]));
    prop::collection::vec(ended, 0..8).prop_map(|lines| {
        lines.into_iter().fold(String::new(), |mut text, (line, end)| {
            text.push_str(&line);
            text.push_str(end);
            text
        })
    })
}

/// A file of lines under `key`, after the first line `first` or not.
fn any_file(first: &'static str, key: &'static str) -> impl Strategy<Value = String> {
    (any::<bool>(), any_lines(key))
        .prop_map(move |(head, lines)| if head { format!("{first}\n{lines}") } else { lines })
}

/// The bytes of a text with a few bytes put in anywhere, so they needn't be UTF-8.
fn with_any_bytes(text: impl Strategy<Value = String>) -> impl Strategy<Value = Vec<u8>> {
    (text, prop::collection::vec((any::<Index>(), any::<u8>()), 0..4)).prop_map(|(text, put)| {
        let mut bytes = text.into_bytes();
        for (at, byte) in put {
            bytes.insert(at.index(bytes.len() + 1), byte);
        }
        bytes
    })
}

/// An export's text: a first line as Glint writes one, with any version and more labels than are read, some of them
/// no label at all, or any line, then lines by path.
fn any_export() -> impl Strategy<Value = String> {
    let label = prop_oneof![
        6 => (json_string(), any::<u32>(), prop::collection::vec(json_string(), 0..2)).prop_map(
            |(name, color, was)| format!(r#"{{"name":{name},"color":{color},"was":[{}]}}"#, was.join(","))
        ),
        1 => json_string(),
        1 => prop::sample::select(vec!["null", "-1", "{}", r#"{"name":"Red"}"#, r#"{"name":"Red","color":-1}"#])
            .prop_map(str::to_string),
    ];
    let head = (
        prop::sample::select(vec!["1", "2", "0", r#""1""#]),
        prop::collection::vec(label, 0..48),
    )
        .prop_map(|(version, labels)| format!(r#"{{"glint-export":{version},"labels":[{}]}}"#, labels.join(",")));
    (prop_oneof![3 => head, 1 => any_line("path")], any_lines("path"))
        .prop_map(|(head, lines)| format!("{head}\n{lines}"))
}

/// Pieces of XYplorer's tag lists: the first line, the sections' names, the fields' separators, colors, numbers,
/// paths, the comment's line break, line ends, and letters of one to four bytes.
const XY_PIECES: &[&str] = &[
    "XYplorer File Tags v5",
    "XYplorer File Tags v",
    "XYplorer File Tags v99999999999",
    "Labels:",
    "Extra Tags:",
    "Storage:",
    "Data:",
    "|",
    ";",
    ",",
    "¶",
    "FC7268",
    "fc7268",
    "zzzzzz",
    "0",
    "1",
    "3",
    "9",
    "10",
    "4294967296",
    "-1",
    " ",
    "\r\n",
    "\n",
    "\r",
    r"?:\",
    r"C:\a.txt",
    r"\\nas\share\",
    r"..\",
    "公司",
    "ملف",
    "é",
    "😀",
    "\u{0}",
    "\u{FEFF}",
];

/// The text of a tag list: its first line, then each section or not, with fields of [`XY_PIECES`] and short runs of
/// letters and digits, and any line ends.
fn any_tag_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        1 => "[a-zA-Z0-9]{1,3}",
        3 => prop::sample::select(XY_PIECES).prop_map(str::to_string),
    ];
    let field = prop::collection::vec(piece, 0..6).prop_map(|pieces| pieces.concat());
    let fields = |most: usize| prop::collection::vec(field.clone(), 0..most);
    let labels = prop::collection::vec(fields(4).prop_map(|f| f.join("|")), 0..9).prop_map(|l| l.join(";"));
    (
        prop::sample::select(vec![
            "XYplorer File Tags v5",
            "XYplorer File Tags v3",
            "XYplorer File Tags v",
            "",
        ]),
        prop::option::of(labels),
        prop::option::of(prop::collection::vec(fields(4).prop_map(|f| f.join("|")), 0..18)),
        prop::option::of(field.clone()),
        prop::collection::vec(fields(22).prop_map(|f| f.join("|")), 0..6),
        prop::sample::select(vec!["\r\n", "\n"]),
    )
        .prop_map(|(first, labels, extras, storage, data, end)| {
            let mut lines = vec![first.to_string(), String::new()];
            if let Some(labels) = labels {
                lines.extend(["Labels:".to_string(), labels, String::new()]);
            }
            if let Some(extras) = extras {
                lines.push("Extra Tags:".to_string());
                lines.extend(extras);
                lines.push(String::new());
            }
            if let Some(storage) = storage {
                lines.extend([format!("Storage: {storage}"), String::new()]);
            }
            lines.push("Data:".to_string());
            lines.extend(data);
            lines.join(end)
        })
}

/// A tag list as XYplorer may have saved it (UTF-16 either way round with its mark, UTF-16LE without one, or UTF-8
/// with or without one), perhaps with a byte more, or any bytes at all.
fn any_tag_dat() -> impl Strategy<Value = Vec<u8>> {
    let saved = (any_tag_text(), 0..5u8, prop::option::of(any::<u8>())).prop_map(|(text, how, more)| {
        let mut bytes: Vec<u8> = match how {
            0 => [0xFF, 0xFE]
                .into_iter()
                .chain(text.encode_utf16().flat_map(u16::to_le_bytes))
                .collect(),
            1 => [0xFE, 0xFF]
                .into_iter()
                .chain(text.encode_utf16().flat_map(u16::to_be_bytes))
                .collect(),
            2 => text.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            3 => [0xEF, 0xBB, 0xBF].into_iter().chain(text.bytes()).collect(),
            _ => text.into_bytes(),
        };
        bytes.extend(more);
        bytes
    });
    prop_oneof![4 => saved, 1 => prop::collection::vec(any::<u8>(), 0..256)]
}

/// Whether each line names an item no other line names, and holds marks or a key a later version wrote.
///
/// # Errors
///
/// The first line that doesn't.
fn each_item_once(lines: &[Line]) -> Result<(), TestCaseError> {
    let keys: HashSet<String> = lines.iter().map(Line::key).collect();
    prop_assert_eq!(keys.len(), lines.len());
    for line in lines {
        prop_assert!(!line.marks.is_empty() || !line.rest.is_empty(), "{:?}", line);
    }
    Ok(())
}

/// The lines in the order of their items' keys.
fn by_key(mut lines: Vec<Line>) -> Vec<Line> {
    lines.sort_by_cached_key(Line::key);
    lines
}

/// The lines a sidecar couldn't read, without the carriage returns at their ends. Each time such a line is written back
/// and read again, its last carriage return is taken for part of a `\r\n`.
fn unread(side: &Beside) -> Vec<&str> {
    side.unread.iter().map(|line| line.trim_end_matches('\r')).collect()
}

proptest! {
    #[test]
    fn a_sidecar_of_any_text_is_read_and_writes_back_what_was_read(
        text in any_file(r#"{"glint-marks":1}"#, "name"),
    ) {
        let side = read_beside(&text);
        each_item_once(&side.lines)?;
        for line in &side.lines {
            prop_assert!(!line.name.contains(['\\', '/']) && line.name != "..", "{:?}", line.name);
        }
        prop_assert!(!side.past_caps);
        prop_assert_eq!(side.refused, side.unread.len());
        let again = read_beside(&write_beside(&side));
        prop_assert_eq!(unread(&again), unread(&side));
        prop_assert_eq!(by_key(again.lines), by_key(side.lines));
        if let Some(marks) = clip_marks(&text) {
            prop_assert!(!marks.is_empty());
        }
    }

    #[test]
    fn a_ledger_of_any_bytes_is_read_to_a_line_end_within_its_cap_and_writes_back_what_was_read(
        bytes in with_any_bytes(any_file(r#"{"glint-ledger":1}"#, "path")),
        at in prop::option::of(any::<Index>()),
    ) {
        let max = at.map_or(usize::MAX, |at| at.index(bytes.len() + 2));
        let lines = match read_ledger(&bytes, max) {
            LedgerRead::Whole(lines) => {
                prop_assert!(bytes.len() <= max);
                lines
            }
            LedgerRead::Cut { lines, read } => {
                prop_assert!(read <= max && max < bytes.len(), "{} read of {} under {}", read, bytes.len(), max);
                prop_assert!(read == 0 || bytes[read - 1] == b'\n');
                prop_assert_eq!(read_ledger(&bytes[..read], read), LedgerRead::Whole(lines.clone()));
                lines
            }
        };
        each_item_once(&lines)?;
        for line in &lines {
            prop_assert!(!line.name.is_empty() && !line.name.contains('\0'), "{:?}", line.name);
        }
        let again = read_ledger(write_ledger(&lines).as_bytes(), usize::MAX);
        prop_assert_eq!(again, LedgerRead::Whole(by_key(lines)));
    }

    #[test]
    fn an_export_of_any_text_is_read_within_its_caps_and_writes_back_what_was_read(text in any_export()) {
        if let Ok(export) = read_export(&text) {
            prop_assert!(export.labels.len() <= MAX_LABELS);
            each_item_once(&export.lines)?;
            for line in &export.lines {
                let inside = line.name.split('\\').all(|part| !part.is_empty() && part != "..");
                prop_assert!(!line.name.contains('/') && inside, "{:?}", line.name);
            }
            let again = read_export(&write_export(&export)).map(|again| (again.labels, by_key(again.lines)));
            prop_assert_eq!(again, Ok((export.labels, by_key(export.lines))));
        }
    }

    #[test]
    fn a_tag_list_of_any_bytes_is_read_or_refused(bytes in any_tag_dat()) {
        if let Ok(file) = xyplorer::read(&bytes) {
            prop_assert!(file.extras.len() <= xyplorer::XY_MAX_EXTRAS);
            for item in &file.items {
                prop_assert!(!item.path.is_empty());
                prop_assert!(item.extras.len() <= file.extras.len());
                for extras in [false, true] {
                    let marks = xyplorer::marks_of(&file, item, extras);
                    if let Some(label) = &marks.label {
                        prop_assert!(file.labels.iter().any(|l| &l.name == label), "{}", label);
                    }
                }
            }
        }
    }
}

proptest! {
    // Each case is a text of 4 MiB.
    #![proptest_config(ProptestConfig::with_cases(16))]

    #[test]
    fn a_sidecar_past_its_cap_is_read_to_a_line_end_within_it(
        text in any_file(r#"{"glint-marks":1}"#, "name"),
        short in 0..64usize,
    ) {
        let mut big = "x".repeat(BESIDE_MAX_BYTES - short);
        big.push('\n');
        big.push_str(&text);
        let side = read_beside(&big);
        prop_assert_eq!(side.past_caps, big.len() > BESIDE_MAX_BYTES);
        prop_assert_eq!(side.refused, usize::from(side.past_caps) + side.unread.len());
        each_item_once(&side.lines)?;
    }
}

#[test]
fn a_line_nested_deeper_than_is_read_is_refused_without_running_out_of_stack() {
    let deep = "[".repeat(100_000);
    let line = |key: &str, later: &str| format!(r#"{{"{key}":"a.txt","label":"Red","later":{later}}}"#);
    let counts = |key: &str, later: &str| {
        let ledger = match read_ledger(line("path", later).as_bytes(), usize::MAX) {
            LedgerRead::Whole(lines) | LedgerRead::Cut { lines, .. } => lines.len(),
        };
        let export = read_export(&format!("{{\"glint-export\":1}}\n{deep}\n{}", line("path", later)));
        (
            read_beside(&line(key, later)).lines.len(),
            ledger,
            export.map(|e| e.lines.len()),
        )
    };
    assert_eq!(counts("name", "[[]]"), (1, 1, Ok(1)));
    assert_eq!(counts("name", &deep), (0, 0, Ok(0)));
}
