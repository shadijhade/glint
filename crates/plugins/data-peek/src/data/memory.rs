//! Counts what is kept in memory, so that work that needs too much ends with a sentence while there is still some.

use glint_plugin::fault::{Done, Fault};
use glint_plugin::say;
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

/// About how many bytes can be kept at once. Glint gives a plugin 1 GB, and what reads a file needs a part of that.
const MOST_BYTES: usize = 560 << 20;

/// What all work keeps together, as there is only one memory.
static ALL: AtomicUsize = AtomicUsize::new(0);

/// Says that there isn't enough memory for something.
#[must_use]
pub fn shortage() -> Fault {
    Fault::said(say!(
        "There isn't enough memory for so much at once. Ask with SQL for fewer rows or columns"
    ))
}

/// Whether something ended because it needed too much memory, so that less of it may still work.
#[must_use]
pub fn is_shortage(fault: &Fault) -> bool {
    *fault == shortage()
}

/// About how many bytes more could be kept.
#[must_use]
pub fn left() -> usize {
    MOST_BYTES.saturating_sub(ALL.load(Ordering::Relaxed))
}

/// Counts what one part of the work keeps. Once it is gone, nothing of that is kept any more.
#[derive(Debug, Default)]
pub struct Memory {
    size: Cell<usize>,
}

impl Memory {
    /// Counts from nothing on.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// About how many bytes it is.
    #[must_use]
    pub const fn size(&self) -> usize {
        self.size.get()
    }

    /// Says that it is so many bytes more.
    ///
    /// # Errors
    ///
    /// Once all that is kept is too much.
    pub fn grow(&self, bytes: usize) -> Done {
        self.size.set(self.size.get() + bytes);
        let all = ALL.fetch_add(bytes, Ordering::Relaxed) + bytes;
        if all > MOST_BYTES { Err(shortage()) } else { Ok(()) }
    }

    /// Says that nothing of it is kept any more.
    pub fn clear(&self) {
        ALL.fetch_sub(self.size.take(), Ordering::Relaxed);
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn too_much_ends_with_a_sentence_and_what_is_gone_makes_room() {
        let (one, other) = (Memory::new(), Memory::new());
        let most = left();
        assert_eq!(one.grow(most / 2), Ok(()));
        let fault = other.grow(most).expect_err("it is too much");
        assert!(is_shortage(&fault) && fault.to_string().starts_with("There isn't enough memory"));
        drop(other);
        assert!(left() >= most / 2);
        one.clear();
        assert_eq!(one.size(), 0);
    }
}
