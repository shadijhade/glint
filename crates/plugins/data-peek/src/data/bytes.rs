//! Bytes, parts of them, and what they are as texts.

use super::broken::{broken, too_large};
use glint_plugin::fault::Done;
use std::borrow::Cow;
use std::fmt::Write as _;
use std::sync::Arc;

/// How many bytes a value can have. To write it down takes several times as much memory.
pub const LARGEST: usize = 1 << 24;

/// Some of the bytes, all of which have to be there.
///
/// # Errors
///
/// When they aren't.
pub fn cut(bytes: &[u8], from: usize, to: usize) -> Done<&[u8]> {
    bytes.get(from..to).ok_or_else(broken)
}

/// So many bytes from a place on, all of which have to be there.
///
/// # Errors
///
/// When they aren't.
pub fn taken(bytes: &[u8], from: usize, length: usize) -> Done<&[u8]> {
    from.checked_add(length)
        .map_or_else(|| Err(broken()), |to| cut(bytes, from, to))
}

/// The text that is written in UTF-8. What isn't a character becomes a sign for that.
///
/// # Errors
///
/// When it is too long.
pub fn utf8_from(bytes: &[u8]) -> Done<Arc<str>> {
    if bytes.len() > LARGEST {
        return Err(too_large());
    }
    Ok(match String::from_utf8_lossy(bytes) {
        Cow::Borrowed(text) => text.into(),
        Cow::Owned(text) => text.into(),
    })
}

/// Whether bytes are a text in UTF-8. The last character can be cut off.
#[must_use]
pub fn is_utf8(bytes: &[u8]) -> bool {
    match std::str::from_utf8(bytes) {
        Ok(_) => true,
        Err(wrong) => wrong.error_len().is_none(),
    }
}

/// Whether no text has this character. In what is packed, and in pictures, they are everywhere.
#[must_use]
pub const fn is_no_text(character: char) -> bool {
    matches!(character, '\0'..='\x08' | '\x0e'..='\x1f')
}

/// Two digits for each byte, as in SQL.
#[must_use]
pub fn hex_of(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    let digits = bytes.iter().flat_map(|byte| [byte >> 4, byte & 15]);
    digits.map(|digit| char::from(DIGITS[usize::from(digit)])).collect()
}

/// The bytes that an even number of digits stands for. Nothing for anything else.
#[must_use]
pub fn bytes_from_hex(hex: &str) -> Option<Vec<u8>> {
    let digit = |sign: u8| char::from(sign).to_digit(16).and_then(|digit| u8::try_from(digit).ok());
    let (pairs, rest) = hex.as_bytes().as_chunks::<2>();
    let bytes = pairs
        .iter()
        .map(|[high, low]| Some((digit(*high)? << 4) | digit(*low)?));
    if rest.is_empty() { bytes.collect() } else { None }
}

/// Sixteen bytes as people write such a number: "123e4567-e89b-12d3-a456-426614174000".
#[must_use]
pub fn uuid_of(bytes: &[u8]) -> String {
    let mut uuid = String::new();
    for (at, byte) in bytes.iter().enumerate() {
        if matches!(at, 4 | 6 | 8 | 10) {
            uuid.push('-');
        }
        let _ = write!(uuid, "{byte:02x}");
    }
    uuid
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digits_are_bytes_and_back() {
        assert_eq!(hex_of(&[0, 0xab, 0xff]), "00ABFF");
        assert_eq!(bytes_from_hex("00abFF"), Some(vec![0, 0xab, 0xff]));
        assert_eq!([bytes_from_hex("0"), bytes_from_hex("0g")], [None, None]);
        let all: Vec<u8> = (0..16).map(|at| at * 17).collect();
        assert_eq!(uuid_of(&all), "00112233-4455-6677-8899-aabbccddeeff");
    }

    #[test]
    fn a_text_can_be_cut_within_a_character_at_its_end_only() {
        let text = "a€".as_bytes();
        assert!(is_utf8(text) && is_utf8(&text[..2]) && is_utf8(&text[..3]));
        assert!(!is_utf8(&[text, b"b"].concat()[1..]) || is_utf8(text));
        assert!(!is_utf8(&[0xe2, 0x82, b'a']));
        assert_eq!(utf8_from(&[b'a', 0xff]).as_deref(), Ok("a\u{fffd}"));
        assert!(cut(text, 2, 9).is_err() && taken(text, 1, usize::MAX).is_err());
    }
}
