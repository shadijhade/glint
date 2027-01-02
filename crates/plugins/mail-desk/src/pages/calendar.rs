//! The page of a calendar: one event with its time, place and people, or many as a table.

use super::reader::{Around, Sheet};
use super::rows::{Searched, searched_rows};
use super::text::text_on;
use super::times::{Length, length_of, moment_in_words, span_in_words, span_there};
use crate::bytes::Shared;
use crate::cards::calendar::{Calendar, Event, Guest, Kind, Moment, calendar_in};
use crate::cards::days::DayTime;
use crate::cards::order::in_parts;
use crate::cards::rules::in_words;
use crate::cards::text::text_of;
use crate::mail::people::Person;
use crate::mail::text::Text;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::page::{Block, Cell, ListOf, ui};
use glint_plugin::{format, run, say};
use std::rc::Rc;

/// An event in a table, with the title of the part that it is in.
#[derive(Clone)]
struct Row {
    event: Rc<Event>,
    part: Rc<str>,
    /// The guests as they are searched.
    guests: Rc<Vec<String>>,
}

/// The page of the calendar in the bytes.
pub async fn calendar_sheet(bytes: &Shared, title: String, around: &Around) -> Done<Sheet> {
    let Calendar { name, method, events } = calendar_in(bytes);
    let method: Rc<str> = method.into();
    match events.as_slice() {
        [] => return Err(Fault::said(say!("There are no events in it"))),
        [event] => return event_sheet(event, &method).await,
        _ => {}
    }
    let parts = in_parts(&events, run::date());
    let has_kinds = events.iter().any(|event| event.kind != Kind::Event);
    let events: Vec<Rc<Event>> = events.into_iter().map(Rc::new).collect();
    let rows = parts.into_iter().filter_map(|(number, part)| {
        let event = Rc::clone(events.get(number)?);
        Some(Row {
            part: part.into(),
            guests: Rc::new(event.guests.iter().map(|guest| guest.person.in_full()).collect()),
            event,
        })
    });
    let around = around.clone();
    let table = searched_rows(
        rows.collect(),
        Searched {
            columns: Box::new(move |table| columns_of(table, has_kinds)),
            texts_of: |row: &Row| {
                let Event { title, place, text, .. } = &*row.event;
                [title.as_str(), place, text]
                    .into_iter()
                    .chain(row.guests.iter().map(String::as_str))
                    .collect()
            },
            open: Rc::new(move |row: Row| {
                let (around, method) = (around.clone(), Rc::clone(&method));
                Box::pin(async move {
                    around.put(event_sheet(&row.event, &method).await?);
                    Ok(())
                })
            }),
        },
    );
    Ok(Sheet {
        title: if name.is_empty() { title } else { name },
        content: Box::new(table),
    })
}

fn columns_of(table: ListOf<Row>, has_kinds: bool) -> ListOf<Row> {
    let table = table
        .group(|row| row.part.to_string())
        .column(say!("Event"), |row| title_of(&row.event))
        .column_of("date", say!("Begins"), |row| {
            let Event { begin, end, .. } = &*row.event;
            begin.as_ref().or(end.as_ref()).map(|moment| moment.time)
        })
        .column(say!("Lasts"), |row| match length_of(&row.event) {
            Some(Length::Seconds(seconds)) => Cell::duration(seconds),
            Some(Length::Days(days)) => Cell::from(days),
            None => Cell::default(),
        })
        .column(say!("Place"), |row| row.event.place.clone())
        .column(say!("Repeats"), |row| {
            repeats(&row.event).into_iter().next().map(|(_, each)| each)
        });
    if has_kinds {
        table.column(say!("Kind"), |row| row.event.kind.name())
    } else {
        table
    }
}

fn title_of(event: &Event) -> String {
    if event.title.is_empty() {
        say!("No title")
    } else {
        event.title.clone()
    }
}

async fn event_sheet(event: &Event, method: &str) -> Done<Sheet> {
    let text = text_on(&Text::alone(text_of(event)), &[]).await?;
    let unsure = event.begin.as_ref().filter(|begin| !begin.is_sure);
    let unsure = unsure.map(|begin| {
        let zone = &begin.zone;
        ui::note(say!(
            "The time zone “{zone}” isn't known here, so the times are shown as they are there",
            zone = zone
        ))
    });
    let facts = facts_of(event).into_iter().filter(|(_, value)| !value.is_empty());
    let mut content = vec![
        (method == "CANCEL")
            .then(|| ui::note_in(say!("It is canceled"), "warn"))
            .into(),
        (method == "REPLY")
            .then(|| ui::note(say!("It is an answer to an invitation")))
            .into(),
        unsure.into(),
        ui::facts(facts.map(|(name, value)| (name, Cell::from(value))).collect()),
        (!event.guests.is_empty()).then(|| guests_in(&event.guests)).into(),
    ];
    content.extend(text);
    Ok(Sheet::still(title_of(event), content))
}

fn facts_of(event: &Event) -> Vec<(String, String)> {
    /// How many days are named one by one.
    const FEW_DAYS: usize = 10;
    let some = |moments: &[Moment]| format::list(moments.iter().take(FEW_DAYS).map(moment_in_words));
    let due = event.end.as_ref().filter(|_| event.begin.is_none());
    let mut facts = vec![
        (
            say!("Kind"),
            if event.kind == Kind::Event {
                String::new()
            } else {
                event.kind.name()
            },
        ),
        (say!("When"), span_in_words(event)),
        (say!("Due"), due.map(moment_in_words).unwrap_or_default()),
        (say!("There"), span_there(event)),
        (say!("Place"), event.place.clone()),
    ];
    facts.extend(repeats(event));
    facts.extend([
        (say!("Not on"), some(&event.without)),
        (say!("Also on"), some(&event.also)),
        (
            say!("In place of"),
            event.instead_of.as_ref().map(moment_in_words).unwrap_or_default(),
        ),
        (
            say!("Organizer"),
            event.organizer.as_ref().map(Person::in_full).unwrap_or_default(),
        ),
        (say!("Status"), event.status.clone()),
        (say!("Groups"), event.groups.clone()),
    ]);
    facts
}

fn repeats(event: &Event) -> Vec<(String, String)> {
    let begin = event.begin.as_ref().and_then(|begin| DayTime::of(begin.clock));
    event
        .rule
        .as_ref()
        .map(|rule| in_words(rule, begin.as_ref()))
        .unwrap_or_default()
}

fn guests_in(guests: &[Guest]) -> Block {
    ui::table(guests.to_vec())
        .id("guests")
        .column(say!("Guest"), |guest| guest.person.in_short().to_owned())
        .column(say!("Answer"), |guest| guest.answer.clone())
        .column(say!("Address"), |guest| guest.person.address.clone())
        .into()
}
