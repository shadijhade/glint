//! Texts that people read, such as titles and names. PDF has them in one of three encodings, and the first bytes say which.

/// What PDF's own encoding has where Latin-1 has nothing. All other characters are the same there.
const FROM_18: [char; 8] = ['˘', 'ˇ', 'ˆ', '˙', '˝', '˛', '˚', '˜'];
const FROM_80: [char; 31] = [
    '•', '†', '‡', '…', '—', '–', 'ƒ', '⁄', '‹', '›', '−', '‰', '„', '“', '”', '‘', '’', '‚', '™', 'ﬁ', 'ﬂ', 'Ł', 'Œ',
    'Š', 'Ÿ', 'Ž', 'ı', 'ł', 'œ', 'š', 'ž',
];

/// What stands around the language of a part of the text.
const ESCAPE: char = '\u{1b}';

/// What `bytes` say.
#[must_use]
pub fn text_of(bytes: &[u8]) -> String {
    match bytes {
        [0xfe, 0xff, text @ ..] => without_languages(&from_utf16(text, u16::from_be_bytes)),
        // The standard doesn't have it, but some programs write it.
        [0xff, 0xfe, text @ ..] => without_languages(&from_utf16(text, u16::from_le_bytes)),
        [0xef, 0xbb, 0xbf, text @ ..] => without_languages(&from_utf8(text)),
        _ => bytes.iter().map(|byte| own_sign(*byte)).collect(),
    }
}

fn own_sign(byte: u8) -> char {
    let own = match byte {
        0x18..=0x1f => FROM_18.get(usize::from(byte - 0x18)),
        0x80..=0x9e => FROM_80.get(usize::from(byte - 0x80)),
        0xa0 => Some(&'€'),
        _ => None,
    };
    own.copied().unwrap_or_else(|| char::from(byte))
}

/// Text with two bytes for a sign. What is no sign is one that says so, as it is in a browser.
#[must_use]
pub fn from_utf16(bytes: &[u8], unit: fn([u8; 2]) -> u16) -> String {
    let (pairs, left) = bytes.as_chunks::<2>();
    let mut text: String = char::decode_utf16(pairs.iter().map(|pair| unit(*pair)))
        .map(|sign| sign.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    if !left.is_empty() {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    without_mark(text)
}

/// Text in UTF-8, read in the same way.
#[must_use]
pub fn from_utf8(bytes: &[u8]) -> String {
    without_mark(String::from_utf8_lossy(bytes).into_owned())
}

/// A text without the sign at its beginning that only says how it is written.
fn without_mark(text: String) -> String {
    text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text)
}

fn without_languages(text: &str) -> String {
    let (mut plain, mut left) = (String::with_capacity(text.len()), text);
    while let Some((before, behind)) = left.split_once(ESCAPE)
        && let Some((_, next)) = behind.split_once(ESCAPE)
    {
        plain.push_str(before);
        left = next;
    }
    plain.push_str(left);
    plain
}

/// `text` as the bytes of a PDF.
#[must_use]
pub fn text_bytes(text: &str) -> Vec<u8> {
    let is_plain = |byte: u8| matches!(byte, b'\t' | b'\n' | b'\r' | b' '..=b'~');
    if text.bytes().all(is_plain) {
        return text.as_bytes().to_vec();
    }
    let units = text.encode_utf16().flat_map(u16::to_be_bytes);
    [0xfe, 0xff].into_iter().chain(units).collect()
}

/// What an XML file says. Its first bytes tell how it is written.
#[must_use]
pub fn xml_of(bytes: &[u8]) -> String {
    match bytes {
        [0xfe, 0xff, ..] => from_utf16(bytes, u16::from_be_bytes),
        [0xff, 0xfe, ..] => from_utf16(bytes, u16::from_le_bytes),
        _ => from_utf8(bytes),
    }
}
