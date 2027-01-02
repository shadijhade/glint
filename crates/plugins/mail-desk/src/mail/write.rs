//! Writes a message as MIME (RFC 5322, 2045 to 2047 and 2231), so that each mail program can open it.

use super::dates::{Sent, in_utc};
use super::files::bytes_in;
use super::message::{Attachment, Body, Message};
use super::people::Person;
use crate::bytes::encodings::base64_lines;
use crate::bytes::{Shared, characters, part};
use crate::text::plain::any_lines;
use glint_plugin::fault::Done;
use glint_plugin::js;
use glint_plugin::letters::is_space;
use std::borrow::Cow;
use std::fmt::Write as _;

/// A part of the message in pieces: its head, an empty line, and what is in it.
type Piece = Vec<Shared>;

fn text(text: impl Into<String>) -> Shared {
    text.into().into_bytes().into()
}

/// The message as the bytes of an .eml file. `missed` hears of each file that can't be read, and so isn't in it.
pub async fn write_message(message: &Message, missed: &mut dyn FnMut(&Attachment)) -> Done<Vec<u8>> {
    let mut start: String = fields_of(message)
        .iter()
        .map(|(name, value)| folded(name, value))
        .collect();
    start.push_str("MIME-Version: 1.0\r\n");
    // Only as it came is it still signed, and only so can somebody read it who has the key.
    if let Some(sealed) = &message.sealed {
        return Ok([start.as_bytes(), sealed].concat());
    }
    let texts = texts_of(message).iter().map(body_part).collect();
    let (mut shown, mut files) = (vec![together("mixed", texts)], Vec::new());
    for file in &message.attachments {
        match bytes_in(file).await? {
            Some(bytes) => if file.is_in_text { &mut shown } else { &mut files }.push(file_part(file, bytes)),
            None => missed(file),
        }
    }
    files.insert(0, together("related", shown));
    let pieces = together("mixed", files);
    let mut all = start.into_bytes();
    all.reserve(pieces.iter().map(|piece| piece.len()).sum());
    for piece in &pieces {
        all.extend_from_slice(piece);
    }
    Ok(all)
}

/// The fields of the head that it came with, but for those about its parts, and behind them what isn't in it.
fn fields_of(message: &Message) -> Vec<(Cow<'_, str>, Cow<'_, str>)> {
    let envelope = &message.envelope;
    let is_kept = |name: &str| {
        let is_name = !name.is_empty() && name.bytes().all(|sign| matches!(sign, b'!'..=b'9' | b';'..=b'~'));
        let small = name.to_ascii_lowercase();
        is_name && !small.starts_with("content-") && small != "mime-version"
    };
    let kept = message.head.fields.iter().filter(|field| is_kept(&field.name));
    let mut fields: Vec<(Cow<'_, str>, Cow<'_, str>)> = kept
        .map(|field| (field.name.as_str().into(), field.value.as_str().into()))
        .collect();
    let own = [
        ("From", people_as(&envelope.from)),
        ("Sender", people_as(envelope.sender.as_slice())),
        ("Reply-To", people_as(&envelope.reply_to)),
        ("To", people_as(&envelope.to)),
        ("Cc", people_as(&envelope.cc)),
        ("Bcc", people_as(&envelope.bcc)),
        ("Subject", encoded(&envelope.subject)),
        ("Date", envelope.sent.and_then(date_as).unwrap_or_default()),
    ];
    for (name, value) in own {
        if !value.is_empty() && !fields.iter().any(|(own, _)| own.eq_ignore_ascii_case(name)) {
            fields.push((name.into(), value.into()));
        }
    }
    fields
}

fn folded(name: &str, value: &str) -> String {
    /// How long a line gets where it can be broken.
    const LONGEST: usize = 76;
    let is_blank = |sign: char| matches!(sign, ' ' | '\t' | '\r' | '\n' | '\0');
    let mut left = value;
    let mut next = || {
        let word = left.split(is_blank).next().unwrap_or_default();
        let rest = left.get(word.len()..).unwrap_or_default();
        let has_more = !rest.is_empty();
        left = rest.trim_start_matches(is_blank);
        (word, has_more)
    };
    let (first, mut has_more) = next();
    let mut folded = format!("{name}: {first}");
    let mut length = js::length(&folded);
    while has_more {
        let (word, more) = next();
        has_more = more;
        let added = js::length(word);
        if length + added < LONGEST {
            length += added + 1;
        } else {
            folded.push_str("\r\n");
            length = added + 1;
        }
        folded.push(' ');
        folded.push_str(word);
    }
    folded.push_str("\r\n");
    folded
}

