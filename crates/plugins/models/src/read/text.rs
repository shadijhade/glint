//! Reads texts as bytes. A model can have hundreds of megabytes of them, and making a text of each number takes longest.

use super::Source;
use crate::memory::extend;
use crate::pause::Pause;
use glint_num::nearest_f64;
use glint_plugin::fault::Done;
use glint_plugin::files::PiecesAhead;
use glint_plugin::{letters, math};
use memchr::{memchr, memrchr};
use std::sync::Arc;

const LINE_END: u8 = b'\n';
const RETURN: u8 = b'\r';
const BLANK: u8 = b' ';
const BACKSLASH: u8 = b'\\';

/// A number with up to so many digits is exact, and what is behind them doesn't change a point's place.
const MOST_EXACT: f64 = 9e14;

/// The powers of ten that are exact.
const POWERS: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20,
    1e21, 1e22,
];

/// What some programs put in front of a text, to say that it is UTF-8.
const MARK: [u8; 3] = [0xef, 0xbb, 0xbf];

/// So many bytes of a text are looked at together. How its lines end can change from one such part to the next.
const PART: usize = 64 << 10;

/// The parts of a text file, each with whole lines.
pub struct Lines<'a> {
    pieces: PiecesAhead<'a>,
    pause: Pause<'a>,
    size: f64,
    done: u64,
    /// What was read last, and how much of it is in a part.
    piece: Arc<[u8]>,
    given: usize,
    /// The part, and behind it the line that hasn't ended.
    held: Vec<u8>,
    end: usize,
    /// So many bytes of it have no CR in them.
    plain: usize,
    is_over: bool,
}

impl<'a> Lines<'a> {
    /// The lines of a file from the byte at `from` on.
    pub fn of(source: &Source<'a>, from: u64) -> Done<Self> {
        let is_marked = source.bytes(from, MARK.len() as u64)? == MARK;
        let begin = if is_marked { from + MARK.len() as u64 } else { from };
        Ok(Self {
            pieces: source.home.pieces(source.item, begin),
            pause: source.pause,
            size: source.item.size,
            done: begin,
            piece: Arc::default(),
            given: 0,
            held: Vec::new(),
            end: 0,
            plain: 0,
            is_over: false,
        })
    }

    /// The part that was read last. It ends with a line.
    #[must_use]
    pub fn part(&self) -> &[u8] {
        &self.held[..self.end]
    }

    /// Reads the next part, if there is one.
    pub fn read(&mut self) -> Done<bool> {
        if self.is_over {
            return Ok(false);
        }
        self.held.drain(..self.end);
        self.plain = self.plain.saturating_sub(self.end);
        self.end = 0;
        while self.end == 0 {
            if self.given == self.piece.len() {
                let Some(piece) = self.pieces.next()? else {
                    self.is_over = true;
                    // The second one is for a text whose last line ends with a \ and has nothing to go on with.
                    extend(&mut self.held, &[LINE_END; 2])?;
                    self.end = self.held.len();
                    return Ok(true);
                };
                (self.piece, self.given) = (piece, 0);
            }
            let part = &self.piece[self.given..self.piece.len().min(self.given + PART)];
            self.given += part.len();
            self.done += part.len() as u64;
            (self.pause)(nearest_f64(self.done), self.size)?;
            let before = self.held.len();
            extend(&mut self.held, part)?;
            // Where no line ended before, only one of the new ones can.
            if self.end_lines() || memchr(LINE_END, &self.held[before..]).is_some() {
                self.end = end_of_lines(&self.held);
            }
        }
        Ok(true)
    }

    /// Gives the part the line ends of today, if it comes from an old Mac, where each was a CR alone. It says whether it has.
    fn end_lines(&mut self) -> bool {
        let Some(at) = memchr(RETURN, &self.held[self.plain..]) else {
            self.plain = self.held.len();
            return false;
        };
        self.plain += at;
        if self.held.get(self.plain + 1).is_none_or(|next| *next == LINE_END) {
            return false;
        }
        for byte in &mut self.held[self.plain..] {
            if *byte == RETURN {
                *byte = LINE_END;
            }
        }
        self.plain = self.held.len();
        true
    }
}

/// Where the last whole line ends in `bytes`, or 0. One with a \ at its end goes on in the next.
fn end_of_lines(bytes: &[u8]) -> usize {
    let mut rest = bytes;
    while let Some(end) = memrchr(LINE_END, rest) {
        rest = &bytes[..end];
        if !rest.strip_suffix(&[RETURN]).unwrap_or(rest).ends_with(&[BACKSLASH]) {
            return end + 1;
        }
    }
    0
}

/// Goes through the words and numbers of a text. The text has to end with a line.
#[derive(Debug, Clone, Copy)]
pub struct Words<'a> {
    /// The text.
    pub bytes: &'a [u8],
    /// How far it has gone.
    pub at: usize,
}

