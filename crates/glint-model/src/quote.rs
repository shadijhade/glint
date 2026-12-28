//! A line that a search found in a document, looked for in the text that the document's preview shows.
//!
//! The two are read differently. The preview has the numbers of items and the signs of notes, breaks its lines, and
//! writes "m²" where the search reads "m2". So only what both have is compared, without the blanks. Of the places that
//! have the words that were found, it is the one with the most of the line beside them.

use crate::cut::Cut as _;
use crate::text::Segment;
use std::iter;
use std::ops::Range;

/// This much of a line beside its words, in bytes, tells where it is, even if the rest of it differs there.
const ENOUGH: usize = 16;

/// The first words found in a line, and what stands beside them in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quote {
    before: String,
    words: String,
    after: String,
    /// How many of the lines before it in the document are the same.
    same_before: usize,
}

impl Quote {
    /// The line that is shown as `parts` ([`crate::text::segments`]), which has `same_before` lines like it before it in
    /// its document. None when nothing that could be looked for was found in it.
    #[must_use]
    pub fn new(parts: &[Segment], same_before: usize) -> Option<Self> {
        let bare =
            |parts: &[Segment]| -> String { parts.iter().flat_map(|part| kept(&part.text)).map(|(_, c)| c).collect() };
        let (before, found) = parts.split_at(parts.iter().position(|part| part.hit)?);
        let (words, after) = found.split_at(1);
        let words = bare(words);
        (!words.is_empty()).then(|| Self {
            before: bare(before),
            words,
            after: bare(after),
            same_before,
        })
    }

    /// Where its words are in `text`, of which each of the `pieces` is a paragraph, a heading or a cell, first to last.
    /// None when the line isn't there. `goes_on`: the document does so after `text`, and may have the line there.
    #[must_use]
    pub fn place_in(&self, text: &str, pieces: &[Range<usize>], goes_on: bool) -> Option<Range<usize>> {
        let bare = Bare::of(text, pieces);
        let places: Vec<_> = bare
            .text
            .match_indices(&self.words)
            .filter_map(|(at, _)| Some((self.likeness(&bare, at)?, at)))
            .collect();
        let most = places.iter().map(|(likeness, _)| *likeness).max()?;
        let mut same = places
            .iter()
            .filter(|(likeness, _)| *likeness == most)
            .map(|(_, at)| *at);
        // The preview leaves out some lines, such as a table of contents.
        let last = same.clone().next_back().filter(|_| !goes_on);
        let at = same.nth(self.same_before).or(last)?;
        whole(text, pieces, at..at + self.words.len())
    }

    /// How much there is of the line around its words `at` a place in `bare`: the bytes beside them, and how many of the
    /// line's ends are those of a line there too. None when it is too little to say that this is the line.
    fn likeness(&self, bare: &Bare, at: usize) -> Option<(usize, usize)> {
        let end = at + self.words.len();
        let before = shared(bare.text.cut(..at).chars().rev().zip(self.before.chars().rev()));
        let after = shared(bare.text.cut(end..).chars().zip(self.after.chars()));
        let (begins, ends) = (bare.begins(at - before), bare.ends(end + after));
        // A heading's line in the table of contents has the number of its page as well.
        let fits = |rest: &str, is_end: bool| rest.is_empty() || (is_end && !rest.chars().any(char::is_alphabetic));
        let is_all = fits(self.before.cut(..self.before.len() - before), begins) && fits(self.after.cut(after..), ends);
        let beside = before + after;
        (beside >= ENOUGH || (is_all && ends)).then_some((beside, usize::from(begins) + usize::from(ends)))
    }
}

/// A text with only what is compared of it, and an end of a line after each piece.
struct Bare {
    text: String,
    /// Where in it a line begins or ends, first to last.
    edges: Vec<usize>,
}

impl Bare {
    fn of(text: &str, pieces: &[Range<usize>]) -> Self {
        let mut bare = Self {
            text: String::with_capacity(text.len()),
            edges: Vec::new(),
        };
        for piece in pieces {
            for line in text.cut(piece.clone()).split('\n') {
                bare.edges.push(bare.text.len());
                bare.text.extend(kept(line).map(|(_, c)| c));
            }
            bare.edges.push(bare.text.len());
            bare.text.push('\n');
        }
        bare
    }

    /// Whether a line begins `at` a place, or has only its number before it there.
    fn begins(&self, at: usize) -> bool {
        let next = self.edges.partition_point(|edge| *edge <= at);
        let start = next.checked_sub(1).and_then(|last| self.edges.get(last));
        start.is_some_and(|start| is_label(self.text.cut(*start..at)))
    }

    fn ends(&self, at: usize) -> bool {
        self.edges.binary_search(&at).is_ok()
    }
}

