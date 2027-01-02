//! What a pattern can begin with. Most names have nothing in them that a pattern is for, and their letters say so before
//! anything is tried.

use super::parse::Node;
use super::sets::{ASCII, Case, Letter, is_line_end, is_word, plain};

/// What something can begin with that a part of a pattern finds. It never leaves out what could be.
#[derive(Debug, Clone, Copy)]
pub(super) struct Begins {
    /// The letters of ASCII that can be first, with a bit for each.
    anywhere: u128,
    /// Those that can be it only at the edge of a word.
    at_edge: u128,
    /// The same for all others, of which many have the same bit: by what is left of them after 64. One that is compared without
    /// its case has that of what it is compared as.
    others: u64,
    /// Whether it can be found without a letter. Then no letter says anything.
    can_be_nothing: bool,
    /// Whether it is found only where the text begins.
    is_at_begin: bool,
}

/// A place in a text: the letter there, and the one before it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Here {
    letter: Option<Letter>,
    before: Option<u32>,
}

/// The bit of a letter outside of ASCII.
const fn bit_of(letter: u32) -> u64 {
    1 << (letter % 64)
}

impl Begins {
    const NOTHING: Self = Self {
        anywhere: 0,
        at_edge: 0,
        others: 0,
        can_be_nothing: true,
        is_at_begin: false,
    };

    fn one_of(is_it: impl Fn(u32) -> bool, others: u64) -> Self {
        let letters = (0..ASCII).filter(|letter| is_it(*letter));
        Self {
            anywhere: letters.fold(0, |all, letter| all | (1 << letter)),
            others,
            can_be_nothing: false,
            ..Self::NOTHING
        }
    }

    /// What that is for a part of a pattern which is read onwards.
    pub(super) fn of(node: &Node) -> Self {
        match node {
            Node::Letter(letter, case) => {
                let wanted = plain(*letter, *case);
                // Folded, the long s is an "s" and the sign of Kelvin a "k".
                let has_others = wanted >= ASCII || *case == Case::ByFolding;
                let others = if has_others { bit_of(wanted) } else { 0 };
                Self::one_of(|own| plain(own, *case) == wanted, others)
            }
            Node::Any(has_lines) => Self::one_of(|own| *has_lines || !is_line_end(own), u64::MAX),
            Node::Set(set) => Self {
                anywhere: set.ascii(),
                others: u64::MAX,
                can_be_nothing: false,
                ..Self::NOTHING
            },
            Node::Begin(of_lines) => Self {
                is_at_begin: !of_lines,
                ..Self::NOTHING
            },
            Node::End(_) | Node::Edge { .. } | Node::Look { .. } | Node::Repeat { most: 0, .. } => Self::NOTHING,
            // A look ahead can have found something for it.
            Node::Again(..) => Self {
                can_be_nothing: true,
                ..Self::one_of(|_| true, u64::MAX)
            },
            Node::All(nodes) => Self::of_all(nodes),
            Node::One(nodes) => nodes.iter().map(Self::of).reduce(Self::or).unwrap_or(Self::NOTHING),
            Node::Repeat { node, least: 0, .. } => Self {
                can_be_nothing: true,
                is_at_begin: false,
                ..Self::of(node)
            },
            Node::Group(_, node) | Node::Repeat { node, .. } => Self::of(node),
        }
    }

    /// The same for one part after another.
    fn of_all(nodes: &[Node]) -> Self {
        let (mut all, mut is_at_edge) = (Self::NOTHING, false);
        for node in nodes {
            let own = Self::of(node);
            all.is_at_begin |= own.is_at_begin;
            if !all.can_be_nothing {
                continue;
            }
            // Whatever is before it is nothing when this is first, so an edge before it is one at the beginning.
            if is_at_edge {
                all.at_edge |= own.anywhere | own.at_edge;
            } else {
                all.anywhere |= own.anywhere;
                all.at_edge |= own.at_edge;
            }
            all.others |= own.others;
            all.can_be_nothing = own.can_be_nothing;
            is_at_edge |= matches!(node, Node::Edge { is_not: false, .. });
        }
        all
    }

    const fn or(self, other: Self) -> Self {
        Self {
            anywhere: self.anywhere | other.anywhere,
            at_edge: self.at_edge | other.at_edge,
            others: self.others | other.others,
            can_be_nothing: self.can_be_nothing || other.can_be_nothing,
            is_at_begin: self.is_at_begin && other.is_at_begin,
        }
    }

    pub(super) const fn is_at_begin(&self) -> bool {
        self.is_at_begin
    }

    /// What there is at a place in the letters of a text.
    pub(super) fn here(text: &[Letter], at: usize) -> Here {
        let before = at.checked_sub(1).and_then(|at| text.get(at));
        Here {
            letter: text.get(at).copied(),
            before: before.map(|letter| letter.own),
        }
    }

    /// Whether it can begin at such a place.
    pub(super) fn can_be(&self, Here { letter, before }: Here) -> bool {
        if self.can_be_nothing {
            return true;
        }
        let Some(Letter { own: letter, plain }) = letter else {
            return false;
        };
        if letter >= ASCII {
            return self.others & (bit_of(letter) | bit_of(plain)) != 0;
        }
        let has = |all: u128| (all >> letter) & 1 == 1;
        // Of the letters outside of ASCII, two can be of words.
        let is_edge = || {
            before.map_or_else(
                || is_word(letter, false),
                |before| before >= ASCII || is_word(before, false) != is_word(letter, false),
            )
        };
        has(self.anywhere) || (has(self.at_edge) && is_edge())
    }

    /// Whether it can begin anywhere in a text.
    pub(super) fn can_be_in(&self, text: &str) -> bool {
        let (mut before, most) = (None, if self.is_at_begin { 1 } else { usize::MAX });
        self.can_be_nothing
            || text.bytes().take(most).any(|byte| {
                let own = u32::from(byte);
                // Which letter it is outside of ASCII isn't looked at here. Each of its bytes says that it is one.
                let is_other = own >= ASCII && self.others != 0;
                let letter = Some(Letter { own, plain: own });
                let can_be = is_other || (own < ASCII && self.can_be(Here { letter, before }));
                before = Some(own);
                can_be
            })
    }
}
