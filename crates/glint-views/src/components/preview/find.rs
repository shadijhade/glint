//! Finding in what is previewed: what the find bar and a previewer say to each other, and the matches a previewer goes
//! through. What a match is, [`glint_model::find`] says.

use crate::kit::prelude::*;
use crate::t;
use glint_model::find::Words;
use glint_model::format::format_count;
use std::ops::Range;

/// The most matches in a text that are gone through.
const MOST_IN_TEXT: usize = 10_000;

/// How words are looked for in a previewer.
#[derive(Clone, Debug)]
pub enum Searched {
    /// With the find bar over it.
    ByBar,
    /// With a box of its own, which leaves only what has them.
    ByBox(Entity<InputState>),
}

/// What the find bar asks of a previewer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindCommand {
    /// Look for what is typed, and go to the first match from where the previewer stands. An empty text ends the
    /// search.
    Look(SharedString),
    /// Go to the match after the one gone to: after the last one, the first.
    Next,
    /// Go to the match before it: before the first one, the last.
    Previous,
}

/// What the find bar says of what is looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindStatus {
    pub text: SharedString,
    /// There is a match to go to.
    pub any: bool,
    /// The search goes on, so `text` isn't the last word yet.
    pub searching: bool,
}

/// How far a search has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reach {
    /// It goes on.
    Searching,
    /// To the end: the matches are all there are.
    End,
    /// To as many matches as are kept. There are more.
    Full,
}

/// The matches found so far, first to last, and the one gone to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Matches<T> {
    places: Vec<Range<T>>,
    /// The index of the one gone to.
    at: Option<usize>,
    /// Where the previewer stood when the search began: the first match gone to is the first one from here on. None once
    /// it is known that there is none.
    from: Option<T>,
    most: usize,
    reach: Reach,
}

impl<T: Copy + Ord> Matches<T> {
    /// None yet, of a search that begins at `from` and keeps `most` of them.
    #[must_use]
    pub fn new(from: T, most: usize) -> Self {
        Self {
            places: Vec::new(),
            at: None,
            from: Some(from),
            most,
            reach: Reach::Searching,
        }
    }

    /// Takes more matches: some that follow each other, with none between them of those it has. When the search is
    /// `over`, there are no more.
    pub fn add(&mut self, places: impl IntoIterator<Item = Range<T>>, over: bool) {
        let mut places = places.into_iter();
        let more: Vec<Range<T>> = places.by_ref().take(self.most - self.places.len()).collect();
        if places.next().is_some() {
            self.reach = Reach::Full;
        } else if over {
            self.reach = Reach::End;
        }
        if let Some(first) = more.first() {
            let before = self.places.partition_point(|place| place.start < first.start);
            self.at = self.at.map(|at| if at < before { at } else { at + more.len() });
            self.places.splice(before..before, more);
        }
        self.begin();
    }

    /// Every place from the one the search began at to the end was looked at. The first match gone to is the first of
    /// all, unless one was gone to.
    pub fn go_round(&mut self) {
        self.from = None;
        self.begin();
    }

    /// Goes to the first match, as soon as it is known which one that is.
    fn begin(&mut self) {
        if self.at.is_some() || self.places.is_empty() {
            return;
        }
        let next = self
            .from
            .map_or(0, |from| self.places.partition_point(|place| place.start < from));
        self.at = if next < self.places.len() {
            Some(next)
        } else {
            self.is_over().then_some(0)
        };
    }

    /// Whether nothing more will be found.
    #[must_use]
    pub fn is_over(&self) -> bool {
        self.reach != Reach::Searching
    }

    /// All of them.
    #[must_use]
    pub fn places(&self) -> &[Range<T>] {
        &self.places
    }

    /// The one gone to.
    #[must_use]
    pub fn current(&self) -> Option<Range<T>> {
        self.places.get(self.at?).cloned()
    }