/// Where `found`, a range of what [`Bare::of`] makes of `text` and its `pieces`, is in `text`.
fn whole(text: &str, pieces: &[Range<usize>], found: Range<usize>) -> Option<Range<usize>> {
    let mut at = 0;
    let mut start = None;
    for piece in pieces {
        for (place, c) in kept(text.cut(piece.clone())) {
            let place = piece.start + place;
            if at == found.start {
                start = Some(place);
            }
            at += c.len_utf8();
            if at == found.end {
                return Some(start?..text.ceil_char_boundary(place + 1));
            }
        }
        at += 1;
    }
    None
}

/// How many bytes the pairs have, up to the first whose two characters differ.
fn shared(pairs: impl Iterator<Item = (char, char)>) -> usize {
    pairs.take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum()
}

/// Whether `text`, with which a line begins, is its number or its sign: "1.1", "a)", "iv.", "•".
fn is_label(text: &str) -> bool {
    let letters = || text.chars().filter(|c| c.is_alphabetic());
    let is_year = text.len() > 2 && text.bytes().all(|b| b.is_ascii_digit());
    text.len() <= 12
        && !is_year
        && (letters().count() <= 1 || letters().all(|c| "ivxlcdm".contains(c.to_ascii_lowercase())))
}

/// The characters of `text` that are compared, as they are compared, and where each is in it. Left out are blanks, what
/// can't be seen, dashes (which a document can have as signs of its own), the dots where a line was cut, and the signs
/// of notes, `[1]`.
fn kept(text: &str) -> impl Iterator<Item = (usize, char)> {
    let mut chars = text.char_indices();
    iter::from_fn(move || {
        loop {
            let (at, c) = chars.next()?;
            if c == '[' {
                let rest = text.cut(at + 1..).as_bytes();
                let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
                if (1..=4).contains(&digits) && rest.get(digits) == Some(&b']') {
                    chars.nth(digits);
                    continue;
                }
            }
            if !is_left_out(c) {
                return Some((at, plain(c)));
            }
        }
    })
}

fn is_left_out(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '-' | '…'
                | '\u{ad}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2010}'..='\u{2015}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}'
                | '⁻'
                | '₋'
                | '−'
                | '\u{feff}'
                | '\u{fffc}'
        )
}

