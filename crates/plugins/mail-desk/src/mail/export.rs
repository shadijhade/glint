//! Writes a message for somebody who has no mail program: as a page for the browser, or as a plain text.

use super::files::{bytes_in, name_of};
use super::message::{Attachment, Message, comparable};
use super::people::Person;
use super::text::Text;
use super::write::texts_of;
use crate::html::clean::{cleaned, escaped};
use crate::html::read::is_picture_itself;
use crate::html::tree::tree_of;
use crate::text::plain::{any_lines, write_plain};
use glint_plugin::fault::Done;
use glint_plugin::format::{self, Clock};
use glint_plugin::letters::{is_word, trimmed};
use glint_plugin::now::app;
use glint_plugin::{js, say};
use std::collections::HashMap;
use std::fmt::Write as _;

/// What stands above the text, line by line.
fn lines_above(message: &Message, subject: &str) -> Vec<(String, String)> {
    let envelope = &message.envelope;
    let names = |people: &[Person]| people.iter().map(Person::in_full).collect::<Vec<_>>().join(", ");
    let files = message.attachments.iter().filter(|file| !file.is_in_text).map(name_of);
    let all = [
        (say!("Subject"), subject.to_owned()),
        (say!("From"), names(&envelope.from)),
        (say!("To"), names(&envelope.to)),
        (say!("Copies"), names(&envelope.cc)),
        (say!("Hidden copies"), names(&envelope.bcc)),
        (
            say!("Sent"),
            envelope
                .sent
                .map(|sent| format::date(sent.time, Clock::Minutes))
                .unwrap_or_default(),
        ),
        (say!("Attached"), files.collect::<Vec<_>>().join(", ")),
    ];
    all.into_iter().filter(|(_, value)| !value.is_empty()).collect()
}

/// The message as a plain text.
#[must_use]
pub fn as_text(message: &Message) -> String {
    let facts = lines_above(message, &message.envelope.subject)
        .into_iter()
        .map(|(name, value)| format!("{name}: {value}"));
    let mut all = facts.collect::<Vec<_>>().join("\n");
    for body in texts_of(message) {
        all.push_str("\n\n");
        match body.plain.as_deref().filter(|plain| !trimmed(plain).is_empty()) {
            Some(plain) => all.push_str(plain),
            None => all.push_str(&write_plain(&Text::of_bodies(&[body], &message.attachments).blocks)),
        }
    }
    any_lines(&all).collect::<Vec<_>>().join("\r\n")
}

/// Nothing is fetched for the page, whatever its text says.
const POLICY: &str = "default-src 'none'; img-src data:; style-src 'unsafe-inline'";

/// With "contain", a text can't put anything over the facts that stand above it.
const STYLE: &str = r#"
body { font: 11pt/1.45 "Segoe UI", system-ui, sans-serif; margin: 2em auto; max-width: 60em; padding: 0 1em; }
header { border-bottom: 1px solid #ccc; margin-bottom: 1.5em; padding-bottom: 1em; }
h1 { font-size: 1.4em; }
header th { font-weight: normal; opacity: 0.7; padding-inline-end: 1em; text-align: start; vertical-align: top; }
main { contain: paint; }
.plain { white-space: pre-wrap; }
img { max-width: 100%; }
"#;

/// The message as a page that stands by itself, with its pictures in it.
pub async fn as_page(message: &Message) -> Done<String> {
    let subject = &message.envelope.subject;
    let title = if subject.is_empty() {
        escaped(&say!("No subject"))
    } else {
        escaped(subject)
    };
    let pictures = pictures_in(message).await?;
    let embedded = |source: &str| {
        let source = trimmed(source);
        if is_picture_itself(source) {
            Some(source.to_owned())
        } else {
            pictures.get(&comparable(source)).cloned()
        }
    };
    let facts = lines_above(message, "").into_iter();
    let facts = facts.map(|(name, value)| {
        format!(
            "<tr><th>{}</th><td dir=\"auto\">{}</td></tr>",
            escaped(&name),
            escaped(&value)
        )
    });
    let texts = texts_of(message).into_iter().map(|body| match &body.html {
        None => format!(
            "<div class=\"plain\" dir=\"auto\">{}</div>",
            escaped(body.plain.as_deref().unwrap_or_default())
        ),
        Some(html) => format!("<div>{}</div>", cleaned(&tree_of(html), &embedded)),
    });
    let (language, direction) = (
        app().language.clone(),
        if app().is_right_to_left { "rtl" } else { "ltr" },
    );
    let mut page = format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">\n<title>{title}</title>\n\
         <style>{STYLE}</style>\n</head>\n<body>\n<header lang=\"{language}\" dir=\"{direction}\">\n"
    );
    let (facts, texts) = (
        facts.collect::<Vec<_>>().join("\n"),
        texts.collect::<Vec<_>>().join("\n"),
    );
    let _ = write!(
        page,
        "<h1 dir=\"auto\">{title}</h1>\n<table>{facts}</table>\n</header>\n<main>\n{texts}\n</main>\n</body>\n</html>\n"
    );
    Ok(page)
}

/// The pictures that the text shows, each as an address that has all of it, by the sources that the text has for them.
async fn pictures_in(message: &Message) -> Done<HashMap<String, String>> {
    let mut pictures = HashMap::new();
    for file in message.attachments.iter().filter(|file| file.is_in_text) {
        let Some(bytes) = bytes_in(file).await? else { continue };
        let kind = if is_picture_type(file) { &file.kind } else { "image/png" };
        let address = format!("data:{kind};base64,{}", js::to_base64(&bytes));
        pictures.extend(file.sources.iter().map(|source| (comparable(source), address.clone())));
    }
    Ok(pictures)
}

/// Whether what it says that it is can stand in an address: "image/svg+xml".
fn is_picture_type(file: &Attachment) -> bool {
    let kind = file.kind.strip_prefix("image/").unwrap_or_default();
    !kind.is_empty()
        && kind
            .chars()
            .all(|sign| is_word(sign) || matches!(sign, '.' | '+' | '-'))
}
