//! What stands between "BEGIN:VCARD" and "END:VCARD", or the same of an event or a time zone.

use super::lines::{Line, lines_in};
use crate::bytes::Shared;
use crate::bytes::charsets::text_in;
use glint_plugin::letters::trimmed;

/// A component.
#[derive(Debug, Clone)]
pub struct Component {
    /// In capital letters: "VCARD".
    pub name: String,
    /// The lines in it.
    pub lines: Vec<Line>,
    /// The components in it.
    pub components: Vec<Component>,
    /// All of it as it stands in the file.
    pub bytes: Shared,
}

impl Component {
    /// The value of the first line with this name.
    #[must_use]
    pub fn value_of(&self, name: &str) -> &str {
        self.lines
            .iter()
            .find(|line| line.name == name)
            .map_or("", |line| &line.value)
    }
}

/// A component whose end isn't read yet.
struct Open {
    name: String,
    at: usize,
    lines: Vec<Line>,
    components: Vec<Component>,
}

/// The components that are open, one in another.
struct Reading<'a> {
    bytes: &'a Shared,
    wholes: &'a [&'a str],
    open: Vec<Open>,
}

/// Gives the components in a file to `take`, each of them when it ends. What is in one of the `wholes` belongs to that, and
/// isn't given by itself. So a calendar with thousands of events never has all of their lines in memory.
pub fn components_in(file: &Shared, wholes: &[&str], take: &mut dyn FnMut(Component)) {
    /// The most components in one another. A time zone in a calendar has the third one in it.
    const DEEPEST: usize = 8;
    let bytes = &without_mark(file);
    let mut reading = Reading {
        bytes,
        wholes,
        open: Vec::new(),
    };
    for line in lines_in(bytes) {
        let is_begin = line.name == "BEGIN";
        if !is_begin && line.name != "END" {
            if let Some(inner) = reading.open.last_mut() {
                inner.lines.push(line);
            }
            continue;
        }
        let name = trimmed(&line.value).to_uppercase();
        let number = reading.open.iter().rposition(|one| one.name == name);
        if !is_begin {
            if let Some(number) = number {
                reading.close(number, line.end, true, take);
            }
            continue;
        }
        // Only in version 2.1 a contact can stand in another one. All others begin where somebody forgot the end.
        let is_agent = reading
            .open
            .last()
            .and_then(|inner| inner.lines.last())
            .is_some_and(|last| last.name == "AGENT");
        if let Some(number) = number.filter(|_| !is_agent) {
            reading.close(number, line.at, false, take);
        }
        if reading.open.len() < DEEPEST {
            reading.open.push(Open {
                name,
                at: line.at,
                lines: Vec::new(),
                components: Vec::new(),
            });
        }
    }
    reading.close(0, bytes.len(), false, take);
}

impl Reading<'_> {
    /// Closes the components from the last one down to the one with this number, which ends at `end`.
    fn close(&mut self, number: usize, end: usize, is_at_end: bool, take: &mut dyn FnMut(Component)) {
        while self.open.len() > number {
            let Some(Open {
                name,
                at,
                lines,
                components,
            }) = self.open.pop()
            else {
                break;
            };
            let part = self.bytes.part(at, end);
            let is_closed = is_at_end && self.open.len() == number;
            let component = Component {
                bytes: if is_closed { part } else { closed(&part, &name) },
                name,
                lines,
                components,
            };
            let is_in_whole = self.open.iter().any(|one| self.wholes.contains(&one.name.as_str()));
            match self.open.last_mut() {
                Some(outer) if is_in_whole => outer.components.push(component),
                _ => take(component),
            }
        }
    }
}

/// A component with the end that is missing.
fn closed(bytes: &Shared, name: &str) -> Shared {
    let line_break = if bytes.ends_with(b"\n") { "" } else { "\r\n" };
    let mut whole = bytes.to_vec();
    whole.extend_from_slice(format!("{line_break}END:{name}\r\n").as_bytes());
    whole.into()
}

/// The file in UTF-8 and without the sign that says so at its start. Some phones wrote their contacts in UTF-16.
fn without_mark(file: &Shared) -> Shared {
    match file.as_ref() {
        [0xff, 0xfe, ..] => text_in(file, "utf-16le").into_bytes().into(),
        [0xfe, 0xff, ..] => text_in(file, "utf-16be").into_bytes().into(),
        [0xef, 0xbb, 0xbf, ..] => file.rest(3),
        _ => file.clone(),
    }
}
