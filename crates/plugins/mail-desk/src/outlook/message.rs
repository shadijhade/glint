//! Makes a message of what Outlook keeps of it, whether that is in an .msg file or in a "winmail.dat".

use super::kinds::about_kind;
use super::packed::unpack_rtf;
use super::properties::{Kept, KeptFile, Properties, as_page, of_file, of_message, of_person};
use super::rtf::read_rtf;
use crate::bytes::Shared;
use crate::bytes::charsets::{text_in_page, web_page_in};
use crate::bytes::names::visible;
use crate::mail::count::Count;
use crate::mail::dates::Sent;
use crate::mail::envelope::{Envelope, envelope_in, moment_of};
use crate::mail::glimpse::{Counting, Glimpse};
use crate::mail::head::Head;
use crate::mail::message::{Attachment, Body, Content, Message, sources_of, with_places};
use crate::mail::mime::read_sealed;
use crate::mail::people::Person;
use crate::mail::summary::Summary;
use crate::mail::write::write_message;
use glint_num::{nearest_f64, saturating_u32};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use std::rc::Rc;

/// How often a message can stand in another one. Nobody needs more, but somebody may try.
const DEEPEST: usize = 20;

/// The message that is kept so. It stands in so many others.
pub async fn message_from(kept: &Kept, depth: usize) -> Done<Message> {
    let properties = kept.properties();
    let head = head_of(properties).await?;
    let in_head = envelope_in(&head);
    let bodies = bodies_of(properties).await?;
    let mut attachments = Vec::new();
    for file in kept.files().await? {
        attachments.push(attachment_of(file, depth).await?);
    }
    let sent = sent_in(properties, in_head.sent);
    let subject = visible(&properties.words(of_message::SUBJECT).await?);
    let envelope = Envelope {
        subject: if subject.is_empty() {
            in_head.subject.clone()
        } else {
            subject
        },
        sent,
        ..people_in(kept, in_head).await?
    };
    let (kind, facts) = about_kind(kept).await?;
    let mut message = Message {
        envelope,
        attachments: with_places(attachments, &bodies),
        bodies,
        head,
        kind,
        facts,
        ..Message::default()
    };
    // Outlook has what is signed or encrypted as the only file of the message.
    let name = properties.words(of_message::KIND).await?.to_ascii_lowercase();
    if name.starts_with("ipm.note.smime")
        && depth < DEEPEST
        && let [file] = message.attachments.as_slice()
    {
        let file = file.bytes().await?;
        if let Some(inside) = Box::pin(read_sealed(&file, depth + 1)).await? {
            message.bodies = inside.bodies;
            message.attachments = inside.attachments;
            (message.seal, message.sealed) = (inside.seal, inside.sealed);
        }
    }
    Ok(message)
}

/// What a list says of the message.
pub async fn glimpse_in(kept: Kept) -> Done<Glimpse> {
    let properties = kept.properties();
    let writer = writer_of(properties).await?;
    let sent = match sent_in(properties, None) {
        Some(sent) => Some(sent),
        None => moment_of(&head_of(properties).await?),
    };
    let summary = Summary {
        subject: visible(&properties.words(of_message::SUBJECT).await?).into(),
        from: writer.in_short().into(),
        to: visible(&properties.words(of_message::TO).await?)
            .replace("; ", ", ")
            .into(),
        address: writer.address.into(),
        sent: sent.map(|sent| sent.time),
        labels: "".into(),
    };
    Ok(Glimpse {
        summary,
        counting: Counting::Kept(Rc::new(kept)),
    })
}

/// How many files there are in the message, and how many pictures in its text.
pub async fn count_in(kept: &Kept) -> Done<Count> {
    let all = kept.files().await?;
    let pictures = all.iter().filter(|file| is_in_text(&file.properties)).count();
    Ok(Count {
        files: all.len() - pictures,
        pictures,
    })
}

async fn head_of(properties: &Properties) -> Done<Head> {
    Ok(Head::read(properties.words(of_message::HEAD).await?.as_bytes()))
}

/// When it was sent. Only the head knows how late it was there.
fn sent_in(properties: &Properties, in_head: Option<Sent>) -> Option<Sent> {
    let time = properties
        .number(of_message::SUBMITTED)
        .or_else(|| properties.number(of_message::DELIVERED));
    let offset = in_head.and_then(|sent| sent.offset);
    time.map_or(in_head, |time| Some(Sent { time, offset }))
}

async fn people_in(kept: &Kept, in_head: Envelope) -> Done<Envelope> {
    let properties = kept.properties();
    let writer = writer_of(properties).await?;
    let sender = sender_of(properties).await?;
    // 1 is for those it is to, 2 for copies, and 3 for copies that the others don't see.
    let mut found: [Vec<Person>; 3] = Default::default();
    for person in kept.people().await? {
        let role = person.number(of_person::ROLE).map_or(1, glint_plugin::js::to_uint32) & 15;
        let list = usize::try_from(role)
            .ok()
            .and_then(|role| found.get_mut(role.checked_sub(1)?));
        if let Some(list) = list {
            list.push(person_in(&person, of_person::NAME, of_person::MAIL, of_person::ADDRESS).await?);
        }
    }
    let [to, cc, bcc] = found;
    let or = |own: Vec<Person>, other: Vec<Person>| if own.is_empty() { other } else { own };
    let has_sender = !sender.address.is_empty() && !writer.address.is_empty() && sender.address != writer.address;
    let has_address = !writer.address.is_empty();
    let from = if writer == Person::default() {
        Vec::new()
    } else {
        vec![writer]
    };
    Ok(Envelope {
        // Within a company Outlook knows people by other addresses than those of their mail.
        from: if has_address || in_head.from.is_empty() {
            from
        } else {
            in_head.from
        },
        sender: has_sender.then_some(sender),
        reply_to: in_head.reply_to,
        to: or(to, in_head.to),
        cc: or(cc, in_head.cc),
        bcc,
        ..Envelope::default()
    })
}

