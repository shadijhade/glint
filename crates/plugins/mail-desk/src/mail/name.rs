//! The names of files by what is in the messages, as "2026-12-23 Anna Berg, Offer for the roof".

use super::summary::Summary;
use crate::bytes::names::file_name;
use glint_plugin::letters::is_space;
use glint_plugin::{format, js, say};

/// The pattern that is there at first.
pub const USUAL: &str = "{date} {from}, {subject}";

/// What can stand in a pattern.
pub const PARTS: [&str; 5] = ["date", "time", "from", "to", "subject"];

/// The name of a message by the `pattern`, with an `ending` such as ".eml". What it doesn't say is left out.
#[must_use]
pub fn name_by(pattern: &str, message: &Summary, ending: &str) -> String {
    /// More of a subject than this has no place in a name.
    const LONGEST: usize = 200;
    let (date, time) = message.sent.and_then(clock_of).unwrap_or_default();
    let values = [&*date, &*time, &*message.from, &*message.to, &*message.subject];
    let value_of = |word: &str| {
        let found = PARTS.iter().zip(values).find(|(part, _)| **part == word);
        found.map(|(_, value)| js::first(value, LONGEST))
    };
    let (mut name, mut left) = (String::new(), pattern);
    while let Some((before, rest)) = left.split_once('{') {
        name.push_str(before);
        let word = rest.split_once('}').map(|(word, _)| word);
        if let Some((word, value)) = word.and_then(|word| Some((word, value_of(word)?))) {
            name.push_str(value);
            left = rest.get(word.len() + 1..).unwrap_or_default();
        } else {
            name.push('{');
            left = rest;
        }
    }
    name.push_str(left);
    let name = without_gaps(&name);
    let is_around = |sign: char| is_space(sign) || matches!(sign, ',' | ';' | '-');
    let name = name.trim_matches(is_around);
    let whole = if name.is_empty() {
        String::new()
    } else {
        format!("{name}{ending}")
    };
    file_name(&whole, &format!("{}{ending}", say!("Message")))
}

/// Whether a pattern has one of the parts in it.
#[must_use]
pub fn has_part(pattern: &str) -> bool {
    PARTS.iter().any(|part| pattern.contains(&format!("{{{part}}}")))
}

/// A text without the blanks before its commas and semicolons.
fn without_gaps(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for sign in text.chars() {
        if matches!(sign, ',' | ';') {
            plain.truncate(plain.trim_end_matches(is_space).len());
        }
        plain.push(sign);
    }
    plain
}

/// The day and the time on the person's own clock: "2026-12-23" and "10.11".
fn clock_of(moment: f64) -> Option<(String, String)> {
    let local = js::iso(moment + format::ahead_at(moment))?;
    let (day, time) = local.split_once('T')?;
    Some((day.to_owned(), js::first(time, 5).replace(':', ".")))
}
