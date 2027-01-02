//! Reads a message as it goes through the internet, with all its parts: an .eml file, or a message in a mailbox.

use super::envelope::{Envelope, envelope_in, subject_in};
use super::head::{Head, head_in, is_field};
use super::message::{Attachment, Body, Content, Message, Seal, sources_of, with_places};
use super::parts::Part;
use super::signed::opened;
use crate::bytes::Shared;
use crate::bytes::charsets::{text_in, web_page_in};
use crate::bytes::encodings::{base64_lines, take_uuencoded};
use crate::bytes::names::visible;
use crate::outlook::tnef::read_tnef;
use crate::text::lines::unflowed;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::letters::trimmed;
use std::rc::Rc;

/// The message that the bytes are. It stands in so many others.
pub async fn read_message(bytes: &Shared, depth: usize) -> Done<Message> {
    let whole = Rc::new(Part::of(&with_lines(bytes)));
    let contents = contents_of(
        &whole,
        Place {
            seals: 0,
            is_first: true,
            depth,
        },
    )
    .await?;
    // Of two texts without a look, the one that everybody can read is as good.
    let has_look = contents.rich.as_ref().is_some_and(|rich| rich.html.is_some());
    let is_poorer = |body: &Body| {
        let says_nothing = trimmed(body.plain.as_deref().unwrap_or_default()).is_empty();
        body.html.is_none() && (has_look || says_nothing)
    };
    let bodies = match contents.rich {
        Some(rich) if contents.bodies.iter().all(is_poorer) => vec![rich],
        _ => contents.bodies,
    };
    Ok(Message {
        envelope: envelope_in(&whole.head),
        attachments: with_places(contents.attachments, &bodies),
        bodies,
        head: whole.head.clone(),
        seal: contents.seal,
        ..Message::default()
    })
}

/// Some old programs of the Mac ended their lines with a return alone.
fn with_lines(bytes: &Shared) -> Shared {
    if bytes.contains(&b'\n') || !bytes.contains(&b'\r') {
        return bytes.clone();
    }
    let lines = bytes.iter().map(|byte| if *byte == b'\r' { b'\n' } else { *byte });
    lines.collect::<Vec<u8>>().into()
}

/// The head of a file that is a signed or an encrypted message.
const SEALED: &str = "Content-Type: application/pkcs7-mime; name=\"smime.p7m\"\r\n\
    Content-Disposition: attachment; filename=\"smime.p7m\"\r\n\
    Content-Transfer-Encoding: base64\r\n\r\n";

/// What is in a signed or an encrypted message, which Outlook keeps as a file in another one.
pub async fn read_sealed(file: &Shared, depth: usize) -> Done<Option<Message>> {
    let sealed: Shared = if is_field(file, 0) {
        file.clone()
    } else {
        let mut whole = SEALED.as_bytes().to_vec();
        base64_lines(file).for_each(|lines| whole.extend(lines));
        whole.into()
    };
    let message = read_message(&sealed, depth).await?;
    Ok(message.seal.is_some().then(|| Message {
        sealed: Some(sealed),
        ..message
    }))
}

/// What is in a file with a signature around it, as "Invoice.pdf.p7m". Most often that is no message, but a file.
pub async fn read_signed(file: &Shared, name: &str) -> Done<Option<Message>> {
    let Some((seal, content)) = opened(file) else {
        return Ok(None);
    };
    if let Some(content) = content.as_ref().filter(|content| is_field(content, 0)) {
        let mut message = read_message(content, 0).await?;
        // What is signed most often are only the parts of a message. Its subject stood above the seal.
        if message.envelope.subject.is_empty() {
            name.clone_into(&mut message.envelope.subject);
        }
        message.seal = Some(seal);
        return Ok(Some(message));
    }
    let stem = name
        .len()
        .checked_sub(4)
        .filter(|at| name.get(*at..).is_some_and(|end| end.eq_ignore_ascii_case(".p7m")));
    let inside = stem.and_then(|at| name.get(..at)).unwrap_or(name);
    Ok(Some(Message {
        envelope: Envelope {
            subject: name.to_owned(),
            ..Envelope::default()
        },
        attachments: content
            .into_iter()
            .map(|content| file_from(inside.to_owned(), content))
            .collect(),
        head: Head::default(),
        seal: Some(seal),
        ..Message::default()
    }))
}

