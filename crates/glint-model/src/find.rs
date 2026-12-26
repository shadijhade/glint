//! Looking for what was typed in a find box: words in a text, and bytes in a file.
//!
//! What is typed is looked for as it is, whatever the case of its letters: none of it is a pattern.

use crate::hex::parse_bytes;
use glint_query::{AN_I, unfolded};
use regex::{Regex, RegexBuilder, bytes};
use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

/// The most characters that are looked for. More is a page pasted by mistake.
const LONGEST: usize = 1000;

/// `typed`, unless it is nothing to look for.
fn sought(typed: &str) -> Option<&str> {
    (!typed.is_empty() && typed.chars().nth(LONGEST).is_none()).then_some(typed)
}

/// `text` as a regular expression for a search that ignores case. An i in it is any of [`AN_I`], as in a search for
/// names: to a regular expression, only i and I are one letter. Every other character is itself.
#[must_use]
pub fn in_any_case(text: &str) -> String {
    let mut pattern = String::with_capacity(text.len());
    for (_, c) in unfolded(text) {
        if AN_I.contains(&c) {
            pattern.push_str(r"[iıİ]\x{307}*");
        } else {
            pattern.push_str(&regex::escape(c.encode_utf8(&mut [0; 4])));
        }
    }
    pattern
}

/// Words looked for in a text. Clones share what was compiled.
#[derive(Clone, Debug)]
pub struct Words(Arc<Regex>);

impl Words {
    /// The words `typed`, with the blanks in them. None when nothing is typed, or more than a thousand characters.
    #[must_use]
    pub fn new(typed: &str) -> Option<Self> {
        Self::compile(&in_any_case(sought(typed)?))
    }

    /// [`Words::new`] for a text whose lines were broken to fit a page: between two words there may be any blanks, the
    /// end of a line among them. None for blanks alone as well.
    #[must_use]
    pub fn across_lines(typed: &str) -> Option<Self> {
        let words: Vec<String> = sought(typed)?.split_whitespace().map(in_any_case).collect();
        (!words.is_empty()).then(|| Self::compile(&words.join(r"\s+")))?
    }

    fn compile(pattern: &str) -> Option<Self> {
        let regex = RegexBuilder::new(pattern).case_insensitive(true).build().ok()?;
        Some(Self(Arc::new(regex)))
    }

    /// Where they are in `text`, first to last, as ranges of its bytes. None overlaps another.
    pub fn places(&self, text: &str) -> impl Iterator<Item = Range<usize>> {
        self.0.find_iter(text).map(|found| found.range())
    }

    /// Whether `text` has them.
    #[must_use]
    pub fn are_in(&self, text: &str) -> bool {
        self.0.is_match(text)
    }
}

/// Bytes looked for in a file: those of a text as UTF-8 and as UTF-16 (the way Windows keeps it), and for pairs of hex
/// digits also the bytes they name. The letters A to Z match in either case, all others as they are typed.
#[derive(Clone, Debug)]
pub struct Bytes {
    regex: bytes::Regex,
    /// How many bytes the longest match has.
    longest: usize,
}

impl Bytes {
    /// What `typed` stands for. None when nothing is typed, or more than a thousand characters.
    #[must_use]
    pub fn new(typed: &str) -> Option<Self> {
        let typed = sought(typed)?;
        let named = parse_bytes(typed);
        let wide: String = typed.encode_utf16().map(either_case_wide).collect();
        let narrow: String = typed.bytes().map(either_case).collect();
        // Where two of them begin, the regex takes the one named first. The longer says more.
        let patterns = [Some(wide), Some(narrow), named.as_deref().map(exactly)];
        let pattern = patterns.into_iter().flatten().collect::<Vec<_>>().join("|");
        Some(Self {
            regex: bytes::RegexBuilder::new(&pattern).unicode(false).build().ok()?,
            longest: (typed.encode_utf16().count() * 2)
                .max(typed.len())
                .max(named.map_or(0, |bytes| bytes.len())),
        })
    }

    /// Where they are in `bytes`, first to last. None overlaps another.
    pub fn places(&self, bytes: &[u8]) -> impl Iterator<Item = Range<usize>> {
        self.regex.find_iter(bytes).map(|found| found.range())
    }
}

