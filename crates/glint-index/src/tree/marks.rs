//! The marks (label, tags, comment) kept for records, and counting them.

use super::{FIRST_USER_RECORD, LINK_USED, Marked, ROOT, Rec, Search, Tree};
use crate::query::{Excludes, NameMatcher, is_hidden};
use glint_query::Filters;
use std::collections::{HashMap, HashSet};

/// Which items the counts of marks are of: those a search of every drive with this `hidden` and these `excludes`
/// finds, whatever their names, as `Search` has them.
#[derive(Clone, Copy, Debug)]
pub struct Counting<'a> {
    /// Hidden items and what is in hidden folders too.
    pub hidden: bool,
    /// The names and paths whose items aren't counted, with everything inside them.
    pub excludes: &'a Excludes,
}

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

    /// Makes far each record with a zero in its marks, and leaves out the marks that have one. Up to 0.27 the service
    /// kept the zeros that a copied file's record holds until Windows writes its streams there (`record::parse`).
    pub(crate) fn zeros_are_far(&mut self) {
        let far = &mut self.far;
        self.marks.retain(|&n, marked| {
            for text in [&mut marked.label, &mut marked.tags, &mut marked.comment] {
                if text.contains('\0') {
                    *text = Box::default();
                    far.insert(n);
                }
            }
            *marked != Marked::default()
        });
    }

    /// Every label in the index with how many of the items `counting` takes have it, most used first.
    #[must_use]
    pub fn label_counts(&self, counting: Counting) -> Vec<(String, u64)> {
        self.counted(counting, |m| &m.label)
    }

    /// How many of the items `counting` takes have a comment.
    #[must_use]
    pub fn comments(&self, counting: Counting) -> u64 {
        self.found_marks(counting).filter(|m| !m.comment.is_empty()).count() as u64
    }

    pub(super) fn in_use(&self, n: u32) -> bool {
        self.recs.get(n as usize).is_some_and(Rec::used)
    }

    /// Every tag in the index, with how many of the items `counting` takes a search for it finds, most used first:
    /// the items with the tag, and those whose label is its name (`labels_as_tags`).
    #[must_use]
    pub fn tag_counts(&self, counting: Counting) -> Vec<(String, u64)> {
        let found: Vec<&Marked> = self.found_marks(counting).collect();
        let mut counts = counted_lines(found.iter().map(|m| &*m.tags));
        labels_as_tags(&mut counts, found.iter().map(|m| (&*m.label, &*m.tags)));
        counts
    }

    /// The marks of each record that a search of the whole drive, hidden and excluding as `counting` says, finds
    /// under some name: the sidebar says how many items a search for a tag finds. Search can't reach a record whose
    /// names are all in folders that are gone or now other files', or in `$Extend\$Deleted`, where NTFS keeps a
    /// deleted file until its last handle closes. The checks are a search's own (`Tree::scan_marked`).
    fn found_marks(&self, counting: Counting) -> impl Iterator<Item = &Marked> {
        let (matcher, filters) = (NameMatcher::from_terms(Vec::new()), Filters::default());
        let whole = Search {
            matcher: &matcher,
            filters: &filters,
            now: 0,
            scopes: &[ROOT],
            hidden: counting.hidden,
            excludes: counting.excludes,
        };
        let found_as = |n: u32, id: u32| {
            let Some(link) = self.links.get(id as usize).filter(|l| l.flags & LINK_USED != 0) else {
                return false;
            };
            let name = &self.names[link.name as usize..link.name as usize + link.len as usize];
            let folded = Tree::folded_in(&self.names, link);
            (whole.hidden || !is_hidden(self.recs[n as usize].attrs(), name))
                && !whole.excludes.name(name, folded)
                && self.reachable(link.parent, &whole)
                && !(whole.excludes.has_paths() && self.excluded_path(id, &whole))
        };
        let found: Vec<&Marked> = self
            .marks
            .iter()
            .filter(|&(&n, _)| n >= FIRST_USER_RECORD && self.in_use(n) && self.links_of(n).any(|id| found_as(n, id)))
            .map(|(_, marked)| marked)
            .collect();
        found.into_iter()
    }

    /// Counts the names in the lines `text` picks out of each record's marks (`found_marks`), as [`counted_lines`]
    /// does.
    fn counted<'a>(&'a self, counting: Counting, text: impl Fn(&'a Marked) -> &'a str) -> Vec<(String, u64)> {
        counted_lines(self.found_marks(counting).map(text))
    }
}

/// Counts the names in each item's lines, as [`counted_names`] does: an item once for each name, however many of its
/// lines spell it, as a search for the name finds it once.
fn counted_lines<'a>(items: impl Iterator<Item = &'a str>) -> Vec<(String, u64)> {
    let mut once = HashSet::new();
    counted_names(items.flat_map(|lines| {
        once.clear();
        lines
            .lines()
            .map(str::trim)
            .filter(|name| !name.is_empty() && once.insert(name.to_lowercase()))
            .map(|name| (name, 1))
            .collect::<Vec<_>>()
    }))
}

/// Adds to each tag's count the items, given as `(label, tags)`, whose label is the tag's name in any case and that
/// don't have the tag itself: `tag:x` finds an item labelled x too. A label no item has as a tag is no tag, and the
/// tags keep their spellings; most used first again.
fn labels_as_tags<'a>(counts: &mut [(String, u64)], items: impl Iterator<Item = (&'a str, &'a str)>) {
    let at: HashMap<String, usize> = counts
        .iter()
        .enumerate()
        .map(|(i, (name, _))| (name.to_lowercase(), i))
        .collect();
    for (label, tags) in items {
        let label = label.trim().to_lowercase();
        if let Some(&i) = at.get(&label)
            && !tags.lines().any(|tag| tag.trim().to_lowercase() == label)
        {
            counts[i].1 += 1;
        }
    }
    most_used_first(counts);
}

/// Most used first, then by name in any case.
fn most_used_first(counts: &mut [(String, u64)]) {
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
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
    most_used_first(&mut out);
    out
}
