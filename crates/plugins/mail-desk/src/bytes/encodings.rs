//! The ways in which bytes are written down as text in a mail: Base64, quoted-printable, uuencode and percents.

use crate::mail::head::lines_in;
use glint_plugin::js;
use glint_plugin::letters::is_space;

/// What each byte stands for in Base64.
const fn six_bits(sign: u8) -> Option<u32> {
    let bits = match sign {
        b'A'..=b'Z' => sign - b'A',
        b'a'..=b'z' => sign - b'a' + 26,
        b'0'..=b'9' => sign - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => return None,
    };
    Some(bits as u32)
}

/// The bytes that a text in Base64 stands for. Whatever doesn't belong there is passed over, as RFC 2045 wants it. Behind
/// a "=" another text can follow, as some programs encode a file piece by piece.
#[must_use]
pub fn from_base64(signs: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(signs.len() / 4 * 3 + 3);
    let (mut held, mut count) = (0_u32, 0_u32);
    for sign in signs {
        let Some(bits) = six_bits(*sign) else {
            if *sign == b'=' {
                count = 0;
            }
            continue;
        };
        held = ((held << 6) | bits) & 0xff_ffff;
        count += 6;
        if count >= 8 {
            count -= 8;
            let [.., byte] = (held >> count).to_be_bytes();
            bytes.push(byte);
        }
    }
    bytes
}

/// How many bytes are encoded at once. It is a multiple of what a line has, so that all lines are full.
const PIECE: usize = 57 * 4_096;

/// Bytes as Base64 in lines of 76 signs, piece by piece.
pub fn base64_lines(bytes: &[u8]) -> impl Iterator<Item = Vec<u8>> {
    bytes.chunks(PIECE).map(|piece| {
        let signs = js::to_base64(piece);
        let mut lines = Vec::with_capacity(signs.len() + signs.len() / 38 + 2);
        for line in signs.as_bytes().chunks(76) {
            lines.extend_from_slice(line);
            lines.extend_from_slice(b"\r\n");
        }
        lines
    })
}

/// The bytes that a quoted-printable text stands for: "=C3" is a byte, and a "=" at the end of a line joins it with the
/// next. When it `is_word` it is a word in a head, where "_" is a space.
#[must_use]
pub fn from_quoted_printable(text: &[u8], is_word: bool) -> Vec<u8> {
    let (mut bytes, mut left) = (Vec::with_capacity(text.len()), text);
    while let Some((sign, rest)) = left.split_first() {
        left = rest;
        if *sign == b'=' {
            if let [first, second, rest @ ..] = rest
                && let (Some(first), Some(second)) = (digit(*first), digit(*second))
            {
                bytes.push(first * 16 + second);
                left = rest;
                continue;
            }
            if let Some(rest) = after_blank(rest) {
                left = rest;
                continue;
            }
        }
        bytes.push(if is_word && *sign == b'_' { b' ' } else { *sign });
    }
    bytes
}

/// What the sign of a hexadecimal digit stands for.
fn digit(sign: u8) -> Option<u8> {
    char::from(sign).to_digit(16).and_then(|digit| u8::try_from(digit).ok())
}

/// What stands on the next line, if nothing but blanks stands before it.
fn after_blank(text: &[u8]) -> Option<&[u8]> {
    let blanks = text
        .iter()
        .take_while(|sign| matches!(sign, b' ' | b'\t' | b'\r'))
        .count();
    match text.get(blanks..)? {
        [] | [b'\n'] => Some(&[]),
        [b'\n', rest @ ..] => Some(rest),
        _ => None,
    }
}

/// A file that stands in a text as uuencode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uuencoded {
    /// What it is called.
    pub name: String,
    /// What is in it.
    pub bytes: Vec<u8>,
}

/// What stands behind "begin 644 ", if a line begins like that.
fn behind_mode(line: &str) -> Option<&str> {
    let (mode, rest) = line.strip_prefix("begin ")?.split_once(' ')?;
    let is_mode = matches!(mode.len(), 3 | 4) && mode.bytes().all(|digit| matches!(digit, b'0'..=b'7'));
    is_mode.then_some(rest)
}

