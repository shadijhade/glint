//! A message as it stands in a mailbox (RFC 4155): below a line that begins with "From ", and with a ">" before each line
//! in it that does so as well.

use crate::bytes::{next_line, part, stands_at};
use crate::mail::dates::in_utc;

/// How the line begins that stands before a message.
pub const FROM: &[u8] = b"From ";
/// The same in a message that stood in a mailbox before.
pub const MARKED: &[u8] = b">From ";

/// The message without what the mailbox has around it and in it.
#[must_use]
pub fn from_box(bytes: &[u8]) -> Vec<u8> {
    let mut begin = next_line(bytes, 0);
    // Some programs keep the line of the mailbox that they took it from.
    while stands_at(bytes, MARKED, begin) {
        begin = next_line(bytes, begin);
    }
    let mut message = Vec::with_capacity(bytes.len() - begin);
    for at in lines_with_from(bytes, begin) {
        if bytes.get(at) == Some(&b'>') {
            message.extend_from_slice(part(bytes, begin, at));
            begin = at + 1;
        }
    }
    message.extend_from_slice(part(bytes, begin, before_last_line(bytes)));
    message
}

/// The message as a mailbox has it, with the time at which it was `sent`.
#[must_use]
pub fn to_box(message: &[u8], sent: Option<f64>) -> Vec<u8> {
    let has_returns = next_line(message, 0).checked_sub(2).and_then(|at| message.get(at)) == Some(&b'\r');
    let line_break = if has_returns { "\r\n" } else { "\n" };
    let shown = in_utc(sent.unwrap_or(0.0)).or_else(|| in_utc(0.0));
    let date = shown.map(|shown| {
        let day = shown
            .day
            .strip_prefix('0')
            .map_or_else(|| shown.day.clone(), |digit| format!(" {digit}"));
        format!("{} {} {day} {} {}", shown.weekday, shown.month, shown.time, shown.year)
    });
    let mut all = format!("From MAILER-DAEMON {}{line_break}", date.unwrap_or_default()).into_bytes();
    all.reserve(message.len() + 4);
    let mut begin = 0;
    for at in lines_with_from(message, 0) {
        all.extend_from_slice(part(message, begin, at));
        all.push(b'>');
        begin = at;
    }
    all.extend_from_slice(part(message, begin, message.len()));
    if message.last() != Some(&b'\n') {
        all.extend_from_slice(line_break.as_bytes());
    }
    all.extend_from_slice(line_break.as_bytes());
    all
}

/// Where the lines begin that say "From ", with or without a ">" before it.
fn lines_with_from(bytes: &[u8], from: usize) -> Vec<usize> {
    let (mut found, mut at) = (Vec::new(), from);
    while at < bytes.len() {
        let marks = bytes.iter().skip(at).take_while(|byte| **byte == b'>').count();
        if stands_at(bytes, FROM, at + marks) {
            found.push(at);
        }
        at = next_line(bytes, at);
    }
    found
}

/// Where the empty line begins that is between a message and the next one, or the end where there is none.
fn before_last_line(bytes: &[u8]) -> usize {
    let without = |end: &[u8]| {
        bytes
            .strip_suffix(end)
            .filter(|rest| rest.ends_with(b"\n"))
            .map(<[u8]>::len)
    };
    without(b"\r\n").or_else(|| without(b"\n")).unwrap_or(bytes.len())
}
