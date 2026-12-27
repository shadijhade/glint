//! Support for portable copies of Glint, which can also turn instant search on.
//!
//! Nothing runs when a portable copy goes: its folder is deleted, or leaves with the stick it is on. So a service that
//! only portable copies turned on records their programs (`install --portable`), and removes itself once none of them
//! is left. An installed Glint that installs or uses the service (`Request::Claim`) keeps it.
//!
//! The service looks for the programs in its own index and never opens their paths. It runs as LocalSystem, and anyone
//! who may use it can name a path, which could lead to another computer. What the index doesn't cover, such as a stick
//! or a network drive, it can't tell about. Such a copy counts as there as long as Glint asks the service something.

#![forbid(unsafe_code)]

use std::time::Duration;

/// The service's `Parameters` value that lists the programs of the portable copies it goes with. A service without it
/// goes with none.
pub(crate) const COPIES: &str = "PortableCopies";
/// The `Parameters` value that counts the looks in a row that found no sign of any of them. It is kept over restarts,
/// and counts only the time that the service runs.
pub(crate) const UNSEEN: &str = "PortableUnseen";
/// How often the service looks for them.
pub(crate) const EVERY: Duration = Duration::from_mins(30);
/// How many looks in a row have to find them gone: two hours, for a folder that is moved, or replaced with a newer one.
const GONE: u32 = 4;
/// How many looks in a row without a sign are enough where the index can't tell: a week.
const SILENT: u32 = 7 * 24 * 2;
/// How many copies are recorded at most, and how long a path may be.
const MOST: usize = 16;
const LONGEST: usize = 4096;

/// Whether any of the programs is there, from what the index says of each: false when all are gone, and None when it
/// can't tell for one and has none of the others.
pub(crate) fn any(there: impl IntoIterator<Item = Option<bool>>) -> Option<bool> {
    let mut all = Some(false);
    for one in there {
        match one {
            Some(true) => return Some(true),
            Some(false) => {}
            None => all = None,
        }
    }
    all
}

/// Whether the service removes itself, when the last of `looks` in a row without a sign of any copy says `there`.
pub(crate) fn goes(there: Option<bool>, looks: u32) -> bool {
    match there {
        Some(true) => false,
        Some(false) => looks >= GONE,
        None => looks >= SILENT,
    }
}

/// The recorded `copies` with `program` among them, and without those that `gone` says are no longer there. The one
/// recorded first makes room when there are too many. A path that is no program's leaves them as they are.
pub(crate) fn with(mut copies: Vec<String>, program: &str, gone: impl Fn(&str) -> bool) -> Vec<String> {
    let is_path = program.len() <= LONGEST && program.contains('\\') && !program.contains('\0');
    if !is_path || copies.iter().any(|copy| same(copy, program)) {
        return copies;
    }
    copies.retain(|copy| !gone(copy));
    if copies.len() >= MOST {
        copies.remove(0);
    }
    copies.push(program.to_owned());
    copies
}

/// Whether two paths are one program's: Windows' names are the same in any case.
fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_hours_after_every_copy_and_a_week_after_the_last_sign_of_one_it_cant_see() {
        assert_eq!(any([Some(false), None, Some(true)]), Some(true));
        assert_eq!(any([Some(false), None]), None);
        assert_eq!(any([Some(false), Some(false)]), Some(false));
        for (there, looks, removed) in [
            (Some(true), SILENT, false),
            (Some(false), GONE - 1, false),
            (Some(false), GONE, true),
            (None, SILENT - 1, false),
            (None, SILENT, true),
        ] {
            assert_eq!(goes(there, looks), removed, "{there:?} after {looks}");
        }
    }

    #[test]
    fn a_copy_is_recorded_once_and_those_that_are_gone_make_room() {
        let named = |n: usize| format!("D:/{n}/Glint.exe").replace('/', "\\");
        let add = |copies: &[String], program: &str| with(copies.to_vec(), program, |copy| copy == named(1));
        let two = [named(1), named(2)];
        assert_eq!(add(&two, &named(2).to_lowercase()), two, "one path in another case");
        assert_eq!(add(&two, &named(3)), [named(2), named(3)], "the first is gone");
        for not_a_path in ["", "Glint.exe", &named(3).repeat(LONGEST), "D:\\Glint\0.exe"] {
            assert_eq!(add(&two, not_a_path), two);
        }
        let full: Vec<String> = (2..2 + MOST).map(named).collect();
        let now = add(&full, &named(99));
        assert_eq!(
            (now.len(), now.first(), now.last()),
            (MOST, full.get(1), Some(&named(99)))
        );
    }
}
