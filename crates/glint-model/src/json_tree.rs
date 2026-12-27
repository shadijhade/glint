//! JSON, and YAML and TOML once converted to the same values, as a tree for the preview. Provides the values,
//! their rows a page at a time, jq paths and one-line previews.
//!
//! The module has its own parser so numbers stay as written (`123456789012345678901234567890`, `1.50`,
//! `1e400`), which `serde_json` without `arbitrary_precision` would round. It never panics and rejects nesting
//! deeper than [`MAX_DEPTH`].

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::hash::BuildHasher;
use std::iter;
use std::sync::Arc;

use crate::format::number_text;
use crate::text::utf16_len;

/// How deep the parser follows arrays and objects before it fails with an error instead of crashing.
pub const MAX_DEPTH: usize = 512;
/// How many different keys of a document are shared among its objects ([`Parser::shared`]).
const MOST_KEYS: usize = 4096;

/// A number as written, where a JavaScript number would change it: a big integer, 1.50, 1e400.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JsonNumber {
    /// The number's text exactly as it was in the document.
    pub text: String,
}

impl JsonNumber {
    /// Keeps `text` as the number's value.
    pub fn new(text: impl Into<String>) -> Self {
        JsonNumber { text: text.into() }
    }
}

/// Any JSON value. Objects keep their keys in the order JavaScript's `Object.keys` gives: whole-number
/// keys first, ascending, then the others as they were written.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A number JavaScript shows unchanged.
    Number(f64),
    /// A string, with its escapes already decoded.
    String(String),
    /// A number kept as written because a JavaScript number would differ.
    Big(JsonNumber),
    /// An array's items, in order.
    Array(Vec<JsonValue>),
    /// Key and value pairs, already in `Object.keys` order, each key once.
    Object(Pairs),
}

/// An object's pairs. The objects of a document that was read share the text of a key they have in common: a file of
/// a million records has each key's text once, not a million times.
pub type Pairs = Vec<(Arc<str>, JsonValue)>;

/// Why a document did not parse, and the byte offset where it failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message} at byte {offset}")]
pub struct ParseError {
    /// What was wrong, as a message for the user.
    pub message: String,
    /// Byte offset into the text where it went wrong.
    pub offset: usize,
}

/// The array index a key stands for in JavaScript (canonical whole number below 2^32 - 1), if it does.
fn array_index(key: &str) -> Option<u32> {
    let bytes = key.as_bytes();
    if bytes.is_empty() || bytes.len() > 10 || !bytes.iter().all(u8::is_ascii_digit) {
        return None;
    }
    if bytes.len() > 1 && bytes[0] == b'0' {
        return None;
    }
    let n: u64 = key.parse().ok()?;
    u32::try_from(n).ok().filter(|&n| n != u32::MAX)
}

/// Whether two of `pairs` have the same key. A few pairs are compared with each other, which is what nearly every
/// object is; more are looked up in a set of their keys.
fn repeats_a_key(pairs: &[(Arc<str>, JsonValue)]) -> bool {
    const FEW: usize = 16;
    if pairs.len() <= FEW {
        let met_before =
            |(at, (key, _)): (usize, &(Arc<str>, JsonValue))| pairs.iter().take(at).any(|(earlier, _)| earlier == key);
        return pairs.iter().enumerate().any(met_before);
    }
    let mut met: HashSet<&str> = HashSet::with_capacity(pairs.len());
    pairs.iter().any(|(key, _)| !met.insert(&**key))
}

/// `pairs` with each key once: a repeated key keeps its first place and its last value.
fn without_repeats(pairs: Pairs) -> Pairs {
    let mut places: HashMap<Arc<str>, usize> = HashMap::with_capacity(pairs.len());
    let mut unique: Pairs = Vec::with_capacity(pairs.len());
    for (key, value) in pairs {
        if let Some(&at) = places.get(&key) {
            if let Some(slot) = unique.get_mut(at) {
                slot.1 = value;
            }
        } else {
            places.insert(Arc::clone(&key), unique.len());
            unique.push((key, value));
        }
    }
    unique
}

/// Puts an object's pairs in `Object.keys` order: a repeated key keeps its first place and its last value. An object
/// that repeats no key and has no whole-number key is as it was written, which a big file has a million times.
fn finish_object(pairs: Pairs) -> Pairs {
    let unique = if repeats_a_key(&pairs) {
        without_repeats(pairs)
    } else {
        pairs
    };
    if unique.iter().any(|(k, _)| array_index(k).is_some()) {
        // Stable: whole-number keys ascending first, the rest keep their written order.
        let (mut indexed, rest): (Vec<_>, Vec<_>) = unique.into_iter().partition(|(k, _)| array_index(k).is_some());
        indexed.sort_by_key(|(k, _)| array_index(k));
        indexed.extend(rest);
        return indexed;
    }
    unique
}

