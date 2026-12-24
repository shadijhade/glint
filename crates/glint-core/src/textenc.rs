//! Text in whatever encoding it was saved in. UTF-8, UTF-16 and UTF-32 (by their byte order marks, or
//! UTF-16's zero bytes) are read as they are, UTF-8 also with a broken letter in it; anything else is an older
//! encoding, which Firefox's detector (chardetng) guesses, with this PC's own code page as the hint (Arabic
//! Windows-1256 on an Arabic Windows, Cyrillic on a Russian one), and `encoding_rs` decodes. Convert to UTF-8
//! rewrites such files.

use crate::actions::{self, Job, Output, Progress, Report};
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::ipc::Channel;
use crate::{fsx, said};
use encoding_rs::{CoderResult, Decoder, Encoding};
use glint_model::english;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// Text, and what it was read as.
pub struct Decoded {
    /// The decoded text. Empty when `binary` is set.
    pub text: String,
    /// `encoding_rs`'s name ("UTF-8", "UTF-16LE", "windows-1256"…), or one of `UTF_32`'s.
    pub encoding: &'static str,
    /// Whether the encoding was guessed (an older one, without a mark to say so).
    pub guessed: bool,
    /// It isn't text.
    pub binary: bool,
}

impl std::fmt::Debug for Decoded {
    /// The text's length, not the text.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Decoded")
            .field("text_len", &self.text.len())
            .field("encoding", &self.encoding)
            .field("guessed", &self.guessed)
            .field("binary", &self.binary)
            .finish()
    }
}

/// How much of a file the guess looks at.
const LOOK: usize = 256 * 1024;

/// UTF-32 in one order of its bytes.
struct Utf32 {
    /// The byte order mark it is told by.
    mark: [u8; 4],
    name: &'static str,
    /// The number four bytes of it stand for.
    number: fn([u8; 4]) -> u32,
}

/// UTF-32, which `encoding_rs` doesn't read.
const UTF_32: [Utf32; 2] = [
    Utf32 {
        mark: [0xFF, 0xFE, 0, 0],
        name: "UTF-32LE",
        number: u32::from_le_bytes,
    },
    Utf32 {
        mark: [0, 0, 0xFE, 0xFF],
        name: "UTF-32BE",
        number: u32::from_be_bytes,
    },
];

/// Decodes `bytes` as the text they are. When `truncated`, they're only the start of the file: what its end has of a
/// character that was cut there is left out.
#[must_use]
pub fn decode(bytes: &[u8], truncated: bool) -> Decoded {
    let text = |text, encoding, guessed| Decoded {
        text,
        encoding,
        guessed,
        binary: false,
    };
    // Its little-endian mark begins as UTF-16's does.
    if let Some((read, name)) = utf32(bytes) {
        return text(read, name, false);
    }
    if let Some((encoding, bom)) = Encoding::for_bom(bytes) {
        return text(text_in(encoding, &bytes[bom..], truncated), encoding.name(), false);
    }
    let head = &bytes[..bytes.len().min(8000)];
    if head.contains(&0) {
        // UTF-16 without a mark: most of one byte of each pair is zero in Latin text.
        let Some(encoding) = utf16_without_bom(head) else {
            return Decoded {
                binary: true,
                ..text(String::new(), "", false)
            };
        };
        return text(text_in(encoding, bytes, truncated), encoding.name(), true);
    }
    if let Some(valid) = utf8(bytes, truncated) {
        return text(valid.to_owned(), "UTF-8", false);
    }
    let encoding = guess(bytes, truncated);
    let is_older = encoding != encoding_rs::UTF_8;
    text(text_in(encoding, bytes, truncated), encoding.name(), is_older)
}

/// Decodes `bytes` as `label` says (an encoding's name), for choosing another than the guess. None for a name that
/// isn't known. `truncated` is as in [`decode`].
#[must_use]
pub fn decode_as(bytes: &[u8], label: &str, truncated: bool) -> Option<String> {
    if let Some((text, name)) = utf32(bytes)
        && name.eq_ignore_ascii_case(label)
    {
        return Some(text);
    }
    let encoding = Encoding::for_label(label.as_bytes())?;
    let body = match Encoding::for_bom(bytes) {
        Some((marked, bom)) if marked == encoding => &bytes[bom..],
        _ => bytes,
    };
    Some(text_in(encoding, body, truncated))
}

