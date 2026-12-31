//! What was done to a drawing, step by step, to go back in and forth again.

/// The steps of something that is changed: what it is now, what it was, and what it was before that was taken back.
#[derive(Debug, Clone, PartialEq)]
pub struct Steps<T> {
    /// Each as it was, the oldest first. There is one at least.
    all: Vec<T>,
    /// Which of them it is now.
    at: usize,
}

impl<T: PartialEq> Steps<T> {
    /// How many there are at most. The oldest go first.
    pub const MOST: usize = 100;

    /// The one that everything begins with.
    pub fn new(first: T) -> Self {
        Self {
            all: vec![first],
            at: 0,
        }
    }

    /// What it is now.
    #[must_use]
    pub fn now(&self) -> &T {
        &self.all[self.at]
    }

    /// Goes on to `next`. What was taken back is gone then. The same again is no step.
    pub fn goes(&mut self, next: T) {
        if *self.now() == next {
            return;
        }
        self.all.truncate(self.at + 1);
        self.all.push(next);
        if self.all.len() > Self::MOST {
            self.all.remove(0);
        }
        self.at = self.all.len() - 1;
    }

    /// Whether there is a step back, or one forth.
    #[must_use]
    pub const fn can_go(&self, back: bool) -> bool {
        if back {
            self.at > 0
        } else {
            self.at + 1 < self.all.len()
        }
    }

    /// Goes a step back, or forth again. Whether there was one.
    pub const fn go(&mut self, back: bool) -> bool {
        let can = self.can_go(back);
        if can {
            self.at = if back { self.at - 1 } else { self.at + 1 };
        }
        can
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_go_back_and_forth_until_something_else_is_done() {
        let mut steps = Steps::new(0);
        assert!(!steps.can_go(true) && !steps.can_go(false) && !steps.go(true));
        for next in [1, 2, 2, 3] {
            steps.goes(next);
        }
        assert!(steps.go(true) && steps.go(true));
        assert_eq!(*steps.now(), 1);
        assert!(steps.go(false));
        assert_eq!(*steps.now(), 2);
        steps.goes(9);
        assert!(!steps.can_go(false) && steps.go(true));
        assert_eq!(*steps.now(), 2);
    }

    #[test]
    fn the_oldest_steps_go_first() {
        let mut steps = Steps::new(0);
        for next in 1..=Steps::<usize>::MOST {
            steps.goes(next);
        }
        while steps.go(true) {}
        assert_eq!(*steps.now(), 1);
    }
}
