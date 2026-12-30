//! Sort orders: the sort keys, where folders are, natural comparison, and ordering a list of entries.

use super::{FileEntry, MediaFacts};
use crate::collate::sort_key;
use crate::marks::{Label, Marks, shown};
use crate::natural::{natural_key, trim_zeros};
use crate::plugins::OfPlugin;
use crate::plugins::value::Value;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;

/// What a listing is sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortKey {
    /// By name in natural order.
    Name,
    /// By last write time.
    Modified,
    /// By the date a photo or video was taken, falling back to the last write time.
    Taken,
    /// By file type.
    Type,
    /// By size, with folders by their calculated size when known.
    Size,
    /// By what files take up on the disk, with folders by what was calculated for them when known.
    OnDisk,
    /// By pixel area of pictures and videos.
    Dimensions,
    /// By how many pixels pictures and videos are wide, as they show.
    Width,
    /// By how many pixels pictures and videos are high, as they show.
    Height,
    /// By the length of audio and video.
    Duration,
    /// By how many pictures a second videos show.
    FrameRate,
    /// By the artist from audio tags.
    Artist,
    /// By the album from audio tags.
    Album,
    /// By label, in the labels' order, no label last.
    Label,
    /// By tags.
    Tags,
    /// By comment.
    Comment,
    /// By what a plugin's column has.
    #[serde(untagged)]
    Plugin(OfPlugin),
}

/// A sort: by what, and which way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Sort {
    /// What the list is sorted by.
    pub key: SortKey,
    /// Whether the order is reversed, so descending.
    pub desc: bool,
}

/// Where the folders of a list are among its files, whatever it is sorted by.
///
/// It is saved as the switch it was up to version 1.0, which only knew the first and the last of these: `true` and
/// `false`. [`FoldersAt::Last`] is `"last"`, which those versions read as no answer, and put folders first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FoldersAt {
    /// Before the files.
    #[default]
    First,
    /// After the files.
    Last,
    /// Among the files, all of them in one order.
    Among,
}

impl FoldersAt {
    /// Every place, in the order the menus have them.
    pub const ALL: [FoldersAt; 3] = [FoldersAt::First, FoldersAt::Last, FoldersAt::Among];

    /// What it is called in English, which the window translates.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            FoldersAt::First => crate::english!("Folders first"),
            // For translators: a list has its files before its folders.
            FoldersAt::Last => crate::english!("Files first"),
            // For translators: a list has its folders and files in one order, with neither of them first.
            FoldersAt::Among => crate::english!("Mixed"),
        }
    }

    /// Whether `entry` is of the kind that comes after the other.
    const fn is_after(self, entry: &FileEntry) -> bool {
        match self {
            FoldersAt::First => !entry.dir,
            FoldersAt::Last => entry.dir,
            FoldersAt::Among => false,
        }
    }
}

impl Serialize for FoldersAt {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            FoldersAt::First => serializer.serialize_bool(true),
            FoldersAt::Among => serializer.serialize_bool(false),
            FoldersAt::Last => serializer.serialize_str("last"),
        }
    }
}

impl<'de> Deserialize<'de> for FoldersAt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Saved {
            Switch(bool),
            Word(Word),
        }
        #[derive(Deserialize)]
        #[serde(rename_all = "lowercase")]
        enum Word {
            Last,
        }
        Ok(match Saved::deserialize(deserializer)? {
            Saved::Switch(true) => FoldersAt::First,
            Saved::Switch(false) => FoldersAt::Among,
            Saved::Word(Word::Last) => FoldersAt::Last,
        })
    }
}

/// Natural order for names, whatever their case: "file2" before "file10".
///
/// This is the order of their keys ([`crate::natural`]), which the core's listings arrive in.
pub fn natural_compare(a: &str, b: &str) -> Ordering {
    if !(a.is_ascii() && b.is_ascii()) {
        return natural_key(a).cmp(&natural_key(b));
    }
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
            let (ca, cb) = (ca.to_ascii_lowercase(), cb.to_ascii_lowercase());
            if ca != cb {
                return ca.cmp(&cb);
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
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

/// What a plugin's column has for an entry (`None` while it is unread, and for one that has nothing in it).
pub type CellOf<'f> = dyn Fn(&FileEntry) -> Option<&'f Value> + 'f;

/// An entry's marks as read (`None` while they are unread: it then sorts, groups and filters as an entry with
/// none).
pub type MarksOf<'f> = dyn Fn(&FileEntry) -> Option<&'f Marks> + 'f;

/// What sorting, grouping and filtering by a mark read: each entry's marks, and this PC's labels (their order is
/// the order labels sort and group in, and a 0.16 color tag reads as its label: `marks::shown`).
#[derive(Clone, Copy)]
pub struct MarkReads<'a, 'f> {
    /// Reads each entry's marks.
    pub of: &'a MarksOf<'f>,
    /// The labels, in the order they sort and group in.
    pub labels: &'a [Label],
}

impl std::fmt::Debug for MarkReads<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MarkReads")
            .field("labels", &self.labels)
            .finish_non_exhaustive()
    }
}

