//! Which rows of a table are ticked, or which tiles.

use super::{Does, Pick};
use std::collections::BTreeSet;

/// What is ticked, by the plugin or by the person: whoever said it last.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Ticks {
    pick: Pick,
    numbers: BTreeSet<usize>,
    /// What the plugin said last that counted. What is ticked now can be the person's.
    said: Option<BTreeSet<usize>>,
    /// Whether the person has ticked others since the plugin has heard of them.
    is_untold: bool,
}

impl Ticks {
    /// What the plugin has ticked where a page is new.
    #[must_use]
    pub fn new(does: &Does) -> Self {
        let said = picked_of(does);
        Self {
            pick: does.pick,
            numbers: said.clone().unwrap_or_default(),
            said,
            is_untold: false,
        }
    }

    /// Takes what the plugin says now that the page is shown again. Each of them has the number in `stood` that it had
    /// before, unless it is new.
    ///
    /// A tick goes with what it is on. What the plugin says counts for what is new, and for all of them once that is
    /// something else than it said before, unless the person has ticked others that it is yet to hear of (`is_waited`).
    /// Where only one can be ticked and the person has taken that away, it counts again too: a plugin can have it that
    /// there is always one.
    pub fn take(&mut self, does: &Does, is_waited: bool, stood: &[Option<usize>]) {
        if self.pick != does.pick {
            *self = Self::new(does);
            return;
        }
        let says = picked_of(does);
        let is_said = |number: usize| says.as_ref().is_some_and(|says| says.contains(&number));
        // What of `ticked` is there still, with what is new.
        let goes_on = |ticked: &BTreeSet<usize>| -> BTreeSet<usize> {
            let each = stood.iter().enumerate();
            let is_ticked = each.filter(|(now, stood)| match stood {
                Some(before) => ticked.contains(before),
                None => is_said(*now),
            });
            is_ticked.map(|(now, _)| now).collect()
        };
        let said = self.said.as_ref().map(goes_on);
        let has_none = self.takes_one() && self.numbers.is_empty();
        let is_late = is_waited && self.is_untold;
        if !is_late && says.is_some() && (says != said || has_none) {
            *self = Self::new(does);
            return;
        }
        self.numbers = goes_on(&self.numbers);
        self.said = says.and(said);
        // What is new doesn't take the place of what the person has ticked.
        if self.pick == Pick::One && self.numbers.len() > 1 {
            self.numbers.retain(|&now| stood.get(now).copied().flatten().is_some());
        }
    }

    /// The plugin hears now of all that is ticked.
    pub fn tell(&mut self) {
        self.is_untold = false;
    }

    /// Whether any can be ticked.
    #[must_use]
    pub fn is_possible(&self) -> bool {
        self.pick != Pick::None
    }

    /// Whether several can be.
    #[must_use]
    pub fn takes_many(&self) -> bool {
        self.pick == Pick::Many
    }

    /// The numbers of those that are, from the first on.
    #[must_use]
    pub fn numbers(&self) -> &BTreeSet<usize> {
        &self.numbers
    }

    /// Whether the one of the number `number` is.
    #[must_use]
    pub fn has(&self, number: usize) -> bool {
        self.numbers.contains(&number)
    }

    /// Whether a tick takes the place of the one before.
    #[must_use]
    pub fn takes_one(&self) -> bool {
        self.pick == Pick::One
    }

    /// Ticks the one of the number `number`, or takes that away. Whether that changed something.
    pub fn turn(&mut self, number: usize) -> bool {
        if !self.is_possible() {
            return false;
        }
        if !self.numbers.remove(&number) {
            if self.pick == Pick::One {
                self.numbers.clear();
            }
            self.numbers.insert(number);
        }
        self.is_untold = true;
        true
    }

    /// Ticks all `count` of them, or none. Whether that changed something.
    pub fn turn_all(&mut self, count: usize, is_on: bool) -> bool {
        let numbers = if is_on && self.takes_many() {
            (0..count).collect()
        } else {
            BTreeSet::new()
        };
        let is_changed = numbers != self.numbers;
        self.numbers = numbers;
        self.is_untold |= is_changed;
        is_changed
    }
}

