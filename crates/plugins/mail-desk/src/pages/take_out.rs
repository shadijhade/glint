//! Takes messages out of a list, as files of their own.

use super::batch::{Failures, Folder};
use crate::boxes::entries::Entry;
use crate::mail::files::put;
use crate::mail::name::{USUAL, name_by};
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::files::{Item, Place, Writes, temporary_folder};
use glint_plugin::say;
use glint_plugin::serve::Stay;
use std::rc::Rc;

/// Saves the messages in a new folder at this place.
pub async fn save_entries(entries: &[Rc<Entry>], place: Place, failures: &Failures, stay: &Stay) -> Done {
    let (folder, mut count) = (Folder::at(place), 0);
    for (done, entry) in entries.iter().enumerate() {
        let far = (nearest_f64(done), nearest_f64(entries.len()));
        stay.progress(Some(far), Some(&entry.summary.subject)).await?;
        let Some(bytes) = failures.tried(entry.what(), entry.bytes()).await? else {
            continue;
        };
        let into = folder.get().await?;
        if failures
            .tried(entry.what(), write(&bytes, entry, &into))
            .await?
            .is_some()
        {
            count += 1;
        }
    }
    if count > 0 {
        let folder = folder.get().await?;
        stay.notify(&say!(
            "{n} messages are saved in “{folder}”",
            n = count,
            folder = &folder.name
        ));
    }
    Ok(())
}

/// Opens the messages in the program that Windows has for them.
pub async fn open_entries(entries: &[Rc<Entry>], stay: &Stay) -> Done {
    for entry in entries {
        let path = if entry.at.is_none() {
            entry.item.path.clone()
        } else {
            let bytes = entry.bytes().await?;
            write(&bytes, entry, &temporary_folder().await?).await?.path
        };
        stay.open(&path).await?;
    }
    Ok(())
}

async fn write(bytes: &[u8], entry: &Entry, folder: &Item) -> Done<Item> {
    let ending = if entry.at.is_none() {
        format!(".{}", entry.item.kind())
    } else {
        ".eml".to_owned()
    };
    let writes = Writes {
        modified: entry.summary.sent,
        ..Writes::default()
    };
    put(&folder.inside(&name_by(USUAL, &entry.summary, &ending)), bytes, writes).await
}
