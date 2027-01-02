//! The order of names.

use glint_plugin::now;
use glint_win::collation::Collator;

/// Puts `all` in the order of their names, as people of this region have it.
pub fn sort_by<T>(all: &mut [T], name: impl Fn(&T) -> &str) {
    match Collator::of(&now::app().region) {
        Some(order) => all.sort_by_cached_key(|one| order.key(name(one))),
        None => all.sort_by(|one, other| name(one).cmp(name(other))),
    }
}
