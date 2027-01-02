//! Finds the messages in a mailbox (RFC 4155), and what is attached to them, line by line. It looks at one block after
//! another, as a mailbox can have many gigabytes.

use super::frame::{FROM, MARKED};
use crate::bytes::{end_of_line, next_line, part, stands_at};
use crate::mail::count::{Border, Kind, border_at, border_of};
use crate::mail::head::{head_in, is_field};
use crate::mail::summary::{Summary, summary_in};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::js;
use glint_plugin::letters::is_space;

/// A message that begins in a block.
#[derive(Debug, Clone)]
pub struct Found {
    /// Where the line "From " stands before its head.
    pub at: usize,
    /// Where its text ends, if the head says how long it is.
    pub end: Option<f64>,
    /// What a list says of it.
    pub summary: Summary,
    /// The borders between its parts, up to the end of the block or to the next message.
    pub borders: Vec<Border>,
}

/// What is in a block.
#[derive(Debug, Clone, Default)]
pub struct Scanned {
    /// What stands before the first message, and belongs to one that begins further up.
    pub before: Vec<Border>,
    /// The messages that begin in it.
    pub messages: Vec<Found>,
}

/// How many bytes a block has.
pub const BLOCK: usize = 1 << 23;

/// What is read before a block, to see whether a line there is empty, and behind it, for a head that begins at its end.
const BEFORE: usize = 4;
const BEHIND: usize = 1 << 20;

/// Looks through the lines of a file that begin between `from` and `to`.
pub async fn scan_block(item: &Item, from: usize, to: usize) -> Done<Scanned> {
    let start = from.saturating_sub(BEFORE);
    let bytes = item
        .bytes_from(start as u64, Some((to - start + BEHIND) as u64))
        .await?;
    let mut scanned = scan(&bytes, from - start, to - start);
    for found in &mut scanned.messages {
        found.at += start;
        found.end = found.end.map(|end| end + nearest_f64(start));
    }
    Ok(scanned)
}

/// The most borders that are kept of a message.
pub const MOST_BORDERS: usize = 5_000;

/// Whether the line at `at` is the one before a file in uuencode: "begin 0644 photo.jpg". Its first 12 bytes tell.
fn is_before_file(bytes: &[u8], at: usize) -> bool {
    let Some(rest) = part(bytes, at, at + 12).strip_prefix(b"begin ") else {
        return false;
    };
    let digits = rest.iter().take_while(|byte| matches!(byte, b'0'..=b'7')).count();
    // With five digits, no blank is behind the fourth.
    let behind = rest.get(digits..).unwrap_or_default();
    let name = behind.strip_prefix(b" ").and_then(<[u8]>::first);
    matches!(digits, 3 | 4) && name.is_some_and(|first| !is_space(char::from(*first)))
}

fn scan(bytes: &[u8], from: usize, to: usize) -> Scanned {
    let mut scanned = Scanned::default();
    let begins_line = from == 0 || bytes.get(from - 1) == Some(&b'\n');
    let mut at = if begins_line { from } else { next_line(bytes, from) };
    while at < to {
        let borders = scanned
            .messages
            .last_mut()
            .map_or(&mut scanned.before, |found| &mut found.borders);
        let mut keep = |border: Border| {
            if borders.len() < MOST_BORDERS {
                borders.push(border);
            }
        };
        if stands_at(bytes, b"--", at) {
            let (border, next) = border_at(bytes, at);
            border.into_iter().for_each(keep);
            at = next;
            continue;
        }
        if is_before_file(bytes, at) {
            keep(Border::of(String::new(), Kind::File));
        }
        let begin = if stands_at(bytes, FROM, at) {
            head_behind(bytes, at)
        } else {
            None
        };
        let Some(begin) = begin else {
            at = next_line(bytes, at);
            continue;
        };
        let (head, body) = head_in(part(bytes, begin, usize::MAX));
        let length = head
            .value_of("Content-Length")
            .filter(|length| !length.is_empty())
            .map(js::number);
        scanned.messages.push(Found {
            at,
            end: length.map(|length| nearest_f64(begin + body) + length),
            summary: summary_in(&head),
            borders: vec![border_of(&head, "")],
        });
        at = begin + body;
    }
    scanned
}

/// Where the head begins, if the line at `at` is one before a message. In a text such a line can stand as well.
fn head_behind(bytes: &[u8], at: usize) -> Option<usize> {
    /// The most bytes that are looked at of a line that begins with "From ".
    const LONGEST: usize = 200;
    let mut next = next_line(bytes, at);
    // Some programs keep the line that was there when they got the message.
    while stands_at(bytes, MARKED, next) {
        next = next_line(bytes, next);
    }
    if !is_field(bytes, next) {
        return None;
    }
    let line = part(bytes, at, end_of_line(bytes, at).min(at + LONGEST));
    let is_time = |four: &[u8]| matches!(four, [b'0'..=b'9', b':', b'0'..=b'9', b'0'..=b'9']);
    (is_behind_empty_line(bytes, at) || line.windows(4).any(is_time)).then_some(next)
}

fn is_behind_empty_line(bytes: &[u8], at: usize) -> bool {
    let before = part(bytes, 0, at);
    let last = before.len().checked_sub(1).map(|end| part(before, 0, end));
    last.is_none_or(|last| last.strip_suffix(b"\r").unwrap_or(last).ends_with(b"\n"))
}
