//! The order a line of Arabic or Hebrew is read in.
//!
//! A page has its signs where they stand, so such a line comes from its left end, which is the last of it to be read.
//! This is the way back from Unicode's bidirectional algorithm, as far as a line alone shows it: letters are read from
//! the right, and the numbers and Latin words among them from the left.

use super::{Glyph, words_apart};
use crate::text::is_rtl_letter;
use regex::Regex;
use std::sync::LazyLock;

/// What a sign says about the way it is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A letter read from the left.
    Left,
    /// A letter read from the right.
    Right,
    /// A digit. Numbers are read from the left in every script.
    Digit,
    /// What stands between the digits of a number, as in "1,234.5" and "14/12/2026".
    Separator,
    /// A blank or any other sign: it is read with what is around it.
    Other,
}

impl Kind {
    fn of(glyph: &Glyph) -> Self {
        let mut chars = glyph.text.chars();
        match chars.clone().find(|c| c.is_alphabetic()) {
            Some(letter) if is_rtl_letter(letter) => return Self::Right,
            Some(_) => return Self::Left,
            None => {}
        }
        match chars.next() {
            Some('0'..='9' | '\u{660}'..='\u{669}' | '\u{6F0}'..='\u{6F9}') => Self::Digit,
            Some(',' | '.' | ':' | '/' | '\u{60C}' | '\u{66B}' | '\u{66C}') => Self::Separator,
            _ => Self::Other,
        }
    }
}

/// The signs of `line` in the order they are read, with the blanks between its words. They are given as they were
/// drawn. `from_right` is the way a line of both scripts is read.
pub(super) fn read(line: Vec<Glyph>, from_right: bool) -> Vec<Glyph> {
    let signs = in_order(words_apart(from_the_left(line)), from_right);
    signs
        .map(|(mut sign, turned)| {
            if turned {
                sign.text = sign.text.chars().map(mirrored).collect();
            }
            sign
        })
        .collect()
}

/// The words of `line` and the blanks between them in the order they are read. They are given from its left end on, each
/// with its own letters in order.
pub(super) fn words(line: Vec<Glyph>, from_right: bool) -> Vec<Glyph> {
    in_order(line, from_right).map(|(word, _)| word).collect()
}

/// What stands in a line from its left end on, in the order it is read. With each, whether it is read from the right.
fn in_order(line: Vec<Glyph>, from_right: bool) -> impl Iterator<Item = (Glyph, bool)> {
    let kinds: Vec<Kind> = line.iter().map(Kind::of).collect();
    let mut line: Vec<Option<Glyph>> = line.into_iter().map(Some).collect();
    reading_order(&kinds, from_right)
        .into_iter()
        .filter_map(move |(place, turned)| Some((line.get_mut(place)?.take()?, turned)))
}

/// The signs of `line` as they stand from its left end. A mark over a letter is put with the letter, which it follows
/// in reading.
fn from_the_left(line: Vec<Glyph>) -> Vec<Glyph> {
    static MARK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{M}+$").expect("a pattern that compiles"));
    let Some(along) = line.first().map(|glyph| glyph.along) else {
        return line;
    };
    let (marks, mut signs): (Vec<_>, Vec<_>) = line
        .into_iter()
        .enumerate()
        .partition(|(_, glyph)| MARK.is_match(&glyph.text));
    signs.sort_by(|(_, a), (_, b)| along.dot(a.at).total_cmp(&along.dot(b.at)));
    if signs.is_empty() {
        return marks.into_iter().map(|(_, mark)| mark).collect();
    }
    for (_, mark) in marks {
        let middle = along.dot(mark.at) + mark.advance / 2.;
        let after = signs.partition_point(|(_, glyph)| along.dot(glyph.at) <= middle);
        signs[after.saturating_sub(1)].1.text.push_str(&mark.text);
    }
    let mut before = None;
    signs
        .into_iter()
        .map(|(drawn, mut glyph)| {
            // Beside another sign than the one it was drawn after, it stands by itself.
            glyph.begins |= before.replace(drawn).is_none_or(|before: usize| before + 1 != drawn);
            glyph
        })
        .collect()
}

