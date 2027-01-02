//! Finds what is attached to the messages in files and folders, and saves some of it.

use super::batch::{AT_ONCE, Failures, Folder};
use super::find::{at_once, gather};
use crate::boxes::entries::{Entries, Entry, What};
use crate::bytes::Shared;
use crate::mail::files::{is_program, name_of, write};
use crate::mail::message::Message;
use crate::mail::name::{USUAL, name_by};
use glint_num::nearest_f64;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::say;
use glint_plugin::serve::Stay;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::rc::Rc;

/// A file in one of the messages. What is in it is only read when it is saved.
pub struct Attached {
    /// The message.
    pub entry: Rc<Entry>,
    /// Which one of the files in its message it is.
    number: usize,
    /// What it is called.
    pub name: String,
    /// How many bytes it has, or nearly so many.
    pub size: f64,
    /// Whether it is a picture of the text, as the logo below a signature.
    pub is_in_text: bool,
    /// Whether it does something on the PC as soon as somebody opens it.
    pub is_program: bool,
}

/// Gives all files in the messages of the `items` to `add`, those of each message at once.
pub async fn find_attached(
    items: &[Item],
    add: impl Fn(Vec<Rc<Attached>>) -> Done,
    failures: &Failures,
    stay: &Stay,
) -> Done {
    let entries = Entries::default();
    let watch = async || {
        let count = say!("{n} messages", n = entries.borrow().len());
        stay.progress(None, Some(&count)).await
    };
    gather(items, &entries, failures, watch).await?;
    let mut wanted = entries.into_inner();
    wanted.retain(|entry| entry.count.files + entry.count.pictures > 0);
    let all = nearest_f64(wanted.len());
    let wanted: Vec<(usize, Rc<Entry>)> = wanted.into_iter().enumerate().collect();
    for some in wanted.chunks(AT_ONCE) {
        let read = async |(done, entry): &(usize, Rc<Entry>)| {
            stay.progress(Some((nearest_f64(*done), all)), Some(&entry.summary.subject))
                .await?;
            failures.tried(entry.what(), files_in(entry)).await
        };
        for files in at_once(some, read).await {
            if let Some(files) = files? {
                add(files)?;
            }
        }
    }
    Ok(())
}

async fn files_in(entry: &Rc<Entry>) -> Done<Vec<Rc<Attached>>> {
    let message = entry.open().await?;
    // Not more than this is kept, as each file holds all of its message.
    let files = message.attachments.iter().enumerate().map(|(number, file)| {
        Rc::new(Attached {
            entry: Rc::clone(entry),
            number,
            name: name_of(file),
            size: file.size,
            is_in_text: file.is_in_text,
            is_program: is_program(file),
        })
    });
    Ok(files.collect())
}

/// What came of it.
#[derive(Default)]
pub struct Saved {
    /// The files that are saved.
    pub saved: Vec<Rc<Attached>>,
    /// Those that are the same as others in their folder, and so aren't.
    pub twice: Vec<Rc<Attached>>,
}

/// Saves the `files` in the `folder`, or those of each message in a folder of their own there. What is the same in one
/// folder is saved once.
pub async fn save_attached(
    files: &[Rc<Attached>],
    folder: &Folder,
    has_folders: bool,
    failures: &Failures,
    stay: &Stay,
) -> Done<Saved> {
    // Those of one message stand where its first one does.
    let mut of_messages: Vec<(Rc<Entry>, Vec<Rc<Attached>>)> = Vec::new();
    for file in files {
        match of_messages
            .iter_mut()
            .rev()
            .find(|(entry, _)| Rc::ptr_eq(entry, &file.entry))
        {
            Some((_, own)) => own.push(Rc::clone(file)),
            None => of_messages.push((Rc::clone(&file.entry), vec![Rc::clone(file)])),
        }
    }
    let (mut came, mut done) = (Saved::default(), 0);
    // The sums of the files that are in the folder.
    let mut there: HashSet<Vec<u8>> = HashSet::new();
    for (entry, wanted) in of_messages {
        let mut own = None;
        if has_folders {
            there.clear();
        }
        let message = failures.tried(entry.what(), entry.open()).await?;
        for file in wanted {
            let name = &file.name;
            stay.progress(Some((nearest_f64(done), nearest_f64(files.len()))), Some(name))
                .await?;
            done += 1;
            let Some(message) = &message else { continue };
            let what = || What::Name(name.as_str().into());
            let Some(bytes) = failures.tried(what(), content_of(message, &file)).await? else {
                continue;
            };
            let sum = Sha256::digest(&*bytes).to_vec();
            if there.contains(&sum) {
                came.twice.push(file);
                continue;
            }
            let place_of = async || {
                if !has_folders {
                    return Ok(folder.get().await?.inside(name));
                }
                if own.is_none() {
                    let place = folder.get().await?.inside(&name_by(USUAL, &entry.summary, ""));
                    own = Some(place.make_folder().await?);
                }
                own.as_ref()
                    .map(|own| own.inside(name))
                    .ok_or_else(|| Fault::broken("There is no folder"))
            };
            if failures
                .tried(what(), write(&bytes, name, place_of, entry.summary.sent))
                .await?
                .is_some()
            {
                there.insert(sum);
                came.saved.push(file);
            }
        }
    }
    Ok(came)
}

/// What is in the file. If somebody changed its message since it was found, another one can have its place there.
async fn content_of(message: &Message, wanted: &Attached) -> Done<Shared> {
    let file = message.attachments.get(wanted.number);
    let is_it = |file: &&crate::mail::message::Attachment| {
        name_of(file) == wanted.name && file.size.total_cmp(&wanted.size).is_eq()
    };
    match file.filter(is_it) {
        Some(file) => file.bytes().await,
        None => Err(Fault::said(say!("It is missing in the message"))),
    }
}
