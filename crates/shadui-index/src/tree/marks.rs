//! The marks (label, tags, comment) kept for records, and counting them.

use super::{Marked, Rec, Tree};
use std::collections::HashMap;

impl Tree {
    /// Keeps `marked` as record `n`'s, or nothing when it has no marks.
    pub(super) fn store_marks(&mut self, n: u32, marked: Marked) {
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

    /// Whether record `n` has, for each group, one of its tags (any case).
    #[must_use]
    pub fn tagged(&self, n: u32, wanted: &[Vec<String>]) -> bool {
        let Some(marked) = self.marks.get(&n) else { return false };
        wanted.iter().all(|any| {
            marked
                .tags
                .lines()
                .any(|t| any.iter().any(|w| t.eq_ignore_ascii_case(w)))
        })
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

    /// Counts the lines `text` picks out of each marked record in use: names alike in any case are one, shown
    /// as first met; most used first, then by name.
    fn counted<'a>(&'a self, text: impl Fn(&'a Marked) -> Option<&'a str>) -> Vec<(String, u64)> {
        let mut counts: HashMap<String, (String, u64)> = HashMap::new();
        for (&n, marked) in &self.marks {
            if !self.in_use(n) {
                continue;
            }
            for tag in text(marked).unwrap_or("").lines() {
                counts
                    .entry(tag.to_lowercase())
                    .or_insert_with(|| (tag.to_string(), 0))
                    .1 += 1;
            }
        }
        let mut out: Vec<(String, u64)> = counts.into_values().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
        out
    }
}