struct Parser<'a> {
    text: &'a str,
    bytes: &'a [u8],
    pos: usize,
    /// The items of the arrays being read, the innermost array's last. An array takes its own off when it ends, into
    /// one block of just their size: it isn't grown item by item, and keeps no room it doesn't fill.
    items: Vec<JsonValue>,
    /// The pairs of the objects being read, as `items` has the arrays' items.
    pairs: Pairs,
    /// The keys met so far, [`MOST_KEYS`] of them at most ([`Parser::shared`]).
    keys: HashSet<Arc<str>>,
}

impl Parser<'_> {
    /// An error at the current position, with `message`.
    ///
    /// # Errors
    ///
    /// Always, with `message` and the current offset.
    fn fail<T>(&self, message: &str) -> Result<T, ParseError> {
        Err(ParseError {
            message: message.to_string(),
            offset: self.pos,
        })
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    /// Takes `word` at the current position and gives `value`.
    ///
    /// # Errors
    ///
    /// When the text at the current position isn't `word`.
    fn expect_word(&mut self, word: &str, value: JsonValue) -> Result<JsonValue, ParseError> {
        match self.bytes.get(self.pos..self.pos + word.len()) {
            Some(found) if found == word.as_bytes() => {
                self.pos += word.len();
                Ok(value)
            }
            _ => self.fail("unexpected token"),
        }
    }

    /// The value at the current position, after any white space.
    ///
    /// # Errors
    ///
    /// When the data ends, a value is malformed, or it nests deeper than [`MAX_DEPTH`].
    fn value(&mut self, depth: usize) -> Result<JsonValue, ParseError> {
        self.skip_space();
        match self.peek() {
            None => self.fail("unexpected end of data"),
            Some(b'n') => self.expect_word("null", JsonValue::Null),
            Some(b't') => self.expect_word("true", JsonValue::Bool(true)),
            Some(b'f') => self.expect_word("false", JsonValue::Bool(false)),
            Some(b'"') => Ok(JsonValue::String(self.string()?)),
            Some(b'[') => self.array(depth),
            Some(b'{') => self.object(depth),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(_) => self.fail("unexpected token"),
        }
    }

    /// The array at the current position, from its `[`.
    ///
    /// # Errors
    ///
    /// When `depth` is [`MAX_DEPTH`] or more, an item is malformed, or an item isn't followed by `,` or `]`.
    fn array(&mut self, depth: usize) -> Result<JsonValue, ParseError> {
        if depth >= MAX_DEPTH {
            return self.fail("nested too deeply");
        }
        self.pos += 1; // [
        self.skip_space();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Array(Vec::new()));
        }
        let from = self.items.len();
        loop {
            let item = self.value(depth + 1)?;
            self.items.push(item);
            self.skip_space();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonValue::Array(self.items.drain(from..).collect()));
                }
                _ => return self.fail("expected ',' or ']'"),
            }
        }
    }

    /// The object at the current position, from its `{`.
    ///
    /// # Errors
    ///
    /// When `depth` is [`MAX_DEPTH`] or more, a key isn't a string, a key isn't followed by `:`, a value is
    /// malformed, or a pair isn't followed by `,` or `}`.
    fn object(&mut self, depth: usize) -> Result<JsonValue, ParseError> {
        if depth >= MAX_DEPTH {
            return self.fail("nested too deeply");
        }
        self.pos += 1; // {
        self.skip_space();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Object(Vec::new()));
        }
        let from = self.pairs.len();
        loop {
            self.skip_space();
            if self.peek() != Some(b'"') {
                return self.fail("expected a string key");
            }
            let key = self.key()?;
            self.skip_space();
            if self.peek() != Some(b':') {
                return self.fail("expected ':'");
            }
            self.pos += 1;
            let value = self.value(depth + 1)?;
            self.pairs.push((key, value));
            self.skip_space();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    let pairs = self.pairs.drain(from..).collect();
                    return Ok(JsonValue::Object(finish_object(pairs)));
                }
                _ => return self.fail("expected ',' or '}'"),
            }
        }
    }

    /// An object's key, from its opening quote. One written without an escape, as nearly all are, is looked up as it
    /// stands in the text, so a key met before costs no memory of its own.
    ///
    /// # Errors
    ///
    /// As [`Parser::string`].
    fn key(&mut self) -> Result<Arc<str>, ParseError> {
        let (whole, start) = (self.text, self.pos + 1);
        let ends = |b: &u8| *b == b'"' || *b == b'\\' || *b < 0x20;
        let plain = self.bytes.get(start..).and_then(|rest| {
            let len = rest.iter().position(ends)?;
            (rest.get(len) == Some(&b'"')).then_some(len)
        });
        // The run ends at the closing quote, an ASCII byte, so it is on char boundaries.
        if let Some((len, plain)) = plain.and_then(|len| Some((len, whole.get(start..start + len)?))) {
            self.pos = start + len + 1;
            return Ok(self.shared(plain));
        }
        let escaped = self.string()?;
        Ok(self.shared(&escaped))
    }

    /// `key` as the text every object with that key shares. Past [`MOST_KEYS`] different keys a new one is its
    /// object's own, as each was before: a document that is one big map of names is not looked up key by key in a
    /// set that grows as long as it is read.
    fn shared(&mut self, key: &str) -> Arc<str> {
        if let Some(known) = self.keys.get(key) {
            return Arc::clone(known);
        }
        let key: Arc<str> = Arc::from(key);
        if self.keys.len() < MOST_KEYS {
            self.keys.insert(Arc::clone(&key));
        }
        key
    }

    /// Four hexadecimal digits at the current position, as a number.
    ///
    /// # Errors
    ///
    /// When the next four bytes aren't hexadecimal digits.
    fn hex4(&mut self) -> Result<u32, ParseError> {
        let Some(digits) = self.bytes.get(self.pos..self.pos + 4) else {
            return self.fail("bad unicode escape");
        };
        let mut n = 0u32;
        for &b in digits {
            let Some(d) = (b as char).to_digit(16) else {
                return self.fail("bad unicode escape");
            };
            n = n * 16 + d;
        }
        self.pos += 4;
        Ok(n)
    }

    /// A string starting at its opening quote. A lone surrogate escape becomes U+FFFD, since a Rust
    /// string can't hold one.
    ///
    /// # Errors
    ///
    /// When the string isn't closed, holds a control character or a bad escape, or has a bad `\u` escape.
    fn string(&mut self) -> Result<String, ParseError> {
        self.pos += 1; // opening quote
        let mut out = String::new();
        loop {
            let start = self.pos;
            while let Some(b) = self.peek() {
                if b == b'"' || b == b'\\' || b < 0x20 {
                    break;
                }
                self.pos += 1;
            }
            // The run ends at an ASCII byte or the end, so it is on char boundaries.
            if let Some(run) = self.text.get(start..self.pos) {
                out.push_str(run);
            }
            match self.peek() {
                None => return self.fail("unterminated string"),
                Some(b'"') => {
                    self.pos += 1;
                    return Ok(out);
                }
                Some(b'\\') => {
                    self.pos += 1;
                    let Some(esc) = self.peek() else {
                        return self.fail("unterminated string");
                    };
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let first = self.hex4()?;
                            if (0xD800..0xDC00).contains(&first) {
                                let pair = self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u");
                                let mut low = None;
                                if pair {
                                    let save = self.pos;
                                    self.pos += 2;
                                    match self.hex4() {
                                        Ok(l) if (0xDC00..0xE000).contains(&l) => low = Some(l),
                                        _ => self.pos = save,
                                    }
                                }
                                match low {
                                    Some(l) => {
                                        let code = 0x10000 + ((first - 0xD800) << 10) + (l - 0xDC00);
                                        out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                                    }
                                    None => out.push('\u{FFFD}'),
                                }
                            } else {
                                out.push(char::from_u32(first).unwrap_or('\u{FFFD}'));
                            }
                        }
                        _ => {
                            self.pos -= 1;
                            return self.fail("bad escape");
                        }
                    }
                }
                Some(_) => return self.fail("control character in string"),
            }
        }
    }

    fn digits(&mut self) -> bool {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        self.pos > start
    }

    /// The number at the current position: a plain one, or one kept as written.
    ///
    /// # Errors
    ///
    /// When the digits, fraction or exponent are malformed.
    fn number(&mut self) -> Result<JsonValue, ParseError> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek() {
            Some(b'0') => self.pos += 1,
            Some(b'1'..=b'9') => {
                self.digits();
            }
            _ => return self.fail("bad number"),
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            if !self.digits() {
                return self.fail("bad number");
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !self.digits() {
                return self.fail("bad number");
            }
        }
        let source = self.text.get(start..self.pos).unwrap_or("");
        let Ok(n) = source.parse::<f64>() else {
            return self.fail("bad number");
        };
        // A JavaScript number only stands in if printing it gives the source back.
        if number_text(n) == source {
            Ok(JsonValue::Number(n))
        } else {
            Ok(JsonValue::Big(JsonNumber::new(source)))
        }
    }
}

