//! Turns contacts and calendars into other kinds of files: tables, and contacts in one file or in single ones.

use super::{Made, is_contacts};
use crate::boxes::entries::What;
use crate::bytes::names::file_name;
use crate::cards::calendar::calendar_in;
use crate::cards::contacts::{Contact, contacts_in};
use crate::cards::table::{contacts_table, events_table};
use crate::pages::batch::Failures;
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Place};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use std::rc::Rc;

fn what(item: &Item) -> What {
    What::File(Rc::new(item.clone()))
}

/// Writes a table of all contacts, and one of all events.
pub(super) async fn to_tables(items: &[Item], failures: &Failures) -> Done<Made> {
    let contacts = contacts_of(items, failures).await?;
    let mut events = Vec::new();
    for item in items.iter().filter(|item| item.kind() == "ics") {
        let found = async {
            let found = calendar_in(&item.bytes().await?.into()).events;
            if found.is_empty() {
                Err(Fault::said(say!("There are no events in it")))
            } else {
                Ok(found)
            }
        };
        events.extend(failures.tried(what(item), found).await?.into_iter().flatten());
    }
    let mut made = Made::default();
    let tables = [
        (!contacts.is_empty()).then(|| (say!("Contacts"), contacts_table(&contacts))),
        (!events.is_empty()).then(|| (say!("Events"), events_table(&events))),
    ];
    for (name, table) in tables.into_iter().flatten() {
        made.last = Some(place_of(items, &name, "csv")?.write(table.as_bytes(), false).await?);
        made.count += 1;
    }
    Ok(made)
}

/// Writes each contact as a file of its own, into a folder beside the file that has them all.
pub(super) async fn to_single_contacts(items: &[Item], stay: &Stay, failures: &Failures) -> Done<Made> {
    let mut made = Made::default();
    for item in items.iter().filter(|item| is_contacts(item)) {
        let work = async {
            let contacts = contacts_from(item).await?;
            if contacts.len() < 2 {
                return Err(Fault::said(say!("There is only one contact in it")));
            }
            let folder = item.beside(item.stem())?.make_folder().await?;
            for (done, contact) in contacts.iter().enumerate() {
                let far = (nearest_f64(done), nearest_f64(contacts.len()));
                stay.progress(Some(far), Some(&contact.name)).await?;
                let name = file_name(&format!("{}.vcf", contact.name), &format!("{}.vcf", say!("Contact")));
                folder.inside(&name).write(&lines_of(contact), false).await?;
                made.count += 1;
                made.last = Some(folder.clone());
            }
            Ok(())
        };
        failures.tried(what(item), work).await?;
    }
    Ok(made)
}

/// Writes the contacts of all files into one.
pub(super) async fn to_one_file(items: &[Item], failures: &Failures) -> Done<Made> {
    let contacts = contacts_of(items, failures).await?;
    if contacts.is_empty() {
        return Ok(Made::default());
    }
    let all: Vec<u8> = contacts.iter().flat_map(lines_of).collect();
    Ok(Made {
        count: 1,
        last: Some(place_of(items, &say!("Contacts"), "vcf")?.write(&all, false).await?),
    })
}

async fn contacts_of(items: &[Item], failures: &Failures) -> Done<Vec<Contact>> {
    let mut contacts = Vec::new();
    for item in items.iter().filter(|item| is_contacts(item)) {
        contacts.extend(
            failures
                .tried(what(item), contacts_from(item))
                .await?
                .into_iter()
                .flatten(),
        );
    }
    Ok(contacts)
}

async fn contacts_from(item: &Item) -> Done<Vec<Contact>> {
    let contacts = contacts_in(&item.bytes().await?.into());
    if contacts.is_empty() {
        Err(Fault::said(say!("There are no contacts in it")))
    } else {
        Ok(contacts)
    }
}

/// What comes from one file is called like that.
fn place_of(items: &[Item], name: &str, kind: &str) -> Done<Place> {
    let first = items.first().ok_or_else(|| Fault::broken("This is for no file"))?;
    first.beside(&format!("{}.{kind}", if items.len() > 1 { name } else { first.stem() }))
}

/// The contact as it stands in its file. Behind the last one there, the end of the line can be missing.
fn lines_of(contact: &Contact) -> Vec<u8> {
    let mut lines = contact.bytes.to_vec();
    if !lines.ends_with(b"\n") {
        lines.extend_from_slice(b"\r\n");
    }
    lines
}
