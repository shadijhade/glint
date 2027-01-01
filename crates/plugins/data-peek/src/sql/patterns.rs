//! The patterns of LIKE and GLOB.

use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use std::borrow::Cow;

/// A pattern that texts are compared with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    elements: Vec<Element>,
    /// Whether capitals are the same as small letters.
    is_small: bool,
}

/// Something in a pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Element {
    /// Any number of any characters.
    Many,
    /// Any one character.
    One,
    /// Just this.
    Text(String),
    /// One character of these, or any other one.
    Of { ranges: Vec<(char, char)>, is_other: bool },
}

/// A letter as a small one, which depends only on its own capital: Σ is σ, wherever it stands, and İ is i.
fn push_small(to: &mut String, letter: char) {
    match letter {
        'İ' => to.push('i'),
        'ς' => to.push('σ'),
        _ => to.extend(letter.to_lowercase()),
    }
}

fn in_small(text: &str) -> Cow<'_, str> {
    if !text.bytes().any(|byte| byte.is_ascii_uppercase() || byte >= 0x80) {
        return Cow::Borrowed(text);
    }
    let mut small = String::with_capacity(text.len());
    text.chars().for_each(|letter| push_small(&mut small, letter));
    Cow::Owned(small)
}

impl Pattern {
    /// The pattern of LIKE, in which `%` stands for any text and `_` for any character. Behind the sign `escape`, they are
    /// what they are. Capitals and small letters are the same.
    pub fn like(pattern: &str, escape: Option<&str>) -> Done<Self> {
        let sign = match escape.map(|escape| (escape.chars().next(), escape.chars().nth(1))) {
            None => None,
            Some((Some(sign), None)) => Some(sign),
            Some(_) => return Err(Fault::said(say!("ESCAPE takes one character"))),
        };
        let mut elements = Elements::default();
        let mut letters = pattern.chars().peekable();
        while let Some(letter) = letters.next() {
            let escaped = if Some(letter) == sign { letters.next() } else { None };
            match (escaped, letter) {
                (Some(letter), _) => elements.add(|text| push_small(text, letter)),
                (None, '%') => elements.0.push(Element::Many),
                (None, '_') => elements.0.push(Element::One),
                (None, letter) => elements.add(|text| push_small(text, letter)),
            }
        }
        Ok(Self {
            elements: elements.0,
            is_small: true,
        })
    }

    /// The pattern of GLOB, as for files: `*`, `?` and `[a-z]`.
    #[must_use]
    pub fn glob(pattern: &str) -> Self {
        let mut elements = Elements::default();
        let letters: Vec<char> = pattern.chars().collect();
        let mut at = 0;
        while let Some(letter) = letters.get(at) {
            // A ] at the beginning of a set is one of its characters.
            let begin = at + if letters.get(at + 1) == Some(&'^') { 3 } else { 2 };
            let end = if *letter == '[' {
                letters
                    .iter()
                    .skip(begin)
                    .position(|letter| *letter == ']')
                    .map(|end| begin + end)
            } else {
                None
            };
            match (end, letter) {
                (Some(end), _) => {
                    elements.0.push(one_of(letters.get(at + 1..end).unwrap_or_default()));
                    at = end;
                }
                (None, '*') => elements.0.push(Element::Many),
                (None, '?') => elements.0.push(Element::One),
                (None, letter) => elements.add(|text| text.push(*letter)),
            }
            at += 1;
        }
        Self {
            elements: elements.0,
            is_small: false,
        }
    }

    /// Whether a text fits. It goes through the text and the pattern side by side. Where they part, the last `Many`
    /// takes one character more.
    #[must_use]
    pub fn fits(&self, text: &str) -> bool {
        let text = if self.is_small {
            in_small(text)
        } else {
            Cow::Borrowed(text)
        };
        let (mut at, mut index) = (0, 0);
        // The element behind the last one that takes any number of characters, and up to where that has taken them.
        let mut many: Option<(usize, usize)> = None;
        loop {
            let element = self.elements.get(index);
            if matches!(element, Some(Element::Many)) {
                index += 1;
                if index == self.elements.len() {
                    return true;
                }
                many = Some((index, at));
                continue;
            }
            if let Some(end) = element.and_then(|element| element.end_at(&text, at)) {
                at = end;
                index += 1;
                continue;
            }
            if element.is_none() && at == text.len() {
                return true;
            }
            let Some((behind, from)) = many else { return false };
            let Some(next) = text.get(from..).and_then(|rest| rest.chars().next()) else {
                return false;
            };
            let from = from + next.len_utf8();
            // The text can go on only where the element behind has a place.
            let place = match self.elements.get(behind) {
                Some(Element::Text(wanted)) => text
                    .get(from..)
                    .and_then(|rest| rest.find(&**wanted))
                    .map(|found| from + found),
                _ => Some(from),
            };
            let Some(place) = place else { return false };
            many = Some((behind, place));
            at = place;
            index = behind;
        }
    }
}

