//! Opens a message, whatever kind of file has it.

use super::files::is_of_type;
use super::message::{Attachment, Message};
use super::mime::{read_message, read_signed};
use crate::bytes::source::Source;
use crate::bytes::{Shared, characters, next_line, part};
use crate::outlook::compound::is_compound;
use crate::outlook::message::message_from;
use crate::outlook::msg::open_msg;
use crate::outlook::tnef::read_tnef;
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::Item;
use glint_plugin::letters::is_space;
use glint_plugin::say;

/// The message that a file is.
pub async fn open_message(item: &Item) -> Done<Message> {
    // Outlook's files are read in parts, as their attachments aren't needed yet.
    if is_compound(&item.bytes_from(0, Some(8)).await?) {
        return message_from(&open_msg(Source::of(item)).await?, 0).await;
    }
    message_in(&item.bytes().await?.into(), &item.name).await
}

/// The message that the bytes of a file with this `name` are.
pub async fn message_in(bytes: &Shared, name: &str) -> Done<Message> {
    if is_compound(bytes) {
        return message_from(&open_msg(Source::Bytes(bytes.clone())).await?, 0).await;
    }
    if let Some(message) = read_tnef(bytes, 0).await? {
        return Ok(message);
    }
    if is_of_type(name, &["p7m"])
        && let Some(message) = read_signed(bytes, name).await?
    {
        return Ok(message);
    }
    let message = read_message(&without_frame(bytes), 0).await?;
    if message.head.fields.is_empty() {
        return Err(Fault::said(say!("There is no message in it")));
    }
    Ok(message)
}

/// The message without what some programs write around it. Apple Mail has the length of the message in a line before it,
/// and what it knows about it behind. Others begin it as in a mailbox, with a line "From ".
#[must_use]
pub fn without_frame(bytes: &Shared) -> Shared {
    const START: usize = 200;
    // An editor can have put a sign before all that says that it is UTF-8.
    let begin = if bytes.starts_with(b"\xef\xbb\xbf") { 3 } else { 0 };
    let next = next_line(bytes, begin);
    let first = characters(part(bytes, begin, next.min(START)));
    let digits = first.trim_end_matches(is_space);
    if (1..=12).contains(&digits.len())
        && digits.bytes().all(|digit| digit.is_ascii_digit())
        && let Ok(length) = digits.parse::<usize>()
    {
        return bytes.part(next, next + length);
    }
    bytes.rest(if first.starts_with("From ") { next } else { begin })
}

/// Whether an attachment is a message that can be opened.
#[must_use]
pub fn has_message(file: &Attachment) -> bool {
    let is_named = is_of_type(&file.name, &["eml", "msg", "oft", "p7m"]);
    file.is_message() || is_named || file.kind == "application/vnd.ms-outlook"
}

/// Opens it.
pub async fn message_of(file: &Attachment) -> Done<Message> {
    if file.is_message() {
        file.message().await
    } else {
        message_in(&file.bytes().await?, &file.name).await
    }
}
