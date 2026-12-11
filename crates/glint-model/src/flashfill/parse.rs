//! Reading a name for the synthesizer: its stem and extension, the stem's tokens, and a date in it.

use crate::cut::Cut;
use crate::paths::split_extension;

/// A run of letters or of digits in a stem, with its byte range.
#[derive(Clone, Debug)]
pub(super) struct TokenSpan {
    /// The run itself.
    pub(super) text: String,
    /// Where it starts in the stem.
    pub(super) byte_start: usize,
    /// Where it ends in the stem.
    pub(super) byte_end: usize,
}

/// A date found in a stem, as its digits were written.
#[derive(Clone, Debug)]
pub(super) struct ParsedDate {
    /// Four digits.
    pub(super) year4: String,
    /// Two digits.
    pub(super) month2: String,
    /// Two digits.
    pub(super) day2: String,
}

/// A name split into its stem and extension, with the stem's tokens and the date in it.
pub(super) struct ParsedName<'a> {
    /// The name without its extension.
    pub(super) stem: &'a str,
    /// The extension without its dot, or empty.
    pub(super) ext: &'a str,
    /// The stem's runs of letters and of digits.
    pub(super) tokens: Vec<TokenSpan>,
    /// The first date in the stem, if any.
    pub(super) date: Option<ParsedDate>,
}

impl<'a> ParsedName<'a> {
    /// Splits and reads `name`.
    pub(super) fn parse(name: &'a str) -> Self {
        let (stem, ext) = split_extension(name, false);
        let tokens = tokenize_stem(stem);
        let date = detect_date(stem, &tokens);
        Self {
            stem,
            ext,
            tokens,
            date,
        }
    }
}

/// What a character counts as when a stem is cut into tokens.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CharKind {
    Alpha,
    Digit,
    Sep,
}

/// The kind of `c`. Digits are ASCII only, and letters are any alphabetic character.
fn char_kind(c: char) -> CharKind {
    if c.is_ascii_digit() {
        CharKind::Digit
    } else if c.is_alphabetic() {
        CharKind::Alpha
    } else {
        CharKind::Sep
    }
}

/// The runs of letters and the runs of digits in `stem`, in order. Anything else separates them and is left out.
fn tokenize_stem(stem: &str) -> Vec<TokenSpan> {
    let mut out = Vec::new();
    let mut cur_kind: Option<CharKind> = None;
    let mut start = 0usize;
    for (idx, ch) in stem.char_indices() {
        let kind = char_kind(ch);
        match cur_kind {
            None => {
                cur_kind = Some(kind);
                start = idx;
            }
            Some(prev) if prev != kind => {
                if prev != CharKind::Sep {
                    out.push(TokenSpan {
                        text: stem.cut(start..idx).to_string(),
                        byte_start: start,
                        byte_end: idx,
                    });
                }
                cur_kind = Some(kind);
                start = idx;
            }
            Some(_) => {}
        }
    }
    if let Some(prev) = cur_kind
        && prev != CharKind::Sep
    {
        out.push(TokenSpan {
            text: stem.cut(start..).to_string(),
            byte_start: start,
            byte_end: stem.len(),
        });
    }
    out
}

/// Whether the numbers could be a date from 1900 to 2100. The day isn't checked against its month.
fn valid_ymd(y: u32, m: u32, d: u32) -> bool {
    (1900..=2100).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d)
}

/// The first date in the stem: three numeric tokens of 4, 2 and 2 digits joined by the same `-`, `_` or `.`, or
/// else an 8-digit `YYYYMMDD` token.
fn detect_date(stem: &str, tokens: &[TokenSpan]) -> Option<ParsedDate> {
    // Delimited YYYY-MM-DD / YYYY_MM_DD / YYYY.MM.DD across three consecutive numeric tokens.
    for win in tokens.windows(3) {
        if win[0].text.len() == 4
            && win[1].text.len() == 2
            && win[2].text.len() == 2
            && win[0].text.bytes().all(|b| b.is_ascii_digit())
            && win[1].text.bytes().all(|b| b.is_ascii_digit())
            && win[2].text.bytes().all(|b| b.is_ascii_digit())
        {
            let sep1 = stem.cut(win[0].byte_end..win[1].byte_start);
            let sep2 = stem.cut(win[1].byte_end..win[2].byte_start);
            if matches!(sep1, "-" | "_" | ".") && sep1 == sep2 {
                let y = win[0].text.parse::<u32>().unwrap_or(0);
                let m = win[1].text.parse::<u32>().unwrap_or(0);
                let d = win[2].text.parse::<u32>().unwrap_or(0);
                if valid_ymd(y, m, d) {
                    return Some(ParsedDate {
                        year4: win[0].text.clone(),
                        month2: win[1].text.clone(),
                        day2: win[2].text.clone(),
                    });
                }
            }
        }
    }
    // Compact 8-digit YYYYMMDD token.
    for tok in tokens {
        if tok.text.len() == 8 && tok.text.bytes().all(|b| b.is_ascii_digit()) {
            let y = tok.text.cut(..4).parse::<u32>().unwrap_or(0);
            let m = tok.text.cut(4..6).parse::<u32>().unwrap_or(0);
            let d = tok.text.cut(6..8).parse::<u32>().unwrap_or(0);
            if valid_ymd(y, m, d) {
                return Some(ParsedDate {
                    year4: tok.text.cut(..4).to_string(),
                    month2: tok.text.cut(4..6).to_string(),
                    day2: tok.text.cut(6..8).to_string(),
                });
            }
        }
    }
    None
}