/// A pattern for these bytes alone.
fn exactly(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut pattern, byte| {
        write!(pattern, r"\x{byte:02X}").expect("a string takes any text");
        pattern
    })
}

/// A pattern for `byte`, which for a letter is the letter in either case.
fn either_case(byte: u8) -> String {
    if byte.is_ascii_alphabetic() {
        let (small, capital) = (byte.to_ascii_lowercase(), byte.to_ascii_uppercase());
        format!("[{}{}]", char::from(small), char::from(capital))
    } else {
        exactly(&[byte])
    }
}

/// [`either_case`] for a UTF-16 unit, its low byte first. The bytes of other characters may be those of letters, so only
/// a letter's own are taken in either case.
fn either_case_wide(unit: u16) -> String {
    match unit.to_le_bytes() {
        [letter, 0] => format!(r"{}\x00", either_case(letter)),
        bytes => exactly(&bytes),
    }
}

/// Looks for [`Bytes`] in a file read a piece at a time, from its start. It finds what it would in the whole file.
#[derive(Debug)]
pub struct Scan {
    bytes: Bytes,
    /// The end of what was read, where a match may begin that goes on in the piece to come.
    held: Vec<u8>,
    /// Where `held` begins in the file.
    at: u64,
}

impl Scan {
    /// A scan for `bytes`, with nothing read yet.
    #[must_use]
    pub fn new(bytes: Bytes) -> Self {
        Self {
            bytes,
            held: Vec::new(),
            at: 0,
        }
    }

    /// Where else the bytes are, now that `piece` follows what was read before: ranges of the file. Nothing follows the
    /// `last` piece.
    pub fn read(&mut self, piece: &[u8], last: bool) -> Vec<Range<u64>> {
        self.held.extend_from_slice(piece);
        // A match that begins past here might be longer with more bytes after it, so it is left for the next piece.
        let sure = if last {
            self.held.len()
        } else {
            (self.held.len() + 1).saturating_sub(self.bytes.longest)
        };
        let mut done = sure;
        let mut found = Vec::new();
        for place in self.bytes.places(&self.held).take_while(|place| place.start < sure) {
            done = done.max(place.end);
            found.push(self.at + place.start as u64..self.at + place.end as u64);
        }
        self.held.drain(..done);
        self.at += done as u64;
        found
    }
}

