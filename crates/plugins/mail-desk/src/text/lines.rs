//! The lines of a plain text. Most mail has them no longer than about 76 characters, and a pane is often narrower: there
//! every second line would be a short one. So lines that only a program broke are joined again.

use crate::mail::head::lines_in;
use glint_plugin::js;
use glint_plugin::letters::{is_space, trimmed};

/// A text by RFC 3676 ("format=flowed"), whose lines go on in the next one where they end with a space. When it
/// `drops_spaces` that space was put there for this alone.
#[must_use]
pub fn unflowed(text: &str, drops_spaces: bool) -> String {
    let mut lines: Vec<String> = Vec::new();
    let (mut is_open, mut before) = (false, 0);
    for line in lines_in(text) {
        let marks = line.bytes().take_while(|sign| *sign == b'>').count();
        let words = line.get(marks..).unwrap_or_default();
        let words = words.strip_prefix(' ').unwrap_or(words);
        let goes_on = words.ends_with(' ') && words != SIGNATURE;
        let kept = if goes_on && drops_spaces {
            words.get(..words.len() - 1).unwrap_or_default()
        } else {
            words
        };
        match lines.last_mut() {
            Some(last) if is_open && marks == before && words != SIGNATURE => last.push_str(kept),
            _ => {
                let between = if marks > 0 && !kept.is_empty() { " " } else { "" };
                lines.push(format!("{}{between}{kept}", ">".repeat(marks)));
            }
        }
        (is_open, before) = (goes_on, marks);
    }
    lines.join("\n")
}

/// The line between a text and the signature below it.
pub const SIGNATURE: &str = "-- ";

/// Programs break lines at a width between these two.
const NARROWEST: usize = 50;
const WIDEST: usize = 100;

/// How long the lines of a text are at most if a program broke them, or 0 if that isn't so.
#[must_use]
pub fn width_of(lines: &[&str]) -> usize {
    // A long address can't be broken, so it says nothing about the others.
    let widths = lines
        .iter()
        .filter(|line| line.contains(' '))
        .map(|line| js::length(line));
    widths
        .max()
        .filter(|width| (NARROWEST..=WIDEST).contains(width))
        .unwrap_or(0)
}

/// Joins the `lines` of a paragraph where the next word had no room in the line before.
#[must_use]
pub fn unwrapped(lines: &[&str], width: usize) -> Vec<String> {
    let (mut joined, mut before): (Vec<String>, Option<&str>) = (Vec::new(), None);
    for line in lines {
        let words = trimmed(line);
        let first = words.split(' ').next().unwrap_or_default();
        let had_no_room = before.is_some_and(|before| js::length(before) + 1 + js::length(first) > width);
        match joined.last_mut() {
            Some(last) if width > 0 && had_no_room && !is_point(words) => {
                last.push(' ');
                last.push_str(words);
            }
            _ => joined.push(line.trim_end_matches(is_space).to_owned()),
        }
        before = Some(line);
    }
    joined
}

/// Whether a line begins a point of a list.
fn is_point(line: &str) -> bool {
    if let Some(rest) = line.strip_prefix(['-', '*', '•', '+']) {
        return rest.starts_with(' ');
    }
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let rest = line.get(digits..).unwrap_or_default();
    (1..=3).contains(&digits) && (rest.starts_with(". ") || rest.starts_with(") "))
}

/// Puts something before each line of a text, and something else before its `first` one.
#[must_use]
pub fn indented(text: &str, first: &str, others: &str) -> String {
    let lines = text.split('\n').enumerate().map(|(number, line)| {
        let line = format!("{}{line}", if number == 0 { first } else { others });
        line.trim_end_matches(is_space).to_owned()
    });
    lines.collect::<Vec<_>>().join("\n")
}
