//! What a text file has besides its text: its encoding, its byte order mark and what its lines end in.

use super::lines::Ends;
use super::{NotEdited, NotSaved};
use crate::textenc::{decode, decode_as};
use encoding_rs::{Encoder, EncoderResult, Encoding};

/// The byte order marks, and the encodings that they are of. UTF-32's come first: its little-endian one begins as UTF-16's
/// does.
const MARKS: [(&[u8], Coding); 5] = [
    (&[0xFF, 0xFE, 0, 0], Coding::Utf32(u32::to_le_bytes)),
    (&[0, 0, 0xFE, 0xFF], Coding::Utf32(u32::to_be_bytes)),
    (&[0xEF, 0xBB, 0xBF], Coding::Utf8),
    (&[0xFF, 0xFE], Coding::Utf16(u16::to_le_bytes)),
    (&[0xFE, 0xFF], Coding::Utf16(u16::to_be_bytes)),
];

/// How characters are written.
#[derive(Clone, Copy)]
enum Coding {
    Utf8,
    /// With the two bytes of a unit in the order that the function gives.
    Utf16(fn(u16) -> [u8; 2]),
    Utf32(fn(u32) -> [u8; 4]),
    /// One that isn't Unicode's.
    Older(&'static Encoding),
}

impl Coding {
    /// The one of this name, as [`decode`] tells it. None for one that nothing is written in.
    fn named(name: &str) -> Option<Self> {
        match name {
            "UTF-8" => Some(Self::Utf8),
            "UTF-16LE" => Some(Self::Utf16(u16::to_le_bytes)),
            "UTF-16BE" => Some(Self::Utf16(u16::to_be_bytes)),
            "UTF-32LE" => Some(Self::Utf32(u32::to_le_bytes)),
            "UTF-32BE" => Some(Self::Utf32(u32::to_be_bytes)),
            _ => {
                let encoding = Encoding::for_label(name.as_bytes())?;
                // One that is only read is written as another.
                (encoding.output_encoding() == encoding).then_some(Self::Older(encoding))
            }
        }
    }

    /// Writes `text` after what is in `bytes`.
    ///
    /// # Errors
    ///
    /// The first character that it doesn't have.
    fn write(self, text: &str, bytes: &mut Vec<u8>) -> Result<(), char> {
        match self {
            Self::Utf8 => bytes.extend_from_slice(text.as_bytes()),
            Self::Utf16(unit) => bytes.extend(text.encode_utf16().flat_map(unit)),
            Self::Utf32(number) => bytes.extend(text.chars().flat_map(|letter| number(u32::from(letter)))),
            Self::Older(encoding) => return write_on(&mut encoding.new_encoder(), text, bytes),
        }
        Ok(())
    }
}

/// Writes `text` with `encoder` after what is in `bytes`.
///
/// # Errors
///
/// The first character that the encoding doesn't have.
fn write_on(encoder: &mut Encoder, text: &str, bytes: &mut Vec<u8>) -> Result<(), char> {
    let mut rest = text;
    loop {
        let (result, read) = encoder.encode_from_utf8_to_vec_without_replacement(rest, bytes, true);
        rest = rest.get(read..).unwrap_or_default();
        match result {
            EncoderResult::InputEmpty => return Ok(()),
            EncoderResult::OutputFull => {
                let room = encoder.max_buffer_length_from_utf8_without_replacement(rest.len());
                // The worst case is None past what memory can hold.
                bytes.reserve(room.unwrap_or(usize::MAX));
            }
            EncoderResult::Unmappable(letter) => return Err(letter),
        }
    }
}

/// How a text is written into its file.
#[derive(Clone)]
pub(super) struct Form {
    coding: Coding,
    /// The encoding's name.
    name: &'static str,
    /// The byte order mark, if the file has one.
    mark: &'static [u8],
    ends: Ends,
}

impl std::fmt::Debug for Form {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mixed = matches!(self.ends, Ends::Mixed(..));
        f.debug_struct("Form")
            .field("encoding", &self.name)
            .field("mark", &self.mark)
            .field("mixed_ends", &mixed)
            .finish_non_exhaustive()
    }
}

impl Form {
    /// The text in `bytes`, each line ended by `\n` alone, and how to write it so that `bytes` come out again. It is read as
    /// `encoding`, or as detected without one.
    ///
    /// # Errors
    ///
    /// When it isn't text, or other bytes would come out.
    pub(super) fn of(bytes: &[u8], encoding: Option<&str>) -> Result<(String, Self), NotEdited> {
        let detected = decode(bytes, false);
        let chosen = encoding.and_then(|label| {
            // The label of UTF-32 is known to `decode` alone.
            let name = Encoding::for_label(label.as_bytes()).map_or(detected.encoding, Encoding::name);
            Some((decode_as(bytes, label, false)?, name))
        });
        let (text, name) = match chosen {
            Some(chosen) => chosen,
            None if detected.binary => return Err(NotEdited::NotText),
            None => (detected.text, detected.encoding),
        };
        let unreadable = || NotEdited::Unreadable(name.to_owned());
        let coding = Coding::named(name).ok_or_else(unreadable)?;
        let mark = MARKS.iter().find(|(mark, _)| bytes.starts_with(mark));
        let mark = mark.map_or(&[][..], |(mark, _)| mark);
        let (lines, ends) = Ends::of(&text);
        // The mark of another encoding than the one chosen is a part of the text, or of nothing that can be read.
        for mark in [mark, &[]] {
            let form = Self {
                coding,
                name,
                mark,
                ends: ends.clone(),
            };
            if form.write(&lines).is_ok_and(|written| written == bytes) {
                return Ok((lines, form));
            }
        }
        Err(unreadable())
    }

