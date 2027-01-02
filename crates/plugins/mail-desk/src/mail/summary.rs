//! What a list says of a message. For that its head is enough, and nothing else of it is read.

use super::encoded::decoded;
use super::envelope::{moment_of, subject_in, writers_in};
use super::head::Head;
use super::people::{Person, people_in};
use crate::bytes::names::visible;
use glint_plugin::letters::is_space;
use glint_plugin::{js, say};
use std::rc::Rc;

/// What a list says of a message. In a mailbox the same people write again and again, so each text can be in memory once.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    /// What it is about.
    pub subject: Rc<str>,
    /// Names, and addresses where there are none.
    pub from: Rc<str>,
    /// The same of those who got it.
    pub to: Rc<str>,
    /// That of the sender.
    pub address: Rc<str>,
    /// In milliseconds since 1970.
    pub sent: Option<f64>,
    /// What it was filed under.
    pub labels: Rc<str>,
}

/// What a head says of that.
#[must_use]
pub fn summary_in(head: &Head) -> Summary {
    let from = writers_in(head);
    Summary {
        subject: subject_in(head).into(),
        from: names_of(&from).into(),
        to: names_of(&people_in(head.value_of("To").unwrap_or_default())).into(),
        address: from.first().map_or("", |first| &first.address).into(),
        sent: moment_of(head).map(|sent| sent.time),
        labels: labels_in(head).into(),
    }
}

/// What people are called, if there aren't too many of them.
#[must_use]
pub fn names_of(people: &[Person]) -> String {
    /// How many people a list names.
    const MOST: usize = 10;
    let names: Vec<&str> = people.iter().take(MOST).map(Person::in_short).collect();
    let mut names = names.join(", ");
    if people.len() > MOST {
        names.push_str(" …");
    }
    names
}

/// Gmail writes its labels into the head, and Thunderbird what became of the message.
fn labels_in(head: &Head) -> String {
    /// With this bit, Thunderbird has deleted a message that is still in the file.
    const IS_DELETED: u32 = 8;
    let status = js::parse_hex(head.value_of("X-Mozilla-Status").unwrap_or("0"));
    if js::to_uint32(status) & IS_DELETED > 0 {
        return say!("Deleted");
    }
    let labels = visible(&decoded(head.value_of("X-Gmail-Labels").unwrap_or_default()));
    let (mut spaced, mut signs) = (String::with_capacity(labels.len()), labels.chars().peekable());
    while let Some(sign) = signs.next() {
        spaced.push(sign);
        if sign == ',' && signs.peek().is_some_and(|next| !is_space(*next)) {
            spaced.push(' ');
        }
    }
    spaced
}
