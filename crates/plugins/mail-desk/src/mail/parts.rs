//! The parts of a message (RFC 2045 and 2046): a text and its files, one in another as boxes are.

use super::head::{Described, Head, described, head_in};
use crate::bytes::encodings::{from_base64, from_quoted_printable, take_uuencoded};
use crate::bytes::{Shared, characters, end_of_line, next_line, part, stands_at};
use glint_num::nearest_f64;
use glint_plugin::letters::is_space;
use std::rc::Rc;

/// A part of a message, or a whole one.
#[derive(Debug, Clone)]
pub struct Part {
    /// What stands above it.
    pub head: Head,
    /// What the head says.
    pub about: About,
    /// What stands below the head, as it came.
    pub body: Shared,
    /// The parts that it is made of itself.
    pub parts: Vec<Rc<Part>>,
}

/// What a head says of its part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// What it is, in small letters: "text/plain".
    pub kind: String,
    /// What is said about that, as the charset of a text.
    pub more: Described,
    /// "attachment" or "inline", if it says that.
    pub disposition: String,
    /// What the file is called that it is, if it is one.
    pub file_name: String,
}

/// How deep parts can be in one another, and how many there can be. Nobody writes more, but somebody may try.
const DEEPEST: usize = 20;
const MOST_PARTS: usize = 2_000;

impl Part {
    /// The part that the `bytes` are. A whole message is one, too.
    #[must_use]
    pub fn of(bytes: &Shared) -> Self {
        let mut left = MOST_PARTS;
        Self::read(bytes, "text/plain", 0, &mut left)
    }

    fn read(bytes: &Shared, otherwise: &str, depth: usize, left: &mut usize) -> Self {
        *left = left.saturating_sub(1);
        let (head, at) = head_in(bytes);
        let mut own = Self {
            about: About::of(&head, otherwise),
            head,
            body: bytes.rest(at),
            parts: Vec::new(),
        };
        if !own.about.kind.starts_with("multipart/") || depth == DEEPEST {
            return own;
        }
        let boundary = own
            .about
            .more
            .get("boundary")
            .map_or_else(|| first_boundary(&own.body), str::to_owned);
        let pieces = pieces_of(&own.body, &boundary, *left);
        if pieces.is_empty() {
            // Without its boundary in it, nobody can say what it is but a text.
            "text/plain".clone_into(&mut own.about.kind);
            return own;
        }
        let otherwise = if own.about.kind == "multipart/digest" {
            "message/rfc822"
        } else {
            "text/plain"
        };
        for piece in pieces {
            if *left > 0 {
                own.parts.push(Rc::new(Self::read(&piece, otherwise, depth + 1, left)));
            }
        }
        own
    }

    /// Whether it is a message in this one.
    #[must_use]
    pub fn is_message(&self) -> bool {
        is_message(&self.about.kind)
    }

    fn encoding(&self) -> String {
        described(self.head.value_of("Content-Transfer-Encoding").unwrap_or_default()).value
    }

    /// What is in it, whatever way it is written down in.
    #[must_use]
    pub fn content(&self) -> Shared {
        match self.encoding().as_str() {
            "base64" => from_base64(&self.body).into(),
            "quoted-printable" => from_quoted_printable(&self.body, false).into(),
            "uu" | "x-uu" | "uuencode" | "x-uuencode" => {
                let (_, files) = take_uuencoded(characters(&self.body));
                files
                    .into_iter()
                    .next()
                    .map_or_else(|| self.body.clone(), |file| file.bytes.into())
            }
            _ => self.body.clone(),
        }
    }

