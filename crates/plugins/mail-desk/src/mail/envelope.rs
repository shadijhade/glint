//! What stands first in the head of a message: who wrote it to whom, when, and about what.

use super::dates::{Sent, moment_in};
use super::encoded::decoded;
use super::head::Head;
use super::people::{Person, people_in};
use crate::bytes::names::visible;

/// Who wrote a message to whom, when, and about what.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Envelope {
    /// What it is about.
    pub subject: String,
    /// Who wrote it.
    pub from: Vec<Person>,
    /// Who sent it for them, if that was somebody else.
    pub sender: Option<Person>,
    /// Whom an answer goes to, where the message says so.
    pub reply_to: Vec<Person>,
    /// Whom it is to.
    pub to: Vec<Person>,
    /// Who gets a copy.
    pub cc: Vec<Person>,
    /// Who gets one that the others don't see.
    pub bcc: Vec<Person>,
    /// When it was sent.
    pub sent: Option<Sent>,
}

/// What a head says of that.
#[must_use]
pub fn envelope_in(head: &Head) -> Envelope {
    let all = |name: &str| head.values_of(name).flat_map(people_in).collect::<Vec<Person>>();
    let from = writers_in(head);
    let sender = all("Sender").into_iter().next();
    Envelope {
        subject: subject_in(head),
        sender: sender.filter(|sender| !from.iter().any(|one| one.address == sender.address)),
        from,
        reply_to: all("Reply-To"),
        to: all("To"),
        cc: all("Cc"),
        bcc: all("Bcc"),
        sent: moment_of(head),
    }
}

/// What the message is about.
#[must_use]
pub fn subject_in(head: &Head) -> String {
    visible(&decoded(head.value_of("Subject").unwrap_or_default()))
}

/// Who wrote it, or else who sent it.
#[must_use]
pub fn writers_in(head: &Head) -> Vec<Person> {
    let fields = ["From", "Sender", "Return-Path"].into_iter();
    let mut fields = fields.map(|name| people_in(head.value_of(name).unwrap_or_default()));
    fields.find(|people| !people.is_empty()).unwrap_or_default()
}

/// When it was sent, or else when the last server got it.
#[must_use]
pub fn moment_of(head: &Head) -> Option<Sent> {
    let received = head.value_of("Received").unwrap_or_default();
    moment_in(head.value_of("Date").unwrap_or_default())
        .or_else(|| moment_in(received.rsplit(';').next().unwrap_or_default()))
}
