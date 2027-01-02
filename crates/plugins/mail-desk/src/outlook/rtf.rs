//! Reads RTF, by which Outlook says how a text looks. Most of it is HTML in disguise (MS-OXRTFEX), and that comes out as
//! it was. Of all other RTF only the text is taken.

use crate::bytes::charsets::text_in_page;
use crate::bytes::{characters, part};
use crate::mail::message::Body;
use glint_plugin::js;
use std::collections::HashMap;

enum Token<'a> {
    Open,
    Close,
    Text(&'a [u8]),
    /// What a letter was written as by its number.
    Letter(u8),
    /// `\par`, or `\f12` with a number.
    Word(&'a str, Option<i64>),
}

const fn is_special(byte: u8) -> bool {
    matches!(byte, b'\\' | b'{' | b'}' | b'\n' | b'\r' | 0)
}

/// The next part of the text at `at`, and where it goes on. Ends of lines mean nothing.
fn token_at(rtf: &[u8], at: usize) -> Option<(Token<'_>, usize)> {
    let begin = at
        + rtf
            .get(at..)?
            .iter()
            .position(|byte| !matches!(byte, b'\n' | b'\r' | 0))?;
    Some(match rtf.get(begin)? {
        b'\\' => command_at(rtf, begin + 1),
        b'{' => (Token::Open, begin + 1),
        b'}' => (Token::Close, begin + 1),
        _ => {
            let length = rtf.get(begin..)?.iter().take_while(|byte| !is_special(**byte)).count();
            (Token::Text(part(rtf, begin, begin + length)), begin + length)
        }
    })
}

/// What begins with the backslash before `at`, and where the text goes on.
fn command_at(rtf: &[u8], at: usize) -> (Token<'_>, usize) {
    let rest = part(rtf, at, usize::MAX);
    if rest.first() == Some(&b'\'') {
        let code = js::to_uint32(js::parse_hex(&characters(part(rest, 1, 3))));
        let [.., letter] = code.to_be_bytes();
        // What is no number is a "?".
        return (Token::Letter(if code == 0 { b'?' } else { letter }), at + 3);
    }
    // No command is longer, and no number either.
    let length = rest
        .iter()
        .take(32)
        .take_while(|byte| byte.is_ascii_alphabetic())
        .count();
    let word = |from: usize, to: usize| std::str::from_utf8(part(rest, from, to)).unwrap_or_default();
    if length == 0 {
        return (Token::Word(word(0, 1), None), at + 1);
    }
    let sign = usize::from(rest.get(length) == Some(&b'-'));
    let digits = rest
        .iter()
        .skip(length + sign)
        .take(10)
        .take_while(|byte| byte.is_ascii_digit())
        .count();
    let end = if digits > 0 { length + sign + digits } else { length };
    let number = word(length, end).parse().ok();
    // Behind this there are bytes of a picture.
    let skipped = if word(0, length) == "bin" {
        number.and_then(|number| usize::try_from(number).ok()).unwrap_or(0)
    } else {
        0
    };
    let space = usize::from(rest.get(end) == Some(&b' '));
    (Token::Word(word(0, length), number), at + end + space + skipped)
}

/// What holds up to the end of a group.
#[derive(Clone, Copy)]
struct State {
    font: Option<i64>,
    /// How many signs stand behind a letter in Unicode for programs that don't know that.
    instead: usize,
    /// Whether the group has something else than the text.
    is_skipped: bool,
    /// Whether only a program that doesn't know of the HTML needs it.
    is_for_others: bool,
}

struct Reading {
    state: State,
    outer: Vec<State>,
    /// The code pages of the fonts.
    fonts: HashMap<i64, u32>,
    /// The code page of all that has no font with one of its own.
    page: u32,
    is_html: bool,
    /// Whether the next word names a group that not all programs know.
    is_starred: bool,
    /// How many signs are still passed over.
    left: usize,
    /// Bytes of the text that aren't letters yet: a letter can be made of two of them.
    held: Vec<u8>,
    text: String,
    /// The first half of a letter that stands in two words.
    half: Option<u16>,
}

/// What a text in RTF says, as HTML if it is that in disguise.
#[must_use]
pub fn read_rtf(rtf: &[u8]) -> Body {
    let mut reading = Reading {
        state: State {
            font: None,
            instead: 1,
            is_skipped: false,
            is_for_others: false,
        },
        outer: Vec::new(),
        fonts: HashMap::new(),
        page: 1_252,
        is_html: false,
        is_starred: false,
        left: 0,
        held: Vec::new(),
        text: String::new(),
        half: None,
    };
    let mut at = 0;
    while let Some((token, next)) = token_at(rtf, at) {
        reading.take(&token);
        at = next;
    }
    reading.release();
    reading.end_half();
    let text = reading.text;
    if reading.is_html {
        Body {
            html: Some(text),
            plain: None,
        }
    } else {
        Body {
            html: None,
            plain: Some(text),
        }
    }
}

/// Words that stand for signs.
fn sign_of(word: &str) -> Option<&'static str> {
    Some(match word {
        "par" | "line" | "sect" | "page" | "row" => "\n",
        "tab" | "cell" | "nestcell" => "\t",
        "lquote" => "‘",
        "rquote" => "’",
        "ldblquote" => "“",
        "rdblquote" => "”",
        "bullet" => "•",
        "endash" => "–",
        "emdash" => "—",
        "~" => "\u{a0}",
        "_" => "\u{2011}",
        "\\" => "\\",
        "{" => "{",
        "}" => "}",
        _ => return None,
    })
}

