//! The messages in files and mailboxes, as many as there are: what a list says of them, and where they stand.

use super::frame::{FROM, from_box};
use super::scan::{BLOCK, MOST_BORDERS, scan_block};
use crate::bytes::{Shared, part, stands_at};
use crate::mail::count::{Count, count_behind};
use crate::mail::glimpse::glimpse_of;
use crate::mail::head::head_in;
use crate::mail::message::Message;
use crate::mail::open::{message_in, open_message};
use crate::mail::summary::{Summary, summary_in};
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::say;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

/// A message in a list.
#[derive(Debug)]
pub struct Entry {
    /// The file that it is, or the mailbox that it is in.
    pub item: Rc<Item>,
    /// Where it begins in the mailbox. It is missing for a file of its own.
    pub at: Option<usize>,
    /// How many bytes it has.
    pub size: usize,
    /// What is in it besides its text.
    pub count: Count,
    /// What a list says of it.
    pub summary: Summary,
}

/// The entries of a list, which grows while somebody looks at it.
pub type Entries = RefCell<Vec<Rc<Entry>>>;

/// What something is called that went wrong: a file, or a message in a mailbox by its subject.
#[derive(Debug, Clone)]
pub enum What {
    /// A file.
    File(Rc<Item>),
    /// Something else, by its name.
    Name(Rc<str>),
}

fn no_message() -> Fault {
    Fault::said(say!("There is no message in it"))
}

impl Entry {
    /// The entry of a file that is a message.
    pub async fn of(item: &Rc<Item>) -> Done<Self> {
        let glimpse = glimpse_of(item).await?.ok_or_else(no_message)?;
        Ok(Self {
            item: Rc::clone(item),
            at: None,
            size: saturating_usize(item.size),
            count: glimpse.count().await?,
            summary: glimpse.summary,
        })
    }

    /// The message itself.
    pub async fn open(&self) -> Done<Message> {
        if self.at.is_none() {
            open_message(&self.item).await
        } else {
            message_in(&self.bytes().await?, "").await
        }
    }

    /// What to call it where something is wrong with it.
    #[must_use]
    pub fn what(&self) -> What {
        if self.at.is_none() {
            What::File(Rc::clone(&self.item))
        } else {
            What::Name(Rc::clone(&self.summary.subject))
        }
    }

    /// The message as the bytes of a file.
    pub async fn bytes(&self) -> Done<Shared> {
        let Some(at) = self.at else {
            return self.item.bytes().await.map(Shared::from);
        };
        let bytes = self
            .item
            .bytes_from(at as u64, Some((self.size + FROM.len()) as u64))
            .await?;
        let message = from_box(part(&bytes, 0, self.size));
        // If a program changed the mailbox since it was read, a part of another message can be there, or all of one.
        let is_end = bytes.len() == self.size || stands_at(&bytes, FROM, self.size);
        let now = summary_in(&head_in(&message).0);
        let own = &self.summary;
        let is_same = now.sent.map(f64::to_bits) == own.sent.map(f64::to_bits)
            && now.subject == own.subject
            && now.address == own.address;
        if stands_at(&bytes, FROM, 0) && is_end && is_same {
            Ok(message.into())
        } else {
            Err(no_message())
        }
    }
}

/// The most messages that are kept. Each of them takes 200 to 300 bytes.
pub const MOST_ENTRIES: usize = 500_000;

/// Adds the messages of a mailbox to the `entries`, from the last one to the first: programs write new messages at the end,
/// and those are wanted most. `watch` hears again and again how many bytes are done.
pub async fn add_box(item: &Rc<Item>, entries: &Entries, watch: impl AsyncFn(usize) -> Done) -> Done {
    // Its mailboxes have the same type as others, and nothing else in common with them.
    let start = item.bytes_from(0, Some(4)).await?;
    if start == b"JMF6" || start == b"JMF9" {
        return Err(Fault::said(say!(
            "It is a mailbox of Outlook Express, which only that program can read"
        )));
    }
    let mut known = Known::default();
    let first = entries.borrow().len();
    let whole = saturating_usize(item.size);
    // Where the message ends that is looked for, and which of its borders were found in the blocks behind.
    let (mut end, mut rest, mut to) = (whole, Vec::new(), whole);
    while to > 0 && entries.borrow().len() < MOST_ENTRIES {
        let from = to.saturating_sub(BLOCK);
        let scanned = scan_block(item, from, to).await?;
        for found in scanned.messages.into_iter().rev() {
            let mut entries = entries.borrow_mut();
            if let Some(end_of_text) = found.end.filter(|text| *text > nearest_f64(end)) {
                end = take_inner(&mut entries, first, whole, end_of_text).unwrap_or(end);
            }
            entries.push(Rc::new(Entry {
                item: Rc::clone(item),
                at: Some(found.at),
                size: end.saturating_sub(found.at),
                count: count_behind(found.borders.iter().chain(&rest)),
                summary: known.share(found.summary),
            }));
            end = found.at;
            rest.clear();
        }
        let mut before = scanned.before;
        before.append(&mut rest);
        before.truncate(MOST_BORDERS);
        rest = before;
        watch(whole - from).await?;
        to = from;
    }
    Ok(())
}

/// Not all programs mark a line in a text that begins with "From ". Where the head says that the text goes on up to
/// `end_of_text`, and it really ends there, no message begins before that. Those that were found are taken out again, and
/// the end of the text is there. The entries of the mailbox begin at `first`, with its last message.
fn take_inner(entries: &mut Vec<Rc<Entry>>, first: usize, whole: usize, end_of_text: f64) -> Option<usize> {
    let begin_of = |entry: &Rc<Entry>| entry.at.unwrap_or(0);
    let own = entries.get(first..).unwrap_or_default();
    // There can be very many of them.
    let kept = first + own.partition_point(|entry| nearest_f64(begin_of(entry)) >= end_of_text);
    let next = if kept > first {
        entries.get(kept - 1).map(begin_of)?
    } else {
        whole
    };
    // Between two messages there are the end of a line, which some programs don't count, and an empty one.
    let between = nearest_f64(next) - end_of_text;
    (0.0..=4.0).contains(&between).then(|| {
        entries.truncate(kept);
        next
    })
}

/// The texts that were there already, so that a sender is in memory once and not for each message.
#[derive(Default)]
struct Known(HashSet<Rc<str>>);

impl Known {
    fn one(&mut self, text: Rc<str>) -> Rc<str> {
        if let Some(known) = self.0.get(&text) {
            return Rc::clone(known);
        }
        self.0.insert(Rc::clone(&text));
        text
    }

    fn share(&mut self, summary: Summary) -> Summary {
        Summary {
            from: self.one(summary.from),
            to: self.one(summary.to),
            address: self.one(summary.address),
            labels: self.one(summary.labels),
            ..summary
        }
    }
}
