//! The previews of single messages, mailboxes, contacts and calendars.

use super::batch::{Failures, show_while};
use super::calendar::calendar_sheet;
use super::contacts::contacts_sheet;
use super::list::{List, Listed};
use super::message::message_sheet;
use super::reader::{Around, Sheet};
use crate::boxes::entries::{Entries, add_box};
use crate::mail::open::open_message;
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::page::{View, ui};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use std::rc::Rc;

/// A preview of what `sheet_of` makes of the file.
async fn preview_of(stay: Stay, sheet_of: impl AsyncFnOnce(&Around) -> Done<Sheet>) -> Done<Option<View>> {
    let around = Around::new(Rc::new(stay.item()?), stay, None);
    around.put(sheet_of(&around).await?);
    Ok(ui::view(move || {
        let (title, blocks) = around.top();
        ui::page(title, blocks)
    }))
}

/// The preview of a message.
pub async fn message(stay: Stay) -> Done<Option<View>> {
    preview_of(stay, async |around| {
        message_sheet(open_message(&around.item).await?, around, false).await
    })
    .await
}

/// The preview of contacts.
pub async fn contacts(stay: Stay) -> Done<Option<View>> {
    preview_of(stay, async |around| {
        let (item, bytes) = (&around.item, around.item.bytes().await?);
        contacts_sheet(&bytes.into(), item.stem().to_owned(), around).await
    })
    .await
}

/// The preview of a calendar.
pub async fn calendar(stay: Stay) -> Done<Option<View>> {
    preview_of(stay, async |around| {
        let (item, bytes) = (&around.item, around.item.bytes().await?);
        calendar_sheet(&bytes.into(), item.stem().to_owned(), around).await
    })
    .await
}

/// The preview of a mailbox: all messages in it, the last ones first, though there can be gigabytes of them.
pub async fn mailbox(stay: Stay) -> Done<Option<View>> {
    let item = Rc::new(stay.item()?);
    let listed = Listed {
        title: item.stem().to_owned(),
        entries: Entries::default(),
        unread: Failures::default(),
        folder: item.beside(item.stem())?,
        is_wide: false,
        is_from_many: false,
    };
    let list = List::new(listed, &stay);
    let (shown, refreshed) = (Rc::clone(&list), Rc::clone(&list));
    let view: View = Rc::new(move || shown.page());
    show_while(
        &stay,
        Rc::clone(&view),
        move || refreshed.refresh(),
        async |watch| {
            let watch = async |done: usize| {
                watch.found()?;
                let count = say!("{n} messages", n = list.of.entries.borrow().len());
                stay.progress(Some((nearest_f64(done), item.size)), Some(&count)).await
            };
            add_box(&item, &list.of.entries, watch).await
        },
    )
    .await?;
    if list.of.entries.borrow().is_empty() {
        return Err(Fault::said(say!("There are no messages in it")));
    }
    Ok(Some(view))
}