/// Who wrote it, or else who sent it.
async fn writer_of(properties: &Properties) -> Done<Person> {
    let writer = person_in(
        properties,
        of_message::WRITTEN_BY,
        of_message::WRITTEN_BY_MAIL,
        of_message::WRITTEN_BY_ADDRESS,
    );
    let writer = writer.await?;
    if writer == Person::default() {
        sender_of(properties).await
    } else {
        Ok(writer)
    }
}

async fn sender_of(properties: &Properties) -> Done<Person> {
    person_in(
        properties,
        of_message::SENT_BY,
        of_message::SENT_BY_MAIL,
        of_message::SENT_BY_ADDRESS,
    )
    .await
}

/// Somebody whose name and addresses are in the properties with these numbers.
async fn person_in(properties: &Properties, name: u16, mail: u16, other: u16) -> Done<Person> {
    let name = properties.words(name).await?;
    let mut addresses = [properties.words(mail).await?, properties.words(other).await?].into_iter();
    let address = addresses.find(|address| address.contains('@')).unwrap_or_default();
    Ok(Person::of(&name, &address))
}

async fn bodies_of(properties: &Properties) -> Done<Vec<Body>> {
    let html = html_of(properties).await?;
    let plain = properties.text(of_message::PLAIN).await?;
    if html.is_some() {
        return Ok(vec![Body { html, plain }]);
    }
    let packed = properties.bytes(of_message::RICH).await?;
    let rich = packed
        .and_then(|packed| unpack_rtf(&packed))
        .map(|rtf| read_rtf(&rtf))
        .unwrap_or_default();
    // Outlook makes a better text of what is only rich than what comes out here.
    let is_said = |text: &Option<String>| text.as_ref().is_some_and(|text| !text.is_empty());
    let plain = if is_said(&plain) { plain } else { rich.plain.or(plain) };
    let body = Body { html: rich.html, plain };
    Ok(if is_said(&body.html) || is_said(&body.plain) {
        vec![body]
    } else {
        Vec::new()
    })
}

async fn html_of(properties: &Properties) -> Done<Option<String>> {
    let Some(bytes) = properties.bytes(of_message::HTML).await? else {
        return properties.text(of_message::HTML).await;
    };
    let page = properties
        .number(of_message::WEB_PAGE)
        .filter(|page| *page != 0.0 && !page.is_nan());
    Ok(Some(match page.map(as_page) {
        Some(page) => text_in_page(&bytes, page),
        None => web_page_in(&bytes, ""),
    }))
}

fn is_in_text(properties: &Properties) -> bool {
    /// The text shows the picture itself.
    const IS_SHOWN: u32 = 4;
    let flags = properties.number(of_file::FLAGS).map_or(0, glint_plugin::js::to_uint32);
    flags & IS_SHOWN > 0
        || properties
            .number(of_file::IS_HIDDEN)
            .is_some_and(|is| is.total_cmp(&1.0).is_eq())
}

async fn attachment_of(file: KeptFile, depth: usize) -> Done<Attachment> {
    let properties = &file.properties;
    let mut names = Vec::new();
    for id in [of_file::LONG_NAME, of_file::SHORT_NAME, of_file::NAME] {
        names.push(properties.words(id).await?);
    }
    let name = visible(&names.into_iter().find(|name| !name.is_empty()).unwrap_or_default());
    let kind = properties.words(of_file::TYPE).await?.to_lowercase();
    let (id, location) = (
        properties.words(of_file::ID).await?,
        properties.words(of_file::LOCATION).await?,
    );
    let (sources, is_in_text) = (sources_of(&id, &location), is_in_text(properties));
    Ok(if file.inside.is_some() {
        let title = if name.is_empty() { say!("Message") } else { name };
        Attachment {
            name: format!("{title}.eml"),
            kind: "message/rfc822".to_owned(),
            size: properties.number(of_file::SIZE).unwrap_or(0.0),
            sources,
            is_in_text,
            content: Content::Kept(Rc::new(file), depth),
        }
    } else {
        Attachment {
            name,
            kind,
            size: nearest_f64(properties.size_of(of_file::DATA)),
            sources,
            is_in_text,
            content: Content::Kept(Rc::new(file), depth),
        }
    })
}

/// The message that a file is which Outlook keeps in another one. That is in so many others itself.
pub async fn message_of(file: &KeptFile, depth: usize) -> Done<Message> {
    match &file.inside {
        Some(inside) if depth < DEEPEST => Box::pin(message_from(&inside.open().await?, depth + 1)).await,
        _ => Err(Fault::said(say!("It is missing in the message"))),
    }
}

/// The bytes of such a file. Those of a message are as it would go through the internet.
pub async fn bytes_of(file: &KeptFile, depth: usize) -> Done<Shared> {
    /// How a file is in a message. All other ways than these two leave it where it was.
    const AS_BYTES: u32 = 1;
    const AS_MESSAGE: u32 = 5;
    if file.inside.is_some() {
        let message = message_of(file, depth).await?;
        return Box::pin(write_message(&message, &mut |_| {})).await.map(Shared::from);
    }
    if let Some(content) = file.properties.bytes(of_file::DATA).await? {
        return Ok(content);
    }
    let method = file.properties.number(of_file::METHOD).map_or(AS_BYTES, saturating_u32);
    Err(Fault::said(if matches!(method, AS_BYTES | AS_MESSAGE) {
        say!("It is missing in the message")
    } else {
        say!("The message has only a link to it, or it belongs to another program")
    }))
}