fn people_as(people: &[Person]) -> String {
    people.iter().map(person_as).collect::<Vec<_>>().join(", ")
}

fn person_as(person: &Person) -> String {
    let Person { name, address } = person;
    // Within a company, Outlook knows people without an address. Their name stands for them.
    if address.is_empty() {
        return phrase(name);
    }
    let plain: String = address
        .chars()
        .filter(|sign| !is_space(*sign) && !matches!(sign, '<' | '>'))
        .collect();
    if name.is_empty() {
        plain
    } else {
        format!("{} <{plain}>", phrase(name))
    }
}

/// A name, in quotes where it needs them.
fn phrase(name: &str) -> String {
    if is_ascii(name) && !name.contains("=?") {
        in_quotes(name)
    } else {
        encoded(name)
    }
}

fn in_quotes(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn is_ascii(text: &str) -> bool {
    text.bytes().all(|sign| matches!(sign, b' '..=b'~'))
}

/// A text as it can stand in a head. If it isn't plain, it is cut into words, each with whole characters.
fn encoded(text: &str) -> String {
    /// The most bytes in one encoded word, so that it fits into a line with the name of a field before it.
    const IN_WORD: usize = 39;
    if is_ascii(text) && !text.contains("=?") {
        return text.to_owned();
    }
    let mut words = vec![String::new()];
    for sign in text.chars() {
        match words.last_mut() {
            Some(word) if word.len() + sign.len_utf8() <= IN_WORD => word.push(sign),
            _ => words.push(sign.to_string()),
        }
    }
    let words = words
        .iter()
        .map(|word| format!("=?utf-8?B?{}?=", js::to_base64(word.as_bytes())));
    words.collect::<Vec<_>>().join(" ")
}

/// "Thu, 24 Dec 2026 10:11:12 +0100", by the clock of the sender.
fn date_as(Sent { time, offset }: Sent) -> Option<String> {
    let offset = offset.unwrap_or(0);
    let shown = in_utc(time + f64::from(offset) * 60_000.0)?;
    let sign = if offset < 0 { '-' } else { '+' };
    let (hours, minutes) = (offset.abs() / 60, offset.abs() % 60);
    let (weekday, month) = (shown.weekday, shown.month);
    Some(format!(
        "{weekday}, {} {month} {} {} {sign}{hours:02}{minutes:02}",
        shown.day, shown.year, shown.time
    ))
}

/// The texts, with what an appointment says before that of its own.
#[must_use]
pub fn texts_of(message: &Message) -> Vec<Body> {
    let plain = |text: String| Body {
        html: None,
        plain: Some(text),
    };
    let facts = message.facts.iter().map(|(name, value)| format!("{name}: {value}"));
    let facts = facts.collect::<Vec<_>>().join("\n");
    let mut texts = if facts.is_empty() {
        Vec::new()
    } else {
        vec![plain(facts)]
    };
    if message.bodies.is_empty() {
        texts.push(plain(String::new()));
    }
    texts.extend_from_slice(&message.bodies);
    texts
}

/// Puts parts into one that has them all, unless there is only one.
fn together(kind: &str, mut parts: Vec<Piece>) -> Piece {
    if parts.len() == 1 {
        return parts.pop().unwrap_or_default();
    }
    let border = border_for(parts.iter().flatten());
    let mut all = vec![text(format!(
        "Content-Type: multipart/{kind}; boundary=\"{border}\"\r\n\r\n"
    ))];
    for part in parts {
        all.push(text(format!("--{border}\r\n")));
        all.extend(part);
        all.push(text("\r\n"));
    }
    all.push(text(format!("--{border}--\r\n")));
    all
}

/// A border that stands nowhere in the `pieces`, as in a message in them: the number of it is higher than of all there.
fn border_for<'a>(pieces: impl Iterator<Item = &'a Shared>) -> String {
    const BORDER: &str = "=_part_";
    let numbers = pieces.flat_map(|piece| {
        memchr::memmem::find_iter(piece, BORDER).map(|at| {
            let begin = at + BORDER.len();
            let digits = characters(part(piece, begin, begin + 9));
            let digits = digits.trim_start_matches(is_space);
            let digits = digits.strip_prefix('+').unwrap_or(digits);
            let end = digits.find(|sign: char| !sign.is_ascii_digit()).unwrap_or(digits.len());
            digits
                .get(..end)
                .and_then(|digits| digits.parse::<u32>().ok())
                .unwrap_or(0)
        })
    });
    format!("{BORDER}{}", numbers.max().unwrap_or(0) + 1)
}