/// `bytes` as text in `encoding`, without what there is of a character cut at their end when they are `truncated`.
fn text_in(encoding: &'static Encoding, bytes: &[u8], truncated: bool) -> String {
    let mut decoder = encoding.new_decoder_without_bom_handling();
    let mut text = String::with_capacity(bytes.len());
    // A character that isn't all there is only written, as one that couldn't be read, at the text's own end.
    read_on(&mut decoder, bytes, !truncated, &mut text);
    text
}

/// Where `places` are in the text that `bytes` are in the encoding `label` ([`decode`]). They are counted in the bytes
/// and in order, and one within a character is where that begins. None when one is past the end.
pub(crate) fn places_in_text(bytes: &[u8], label: &str, places: impl Iterator<Item = usize>) -> Option<Vec<usize>> {
    let mut decoder = Encoding::for_label(label.as_bytes())?.new_decoder_with_bom_removal();
    let (mut text, mut from) = (String::new(), 0);
    let in_text = places.map(|place| {
        read_on(&mut decoder, bytes.get(from..place)?, false, &mut text);
        from = place;
        Some(text.len())
    });
    in_text.collect()
}

/// Adds to `text` what `decoder` reads `bytes` as, which are the text's `last` ones or not.
fn read_on(decoder: &mut Decoder, bytes: &[u8], last: bool, text: &mut String) {
    let mut rest = bytes;
    loop {
        let (result, read, _) = decoder.decode_to_string(rest, text, last);
        rest = &rest[read..];
        match result {
            CoderResult::InputEmpty => return,
            // The worst case is None past what memory can hold.
            CoderResult::OutputFull => text.reserve(decoder.max_utf8_buffer_length(rest.len()).unwrap_or(usize::MAX)),
        }
    }
}

/// `bytes` as text when they are UTF-8, without what there is of a character cut at their end when they are
/// `truncated`.
fn utf8(bytes: &[u8], truncated: bool) -> Option<&str> {
    match std::str::from_utf8(bytes) {
        Ok(text) => Some(text),
        // Without a length, it is the end that is missing.
        Err(error) if truncated && error.error_len().is_none() => {
            std::str::from_utf8(&bytes[..error.valid_up_to()]).ok()
        }
        Err(_) => None,
    }
}

/// `bytes` as text and the encoding's name when they begin with one of [`UTF_32`]'s marks. A character is four bytes,
/// and fewer at the end aren't one.
fn utf32(bytes: &[u8]) -> Option<(String, &'static str)> {
    UTF_32.iter().find_map(|Utf32 { mark, name, number }| {
        let body = bytes.strip_prefix(mark)?;
        let characters = body.as_chunks::<4>().0.iter();
        let text = characters.map(|four| char::from_u32(number(*four)).unwrap_or(char::REPLACEMENT_CHARACTER));
        Some((text.collect(), *name))
    })
}

fn utf16_without_bom(head: &[u8]) -> Option<&'static Encoding> {
    let pairs = head.len() / 2;
    if pairs < 8 {
        return None;
    }
    let pairs_of = || head.as_chunks::<2>().0.iter();
    let zero_odd = pairs_of().filter(|p| p[1] == 0 && p[0] != 0).count();
    let zero_even = pairs_of().filter(|p| p[0] == 0 && p[1] != 0).count();
    if zero_odd * 10 >= pairs * 4 && zero_even * 10 < pairs {
        Some(encoding_rs::UTF_16LE)
    } else if zero_even * 10 >= pairs * 4 && zero_odd * 10 < pairs {
        Some(encoding_rs::UTF_16BE)
    } else {
        None
    }
}

/// The encoding of `bytes`, which aren't all UTF-8: that one if most of what they have beyond ASCII is, or else chardetng's
/// guess for an older encoding, hinted by this PC's code page.
fn guess(bytes: &[u8], truncated: bool) -> &'static Encoding {
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    // ASCII says nothing of it, and a long log may begin with more of that than is looked at. The character before the
    // first other one counts: it tells a letter in a word from a sign on its own.
    let from = Encoding::ascii_valid_up_to(bytes).saturating_sub(1);
    let rest = &bytes[from..];
    let look = &rest[..rest.len().min(LOOK)];
    if is_nearly_utf8(look) {
        return encoding_rs::UTF_8;
    }
    detector.feed(look, !truncated && look.len() == rest.len());
    detector.guess(region_hint(), chardetng::Utf8Detection::Deny)
}

/// Whether more of the letters beyond ASCII in `bytes` can be read in UTF-8 than not. In an older encoding hardly any can;
/// in UTF-8 one is broken where a text was cut within it, or two were put together.
fn is_nearly_utf8(bytes: &[u8]) -> bool {
    let (mut good, mut broken) = (0, 0);
    for part in bytes.utf8_chunks() {
        good += part.valid().chars().filter(|letter| !letter.is_ascii()).count();
        broken += usize::from(!part.invalid().is_empty());
    }
    good > broken
}