/// JSON text as values, its numbers kept as written where JavaScript's would differ.
///
/// # Errors
///
/// When `text` isn't valid JSON, has data after the value, or nests deeper than [`MAX_DEPTH`].
pub fn parse_json(text: &str) -> Result<JsonValue, ParseError> {
    let mut parser = Parser {
        text,
        bytes: text.as_bytes(),
        pos: 0,
        items: Vec::new(),
        pairs: Vec::new(),
        keys: HashSet::new(),
    };
    let value = parser.value(0)?;
    parser.skip_space();
    if parser.pos < parser.bytes.len() {
        return parser.fail("unexpected data after the value");
    }
    Ok(value)
}

/// True for objects and arrays (not for a [`JsonNumber`] or any plain value).
#[must_use]
pub fn is_container(value: &JsonValue) -> bool {
    matches!(value, JsonValue::Array(_) | JsonValue::Object(_))
}

/// How many children an array or object has; 0 for anything else.
#[must_use]
pub fn size_of(value: &JsonValue) -> usize {
    match value {
        JsonValue::Array(items) => items.len(),
        JsonValue::Object(pairs) => pairs.len(),
        _ => 0,
    }
}

/// A key or index: what a row is called within its parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKey<'a> {
    /// An object's key.
    Name(&'a str),
    /// An array's index.
    Index(usize),
}