    /// Goes to the next one, or to the one before, round the ends.
    pub fn step(&mut self, forward: bool) {
        let Some(last) = self.places.len().checked_sub(1) else {
            return;
        };
        self.at = Some(match self.at {
            Some(at) if forward && at < last => at + 1,
            Some(at) if !forward && at > 0 => at - 1,
            _ if forward => 0,
            _ => last,
        });
    }

    /// What there is to say of them. `part` says that only a part of the file is shown, and was searched.
    #[must_use]
    pub fn status(&self, part: bool) -> FindStatus {
        let total = format_count(self.places.len());
        let text = match (self.at.map(|at| format_count(at + 1)), self.reach) {
            (None, Reach::Searching) => t!("Searching…"),
            (None, _) if part => t!("No matches in the part shown"),
            (None, _) => t!("No matches"),
            // For translators: the third match of 120 found while the search goes on: "3 of 120 so far".
            (Some(n), Reach::Searching) => t!("{n} of {total} so far", n = n, total = total),
            (Some(n), Reach::End) => t!("{n} of {total}", n = n, total = total),
            // For translators: the third match, of more than are counted: "3 of more than 10,000".
            (Some(n), Reach::Full) => t!("{n} of more than {total}", n = n, total = total),
        };
        FindStatus {
            text,
            any: !self.places.is_empty(),
            searching: !self.is_over(),
        }
    }
}

/// What is looked for in a text that is all there, and its matches.
pub struct TextSearch {
    /// What was typed, to look for it again when the text is another.
    pub typed: SharedString,
    pub matches: Matches<usize>,
}

