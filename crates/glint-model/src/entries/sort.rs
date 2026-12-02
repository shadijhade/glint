//! Sort orders: the sort keys, natural comparison, and ordering a list of entries.

use super::{FileEntry, MediaFacts};
use crate::collate::{compare_base_numeric, sort_key};
use crate::marks::{Label, Marks, shown};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;

/// What a listing is sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortKey {
    Name,
    Modified,
    Taken,
    Type,
    Size,
    Dimensions,
    Duration,
    Artist,
    Album,
    /// By label, in the labels' order, no label last.
    Label,
    /// By tags.
    Tags,
    /// By comment.
    Comment,
}

/// A sort: by what, and which way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sort {
    pub key: SortKey,
    pub desc: bool,
}

/// Natural order for lowercased names: "file2" before "file10".
///
/// This orders exactly like the core's `natural_cmp`/`natural_key` (glint-core's fsx.rs), which compares UTF-8 bytes,
/// so characters outside the Basic Multilingual Plane (emoji) sort by code point: the order listings arrive in.
pub fn natural_compare(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0usize, 0usize);
    while let (Some(&ca), Some(&cb)) = (a.get(i), b.get(j)) {
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let (si, sj) = (i, j);
            while a.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
            while b.get(j).is_some_and(u8::is_ascii_digit) {
                j += 1;
            }
            let (na, nb) = (
                trim_zeros(a.get(si..i).unwrap_or(&[])),
                trim_zeros(b.get(sj..j).unwrap_or(&[])),
            );
            let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            if ca != cb {
                return ca.cmp(&cb);
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

pub(super) fn trim_zeros(digits: &[u8]) -> &[u8] {
    let start = digits.iter().position(|&d| d != b'0').unwrap_or(digits.len());
    digits.get(start..).unwrap_or(&[])
}

/// Names in natural order, ties by the name as written (code point order, as the core's sort does).
#[must_use]
pub fn by_name(a: &FileEntry, b: &FileEntry) -> Ordering {
    natural_compare(&a.lower, &b.lower).then_with(|| a.name.cmp(&b.name))
}

/// Size of an entry to sort by (folders sort by their calculated size).
pub type SizeOf<'a> = dyn Fn(&FileEntry) -> u64 + 'a;

/// When a photo or video was taken, in ms (`None` when unknown).
pub type TakenOf<'a> = dyn Fn(&FileEntry) -> Option<i64> + 'a;

/// What a file says of itself (`None` when unread or nothing).
pub type FactsOf<'f> = dyn Fn(&FileEntry) -> Option<&'f MediaFacts> + 'f;

/// An entry's marks as read (`None` while they are unread: it then sorts, groups and filters as an entry with
/// none).
pub type MarksOf<'f> = dyn Fn(&FileEntry) -> Option<&'f Marks> + 'f;

/// What sorting, grouping and filtering by a mark read: each entry's marks, and this PC's labels (their order is
/// the order labels sort and group in, and a 0.16 color tag reads as its label: `marks::shown`).
#[derive(Clone, Copy)]
pub struct MarkReads<'a, 'f> {
    pub of: &'a MarksOf<'f>,
    pub labels: &'a [Label],
}

/// Sorts for display. `presorted` entries already come folders-first in name order (listings sort in Rust), so
/// the default view costs nothing (the vector comes back as it is) and ties keep name order. `size_of` lets
/// folders sort by their calculated size.
#[must_use]
pub fn sort_entries<'a, 'f: 'a>(
    mut entries: Vec<FileEntry>,
    sort: Sort,
    folders_first: bool,
    presorted: bool,
    size_of: Option<&'a SizeOf<'a>>,
    taken_of: Option<&'a TakenOf<'a>>,
    facts_of: Option<&'a FactsOf<'f>>,
) -> Vec<FileEntry> {
    if presorted && folders_first && sort.key == SortKey::Name && !sort.desc {
        return entries;
    }
    entries.sort_by(entry_order(sort, folders_first, presorted, size_of, taken_of, facts_of));
    entries
}

/// `sorted` with `more` sorted into it, both in `order`: a list that grows (a search's results, batch by batch)
/// sorts only what's new. Ties keep `sorted`'s first, as sorting them all (stably) would.
#[cfg(test)]
pub fn merge_sorted(
    sorted: Vec<FileEntry>,
    mut more: Vec<FileEntry>,
    order: impl Fn(&FileEntry, &FileEntry) -> Ordering,
) -> Vec<FileEntry> {
    more.sort_by(&order);
    let mut out = Vec::with_capacity(sorted.len() + more.len());
    let mut head = sorted.into_iter().peekable();
    let mut tail = more.into_iter().peekable();
    while let (Some(h), Some(t)) = (head.peek(), tail.peek()) {
        let next = if order(t, h) == Ordering::Less {
            tail.next()
        } else {
            head.next()
        };
        out.extend(next);
    }
    out.extend(head);
    out.extend(tail);
    out
}

/// How `sort_entries` orders two entries.
pub fn entry_order<'a, 'f: 'a>(
    sort: Sort,
    folders_first: bool,
    presorted: bool,
    size_of: Option<&'a SizeOf<'a>>,
    taken_of: Option<&'a TakenOf<'a>>,
    facts_of: Option<&'a FactsOf<'f>>,
) -> impl Fn(&FileEntry, &FileEntry) -> Ordering + use<'a, 'f> {
    let reads = Reads {
        size_of,
        taken_of,
        facts_of,
        marks: None,
    };
    entry_order_by(sort, folders_first, presorted, reads, entry_itself, by_name)
}