#[cfg(test)]
mod tests {
    #![expect(
        clippy::single_range_in_vec_init,
        reason = "what is found is a list of places, also when it is one"
    )]

    use super::*;

    fn places(typed: &str, text: &str) -> Vec<Range<usize>> {
        Words::new(typed).map_or_else(Vec::new, |words| words.places(text).collect())
    }

    fn byte_places(typed: &str, bytes: &[u8]) -> Vec<Range<usize>> {
        Bytes::new(typed).map_or_else(Vec::new, |sought| sought.places(bytes).collect())
    }

    const NOWHERE: [Range<usize>; 0] = [];

    fn wide(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn words_are_found_in_any_case_at_their_own_bytes() {
        assert_eq!(places("hello", "Hello hello HELLO"), [0..5, 6..11, 12..17]);
        assert_eq!(places("aa", "aaaa"), [0..2, 2..4], "matches don't overlap");
        assert_eq!(places("x", "abc"), NOWHERE);
        // Bytes, not UTF-16 units or characters: the é is two bytes, the U+1F600 four.
        assert_eq!(places("x", "é\u{1F600}x"), [6..7]);
        assert_eq!(places("É", "é\u{1F600}x"), [0..2]);
        // Arabic: the letters are two bytes each, the space one.
        assert_eq!(places("الربع", "تقرير الربع"), [11..21]);
        // A capital whose small letter is two characters takes no others with it.
        assert_eq!(places("x", "İx"), [2..3]);
    }

    #[test]
    fn a_greek_word_in_capitals_is_found_with_its_last_letter() {
        // A sigma at the end of a word is another small letter than one within it.
        assert_eq!(places("ΟΔΟΣ", "οδος και ΟΔΟΣ").len(), 2);
        assert_eq!(places("οδος", "ΟΔΟΣ").len(), 1);
    }

    #[test]
    fn an_i_is_found_with_or_without_its_dot() {
        // The dot can be a character of its own, which goes with its i and with no other letter.
        assert_eq!(places("istanbul", "İstanbul, I\u{307}STANBUL"), [0..9, 11..21]);
        assert_eq!(places("ILIK", "ılık ilik"), [0..6, 7..11]);
        assert_eq!(places("caz", "caz\u{307}"), [0..3]);
        let across = Words::across_lines("açık iş").expect("there are words");
        assert!(across.are_in("AÇIK\r\nİŞ"));
    }

    #[test]
    fn signs_stand_for_themselves() {
        assert_eq!(places("a.b", "axb a.b"), [4..7]);
        assert_eq!(places("(x)*", "(x)* x"), [0..4]);
        assert_eq!(places(" ", "a b"), [1..2]);
    }

    #[test]
    fn nothing_and_a_pasted_page_are_not_looked_for() {
        assert!(Words::new("").is_none());
        assert!(Words::across_lines(" \n").is_none());
        assert!(Bytes::new("").is_none());
        // The character with the most capitals and small letters, as often as is looked for.
        let longest = "θ".repeat(LONGEST);
        assert_eq!(places(&longest, &"ϑ".repeat(LONGEST)).len(), 1);
        assert_eq!(places(&"i".repeat(LONGEST), &"İ".repeat(LONGEST)).len(), 1);
        assert!(Bytes::new(&longest).is_some());
        assert!(Words::new(&format!("{longest}θ")).is_none());
        assert!(Words::across_lines(&format!("{longest}θ")).is_none());
        assert!(Bytes::new(&format!("{longest}θ")).is_none());
    }

    #[test]
    fn words_are_found_over_the_end_of_a_line() {
        let across = Words::across_lines(" annual  report").expect("there are words");
        assert!(across.are_in("the Annual\r\n  Report of"));
        assert!(across.are_in("annual report"));
        assert!(!across.are_in("annualreport"));
        assert!(
            !Words::new("annual report")
                .expect("there are words")
                .are_in("annual\nreport")
        );
    }

    #[test]
    fn a_text_is_found_as_utf_8_and_as_utf_16_in_either_case() {
        let mut file = b"\x00png\x00PNG".to_vec();
        file.extend(wide("Png"));
        assert_eq!(byte_places("pNg", &file), [1..4, 5..8, 8..14]);
        let cafe = [b"CAF\xC3\xA9".as_slice(), &wide("café")].concat();
        assert_eq!(byte_places("Café", &cafe), [0..5, 5..13]);
        assert_eq!(byte_places("cafÉ", &cafe), NOWHERE, "only A to Z match in either case");
    }

    #[test]
    fn a_letter_inside_another_character_keeps_its_case() {
        // U+4100 and U+6100 differ by the bytes of A and a.
        assert_eq!(byte_places("\u{4100}", &wide("\u{6100}\u{4100}")), [2..4]);
    }

    #[test]
    fn hex_digits_are_looked_for_as_bytes_and_as_text() {
        let file = b"\x48\x65\xFF\x00 4865 48 65";
        assert_eq!(byte_places("4865", file), [0..2, 5..9]);
        assert_eq!(byte_places("48 65", file), [0..2, 10..15]);
        assert_eq!(byte_places("0xFF00", file), [2..4]);
        assert_eq!(byte_places("ff0", file), NOWHERE, "half a byte is only text");
    }

    #[test]
    fn the_longest_of_two_matches_at_a_place_is_taken() {
        assert_eq!(byte_places("a", &wide("a")), [0..2]);
    }

    #[test]
    fn a_file_read_in_pieces_gives_what_the_whole_of_it_does() {
        let file = [b"aab".as_slice(), &wide("ab"), b"ab\x0A\xBAab", &wide("AB")].concat();
        for typed in ["ab", "a", "0AB"] {
            let bytes = Bytes::new(typed).expect("something is typed");
            let whole: Vec<Range<u64>> = byte_places(typed, &file)
                .into_iter()
                .map(|place| place.start as u64..place.end as u64)
                .collect();
            for size in 1..=file.len() {
                let mut scan = Scan::new(bytes.clone());
                let mut found = Vec::new();
                for piece in file.chunks(size) {
                    found.extend(scan.read(piece, false));
                }
                found.extend(scan.read(&[], true));
                assert_eq!(found, whole, "{typed} in pieces of {size}");
            }
        }
    }
}