/// True when `key` is a plain name jq can write after a dot: `[A-Za-z_][A-Za-z0-9_]*`.
fn is_plain_name(key: &str) -> bool {
    let mut chars = key.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// JavaScript's `JSON.stringify` of a string: quoted, with the escapes JSON requires.
fn json_quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// How JSON is laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// On one line, without blanks.
    OneLine,
    /// Each value on a line of its own, two spaces further in than what it is in.
    Indented,
}

impl Layout {
    /// Goes to a new line of a value that is `depth` levels in, where each has its own.
    fn new_line(self, out: &mut String, depth: usize) {
        if self == Layout::Indented {
            out.push('\n');
            out.extend(iter::repeat_n("  ", depth));
        }
    }

    /// Adds `value`, which is `depth` levels in, to `out`.
    fn write(self, out: &mut String, value: &JsonValue, depth: usize) {
        match value {
            JsonValue::Null => out.push_str("null"),
            JsonValue::Bool(true) => out.push_str("true"),
            JsonValue::Bool(false) => out.push_str("false"),
            JsonValue::Number(number) => out.push_str(&number_text(*number)),
            JsonValue::Big(number) => out.push_str(&number.text),
            JsonValue::String(text) => out.push_str(&json_quote(text)),
            JsonValue::Array(items) => {
                out.push('[');
                for (n, item) in items.iter().enumerate() {
                    if n > 0 {
                        out.push(',');
                    }
                    self.new_line(out, depth + 1);
                    self.write(out, item, depth + 1);
                }
                if !items.is_empty() {
                    self.new_line(out, depth);
                }
                out.push(']');
            }
            JsonValue::Object(pairs) => {
                out.push('{');
                for (n, (key, item)) in pairs.iter().enumerate() {
                    if n > 0 {
                        out.push(',');
                    }
                    self.new_line(out, depth + 1);
                    out.push_str(&json_quote(key));
                    out.push_str(if self == Layout::Indented { ": " } else { ":" });
                    self.write(out, item, depth + 1);
                }
                if !pairs.is_empty() {
                    self.new_line(out, depth);
                }
                out.push('}');
            }
        }
    }
}

/// `value` as JSON, its numbers as they were written.
#[must_use]
pub fn to_json(value: &JsonValue, layout: Layout) -> String {
    let mut out = String::new();
    layout.write(&mut out, value, 0);
    out
}

/// A step in a jq path: `.name`, `.["two words"]` or `[3]`.
#[must_use]
pub fn jq_step(key: RowKey<'_>) -> String {
    match key {
        RowKey::Index(i) => format!("[{i}]"),
        RowKey::Name(name) if is_plain_name(name) => format!(".{name}"),
        RowKey::Name(name) => format!(".[{}]", json_quote(name)),
    }
}

