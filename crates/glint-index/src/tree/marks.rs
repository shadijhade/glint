//! The marks (label, tags, comment) kept for records, and counting them.

use super::{Marked, Rec, Tree};
use std::collections::HashMap;

impl Tree {
    /// Keeps `marked` as record `n`'s, or nothing when it has no marks.
    pub(super) fn store_marks(&mut self, n: u32, marked: Marked) {
        // A read through the file system is in flight for this record, so what it read is now older.
        if let Some(stored) = self.reads.get_mut(&n) {
            *stored = stored.saturating_add(1);
        }
        if marked == Marked::default() {
            self.marks.remove(&n);
        } else {
            self.marks.insert(n, marked);
        }
    }

    /// Record `n`'s marks, if it has any.
    #[must_use]
    pub fn marked(&self, n: u32) -> Option<&Marked> {
        self.marks.get(&n)
    }

    /// Gives record `n` exactly these marks, as read through the file system: all three empty takes them
    /// away. `n` is then no longer far.
    pub fn set_marks(&mut self, n: u32, marks: Marked) {
        self.store_marks(n, marks);
        self.far.remove(&n);
    }

    /// Every label in the index with how many items have it, most used first.
    #[must_use]
    pub fn label_counts(&self) -> Vec<(String, u64)> {
        self.counted(|m| if m.label.is_empty() { None } else { Some(&*m.label) })
    }

    /// How many items have a comment.
    #[must_use]
    pub fn comments(&self) -> u64 {
        self.marks
            .iter()
            .filter(|&(&n, m)| !m.comment.is_empty() && self.in_use(n))
            .count() as u64
    }

    pub(super) fn in_use(&self, n: u32) -> bool {
        self.recs.get(n as usize).is_some_and(Rec::used)
    }

    /// Every tag in the index, with how many items have it, most used first.
    #[must_use]
    pub fn tag_counts(&self) -> Vec<(String, u64)> {
        self.counted(|m| Some(&*m.tags))
    }

    /// Counts the lines `text` picks out of each marked record in use, as [`counted_names`] does.
    fn counted<'a>(&'a self, text: impl Fn(&'a Marked) -> Option<&'a str>) -> Vec<(String, u64)> {
        counted_names(
            self.marks
                .iter()
                .filter(|&(&n, _)| self.in_use(n))
                .flat_map(|(_, marked)| text(marked).unwrap_or("").lines().map(|name| (name, 1))),
        )
    }
}

/// Counts names alike in any case as one, each spelling given with how many items it stands for. A name is spelled
/// as most of its items spell it, and of spellings used alike, as the first in code point order: the same whatever
/// order they come in. Most used first, then by name.
pub(crate) fn counted_names<'a>(counts: impl IntoIterator<Item = (&'a str, u64)>) -> Vec<(String, u64)> {
    let mut names: HashMap<String, HashMap<&'a str, u64>> = HashMap::new();
    for (spelling, count) in counts {
        *names
            .entry(spelling.to_lowercase())
            .or_default()
            .entry(spelling)
            .or_default() += count;
    }
    let mut out: Vec<(String, u64)> = names
        .into_values()
        .filter_map(|spellings| {
            let total = spellings.values().sum();
            let (spelling, _) = spellings
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(a.0)))?;
            Some((spelling.to_string(), total))
        })
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    out
}