    /// How many bytes [`Self::content`] gives. It is right for Base64 whose lines are all as long as the first one.
    #[must_use]
    pub fn size(&self) -> f64 {
        let body: &[u8] = &self.body;
        if self.encoding() != "base64" {
            return nearest_f64(body.len());
        }
        let end = body.len() - body.iter().rev().take_while(|byte| **byte <= b' ').count();
        if end == 0 {
            return 0.0;
        }
        let line = next_line(body, 0);
        let breaks = (end.div_ceil(line) - 1) * (line - end_of_line(body, 0));
        let last = part(body, end.saturating_sub(2), end);
        let padding: usize = last.iter().map(|byte| usize::from(*byte == b'=')).sum();
        let signs = end.saturating_sub(breaks);
        nearest_f64((signs * 3 / 4).saturating_sub(padding))
    }
}

/// Whether something of this kind is a message.
#[must_use]
pub fn is_message(kind: &str) -> bool {
    matches!(kind, "message/rfc822" | "message/global" | "message/news")
}

impl About {
    /// What the `head` says of its part. A type that is none is `otherwise`.
    #[must_use]
    pub fn of(head: &Head, otherwise: &str) -> Self {
        let more = described(head.value_of("Content-Type").unwrap_or_default());
        let disposition = described(head.value_of("Content-Disposition").unwrap_or_default());
        Self {
            kind: type_in(&more.value).unwrap_or(otherwise).to_owned(),
            more,
            file_name: disposition.get("filename").unwrap_or_default().to_owned(),
            disposition: disposition.value,
        }
    }
}

/// The type with which a value begins: "text/plain".
fn type_in(value: &str) -> Option<&str> {
    let slash = value.find(|sign: char| !sign.is_ascii_lowercase())?;
    let rest = value.get(slash..)?.strip_prefix('/')?;
    let length = rest
        .find(|sign| is_space(sign) || matches!(sign, '(' | ')' | '/'))
        .unwrap_or(rest.len());
    (slash > 0 && length > 0)
        .then(|| value.get(..slash + 1 + length))
        .flatten()
}

/// What stands between the lines that begin with the `boundary`. The last one can be missing.
fn pieces_of(body: &Shared, boundary: &str, most: usize) -> Vec<Shared> {
    if boundary.is_empty() {
        return Vec::new();
    }
    let mark = format!("--{boundary}").into_bytes();
    let (mut pieces, mut begin) = (Vec::new(), None);
    let mut next = find_line(body, &mark, 0);
    while let Some(at) = next.filter(|_| pieces.len() < most) {
        if let Some(begin) = begin {
            pieces.push(body.part(begin, before_break(body, at).max(begin)));
        }
        let behind = at + mark.len();
        if stands_at(body, b"--", behind) {
            return pieces;
        }
        let line = next_line(body, behind);
        begin = Some(line);
        next = find_line(body, &mark, line);
    }
    if let Some(begin) = begin.filter(|begin| *begin < body.len()) {
        pieces.push(body.rest(begin));
    }
    pieces
}

/// The next line that begins with the `mark` and goes on as that of a boundary can.
fn find_line(bytes: &[u8], mark: &[u8], from: usize) -> Option<usize> {
    let mut at = from;
    loop {
        at += memchr::memmem::find(bytes.get(at..)?, mark)?;
        let is_line = at == 0 || bytes.get(at - 1) == Some(&b'\n');
        let next = bytes.get(at + mark.len()).copied().unwrap_or(b'\n');
        if is_line && (next <= b' ' || next == b'-') {
            return Some(at);
        }
        at += 1;
    }
}

/// The line break before a boundary belongs to that.
fn before_break(bytes: &[u8], at: usize) -> usize {
    let before = part(bytes, 0, at);
    let rest = before.strip_suffix(b"\r\n").or_else(|| before.strip_suffix(b"\n"));
    rest.unwrap_or(before).len()
}

/// The boundary in the first line that looks like one, where the head doesn't say it.
fn first_boundary(body: &[u8]) -> String {
    let mut at = 0;
    while at < body.len() {
        if stands_at(body, b"--", at) {
            let line = characters(part(body, at + 2, end_of_line(body, at).min(at + 72)));
            return line.trim_end_matches(is_space).to_owned();
        }
        at = next_line(body, at);
    }
    String::new()
}