/// What is in the parts of a message.
#[derive(Default)]
struct Contents {
    bodies: Vec<Body>,
    attachments: Vec<Attachment>,
    seal: Option<Seal>,
    /// The text of a "winmail.dat". Most messages have the same beside it, but without its look.
    rich: Option<Body>,
}

impl Contents {
    fn add(&mut self, other: Self) {
        self.bodies.extend(other.bodies);
        self.attachments.extend(other.attachments);
        self.seal = self.seal.or(other.seal);
        self.rich = self.rich.take().or(other.rich);
    }

    fn of_file(file: Attachment) -> Self {
        Self {
            attachments: vec![file],
            ..Self::default()
        }
    }
}

/// How often a message can be signed, one signature around the other. Nobody needs more, but somebody may try.
const MOST_SEALS: usize = 5;

/// Where a part stands.
#[derive(Clone, Copy)]
struct Place {
    /// How many signatures are around it.
    seals: usize,
    /// Whether there is no text before it.
    is_first: bool,
    /// How many other messages are around its own.
    depth: usize,
}

async fn contents_of(part: &Rc<Part>, place: Place) -> Done<Contents> {
    let alone = Place {
        is_first: true,
        ..place
    };
    let Some(first) = part.parts.first() else {
        return contents_of_leaf(part, place).await;
    };
    let mut all = Contents::default();
    match part.about.kind.as_str() {
        "multipart/alternative" => return Box::pin(best_of(&part.parts, alone)).await,
        "multipart/signed" => {
            // Behind what is signed there is only the signature.
            let mut signed = Box::pin(contents_of(first, alone)).await?;
            signed.seal = Some(Seal::Signed);
            return Ok(signed);
        }
        "multipart/encrypted" => all.seal = Some(Seal::Encrypted),
        _ => {}
    }
    for child in &part.parts {
        let is_first = place.is_first && all.bodies.is_empty();
        all.add(Box::pin(contents_of(child, Place { is_first, ..place })).await?);
    }
    Ok(all)
}

/// The parts say the same in several ways, from the plainest to the best.
async fn best_of(parts: &[Rc<Part>], place: Place) -> Done<Contents> {
    let (mut all, mut best, mut texts) = (Contents::default(), None, None);
    for part in parts {
        // Google's pages in mails need its own code to be seen.
        if part.about.kind == "text/x-amp-html" {
            continue;
        }
        let mut way = contents_of(part, place).await?;
        let bodies = std::mem::take(&mut way.bodies);
        if texts.is_none() && bodies.iter().any(|body| body.plain.is_some()) {
            texts = Some(bodies.clone());
        }
        if bodies.iter().any(|body| body.html.is_some()) {
            best = Some(bodies);
        }
        all.add(way);
    }
    let Some(mut best) = best else {
        all.bodies = texts.unwrap_or_default();
        return Ok(all);
    };
    let plain = texts.map(|texts| {
        let texts = texts.into_iter().map(|body| body.plain.unwrap_or_default());
        texts.collect::<Vec<_>>().join("\n")
    });
    if let Some(first) = best.first_mut() {
        first.plain = first.plain.take().or(plain);
    }
    all.bodies = best;
    Ok(all)
}