    /// The same in UTF-8, with its mark, by which every program tells it.
    pub(super) fn in_utf8(self) -> Self {
        let [.., (mark, coding), _, _] = MARKS;
        Self {
            coding,
            name: "UTF-8",
            mark,
            ..self
        }
    }

    /// The bytes of the file with `text` in it, whose lines end in `\n`.
    ///
    /// # Errors
    ///
    /// When the encoding doesn't have one of its characters.
    pub(super) fn write(&self, text: &str) -> Result<Vec<u8>, NotSaved> {
        let text = self.ends.put_in(text);
        let mut bytes = Vec::with_capacity(self.mark.len() + text.len());
        bytes.extend_from_slice(self.mark);
        let written = self.coding.write(&text, &mut bytes);
        written.map_err(|letter| NotSaved::NoSuchLetter {
            letter,
            encoding: self.name,
        })?;
        Ok(bytes)
    }

    /// The form of the file once `text` was written into it.
    pub(super) fn written_with(self, text: &str) -> Self {
        let ends = match &self.ends {
            Ends::All(_) => self.ends,
            Ends::Mixed(..) => Ends::of(&self.ends.put_in(text)).1,
        };
        Self { ends, ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// `text` as `name` has it, after `mark`.
    fn bytes_of(text: &str, name: &str, mark: &[u8]) -> Vec<u8> {
        let mut bytes = mark.to_vec();
        Coding::named(name).unwrap().write(text, &mut bytes).unwrap();
        bytes
    }

    #[test]
    fn a_file_keeps_its_encoding_its_mark_and_its_line_ends() {
        let latin = "Hello, a plain old text\r\nin two lines";
        let arabic = "مرحبا بالعالم، هذا ملف نصي قديم\r\nالسطر الثاني من الملف";
        for (text, name, mark) in [
            (arabic, "UTF-8", &[][..]),
            (arabic, "UTF-8", &[0xEF, 0xBB, 0xBF]),
            (arabic, "UTF-16LE", &[0xFF, 0xFE]),
            (arabic, "UTF-16BE", &[0xFE, 0xFF]),
            (latin, "UTF-16LE", &[]),
            (latin, "UTF-16BE", &[]),
            (arabic, "UTF-32LE", &[0xFF, 0xFE, 0, 0]),
            (arabic, "UTF-32BE", &[0, 0, 0xFE, 0xFF]),
            (arabic, "windows-1256", &[]),
        ] {
            let bytes = bytes_of(text, name, mark);
            let (lines, form) = Form::of(&bytes, None).unwrap();
            assert_eq!((form.name, form.mark), (name, mark));
            assert_eq!(lines, text.replace("\r\n", "\n"));
            let more = form.write(&format!("{lines}\nx")).unwrap();
            assert_eq!(more, bytes_of(&format!("{text}\r\nx"), name, mark), "{name}");
        }
    }

    #[test]
    fn a_chosen_encoding_is_the_one_it_is_written_in() {
        let bytes = bytes_of("Привет, мир", "windows-1251", &[]);
        let (lines, form) = Form::of(&bytes, Some("windows-1251")).unwrap();
        assert_eq!((lines.as_str(), form.name), ("Привет, мир", "windows-1251"));
        assert_eq!(form.write(&lines).unwrap(), bytes);
        let marked = bytes_of("né", "UTF-32LE", &[0xFF, 0xFE, 0, 0]);
        assert_eq!(Form::of(&marked, Some("UTF-32LE")).unwrap().0, "né");
    }

    #[test]
    fn what_would_come_out_differently_is_not_edited() {
        // A letter of UTF-8 that is cut, among good ones.
        let broken = [b"d\xC3\xA9j\xC3\xA0 vu, ".as_slice(), b"\xC3", b" caf\xC3\xA9"].concat();
        assert!(matches!(Form::of(&broken, None), Err(NotEdited::Unreadable(name)) if name == "UTF-8"));
        // Half a unit at the end, and half a pair.
        for end in [&[0x41][..], &[0, 0xD8]] {
            let bytes = [&[0xFF, 0xFE, 0x41, 0], end].concat();
            assert!(matches!(Form::of(&bytes, None), Err(NotEdited::Unreadable(_))));
        }
        assert!(matches!(Form::of(b"MZ\0\0\x01\0\0\0", None), Err(NotEdited::NotText)));
    }

    #[test]
    fn a_letter_that_the_encoding_lacks_is_named() {
        let bytes = bytes_of("déjà", "windows-1252", &[]);
        let (_, form) = Form::of(&bytes, Some("windows-1252")).unwrap();
        let refused = form.write("déjà ś").unwrap_err();
        assert!(matches!(
            refused,
            NotSaved::NoSuchLetter {
                letter: 'ś',
                encoding: "windows-1252"
            }
        ));
        let in_utf8 = form.in_utf8().write("déjà ś").unwrap();
        assert_eq!(in_utf8, "\u{FEFF}déjà ś".as_bytes());
    }

    proptest! {
        /// Whatever is in the file: what is edited is written as it was.
        #[test]
        fn every_file_that_is_edited_comes_out_as_it_was(
            bytes in prop_oneof![
                proptest::collection::vec(any::<u8>(), 0..60),
                proptest::collection::vec(prop_oneof![Just(b'\r'), Just(b'\n'), Just(b'a'), Just(0xE9), Just(0)], 0..60),
            ],
            label in proptest::option::of(prop_oneof![
                Just("UTF-8"), Just("windows-1252"), Just("Shift_JIS"), Just("GBK"), Just("ISO-2022-JP"), Just("UTF-16LE"),
            ]),
        ) {
            if let Ok((lines, form)) = Form::of(&bytes, label) {
                prop_assert_eq!(form.write(&lines).unwrap(), bytes);
            }
        }
    }
}
