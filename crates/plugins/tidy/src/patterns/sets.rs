//! Which letters a pattern takes at a place, and which are the same where the case doesn't matter.

use glint_win::unicode::{Property, folded};
use std::collections::HashMap;
use std::sync::LazyLock;

/// How the case of letters counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Case {
    /// "a" is another letter than "A".
    Counts,
    /// Letters with the same capital are the same, as JavaScript has it without the flag "u".
    ByCapitals,
    /// Letters are the same that Unicode folds into one.
    ByFolding,
}

/// Some letters that have a name in patterns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Class {
    /// `\d`
    Digits,
    /// `\s`
    Spaces,
    /// `\w`, and whether it has the two signs too that are an "s" and a "k" in another case.
    Words(bool),
    /// `\p{…}`
    Of(Property),
    /// `\p{Any}`
    Any,
    /// `\p{ASCII}`
    Ascii,
}

/// A part of a set.
#[derive(Debug, Clone, Copy)]
pub(super) enum Part {
    /// The letters from one to another.
    Letters(u32, u32),
    /// Those of a class, or all others.
    Class { class: Class, is_not: bool },
}

/// Some letters: `[a-z_]`, `[^\s]`, `\d`.
#[derive(Debug, Clone)]
pub(super) struct Set {
    pub(super) parts: Vec<Part>,
    /// Whether it has all letters but these.
    pub(super) is_not: bool,
    pub(super) case: Case,
}

impl Class {
    fn has(self, letter: u32) -> bool {
        match self {
            Self::Digits => is_between(letter, '0', '9'),
            Self::Spaces => is_space(letter),
            Self::Words(has_more) => is_word(letter, has_more),
            Self::Of(property) => property.is_of(letter),
            Self::Any => true,
            Self::Ascii => letter < ASCII,
        }
    }
}

fn is_between(letter: u32, first: char, last: char) -> bool {
    (u32::from(first)..=u32::from(last)).contains(&letter)
}

/// A letter of a text.
#[derive(Debug, Clone, Copy)]
pub(super) struct Letter {
    pub(super) own: u32,
    /// What it is compared as where the case doesn't matter.
    pub(super) plain: u32,
}

impl Letter {
    /// The one that counts for a part of a pattern.
    pub(super) fn by(self, case: Case) -> u32 {
        if case == Case::Counts { self.own } else { self.plain }
    }
}

/// How many letters ASCII has.
pub(super) const ASCII: u32 = 0x80;

/// What a line ends with.
pub(super) const fn is_line_end(letter: u32) -> bool {
    matches!(letter, 0x0a | 0x0d | 0x2028 | 0x2029)
}

const fn is_space(letter: u32) -> bool {
    matches!(
        letter,
        0x09..=0x0d | 0x20 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029 | 0x202f | 0x205f | 0x3000 | 0xfeff
    )
}

/// Whether a letter is one of a word. With the flags "i" and "u" together, these are also the long s and the sign of Kelvin.
pub(super) const fn is_word(letter: u32, has_more: bool) -> bool {
    matches!(letter, 0x30..=0x39 | 0x41..=0x5a | 0x5f | 0x61..=0x7a) || (has_more && matches!(letter, 0x17f | 0x212a))
}

/// The capital of a letter, where it has one that is a single sign. JavaScript never takes one outside of ASCII for one in it.
fn capital(letter: u32) -> u32 {
    if let Some(own) = char::from_u32(letter).filter(char::is_ascii) {
        return own.to_ascii_uppercase().into();
    }
    let mut capitals = char::from_u32(letter).into_iter().flat_map(char::to_uppercase);
    let (first, second) = (capitals.next().map_or(letter, u32::from), capitals.next());
    let is_right = second.is_none() && first <= 0xffff && (letter < ASCII || first >= ASCII);
    if is_right { first } else { letter }
}

/// What a letter is compared as.
pub(super) fn plain(letter: u32, case: Case) -> u32 {
    match case {
        Case::Counts => letter,
        Case::ByCapitals => capital(letter),
        Case::ByFolding => folded(letter),
    }
}

/// Letters that are one without their case, by what they are compared as. Those that are alone aren't in it.
type Same = HashMap<u32, Vec<u32>>;

fn same_by(last: u32, plain: impl Fn(u32) -> u32) -> Same {
    let mut same: Same = HashMap::new();
    for letter in 0..=last {
        let own = plain(letter);
        if own != letter {
            same.entry(own).or_insert_with(|| vec![own]).push(letter);
        }
    }
    same
}

static SAME_CAPITAL: LazyLock<Same> = LazyLock::new(|| same_by(0xffff, capital));
/// No letter with a case is behind the one that this ends with.
static SAME_FOLDED: LazyLock<Same> = LazyLock::new(|| same_by(0x1_ffff, folded));

impl Set {
    fn has_own(&self, letter: u32) -> bool {
        self.parts.iter().any(|part| match *part {
            Part::Letters(first, last) => (first..=last).contains(&letter),
            Part::Class { class, is_not } => class.has(letter) != is_not,
        })
    }

    /// The letters of ASCII that it has, with a bit for each.
    pub(super) fn ascii(&self) -> u128 {
        let letters = (0..ASCII).filter(|own| {
            let plain = plain(*own, self.case);
            self.has(Letter { own: *own, plain })
        });
        letters.fold(0, |all, letter| all | (1 << letter))
    }

    /// Whether it has a letter.
    pub(super) fn has(&self, letter: Letter) -> bool {
        // The same letters in the other case are in ASCII, too, by their capitals.
        if let (Case::ByCapitals, Some(own)) = (self.case, char::from_u32(letter.own).filter(char::is_ascii)) {
            let both = [own.to_ascii_uppercase(), own.to_ascii_lowercase()];
            return both.into_iter().any(|own| self.has_own(own.into())) != self.is_not;
        }
        let same = match self.case {
            Case::Counts => None,
            Case::ByCapitals => SAME_CAPITAL.get(&letter.plain),
            Case::ByFolding => SAME_FOLDED.get(&letter.plain),
        };
        let has = match same {
            Some(all) => all.iter().any(|letter| self.has_own(*letter)),
            None => self.has_own(letter.own),
        };
        has != self.is_not
    }
}