/// The text without its look first, as the last way that a program knows is the one it shows.
fn body_part(body: &Body) -> Piece {
    let mut parts = Vec::new();
    if body.plain.is_some() || body.html.is_none() {
        parts.push(text_part(body.plain.as_deref().unwrap_or_default(), "plain"));
    }
    parts.extend(body.html.as_deref().map(|html| text_part(html, "html")));
    together("alternative", parts)
}

fn text_part(said: &str, kind: &str) -> Piece {
    let lines: Vec<&str> = any_lines(said).collect();
    let bytes = lines.join("\r\n").into_bytes();
    // A line of a mail can have 998 bytes, and a letter up to three.
    let is_plain = !said.contains('\0') && lines.iter().all(|line| js::length(line) * 3 < 998);
    let way = if is_plain { "8bit" } else { "base64" };
    let head = format!("Content-Type: text/{kind}; charset=utf-8\r\nContent-Transfer-Encoding: {way}\r\n\r\n");
    with_content(head, bytes.into(), is_plain)
}

/// A head with what stands below it, as it is or in Base64.
fn with_content(head: String, bytes: Shared, is_plain: bool) -> Piece {
    let mut pieces = vec![text(head)];
    if is_plain {
        pieces.push(bytes);
    } else {
        pieces.extend(base64_lines(&bytes).map(Shared::from));
    }
    pieces
}

fn file_part(file: &Attachment, bytes: Shared) -> Piece {
    // A message in another one has to stand there as it is.
    let is_message = file.is_message() && file.kind.starts_with("message/");
    let kind = match file.kind.as_str() {
        _ if is_message => "message/rfc822",
        kind if is_simple_type(kind) => kind,
        _ => "application/octet-stream",
    };
    let place = if file.is_in_text { "inline" } else { "attachment" };
    let mut head = format!("Content-Type: {kind}{}\r\n", parameter("name", &file.name));
    let _ = write!(
        head,
        "Content-Disposition: {place}{}\r\n",
        parameter("filename", &file.name)
    );
    let id = file.sources.iter().find_map(|source| source.strip_prefix("cid:"));
    if let Some(id) = id.filter(|id| !id.is_empty()) {
        let id: String = id
            .chars()
            .filter(|sign| matches!(sign, '!'..='~') && !matches!(sign, '<' | '>'))
            .collect();
        let _ = write!(head, "Content-ID: <{id}>\r\n");
    }
    let way = if is_message { "8bit" } else { "base64" };
    let _ = write!(head, "Content-Transfer-Encoding: {way}\r\n\r\n");
    with_content(head, bytes, is_message)
}

/// Whether it is a type as "image/png", and none that has others in it.
fn is_simple_type(kind: &str) -> bool {
    let Some((begin, end)) = kind.split_once('/') else {
        return false;
    };
    let is_sign = |sign: u8| sign.is_ascii_alphanumeric() || matches!(sign, b'_' | b'.' | b'+' | b'-');
    let is_begin = !begin.is_empty() && begin.bytes().all(|sign| sign.is_ascii_lowercase());
    is_begin
        && !end.is_empty()
        && end.bytes().all(is_sign)
        && !kind.starts_with("multipart")
        && !kind.starts_with("message")
}

/// A name in a head. One that isn't plain is encoded and cut into pieces, which are numbered.
fn parameter(key: &str, value: &str) -> String {
    /// How many signs of an encoded value stand in one line.
    const IN_LINE: usize = 60;
    if value.is_empty() {
        return String::new();
    }
    if is_ascii(value) && value.len() <= IN_LINE {
        return format!(";\r\n {key}={}", in_quotes(value));
    }
    let mut pieces = vec![String::new()];
    for sign in value.chars() {
        let sign = match sign {
            '\'' | '(' | ')' | '*' | '!' | '~' => format!("%{:02X}", u32::from(sign)),
            sign => js::encode_uri(sign.encode_utf8(&mut [0; 4])),
        };
        match pieces.last_mut() {
            Some(piece) if piece.len() + sign.len() <= IN_LINE => piece.push_str(&sign),
            _ => pieces.push(sign),
        }
    }
    let pieces = pieces.iter().enumerate().map(|(number, piece)| {
        let charset = if number == 0 { "utf-8''" } else { "" };
        format!(";\r\n {key}*{number}*={charset}{piece}")
    });
    pieces.collect()
}
