//! WTF-8, which is UTF-8 that can also hold unpaired UTF-16 surrogates. Windows allows a file name that isn't
//! valid UTF-16, and the index keeps every name in this form, so such a name comes back exactly. A valid name is
//! the same bytes as in UTF-8.
//!
//! The index writes WTF-8 itself rather than taking `OsStr::as_encoded_bytes`, whose format std leaves
//! unspecified, because it stores names in snapshots and sends them over the pipe.

#![forbid(unsafe_code)]
#![warn(missing_docs)]
#![deny(clippy::indexing_slicing)]

use std::borrow::Cow;
#[cfg(windows)]
use std::ffi::OsString;
use std::fmt::{self, Write};
#[cfg(windows)]
use std::os::windows::ffi::OsStringExt;

/// A name in WTF-8.
#[derive(Clone, PartialEq, Eq)]
pub struct Wtf8Buf(Vec<u8>);

impl Wtf8Buf {
    /// The name that UTF-16 `units` spell, unpaired surrogates included.
    #[must_use]
    pub fn from_wide(units: &[u16]) -> Wtf8Buf {
        units.iter().copied().collect()
    }

    /// The name's WTF-8 bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The name as text, with U+FFFD for each unpaired surrogate.
    #[must_use]
    pub fn to_text_lossy(&self) -> Cow<'_, str> {
        lossy(&self.0)
    }

    /// The name in UTF-16.
    #[must_use]
    pub fn to_wide(&self) -> Vec<u16> {
        let mut units = Vec::with_capacity(self.0.len());
        // A `Wtf8Buf` holds only WTF-8, so no byte is replaced.
        for point in Points(&self.0) {
            point
                .unwrap_or(Point::Char(char::REPLACEMENT_CHARACTER))
                .push_to(&mut units);
        }
        units
    }

    /// The name as an `OsString`, unpaired surrogates included.
    #[cfg(windows)]
    #[must_use]
    pub fn to_os_string(&self) -> OsString {
        OsString::from_wide(&self.to_wide())
    }
}

/// The name that the UTF-16 units spell, unpaired surrogates included.
impl FromIterator<u16> for Wtf8Buf {
    fn from_iter<I: IntoIterator<Item = u16>>(units: I) -> Wtf8Buf {
        let units = units.into_iter();
        // Room for an ASCII name, the usual one.
        let mut bytes = Vec::with_capacity(units.size_hint().0);
        push_wide(&mut bytes, units);
        Wtf8Buf(bytes)
    }
}

impl From<String> for Wtf8Buf {
    fn from(text: String) -> Wtf8Buf {
        Wtf8Buf(text.into_bytes())
    }
}

impl From<&str> for Wtf8Buf {
    fn from(text: &str) -> Wtf8Buf {
        Wtf8Buf(text.as_bytes().to_vec())
    }
}

impl PartialEq<str> for Wtf8Buf {
    fn eq(&self, text: &str) -> bool {
        self.0 == text.as_bytes()
    }
}

impl PartialEq<&str> for Wtf8Buf {
    fn eq(&self, text: &&str) -> bool {
        self.0 == text.as_bytes()
    }
}

/// Written as a `str` is, with each unpaired surrogate as an escape such as `\u{d800}`.
impl fmt::Debug for Wtf8Buf {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_char('"')?;
        for point in Points(&self.0) {
            match point {
                Some(Point::Char('\'')) => f.write_char('\'')?,
                Some(Point::Char(c)) => write!(f, "{}", c.escape_debug())?,
                Some(Point::Surrogate(unit)) => write!(f, "\\u{{{unit:x}}}")?,
                None => f.write_char(char::REPLACEMENT_CHARACTER)?,
            }
        }
        f.write_char('"')
    }
}

/// Appends UTF-16 `units` to `out` in WTF-8.
pub fn push_wide(out: &mut Vec<u8>, units: impl IntoIterator<Item = u16>) {
    for unit in char::decode_utf16(units) {
        match unit {
            Ok(c) => out.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes()),
            Err(unpaired) => {
                // The three bytes UTF-8 would give it if it were a character, ED A0..BF 80..BF.
                let [low, high] = unpaired.unpaired_surrogate().to_le_bytes();
                out.extend_from_slice(&[
                    0xE0 | (high >> 4),
                    0x80 | ((high & 0x0F) << 2) | (low >> 6),
                    0x80 | (low & 0x3F),
                ]);
            }
        }
    }
}