/// What the plugin has ticked, if it says so.
fn picked_of(does: &Does) -> Option<BTreeSet<usize>> {
    does.picked.as_ref().map(|picked| picked.iter().copied().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn does(pick: Pick, picked: Option<&[usize]>) -> Does {
        Does {
            pick,
            picked: picked.map(<[usize]>::to_vec),
            ..Does::default()
        }
    }

    fn numbers(ticks: &Ticks) -> Vec<usize> {
        ticks.numbers().iter().copied().collect()
    }

    /// Each of the first `count` is where it was.
    fn stays(count: usize) -> Vec<Option<usize>> {
        (0..count).map(Some).collect()
    }

    #[test]
    fn what_is_ticked_is_what_was_said_last() {
        let says = |picked| does(Pick::Many, Some(picked));
        let mut ticks = Ticks::new(&says(&[3, 1]));
        assert_eq!(numbers(&ticks), [1, 3]);
        assert!(ticks.turn(2) && ticks.turn(3));
        assert_eq!(numbers(&ticks), [1, 2], "the person");
        ticks.take(&says(&[3, 1]), false, &stays(5));
        assert_eq!(numbers(&ticks), [1, 2], "the plugin says nothing new");
        ticks.take(&says(&[0]), false, &stays(5));
        assert_eq!(numbers(&ticks), [0], "it does now");
        assert!(ticks.turn(4));
        ticks.take(&says(&[]), true, &stays(5));
        assert_eq!(numbers(&ticks), [0, 4], "it hasn't heard of the last one yet");
        ticks.take(&says(&[]), false, &stays(5));
        assert_eq!(numbers(&ticks), [0; 0]);
    }

    #[test]
    fn a_tick_goes_with_what_it_was_on() {
        let says_nothing = does(Pick::Many, None);
        let mut ticks = Ticks::new(&says_nothing);
        assert!(ticks.turn_all(4, true) && !ticks.turn_all(4, true));
        ticks.take(&says_nothing, false, &[Some(0), Some(1), None, Some(3)]);
        assert_eq!(numbers(&ticks), [0, 1, 3]);
        ticks.take(&says_nothing, false, &[Some(2), Some(3), Some(1), Some(0)]);
        assert_eq!(numbers(&ticks), [1, 2, 3]);
        assert!(ticks.turn_all(4, false) && !ticks.turn_all(4, false));
        assert_eq!(numbers(&ticks), [0; 0]);
    }

    /// A plugin that ticks all there is says so of what is new too, and the person has unticked something else meanwhile.
    #[test]
    fn what_is_new_is_ticked_as_the_plugin_says() {
        let says = |picked| does(Pick::Many, Some(picked));
        let mut ticks = Ticks::new(&says(&[0, 1]));
        assert!(ticks.turn(1));
        ticks.take(&says(&[0, 1, 2]), false, &[None, Some(0), Some(1)]);
        assert_eq!(numbers(&ticks), [0, 1], "one stands above them now");
        ticks.take(&says(&[0, 1, 2]), false, &[Some(0), Some(1), None]);
        assert_eq!(numbers(&ticks), [0, 1, 2], "another one is in the place of the last");
        ticks.take(&says(&[0]), false, &[Some(0), None]);
        assert_eq!(numbers(&ticks), [0], "and of what is new it can say that it isn't");
        ticks.take(&says(&[1]), false, &stays(2));
        assert_eq!(numbers(&ticks), [1], "it says something else of what was there");
    }

    #[test]
    fn what_is_new_leaves_the_one_that_the_person_ticked() {
        let says = does(Pick::One, Some(&[0]));
        let mut ticks = Ticks::new(&says);
        assert!(ticks.turn(1));
        ticks.take(&says, false, &[None, Some(1)]);
        assert_eq!(numbers(&ticks), [1]);
        ticks.take(&says, false, &[None, None]);
        assert_eq!(numbers(&ticks), [0], "that one is gone");
    }

    #[test]
    fn the_only_one_is_ticked_again_if_the_plugin_says_so() {
        let says = |picked| does(Pick::One, Some(picked));
        let mut ticks = Ticks::new(&says(&[1]));
        assert!(ticks.turn(1));
        ticks.take(&says(&[1]), true, &stays(3));
        assert_eq!(numbers(&ticks), [0; 0], "it hasn't heard of that yet");
        ticks.take(&says(&[1]), false, &stays(3));
        assert_eq!(numbers(&ticks), [1]);
        assert!(ticks.turn(1));
        ticks.take(&says(&[]), false, &stays(3));
        assert_eq!(numbers(&ticks), [0; 0]);
    }

    #[test]
    fn what_the_plugin_says_is_too_old_only_for_what_it_is_yet_to_hear_of() {
        let says = |picked| does(Pick::Many, Some(picked));
        let mut ticks = Ticks::new(&says(&[0]));
        ticks.take(&says(&[1]), true, &stays(3));
        assert_eq!(numbers(&ticks), [1], "the person did something else");
        assert!(ticks.turn(2));
        ticks.take(&says(&[0]), true, &stays(3));
        assert_eq!(numbers(&ticks), [1, 2]);
        ticks.tell();
        ticks.take(&says(&[0]), true, &stays(3));
        assert_eq!(numbers(&ticks), [0]);
    }

    #[test]
    fn no_more_can_be_ticked_than_the_plugin_lets() {
        let mut one = Ticks::new(&does(Pick::One, None));
        assert!(one.turn(1) && one.turn(2));
        assert_eq!(numbers(&one), [2], "the next takes its place");
        assert!(one.turn(2));
        assert_eq!(numbers(&one), [0; 0]);
        one.take(&does(Pick::None, None), false, &stays(3));
        assert!(!one.is_possible() && !one.turn(1) && !one.has(1));
    }
}