/// Sorts for display. `presorted` entries already come folders-first in name order (listings sort in Rust), so
/// the default view costs nothing (the vector comes back as it is) and ties keep name order. `size_of` lets
/// folders sort by their calculated size.
#[must_use]
pub fn sort_entries<'a, 'f: 'a>(
    mut entries: Vec<FileEntry>,
    sort: Sort,
    folders_at: FoldersAt,
    presorted: bool,
    size_of: Option<&'a SizeOf<'a>>,
    taken_of: Option<&'a TakenOf<'a>>,
    facts_of: Option<&'a FactsOf<'f>>,
) -> Vec<FileEntry> {
    if presorted && folders_at == FoldersAt::First && sort.key == SortKey::Name && !sort.desc {
        return entries;
    }
    entries.sort_by(entry_order(sort, folders_at, presorted, size_of, taken_of, facts_of));
    entries
}

/// How `sort_entries` orders two entries.
pub fn entry_order<'a, 'f: 'a>(
    sort: Sort,
    folders_at: FoldersAt,
    presorted: bool,
    size_of: Option<&'a SizeOf<'a>>,
    taken_of: Option<&'a TakenOf<'a>>,
    facts_of: Option<&'a FactsOf<'f>>,
) -> impl Fn(&FileEntry, &FileEntry) -> Ordering {
    let reads = Reads {
        size_of,
        taken_of,
        facts_of,
        ..Reads::default()
    };
    entry_order_by(sort, folders_at, presorted, reads, entry_itself, by_name)
}

pub(super) fn entry_itself(entry: &FileEntry) -> &FileEntry {
    entry
}

/// What a sort reads about an entry besides the entry itself.
#[derive(Clone, Copy, Default)]
pub struct Reads<'a, 'f> {
    /// Reads a folder's calculated size, for sorting folders by size.
    pub size_of: Option<&'a SizeOf<'a>>,
    /// The same of what an entry takes up on the disk; without it a file goes by its own, and a folder before every file.
    pub on_disk_of: Option<&'a SizeOf<'a>>,
    /// For a sort by date taken; without it, and for a row it says nothing of, the date modified counts.
    pub taken_of: Option<&'a TakenOf<'a>>,
    /// For a sort by dimensions, duration, artist or album; without it every row sorts as one that says nothing,
    /// which keeps the name's order.
    pub facts_of: Option<&'a FactsOf<'f>>,
    /// For a sort by label, tags or comment; without it those keep the name's order.
    pub marks: Option<MarkReads<'a, 'f>>,
    /// For a sort by a plugin's column; without it that keeps the name's order.
    pub cell_of: Option<&'a CellOf<'f>>,
}

impl std::fmt::Debug for Reads<'_, '_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reads")
            .field("marks", &self.marks)
            .finish_non_exhaustive()
    }
}

/// What a sort by a mark keeps of a row: where its label stands among this PC's labels, and the text the sort goes
/// by (the label's name, the tags in a line, or the comment's first line) as its sort key (`collate::sort_key`);
/// None for a row that has no such mark.
type MarkKey = (Option<usize>, Option<Vec<u8>>);

/// What a sort works out about each row, worked out the first time a comparison asks for it and kept for the rest of
/// the sort. Text is put in order by Windows once, as a sort key, and every comparison after that is of bytes. (Each
/// comparison asked Windows about two texts, and made the tags' line or copied the comment's again to ask.) A row is
/// known by where its entry's path is in memory: a sort moves its entries, but never the buffers of their paths, and
/// the memo lives only for the sort that borrows them, so no buffer is freed while its address is a key.
struct PerRow<K: ?Sized>(RefCell<HashMap<(usize, usize), Rc<K>>>);

impl<K: ?Sized> PerRow<K> {
    fn new() -> Self {
        PerRow(RefCell::new(HashMap::new()))
    }

    /// What is kept for `e`, made by `make` the first time it is asked for.
    fn get(&self, e: &FileEntry, make: impl FnOnce() -> Rc<K>) -> Rc<K> {
        // An entry with no path has no buffer of its own: every empty path has the same dangling address, and
        // two rows would share one answer.
        if e.path.as_os_str().is_empty() {
            return make();
        }
        let bytes = e.path.as_os_str().as_encoded_bytes();
        let at = (bytes.as_ptr() as usize, bytes.len());
        if let Some(found) = self.0.borrow().get(&at) {
            return found.clone();
        }
        let new = make();
        self.0.borrow_mut().insert(at, new.clone());
        new
    }
}