/// A country domain chardetng takes as the region's hint, from Windows' code page for programs that
/// aren't Unicode (what old files on this PC were most likely saved in).
fn region_hint() -> Option<&'static [u8]> {
    let page = glint_win::locale::ansi_code_page();
    Some(match page {
        1256 => b"eg",
        1251 => b"ru",
        1253 => b"gr",
        1255 => b"il",
        932 => b"jp",
        936 => b"cn",
        949 => b"kr",
        950 => b"tw",
        874 => b"th",
        1254 => b"tr",
        1250 => b"cz",
        1257 => b"lt",
        1258 => b"vn",
        _ => return None,
    })
}

/// What is written in base64 in `text`. In XML its lines end in a line break, or in one written as `&#xA;`. None when
/// anything else is in it.
pub(crate) fn from_base64(text: &[u8]) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    // What was read and isn't a whole byte yet, and how many bits of it there are.
    let (mut read, mut bits) = (0_u32, 0_u32);
    let mut text = text.iter().copied();
    while let Some(letter) = text.next() {
        let value = match letter {
            b'A'..=b'Z' => letter - b'A',
            b'a'..=b'z' => letter - b'a' + 26,
            b'0'..=b'9' => letter - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'&' => {
                text.by_ref().find(|letter| *letter == b';')?;
                continue;
            }
            _ if letter.is_ascii_whitespace() => continue,
            _ => return None,
        };
        read = (read << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            let [.., byte] = (read >> bits).to_be_bytes();
            bytes.push(byte);
        }
    }
    Some(bytes)
}

