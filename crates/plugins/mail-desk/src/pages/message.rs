//! The page of a message: who wrote it, what it says, and what is attached to it.

use super::calendar::calendar_sheet;
use super::contacts::contacts_sheet;
use super::facts::{are_many, everybody_in, facts_of};
use super::files::{Files, SheetOf};
use super::reader::{Around, Sheet};
use super::text::text_on;
use crate::mail::check::check_in;
use crate::mail::doubts::doubts_about;
use crate::mail::files::{is_of_type, name_of};
use crate::mail::message::{Attachment, Message, Seal};
use crate::mail::open::{has_message, message_of};
use crate::mail::text::Text;
use crate::text::hosts::mail_host_of;
use glint_plugin::fault::Done;
use glint_plugin::page::{Block, ui};
use glint_plugin::{does, say};
use std::cell::Cell;
use std::rc::Rc;

/// What the person wants to see of a message.
#[derive(Default)]
struct Shown {
    everybody: Cell<bool>,
    source: Cell<bool>,
}

/// The page of a message. An attached one can be made up from the first line to the last, so nothing in it proves where it
/// comes from.
pub async fn message_sheet(message: Message, around: &Around, is_attached: bool) -> Done<Sheet> {
    let text = Text::of(&message);
    let host = mail_host_of(message.envelope.from.first().map_or("", |from| &from.address));
    let check = check_in(&message.head, &host).filter(|check| !(is_attached && check.has_passed));
    let doubts = doubts_about(&message, &text.blocks, check.as_ref());
    let attached: Vec<Attachment> = message
        .attachments
        .iter()
        .filter(|file| !file.is_in_text)
        .cloned()
        .collect();
    let written = text_on(&text, &attached).await?;
    let sheet_of: SheetOf = {
        let around = around.clone();
        Rc::new(move |file| {
            let around = around.clone();
            Box::pin(async move { sheet_of(&file, &around).await })
        })
    };
    let sent = message.envelope.sent.map(|sent| sent.time);
    let has_files = !attached.is_empty();
    let files = Files::new(attached, sent, around.clone(), sheet_of);
    let (shown, subject) = (Rc::new(Shown::default()), &message.envelope.subject);
    let title = if subject.is_empty() {
        say!("No subject")
    } else {
        subject.clone()
    };
    let content = move || {
        let mut blocks: Vec<Block> = doubts.iter().map(|doubt| ui::note_in(doubt.as_str(), "warn")).collect();
        blocks.push(seal_on(&message));
        blocks.push(facts_of(&message, check.as_ref()));
        if are_many(&message) {
            blocks.push(people(&message, &shown));
        }
        if has_files {
            blocks.push(files.table());
        }
        if shown.source.get() {
            blocks.push(ui::code(&message.head.text, ""));
        } else {
            blocks.extend(written.iter().cloned());
        }
        if !message.head.text.is_empty() {
            let label = if shown.source.get() {
                say!("Message")
            } else {
                say!("Source")
            };
            blocks.push(
                ui::button(
                    label,
                    does!(
                        [shown] || {
                            shown.source.set(!shown.source.get());
                            Ok(())
                        }
                    ),
                )
                .into(),
            );
        }
        if has_files {
            blocks.push(files.button());
        }
        blocks
    };
    Ok(Sheet {
        title,
        content: Box::new(content),
    })
}

/// The button that shows everybody who got the message, and below it all of them.
fn people(message: &Message, shown: &Rc<Shown>) -> Block {
    let envelope = &message.envelope;
    let (is_shown, count) = (
        shown.everybody.get(),
        envelope.to.len() + envelope.cc.len() + envelope.bcc.len(),
    );
    let label = if is_shown {
        say!("Show fewer")
    } else {
        say!("Show all {n} people", n = count)
    };
    let button = ui::button(
        label,
        does!(
            [shown] || {
                shown.everybody.set(!shown.everybody.get());
                Ok(())
            }
        ),
    );
    vec![
        button.icon("users").into(),
        is_shown.then(|| everybody_in(message)).into(),
    ]
    .into()
}

/// What there is a page for here.
async fn sheet_of(file: &Attachment, around: &Around) -> Done<Option<Sheet>> {
    if has_message(file) {
        let message = message_of(file).await?;
        return Box::pin(message_sheet(message, around, true)).await.map(Some);
    }
    let name = name_of(file);
    if is_of_type(&name, &["vcf"]) {
        return contacts_sheet(&file.bytes().await?, name, around).await.map(Some);
    }
    if is_of_type(&name, &["ics"]) {
        return calendar_sheet(&file.bytes().await?, name, around).await.map(Some);
    }
    Ok(None)
}

fn seal_on(message: &Message) -> Block {
    match message.seal {
        Some(Seal::Signed) => ui::note(say!("It is signed. Whether the signature is right isn't checked here")),
        Some(Seal::Encrypted) => ui::note(say!(
            "It is encrypted. Only a mail program that has the key can show what it says"
        )),
        None => Block::Nothing,
    }
}
