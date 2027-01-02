//! What strangers wrote, as a person may see it, and as the name of a file. In both of them signs can stand that nobody sees
//! and that make a text look like another one.

use glint_plugin::js;
use glint_plugin::letters::{is_space, spaced, trimmed};
use std::fmt::Write as _;

/// Turns the letters behind it around: with it, "invoice\u{202e}fdp.exe" looks like "invoiceexe.pdf".
const fn overrides(sign: char) -> bool {
    matches!(sign, '\u{202d}' | '\u{202e}')
}

/// It only says in which direction a part of the text is read. A page and a list keep the texts on them apart.
const fn is_direction(sign: char) -> bool {
    matches!(sign, '\u{202a}'..='\u{202c}' | '\u{2066}'..='\u{2069}')
}

/// It has no picture of its own, and is no tab and no end of a line.
const fn is_control(sign: char) -> bool {
    matches!(sign, '\0'..='\u{8}' | '\u{b}'..='\u{1f}' | '\u{7f}'..='\u{9f}')
}

/// What a stranger wrote, with the signs that deceive shown as what they are.
#[must_use]
pub fn revealed(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for sign in text.chars().filter(|sign| !is_direction(*sign)) {
        if overrides(sign) || is_control(sign) {
            let _ = write!(shown, "[U+{:04X}]", u32::from(sign));
        } else {
            shown.push(sign);
        }
    }
    shown
}

/// The same in one line.
#[must_use]
pub fn visible(text: &str) -> String {
    let is_end = |sign: char| matches!(sign, '\t' | '\r' | '\n');
    let (mut line, mut was_end) = (String::with_capacity(text.len()), false);
    for sign in text.chars() {
        if !is_end(sign) {
            line.push(sign);
        } else if !was_end {
            line.push(' ');
        }
        was_end = is_end(sign);
    }
    trimmed(&revealed(&line)).to_owned()
}

/// The longest name without its type. A path can have only 260 letters in many programs.
const LONGEST: usize = 120;

/// Nobody sees it. In a name it only hides what that is.
const fn is_unseen(sign: char) -> bool {
    matches!(
        sign,
        '\0'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{ad}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{feff}'
    )
}

/// Where the type of a file begins in its name, with its dot.
fn type_at(name: &str) -> usize {
    let at = name.rfind('.').filter(|at| {
        let kind = name.get(at + 1..).unwrap_or_default();
        !kind.contains(' ') && (1..=16).contains(&js::length(kind))
    });
    at.unwrap_or(name.len())
}

/// Whether Windows keeps a name for a device of old, whatever its type is: "con.txt".
fn is_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().to_ascii_lowercase();
    let port = stem.strip_prefix("com").or_else(|| stem.strip_prefix("lpt"));
    let is_port = port.is_some_and(|number| matches!(number.as_bytes(), [b'0'..=b'9']));
    is_port || matches!(stem.as_str(), "con" | "prn" | "aux" | "nul")
}

/// A name that a file can have, made of a `text` that anybody wrote. It is one name, whatever folders stand in it, and
/// `otherwise` when nothing is left.
#[must_use]
pub fn file_name(text: &str, otherwise: &str) -> String {
    let signs = text.chars().filter(|sign| !is_unseen(*sign));
    let plain: String = signs
        .filter(|sign| !matches!(sign, ':' | '*' | '?' | '"' | '<' | '>'))
        .map(|sign| if matches!(sign, '\\' | '/' | '|') { '-' } else { sign })
        .collect();
    let plain = spaced(&plain);
    let (stem, kind) = plain.split_at(type_at(&plain));
    let stem = js::first(stem, LONGEST).trim_end_matches(is_space);
    let name = format!("{stem}{kind}");
    let name = name.trim_end_matches([' ', '.']);
    let name = if is_reserved(name) {
        format!("_{name}")
    } else {
        name.to_owned()
    };
    if name.chars().all(|sign| matches!(sign, ' ' | '.' | '-')) {
        otherwise.to_owned()
    } else {
        name
    }
}

/// The types of files for what mail attaches without a name.
const TYPES: [(&str, &str); 29] = [
    ("application/gzip", "gz"),
    ("application/msword", "doc"),
    ("application/ms-tnef", "dat"),
    ("application/pdf", "pdf"),
    ("application/pgp-signature", "asc"),
    ("application/pkcs7-mime", "p7m"),
    ("application/pkcs7-signature", "p7s"),
    ("application/rtf", "rtf"),
    ("application/vnd.ms-excel", "xls"),
    ("application/vnd.ms-powerpoint", "ppt"),
    (
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "pptx",
    ),
    (
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "xlsx",
    ),
    (
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "docx",
    ),
    ("application/xml", "xml"),
    ("application/zip", "zip"),
    ("audio/mpeg", "mp3"),
    ("audio/mp4", "m4a"),
    ("image/jpeg", "jpg"),
    ("image/svg+xml", "svg"),
    ("image/tiff", "tif"),
    ("image/x-icon", "ico"),
    ("message/delivery-status", "txt"),
    ("message/rfc822", "eml"),
    ("text/calendar", "ics"),
    ("text/directory", "vcf"),
    ("text/plain", "txt"),
    ("text/rfc822-headers", "txt"),
    ("text/vcard", "vcf"),
    ("text/x-vcard", "vcf"),
];

/// The type of the files that have this `kind` in a mail: "png" for "image/png".
#[must_use]
pub fn ending_of(kind: &str) -> &str {
    if let Some((_, ending)) = TYPES.iter().find(|(own, _)| *own == kind) {
        return ending;
    }
    if kind == "video/quicktime" {
        return "mov";
    }
    let short = kind
        .split_once('/')
        .filter(|(begin, _)| matches!(*begin, "image" | "audio" | "video" | "text"));
    let short = short.map(|(_, short)| short);
    let is_type = |short: &&str| {
        let is_sign = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
        (2..=5).contains(&short.len()) && short.bytes().all(is_sign)
    };
    short.filter(is_type).unwrap_or("bin")
}