/// Why a conversion to UTF-8 couldn't start.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The action that runs the conversion refused its input.
    #[error(transparent)]
    Action(#[from] actions::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// Why a file wasn't converted. The report has the text, in the interface's language.
#[derive(Debug, thiserror::Error)]
enum FileError {
    /// The encoding asked for isn't one Glint knows. Holds its name.
    #[error("{}", said(english!("Glint doesn't know the encoding “{encoding}”"), &[("encoding", .0.as_str())]))]
    UnknownEncoding(String),
    /// The file is binary.
    #[error("{}", said(english!("It isn't a text file"), &[]))]
    NotText,
    /// The file is in UTF-8 already.
    #[error("{}", said(english!("It's UTF-8 already"), &[]))]
    Utf8Already,
    /// The path names no file.
    #[error("{}", said(english!("It has no file name"), &[]))]
    NoName,
    /// The file couldn't be read, or what was made couldn't be written.
    #[error(transparent)]
    File(#[from] fsx::Error),
}

/// Convert to UTF-8: each file read as `encoding` (or as guessed, when None) and written as UTF-8,
/// with a byte order mark for CSV and TSV files (Excel reads UTF-8 by it). Line endings and the date stay.
///
/// # Errors
///
/// When `output` isn't valid, a file has nothing to convert, or the task fails; what couldn't be converted comes back
/// in the report.
pub async fn text_to_utf8(
    window: crate::host::Window,
    files: Vec<PathBuf>,
    encoding: Option<String>,
    output: Output,
    on_progress: Channel<Progress>,
) -> Result<Report, Error> {
    let owner = crate::shell::owner(&window);
    spawn_blocking(move || {
        let jobs: Vec<Job> = files.into_iter().map(Job::one).collect();
        let stop = AtomicBool::new(false);
        let report = actions::run(
            &actions::Batch {
                owner,
                tag: "utf8",
                at_once: 4,
                stop: &stop,
            },
            &jobs,
            &output,
            &|p| {
                let _ = on_progress.send(p);
            },
            |job, _part, work| {
                let path = &job.inputs[0];
                let bytes = std::fs::read(path).map_err(fsx::Error::File)?;
                let text = if let Some(label) = &encoding {
                    decode_as(&bytes, label, false).ok_or_else(|| FileError::UnknownEncoding(label.clone()))?
                } else {
                    let decoded = decode(&bytes, false);
                    if decoded.binary {
                        return Err(FileError::NotText);
                    }
                    if decoded.encoding == "UTF-8" {
                        return Err(FileError::Utf8Already);
                    }
                    decoded.text
                };
                let made = work.join(path.file_name().ok_or(FileError::NoName)?);
                let mut out = Vec::with_capacity(text.len() + 3);
                if bom_wanted(path) {
                    out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
                }
                out.extend_from_slice(text.as_bytes());
                std::fs::write(&made, out).map_err(fsx::Error::File)?;
                if let Ok(modified) = std::fs::metadata(path).and_then(|m| m.modified()) {
                    let dated = std::fs::File::options()
                        .write(true)
                        .open(&made)
                        .and_then(|f| f.set_modified(modified));
                    if let Err(error) = dated {
                        crate::crash::note(format_args!("couldn't set the date of {}: {error}", made.display()));
                    }
                }
                Ok(vec![made])
            },
        )?;
        Ok(report)
    })
    .await?
}

fn bom_wanted(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csv") || e.eq_ignore_ascii_case("tsv"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text_in_its_own_encoding() {
        // "مرحبا بالعالم، هذا ملف نصي قديم" in Windows-1256, as an Arabic Notepad saved it.
        let arabic = "مرحبا بالعالم، هذا ملف نصي قديم كتب بترميز ويندوز العربي.\r\nالسطر الثاني من الملف.";
        let (bytes, _, _) = encoding_rs::WINDOWS_1256.encode(arabic);
        let decoded = decode(&bytes, false);
        assert_eq!(
            (decoded.encoding, decoded.guessed, decoded.binary),
            ("windows-1256", true, false)
        );
        assert_eq!(decoded.text, arabic);

        // UTF-8, with and without its mark; UTF-16 with and without.
        let d = decode("نص عربي".as_bytes(), false);
        assert_eq!((d.encoding, d.guessed, d.text.as_str()), ("UTF-8", false, "نص عربي"));
        let mut marked = vec![0xEF, 0xBB, 0xBF];
        marked.extend_from_slice(b"abc");
        assert_eq!(decode(&marked, false).text, "abc");
        let utf16: Vec<u8> = "Hello, plain old text in UTF-16"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        let d = decode(&utf16, false);
        assert_eq!(
            (d.encoding, d.text.as_str()),
            ("UTF-16LE", "Hello, plain old text in UTF-16")
        );
        let mut bom16 = vec![0xFF, 0xFE];
        bom16.extend_from_slice(&utf16);
        assert_eq!(decode(&bom16, false).encoding, "UTF-16LE");

        // Binary stays binary; a chosen encoding decodes as told.
        assert!(decode(&[0x4D, 0x5A, 0x90, 0, 3, 0, 0, 0, 4, 0, 0, 0, 0xFF, 0xFF, 0, 0], false).binary);
        assert_eq!(decode_as(&bytes, "windows-1256", false).unwrap(), arabic);
        assert!(decode_as(&bytes, "no-such-encoding", false).is_none());
    }

    #[test]
    fn places_in_the_bytes_are_found_in_the_text() {
        // Two bytes for each of the two Chinese characters, which are three in UTF-8.
        let (bytes, _, _) = encoding_rs::GBK.encode("中a文b");
        let places = |places: &[usize]| places_in_text(&bytes, "GBK", places.iter().copied());
        assert_eq!(places(&[0, 1, 2, 3, 3, 4, 5, 6]), Some(vec![0, 0, 3, 4, 4, 4, 7, 8]));
        assert_eq!(places(&[2, 7]), None, "past the end");
    }

    /// Characters of one to four bytes in UTF-8, the last one a pair of surrogates in UTF-16.
    const MIXED: &str = "a é 汉 𐐷 مرحبا";

    /// `text` in UTF-16, with each number written as `bytes` does.
    fn utf16(text: &str, bytes: fn(u16) -> [u8; 2]) -> Vec<u8> {
        text.encode_utf16().flat_map(bytes).collect()
    }

    #[test]
    fn a_character_cut_at_the_end_of_a_read_is_left_out() {
        let encoded = |encoding: &'static Encoding, text| encoding.encode(text).0.into_owned();
        for (label, text, bytes) in [
            ("UTF-8", MIXED, MIXED.as_bytes().to_vec()),
            ("UTF-16LE", MIXED, utf16(MIXED, u16::to_le_bytes)),
            ("UTF-16BE", MIXED, utf16(MIXED, u16::to_be_bytes)),
            ("windows-1256", "مرحبا", encoded(encoding_rs::WINDOWS_1256, "مرحبا")),
            (
                "Shift_JIS",
                "日本語、テスト",
                encoded(encoding_rs::SHIFT_JIS, "日本語、テスト"),
            ),
            ("gb18030", "汉字 𐐷 é", encoded(encoding_rs::GB18030, "汉字 𐐷 é")),
            ("EUC-KR", "한국어", encoded(encoding_rs::EUC_KR, "한국어")),
        ] {
            assert_eq!(
                decode_as(&bytes, label, false).as_deref(),
                Some(text),
                "{label}, all of it"
            );
            for end in 0..=bytes.len() {
                let cut = decode_as(&bytes[..end], label, true).unwrap();
                assert!(text.starts_with(&cut), "{label}, its first {end} bytes: {cut:?}");
            }
        }
    }

    #[test]
    fn a_cut_character_does_not_change_what_the_text_is_taken_for() {
        for end in 0..=MIXED.len() {
            let decoded = decode(&MIXED.as_bytes()[..end], true);
            assert_eq!(
                (decoded.encoding, decoded.guessed),
                ("UTF-8", false),
                "its first {end} bytes"
            );
            assert!(MIXED.starts_with(&decoded.text), "{:?}", decoded.text);
        }
        // A file that ends inside a character isn't UTF-8.
        let half = &MIXED.as_bytes()[..3];
        assert_ne!(decode(half, false).encoding, "UTF-8");
        // With its mark a UTF-16 file is told by two bytes, and a third is half a character.
        let decoded = decode(&[0xFF, 0xFE, b'a'], true);
        assert_eq!((decoded.encoding, decoded.text.as_str()), ("UTF-16LE", ""));
    }

    /// Bug: all of it was read as an older encoding, in which each letter beyond ASCII is two wrong ones.
    #[test]
    fn a_broken_letter_leaves_the_rest_of_a_text_in_utf_8() {
        let mut log = "Grüße aus München\n".repeat(3).into_bytes();
        log.extend_from_slice(b"M\xc3, cut within a letter");
        let read = decode(&log, false);
        assert_eq!((read.encoding, read.guessed), ("UTF-8", false));
        assert!(
            read.text.ends_with("München\nM\u{fffd}, cut within a letter"),
            "{}",
            read.text
        );
        // Two bytes that are a letter of UTF-8 come by chance in an older encoding.
        let (bytes, _, _) = encoding_rs::WINDOWS_1252.encode("Größe: Ã¤ für München");
        assert_eq!(decode(&bytes, false).encoding, "windows-1252");
    }

    #[test]
    fn utf_32_is_told_by_its_mark() {
        for (name, mark, bytes) in [
            ("UTF-32LE", [0xFF, 0xFE, 0, 0], u32::to_le_bytes as fn(u32) -> [u8; 4]),
            ("UTF-32BE", [0, 0, 0xFE, 0xFF], u32::to_be_bytes),
        ] {
            let body = MIXED.chars().flat_map(|c| bytes(u32::from(c)));
            let file: Vec<u8> = mark.into_iter().chain(body).collect();
            let decoded = decode(&file, false);
            assert_eq!(
                (decoded.encoding, decoded.guessed, decoded.binary),
                (name, false, false)
            );
            assert_eq!(decoded.text, MIXED);
            // What Convert to UTF-8 reads it with.
            assert_eq!(decode_as(&file, name, false).as_deref(), Some(MIXED));
            // Cut inside a character, and with a number that is none.
            assert_eq!(decode(&file[..file.len() - 1], true).text, "a é 汉 𐐷 مرحب");
            let surrogate = [&mark[..], &bytes(0xD800)].concat();
            assert_eq!(decode(&surrogate, false).text, "\u{FFFD}");
        }
        // Without one it can't be told from other zero bytes.
        assert!(decode(&[b'a', 0, 0, 0, b'b', 0, 0, 0], false).binary);
        assert_eq!(decode_as(b"abc", "UTF-32LE", false), None);
    }

    #[test]
    fn the_guess_looks_at_the_text_past_a_long_start_of_plain_ascii() {
        let cyrillic = "Журнал: соединение закрыто, повторная попытка через минуту.";
        let (bytes, _, _) = encoding_rs::WINDOWS_1251.encode(cyrillic);
        let mut log = b"connected\n".repeat(LOOK / 10 + 1);
        assert!(log.len() > LOOK);
        let plain = log.len();
        log.extend_from_slice(&bytes);
        let decoded = decode(&log, false);
        assert_eq!((decoded.encoding, decoded.guessed), ("windows-1251", true));
        assert_eq!(decoded.text.get(plain..), Some(cyrillic));
    }

    /// Why a file wasn't converted is said in the interface's language.
    #[test]
    fn why_a_file_was_not_converted_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let said = speaking(Language::Pseudo, || {
            [
                FileError::UnknownEncoding("no-such-encoding".into()),
                FileError::NotText,
                FileError::Utf8Already,
                FileError::NoName,
            ]
            .map(|error| error.to_string())
        });
        for text in said {
            assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
        }
    }
}
