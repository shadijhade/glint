//! "Look through mail…": all messages in the chosen files and folders as one list.

use super::batch::{Failures, place_of, show_while};
use super::find::gather;
use super::list::{List, Listed};
use crate::boxes::entries::Entries;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::page::View;
use glint_plugin::say;
use glint_plugin::serve::Stay;
use std::rc::Rc;

/// Shows that list.
pub async fn look(stay: Stay) -> Done<Option<View>> {
    let first = stay.item()?;
    let has_others = stay.items.len() > 1;
    let listed = Listed {
        title: if has_others {
            say!("Mail")
        } else {
            first.stem().to_owned()
        },
        entries: Entries::default(),
        unread: Failures::default(),
        folder: place_of(&stay.items, &say!("Messages"))?,
        is_wide: true,
        is_from_many: first.is_folder || has_others,
    };
    let list = List::new(listed, &stay);
    let (shown, refreshed) = (Rc::clone(&list), Rc::clone(&list));
    let view: View = Rc::new(move || shown.page());
    show_while(
        &stay,
        Rc::clone(&view),
        move || refreshed.refresh(),
        async |watch| {
            let watch = async || {
                watch.found()?;
                let count = say!("{n} messages", n = list.of.entries.borrow().len());
                stay.progress(None, Some(&count)).await
            };
            gather(&stay.items, &list.of.entries, &list.of.unread, watch).await
        },
    )
    .await?;
    if list.of.entries.borrow().is_empty() && list.of.unread.is_empty() {
        return Err(Fault::said(say!("There is no mail in it")));
    }
    Ok(Some(view))
}
