//! Regular expressions as JavaScript has them: `/^IMG_\d+/i`. In these, rules say which names they are for, and some of what
//! Tidy knows of names is written so, too.
//!
//! They have to mean what they did when Tidy was a script, as people have such rules. The engine that Glint searches with
//! can't look ahead, back or at what was found before, and has other letters for `\d`, `\w` and `\b`. This one is small, and
//! slow where a text has what a pattern can begin with: it is for names and not for files.

mod begins;
mod code;
mod parse;
mod sets;

use code::{Code, Ends};
use sets::{Case, Letter, plain};
use std::ops::Range;

/// A regular expression.
#[derive(Debug)]
pub struct Pattern {
    code: Code,
    /// Whether it is read letter by letter. Without the flag "u", JavaScript has two halves for a letter such as an emoji.
    is_by_letters: bool,
    /// What letters are compared as where the case doesn't matter.
    case: Case,
}

/// A text as a pattern reads it.
struct Read<'a> {
    text: &'a str,
    letters: Vec<Letter>,
    is_by_letters: bool,
}

impl<'a> Read<'a> {
    fn of(text: &'a str, pattern: &Pattern) -> Self {
        let letter = |own: u32| Letter {
            own,
            plain: plain(own, pattern.case),
        };
        let letters = if pattern.is_by_letters {
            text.chars().map(|own| letter(own.into())).collect()
        } else {
            text.encode_utf16().map(|own| letter(own.into())).collect()
        };
        Self {
            text,
            letters,
            is_by_letters: pattern.is_by_letters,
        }
    }

    /// Where in the text the letter with this number begins, or where the text ends. Of two halves, both are where the first is.
    fn place(&self, number: usize) -> usize {
        // Only in ASCII is each letter a byte.
        if self.letters.len() == self.text.len() {
            return number.min(self.text.len());
        }
        let mut left = number;
        for (at, letter) in self.text.char_indices() {
            let length = if self.is_by_letters { 1 } else { letter.len_utf16() };
            if left < length {
                return at;
            }
            left -= length;
        }
        self.text.len()
    }
}

/// What a pattern has found in a text: where all of it is, and then each of its groups.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found(Vec<Option<Range<usize>>>);

impl Found {
    /// Where all of it is in the text, and then each of its groups that has to do with it.
    #[must_use]
    pub fn ends(&self) -> &[Option<Range<usize>>] {
        &self.0
    }

    /// What the group with this number has of the `text`. It is empty for one that has nothing to do with it. All of it has 0.
    #[must_use]
    pub fn group<'a>(&self, text: &'a str, number: usize) -> &'a str {
        let place = self.0.get(number).cloned().flatten();
        place.and_then(|place| text.get(place)).unwrap_or_default()
    }
}

impl Pattern {
    /// The pattern with this `source` and these `flags`, of which there are "i", "m", "s" and "u". `None` when it is wrong.
    #[must_use]
    pub fn of(source: &str, flags: &str) -> Option<Self> {
        let parsed = parse::parsed(source, flags)?;
        Some(Self {
            is_by_letters: parsed.is_by_letters,
            case: parsed.case,
            code: Code::of(parsed),
        })
    }

    /// The pattern with a `source` that stands in Tidy itself. The case of letters doesn't matter to it.
    ///
    /// # Panics
    ///
    /// When it is wrong.
    #[must_use]
    pub fn known(source: &str) -> Self {
        Self::of(source, "i").expect("the source is right")
    }

    /// Whether it finds something in a text.
    #[must_use]
    pub fn is_in(&self, text: &str) -> bool {
        self.code.can_be_in(text) && self.code.find(&Read::of(text, self).letters, 0).is_some()
    }

    /// What it finds first in a text.
    #[must_use]
    pub fn find(&self, text: &str) -> Option<Found> {
        if !self.code.can_be_in(text) {
            return None;
        }
        self.find_in(&Read::of(text, self), 0).map(|(found, _)| found)
    }

    /// What it finds from one of the letters on, and the ends of that as numbers of letters.
    fn find_in(&self, read: &Read<'_>, from: usize) -> Option<(Found, (usize, usize))> {
        let ends = self.code.find(&read.letters, from)?;
        let place = |ends: &Ends| ends.map(|(from, to)| read.place(from)..read.place(to));
        Some((
            Found(ends.iter().map(place).collect()),
            ends.first().copied().flatten()?,
        ))
    }

    /// The text with what `instead` says in the place of each thing that it finds.
    #[must_use]
    pub fn replace(&self, text: &str, instead: impl Fn(&Found) -> String) -> String {
        if !self.code.can_be_in(text) {
            return text.to_owned();
        }
        let read = Read::of(text, self);
        let (mut out, mut copied, mut from) = (String::with_capacity(text.len()), 0, 0);
        while let Some((found, (begin, end))) = self.find_in(&read, from) {
            let Some(place) = found.0.first().cloned().flatten() else {
                break;
            };
            out.push_str(text.get(copied..place.start).unwrap_or_default());
            out.push_str(&instead(&found));
            copied = place.end;
            // After nothing, the next can't be at the same place.
            from = if end == begin { end + 1 } else { end };
            if from > read.letters.len() {
                break;
            }
        }
        out.push_str(text.get(copied..).unwrap_or_default());
        out
    }
}

/// Whether a text is one that JavaScript would take for the source of a pattern between slashes, and what is in it:
/// `/^IMG_/i` has `^IMG_` and "i".
#[must_use]
pub fn between_slashes(text: &str) -> Option<(&str, &str)> {
    let (source, flags) = text.strip_prefix('/')?.rsplit_once('/')?;
    let is_one = !source.is_empty() && flags.bytes().all(|flag| flag.is_ascii_lowercase());
    let has_lines = source.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
    (is_one && !has_lines).then_some((source, flags))
}

/// A text in which stars stand for anything and question marks for one letter each.
#[must_use]
pub fn with_stars(text: &str) -> Option<Pattern> {
    let mut source = String::with_capacity(text.len() + 2);
    source.push('^');
    for letter in text.chars() {
        match letter {
            '*' => source.push_str(".*"),
            '?' => source.push('.'),
            '.' | '+' | '^' | '$' | '{' | '}' | '(' | ')' | '|' | '[' | ']' | '\\' => {
                source.push('\\');
                source.push(letter);
            }
            _ => source.push(letter),
        }
    }
    source.push('$');
    Pattern::of(&source, "i")
}
