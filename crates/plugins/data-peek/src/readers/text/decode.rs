//! The text of a file, in whatever way its characters are written.

use crate::data::blocks::Reading;
use crate::data::bytes::{is_no_text, is_utf8};
use encoding_rs::{Decoder, Encoding};
use glint_plugin::fault::{Done, Fault};
use glint_plugin::files::PiecesAhead;
use glint_plugin::{js, now, say};
use std::sync::Arc;

/// How many bytes at the beginning tell what is in a file.
const HEAD: u64 = 1 << 20;

/// What older programs write in a region, by its language. Everywhere else it is windows-1252.
const OLD: [(&str, &str); 14] = [
    ("ar", "windows-1256"),
    ("bg", "windows-1251"),
    ("cs", "windows-1250"),
    ("el", "windows-1253"),
    ("he", "windows-1255"),
    ("hu", "windows-1250"),
    ("ja", "shift_jis"),
    ("ko", "euc-kr"),
    ("pl", "windows-1250"),
    ("ru", "windows-1251"),
    ("th", "windows-874"),
    ("tr", "windows-1254"),
    ("uk", "windows-1251"),
    ("zh", "gb18030"),
];

/// How the characters of a file are written.
#[derive(Debug, Clone, Copy)]
pub struct Written {
    /// What it is called: "utf-8".
    pub name: &'static str,
    encoding: &'static Encoding,
}

impl Written {
    fn by(name: &'static str) -> Self {
        let encoding = Encoding::for_label(name.as_bytes()).unwrap_or(encoding_rs::UTF_8);
        Self { name, encoding }
    }

    /// As people write it: "UTF-8", "Windows-1252".
    #[must_use]
    pub fn title(&self) -> String {
        self.name.to_uppercase().replace("WINDOWS", "Windows")
    }

    /// The encoding of a text from its first bytes.
    fn of(head: &[u8]) -> Self {
        let byte = |at: usize| head.get(at).copied();
        // Either there is a mark at the beginning, or every other byte of the first letters is 0.
        if head.starts_with(&[0xff, 0xfe]) || (byte(1) == Some(0) && byte(3) == Some(0)) {
            return Self::by("utf-16le");
        }
        if head.starts_with(&[0xfe, 0xff]) || (byte(0) == Some(0) && byte(2) == Some(0)) {
            return Self::by("utf-16be");
        }
        if is_utf8(head) {
            return Self::by("utf-8");
        }
        let app = now::app();
        let language = js::first(&app.region, 2);
        let old = OLD.iter().find(|(own, _)| *own == language);
        Self::by(old.map_or("windows-1252", |(_, name)| name))
    }
}

/// The first part of a file as a text, and how its characters are written.
///
/// # Errors
///
/// When it is no text.
pub fn beginning_of(file: &Reading) -> Done<(Written, String)> {
    let bytes = file.home.bytes(&file.item, 0, Some(HEAD))?;
    let written = Written::of(&bytes);
    let mut text = String::new();
    decode(
        &mut written.encoding.new_decoder_with_bom_removal(),
        &bytes,
        false,
        &mut text,
    );
    let others = text.chars().filter(|letter| is_no_text(*letter)).count();
    if others * 100 > js::length(&text) {
        return Err(Fault::said(say!("This is no text, so there is no table in it")));
    }
    Ok((written, text))
}

fn decode(decoder: &mut Decoder, mut bytes: &[u8], is_last: bool, to: &mut String) {
    loop {
        let room = decoder
            .max_utf8_buffer_length(bytes.len())
            .unwrap_or(bytes.len())
            .max(16);
        to.reserve(room);
        let (end, read, _) = decoder.decode_to_string(bytes, to, is_last);
        bytes = bytes.get(read..).unwrap_or_default();
        if end == encoding_rs::CoderResult::InputEmpty {
            return;
        }
    }
}

/// How many bytes a row can have. If much is nested in it, it takes several times as many to look into it.
pub const LONGEST_ROW: usize = 1 << 25;

/// How many bytes become a text at once.
const PART: usize = 1 << 17;

/// The text of a file, one part after another.
pub struct Texts {
    pieces: PiecesAhead,
    decoder: Decoder,
    piece: Arc<[u8]>,
    at: usize,
    is_over: bool,
}

impl Texts {
    /// Begins at the beginning of the file.
    #[must_use]
    pub fn of(file: &Reading, written: Written) -> Self {
        Self {
            pieces: file.home.pieces(&file.item, 0),
            decoder: written.encoding.new_decoder_with_bom_removal(),
            piece: Arc::from([]),
            at: 0,
            is_over: false,
        }
    }

    /// Puts the next part behind a text. Whether there can be more.
    ///
    /// # Errors
    ///
    /// When the file can't be read.
    pub fn read(&mut self, to: &mut String) -> Done<bool> {
        if self.is_over {
            return Ok(false);
        }
        if self.at >= self.piece.len() {
            self.at = 0;
            let Some(piece) = self.pieces.next()? else {
                self.is_over = true;
                decode(&mut self.decoder, &[], true, to);
                return Ok(false);
            };
            self.piece = piece;
        }
        let end = (self.at + PART).min(self.piece.len());
        decode(
            &mut self.decoder,
            self.piece.get(self.at..end).unwrap_or_default(),
            false,
            to,
        );
        self.at = end;
        Ok(true)
    }
}