pub(super) fn entry_itself(entry: &FileEntry) -> &FileEntry {
    entry
}

/// What a sort reads about an entry besides the entry itself.
#[derive(Clone, Copy)]
pub struct Reads<'a, 'f> {
    pub size_of: Option<&'a SizeOf<'a>>,
    pub taken_of: Option<&'a TakenOf<'a>>,
    pub facts_of: Option<&'a FactsOf<'f>>,
    /// For a sort by label, tags or comment; without it those keep the name's order.
    pub marks: Option<MarkReads<'a, 'f>>,
}

/// What a sort by a mark keeps of a row: where its label stands among this PC's labels, and the text the sort goes
/// by (the label's name, the tags in a line, or the comment's first line) as its sort key (`collate::sort_key`);
/// None for a row that has no such mark.
type MarkKey = (Option<usize>, Option<Vec<u8>>);

/// [`entry_order`] over any items that stand for entries: `entry` says which, and `name_order` compares two
/// items by name (natural order, ties by the name as written, as `by_name` does), so that a caller that has made
/// the names' keys ([`crate::natural::NameKeys`]) compares those instead of reading each name again.
pub fn entry_order_by<'a, 'f: 'a, T, E, N>(
    sort: Sort,
    folders_first: bool,
    presorted: bool,
    reads: Reads<'a, 'f>,
    entry: E,
    name_order: N,
) -> impl Fn(&T, &T) -> Ordering + use<'a, 'f, T, E, N>
where
    E: Fn(&T) -> &FileEntry + 'a,
    N: Fn(&T, &T) -> Ordering + 'a,
{
    let Reads {
        size_of,
        taken_of,
        facts_of,
        marks,
    } = reads;
    // What a row sorts by is worked out the first time a comparison asks for it and kept for the rest of the sort:
    // its text is put in order by Windows once, as a sort key, and every comparison after that is of bytes. (Each
    // comparison asked Windows about two texts, and made the tags' line or copied the comment's again to ask.) It
    // is kept by where the entry's path is in memory: a sort moves its entries, but never the text of their paths,
    // and looking a whole path up twice a comparison was most of what was left.
    let kept: RefCell<HashMap<(usize, usize), Rc<MarkKey>>> = RefCell::new(HashMap::new());
    let key_of = move |e: &FileEntry| -> Option<Rc<MarkKey>> {
        let m = marks?;
        // (Empty paths share an address: there are none, and they would only share a key.)
        let at = (e.path.as_ptr() as usize, e.path.len());
        if let Some(found) = kept.borrow().get(&at) {
            return Some(found.clone());
        }
        let own = (m.of)(e);
        let shown = shown(m.labels, own.unwrap_or(&Marks::default()));
        let text = match sort.key {
            SortKey::Label => shown.label,
            SortKey::Tags => (!shown.tags.is_empty()).then(|| shown.tags.join(", ")),
            _ => own
                .and_then(|o| o.comment.as_deref())
                .and_then(|c| c.lines().next())
                .filter(|l| !l.is_empty())
                .map(String::from),
        };
        let made = Rc::new((shown.place, text.map(|text| sort_key(&text))));
        kept.borrow_mut().insert(at, made.clone());
        Some(made)
    };
    let by_mark = move |key: SortKey, a: &FileEntry, b: &FileEntry| -> Ordering {
        let (Some(x), Some(y)) = (key_of(a), key_of(b)) else {
            return Ordering::Equal;
        };
        match (key, &x.1, &y.1, x.0, y.0) {
            // Two labels this PC has: in the labels' own order.
            (SortKey::Label, Some(_), Some(_), Some(i), Some(j)) => i.cmp(&j),
            // A label this PC has sorts before one it doesn't; and something sorts before nothing.
            (SortKey::Label, Some(_), Some(_), Some(_), None) | (_, Some(_), None, ..) => Ordering::Less,
            (SortKey::Label, Some(_), Some(_), None, Some(_)) | (_, None, Some(_), ..) => Ordering::Greater,
            (_, Some(p), Some(q), ..) => p.cmp(q),
            (_, None, None, ..) => Ordering::Equal,
        }
    };
    let group = move |e: &FileEntry| usize::from(!(folders_first && e.dir));
    let size = move |e: &FileEntry| size_of.map_or(e.size, |f| f(e));
    let taken = move |e: &FileEntry| taken_of.and_then(|f| f(e)).unwrap_or(e.modified);
    let facts = move |e: &FileEntry| -> Option<&'f MediaFacts> { facts_of.and_then(|f| f(e)) };
    let pixels = move |e: &FileEntry| {
        let f = facts(e);
        u64::from(f.and_then(|f| f.width).unwrap_or(0)) * u64::from(f.and_then(|f| f.height).unwrap_or(0))
    };
    let text = move |e: &FileEntry, artist: bool| -> &'f str {
        facts(e)
            .and_then(|f| {
                if artist {
                    f.artist.as_deref()
                } else {
                    f.album.as_deref()
                }
            })
            .unwrap_or("")
    };
    let duration = move |e: &FileEntry| facts(e).and_then(|f| f.duration).unwrap_or(-1.0);
    move |item_a, item_b| {
        let (a, b) = (entry(item_a), entry(item_b));
        group(a)
            .cmp(&group(b))
            .then_with(|| {
                let by = match sort.key {
                    SortKey::Name => name_order(item_a, item_b),
                    SortKey::Modified => a.modified.cmp(&b.modified),
                    // When a photo or video was taken, else when the file was modified.
                    SortKey::Taken => taken(a).cmp(&taken(b)),
                    SortKey::Size => size(a).cmp(&size(b)),
                    // Folders first, then by extension. (Extensions compare by code point.)
                    SortKey::Type => b.dir.cmp(&a.dir).then_with(|| a.ext().cmp(b.ext())),
                    SortKey::Dimensions => pixels(a).cmp(&pixels(b)),
                    // A NaN duration compares as "equal".
                    SortKey::Duration => duration(a).partial_cmp(&duration(b)).unwrap_or(Ordering::Equal),
                    SortKey::Artist => compare_base_numeric(text(a, true), text(b, true)),
                    SortKey::Album => compare_base_numeric(text(a, false), text(b, false)),
                    // Without `reads.marks` these keep the name's order.
                    SortKey::Label | SortKey::Tags | SortKey::Comment => by_mark(sort.key, a, b),
                };
                if sort.desc { by.reverse() } else { by }
            })
            .then_with(|| {
                if presorted {
                    Ordering::Equal
                } else {
                    name_order(item_a, item_b)
                }
            })
    }
}
