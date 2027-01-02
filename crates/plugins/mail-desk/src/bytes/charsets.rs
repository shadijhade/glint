//! Turns bytes into texts by the names that mail has for their charsets, and by the numbers that Windows has for them.

use super::encodings::from_base64;
use super::{characters, part};
use encoding_rs::{Encoding, UTF_16BE, WINDOWS_1252};
use glint_plugin::letters::trimmed;
use std::borrow::Cow;

/// What programs write and no standard knows: other names, and "cp" with the number of a code page.
const OTHER_NAMES: [(&str, &str); 22] = [
    ("ansi", "windows-1252"),
    ("latin-1", "windows-1252"),
    ("cp874", "windows-874"),
    ("cp932", "shift_jis"),
    ("cp936", "gbk"),
    ("cp949", "euc-kr"),
    ("cp950", "big5"),
    ("cp1200", "utf-16le"),
    ("cp1201", "utf-16be"),
    ("cp10000", "macintosh"),
    ("cp20866", "koi8-r"),
    ("cp21866", "koi8-u"),
    ("cp50220", "iso-2022-jp"),
    ("cp50221", "iso-2022-jp"),
    ("cp50222", "iso-2022-jp"),
    ("cp51932", "euc-jp"),
    ("cp51936", "gbk"),
    ("cp51949", "euc-kr"),
    ("cp54936", "gb18030"),
    ("cp65000", "utf-7"),
    ("cp65001", "utf-8"),
    ("unicode-1-1-utf-7", "utf-7"),
];

/// The upper half of the code pages that DOS had.
const CP437: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";
const CP850: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒáíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐└┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}";

/// ISO 8859-1 has this number in Windows, and the others follow it.
const FIRST_ISO_PAGE: u32 = 28_591;

/// The names that say no more than that nobody thought about it.
const NO_NAMES: [&str; 7] = [
    "",
    "ascii",
    "us-ascii",
    "cp20127",
    "unknown-8bit",
    "x-unknown",
    "default",
];

/// The text that the bytes are in this `charset`. Where none is named, or one that nobody knows, it is UTF-8 if it can be,
/// and else what the west of Europe wrote before that.
#[must_use]
pub fn text_in(bytes: &[u8], charset: &str) -> String {
    let given = trimmed(charset).to_lowercase();
    let page = ["cp-", "ibm-", "ibm"]
        .iter()
        .find_map(|begin| given.strip_prefix(begin));
    let given = page.map_or(Cow::Borrowed(given.as_str()), |page| format!("cp{page}").into());
    let other = OTHER_NAMES.iter().find(|(own, _)| *own == given);
    let name = other.map_or(&*given, |(_, name)| *name);
    let in_dos = |upper: &str| {
        let upper: Vec<char> = upper.chars().collect();
        let signs = bytes.iter().map(|byte| match byte {
            0x80.. => upper.get(usize::from(byte - 0x80)).copied().unwrap_or_default(),
            byte => char::from(*byte),
        });
        signs.collect()
    };
    match name {
        "utf-7" => return from_utf7(bytes),
        "cp437" => return in_dos(CP437),
        "cp850" => return in_dos(CP850),
        _ => {}
    }
    let encoding = if NO_NAMES.contains(&name) {
        None
    } else {
        // A stranger's mail can name anything.
        Encoding::for_label_no_replacement(name.as_bytes())
    };
    match encoding {
        Some(encoding) => encoding.decode_with_bom_removal(bytes).0.into_owned(),
        None => utf8_in(bytes).map_or_else(
            || WINDOWS_1252.decode_without_bom_handling(bytes).0.into_owned(),
            str::to_owned,
        ),
    }
}

/// The text in one of Windows' code pages, by its number.
#[must_use]
pub fn text_in_page(bytes: &[u8], page: u32) -> String {
    match (page + 1).checked_sub(FIRST_ISO_PAGE) {
        Some(iso @ 1..=16) => text_in(bytes, &format!("iso-8859-{iso}")),
        _ => text_in(bytes, &format!("cp{page}")),
    }
}

/// How far into a page its charset is looked for.
const START_OF_PAGE: usize = 2_048;

/// The text of a page of HTML, which can name its charset itself.
#[must_use]
pub fn web_page_in(bytes: &[u8], charset: &str) -> String {
    let named = (charset.is_empty())
        .then(|| charset_in(part(bytes, 0, START_OF_PAGE)))
        .flatten();
    text_in(bytes, named.as_deref().unwrap_or(charset))
}

/// What a `<meta>` says of the page that it is in: `<meta charset="utf-8">`.
fn charset_in(start: &[u8]) -> Option<String> {
    /// So far behind the name of the tag the charset can stand.
    const ROOM: usize = 200;
    let start = start.to_ascii_lowercase();
    memchr::memmem::find_iter(&start, b"<meta").find_map(|at| {
        let rest = start.get(at + 5..)?;
        let room = rest.iter().take(ROOM).take_while(|byte| **byte != b'>').count();
        let within = part(rest, 0, room + 8);
        let places = memchr::memmem::rfind_iter(within, b"charset=").filter(|place| (1..=room).contains(place));
        let is_of_name = |byte: &&u8| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-');
        // The last one of them counts.
        let mut names = places.map(|place| {
            let name = part(rest, place + 8, usize::MAX);
            let name = name
                .strip_prefix(b"\"")
                .or_else(|| name.strip_prefix(b"'"))
                .unwrap_or(name);
            name.iter()
                .take_while(is_of_name)
                .take(40)
                .copied()
                .map(char::from)
                .collect::<String>()
        });
        names.find(|name| !name.is_empty())
    })
}

/// The text in UTF-8, or nothing if the bytes are something else.
#[must_use]
pub fn utf8_in(bytes: &[u8]) -> Option<&str> {
    std::str::from_utf8(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).ok()
}

/// RFC 2152: what isn't ASCII stands between "+" and "-" as UTF-16 in Base64, and "+-" is a plus. With fewer than three
/// signs behind it, a "+" can only be itself.
fn from_utf7(bytes: &[u8]) -> String {
    let (mut text, mut left) = (String::with_capacity(bytes.len()), bytes);
    while let Some(at) = memchr::memchr(b'+', left) {
        text.push_str(&characters(part(left, 0, at)));
        left = part(left, at + 1, usize::MAX);
        let is_packed = |byte: &&u8| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/');
        let length = left.iter().take_while(is_packed).count();
        if length >= 3 {
            let packed = from_base64(part(left, 0, length));
            text.push_str(&UTF_16BE.decode_with_bom_removal(&packed).0);
            left = part(left, length, usize::MAX);
        } else {
            text.push('+');
        }
        left = left.strip_prefix(b"-").unwrap_or(left);
    }
    text.push_str(&characters(left));
    text
}
