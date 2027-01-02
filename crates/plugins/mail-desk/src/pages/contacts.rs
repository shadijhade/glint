//! The page of a file with contacts: one of them with all that is known, or many as a table.

use super::reader::{Around, Sheet};
use super::rows::{Searched, searched_rows};
use super::text::text_on;
use crate::bytes::Shared;
use crate::cards::contacts::{Contact, Fact, contacts_in, picture_in};
use crate::cards::days::{day_time_in, own_moment};
use crate::cards::kinds::Kind;
use crate::mail::text::Text;
use crate::text::plain::read_plain;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::format::{self, Clock};
use glint_plugin::page::{Block, Cell, ListOf, ui};
use glint_plugin::picture::Picture;
use glint_plugin::say;
use std::rc::Rc;

/// The page of the contacts in the bytes.
pub async fn contacts_sheet(bytes: &Shared, title: String, around: &Around) -> Done<Sheet> {
    let contacts: Vec<Rc<Contact>> = contacts_in(bytes).into_iter().map(Rc::new).collect();
    match contacts.as_slice() {
        [] => return Err(Fault::said(say!("There are no contacts in it"))),
        [contact] => return contact_sheet(contact).await,
        _ => {}
    }
    let first_of = |contact: &Contact, is: fn(Kind) -> bool| {
        let fact = contact.facts.iter().find(|fact| is(fact.kind));
        fact.map(|fact| fact.value.clone())
    };
    let columns = move |table: ListOf<Rc<Contact>>| {
        table
            .column(say!("Name"), |contact| contact.name.clone())
            .column(say!("Phone"), |contact| first_of(contact, Kind::is_phone))
            .column(say!("Mail"), |contact| first_of(contact, Kind::is_mail))
            .column(say!("Company"), |contact| {
                first_of(contact, |kind| kind == Kind::Company)
            })
    };
    let around = around.clone();
    let table = searched_rows(
        contacts,
        Searched {
            columns: Box::new(columns),
            texts_of: |contact| {
                let facts = contact.facts.iter().map(|fact| fact.value.as_str());
                [contact.name.as_str(), &contact.note]
                    .into_iter()
                    .chain(facts)
                    .collect()
            },
            open: Rc::new(move |contact| {
                let around = around.clone();
                Box::pin(async move {
                    around.put(contact_sheet(&contact).await?);
                    Ok(())
                })
            }),
        },
    );
    Ok(Sheet {
        title,
        content: Box::new(table),
    })
}

async fn contact_sheet(contact: &Contact) -> Done<Sheet> {
    /// How large the picture of somebody is at most, in pixels.
    const LARGEST: f64 = 240.0;
    let text = text_on(&Text::alone(read_plain(&contact.note)), &[]).await?;
    let picture =
        picture_in(contact).map(|bytes| ui::picture(Picture::of_bytes(bytes).fit(LARGEST, LARGEST), &contact.name));
    let facts = contact.facts.iter().map(|fact| {
        let name = if fact.label.is_empty() {
            fact.kind.name()
        } else {
            fact.label.clone()
        };
        (name, Cell::from(value_of(fact)))
    });
    let mut content: Vec<Block> = vec![picture.into(), ui::facts(facts.collect())];
    content.extend(text);
    Ok(Sheet::still(contact.name.clone(), content))
}

/// Days are written as the person writes them.
fn value_of(fact: &Fact) -> String {
    let shown = if fact.kind.is_day() {
        day_time_in(&fact.value)
    } else {
        None
    };
    let day = shown.filter(|shown| shown.year.is_some_and(|year| year != 0));
    day.map_or_else(
        || fact.value.clone(),
        |mut day| {
            day.time = None;
            format::date(own_moment(day.clock()), Clock::None)
        },
    )
}
