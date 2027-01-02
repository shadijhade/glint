//! The texts that bytes are: in plain letters or UTF-8, in the way of Windows, or with two bytes for each letter.

use glint_plugin::letters::trimmed;

/// What Windows has for the bytes from 128 to 159. All others are the same as in Unicode.
const WINDOWS: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’',
    '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

/// What `bytes` say as a text, up to the first 0. Most is in plain letters or in UTF-8. What can't be UTF-8 was written by an
/// older program in the way of Windows.
#[must_use]
pub fn text_of(bytes: &[u8]) -> String {
    let own = bytes.split(|byte| *byte == 0).next().unwrap_or_default();
    let text = match std::str::from_utf8(own) {
        Ok(text) => without_mark(text).to_owned(),
        // Some programs cut a text by its bytes. Then all before that is in UTF-8, and not only in plain letters.
        Err(error) => own
            .get(..error.valid_up_to())
            .filter(|_| error.error_len().is_none())
            .and_then(|whole| std::str::from_utf8(whole).ok())
            .map(without_mark)
            .filter(|whole| !whole.is_ascii())
            .map_or_else(|| in_the_way_of_windows(own), str::to_owned),
    };
    trimmed(&text).to_owned()
}

/// Without the sign that some programs put before a text to say how it is written.
fn without_mark(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

fn in_the_way_of_windows(bytes: &[u8]) -> String {
    let letter = |byte: &u8| match byte {
        128..160 => WINDOWS[usize::from(byte - 128)],
        other => char::from(*other),
    };
    bytes.iter().map(letter).collect()
}

/// A text with two bytes for each letter, up to the first zero.
#[must_use]
pub fn wide_text(bytes: &[u8], is_little: bool) -> String {
    let all = all_wide(bytes, is_little);
    trimmed(all.split('\0').next().unwrap_or_default()).to_owned()
}

/// All of a text with two bytes for each letter.
#[must_use]
pub fn all_wide(bytes: &[u8], is_little: bool) -> String {
    let (pairs, single) = bytes.as_chunks::<2>();
    let read = |pair: &[u8; 2]| {
        if is_little {
            u16::from_le_bytes(*pair)
        } else {
            u16::from_be_bytes(*pair)
        }
    };
    let mut units: Vec<u16> = pairs.iter().map(read).collect();
    if units.first() == Some(&0xfeff) {
        units.remove(0);
    }
    // One that is only half there is none, and a half of a pair before it is none together with it.
    if !single.is_empty() && !units.last().is_some_and(|last| (0xd800..0xdc00).contains(last)) {
        units.push(0xfffd);
    }
    char::decode_utf16(units)
        .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}