impl<'a> Words<'a> {
    /// Begins with a text.
    #[must_use]
    pub const fn of(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    /// The character that is so far `ahead`. Behind the text there are only ends of lines.
    #[must_use]
    pub fn ahead(&self, ahead: usize) -> u8 {
        self.bytes.get(self.at + ahead).copied().unwrap_or(LINE_END)
    }

    /// Whether there is nothing left.
    #[must_use]
    pub const fn is_at_end(&self) -> bool {
        self.at >= self.bytes.len()
    }

    /// Whether there is nothing left in the line.
    pub fn is_at_line_end(&mut self) -> bool {
        self.next() == LINE_END
    }

    /// Goes to the next word of the line, and gives its first character. A \ at its end joins the next line to it.
    #[expect(clippy::should_implement_trait, reason = "it goes to a word, and gives no item")]
    pub fn next(&mut self) -> u8 {
        loop {
            while self.ahead(0) <= BLANK && self.ahead(0) != LINE_END {
                self.at += 1;
            }
            let here = self.ahead(0);
            let end = if self.ahead(1) == RETURN { 2 } else { 1 };
            if here != BACKSLASH || self.ahead(end) != LINE_END || self.at + end >= self.bytes.len() {
                return here;
            }
            self.at += end + 1;
        }
    }

    /// Goes over `count` characters.
    pub fn after(&mut self, count: usize) -> &mut Self {
        self.at += count;
        self
    }

    /// Goes to the beginning of the next line.
    pub fn next_line(&mut self) {
        while self.ahead(0) != LINE_END {
            self.at += 1;
        }
        self.at += 1;
    }

    /// The word that begins here. It is empty at the end of the line.
    pub fn word(&mut self) -> &'a [u8] {
        self.next();
        let from = self.at;
        self.over_word();
        self.bytes.get(from..self.at).unwrap_or_default()
    }

    /// What is left of the line, without the blanks around it.
    pub fn rest(&mut self) -> String {
        let from = self.at;
        while self.ahead(0) != LINE_END {
            self.at += 1;
        }
        let rest = text_of(self.bytes.get(from..self.at).unwrap_or_default());
        letters::trimmed(&rest).to_owned()
    }

    /// The number that stands here, or NaN when that is none. A comma is as good as a point.
    pub fn number(&mut self) -> f64 {
        let first = self.next();
        let is_less = first == b'-';
        if is_less || first == b'+' {
            self.at += 1;
        }
        let from = self.at;
        let (mut value, mut power) = (0.0, 0_i32);
        while let digit @ b'0'..=b'9' = self.ahead(0) {
            if value < MOST_EXACT {
                value = with_digit(value, digit);
            } else {
                power = power.saturating_add(1);
            }
            self.at += 1;
        }
        let mut digits = self.at - from;
        if matches!(self.ahead(0), b'.' | b',') {
            self.at += 1;
            let begin = self.at;
            while let digit @ b'0'..=b'9' = self.ahead(0) {
                if value < MOST_EXACT {
                    value = with_digit(value, digit);
                    power -= 1;
                }
                self.at += 1;
            }
            digits += self.at - begin;
        }
        if digits == 0 {
            // It is a word such as "nan".
            self.over_word();
            return f64::NAN;
        }
        if matches!(self.ahead(0), b'e' | b'E') {
            power = power.saturating_add(self.power());
        }
        let size = match usize::try_from(power.unsigned_abs()) {
            Ok(0) => value,
            Ok(under @ 1..=22) if power < 0 => value / POWERS[under],
            _ => value * math::pow(10.0, f64::from(power)),
        };
        if is_less { -size } else { size }
    }

    /// Three numbers one after another.
    pub fn three(&mut self) -> [f64; 3] {
        [self.number(), self.number(), self.number()]
    }

    /// The power of ten behind the e that stands here.
    fn power(&mut self) -> i32 {
        self.at += 1;
        let is_less = self.ahead(0) == b'-';
        if is_less || self.ahead(0) == b'+' {
            self.at += 1;
        }
        let mut power = 0;
        while let digit @ b'0'..=b'9' = self.ahead(0) {
            power = (power * 10 + i32::from(digit - b'0')).min(999);
            self.at += 1;
        }
        if is_less { -power } else { power }
    }

    fn over_word(&mut self) {
        while self.ahead(0) > BLANK {
            self.at += 1;
        }
    }
}

/// A number with one more `digit` behind it. Above 9e15 the steps in between are rounded, so they stand as they are.
fn with_digit(value: f64, digit: u8) -> f64 {
    value * 10.0 + f64::from(digit) - f64::from(b'0')
}

/// What bytes say as UTF-8, or as Windows' old code page where they aren't that.
#[must_use]
pub fn text_of(bytes: &[u8]) -> String {
    let unmarked = bytes.strip_prefix(&MARK).unwrap_or(bytes);
    match std::str::from_utf8(unmarked) {
        Ok(text) if !text.contains(char::REPLACEMENT_CHARACTER) => text.to_owned(),
        _ => bytes.iter().map(|byte| old_letter(*byte)).collect(),
    }
}

/// The letter of a byte in Windows' old code page.
fn old_letter(byte: u8) -> char {
    const OTHERS: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘',
        '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9f => OTHERS[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

/// An address with its blanks and other signs as they are in a file's name. One that is written wrongly stays as it is.
#[must_use]
pub fn decoded(address: &str) -> String {
    let mut bytes = Vec::with_capacity(address.len());
    let mut rest = address.as_bytes();
    while let [first, behind @ ..] = rest {
        if *first != b'%' {
            bytes.push(*first);
            rest = behind;
            continue;
        }
        // All bytes of a letter have to be written so.
        let Some(lead) = byte_in(rest) else {
            return address.to_owned();
        };
        let count = match lead.leading_ones() {
            0 => 1,
            count @ 2..=4 => count as usize,
            _ => return address.to_owned(),
        };
        let letter: Option<Vec<u8>> = (0..count).map(|number| byte_in(rest.get(number * 3..)?)).collect();
        match letter.filter(|letter| std::str::from_utf8(letter).is_ok()) {
            Some(letter) => bytes.extend_from_slice(&letter),
            None => return address.to_owned(),
        }
        rest = &rest[count * 3..];
    }
    String::from_utf8(bytes).unwrap_or_else(|_| address.to_owned())
}

/// The byte that `%7A` is, if it stands there.
fn byte_in(written: &[u8]) -> Option<u8> {
    let [b'%', high, low, ..] = written else { return None };
    let digit = |sign: u8| char::from(sign).to_digit(16);
    u8::try_from(digit(*high)? * 16 + digit(*low)?).ok()
}