/// Groups with something else than the text.
const OTHERS: [&str; 15] = [
    "fonttbl",
    "colortbl",
    "stylesheet",
    "info",
    "pict",
    "object",
    "header",
    "headerf",
    "headerl",
    "headerr",
    "footer",
    "footerf",
    "footerl",
    "footerr",
    "footnote",
];

/// Windows' code page for the charset of a font.
fn page_of(charset: i64) -> Option<u32> {
    Some(match charset {
        0 => 1_252,
        77 => 10_000,
        128 => 932,
        129 => 949,
        134 => 936,
        136 => 950,
        161 => 1_253,
        162 => 1_254,
        163 => 1_258,
        177 => 1_255,
        178 => 1_256,
        186 => 1_257,
        204 => 1_251,
        222 => 874,
        238 => 1_250,
        _ => return None,
    })
}

impl Reading {
    const fn is_shown(&self) -> bool {
        !(self.state.is_skipped || self.is_html && self.state.is_for_others)
    }

    fn take(&mut self, token: &Token<'_>) {
        /// How many groups are kept that stand in one another.
        const DEEPEST: usize = 10_000;
        match token {
            Token::Text(bytes) => self.take_text(bytes),
            Token::Letter(letter) => self.take_text(&[*letter]),
            Token::Word(word, number) => self.take_word(word, *number),
            Token::Open => {
                self.release();
                self.left = 0;
                if self.outer.len() < DEEPEST {
                    self.outer.push(self.state);
                }
            }
            Token::Close => {
                self.release();
                self.left = 0;
                self.state = self.outer.pop().unwrap_or(self.state);
            }
        }
    }

    fn take_text(&mut self, bytes: &[u8]) {
        let shown = part(bytes, self.left, usize::MAX);
        self.left = self.left.saturating_sub(bytes.len());
        if self.is_shown() {
            self.held.extend_from_slice(shown);
        }
    }

    /// Writes the bytes that were held as the text that they are.
    fn release(&mut self) {
        if self.held.is_empty() {
            return;
        }
        self.end_half();
        let page = self
            .fonts
            .get(&self.state.font.unwrap_or(0))
            .copied()
            .unwrap_or(self.page);
        self.text.push_str(&text_in_page(&self.held, page));
        self.held.clear();
    }

    /// Writes half of a letter, where the other one never came.
    fn end_half(&mut self) {
        if self.half.take().is_some() {
            self.text.push(char::REPLACEMENT_CHARACTER);
        }
    }

    /// Writes a letter by its number. Those beyond the first 65,536 stand in two halves.
    fn write_letter(&mut self, code: u16) {
        let pair = self.half.take().map(|half| [half, code]);
        let whole = pair
            .and_then(|pair| char::decode_utf16(pair).next()?.ok())
            .filter(|letter| letter.len_utf16() == 2);
        if let Some(letter) = whole {
            self.text.push(letter);
            return;
        }
        if pair.is_some() {
            self.text.push(char::REPLACEMENT_CHARACTER);
        }
        if (0xd800..0xdc00).contains(&code) {
            self.half = Some(code);
        } else {
            self.text
                .push(char::from_u32(u32::from(code)).unwrap_or(char::REPLACEMENT_CHARACTER));
        }
    }

    fn take_word(&mut self, word: &str, number: Option<i64>) {
        self.release();
        let is_starred = std::mem::replace(&mut self.is_starred, word == "*");
        if let ("u", Some(number)) = (word, number) {
            if self.is_shown() {
                let [.., high, low] = number.to_be_bytes();
                self.write_letter(u16::from_be_bytes([high, low]));
            }
            self.left = self.state.instead;
            return;
        }
        if let Some(sign) = sign_of(word) {
            if self.is_shown() {
                self.end_half();
                self.text.push_str(sign);
            }
            return;
        }
        let state = &mut self.state;
        match word {
            "htmltag" if self.is_html => state.is_skipped = false,
            word if is_starred || OTHERS.contains(&word) => state.is_skipped = true,
            "htmlrtf" => state.is_for_others = number != Some(0),
            "uc" => state.instead = number.map_or(1, |number| usize::try_from(number).unwrap_or(0)),
            "f" => state.font = number,
            "fcharset" => {
                let page = page_of(number.unwrap_or(0)).unwrap_or(self.page);
                self.fonts.insert(state.font.unwrap_or(0), page);
            }
            "ansicpg" => self.page = number.map_or(self.page, |number| u32::try_from(number).unwrap_or(0)),
            "fromhtml" => self.is_html = true,
            _ => {}
        }
    }
}