async fn contents_of_leaf(part: &Rc<Part>, place: Place) -> Done<Contents> {
    let kind = part.about.kind.as_str();
    let name = name_of(part);
    let is_text = matches!(kind, "text/plain" | "text/html");
    // Some programs give a name to the text as well.
    if is_text && part.about.disposition != "attachment" && (place.is_first || name.is_empty()) {
        return Ok(text_of(part));
    }
    let ends_as = |end: &str| {
        let begin = name.len().checked_sub(end.len()).and_then(|at| name.get(at..));
        begin.is_some_and(|own| own.eq_ignore_ascii_case(end))
    };
    if matches!(kind, "application/pkcs7-mime" | "application/x-pkcs7-mime") || ends_as(".p7m") {
        let opened = opened(&part.content());
        let (seal, content) = opened.map_or((None, None), |(seal, content)| (Some(seal), content));
        if let Some(content) = content.filter(|content| place.seals < MOST_SEALS && is_field(content, 0)) {
            let inside = Rc::new(Part::of(&content));
            let place = Place {
                seals: place.seals + 1,
                is_first: true,
                ..place
            };
            let mut contents = Box::pin(contents_of(&inside, place)).await?;
            contents.seal = seal;
            return Ok(contents);
        }
        // By another name it is a file that somebody attached, and says nothing of the message.
        let is_whole = name.is_empty() || name.eq_ignore_ascii_case("smime.p7m");
        return Ok(Contents {
            seal: seal.filter(|seal| *seal == Seal::Encrypted && is_whole),
            ..Contents::of_file(attachment_of(part))
        });
    }
    // It says no more than which version of PGP the part behind it needs.
    if kind == "application/pgp-encrypted" {
        return Ok(Contents::default());
    }
    if (kind == "application/ms-tnef" || name.eq_ignore_ascii_case("winmail.dat"))
        && let Some(inside) = read_tnef(&part.content(), place.depth).await?
    {
        return Ok(Contents {
            attachments: inside.attachments,
            rich: inside.bodies.into_iter().next(),
            ..Contents::default()
        });
    }
    Ok(Contents::of_file(attachment_of(part)))
}

fn name_of(part: &Part) -> String {
    let about = &part.about;
    let name = Some(about.file_name.as_str()).filter(|name| !name.is_empty());
    visible(name.or_else(|| about.more.get("name")).unwrap_or_default())
}

fn text_of(part: &Part) -> Contents {
    let more = &part.about.more;
    let charset = more.get("charset").unwrap_or_default();
    let content = part.content();
    if part.about.kind == "text/html" {
        let html = Some(web_page_in(&content, charset));
        return Contents {
            bodies: vec![Body { html, plain: None }],
            ..Contents::default()
        };
    }
    let (text, files) = take_uuencoded(text_in(&content, charset));
    let says = |name: &str, word: &str| more.get(name).is_some_and(|value| value.to_lowercase() == word);
    let plain = if says("format", "flowed") {
        unflowed(&text, says("delsp", "yes"))
    } else {
        text
    };
    Contents {
        seal: seal_in(&plain),
        bodies: vec![Body {
            html: None,
            plain: Some(plain),
        }],
        attachments: files
            .into_iter()
            .map(|file| file_from(visible(&file.name), file.bytes.into()))
            .collect(),
        ..Contents::default()
    }
}

/// A file of which no more is known than its name.
fn file_from(name: String, bytes: Shared) -> Attachment {
    Attachment {
        name,
        kind: "application/octet-stream".to_owned(),
        size: nearest_f64(bytes.len()),
        sources: Vec::new(),
        is_in_text: false,
        content: Content::Bytes(bytes),
    }
}

/// PGP writes its seal around the text.
fn seal_in(text: &str) -> Option<Seal> {
    text.split(['\n', '\r', '\u{2028}', '\u{2029}']).find_map(|line| {
        let rest = line.strip_prefix("-----BEGIN PGP ")?;
        if rest.starts_with("SIGNED MESSAGE-----") {
            Some(Seal::Signed)
        } else {
            rest.starts_with("MESSAGE-----").then_some(Seal::Encrypted)
        }
    })
}

fn attachment_of(part: &Rc<Part>) -> Attachment {
    let name = name_of(part);
    let about = |name: &str| part.head.value_of(name).unwrap_or_default();
    Attachment {
        name: if name.is_empty() && part.is_message() {
            title_of(part)
        } else {
            name
        },
        kind: part.about.kind.clone(),
        size: part.size(),
        sources: sources_of(about("Content-ID"), about("Content-Location")),
        is_in_text: false,
        content: Content::Part(Rc::clone(part)),
    }
}

/// What a message without a name can be called that is attached to another one.
fn title_of(part: &Part) -> String {
    let subject = subject_in(&head_in(&part.content()).0);
    if subject.is_empty() {
        subject
    } else {
        format!("{subject}.eml")
    }
}
