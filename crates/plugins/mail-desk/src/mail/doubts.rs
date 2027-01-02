//! What somebody should know before they trust a message: where it looks like something that it isn't, as fraud does.

use super::check::Check;
use super::files::is_program;
use super::message::Message;
use crate::text::blocks::{Block, spans_in};
use crate::text::hosts::{have_same_owner, mail_host_of};
use crate::text::links::misleading_in;
use glint_plugin::letters::is_space;
use glint_plugin::{js, say};

/// In sentences, the ones that say most first.
#[must_use]
pub fn doubts_about(message: &Message, text: &[Block], check: Option<&Check>) -> Vec<String> {
    /// The most sentences on one matter.
    const MOST: usize = 3;
    let failed = check.filter(|check| !check.has_passed).map(Check::in_words);
    let matters = [
        about_sender(message),
        failed.into_iter().collect(),
        about_answers(message),
        about_links(text),
        about_files(message),
    ];
    matters
        .into_iter()
        .flat_map(|sentences| sentences.into_iter().take(MOST))
        .collect()
}

fn about_sender(message: &Message) -> Vec<String> {
    /// The most of a name that is looked at.
    const LONGEST: usize = 200;
    let doubts = message.envelope.from.iter().filter_map(|person| {
        let address = &person.address;
        let shown = address_in(js::first(&person.name, LONGEST))?;
        let is_other = !address.is_empty() && shown.to_lowercase() != address.to_lowercase();
        is_other.then(|| {
            say!(
                "The sender's name is “{shown}”, but the address is {address}",
                shown = shown,
                address = address
            )
        })
    });
    doubts.collect()
}

/// The first address of somebody's mail in a text.
fn address_in(text: &str) -> Option<&str> {
    let is_around = |sign: char| is_space(sign) || matches!(sign, '<' | '>' | '"' | '\'' | '(' | ')' | '[' | ']');
    text.split(is_around).find_map(|word| {
        word.rmatch_indices('@').filter(|(at, _)| *at > 0).find_map(|(at, _)| {
            let host = word.get(at + 1..)?.split('@').next()?;
            let end = host
                .rmatch_indices('.')
                .filter(|(dot, _)| *dot > 0)
                .find_map(|(dot, _)| {
                    let letters = host.get(dot + 1..)?.bytes().take_while(u8::is_ascii_alphabetic).count();
                    (letters >= 2).then_some(dot + 1 + letters)
                })?;
            word.get(..at + 1 + end)
        })
    })
}

fn about_answers(message: &Message) -> Vec<String> {
    let envelope = &message.envelope;
    // What is written on a list is answered there.
    let is_list = ["List-Id", "List-Unsubscribe"]
        .iter()
        .any(|name| message.head.value_of(name).is_some());
    let Some(sender) = envelope
        .from
        .first()
        .filter(|sender| !is_list && !sender.address.is_empty())
    else {
        return Vec::new();
    };
    let own = mail_host_of(&sender.address);
    let others = envelope.reply_to.iter().map(|person| &person.address);
    let others = others.filter(|address| !address.is_empty() && !have_same_owner(&mail_host_of(address), &own));
    others
        .map(|address| say!("Answers go to {address}, not to the sender", address = address))
        .collect()
}

fn about_links(text: &[Block]) -> Vec<String> {
    let links = misleading_in(&spans_in(text)).into_iter();
    links
        .map(|link| {
            say!(
                "The link “{shown}” leads to {leadsTo}",
                shown = link.shown,
                leadsTo = link.leads_to
            )
        })
        .collect()
}

fn about_files(message: &Message) -> Vec<String> {
    let programs = message.attachments.iter().filter(|file| is_program(file));
    let sentences = programs.map(|file| {
        say!(
            "“{name}” is a program. Open it only if you know what it does",
            name = &file.name
        )
    });
    sentences.collect()
}
