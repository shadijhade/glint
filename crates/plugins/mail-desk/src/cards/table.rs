//! Writes contacts and events as tables that Excel opens (CSV, RFC 4180).

use super::calendar::{Event, Moment};
use super::contacts::Contact;
use super::days::{BEFORE_MIDNIGHT, DayTime};
use super::kinds::Kind;
use super::rules::in_words;
use super::text::text_of;
use crate::mail::people::Person;
use crate::text::plain::write_plain;
use glint_plugin::letters::{is_letter, is_space};
use glint_plugin::now::app;
use glint_plugin::{format, js, say};

/// What stands in a row, by the titles of the columns.
type Row = Vec<(String, String)>;

/// The contacts as a table.
#[must_use]
pub fn contacts_table(contacts: &[Contact]) -> String {
    // Asked for once, and not again for each of many thousand contacts.
    let kinds = Kind::ALL.map(|kind| (kind, kind.name()));
    let titles = [say!("Name"), say!("First name"), say!("Last name"), say!("Note")];
    let rows = contacts.iter().map(|contact| {
        let [name, first, last, note] = titles.clone();
        let mut row = vec![
            (name, contact.name.clone()),
            (first, contact.first.clone()),
            (last, contact.last.clone()),
        ];
        row.extend(kinds.iter().map(|(kind, title)| {
            let values = contact.facts.iter().filter(|fact| fact.kind == *kind).map(|fact| {
                if fact.label.is_empty() {
                    fact.value.clone()
                } else {
                    format!("{} ({})", fact.value, fact.label)
                }
            });
            (title.clone(), values.collect::<Vec<_>>().join(", "))
        }));
        row.push((note, contact.note.clone()));
        row
    });
    table_of(&rows.collect::<Vec<Row>>())
}

/// The events as a table.
#[must_use]
pub fn events_table(events: &[Event]) -> String {
    let rows = events.iter().map(|event| {
        let begin = event.begin.as_ref();
        // A day that is the end doesn't belong to the event any more.
        let is_day = begin.is_some_and(|begin| begin.is_day);
        let end = event
            .end
            .as_ref()
            .map(|end| clock_at(if is_day { end.time - BEFORE_MIDNIGHT } else { end.time }, end));
        let guests: Vec<String> = event.guests.iter().map(|guest| guest.person.in_full()).collect();
        let mut row = vec![
            (say!("Event"), event.title.clone()),
            (
                say!("Begins"),
                begin.map(|begin| clock_at(begin.time, begin)).unwrap_or_default(),
            ),
            (say!("Ends"), end.unwrap_or_default()),
            (say!("Place"), event.place.clone()),
            (
                say!("Organizer"),
                event.organizer.as_ref().map(Person::in_full).unwrap_or_default(),
            ),
            (say!("Guests"), guests.join(", ")),
            (say!("Status"), event.status.clone()),
            (say!("Groups"), event.groups.clone()),
            (say!("Text"), write_plain(&text_of(event))),
        ];
        if let Some(rule) = &event.rule {
            row.extend(in_words(
                rule,
                begin.and_then(|begin| DayTime::of(begin.clock)).as_ref(),
            ));
        }
        row
    });
    table_of(&rows.collect::<Vec<Row>>())
}

/// "2026-12-24 10:00" by the person's clock, which Excel knows as a date everywhere.
fn clock_at(time: f64, moment: &Moment) -> String {
    let local = js::iso(time + format::ahead_at(time)).unwrap_or_default();
    js::first(&local, if moment.is_day { 10 } else { 16 }).replace('T', " ")
}

/// The rows below their titles. A column in which there is nothing is left out.
fn table_of(rows: &[Row]) -> String {
    let mut titles: Vec<(&str, bool)> = Vec::new();
    for (title, value) in rows.iter().flatten() {
        match titles.iter_mut().find(|(own, _)| own == title) {
            Some((_, is_used)) => *is_used |= !value.is_empty(),
            None => titles.push((title, !value.is_empty())),
        }
    }
    titles.retain(|(_, is_used)| *is_used);
    // Excel takes the sign that the person's region doesn't use in numbers, and UTF-8 only with this mark before it.
    let separator = if app().decimal == "," { ";" } else { "," };
    let mut table = String::from("\u{feff}");
    let mut add = |cells: Vec<String>| {
        table.push_str(&cells.join(separator));
        table.push_str("\r\n");
    };
    add(titles.iter().map(|(title, _)| cell_of(title)).collect());
    for row in rows {
        // The last one of two with the same title counts.
        let value_of = |title: &str| {
            row.iter()
                .rev()
                .find(|(own, _)| own == title)
                .map_or("", |(_, value)| value)
        };
        add(titles.iter().map(|(title, _)| cell_of(value_of(title))).collect());
    }
    table
}

/// Whether Excel would work something out instead of showing it, and nobody knows what a stranger has written there. Phone
/// numbers stay as they are, as "+1 (800) 555-0100": nothing comes of two numbers with only a space or a bracket between them.
fn is_formula(value: &str) -> bool {
    if value.starts_with(['=', '@', '\t', '\r']) {
        return true;
    }
    let Some(rest) = value.strip_prefix(['+', '-']) else {
        return false;
    };
    let is_digit = |sign: char| sign.is_ascii_digit();
    if rest.chars().all(|sign| is_digit(sign) || sign == ' ') {
        return false;
    }
    let behind = rest.trim_start_matches(is_digit);
    let between = behind
        .strip_prefix(" (")
        .or_else(|| behind.strip_prefix(['(', ' ']))
        .filter(|_| behind.len() < rest.len());
    let is_number = between.is_some_and(|between| {
        let is_of_number = |sign: char| is_letter(sign) || is_digit(sign) || " ().,/+-".contains(sign);
        between.starts_with(is_digit) && between.chars().all(is_of_number)
    });
    !is_number
}

fn cell_of(value: &str) -> String {
    let text = if is_formula(value) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    let needs_quotes =
        text.contains(['"', ',', ';', '\r', '\n']) || text.starts_with(is_space) || text.ends_with(is_space);
    if needs_quotes {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}