/// The order of rows by a mark: label, tags or comment.
struct MarkOrder<'a, 'f> {
    marks: Option<MarkReads<'a, 'f>>,
    key: SortKey,
    keys: PerRow<MarkKey>,
}

impl<'a, 'f> MarkOrder<'a, 'f> {
    fn new(marks: Option<MarkReads<'a, 'f>>, key: SortKey) -> Self {
        Self {
            marks,
            key,
            keys: PerRow::new(),
        }
    }

    /// What the sort keeps of `e`; `None` without marks read.
    fn key_of(&self, e: &FileEntry) -> Option<Rc<MarkKey>> {
        let m = self.marks?;
        Some(self.keys.get(e, || {
            let own = (m.of)(e);
            let shown = own.map_or_else(|| shown(m.labels, &Marks::default()), |own| shown(m.labels, own));
            let text = match self.key {
                SortKey::Label => shown.label,
                SortKey::Tags => (!shown.tags.is_empty()).then(|| shown.tags.join(", ")),
                _ => own
                    .and_then(|o| o.comment.as_deref())
                    .and_then(|c| c.lines().next())
                    .filter(|l| !l.is_empty())
                    .map(String::from),
            };
            Rc::new((shown.place, text.map(|text| sort_key(&text))))
        }))
    }

    fn compare(&self, left: &FileEntry, right: &FileEntry) -> Ordering {
        let (Some(left), Some(right)) = (self.key_of(left), self.key_of(right)) else {
            return Ordering::Equal;
        };
        match (self.key, &left.1, &right.1, left.0, right.0) {
            // Two labels this PC has: in the labels' own order.
            (SortKey::Label, Some(_), Some(_), Some(i), Some(j)) => i.cmp(&j),
            // A label this PC has sorts before one it doesn't; and something sorts before nothing.
            (SortKey::Label, Some(_), Some(_), Some(_), None) | (_, Some(_), None, ..) => Ordering::Less,
            (SortKey::Label, Some(_), Some(_), None, Some(_)) | (_, None, Some(_), ..) => Ordering::Greater,
            (_, Some(p), Some(q), ..) => p.cmp(q),
            (_, None, None, ..) => Ordering::Equal,
        }
    }
}

/// What a sort reads from the files' own facts: dimensions, duration, frame rate, artist and album.
struct FactOrder<'a, 'f> {
    facts_of: Option<&'a FactsOf<'f>>,
    key: SortKey,
    text_keys: PerRow<[u8]>,
}

impl<'a, 'f> FactOrder<'a, 'f> {
    fn new(facts_of: Option<&'a FactsOf<'f>>, key: SortKey) -> Self {
        Self {
            facts_of,
            key,
            text_keys: PerRow::new(),
        }
    }

    fn facts(&self, e: &FileEntry) -> Option<&'f MediaFacts> {
        self.facts_of.and_then(|f| f(e))
    }

    /// How wide and how high it is in pixels, none where that isn't known.
    fn sides(&self, e: &FileEntry) -> (u32, u32) {
        let f = self.facts(e);
        let side = |side: fn(&MediaFacts) -> Option<u32>| f.and_then(side).unwrap_or(0);
        (side(|f| f.width), side(|f| f.height))
    }

    fn pixels(&self, e: &FileEntry) -> u64 {
        let (wide, high) = self.sides(e);
        u64::from(wide) * u64::from(high)
    }

    /// The artist's or the album's sort key; a file that names none sorts as empty text, before every other.
    fn text_key(&self, e: &FileEntry) -> Rc<[u8]> {
        self.text_keys.get(e, || {
            let said = self.facts(e).and_then(|f| match self.key {
                SortKey::Artist => f.artist.as_deref(),
                _ => f.album.as_deref(),
            });
            Rc::from(said.map(sort_key).unwrap_or_default())
        })
    }

    fn duration(&self, e: &FileEntry) -> f64 {
        self.facts(e).and_then(|f| f.duration).unwrap_or(-1.0)
    }

    fn frame_rate(&self, e: &FileEntry) -> u32 {
        self.facts(e).and_then(|f| f.frame_rate).unwrap_or(0)
    }
}

/// What a sort reads from a plugin's column.
struct CellOrder<'a, 'f> {
    cell_of: Option<&'a CellOf<'f>>,
    text_keys: PerRow<[u8]>,
}

