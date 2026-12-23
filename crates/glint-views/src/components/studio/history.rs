//! What the look was before each change of it, to go back to and forward again.

use glint_model::store::Brought;
use glint_model::style::ThemeFile;
use std::time::{Duration, Instant};

/// Steps of a key that follow each other within this are one change.
const ONE_CHANGE: Duration = Duration::from_millis(700);
/// How many changes are kept.
const MOST: usize = 120;

/// What a change is made with, which says whether it goes on with the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum With {
    /// A press, a word or a file: a change of its own, however soon it follows the last one.
    Press,
    /// The pointer that was pressed for this time and still is: a level that is dragged, a color that is mixed, a sticker that
    /// is moved. Until it is let go it is one change.
    Drag(usize),
    /// A key that goes a step at a time, now.
    Step(Instant),
}

impl With {
    /// Whether it goes on with a change that was made with `last`.
    fn goes_on(self, last: Self) -> bool {
        match (last, self) {
            (Self::Drag(last), Self::Drag(now)) => last == now,
            (Self::Step(last), Self::Step(now)) => now.saturating_duration_since(last) < ONE_CHANGE,
            _ => false,
        }
    }
}

/// A look, and what is known of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Look {
    /// Without a name.
    pub(super) theme: ThemeFile,
    /// The theme it began as.
    pub(super) began_as: Option<ThemeFile>,
    /// Its mode, where a theme brought that.
    pub(super) brought: Option<Brought>,
}

/// The looks before and after the one there is.
pub(super) struct History {
    before: Vec<Look>,
    after: Vec<Look>,
    now: Look,
    /// What the last change was made with.
    last: Option<With>,
}

impl History {
    pub(super) const fn new(now: Look) -> Self {
        Self {
            before: Vec::new(),
            after: Vec::new(),
            now,
            last: None,
        }
    }

    /// Takes note of the look there is, which was made `with` this if it is another one.
    pub(super) fn note(&mut self, look: Look, with: With) {
        if look.theme == self.now.theme {
            // It can have been saved under a name of its own.
            self.now = look;
            return;
        }
        let goes_on = self.last.is_some_and(|last| with.goes_on(last));
        let before = std::mem::replace(&mut self.now, look);
        if !goes_on {
            self.before.push(before);
            if self.before.len() > MOST {
                self.before.remove(0);
            }
        }
        self.after.clear();
        self.last = Some(with);
    }

    pub(super) const fn can_go_back(&self) -> bool {
        !self.before.is_empty()
    }

    pub(super) const fn can_go_forward(&self) -> bool {
        !self.after.is_empty()
    }

    /// The look before the last change, which is the one there is from now on.
    pub(super) fn back(&mut self) -> Option<Look> {
        let look = self.before.pop()?;
        self.after.push(std::mem::replace(&mut self.now, look.clone()));
        self.last = None;
        Some(look)
    }

    /// The look that was gone back from.
    pub(super) fn forward(&mut self) -> Option<Look> {
        let look = self.after.pop()?;
        self.before.push(std::mem::replace(&mut self.now, look.clone()));
        self.last = None;
        Some(look)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(name: &str) -> Look {
        Look {
            theme: ThemeFile {
                font: name.to_owned(),
                ..ThemeFile::default()
            },
            began_as: None,
            brought: None,
        }
    }

    #[test]
    fn a_look_that_is_saved_is_the_one_it_is_from_then_on() {
        let saved = |name: &str| {
            let began_as = look(name).theme;
            Look {
                began_as: Some(began_as),
                ..look("a")
            }
        };
        let mut history = History::new(look("a"));
        history.note(saved("mine"), With::Press);
        assert!(!history.can_go_back(), "it looks as it did");
        history.note(look("b"), With::Press);
        assert_eq!(history.back(), Some(saved("mine")));
    }

    #[test]
    fn one_goes_back_a_change_at_a_time_and_forward_again() {
        let mut history = History::new(look("a"));
        assert!(!history.can_go_back());
        // A drag is one change.
        for (name, with) in [
            ("b1", With::Drag(1)),
            ("b2", With::Drag(1)),
            ("b3", With::Drag(1)),
            ("c", With::Drag(2)),
        ] {
            history.note(look(name), with);
        }
        assert_eq!(history.back(), Some(look("b3")));
        // What the settings then say is no change.
        history.note(look("b3"), With::Press);
        assert_eq!(history.back(), Some(look("a")));
        assert_eq!(history.back(), None);
        assert_eq!(history.forward(), Some(look("b3")));
        assert!(history.can_go_forward());
        // Another way is taken: there is no way forward any more.
        history.note(look("d"), With::Press);
        assert_eq!(history.forward(), None);
        assert_eq!(history.back(), Some(look("b3")));
    }

    #[test]
    fn each_press_is_a_change_and_the_steps_of_a_key_are_one_until_they_stop() {
        let start = Instant::now();
        let step = |ms: u64| With::Step(start + Duration::from_millis(ms));
        let mut history = History::new(look("a"));
        history.note(look("b"), With::Press);
        history.note(look("c"), With::Press);
        for (name, with) in [
            ("d1", step(0)),
            ("d2", step(500)),
            ("d3", step(1000)),
            ("e", step(3000)),
        ] {
            history.note(look(name), with);
        }
        let back: Vec<_> = std::iter::from_fn(|| history.back()).collect();
        assert_eq!(back, ["d3", "c", "b", "a"].map(look));
    }

    #[test]
    fn only_so_many_are_kept() {
        let mut history = History::new(look("0"));
        for nth in 1..=MOST + 5 {
            history.note(look(&nth.to_string()), With::Press);
        }
        let mut steps = 0;
        while history.back().is_some() {
            steps += 1;
        }
        assert_eq!(steps, MOST);
    }
}