#[derive(Default)]
struct Elements(Vec<Element>);

impl Elements {
    /// Adds something to the text at the end.
    fn add(&mut self, push: impl FnOnce(&mut String)) {
        if let Some(Element::Text(text)) = self.0.last_mut() {
            push(text);
        } else {
            let mut text = String::new();
            push(&mut text);
            self.0.push(Element::Text(text));
        }
    }
}

/// One character of a set such as `a-z_`, or any other one if it begins with `^`.
fn one_of(set: &[char]) -> Element {
    let (is_other, mut rest) = match set {
        ['^', rest @ ..] => (true, rest),
        _ => (false, set),
    };
    let mut ranges = Vec::new();
    while let [from, behind @ ..] = rest {
        let (to, others) = match behind {
            ['-', to, others @ ..] => (to, others),
            _ => (from, behind),
        };
        ranges.push((*from, *to));
        rest = others;
    }
    Element::Of { ranges, is_other }
}

impl Element {
    /// The end of what fits it at a place in the text.
    fn end_at(&self, text: &str, at: usize) -> Option<usize> {
        let rest = text.get(at..)?;
        match self {
            Self::Many => None,
            Self::Text(wanted) => rest.starts_with(&**wanted).then(|| at + wanted.len()),
            Self::One => rest.chars().next().map(|letter| at + letter.len_utf8()),
            Self::Of { ranges, is_other } => {
                let letter = rest.chars().next()?;
                let is_in = ranges.iter().any(|(from, to)| (*from..=*to).contains(&letter));
                (is_in != *is_other).then(|| at + letter.len_utf8())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_like_a_pattern_whatever_its_capitals() {
        let fits = |pattern: &str, escape: Option<&str>, text: &str| {
            Pattern::like(pattern, escape).map(|pattern| pattern.fits(text))
        };
        for (pattern, text, is) in [
            ("a%", "Apple", true),
            ("%LE", "apple", true),
            ("%p_e", "apple", true),
            ("a_c", "a😀c", true),
            ("", "", true),
            ("", "a", false),
            ("%", "", true),
            ("%a%b%c%", "xxaxxbxxbxxcxx", true),
            ("%ab%ab", "abab", true),
            ("%aab", "aaab", true),
            ("ΟΔΟΣ", "οδος", true),
            ("İ", "i", true),
            ("a%", "b", false),
            ("%x%", "abc", false),
        ] {
            assert_eq!(fits(pattern, None, text), Ok(is), "{pattern}, {text}");
        }
        assert_eq!(fits("50!%", Some("!"), "50%"), Ok(true));
        assert_eq!(fits("50!%", Some("!"), "50x"), Ok(false));
        assert_eq!(fits("a!", Some("!"), "a!"), Ok(true));
        assert!(fits("a", Some(""), "a").is_err() && fits("a", Some("ab"), "a").is_err());
    }

    #[test]
    fn files_have_patterns_of_their_own() {
        for (pattern, text, is) in [
            ("*.txt", "a.txt", true),
            ("*.txt", "a.TXT", false),
            ("?[a-c]x", "1bx", true),
            ("?[^a-c]x", "1bx", false),
            ("[]]", "]", true),
            ("[^]]", "a", true),
            ("[a-]", "-", true),
            ("[a", "[a", true),
            ("[z-a]", "b", false),
            ("a*b*c", "a1b2b3c", true),
        ] {
            assert_eq!(Pattern::glob(pattern).fits(text), is, "{pattern}, {text}");
        }
        // Nothing takes for ever.
        assert!(!Pattern::glob(&format!("{}b", "*a".repeat(50))).fits(&"a".repeat(10_000)));
    }
}