/// The jq path of `key` inside the value at `parent` (`.` is a document itself).
#[must_use]
pub fn jq_path(parent: &str, key: RowKey<'_>) -> String {
    let step = jq_step(key);
    if parent == "." {
        if step.starts_with('.') {
            step
        } else {
            format!(".{step}")
        }
    } else {
        format!("{parent}{step}")
    }
}

/// One line of the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeRow<'a> {
    /// Unique among the rows: the value's number, then its jq path in it.
    pub id: String,
    /// Its jq path within its value (`.` for a value itself).
    pub path: String,
    /// Which value it's in (a filter can give several).
    pub root: usize,
    /// How far it's indented: 0 for a value itself, one more for each level inside it.
    pub depth: usize,
    /// Its key or index; `None` for a value itself.
    pub key: Option<RowKey<'a>>,
    /// The value this row shows, borrowed from the parsed document.
    pub value: &'a JsonValue,
    /// Whether its children show below it. Only an object or array can be open; it shows as many children as
    /// the `open` map says, a page at a time.
    pub open: bool,
    /// A row standing for the rest of a big object or array, under `id`'s parent: how many more there are.
    pub more: Option<usize>,
}

/// How many of an open object's or array's children show at first, and with each "more".
pub const PAGE: usize = 500;

fn visit<'a, S: BuildHasher>(
    rows: &mut Vec<TreeRow<'a>>,
    open: &HashMap<String, usize, S>,
    value: &'a JsonValue,
    key: Option<RowKey<'a>>,
    path: String,
    root: usize,
    depth: usize,
) {
    let id = format!("{root}:{path}");
    let shown = if is_container(value) {
        open.get(&id).copied()
    } else {
        None
    };
    rows.push(TreeRow {
        id: id.clone(),
        path: path.clone(),
        root,
        depth,
        key,
        value,
        open: shown.is_some(),
        more: None,
    });
    let Some(shown) = shown else { return };
    let size = size_of(value);
    let count = size.min(shown);
    match value {
        JsonValue::Array(items) => {
            for (i, item) in items.iter().take(count).enumerate() {
                visit(
                    rows,
                    open,
                    item,
                    Some(RowKey::Index(i)),
                    jq_path(&path, RowKey::Index(i)),
                    root,
                    depth + 1,
                );
            }
        }
        JsonValue::Object(pairs) => {
            for (name, item) in pairs.iter().take(count) {
                visit(
                    rows,
                    open,
                    item,
                    Some(RowKey::Name(name)),
                    jq_path(&path, RowKey::Name(name)),
                    root,
                    depth + 1,
                );
            }
        }
        _ => {}
    }
    if count < size {
        rows.push(TreeRow {
            id: format!("{id}\u{0}more"),
            path,
            root,
            depth: depth + 1,
            key: None,
            value,
            open: false,
            more: Some(size - count),
        });
    }
}

/// The rows to show: each value, and in each open object or array its children, a page or more at a
/// time (`open` holds how many show, by row id).
pub fn tree_rows<'a, S: BuildHasher>(values: &'a [JsonValue], open: &HashMap<String, usize, S>) -> Vec<TreeRow<'a>> {
    let mut rows = Vec::new();
    for (root, value) in values.iter().enumerate() {
        visit(&mut rows, open, value, None, ".".to_string(), root, 0);
    }
    rows
}

/// Which objects and arrays start open: the values themselves, and what's in a small one. Returned in the order they
/// are met; each is `(row id, how many children show)`.
#[must_use]
pub fn initially_open(values: &[JsonValue]) -> Vec<(String, usize)> {
    let mut open = Vec::new();
    for (root, value) in values.iter().enumerate() {
        if !is_container(value) {
            continue;
        }
        open.push((format!("{root}:."), PAGE));
        if values.len() > 1 || size_of(value) > 20 {
            continue;
        }
        let children: Vec<(RowKey<'_>, &JsonValue)> = match value {
            JsonValue::Array(items) => items.iter().enumerate().map(|(i, v)| (RowKey::Index(i), v)).collect(),
            JsonValue::Object(pairs) => pairs.iter().map(|(k, v)| (RowKey::Name(k.as_ref()), v)).collect(),
            _ => Vec::new(),
        };
        for (key, child) in children {
            if is_container(child) && size_of(child) <= 50 {
                open.push((format!("{root}:{}", jq_path(".", key)), PAGE));
            }
        }
    }
    open
}

