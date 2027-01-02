//! Turns messages into other kinds of files: single ones, a mailbox, pages for the browser, or plain texts.

use super::Made;
use crate::boxes::entries::{Entries, Entry, MOST_ENTRIES, What};
use crate::boxes::frame::to_box;
use crate::mail::export::{as_page, as_text};
use crate::mail::files::{name_of, put};
use crate::mail::name::{USUAL, name_by};
use crate::mail::open::without_frame;
use crate::mail::write::write_message;
use crate::outlook::compound::is_compound;
use crate::pages::batch::Failures;
use crate::pages::find::gather;
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::{Item, Writes};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use std::collections::HashMap;
use std::rc::Rc;

/// What each message becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Message,
    Page,
    Text,
}

impl Kind {
    /// The type of such a file.
    const fn ending(self) -> &'static str {
        match self {
            Self::Message => "eml",
            Self::Page => "html",
            Self::Text => "txt",
        }
    }

    async fn content_of(self, entry: &Entry, failures: &Failures) -> Done<Vec<u8>> {
        match self {
            Self::Message => mime_of(entry, failures).await,
            Self::Page => Ok(as_page(&entry.open().await?).await?.into_bytes()),
            Self::Text => Ok(as_text(&entry.open().await?).into_bytes()),
        }
    }
}

/// Writes each message as a file of this kind: beside its old file, or for those of a mailbox into a folder.
pub(super) async fn to_files(kind: Kind, items: &[Item], stay: &Stay, failures: &Failures) -> Done<Made> {
    let mut wanted = entries_in(items, stay, failures).await?;
    wanted.retain(|entry| entry.at.is_some() || entry.item.kind() != kind.ending());
    let mut folders: HashMap<String, Item> = HashMap::new();
    let mut made = Made::default();
    for (done, entry) in wanted.iter().enumerate() {
        let far = (nearest_f64(done), nearest_f64(wanted.len()));
        stay.progress(Some(far), Some(&entry.summary.subject)).await?;
        let Some(data) = failures.tried(entry.what(), kind.content_of(entry, failures)).await? else {
            continue;
        };
        let item = &entry.item;
        let place = if entry.at.is_none() {
            item.beside(&format!("{}.{}", item.stem(), kind.ending()))?
        } else {
            if !folders.contains_key(&item.path) {
                let folder = item.beside(item.stem())?.make_folder().await?;
                folders.insert(item.path.clone(), folder);
            }
            let name = name_by(USUAL, &entry.summary, &format!(".{}", kind.ending()));
            folders
                .get(&item.path)
                .map_or_else(|| item.beside(&name), |folder| Ok(folder.inside(&name)))?
        };
        let writes = Writes {
            modified: entry.summary.sent,
            ..Writes::default()
        };
        if let Some(file) = failures.tried(entry.what(), put(&place, &data, writes)).await? {
            made = Made {
                count: made.count + 1,
                last: Some(folders.get(&item.path).cloned().unwrap_or(file)),
            };
        }
    }
    Ok(made)
}

/// Writes all messages into one mailbox.
pub(super) async fn to_mailbox(items: &[Item], stay: &Stay, failures: &Failures) -> Done<Made> {
    let mut entries = entries_in(items, stay, failures).await?;
    // Programs write new messages at the end.
    let sent = |entry: &Rc<Entry>| entry.summary.sent.unwrap_or(0.0);
    entries.sort_by(|one, other| sent(one).total_cmp(&sent(other)));
    let first = items.first().ok_or_else(|| Fault::broken("This is for no file"))?;
    let name = if items.len() > 1 {
        say!("Messages")
    } else {
        first.stem().to_owned()
    };
    let mut writing = first.beside(&format!("{name}.mbox"))?.begin(Writes::default()).await?;
    let mut is_empty = true;
    for (done, entry) in entries.iter().enumerate() {
        let far = (nearest_f64(done), nearest_f64(entries.len()));
        stay.progress(Some(far), Some(&entry.summary.subject)).await?;
        if let Some(bytes) = failures.tried(entry.what(), mime_of(entry, failures)).await? {
            writing.add(&to_box(&bytes, entry.summary.sent)).await?;
            is_empty = false;
        }
    }
    if is_empty {
        return Err(Fault::said(say!("None of the messages can be read")));
    }
    Ok(Made {
        count: 1,
        last: Some(writing.finish().await?),
    })
}

/// All messages in the `items`. A mailbox without any is one of the `failures`.
async fn entries_in(items: &[Item], stay: &Stay, failures: &Failures) -> Done<Vec<Rc<Entry>>> {
    let entries = Entries::default();
    let watch = async || {
        let count = say!("{n} messages", n = entries.borrow().len());
        stay.progress(None, Some(&count)).await
    };
    gather(items, &entries, failures, watch).await?;
    let entries = entries.into_inner();
    // With the most messages that are kept, there can be mailboxes that nobody looked into.
    if entries.len() < MOST_ENTRIES {
        for item in items {
            let is_known = entries.iter().any(|entry| entry.item.path == item.path) || failures.has(&item.path);
            if !is_known {
                failures.note(What::File(Rc::new(item.clone())), &say!("There are no messages in it"));
            }
        }
    }
    Ok(entries)
}

/// The message as it goes through the internet. What comes from Outlook is written anew, and all others are as they were.
async fn mime_of(entry: &Entry, failures: &Failures) -> Done<Vec<u8>> {
    if !is_compound(&entry.item.bytes_from(0, Some(8)).await?) {
        return Ok(without_frame(&entry.bytes().await?).to_vec());
    }
    let message = entry.open().await?;
    let mut missed = |file: &crate::mail::message::Attachment| {
        let problem = say!(
            "The new file is without “{name}”, which can't be read",
            name = name_of(file)
        );
        failures.note(entry.what(), &problem);
    };
    write_message(&message, &mut missed).await
}
