//! What can be known of a message without reading all of it, for the columns and for folders with thousands of files.

use super::count::{Border, Count, border_of, count_behind};
use super::head::{Head, head_in};
use super::message::Message;
use super::open::{open_message, without_frame};
use super::summary::{Summary, names_of, summary_in};
use crate::boxes::scan::{BLOCK, MOST_BORDERS, scan_block};
use crate::bytes::Shared;
use crate::bytes::source::Source;
use crate::outlook::compound::is_compound;
use crate::outlook::message::{count_in as count_kept, glimpse_in};
use crate::outlook::msg::open_msg;
use crate::outlook::properties::Kept;
use crate::outlook::tnef::is_tnef;
use glint_num::{nearest_f64, saturating_usize};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use std::rc::Rc;

/// What is known of a message at a glance.
pub struct Glimpse {
    /// What a list says of it.
    pub summary: Summary,
    /// How its files are counted.
    pub counting: Counting,
}

/// How the files in a message are counted. For most of them, more of the message has to be read for that.
pub enum Counting {
    /// They are counted already.
    Done(Count),
    /// By the heads of its parts.
    ByHeads(Item, Head),
    /// By what Outlook knows of them.
    Kept(Rc<Kept>),
}

impl Glimpse {
    /// How many files are in the message.
    pub async fn count(&self) -> Done<Count> {
        match &self.counting {
            Counting::Done(count) => Ok(*count),
            Counting::ByHeads(item, head) => count_in(item, head).await,
            Counting::Kept(kept) => count_kept(kept).await,
        }
    }

    /// What there is to know of a message that had to be read as a whole.
    fn of(message: Message) -> Self {
        let Message {
            envelope, attachments, ..
        } = message;
        let pictures = attachments.iter().filter(|file| file.is_in_text).count();
        let summary = Summary {
            from: names_of(&envelope.from).into(),
            to: names_of(&envelope.to).into(),
            address: envelope.from.first().map_or("", |first| &first.address).into(),
            sent: envelope.sent.map(|sent| sent.time),
            subject: envelope.subject.into(),
            labels: "".into(),
        };
        let count = Count {
            files: attachments.len() - pictures,
            pictures,
        };
        Self {
            summary,
            counting: Counting::Done(count),
        }
    }
}

/// Nearly all heads are shorter than the first of these, and none is longer than the second.
const START: u64 = 1 << 15;
const LONGEST: u64 = 1 << 20;

/// What there is to see of a file at a glance. It is nothing for a file that is no message.
pub async fn glimpse_of(item: &Item) -> Done<Option<Glimpse>> {
    let start: Shared = item.bytes_from(0, Some(START)).await?.into();
    if is_compound(&start) {
        let kept = open_msg(Source::of(item)).await?;
        return glimpse_in(kept).await.map(Some);
    }
    if is_tnef(&start) || item.kind() == "p7m" {
        return Ok(Some(Glimpse::of(open_message(item).await?)));
    }
    let message = without_frame(&start);
    let (mut head, body) = head_in(&message);
    if body == message.len() && item.size > nearest_f64(START) {
        let more: Shared = item.bytes_from(0, Some(LONGEST)).await?.into();
        head = head_in(&without_frame(&more)).0;
    }
    Ok((!head.fields.is_empty()).then(|| Glimpse {
        summary: summary_in(&head),
        counting: Counting::ByHeads(item.clone(), head),
    }))
}

async fn count_in(item: &Item, head: &Head) -> Done<Count> {
    let mut borders: Vec<Border> = vec![border_of(head, "")];
    let (mut from, size) = (0, saturating_usize(item.size));
    while from < size && borders.len() < MOST_BORDERS {
        let scanned = scan_block(item, from, (from + BLOCK).min(size)).await?;
        borders.extend(scanned.before);
        // What would be the head of another message in a mailbox belongs to the text here.
        borders.extend(
            scanned
                .messages
                .into_iter()
                .flat_map(|found| found.borders.into_iter().skip(1)),
        );
        from += BLOCK;
    }
    Ok(count_behind(&borders))
}
