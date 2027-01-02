//! Counts the files in a message by the heads of its parts alone. What is in the parts isn't looked at, so that this works
//! for whole mailboxes.

use super::head::{Head, head_in, is_field};
use super::parts::{About, is_message};
use crate::bytes::{characters, end_of_line, next_line, part};
use glint_plugin::js;
use glint_plugin::letters::is_space;
use std::collections::HashSet;

/// What stands behind a line between two parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Something that is attached.
    File,
    /// A picture that a text can show. Whether it does depends on where it stands.
    Picture,
    /// A message in this one.
    Message,
    /// All else.
    Other,
}

/// A line between two parts, or a whole message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Border {
    /// The line. All those between the parts of one part are the same.
    pub mark: String,
    /// What stands behind it.
    pub kind: Kind,
    /// The line between its own parts, if the pictures among them belong to the text there.
    pub related: Option<String>,
}

impl Border {
    /// One with nothing more to say.
    #[must_use]
    pub const fn of(mark: String, kind: Kind) -> Self {
        Self {
            mark,
            kind,
            related: None,
        }
    }
}

/// The most bytes that are looked at of a line. A boundary has 70, with two dashes before it and behind the last one.
const LONGEST: usize = 76;

/// The border in the line at `at`, which begins with two dashes, and where to look for the next one. Most of such lines in
/// a text are none.
#[must_use]
pub fn border_at(bytes: &[u8], at: usize) -> (Option<Border>, usize) {
    let line = characters(part(bytes, at, end_of_line(bytes, at).min(at + LONGEST)));
    let mark = line.trim_end_matches(is_space);
    let next = next_line(bytes, at);
    if is_field(bytes, next) {
        let (head, body) = head_in(part(bytes, next, usize::MAX));
        return (Some(border_of(&head, mark)), next + body);
    }
    let last = mark.strip_suffix("--").filter(|_| js::length(mark) > 4);
    let is_empty = end_of_line(bytes, next) == next;
    let border = last
        .or_else(|| is_empty.then_some(mark))
        .map(|mark| Border::of(mark.to_owned(), Kind::Other));
    (border, next)
}

/// The border before the part with this `head`. Before a whole message there is none.
#[must_use]
pub fn border_of(head: &Head, mark: &str) -> Border {
    let about = About::of(head, "text/plain");
    let (mark, kind) = (mark.to_owned(), about.kind.as_str());
    if kind == "multipart/related" {
        let related = format!("--{}", about.more.get("boundary").unwrap_or("undefined"));
        return Border {
            related: Some(js::first(&related, LONGEST).to_owned()),
            ..Border::of(mark, Kind::Other)
        };
    }
    // They only prove who wrote it, or say how it is encrypted.
    let is_seal = matches!(
        kind,
        "application/pkcs7-signature"
            | "application/x-pkcs7-signature"
            | "application/pgp-signature"
            | "application/pgp-encrypted"
    );
    if kind.starts_with("multipart/") || is_seal {
        return Border::of(mark, Kind::Other);
    }
    if is_message(kind) {
        return Border::of(mark, Kind::Message);
    }
    if kind.starts_with("image/") && head.value_of("Content-ID").is_some_and(|id| !id.is_empty()) {
        return Border::of(mark, Kind::Picture);
    }
    let is_text = matches!(kind, "text/plain" | "text/html");
    let has_name = !about.file_name.is_empty() || about.more.get("name").is_some();
    let is_file = about.disposition == "attachment" || has_name || !is_text;
    Border::of(mark, if is_file { Kind::File } else { Kind::Other })
}

/// How much there is in a message besides its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Count {
    /// What is attached to it.
    pub files: usize,
    /// The pictures that belong to its text.
    pub pictures: usize,
}

/// What stands behind the `borders` of a message. What is in an attached message belongs to that one.
#[must_use]
pub fn count_behind<'a>(borders: impl IntoIterator<Item = &'a Border>) -> Count {
    let (mut related, mut count) = (HashSet::new(), Count::default());
    let mut around_message: Option<&str> = None;
    for Border {
        mark,
        kind,
        related: inside,
    } in borders
    {
        if around_message.is_some_and(|around| around != mark) {
            continue;
        }
        around_message = (*kind == Kind::Message).then_some(mark);
        related.extend(inside.as_deref().filter(|inside| !inside.is_empty()));
        if *kind == Kind::Picture && related.contains(mark.as_str()) {
            count.pictures += 1;
        } else if *kind != Kind::Other {
            count.files += 1;
        }
    }
    count
}
