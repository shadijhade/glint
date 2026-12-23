//! The order of rows and tiles: the one that the person puts them into, and what became of it since they were shown last.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::hash::Hash;

/// The numbers of `count` tiles in the order they have once those that are `moving` stand together before the one that has
/// the number `to` now, or after all of them. `None` where they stand like that already.
#[must_use]
pub fn moved(count: usize, moving: &BTreeSet<usize>, to: usize) -> Option<Vec<usize>> {
    let to = to.min(count);
    let stays = |number: &usize| !moving.contains(number);
    let before = (0..to).filter(stays);
    let after = (to..count).filter(stays);
    let moving = moving.iter().copied().filter(|&number| number < count);
    let order: Vec<usize> = before.chain(moving).chain(after).collect();
    let is_other = order.iter().enumerate().any(|(place, &number)| place != number);
    is_other.then_some(order)
}

/// For each of those there are `now`, the number that it had `before`: its own, when it is the same as what was there, or
/// else that of the first one like it which isn't there any more. Those that are alike have the same `key`.
pub(super) fn stood<'a, T, K>(before: &'a [T], now: &'a [T], key: impl Fn(&'a T) -> K) -> Vec<Option<usize>>
where
    T: PartialEq,
    K: Hash + Eq,
{
    let mut gone: HashMap<K, VecDeque<(usize, &T)>> = HashMap::new();
    for (number, one) in before.iter().enumerate() {
        if now.get(number) != Some(one) {
            gone.entry(key(one)).or_default().push_back((number, one));
        }
    }
    let each = now.iter().enumerate().map(|(number, one)| {
        if before.get(number) == Some(one) {
            return Some(number);
        }
        let alike = gone.get_mut(&key(one))?;
        let found = alike.iter().position(|(_, other)| *other == one)?;
        alike.remove(found).map(|(number, _)| number)
    });
    each.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(moving: &[usize], to: usize) -> Option<Vec<usize>> {
        moved(5, &moving.iter().copied().collect(), to)
    }

    #[test]
    fn what_moves_stands_together_where_it_was_put() {
        assert_eq!(order(&[0], 3), Some(vec![1, 2, 0, 3, 4]));
        assert_eq!(order(&[3], 1), Some(vec![0, 3, 1, 2, 4]));
        assert_eq!(
            order(&[4, 1], 0),
            Some(vec![1, 4, 0, 2, 3]),
            "in the order they were in"
        );
        assert_eq!(order(&[1, 3], 9), Some(vec![0, 2, 4, 1, 3]));
        assert_eq!(order(&[1, 3], 2), Some(vec![0, 1, 3, 2, 4]), "one of them stood there");
        for (moving, to) in [
            (&[2][..], 2),
            (&[2], 3),
            (&[1, 2], 1),
            (&[1, 2], 3),
            (&[], 4),
            (&[7], 0),
        ] {
            assert_eq!(order(moving, to), None, "{moving:?} to {to}");
        }
    }

    #[test]
    fn what_was_there_before_is_found_again() {
        let stood = |before: &str, now: &str| {
            let [before, now] = [before, now].map(|all| all.chars().collect::<Vec<_>>());
            // Two that aren't the same can have one key.
            stood(&before, &now, char::to_ascii_lowercase)
        };
        assert_eq!(stood("abc", "abc"), [Some(0), Some(1), Some(2)]);
        assert_eq!(stood("abc", "nab"), [None, Some(0), Some(1)], "a new one above");
        assert_eq!(stood("abc", "ac"), [Some(0), Some(2)], "one is gone");
        assert_eq!(stood("abc", "cBa"), [Some(2), None, Some(0)]);
        assert_eq!(stood("aA", "A"), [Some(1)], "alike, but not the same");
        assert_eq!(
            stood("xaa", "aax"),
            [Some(2), Some(1), Some(0)],
            "each stood somewhere else"
        );
        assert_eq!(stood("a", "aa"), [Some(0), None]);
        assert_eq!(stood("", "a"), [None]);
        assert_eq!(stood("a", ""), [None; 0]);
    }
}