/// WTF-8 `bytes` as text, with U+FFFD for each unpaired surrogate as `String::from_utf16_lossy` gives, and for
/// each byte that isn't WTF-8. Valid text is borrowed.
#[must_use]
pub fn lossy(bytes: &[u8]) -> Cow<'_, str> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Cow::Borrowed(text),
        Err(_) => Cow::Owned(
            Points(bytes)
                .map(|point| match point {
                    Some(Point::Char(c)) => c,
                    Some(Point::Surrogate(_)) | None => char::REPLACEMENT_CHARACTER,
                })
                .collect(),
        ),
    }
}

/// WTF-8 `bytes` in UTF-16, or `None` when they aren't WTF-8.
#[must_use]
pub fn to_wide(bytes: &[u8]) -> Option<Vec<u16>> {
    let mut units = Vec::with_capacity(bytes.len());
    let mut after_lead = false;
    for point in Points(bytes) {
        let point = point?;
        // WTF-8 writes a lead surrogate followed by a trail one as the character they make, in four bytes.
        if after_lead && matches!(point, Point::Surrogate(0xDC00..=0xDFFF)) {
            return None;
        }
        after_lead = matches!(point, Point::Surrogate(0xD800..=0xDBFF));
        point.push_to(&mut units);
    }
    Some(units)
}

/// The name that WTF-8 `bytes` spell, unpaired surrogates included, or `None` when they aren't WTF-8.
#[cfg(windows)]
#[must_use]
pub fn to_os_string(bytes: &[u8]) -> Option<OsString> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(OsString::from(text)),
        Err(_) => to_wide(bytes).map(|units| OsString::from_wide(&units)),
    }
}

/// Whether `bytes` are WTF-8.
#[must_use]
pub fn is_wtf8(bytes: &[u8]) -> bool {
    std::str::from_utf8(bytes).is_ok() || to_wide(bytes).is_some()
}

/// The longest start of WTF-8 `bytes` that is at most `max` bytes long and ends between two code points.
#[must_use]
pub fn truncated(bytes: &[u8], max: usize) -> &[u8] {
    let mut end = bytes.len().min(max);
    while end > 0 && bytes.get(end).is_some_and(|&b| b & 0xC0 == 0x80) {
        end -= 1;
    }
    bytes.get(..end).unwrap_or_default()
}

/// A character, or a surrogate that isn't half of one.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Point {
    Char(char),
    Surrogate(u16),
}

impl Point {
    fn push_to(self, units: &mut Vec<u16>) {
        match self {
            Point::Char(c) => units.extend_from_slice(c.encode_utf16(&mut [0; 2])),
            Point::Surrogate(unit) => units.push(unit),
        }
    }
}

/// The code points of WTF-8 bytes in order, with `None` for each byte that doesn't start one.
struct Points<'a>(&'a [u8]);

impl Iterator for Points<'_> {
    type Item = Option<Point>;

    fn next(&mut self) -> Option<Option<Point>> {
        if self.0.is_empty() {
            return None;
        }
        let (point, len) = match first_point(self.0) {
            Some((point, len)) => (Some(point), len),
            None => (None, 1),
        };
        self.0 = self.0.get(len..).unwrap_or_default();
        Some(point)
    }
}

