//! The order of rows and tiles: the one that the person puts them into, and what became of it since they were shown last.

use super::Line;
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

/// Which of the lines that there are `now` the keyboard is on, when it was on the line `at` of those `before`. For each row
/// that there is now, `stood` has the number that it had then, as [`Table::stood`](super::Table::stood) says it.
///
/// It goes along with its row. Where that is gone, it goes to what has taken its place.
#[must_use]
pub fn follows(before: &[Line], at: usize, stood: &[Option<usize>], now: &[Line]) -> Option<usize> {
    let row_of = |line: &Line| match *line {
        Line::Row(row) => Some(row),
        Line::Head(_) => None,
    };
    let mut places = HashMap::new();
    for (place, row) in now.iter().map(row_of).enumerate() {
        let stood = row.and_then(|row| stood.get(row).copied().flatten());
        places.extend(stood.map(|stood| (stood, place)));
    }
    let place = |line: &Line| row_of(line).and_then(|row| places.get(&row)).copied();
    let is_row = |line: &Line| row_of(line).is_some();
    let (above, below) = before.split_at_checked(at)?;
    if let Some(same) = below.first().and_then(place) {
        return Some(same);
    }
    if let Some(above) = above.iter().rev().find_map(place) {
        let mut after = now.iter().skip(above + 1);
        return after.position(is_row).map(|by| above + 1 + by).or(Some(above));
    }
    let was_first = !above.iter().any(is_row);
    let first = || now.iter().position(is_row).filter(|_| was_first);
    below.iter().find_map(place).or_else(first)
}

/// How much of a list that was shown before is in the one that there is now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Share {
    /// Nothing of it. All that there is now is new.
    Nothing,
    /// Something, or one of the two is empty.
    Something,
    /// All of the shorter one but for a single row, which can say something else now: what belongs to that was unfolded
    /// under it, or was folded up.
    Folds,
    /// Most of both. It is the same list, perhaps with a few changes.
    Most,
}

impl Share {
    /// Of a list that had so many: `before`. [`stood`] says which of those that there are now was where in it.
    pub(super) fn of(before: usize, stood: &[Option<usize>]) -> Self {
        let same = stood.iter().flatten().count();
        let now = stood.len();
        if same * 2 > before.max(now) {
            Self::Most
        } else if same > 1 && same + 1 >= before.min(now) {
            // Of two folders both can have a row that leads up, and nothing else.
            Self::Folds
        } else if same == 0 && before > 0 && now > 0 {
            Self::Nothing
        } else {
            Self::Something
        }
    }

    /// Whether [`Share::Most`] is possible between lists of so many.
    pub(super) fn can_be_most(before: usize, now: usize) -> bool {
        before.min(now) * 2 > before.max(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_the_same_while_most_of_it_is() {
        let share = |before: &str, now: &str| {
            let [before, now] = [before, now].map(|all| all.chars().collect::<Vec<_>>());
            Share::of(before.len(), &stood(&before, &now, |one| *one))
        };
        for (before, now) in [
            ("abc", "abc"),
            ("abc", "cab"),
            ("abc", "xbc"),
            ("abc", "ab"),
            ("a", "a"),
        ] {
            assert_eq!(share(before, now), Share::Most, "{before} {now}");
        }
        // What leads up from a folder is in each of them.
        for (before, now) in [
            (".ab", ".cd"),
            (".", ".abc"),
            (".abcd", ".e"),
            ("ab", "bc"),
            ("", ""),
            ("", "a"),
            ("a", ""),
        ] {
            assert_eq!(share(before, now), Share::Something, "{before} {now}");
        }
        assert_eq!(share("abc", "def"), Share::Nothing);
        // A row is unfolded, says so, and is folded up again.
        for (before, now) in [("abc", "aB123456c"), ("aB123456c", "abc"), ("ab", "ab123")] {
            assert_eq!(share(before, now), Share::Folds, "{before} {now}");
        }
    }

    #[test]
    fn lists_are_only_compared_where_they_can_be_the_same() {
        let can_be = |(before, now)| Share::can_be_most(before, now);
        assert!([(3, 3), (3, 2), (2, 3), (100, 199), (1, 1)].into_iter().all(can_be));
        assert!(![(1, 2), (4, 2), (100, 200), (0, 1), (0, 0)].into_iter().any(can_be));
    }

    /// Lines that are written as letters, where a capital one is a head.
    #[test]
    fn the_keyboard_goes_along_with_its_row() {
        let follows = |before: &str, at: usize, now: &str| {
            let rows = |all: &str| all.chars().filter(char::is_ascii_lowercase).collect::<Vec<_>>();
            let lines = |all: &str| {
                let (mut rows, mut heads) = (0.., 0..);
                let line = |one: char| match one {
                    'A'..='Z' => heads.next().map(Line::Head),
                    _ => rows.next().map(Line::Row),
                };
                all.chars().filter_map(line).collect::<Vec<_>>()
            };
            let stood = stood(&rows(before), &rows(now), |row| *row);
            follows(&lines(before), at, &stood, &lines(now))
        };
        assert_eq!(follows("abc", 1, "xabc"), Some(2));
        assert_eq!(follows("abc", 2, "cab"), Some(0));
        // Its row is gone, or says something else.
        assert_eq!(follows("abc", 1, "ac"), Some(1));
        assert_eq!(follows("abc", 1, "axc"), Some(1));
        assert_eq!(follows("abc", 2, "ab"), Some(1), "the last one");
        assert_eq!(follows("abcd", 2, "ad"), Some(1));
        assert_eq!(follows("abcd", 1, "cd"), Some(0), "with all above it");
        assert_eq!(follows("abc", 0, "xyz"), Some(0));
        assert_eq!(follows("abc", 1, "xyz"), None);
        // A head isn't a place for it.
        assert_eq!(follows("AabBc", 2, "AaBc"), Some(3));
        assert_eq!(follows("AabBc", 1, "Bc"), Some(1));
        assert_eq!(follows("Aab", 1, "Bxy"), Some(1));
        assert_eq!(follows("AaBb", 3, "Aa"), Some(1));
        assert_eq!((follows("a", 0, ""), follows("a", 7, "a")), (None, None));
    }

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
