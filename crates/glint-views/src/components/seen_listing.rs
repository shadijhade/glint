//! A listing told apart from every other by its entries, without keeping the entries alive.

use glint_model::entries::FileEntry;
use std::sync::{Arc, Weak};

/// The entries of a listing seen earlier, held weakly. The entries don't stay alive for it, and their allocation
/// does, so no listing made later can take its address and pass for it.
#[derive(Clone, Debug)]
pub(crate) struct SeenListing(Weak<[FileEntry]>);

impl SeenListing {
    /// The listing that has these entries.
    pub(crate) fn of(entries: &Arc<[FileEntry]>) -> SeenListing {
        SeenListing(Arc::downgrade(entries))
    }

    /// Whether `entries` are the ones seen.
    pub(crate) fn is(&self, entries: &Arc<[FileEntry]>) -> bool {
        std::ptr::addr_eq(Weak::as_ptr(&self.0), Arc::as_ptr(entries))
    }
}

/// The same listing.
impl PartialEq for SeenListing {
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SeenListing {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::file;

    fn listing(name: &str) -> Arc<[FileEntry]> {
        Arc::from(vec![file("C:\\x", name, 1, 0)])
    }

    #[test]
    fn a_listing_is_itself_and_no_other() {
        let first = listing("a");
        let second = listing("a");
        let seen = SeenListing::of(&first);
        assert!(seen.is(&first));
        assert!(!seen.is(&second));
        assert_eq!(seen, SeenListing::of(&first));
        assert_ne!(seen, SeenListing::of(&second));
    }

    #[test]
    fn a_listing_made_after_the_one_seen_was_let_go_is_never_taken_for_it() {
        let first = listing("a");
        let seen = SeenListing::of(&first);
        drop(first);
        // Allocations of the same size as the freed one, where an allocator would most likely reuse its address.
        let later: Vec<Arc<[FileEntry]>> = (0..64).map(|_| listing("a")).collect();
        assert!(later.iter().all(|next| !seen.is(next)));
        assert!(later.iter().all(|next| seen != SeenListing::of(next)));
    }
}