impl CellOrder<'_, '_> {
    /// How two rows compare, from the greatest on if `desc`. A row that has nothing in the column stands after those that
    /// have something, whichever way it goes.
    fn compare(&self, a: &FileEntry, b: &FileEntry, desc: bool) -> Ordering {
        let value = |e: &FileEntry| self.cell_of.and_then(|of| of(e)).filter(|value| !value.is_nothing());
        let (left, right) = match (value(a), value(b)) {
            (Some(left), Some(right)) => (left, right),
            (left, right) => return right.is_some().cmp(&left.is_some()),
        };
        let key = |e: &FileEntry, text: &str| self.text_keys.get(e, || Rc::from(sort_key(text)));
        let by = match (left.text(), right.text()) {
            (Some(p), Some(q)) => key(a, p).cmp(&key(b, q)),
            _ => left.compare(right),
        };
        if desc { by.reverse() } else { by }
    }
}

/// [`entry_order`] over any items that stand for entries: `entry` says which, and `name_order` compares two
/// items by name (natural order, ties by the name as written, as `by_name` does), so that a caller that has made
/// the names' keys ([`crate::natural::NameKeys`]) compares those instead of reading each name again.
pub fn entry_order_by<'a, 'f: 'a, T, E, N>(
    sort: Sort,
    folders_at: FoldersAt,
    presorted: bool,
    reads: Reads<'a, 'f>,
    entry: E,
    name_order: N,
) -> impl Fn(&T, &T) -> Ordering
where
    E: Fn(&T) -> &FileEntry + 'a,
    N: Fn(&T, &T) -> Ordering + 'a,
{
    let Reads {
        size_of,
        on_disk_of,
        taken_of,
        facts_of,
        marks,
        cell_of,
    } = reads;
    let marks = MarkOrder::new(marks, sort.key);
    let cells = CellOrder {
        cell_of,
        text_keys: PerRow::new(),
    };
    let facts = FactOrder::new(facts_of, sort.key);
    // A row's size and taken time are asked of its closures once, like the facts and the marks: a sort
    // compares a row many times, and each ask is a hash lookup by path in the app.
    let sizes = PerRow::<u64>::new();
    let on_disks = PerRow::<u64>::new();
    let takens = PerRow::<i64>::new();
    let size = move |e: &FileEntry| size_of.map_or(e.size, |f| *sizes.get(e, || Rc::new(f(e))));
    let on_disk = move |e: &FileEntry| match on_disk_of {
        Some(f) => Some(*on_disks.get(e, || Rc::new(f(e)))),
        None => e.on_disk.bytes(),
    };
    let taken =
        move |e: &FileEntry| taken_of.map_or(e.modified, |f| *takens.get(e, || Rc::new(f(e).unwrap_or(e.modified))));
    move |item_a, item_b| {
        let (a, b) = (entry(item_a), entry(item_b));
        folders_at
            .is_after(a)
            .cmp(&folders_at.is_after(b))
            .then_with(|| {
                let by = match sort.key {
                    SortKey::Name => name_order(item_a, item_b),
                    SortKey::Modified => a.modified.cmp(&b.modified),
                    // When a photo or video was taken, else when the file was modified.
                    SortKey::Taken => taken(a).cmp(&taken(b)),
                    SortKey::Size => size(a).cmp(&size(b)),
                    // One that isn't known stands before every other.
                    SortKey::OnDisk => on_disk(a).cmp(&on_disk(b)),
                    // Folders first, then by extension. (Extensions compare by code point.)
                    SortKey::Type => b.dir.cmp(&a.dir).then_with(|| a.ext().cmp(b.ext())),
                    SortKey::Dimensions => facts.pixels(a).cmp(&facts.pixels(b)),
                    SortKey::Width => facts.sides(a).0.cmp(&facts.sides(b).0),
                    SortKey::Height => facts.sides(a).1.cmp(&facts.sides(b).1),
                    // A NaN duration compares as "equal".
                    SortKey::Duration => facts
                        .duration(a)
                        .partial_cmp(&facts.duration(b))
                        .unwrap_or(Ordering::Equal),
                    SortKey::FrameRate => facts.frame_rate(a).cmp(&facts.frame_rate(b)),
                    // As `collate::compare_base_numeric` compares them: case and accents ignored, digits as numbers.
                    SortKey::Artist | SortKey::Album => facts.text_key(a).cmp(&facts.text_key(b)),
                    // Without `reads.marks` these keep the name's order.
                    SortKey::Label | SortKey::Tags | SortKey::Comment => marks.compare(a, b),
                    SortKey::Plugin(_) => return cells.compare(a, b, sort.desc),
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