/// `text` cut to `room` UTF-16 units with an ellipsis, or as it is when it fits.
fn cut_to(text: &str, room: usize) -> String {
    if utf16_len(text) <= room {
        return text.to_string();
    }
    // The cut is by UTF-16 unit; half a surrogate pair left at the end is dropped.
    let mut used = 0;
    let mut cut = String::new();
    for c in text.chars() {
        used += c.len_utf16();
        if used > room {
            break;
        }
        cut.push(c);
    }
    cut.push('…');
    cut
}

/// A value in one line, for a row: strings quoted, objects and arrays as their first few items.
/// `room` counts UTF-16 units; pass 80 for the usual width.
#[must_use]
pub fn preview(value: &JsonValue, room: usize) -> String {
    match value {
        JsonValue::Null => "null".to_string(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Number(n) => number_text(*n),
        JsonValue::Big(n) => cut_to(&n.text, room),
        JsonValue::String(s) => json_quote(&cut_to(s, room)),
        JsonValue::Array(_) | JsonValue::Object(_) => {
            let array = matches!(value, JsonValue::Array(_));
            let items: Vec<(Option<&str>, &JsonValue)> = match value {
                JsonValue::Array(items) => items.iter().take(20).map(|v| (None, v)).collect(),
                JsonValue::Object(pairs) => pairs.iter().take(20).map(|(k, v)| (Some(k.as_ref()), v)).collect(),
                _ => Vec::new(),
            };
            let mut parts: Vec<String> = Vec::new();
            let mut used = 2;
            for (key, item) in items {
                let label = match key {
                    None => String::new(),
                    Some(k) if is_plain_name(k) => format!("{k}: "),
                    Some(k) => format!("{}: ", json_quote(k)),
                };
                let body = match item {
                    JsonValue::Array(_) => "[…]".to_string(),
                    JsonValue::Object(_) => "{…}".to_string(),
                    other => preview(other, 24),
                };
                let text = format!("{label}{body}");
                let len = utf16_len(&text);
                if used + len > room {
                    break;
                }
                used += len + 2;
                parts.push(text);
            }
            let rest = if size_of(value) > parts.len() {
                if parts.is_empty() { "…" } else { ", …" }
            } else {
                ""
            };
            let joined = parts.join(", ");
            if array {
                format!("[{joined}{rest}]")
            } else {
                format!("{{{joined}{rest}}}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::nearest_f64;

    const DOC: &str = r#"{"name":"glint","big":123456789012345678901234567890,"price":1.50,"n":3,"tools":["fd","rg"],"odd key":{"x":[]}}"#;

    fn field<'a>(value: &'a JsonValue, name: &str) -> Option<&'a JsonValue> {
        match value {
            JsonValue::Object(pairs) => pairs.iter().find(|(k, _)| **k == *name).map(|(_, v)| v),
            _ => None,
        }
    }

    fn doc() -> JsonValue {
        parse_json(DOC).expect("the sample document is valid JSON")
    }

    fn big_text(value: Option<&JsonValue>) -> Option<&str> {
        match value {
            Some(JsonValue::Big(n)) => Some(n.text.as_str()),
            _ => None,
        }
    }

    #[test]
    fn parses_numbers_as_written() {
        let doc = doc();
        assert!(is_container(&doc) && !matches!(doc, JsonValue::Array(_)));
        assert_eq!(big_text(field(&doc, "big")), Some("123456789012345678901234567890"));
        assert_eq!(big_text(field(&doc, "price")), Some("1.50"));
        assert_eq!(field(&doc, "n"), Some(&JsonValue::Number(3.0)));
    }

    #[test]
    fn a_value_is_written_on_one_line_or_indented() {
        let text = r#"{"a \"b\"":[1,1.50,[],{}],"c":{"d":null,"e":[true,false]},"ملف":"two\nlines"}"#;
        let value = parse_json(text).unwrap();
        assert_eq!(to_json(&value, Layout::OneLine), text);
        let indented = to_json(&value, Layout::Indented);
        assert_eq!(
            indented,
            concat!(
                "{\n  \"a \\\"b\\\"\": [\n    1,\n    1.50,\n    [],\n    {}\n  ],\n",
                "  \"c\": {\n    \"d\": null,\n    \"e\": [\n      true,\n      false\n    ]\n  },\n",
                "  \"ملف\": \"two\\nlines\"\n}"
            )
        );
        assert_eq!(parse_json(&indented), Ok(value));
    }

    #[test]
    fn jq_paths() {
        assert_eq!(jq_path(".", RowKey::Name("name")), ".name");
        assert_eq!(jq_path(".", RowKey::Index(2)), ".[2]");
        assert_eq!(jq_path(".tools", RowKey::Index(1)), ".tools[1]");
        assert_eq!(jq_path(".", RowKey::Name("odd key")), ".[\"odd key\"]");
        assert_eq!(jq_path(".[\"odd key\"]", RowKey::Name("x")), ".[\"odd key\"].x");
    }

    #[test]
    fn initially_open_and_rows() {
        let doc = doc();
        let opened = initially_open(std::slice::from_ref(&doc));
        let keys: Vec<&str> = opened.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, vec!["0:.", "0:.tools", "0:.[\"odd key\"]"]);
        let map: HashMap<String, usize> = opened.into_iter().collect();
        let values = [doc];
        let labels: Vec<String> = tree_rows(&values, &map)
            .iter()
            .map(|r| {
                let key = match r.key {
                    None => ".".to_string(),
                    Some(RowKey::Name(n)) => n.to_string(),
                    Some(RowKey::Index(i)) => i.to_string(),
                };
                format!("{}{}", "  ".repeat(r.depth), key)
            })
            .collect();
        assert_eq!(
            labels,
            vec![
                ".",
                "  name",
                "  big",
                "  price",
                "  n",
                "  tools",
                "    0",
                "    1",
                "  odd key",
                "    x"
            ]
        );
    }

    #[test]
    fn previews() {
        let doc = doc();
        assert_eq!(preview(&doc, 40), "{name: \"glint\", …}");
        let arr = JsonValue::Array(vec![
            JsonValue::String("a".into()),
            JsonValue::Number(1.0),
            JsonValue::Null,
            JsonValue::Object(vec![("b".into(), JsonValue::Number(2.0))]),
        ]);
        assert_eq!(preview(&arr, 80), "[\"a\", 1, null, {…}]");
        let long = JsonValue::Object(vec![("a b".into(), JsonValue::String("x".repeat(100)))]);
        assert_eq!(preview(&long, 30), "{…}");
    }

    #[test]
    fn a_big_number_previews_within_room() {
        let digits = "9".repeat(5000);
        let value = parse_json(&format!("1{digits}")).expect("a number as written");
        let shown = preview(&value, 80);
        assert_eq!(utf16_len(&shown), 81, "80 units and an ellipsis");
        assert!(shown.ends_with('…'));
        assert_eq!(preview(&parse_json("1e400").unwrap(), 80), "1e400");
    }

    #[test]
    fn pages_big_arrays() {
        let long = JsonValue::Array((0..PAGE + 5).map(|i| JsonValue::Number(nearest_f64(i))).collect());
        let values = [long];
        let open: HashMap<String, usize> = HashMap::from([("0:.".to_string(), PAGE)]);
        let paged = tree_rows(&values, &open);
        assert_eq!(paged.len(), PAGE + 2);
        assert_eq!(paged.last().and_then(|r| r.more), Some(5));
        let open2: HashMap<String, usize> = HashMap::from([("0:.".to_string(), PAGE * 2)]);
        assert_eq!(tree_rows(&values, &open2).len(), PAGE + 6);
    }

    #[test]
    fn javascript_number_text() {
        assert_eq!(number_text(3.0), "3");
        assert_eq!(number_text(1.5), "1.5");
        assert_eq!(number_text(1e21), "1e+21");
        assert_eq!(number_text(1e-7), "1e-7");
        assert_eq!(number_text(0.000_001), "0.000001");
        assert_eq!(number_text(123_456_789_012_345_680_000.0), "123456789012345680000");
        assert_eq!(big_text(parse_json("1e400").ok().as_ref()), Some("1e400"));
        assert_eq!(big_text(parse_json("-0").ok().as_ref()), Some("-0"));
    }

    #[test]
    fn bad_input_is_an_error_not_a_panic() {
        for bad in [
            "",
            "{",
            "[1,]",
            "{\"a\":}",
            "01",
            "1.",
            "\"abc",
            "nul",
            "[1] x",
            "\"\\q\"",
            "\"\\u12\"",
        ] {
            assert!(parse_json(bad).is_err(), "{bad:?} should not parse");
        }
        let deep = "[".repeat(MAX_DEPTH + 10);
        assert!(parse_json(&deep).is_err());
    }

    #[test]
    fn object_keys_follow_javascript_order() {
        let v = parse_json(r#"{"b":1,"2":2,"a":3,"1":4,"b":5}"#).expect("valid");
        match v {
            JsonValue::Object(pairs) => {
                let keys: Vec<&str> = pairs.iter().map(|(k, _)| k.as_ref()).collect();
                assert_eq!(keys, vec!["1", "2", "b", "a"]);
                assert_eq!(pairs[2].1, JsonValue::Number(5.0));
            }
            other => panic!("not an object: {other:?}"),
        }
    }

    #[test]
    fn arrays_and_objects_in_each_other_keep_their_own_items_and_no_room_they_do_not_fill() {
        fn tight(value: &JsonValue) -> bool {
            match value {
                JsonValue::Array(items) => items.capacity() == items.len() && items.iter().all(tight),
                JsonValue::Object(pairs) => pairs.capacity() == pairs.len() && pairs.iter().all(|(_, v)| tight(v)),
                _ => true,
            }
        }
        let text = r#"[[1,2,3,4,5],{"a":[6,{"b":7,"c":[8,9]},10],"d":{},"e":11},[[12],[13,[14]]],15]"#;
        let value = parse_json(text).expect("valid");
        assert_eq!(to_json(&value, Layout::OneLine), text);
        assert!(tight(&value));
    }

    #[test]
    fn the_objects_of_a_document_share_the_text_of_a_key() {
        let keys = |item: &JsonValue| match item {
            JsonValue::Object(pairs) => pairs.iter().map(|(key, _)| Arc::clone(key)).collect::<Vec<_>>(),
            other => panic!("not an object: {other:?}"),
        };
        let value = parse_json(r#"[{"name":1,"k\u0065y":2},{"name":3,"key":{"name":4}}]"#).expect("valid");
        let JsonValue::Array(items) = &value else {
            panic!("not an array: {value:?}");
        };
        let (first, second) = (keys(&items[0]), keys(&items[1]));
        assert_eq!(first, ["name".into(), "key".into()]);
        assert_eq!(first, second);
        assert!(Arc::ptr_eq(&first[0], &second[0]), "one text for both");
        assert!(
            Arc::ptr_eq(&first[1], &second[1]),
            "written with an escape, it is the same key"
        );
        let JsonValue::Object(inner) = field(&items[1], "key").expect("there") else {
            panic!("not an object");
        };
        assert!(Arc::ptr_eq(&inner[0].0, &first[0]), "and for an object in another");
    }

    #[test]
    fn a_document_of_more_keys_than_are_shared_keeps_every_one_of_them() {
        let pairs: Vec<String> = (0..MOST_KEYS + 50).map(|n| format!(r#""k{n}":{n}"#)).collect();
        let text = format!("[{{{}}},{{{}}}]", pairs.join(","), pairs.join(","));
        let value = parse_json(&text).expect("valid");
        assert_eq!(to_json(&value, Layout::OneLine), text);
    }

    #[test]
    fn a_key_that_is_not_closed_or_holds_a_line_break_is_refused_as_a_string_is() {
        for bad in ["{\"open", "{\"two\nlines\":1}", "{\"bad \\x escape\":1}"] {
            assert!(parse_json(bad).is_err(), "{bad:?}");
        }
        assert!(
            parse_json("{\"\":1,\"caf\u{e9}\":2}").is_ok(),
            "an empty key, and one beyond ASCII"
        );
    }

    #[test]
    fn a_key_repeated_among_many_keeps_its_first_place_and_its_last_value() {
        let written: Vec<String> = (0..20).map(|n| format!(r#""k{n}":{n}"#)).collect();
        let keys = |value: &JsonValue| match value {
            JsonValue::Object(pairs) => pairs.iter().map(|(key, _)| key.to_string()).collect::<Vec<_>>(),
            other => panic!("not an object: {other:?}"),
        };
        let as_written: Vec<String> = (0..20).map(|n| format!("k{n}")).collect();
        let plain = parse_json(&format!("{{{}}}", written.join(","))).expect("valid");
        assert_eq!(keys(&plain), as_written);
        let repeated = parse_json(&format!(r#"{{{},"k3":"again"}}"#, written.join(","))).expect("valid");
        assert_eq!(keys(&repeated), as_written);
        assert_eq!(field(&repeated, "k3"), Some(&JsonValue::String("again".into())));
    }

    #[test]
    fn string_escapes() {
        let v = parse_json(r#""a\n\u00e9\ud83d\ude00""#).expect("valid");
        assert_eq!(v, JsonValue::String("a\né\u{1F600}".into()));
        assert_eq!(preview(&v, 80), "\"a\\né\u{1F600}\"");
    }
}
