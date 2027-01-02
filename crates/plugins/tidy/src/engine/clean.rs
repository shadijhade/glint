//! Cleaner names: `Copy%20of%20REPORT.pdf.pdf` is "REPORT.pdf".

use super::names::{Called, is_protected, kind_of, renamed, sanitized};
use super::{Casing, Options};
use crate::patterns::Pattern;
use glint_plugin::files::Item;
use glint_plugin::js;
use glint_plugin::letters::{is_space, trimmed};
use std::sync::LazyLock;

/// Words that stay in capitals where each word begins with one.
const IN_CAPITALS: [&str; 32] = [
    "PDF", "PNG", "JPG", "SVG", "GIF", "CSV", "JSON", "YAML", "XML", "HTML", "CSS", "SQL", "API", "UI", "UX", "CV",
    "HR", "IT", "ID", "AI", "ML", "OS", "PC", "USB", "HD", "HDR", "FAQ", "Q1", "Q2", "Q3", "Q4", "LLC",
];

/// Words that stay small there, where they aren't the first or the last.
const SMALL: [&str; 14] = [
    "a", "an", "and", "as", "at", "by", "for", "from", "in", "of", "on", "or", "the", "to",
];

/// What Windows and browsers put before and behind the name of a copy.
struct Copies {
    before: Pattern,
    behind: Pattern,
    number: Pattern,
    /// A day that a name begins with.
    day: Pattern,
}

static COPIES: LazyLock<Copies> = LazyLock::new(|| Copies {
    before: Pattern::known(r"^(?:copy(?:\s*\(\d+\))?\s+of\s+)+"),
    behind: Pattern::known(r"(?:\s*-\s*copy(?:\s*\(\d+\))?)+$"),
    number: Pattern::known(r"\s*\((\d{1,2})\)$"),
    day: Pattern::known(r"^(?:19|20)\d{2}[-_.]?(?:0[1-9]|1[0-2])[-_.]?(?:0[1-9]|[12]\d|3[01])(?:[\s._-]|$)"),
});

/// A text with letters in the place of what stands for them in an address: `%20`. What stands for none stays.
fn decoded(text: &str) -> String {
    let is_code = |at: usize| {
        let code = text.as_bytes().get(at..at + 3);
        code.is_some_and(|code| code[0] == b'%' && code[1..].iter().all(u8::is_ascii_hexdigit))
    };
    let (mut out, mut at) = (String::with_capacity(text.len()), 0);
    while let Some(found) = text.get(at..).and_then(|rest| rest.find('%')) {
        let begin = at + found;
        let mut end = begin;
        while is_code(end) {
            end += 3;
        }
        // A `%` that begins nothing stays, and the next one can begin something.
        let next = end.max(begin + 1);
        out.push_str(text.get(at..begin).unwrap_or_default());
        let codes = text.get(begin..next).unwrap_or_default();
        out.push_str(&js::decode_uri(codes).unwrap_or_else(|| codes.to_owned()));
        at = next;
    }
    out.push_str(text.get(at..).unwrap_or_default());
    out
}

/// A text without so many of its last UTF-16 units.
fn without_last(text: &str, mut units: usize) -> &str {
    let mut end = text.len();
    for (at, letter) in text.char_indices().rev() {
        if units == 0 {
            break;
        }
        units = units.saturating_sub(letter.len_utf16());
        end = at;
    }
    text.get(..end).unwrap_or_default()
}

/// `text` with a `sign` between each letter and a capital behind it, where the first is small, or a digit if it `has_digits`.
fn at_capitals(text: &str, sign: char, has_digits: bool) -> String {
    let (mut out, mut before) = (String::with_capacity(text.len() + 4), None::<char>);
    for letter in text.chars() {
        let is_small = before.is_some_and(|own| own.is_ascii_lowercase() || (has_digits && own.is_ascii_digit()));
        if is_small && letter.is_ascii_uppercase() {
            out.push(sign);
        }
        out.push(letter);
        before = Some(letter);
    }
    out
}

/// The words of a text, each as `is_of_word` has it, with a `sign` between them.
fn in_words(text: &str, sign: &str, is_of_word: impl Fn(char) -> bool) -> String {
    let words = text.split(|letter| !is_of_word(letter)).filter(|word| !word.is_empty());
    words.collect::<Vec<&str>>().join(sign)
}

/// A word with its first letter as a capital, and with what `rest` makes of the others.
pub(super) fn begun(word: &str, rest: impl Fn(&str) -> String) -> String {
    let mut letters = word.chars();
    let first = letters.next();
    // Without a pair of letters as one: a script had two halves for that, of which neither has a capital.
    let capital = first.into_iter().flat_map(|first| {
        let has_capital = first.len_utf16() == 1;
        let one = (!has_capital).then_some(first);
        has_capital
            .then(|| first.to_uppercase())
            .into_iter()
            .flatten()
            .chain(one)
    });
    format!("{}{}", capital.collect::<String>(), rest(letters.as_str()))
}

