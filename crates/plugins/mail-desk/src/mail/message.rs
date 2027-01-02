//! What a message is here, whichever kind of file it comes from.

use super::envelope::Envelope;
use super::head::Head;
use super::mime::read_message;
use super::parts::Part;
use crate::bytes::Shared;
use crate::outlook::message::{bytes_of, message_of};
use crate::outlook::properties::KeptFile;
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::letters::{is_space, is_word, trimmed};
use std::collections::HashSet;
use std::rc::Rc;

/// A part of the text. It can be there in two ways, with a look and without one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Body {
    /// With its look.
    pub html: Option<String>,
    /// Without.
    pub plain: Option<String>,
}

/// A file in a message.
#[derive(Clone)]
pub struct Attachment {
    /// As the message calls it. It can be empty, or a name that no file can have.
    pub name: String,
    /// What it is, as "application/pdf".
    pub kind: String,
    /// How many bytes it has, or nearly so many.
    pub size: f64,
    /// What the text can call it, as "cid:logo".
    pub sources: Vec<String>,
    /// Whether it is a picture in the text, and nothing that somebody attached.
    pub is_in_text: bool,
    /// Where what is in it stands.
    pub content: Content,
}

/// Where the bytes of a file in a message are.
#[derive(Clone)]
pub enum Content {
    /// Here, as they are.
    Bytes(Shared),
    /// In a part of the message, written down in some way.
    Part(Rc<Part>),
    /// Where Outlook keeps them, in a message that is in so many others.
    Kept(Rc<KeptFile>, usize),
}

impl Attachment {
    /// Whether it is a message that stands in this one as such.
    #[must_use]
    pub fn is_message(&self) -> bool {
        match &self.content {
            Content::Bytes(_) => false,
            Content::Part(part) => part.is_message(),
            Content::Kept(file, _) => file.inside.is_some(),
        }
    }

    /// The message that it is then.
    pub async fn message(&self) -> Done<Message> {
        match &self.content {
            Content::Kept(file, depth) => message_of(file, *depth).await,
            _ => read_message(&self.bytes().await?, 0).await,
        }
    }

    /// What is in it.
    pub async fn bytes(&self) -> Done<Shared> {
        match &self.content {
            Content::Bytes(bytes) => Ok(bytes.clone()),
            Content::Part(part) => Ok(part.content()),
            Content::Kept(file, depth) => bytes_of(file, *depth).await,
        }
    }
}

/// What is done to a message so that nobody can read or change it on its way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seal {
    /// Who changes it is found out.
    Signed,
    /// Only who has the key can read it.
    Encrypted,
}

/// A message.
#[derive(Clone, Default)]
pub struct Message {
    /// Who wrote it to whom, when, and about what.
    pub envelope: Envelope,
    /// What it says.
    pub bodies: Vec<Body>,
    /// The files in it.
    pub attachments: Vec<Attachment>,
    /// It is empty for a message that Outlook has and that never came through the internet.
    pub head: Head,
    /// What was done to it for its way.
    pub seal: Option<Seal>,
    /// All of it below its head, if Outlook keeps it so that the seal holds.
    pub sealed: Option<Shared>,
    /// What it is if it is no mail, as an appointment that Outlook saved.
    pub kind: Option<String>,
    /// What that says besides.
    pub facts: Vec<(String, String)>,
}

/// What a text can call a file by its `id`, and by the `place` that it had on the web.
#[must_use]
pub fn sources_of(id: &str, place: &str) -> Vec<String> {
    let id: String = id
        .chars()
        .filter(|sign| !is_space(*sign) && !matches!(sign, '<' | '>'))
        .collect();
    let id = (!id.is_empty()).then(|| format!("cid:{id}"));
    let place = (!place.is_empty()).then(|| place.to_owned());
    id.into_iter().chain(place).collect()
}

/// The attachments, once it is clear which of the pictures among them the text shows.
#[must_use]
pub fn with_places(mut attachments: Vec<Attachment>, bodies: &[Body]) -> Vec<Attachment> {
    let texts = bodies.iter().filter_map(|body| body.html.as_deref());
    let shown: HashSet<String> = texts.flat_map(sources_in).map(comparable).collect();
    for one in &mut attachments {
        let is_named = || one.sources.iter().any(|source| shown.contains(&comparable(source)));
        one.is_in_text = one.is_in_text || (is_image(one) && is_named());
    }
    attachments
}

/// What a text in HTML names as the sources of its pictures: "cid:logo" wherever that stands, and what is behind "src=".
fn sources_in(html: &str) -> Vec<&str> {
    let bytes = html.as_bytes();
    let (mut found, mut at) = (Vec::new(), 0);
    while let Some(next) = bytes
        .get(at..)
        .and_then(|rest| memchr::memchr2(b':', b'=', rest))
        .map(|next| at + next)
    {
        let begin = at;
        at = next + 1;
        let before = html.get(begin..next).unwrap_or_default();
        let source = if bytes.get(next) == Some(&b':') {
            let start = word_at_end(before, "cid").map(|length| next - length);
            let rest = html.get(next + 1..).unwrap_or_default();
            let length = rest
                .find(|sign| is_space(sign) || matches!(sign, '"' | '\'' | '<' | '>' | ')'))
                .unwrap_or(rest.len());
            start.filter(|_| length > 0).map(|start| (start, next + 1 + length))
        } else {
            word_at_end(before.trim_end_matches(is_space), "src").and_then(|_| {
                let rest = html.get(next + 1..)?;
                let plain = rest.trim_start_matches(is_space);
                let plain = plain.strip_prefix(['"', '\'']).unwrap_or(plain);
                let start = html.len() - plain.len();
                let length = plain
                    .find(|sign| is_space(sign) || matches!(sign, '"' | '\'' | '>'))
                    .unwrap_or(plain.len());
                (length > 0).then_some((start, start + length))
            })
        };
        if let Some((start, end)) = source {
            found.extend(html.get(start..end));
            at = end;
        }
    }
    found
}

/// How long a `word` is if the text ends with it, whatever its capitals are, and not as the end of a longer one.
fn word_at_end(text: &str, word: &str) -> Option<usize> {
    let begin = text.len().checked_sub(word.len())?;
    let is_it = text.get(begin..)?.eq_ignore_ascii_case(word) && !text.get(..begin)?.ends_with(is_word);
    is_it.then_some(word.len())
}

fn is_image(file: &Attachment) -> bool {
    const TYPES: [&str; 13] = [
        "png", "jpg", "jpeg", "gif", "bmp", "webp", "svg", "tif", "tiff", "emf", "emz", "wmf", "wmz",
    ];
    let is_type = |(_, end): (&str, &str)| TYPES.iter().any(|kind| end.eq_ignore_ascii_case(kind));
    file.kind.starts_with("image/") || file.name.rsplit_once('.').is_some_and(is_type)
}

/// A source as it can be compared with another one: in an address, some signs can be written as "%40".
#[must_use]
pub fn comparable(source: &str) -> String {
    let source = trimmed(source);
    let rest = source
        .get(..4)
        .filter(|begin| begin.eq_ignore_ascii_case("cid:"))
        .and_then(|_| source.get(4..));
    let plain = rest.map_or_else(|| source.to_owned(), |rest| format!("cid:{rest}"));
    // Some have a "%" in them that means itself.
    js::decode_uri(&plain).unwrap_or(plain)
}