impl TextSearch {
    /// Looks for what is `typed` in `text`, to begin at `from`. None when nothing is typed.
    #[must_use]
    pub fn new(typed: SharedString, text: &str, from: usize) -> Option<Self> {
        if typed.is_empty() {
            return None;
        }
        let words = Words::new(&typed);
        let mut matches = Matches::new(from, MOST_IN_TEXT);
        matches.add(words.iter().flat_map(|words| words.places(text)), true);
        Some(Self { typed, matches })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A match of one byte at each of these places.
    fn at(places: &[usize]) -> impl Iterator<Item = Range<usize>> {
        places.iter().map(|&place| place..place + 1)
    }

    fn says(matches: &Matches<usize>) -> String {
        matches.status(false).text.to_string()
    }

    #[test]
    fn the_first_match_gone_to_is_the_first_from_where_the_previewer_stood() {
        let mut matches = Matches::new(5, 10);
        matches.add(at(&[1, 5, 9]), true);
        assert_eq!((matches.current(), says(&matches).as_str()), (Some(5..6), "2 of 3"));
        // With none after that place, it is the first of all.
        let mut matches = Matches::new(10, 10);
        matches.add(at(&[1, 5, 9]), true);
        assert_eq!((matches.current(), says(&matches).as_str()), (Some(1..2), "1 of 3"));
    }

    #[test]
    fn a_search_that_goes_on_waits_for_the_match_after_that_place() {
        let mut matches = Matches::new(5, 10);
        assert_eq!((matches.current(), says(&matches).as_str()), (None, "Searching…"));
        assert!(!matches.status(false).any);
        matches.add(at(&[1, 3]), false);
        assert_eq!((matches.current(), says(&matches).as_str()), (None, "Searching…"));
        assert!(matches.status(false).any, "there is one to go to already");
        matches.add(at(&[7]), false);
        assert_eq!(
            (matches.current(), says(&matches).as_str()),
            (Some(7..8), "3 of 3 so far")
        );
        assert!(matches.status(false).searching);
        // More matches, and the end of the search, leave the one gone to.
        matches.add(at(&[8]), false);
        matches.add(at(&[]), true);
        assert_eq!((matches.current(), says(&matches).as_str()), (Some(7..8), "3 of 4"));
        assert!(!matches.status(false).searching);
    }

    #[test]
    fn matches_found_out_of_order_take_their_place_among_the_others() {
        let mut matches = Matches::new(5, 10);
        matches.add(at(&[7, 8]), false);
        assert_eq!(
            (matches.current(), says(&matches).as_str()),
            (Some(7..8), "1 of 2 so far")
        );
        // The one gone to stays it, whatever is found before it.
        matches.add(at(&[1, 2]), false);
        matches.add(at(&[4]), false);
        assert_eq!(matches.places(), [1..2, 2..3, 4..5, 7..8, 8..9]);
        assert_eq!(
            (matches.current(), says(&matches).as_str()),
            (Some(7..8), "4 of 5 so far")
        );
        matches.add(at(&[9]), true);
        assert_eq!((matches.current(), says(&matches).as_str()), (Some(7..8), "4 of 6"));
    }

    #[test]
    fn a_search_that_went_round_the_end_goes_to_the_first_match_it_finds() {
        let mut matches = Matches::new(5, 10);
        matches.go_round();
        assert_eq!(matches.current(), None);
        matches.add(at(&[3]), false);
        assert_eq!(
            (matches.current(), says(&matches).as_str()),
            (Some(3..4), "1 of 1 so far")
        );
        // One found before it is gone to by now as well.
        let mut matches = Matches::new(5, 10);
        matches.add(at(&[1, 2]), false);
        assert_eq!(matches.current(), None);
        matches.go_round();
        assert_eq!(matches.current(), Some(1..2));
    }

    #[test]
    fn steps_go_round_the_ends() {
        let mut matches = Matches::new(0, 10);
        matches.add(at(&[1, 3, 5]), true);
        let mut gone_to = |forward| {
            matches.step(forward);
            matches.current().map(|place| place.start)
        };
        assert_eq!(
            [gone_to(true), gone_to(true), gone_to(true)],
            [Some(3), Some(5), Some(1)]
        );
        assert_eq!([gone_to(false), gone_to(false)], [Some(5), Some(3)]);
        // Before the search has come to the place it began at, they begin at the ends.
        let mut waiting = Matches::new(9, 10);
        waiting.add(at(&[1, 3]), false);
        let mut back = waiting.clone();
        waiting.step(true);
        back.step(false);
        assert_eq!((waiting.current(), back.current()), (Some(1..2), Some(3..4)));
    }

    #[test]
    fn no_match_is_said_for_what_was_searched() {
        let mut matches = Matches::new(0, 10);
        matches.add(at(&[]), true);
        matches.step(true);
        assert_eq!(matches.current(), None);
        assert_eq!(says(&matches), "No matches");
        assert_eq!(matches.status(true).text, "No matches in the part shown");
        assert!(!matches.status(true).any);
    }

    #[test]
    fn no_more_than_the_most_are_kept_and_the_rest_are_said_to_be_there() {
        let mut matches = Matches::new(0, 2);
        matches.add(at(&[1, 2]), false);
        assert!(!matches.is_over());
        matches.add(at(&[3, 4]), false);
        assert!(matches.is_over());
        assert_eq!(matches.places(), [1..2, 2..3]);
        assert_eq!(says(&matches), "1 of more than 2");
        // As many as are kept, and no more, are all there are.
        let mut matches = Matches::new(0, 2);
        matches.add(at(&[1, 2]), true);
        assert_eq!(says(&matches), "1 of 2");
    }

    #[test]
    fn a_text_is_searched_from_a_place_in_it() {
        let search = TextSearch::new("ab".into(), "ab AB ab", 1).expect("something is typed");
        assert_eq!(search.matches.places(), [0..2, 3..5, 6..8]);
        assert_eq!(search.matches.current(), Some(3..5));
        assert!(TextSearch::new("".into(), "ab", 0).is_none());
        // More than can be looked for is in no text.
        let search = TextSearch::new("a".repeat(2000).into(), "a", 0).expect("something is typed");
        assert_eq!(says(&search.matches), "No matches");
    }
}