/// The places of a line's signs in the order they are read, given what stands from its left end on. With each, whether
/// it is read from the right, where a bracket is drawn as the other one of its pair.
fn reading_order(line: &[Kind], from_right: bool) -> Vec<(usize, bool)> {
    let mut order = Vec::with_capacity(line.len());
    if from_right || !line.contains(&Kind::Left) {
        read_from_right(line, 0, &mut order);
        return order;
    }
    let mut at = 0;
    while let Some(kind) = line.get(at) {
        if *kind != Kind::Right {
            order.push((at, false));
            at += 1;
            continue;
        }
        // Words read from the right go on up to the next letter read from the left, with what is between them.
        let rest = &line[at..];
        let end = rest.iter().position(|kind| *kind == Kind::Left).unwrap_or(rest.len());
        let words = rest[..end].iter().rposition(|kind| *kind == Kind::Right).unwrap_or(0) + 1;
        read_from_right(&rest[..words], at, &mut order);
        at += words;
    }
    order
}

/// Adds the places of `line`, which begins at `offset`, as it is read from the right.
fn read_from_right(line: &[Kind], offset: usize, order: &mut Vec<(usize, bool)>) {
    let mut end = line.len();
    while let Some(last) = end.checked_sub(1) {
        end = match line[last] {
            Kind::Left | Kind::Digit => {
                let start = start_from_left(line, last);
                order.extend((start..=last).map(|place| (offset + place, false)));
                start
            }
            Kind::Right | Kind::Separator | Kind::Other => {
                order.push((offset + last, true));
                last
            }
        };
    }
}

/// Where the words or the number that end at `last` begin, which are read from the left.
fn start_from_left(line: &[Kind], last: usize) -> usize {
    // Words take what is between them along, numbers too.
    let after = line[..last]
        .iter()
        .rposition(|kind| *kind == Kind::Right)
        .map_or(0, |right| right + 1);
    let word = line[after..=last].iter().position(|kind| *kind == Kind::Left);
    let mut start = word.map_or(last, |word| after + word);
    loop {
        match line[..start] {
            [.., Kind::Digit] => start -= 1,
            [.., Kind::Digit, Kind::Separator] if line[start] == Kind::Digit => start -= 2,
            _ => return start,
        }
    }
}

/// The other one of a pair of brackets.
fn mirrored(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `seen` as it is read on a page read from the right, or else from the left. Each character is a sign, and capitals
    /// stand for letters read from the right, as in Unicode's own examples.
    fn read(seen: &str, from_right: bool) -> String {
        let chars: Vec<char> = seen.chars().collect();
        let kinds: Vec<Kind> = chars
            .iter()
            .map(|c| match c {
                'A'..='Z' => Kind::Right,
                'a'..='z' => Kind::Left,
                '0'..='9' => Kind::Digit,
                ',' | '.' | ':' | '/' => Kind::Separator,
                _ => Kind::Other,
            })
            .collect();
        reading_order(&kinds, from_right)
            .into_iter()
            .map(|(place, turned)| if turned { mirrored(chars[place]) } else { chars[place] })
            .collect()
    }

    #[test]
    fn a_line_read_from_the_right_is_turned_round() {
        for from_right in [true, false] {
            assert_eq!(read(".DLROW ,OLLEH", from_right), "HELLO, WORLD.");
            assert_eq!(read("(CBA)", from_right), "(ABC)");
        }
    }

    #[test]
    fn numbers_in_it_are_read_from_the_left() {
        assert_eq!(read("CBA 2026", true), "2026 ABC");
        assert_eq!(read("FED %12 CBA", true), "ABC 12% DEF");
        assert_eq!(read("FED 1,234.5 CBA", true), "ABC 1,234.5 DEF");
        assert_eq!(read("FED 14/12/2026 CBA", true), "ABC 14/12/2026 DEF");
        // The stop after a number is the sentence's.
        assert_eq!(read(".12 CBA", true), "ABC 12.");
    }

    #[test]
    fn words_in_it_read_from_the_left_stay_together() {
        assert_eq!(read("FED some words CBA", true), "ABC some words DEF");
        assert_eq!(read("FED version 2.0 beta CBA", true), "ABC version 2.0 beta DEF");
        assert_eq!(read("FED 3d CBA", true), "ABC 3d DEF");
        assert_eq!(read("DLROW abc OLLEH ab", true), "ab HELLO abc WORLD");
    }

    #[test]
    fn words_read_from_the_right_in_another_line_are_turned_round_where_they_stand() {
        assert_eq!(read("the word OLLEH in it", false), "the word HELLO in it");
        assert_eq!(read("two words DLROW OLLEH.", false), "two words HELLO WORLD.");
        assert_eq!(read("see FED 12 CBA here", false), "see ABC 12 DEF here");
        assert_eq!(read("plain words only", false), "plain words only");
        assert_eq!(read("", false), "");
    }
}