/// A clean name with its capitals where they are wanted.
#[must_use]
pub fn cased(name: &str, casing: Casing) -> String {
    let in_signs = |sign: char, is_apart: fn(char) -> bool| {
        in_words(
            &at_capitals(name, sign, true).to_lowercase(),
            sign.encode_utf8(&mut [0; 4]),
            |letter| !is_apart(letter),
        )
    };
    let words: Vec<&str> = name.split(is_space).filter(|word| !word.is_empty()).collect();
    let each = |own: &dyn Fn(usize, &str) -> String| {
        let words = words.iter().enumerate().map(|(at, word)| {
            let capitals = word.to_uppercase();
            if IN_CAPITALS.contains(&&*capitals) {
                capitals
            } else {
                own(at, word)
            }
        });
        words.collect::<Vec<String>>().join(" ")
    };
    match casing {
        Casing::Keep => name.to_owned(),
        Casing::Lower => name.to_lowercase(),
        Casing::Kebab => in_signs('-', |letter| letter == '-' || letter == '_' || is_space(letter)),
        Casing::Snake => in_signs('_', |letter| letter == '-' || letter == '_' || is_space(letter)),
        _ if words.is_empty() => name.to_owned(),
        Casing::Sentence => each(&|at, word| {
            if at == 0 {
                begun(word, str::to_lowercase)
            } else {
                word.to_lowercase()
            }
        }),
        Casing::Title => each(&|at, word| {
            let (word, is_within) = (word.to_lowercase(), at > 0 && at + 1 < words.len());
            if is_within && SMALL.contains(&&*word) {
                word
            } else {
                begun(&word, str::to_owned)
            }
        }),
    }
}

/// The name of a file without its type, and without what nobody has written there. The number of a copy goes only if it
/// `strips_numbers`.
#[must_use]
pub fn stem_of(item: &Item, strips_numbers: bool) -> String {
    let (decoded, kind) = (decoded(item.stem()), item.kind());
    let mut stem = decoded.as_str();
    if !kind.is_empty() {
        let own = format!(".{kind}");
        let length = js::length(&own);
        while stem.to_lowercase().ends_with(&own) && js::length(stem) > length + 1 {
            stem = without_last(stem, length);
        }
    }
    let nothing = |_: &_| String::new();
    let mut stem = COPIES.before.replace(stem, nothing);
    stem = COPIES.behind.replace(&stem, nothing);
    if strips_numbers {
        stem = COPIES.number.replace(&stem, nothing);
    }
    let stem = sanitized(trimmed(&with_single_dashes(&stem.replace('_', " "))));
    if stem.is_empty() { item.stem().to_owned() } else { stem }
}

/// A text with " - " in the place of two dashes, which can have blanks around them and between them, and with one blank for
/// several.
fn with_single_dashes(text: &str) -> String {
    let (mut out, mut left) = (String::with_capacity(text.len()), text);
    while let Some(at) = left.find('-') {
        let (before, rest) = left.split_at(at);
        let behind = rest.strip_prefix('-').unwrap_or(rest);
        let Some(behind) = behind.trim_start_matches(is_space).strip_prefix('-') else {
            out.push_str(before);
            out.push('-');
            left = behind;
            continue;
        };
        out.push_str(before.trim_end_matches(is_space));
        out.push_str(" - ");
        left = behind.trim_start_matches(is_space);
    }
    out.push_str(left);
    in_single_spaces(&out)
}

/// A text with one space in the place of two blanks or more. A single one stays what it is.
fn in_single_spaces(text: &str) -> String {
    let (mut out, mut blanks) = (String::with_capacity(text.len()), Vec::new());
    for letter in text.chars().map(Some).chain([None]) {
        if let Some(blank) = letter.filter(|letter| is_space(*letter)) {
            blanks.push(blank);
            continue;
        }
        match blanks[..] {
            [] => {}
            [blank] => out.push(blank),
            _ => out.push(' '),
        }
        blanks.clear();
        out.extend(letter);
    }
    out
}

/// The day of a moment: `2026-12-31`.
#[must_use]
pub fn day_of(milliseconds: f64) -> String {
    let (year, month, day) = js::day(milliseconds);
    format!("{year}-{month:02}-{day:02}")
}

/// What something is that gets another name.
#[must_use]
pub fn called<'a>(item: &'a Item, kind: &'a str) -> Called<'a> {
    Called {
        name: &item.name,
        kind,
        is_folder: item.is_folder,
    }
}

/// The clean name of a file, if that is another one.
#[must_use]
pub fn polished(item: &Item, options: &Options) -> Option<String> {
    if is_protected(&item.name) {
        return None;
    }
    let mut stem = cased(&stem_of(item, options.strips_numbers), options.casing);
    if options.adds_date && !COPIES.day.is_in(&stem) {
        stem = format!("{} {stem}", day_of(item.modified));
    }
    let kind = if item.is_folder {
        String::new()
    } else {
        kind_of(&item.name)
    };
    let wanted = if kind.is_empty() {
        stem
    } else {
        format!("{stem}.{kind}")
    };
    let name = renamed(called(item, &item.kind()), &wanted).ok()?;
    (name != item.name).then_some(name)
}

/// The words in a name that could say what it is about: `HTMLParser-notes` has "HTML", "Parser" and "notes".
#[must_use]
pub fn words_of(item: &Item) -> Vec<String> {
    let name = at_capitals(&stem_of(item, true), ' ', false);
    let letters: Vec<char> = name.chars().collect();
    let mut apart = String::with_capacity(name.len() + 4);
    for (at, letter) in letters.iter().enumerate() {
        let is_capital = |at: Option<usize>| at.and_then(|at| letters.get(at)).is_some_and(char::is_ascii_uppercase);
        let is_small = letters.get(at + 1).is_some_and(char::is_ascii_lowercase);
        if letter.is_ascii_uppercase() && is_small && is_capital(at.checked_sub(1)) {
            apart.push(' ');
        }
        apart.push(*letter);
    }
    let is_apart = |letter: char| is_space(letter) || "._-()[]{},;+".contains(letter);
    let words = apart.split(is_apart).filter(|word| !word.is_empty());
    words.map(str::to_owned).collect()
}
