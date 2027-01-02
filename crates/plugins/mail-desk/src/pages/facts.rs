//! The facts of a message: who wrote it to whom, and when.

use crate::mail::check::Check;
use crate::mail::dates::Sent;
use crate::mail::envelope::Envelope;
use crate::mail::message::Message;
use crate::mail::people::Person;
use glint_plugin::format::{self, Clock};
use glint_plugin::js;
use glint_plugin::page::{Block, Cell, ui};
use glint_plugin::say;

/// How many people are named one by one.
const FEW: usize = 3;

/// What there is to say of a message before its text.
#[must_use]
pub fn facts_of(message: &Message, check: Option<&Check>) -> Block {
    let Envelope {
        from,
        sender,
        reply_to,
        to,
        cc,
        bcc,
        sent,
        ..
    } = &message.envelope;
    let is_sender = |person: &&Person| {
        from.iter()
            .any(|one| one.address.to_lowercase() == person.address.to_lowercase())
    };
    let answers: Vec<Person> = reply_to.iter().filter(|person| !is_sender(person)).cloned().collect();
    let writers: Vec<String> = from.iter().take(FEW).map(Person::in_full).collect();
    let text = |text: String| {
        if text.is_empty() {
            Cell::default()
        } else {
            Cell::from(text)
        }
    };
    let mut facts = vec![(say!("Kind"), text(message.kind.clone().unwrap_or_default()))];
    facts.extend(
        message
            .facts
            .iter()
            .map(|(name, value)| (name.clone(), text(value.clone()))),
    );
    facts.extend([
        (say!("From"), text(writers.join(", "))),
        (
            say!("Sent by"),
            text(sender.as_ref().map(Person::in_full).unwrap_or_default()),
        ),
        (say!("To"), text(some_of(to))),
        (say!("Copies"), text(some_of(cc))),
        (say!("Hidden copies"), text(some_of(bcc))),
        (say!("Sent"), sent.map(|sent| Cell::date(sent.time)).into()),
        (say!("Sender's time"), sent.and_then(clock_of).into()),
        (say!("Answers go to"), text(some_of(&answers))),
        (
            say!("Checked"),
            check.filter(|check| check.has_passed).map(Check::in_words).into(),
        ),
    ]);
    ui::facts(facts)
}

/// Whether [`facts_of`] names only some of those who got the message.
#[must_use]
pub fn are_many(message: &Message) -> bool {
    let Envelope { to, cc, bcc, .. } = &message.envelope;
    [to, cc, bcc].iter().any(|people| people.len() > FEW)
}

fn some_of(people: &[Person]) -> String {
    let names = people
        .iter()
        .take(FEW)
        .map(Person::in_short)
        .collect::<Vec<_>>()
        .join(", ");
    if people.len() > FEW {
        say!("{names} and {n} more", names = names, n = people.len() - FEW)
    } else {
        names
    }
}

/// What the sender's clock showed, if it isn't what the person's own one did.
fn clock_of(sent: Sent) -> Option<String> {
    let (time, offset) = (sent.time, sent.offset?);
    let ahead = f64::from(offset) * 60_000.0;
    if (ahead - format::ahead_at(time)).abs() < 1.0 {
        return None;
    }
    let (minutes, sign) = (offset.abs(), if offset < 0 { '\u{2212}' } else { '+' });
    let rest = if minutes % 60 > 0 {
        format!(":{:02}", minutes % 60)
    } else {
        String::new()
    };
    let clock = format::date_in_utc(time + ahead, Clock::Minutes);
    Some(format!(
        "{clock} (UTC{sign}{}{rest})",
        js::text(f64::from(minutes / 60))
    ))
}

/// Everybody who has to do with a message, each with what that is.
#[must_use]
pub fn everybody_in(message: &Message) -> Block {
    let Envelope { from, to, cc, bcc, .. } = &message.envelope;
    let roles = [
        (say!("From"), from),
        (say!("To"), to),
        (say!("Copy"), cc),
        (say!("Hidden copy"), bcc),
    ];
    let all = roles
        .into_iter()
        .flat_map(|(role, people)| people.iter().map(move |person| (role.clone(), person.clone())));
    ui::table(all.collect::<Vec<(String, Person)>>())
        .id("people")
        .column(say!("Name"), |(_, person)| person.name.clone())
        .column(say!("Address"), |(_, person)| person.address.clone())
        .column(say!("Role"), |(role, _)| role.clone())
        .into()
}