/// The code point `bytes` start with and its length, if they start with one. Each is checked as UTF-8 checks a
/// character, except that a surrogate is allowed.
fn first_point(bytes: &[u8]) -> Option<(Point, usize)> {
    let &lead = bytes.first()?;
    let (len, least, bits) = match lead {
        0x00..=0x7F => return Some((Point::Char(char::from(lead)), 1)),
        0xC2..=0xDF => (2, 0x80, lead & 0x1F),
        0xE0..=0xEF => (3, 0x800, lead & 0x0F),
        0xF0..=0xF4 => (4, 0x1_0000, lead & 0x07),
        _ => return None,
    };
    let mut code = u32::from(bits);
    for &byte in bytes.get(1..len)? {
        if byte & 0xC0 != 0x80 {
            return None;
        }
        code = (code << 6) | u32::from(byte & 0x3F);
    }
    if code < least {
        return None;
    }
    match char::from_u32(code) {
        Some(c) => Some((Point::Char(c), len)),
        // Past U+10FFFF there's no character and no surrogate, and `try_from` fails.
        None => u16::try_from(code).ok().map(|unit| (Point::Surrogate(unit), len)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAD: u16 = 0xD800;
    const TRAIL: u16 = 0xDC00;

    #[test]
    fn valid_text_is_its_utf8() {
        let text = "Üsers 😀 notes.txt";
        let units: Vec<u16> = text.encode_utf16().collect();
        assert_eq!(Wtf8Buf::from_wide(&units).as_bytes(), text.as_bytes());
        assert_eq!(Wtf8Buf::from_wide(&units), Wtf8Buf::from(text));
        assert_eq!(to_wide(text.as_bytes()), Some(units));
        let quoted = "it's \"x\"\n\u{301}";
        assert_eq!(format!("{:?}", Wtf8Buf::from(quoted)), format!("{quoted:?}"));
    }

    #[test]
    fn an_unpaired_surrogate_takes_three_bytes() {
        let name = Wtf8Buf::from_wide(&[u16::from(b'a'), LEAD, u16::from(b'b')]);
        assert_eq!(name.as_bytes(), b"a\xED\xA0\x80b");
        assert_eq!(Wtf8Buf::from_wide(&[0xDBFF]).as_bytes(), b"\xED\xAF\xBF");
        assert_eq!(Wtf8Buf::from_wide(&[TRAIL]).as_bytes(), b"\xED\xB0\x80");
        assert_eq!(Wtf8Buf::from_wide(&[0xDFFF]).as_bytes(), b"\xED\xBF\xBF");
        assert_eq!(format!("{name:?}"), r#""a\u{d800}b""#);
        assert_eq!(name.to_text_lossy(), "a\u{FFFD}b");
    }

    /// Every sequence of up to four units from a set with paired, unpaired and misordered surrogates.
    fn sequences() -> Vec<Vec<u16>> {
        const UNITS: [u16; 8] = [0x41, 0xE9, 0x20AC, 0xD83D, 0xDE00, LEAD, 0xDFFF, 0xFFFD];
        let mut all = vec![Vec::new()];
        let mut last = vec![Vec::new()];
        for _ in 0..4 {
            last = last
                .iter()
                .flat_map(|start: &Vec<u16>| {
                    UNITS.iter().map(move |&unit| {
                        let mut next = start.clone();
                        next.push(unit);
                        next
                    })
                })
                .collect();
            all.extend(last.iter().cloned());
        }
        all
    }

    #[test]
    fn names_come_back_as_they_were() {
        for units in sequences() {
            let name = Wtf8Buf::from_wide(&units);
            assert_eq!(name.to_wide(), units);
            assert_eq!(to_wide(name.as_bytes()), Some(units.clone()), "{name:?}");
            assert!(is_wtf8(name.as_bytes()));
            #[cfg(windows)]
            assert_eq!(
                to_os_string(name.as_bytes()),
                Some(OsString::from_wide(&units)),
                "{name:?}"
            );
        }
    }

    #[test]
    fn lossy_text_is_what_utf16_gives() {
        for units in sequences() {
            assert_eq!(
                Wtf8Buf::from_wide(&units).to_text_lossy(),
                String::from_utf16_lossy(&units)
            );
        }
    }

    #[test]
    fn bytes_that_arent_wtf8_are_refused() {
        let refused: [&[u8]; 9] = [
            // U+1F600 as two surrogates of three bytes each, which WTF-8 writes in four.
            b"\xED\xA0\xBD\xED\xB8\x80",
            b"\xC0\x80",
            b"\xE0\x80\x80",
            b"\xF0\x80\x80\x80",
            b"\xF4\x90\x80\x80",
            b"\xF5\x80\x80\x80",
            b"\x80",
            b"a\xE2\x82",
            b"\xED\xA0",
        ];
        for bytes in refused {
            assert!(!is_wtf8(bytes), "{bytes:x?}");
            assert_eq!(to_wide(bytes), None, "{bytes:x?}");
            #[cfg(windows)]
            assert_eq!(to_os_string(bytes), None, "{bytes:x?}");
        }
        assert_eq!(lossy(b"a\xC0\x80b"), "a\u{FFFD}\u{FFFD}b");
        assert!(is_wtf8(b"") && is_wtf8(b"\xED\xA0\x80\xED\xA0\x80"));
    }

    #[test]
    fn truncating_keeps_whole_code_points() {
        let name = Wtf8Buf::from_wide(&[u16::from(b'a'), LEAD, 0xD83D, 0xDE00, 0xE9]);
        let bytes = name.as_bytes();
        let ends: Vec<usize> = (0..=bytes.len() + 1).map(|max| truncated(bytes, max).len()).collect();
        assert_eq!(ends, [0, 1, 1, 1, 4, 4, 4, 4, 8, 8, 10, 10]);
        assert!((0..=bytes.len()).all(|max| is_wtf8(truncated(bytes, max))));
        assert_eq!(truncated(b"\x80\x80", 1), b"");
    }
}