/// The name of the file that begins in a line like "begin 644 photo.jpg".
fn begins(line: &str) -> Option<&str> {
    let is_name = |name: &&str| !name.is_empty() && !name.starts_with(is_space) && !name.contains(is_end);
    behind_mode(line).filter(is_name)
}

/// Whether a line of a text ends there.
const fn is_end(sign: char) -> bool {
    matches!(sign, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// Takes the files out of a `text` that stand in it from "begin 644 photo.jpg" to "end".
#[must_use]
pub fn take_uuencoded(text: String) -> (String, Vec<Uuencoded>) {
    // Nearly no text has one.
    if !text.contains("begin ") || !text.split(is_end).any(|line| behind_mode(line).is_some()) {
        return (text, Vec::new());
    }
    let lines: Vec<&str> = lines_in(&text).collect();
    let (mut files, mut others, mut at) = (Vec::new(), Vec::new(), 0);
    while let Some(line) = lines.get(at) {
        let name = begins(line);
        let end = name.and_then(|_| end_of_uuencoded(&lines, at + 1));
        if let (Some(name), Some(end)) = (name, end) {
            files.push(Uuencoded {
                name: name.to_owned(),
                bytes: from_uuencode(lines.get(at + 1..end).unwrap_or_default()),
            });
            at = end;
        } else {
            others.push(*line);
        }
        at += 1;
    }
    (others.join("\n"), files)
}

/// The number of the line with "end", if all lines before it are as they have to be.
fn end_of_uuencoded(lines: &[&str], from: usize) -> Option<usize> {
    for (number, line) in lines.iter().enumerate().skip(from) {
        if line.strip_prefix("end").is_some_and(|rest| rest.chars().all(is_space)) {
            return Some(number);
        }
        let is_usual = line.len() <= 90 && line.bytes().all(|sign| matches!(sign, b' '..=b'`'));
        if !is_usual {
            return None;
        }
    }
    None
}

/// Each line begins with a sign for how many bytes it has, and then has four signs for three of them.
fn from_uuencode(lines: &[&str]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for line in lines {
        let line = line.as_bytes();
        let bits = |at: usize| line.get(at).map_or(0, |sign| u32::from(sign.wrapping_sub(32) & 63));
        let end = bytes.len() + bits(0) as usize;
        let mut at = 1;
        while bytes.len() < end {
            let group = (0..4).fold(0, |group, next| (group << 6) | bits(at + next));
            let [_, three @ ..] = group.to_be_bytes();
            bytes.extend(three.iter().take(end - bytes.len()));
            at += 4;
        }
    }
    bytes
}

/// The bytes of a text in which some of them are written as in an address: "Caf%C3%A9".
#[must_use]
pub fn from_percents(text: &str) -> Vec<u8> {
    let (mut bytes, mut left) = (Vec::with_capacity(text.len()), text.as_bytes());
    while let Some((sign, rest)) = left.split_first() {
        left = rest;
        if *sign == b'%'
            && let [first, second, rest @ ..] = rest
            && let (Some(first), Some(second)) = (digit(*first), digit(*second))
        {
            bytes.push(first * 16 + second);
            left = rest;
        } else {
            bytes.push(*sign);
        }
    }
    bytes
}

/// The bytes in an address that is a file itself: "data:image/png;base64,iVBOR" (RFC 2397).
#[must_use]
pub fn from_data_address(address: &str) -> Vec<u8> {
    let (about, content) = address.split_once(',').unwrap_or_default();
    let content = from_percents(if address.contains(',') { content } else { address });
    // Without a comma, all but its last sign says what it is.
    let about = if address.contains(',') {
        about
    } else {
        without_last(address)
    };
    let last = about.rsplit_once(';').map(|(_, last)| last.trim_matches(is_space));
    if last.is_some_and(|last| last.eq_ignore_ascii_case("base64")) {
        from_base64(&content)
    } else {
        content
    }
}

fn without_last(text: &str) -> &str {
    let mut signs = text.chars();
    signs.next_back();
    signs.as_str()
}