/// `c`, or the sign that it is a small one of, above or below the line.
fn plain(c: char) -> char {
    const SMALL: &str = "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁼⁽⁾ⁿ₀₁₂₃₄₅₆₇₈₉₊₌₍₎ₙ";
    const PLAIN: &str = "0123456789+=()n";
    if !matches!(c, '²' | '³' | '¹' | '\u{2070}'..='\u{2099}') {
        return c;
    }
    let sign = SMALL.chars().position(|small| small == c);
    sign.and_then(|sign| PLAIN.chars().cycle().nth(sign)).unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{RgMatch, Submatch, segments};
    use proptest::prelude::*;
    use proptest::sample::select;

    /// The quote for the first `words` in `line`.
    fn quote(line: &str, words: &str, same_before: usize) -> Quote {
        let start = line.find(words).unwrap();
        let end = start + words.len();
        let lines_text = Some(line.to_owned());
        let submatches = vec![Submatch { start, end }];
        let parts = segments(&RgMatch { lines_text, submatches });
        Quote::new(&parts, same_before).unwrap()
    }

    /// The text of a preview with these `pieces`, and where they are in it.
    fn shown(pieces: &[&str]) -> (String, Vec<Range<usize>>) {
        let mut text = String::new();
        let mut ranges = Vec::new();
        for piece in pieces {
            let start = text.len();
            text.push_str(piece);
            ranges.push(start..text.len());
            text.push('\n');
        }
        (text, ranges)
    }

    /// In which of the `pieces` the first `words` of `line` are, and where in it.
    fn found(pieces: &[&str], line: &str, words: &str, same_before: usize) -> Option<(usize, Range<usize>)> {
        let (text, ranges) = shown(pieces);
        let place = quote(line, words, same_before).place_in(&text, &ranges, false)?;
        let piece = ranges.iter().position(|range| range.contains(&place.start))?;
        let start = ranges[piece].start;
        Some((piece, place.start - start..place.end - start))
    }

    #[test]
    fn the_line_is_found_and_not_another_with_its_words() {
        let pieces = ["A film about film", "The film crew", "Film", "film"];
        assert_eq!(found(&pieces, "The film crew", "film", 0), Some((1, 4..8)));
        assert_eq!(found(&pieces, "A film about film", "film", 0), Some((0, 2..6)));
        assert_eq!(found(&pieces, "film", "film", 0), Some((3, 0..4)));
        assert_eq!(found(&pieces, "Film", "Film", 0), Some((2, 0..4)));
        assert_eq!(found(&pieces, "The film is over", "film", 0), None, "another line");
        assert_eq!(
            found(&pieces, "Launch film: script", "film", 0),
            None,
            "only a cell has the word alone"
        );
        assert_eq!(
            found(&["The film crew"], "The", "The", 0),
            None,
            "only the beginning of a line"
        );
        assert_eq!(found(&[], "film", "film", 0), None);
    }

    #[test]
    fn of_lines_that_are_the_same_it_is_the_one_meant() {
        let pieces = [
            "Task",
            "State",
            "Script",
            "Open",
            "Openings",
            "Music",
            "Open",
            "2026 Open",
            "Open",
        ];
        let places = [3, 6, 8].map(|piece| Some((piece, 0..4)));
        for (same_before, place) in places.into_iter().enumerate() {
            assert_eq!(found(&pieces, "Open", "Open", same_before), place);
        }
        assert_eq!(
            found(&pieces, "Open", "Open", 5),
            Some((8, 0..4)),
            "the last, if the preview has fewer"
        );
        let (text, ranges) = shown(&pieces);
        let place = |same_before, goes_on| quote("Open", "Open", same_before).place_in(&text, &ranges, goes_on);
        assert_eq!(place(5, true), None, "it may be in what isn't shown");
        assert_eq!(place(1, true), place(1, false));
    }

    #[test]
    fn what_only_the_preview_has_is_passed_over() {
        // The number of a slide or an item, the sign of a list in a cell, and one that is as long as a word.
        assert_eq!(found(&["Goal", "3. Goals"], "Goals", "Goals", 0), Some((1, 3..8)));
        assert_eq!(
            found(&["• First\n• Goals\n• Third"], "Goals", "Goals", 0),
            Some((0, 14..19))
        );
        assert_eq!(found(&["iv) Goals", "Goals"], "Goals", "Goals", 1), Some((1, 0..5)));
        assert_eq!(found(&["Article 2 Goals"], "Goals", "Goals", 0), Some((0, 10..15)));
        // Notes and breaks, in the words too.
        assert_eq!(
            found(&["The film[12] crew"], "The film crew", "film crew", 0),
            Some((0, 4..17))
        );
        assert_eq!(found(&["[1]: A note"], "A note", "note", 0), Some((0, 7..11)));
        assert_eq!(found(&["One\ntwo\nthree"], "One two three", "two", 0), Some((0, 4..7)));
        // Small signs, and dashes that the document has as signs of their own.
        assert_eq!(
            found(&["1.5 m² of H₂O"], "1.5 m2 of H2O", "m2 of H2", 0),
            Some((0, 4..15))
        );
        assert_eq!(found(&["Pages 4\u{2011}5"], "Pages 45", "45", 0), Some((0, 6..11)));
    }

    #[test]
    fn a_line_that_differs_further_out_is_found_by_what_is_beside_its_words() {
        let shown = "The crew of the film arrives on Monday at 9 μ sharp";
        let line = "The crew of the film arrives on Monday at 9 m sharp";
        assert_eq!(found(&["The film arrives", shown], line, "film", 0), Some((1, 16..20)));
        // A list shows only the end of a long line's beginning.
        let long = format!("{}the film crew", "one more word ".repeat(9));
        let place = Some((1, 130..134));
        assert_eq!(found(&["the film crew", &long], &long, "film", 0), place);
        // Of a very long one, a search has a part.
        assert_eq!(found(&["a film", &long], long.split_at(84).1, "film", 0), place);
    }

    /// The preview shows no table of contents, only the headings that it leads to.
    #[test]
    fn a_line_of_the_table_of_contents_leads_to_its_heading() {
        let pieces = ["Our scope of work grows", "1.1 Scope of work", "Work", "3"];
        assert_eq!(found(&pieces, "1.1\tScope of work\t3", "Scope", 0), Some((1, 4..9)));
        assert_eq!(found(&pieces, "Scope of work\t12", "work", 0), Some((1, 13..17)));
        assert_eq!(
            found(&pieces, "Scope of work", "Scope", 1),
            Some((1, 4..9)),
            "the heading, after its line there"
        );
        assert_eq!(found(&pieces, "1.2\tScope of services\t4", "Scope", 0), None);
    }

    #[test]
    fn what_cant_be_looked_for_is_no_quote() {
        let part = |text: &str, hit| Segment {
            text: text.to_owned(),
            hit,
        };
        assert_eq!(Quote::new(&[part("a line", false)], 0), None);
        assert_eq!(
            Quote::new(&[part("a", false), part(" \u{a0}", true), part("b", false)], 0),
            None
        );
        assert_eq!(Quote::new(&[], 0), None);
    }

    proptest! {
        #[test]
        fn every_line_leads_to_itself(
            lines in prop::collection::vec(prop::collection::vec(select(vec!["film", "Open", "the", "rate", "2026", "用户"]), 1..7), 1..12),
            at in any::<prop::sample::Index>(),
            word in any::<prop::sample::Index>(),
        ) {
            let lines: Vec<String> = lines.iter().map(|words| words.join(" ")).collect();
            let pieces: Vec<&str> = lines.iter().map(String::as_str).collect();
            let at = at.index(pieces.len());
            let line = pieces[at];
            let word = line.split(' ').nth(word.index(line.split(' ').count())).unwrap();
            let same_before = pieces[..at].iter().filter(|piece| **piece == line).count();
            let start = line.find(word).unwrap();
            prop_assert_eq!(found(&pieces, line, word, same_before), Some((at, start..start + word.len())));
        }
    }
}
