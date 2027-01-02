//! The rows a tab shows: its listing sorted, with hidden items and the filter applied, optionally grouped. This is the
//! part that decides what is on screen, which the file list and grid both need.
//!
//! A listing arrives presorted (folders first, natural name order), so the default
//! view is the listing itself: [`Rows`] then just shares the listing's `Arc` and holds no order at all. Any
//! other sort, a hidden item left out or a filter makes an *order*: a list of indices into the listing,
//! 4 bytes a row, instead of a second copy of every name and path. Only grouping copies entries (its
//! `group_rows` reorders them), and only while a list is grouped.
//!
//! [`build_rows`] is a pure function of its inputs so a huge folder can be ordered on a background thread.

use super::choose::Choosing;
use super::model::KIND_SAMPLE;
use super::types::{Hit, Hits};
use glint_model::columns::media_sorts_of;
use glint_model::entries::{
    CellOf, DiffStatus, EntryTest, FactsOf, FileEntry, FoldersAt, MarkReads, MarksOf, MediaFacts, Reads, SizeOf, Sort,
    SortKey, TakenOf, by_name, entry_order_by, is_filter_term, is_hidden, is_marks_term, matcher, matcher_marks,
    typed_without,
};
use glint_model::groups::{
    Folds, GroupBy, GroupHeader, GroupedOrder, SizeOf as GroupSizeOf, group_order_marked, lay_lines,
};
use glint_model::i18n::Language;
use glint_model::natural::NameKeys;
use glint_model::plugins::OfPlugin;
use glint_model::plugins::value::Value;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering as AtomicOrdering};

/// How many of a file's matching lines are shown under its row; the rest are counted on one more line.
pub(super) const HITS_SHOWN: usize = 3;
/// Where the codes of the lines under rows start in [`GroupLayout::lines`]: line `j` of
/// [`GroupLayout::hit_lines`] is `HIT_BASE - j`. Far below any header's code (-1 - i).
const HIT_BASE: i32 = -1_000_000_000;

/// The folder sizes measured for the folder (`SizeRun.sizes`), when sorting or grouping by size needs them: a
/// folder sorts and groups by its calculated size. Equal when it is the same measuring (`version`), so a spec
/// compare never walks the map.
#[derive(Clone, Debug)]
pub struct RowSizes {
    /// Changes whenever the sizes do ([`SizeRun::version`](super::SizeRun)).
    pub version: u64,
    /// Subfolder name to bytes.
    pub sizes: Arc<HashMap<String, u64>>,
    /// Subfolder name to the bytes it takes up on the disk, once that is known, for a sort by it.
    pub on_disk: Option<Arc<HashMap<String, u64>>>,
}

impl RowSizes {
    /// What `entry` goes by in a sort by size: a folder by its measured size. Every size is one more than it is, so that a
    /// folder without one (0) sorts before an empty one.
    fn size_of(&self, entry: &FileEntry) -> u64 {
        let size = if entry.dir {
            self.sizes.get(&entry.name).copied()
        } else {
            Some(entry.size)
        };
        size.map_or(0, |size| size.saturating_add(1))
    }

    /// What `entry` goes by in a sort by size on disk, in the same way.
    fn on_disk_of(&self, entry: &FileEntry) -> u64 {
        let on_disk = if entry.dir {
            self.on_disk.as_ref().and_then(|sizes| sizes.get(&entry.name).copied())
        } else {
            entry.on_disk.bytes()
        };
        on_disk.map_or(0, |bytes| bytes.saturating_add(1))
    }
}

impl PartialEq for RowSizes {
    fn eq(&self, other: &Self) -> bool {
        self.version == other.version
    }
}

/// The marks of the tab's entries (by the path the listing gave; an item without any need not be in it) and this PC's
/// labels, which a sort or a group by a mark and the marks filters read. Equal when they are the very same maps, so a spec
/// compare walks nothing.
#[derive(Clone, Debug)]
pub struct RowFileMarks {
    /// The marks of each item that has any, by the path the listing gave it.
    pub marks: Arc<HashMap<PathBuf, glint_model::marks::Marks>>,
    /// The labels this PC has defined.
    pub labels: Arc<[glint_model::marks::Label]>,
}

impl PartialEq for RowFileMarks {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.marks, &other.marks) && Arc::ptr_eq(&self.labels, &other.labels)
    }
}

/// What the tab's photos, videos and songs say of themselves (by the path the listing gave; a file that says nothing
/// isn't in it), which a sort by date taken, dimensions, duration, artist or album reads. Equal when it is the very
/// same map, so a spec compare walks nothing.
#[derive(Clone)]
pub struct RowFileMedia(pub Arc<HashMap<PathBuf, MediaFacts>>);

impl PartialEq for RowFileMedia {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::fmt::Debug for RowFileMedia {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowFileMedia").field("files", &self.0.len()).finish()
    }
}

/// What a plugin's column has for the tab's items (by the path the listing gave; one it has nothing for isn't in it),
/// which a sort by that column reads. Equal when it is the very same map, so a spec compare walks nothing.
#[derive(Clone)]
pub struct RowCells {
    /// The column.
    pub column: OfPlugin,
    /// What it has.
    pub values: Arc<HashMap<PathBuf, Value>>,
}

impl PartialEq for RowCells {
    fn eq(&self, other: &Self) -> bool {
        self.column == other.column && Arc::ptr_eq(&self.values, &other.values)
    }
}

impl std::fmt::Debug for RowCells {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RowCells")
            .field("column", &self.column)
            .field("items", &self.values.len())
            .finish()
    }
}

/// What a search found inside files (`inside.rs`), for the rows: which files were found by their contents alone,
/// and every file's matching lines. Equal when it is the very same findings, so a spec compare walks nothing. The
/// search names files by their paths as text, so an entry whose path isn't valid Unicode is never among them.
#[derive(Clone, Debug)]
pub struct RowInside {
    pub only: Arc<HashSet<String>>,
    pub hits: Arc<Hits>,
    /// The files whose every line is shown, not the first [`HITS_SHOWN`] and a count of the rest.
    pub expanded: Arc<HashSet<String>>,
    /// The rows show the lines and the two parts' headers (the list does; the grid and the columns view show the
    /// files alone).
    pub lines: bool,
}

impl RowInside {
    /// Whether the search found `entry` by what is in it and not by its name.
    fn found_inside(&self, entry: &FileEntry) -> bool {
        entry.path.to_str().is_some_and(|path| self.only.contains(path))
    }

    /// Whether the search found `entry` by a comment or a tag.
    fn found_by_comment(&self, entry: &FileEntry) -> bool {
        entry
            .path
            .to_str()
            .is_some_and(|path| self.only.contains(&super::in_comments::key(path)))
    }

    /// The lines of `entry` that matched.
    fn hits_in(&self, entry: &FileEntry) -> Option<&Arc<[Hit]>> {
        self.hits.get(entry.path.to_str()?)
    }

    /// Whether every matching line of `entry` is shown.
    fn shows_every_hit(&self, entry: &FileEntry) -> bool {
        entry.path.to_str().is_some_and(|path| self.expanded.contains(path))
    }
}

impl PartialEq for RowInside {
    fn eq(&self, other: &Self) -> bool {
        self.lines == other.lines
            && Arc::ptr_eq(&self.only, &other.only)
            && Arc::ptr_eq(&self.hits, &other.hits)
            && Arc::ptr_eq(&self.expanded, &other.expanded)
    }
}

/// Everything that decides which rows a listing makes, and in what order. Two equal specs make equal rows.
#[derive(Clone, Debug, PartialEq)]
pub struct RowSpec {
    /// The sort key and its direction.
    pub sort: Sort,
    /// Where the folders are among the files.
    pub folders_at: FoldersAt,
    /// Whether the listing is in the order to show, as a frozen tab holds it: the sort and the folders' place are not
    /// asked then, and only a group of the folders still goes by that place.
    pub held: bool,
    /// Settings → Files → Show hidden items.
    pub show_hidden: bool,
    /// What another program's dialog asks for, in a window that answers it: the files it doesn't are left out.
    pub choosing: Option<Choosing>,
    /// The search box's text, narrowing what's shown (`matcher`: terms, `ext:pdf`, `size:>10mb`…).
    pub filter: String,
    /// Group by headers.
    pub group: GroupBy,
    /// The groups that are folded. What is folded changes no row and no order, only the lines of the list.
    pub folds: Folds,
    /// What the headers are written in: they are made with the rows.
    pub language: Language,
    /// Whether the entries arrived presorted from the engine (a listing does; a search's results don't).
    pub presorted: bool,
    /// The measured folder sizes, set only while the sort or the grouping is by size.
    pub sizes: Option<RowSizes>,
    /// Compare panes' "diff only": the pane's comparison, whose identical items the rows leave out.
    pub diffs: Option<super::compare::RowDiffs>,
    /// A search's findings inside files: the files found by their contents alone stay whatever the box's words say
    /// of their names; in the list their lines go under their rows, and those files under a header of their own.
    pub inside: Option<RowInside>,
    /// The entries' marks, set only while the filter holds a marks key or the sort or the group is by a mark, and
    /// once every row's marks are read.
    pub marked: Option<RowFileMarks>,
    /// What the files say of themselves, set only while the sort is by it (one of
    /// [`glint_model::columns::MEDIA_SORTS`]), and once every row's is read. Until then those sorts go by the date
    /// modified, or keep the names' order.
    pub media: Option<RowFileMedia>,
    /// What the plugin's column has that the sort is by, once it is read for every row. Until then such a sort keeps the
    /// names' order.
    pub cells: Option<RowCells>,
}

impl Default for RowSpec {
    fn default() -> Self {
        RowSpec {
            sort: Sort {
                key: SortKey::Name,
                desc: false,
            },
            folders_at: FoldersAt::First,
            held: false,
            show_hidden: false,
            choosing: None,
            filter: String::new(),
            group: GroupBy::None,
            folds: Folds::default(),
            language: Language::En,
            presorted: true,
            sizes: None,
            diffs: None,
            inside: None,
            marked: None,
            media: None,
            cells: None,
        }
    }
}

impl RowSpec {
    /// Whether the rows are in the order that the listing is in: the engine's, by name with the folders first, or the one
    /// that a frozen tab holds.
    pub(super) fn is_as_listed(&self) -> bool {
        let by_engine =
            self.presorted && self.folders_at == FoldersAt::First && self.sort.key == SortKey::Name && !self.sort.desc;
        by_engine || self.held
    }

    /// Whether rows made under `other` are these but for the groups that are folded, so that they only have to be laid out
    /// again ([`Rows::folded_as`]). Not with what a search found inside files under the rows: a folded group has none.
    pub(super) fn differs_in_folds(&self, other: &RowSpec) -> bool {
        let has_lines = self.inside.as_ref().is_some_and(|inside| inside.lines);
        !has_lines
            && self.folds != other.folds
            && *self
                == RowSpec {
                    folds: self.folds.clone(),
                    ..other.clone()
                }
    }
}

/// A line under a file's row: one of the lines in it that matched a search, or how many more there are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HitLine {
    /// The row it is under.
    pub row: u32,
    /// Which of the file's matching lines it is (the first one not shown, for a "more" line).
    pub hit: u32,
    /// Above zero this is not a line of the file but the count of its matching lines that aren't shown.
    pub more: u32,
}

/// The headers of the parts a search's results are in when it found files by their contents or by a comment or a tag:
/// by name (none when no name matched), in comments (none when none was found so), then inside files (`usize::MAX`
/// when no file was found so). Indices into [`GroupLayout::headers`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sections {
    pub names: Option<usize>,
    pub comments: Option<usize>,
    pub inside: usize,
}

/// The headers of a grouped list and where its lines are (`Grouped` without its copy of the rows).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupLayout {
    pub headers: Vec<GroupHeader>,
    /// Each list line: a row's index, or (as -1 - i) header i, or a line under a row (see [`Rows::line`]).
    pub lines: Vec<i32>,
    /// Each row's line. For a row of a folded group, its header's.
    pub line_of: Vec<i32>,
    /// The lines under rows: what a search found inside those files.
    pub hit_lines: Vec<HitLine>,
    /// Set when the headers are a search's two parts rather than a grouping.
    pub sections: Option<Sections>,
}

/// What is on one line of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line<'a> {
    /// Row `i`.
    Row(usize),
    /// Header `i`.
    Header(usize, &'a GroupHeader),
    /// A line under a row: a line of the file that matched the search, or the count of the ones not shown.
    Hit(HitLine),
    /// Nothing (past the end).
    Blank,
}

/// A tab's rows, in display order. Cloning is cheap (a few `Arc`s).
#[derive(Clone, Debug)]
pub struct Rows {
    entries: Arc<[FileEntry]>,
    /// Display order as indices into `entries`; `None` means `entries` as they are.
    order: Option<Arc<[u32]>>,
    groups: Option<Arc<GroupLayout>>,
    /// Each row's lines that matched the search, by row, when the rows show them.
    inside: Option<Arc<[Arc<[Hit]>]>>,
    /// How many items the Show hidden items setting left out.
    pub hidden: usize,
    /// How many files were left out only because a program's dialog doesn't ask for them ([`RowSpec::choosing`]).
    pub other_kinds: usize,
    /// The row [`Rows::position_of`] found last.
    found: Hint,
    /// These rows' own number ([`Rows::id`]).
    id: u64,
    /// The number of how they are laid out ([`Rows::layout`]).
    layout: u64,
}

/// A number no other rows have had: each `Rows` is built once and never changed, and its clones keep its number.
fn new_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, AtomicOrdering::Relaxed)
}

/// The row a path was last found at. The focus, the anchor and the row a key moves to are each looked up a few
/// times for every key press, and a scan compares paths over the whole list (in a folder of 100,000, each one is
/// felt); the row found last, or one beside it, is nearly always the one asked for. A copy starts from the same row.
#[derive(Debug, Default)]
struct Hint(AtomicUsize);

impl Clone for Hint {
    fn clone(&self) -> Self {
        Hint(AtomicUsize::new(self.0.load(AtomicOrdering::Relaxed)))
    }
}

impl Default for Rows {
    fn default() -> Self {
        Rows::empty()
    }
}

impl Rows {
    /// No rows.
    #[must_use]
    pub fn empty() -> Self {
        Rows {
            entries: Arc::from(Vec::new()),
            order: None,
            groups: None,
            inside: None,
            hidden: 0,
            other_kinds: 0,
            found: Hint::default(),
            id: new_id(),
            layout: 0,
        }
    }

    /// The listing's own entries, in their order.
    #[must_use]
    pub fn identity(entries: Arc<[FileEntry]>) -> Self {
        Rows {
            entries,
            order: None,
            groups: None,
            inside: None,
            hidden: 0,
            other_kinds: 0,
            found: Hint::default(),
            id: new_id(),
            layout: 0,
        }
    }

    /// Which rows these are: the same number is the same rows in the same order, and rows built again (sorted,
    /// filtered, read again) have another one. A selection that is a run of rows says which rows by it.
    #[must_use]
    pub fn id(&self) -> u64 {
        self.id
    }

    /// How these rows are laid out: another number where groups were folded or unfolded since, which leaves
    /// [`Rows::id`] as it is.
    #[must_use]
    pub fn layout(&self) -> u64 {
        self.layout
    }

    /// The same rows with the groups in `folds` folded and the others unfolded, without sorting or grouping them again.
    /// None for rows in no groups.
    pub(super) fn folded_as(&self, folds: &Folds) -> Option<Rows> {
        let groups = self.groups().filter(|_| self.is_grouped())?;
        let mut headers = groups.headers.clone();
        let (lines, line_of) = lay_lines(&mut headers, folds, self.len());
        Some(Rows {
            groups: Some(Arc::new(GroupLayout {
                headers,
                lines,
                line_of,
                hit_lines: Vec::new(),
                sections: None,
            })),
            layout: new_id(),
            ..self.clone()
        })
    }

    /// How many lines the list has: its rows, its headers and the lines under rows.
    #[cfg(test)]
    pub fn line_count(&self) -> usize {
        self.groups.as_ref().map_or(self.len(), |groups| groups.lines.len())
    }

    /// What is on line `line` of the list.
    pub fn line(&self, line: usize) -> Line<'_> {
        let Some(groups) = &self.groups else {
            return if line < self.len() {
                Line::Row(line)
            } else {
                Line::Blank
            };
        };
        match groups.lines.get(line).copied() {
            Some(at) if at >= 0 => Line::Row(at.unsigned_abs() as usize),
            Some(at) if at > HIT_BASE => {
                let index = at.unsigned_abs() as usize - 1;
                groups
                    .headers
                    .get(index)
                    .map_or(Line::Blank, |header| Line::Header(index, header))
            }
            Some(at) => groups
                .hit_lines
                .get((HIT_BASE - at).unsigned_abs() as usize)
                .map_or(Line::Blank, |hit| Line::Hit(*hit)),
            None => Line::Blank,
        }
    }

    /// The file a line under a row belongs to, and the line of it that matched (the first one not shown, for a
    /// "more" line).
    pub fn hit(&self, line: HitLine) -> Option<(&FileEntry, &Hit)> {
        let entry = self.get(line.row as usize)?;
        let hit = self.hits(line.row as usize)?.get(line.hit as usize)?;
        Some((entry, hit))
    }

    /// The lines that matched in the file of row `i`, those that aren't shown too, in the order they have there.
    pub fn hits(&self, i: usize) -> Option<&Arc<[Hit]>> {
        self.inside.as_ref()?.get(i)
    }

    /// Whether the rows are a search's two parts (by name, inside files), and which headers those are.
    pub fn sections(&self) -> Option<Sections> {
        self.groups.as_ref()?.sections
    }

    /// The sorts by what pictures and videos say of themselves that these rows are offered ([`media_sorts_of`]). What a
    /// filter leaves out counts too, so they stay while one is typed, and a large folder's items are looked at in an even
    /// sample.
    #[must_use]
    pub fn media_sorts(&self) -> &'static [SortKey] {
        let step = (self.entries.len() / KIND_SAMPLE).max(1);
        media_sorts_of(self.entries.iter().step_by(step))
    }

    /// Number of rows (not counting group headers).
    pub fn len(&self) -> usize {
        self.order.as_ref().map_or(self.entries.len(), |o| o.len())
    }

    /// Whether there are no rows.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Row `i`, in display order.
    pub fn get(&self, i: usize) -> Option<&FileEntry> {
        match &self.order {
            Some(order) => self.entries.get(*order.get(i)? as usize),
            None => self.entries.get(i),
        }
    }

    /// Every row in display order.
    pub fn iter(&self) -> impl Iterator<Item = &FileEntry> + Clone + '_ {
        (0..self.len()).filter_map(|i| self.get(i))
    }

    /// The item that changed last, or, given the item at `than`, the last of those that changed before it. Items with the
    /// same date follow each other as the rows do.
    pub(super) fn newest(&self, than: Option<&Path>) -> Option<&FileEntry> {
        let age = |(row, entry): (usize, &FileEntry)| (entry.modified, Reverse(row));
        let than = than
            .and_then(|path| self.position_of(path))
            .and_then(|row| Some(age((row, self.get(row)?))));
        self.iter()
            .enumerate()
            .filter(|&row| than.is_none_or(|than| age(row) < than))
            .max_by_key(|&row| age(row))
            .map(|(_, entry)| entry)
    }

    /// The index of the row with this path (`findIndex`), compared exactly, unit by unit. The row found last and the
    /// two beside it are tried first (a tab's rows never hold a path twice), then every row.
    pub fn position_of(&self, path: &Path) -> Option<usize> {
        let path = path.as_os_str();
        let last = self.found.0.load(AtomicOrdering::Relaxed);
        let near = [last, last.wrapping_add(1), last.wrapping_sub(1)]
            .into_iter()
            .find(|&at| self.get(at).is_some_and(|e| e.path.as_os_str() == path));
        let at = near.or_else(|| self.iter().position(|e| e.path.as_os_str() == path))?;
        self.found.0.store(at, AtomicOrdering::Relaxed);
        Some(at)
    }

    /// The index of the row at this location: [`Rows::position_of`], and when the path isn't spelled as the row's is
    /// (another case, a closing separator), the row that is the same place. That second look reads every row, so
    /// it is not made in a listing too long for it to go unnoticed. It compares text, so a path that isn't valid
    /// Unicode is found only as the row spells it.
    pub fn row_of(&self, path: &Path) -> Option<usize> {
        /// The most rows read one by one for a path spelled another way.
        const MOST_COMPARED: usize = 5_000;
        self.position_of(path).or_else(|| {
            let path = path.to_str()?;
            (self.len() <= MOST_COMPARED)
                .then(|| {
                    self.iter().position(|entry| {
                        entry
                            .path
                            .to_str()
                            .is_some_and(|own| glint_model::paths::same_path(own, path))
                    })
                })
                .flatten()
        })
    }

    /// Whether `other` is these very rows: the same entries in the same order (shared, not compared).
    pub fn same_lists(&self, other: &Rows) -> bool {
        let same_order = match (&self.order, &other.order) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        Arc::ptr_eq(&self.entries, &other.entries) && same_order
    }

    /// Group headers and lines when the list is grouped.
    pub fn groups(&self) -> Option<&GroupLayout> {
        self.groups.as_deref()
    }

    /// Whether the rows are in groups; a search's parts aren't.
    pub fn is_grouped(&self) -> bool {
        self.groups().is_some_and(|groups| groups.sections.is_none())
    }

    /// The headers of the groups that the rows are in, none where they are in no groups.
    #[must_use]
    pub fn headers(&self) -> &[GroupHeader] {
        self.groups()
            .filter(|_| self.is_grouped())
            .map_or(&[], |groups| &groups.headers)
    }

    /// The header of the group that row `at` is in.
    #[must_use]
    pub fn header_of(&self, at: usize) -> Option<&GroupHeader> {
        let headers = self.headers();
        let group = headers.partition_point(|header| header.first <= at).checked_sub(1)?;
        headers.get(group).filter(|header| at < header.first + header.count)
    }

    /// The header of the group that row `at` is in, if that is folded: what stands for the row on screen.
    #[must_use]
    pub fn folded_at(&self, at: usize) -> Option<&GroupHeader> {
        self.header_of(at).filter(|header| header.folded)
    }

    /// Whether some group is folded.
    #[must_use]
    pub fn has_folds(&self) -> bool {
        self.headers().iter().any(|header| header.folded)
    }

    /// The first and the last row of the group that row `at` is in.
    pub(super) fn group_of(&self, at: usize) -> Option<(usize, usize)> {
        let header = self.header_of(at)?;
        Some((header.first, (header.first + header.count).checked_sub(1)?))
    }

    /// The rows from `first` to `last` with the rest of the folded groups that they begin and end in: a folded group is
    /// taken whole, as its header is all there is to see of it.
    #[must_use]
    pub fn with_folded(&self, first: usize, last: usize) -> (usize, usize) {
        let start = self.folded_at(first).map_or(first, |header| header.first);
        let end = self
            .folded_at(last)
            .map_or(last, |header| header.first + header.count.saturating_sub(1));
        (start, end)
    }

    /// How many places the keyboard goes through from the first row to the last: every row in sight, and the header of
    /// each folded group.
    #[must_use]
    pub fn stops(&self) -> usize {
        let out_of_sight = |header: &GroupHeader| {
            if header.folded {
                header.count.saturating_sub(1)
            } else {
                0
            }
        };
        self.len() - self.headers().iter().map(out_of_sight).sum::<usize>()
    }

    /// Which of those places row `at` is at: in a folded group, its header's.
    #[must_use]
    pub fn stop_of(&self, at: usize) -> usize {
        let before = self.headers().iter().take_while(|header| header.first <= at);
        let out_of_sight = before.filter(|header| header.folded).map(|header| {
            // Of the group that the row is in, only the rows before it.
            (at - header.first).min(header.count.saturating_sub(1))
        });
        at - out_of_sight.sum::<usize>()
    }

    /// The row at the place `stop` ([`Rows::stop_of`]): the first one of a folded group.
    #[must_use]
    pub fn row_at_stop(&self, stop: usize) -> usize {
        let mut out_of_sight = 0;
        for header in self.headers() {
            if stop + out_of_sight <= header.first {
                break;
            }
            if header.folded {
                out_of_sight += header.count.saturating_sub(1);
            }
        }
        stop + out_of_sight
    }

    /// Whether these rows are the listing's own entries untouched (the fast, default case).
    #[cfg(test)]
    pub fn is_identity(&self) -> bool {
        self.order.is_none() && self.groups.is_none()
    }

    /// The entries the rows are drawn from, shared: the listing's own, or the grouped copy.
    pub fn shared(&self) -> &Arc<[FileEntry]> {
        &self.entries
    }

    /// The rows of a selection, in display order.
    ///
    /// A selection that is a run of these rows (Shift, Select all) is those rows, taken as they are. Otherwise a few
    /// selected items are each looked for by their own path (a compare a row, most settled by the lengths alone); many
    /// are found in one pass over the rows that ends at the last of them. None of them hashes every row's path to ask
    /// the selection about it, which cost 2.5 ms for each press of an arrow key in a folder of 100,000, and 4 ms for
    /// Select all.
    pub fn chosen<'a>(&'a self, selection: &super::tab::Selection) -> Vec<&'a FileEntry> {
        const FEW: usize = 4;
        if let Some((first, last)) = selection.paths.run_in(self) {
            return (first..=last).filter_map(|i| self.get(i)).collect();
        }
        let wanted = selection.len();
        if wanted == 0 {
            return Vec::new();
        }
        if wanted <= FEW {
            let mut found: Vec<(usize, &FileEntry)> = selection
                .iter()
                .filter_map(|path| {
                    let at = self.position_of(path)?;
                    Some((at, self.get(at)?))
                })
                .collect();
            found.sort_by_key(|(at, _)| *at);
            return found.into_iter().map(|(_, entry)| entry).collect();
        }
        let mut found = Vec::with_capacity(wanted.min(self.len()));
        for entry in self.iter() {
            if selection.contains(&entry.path) {
                found.push(entry);
                if found.len() == wanted {
                    break;
                }
            }
        }
        found
    }
}

/// Whether a filter, a sort or a grouping reads the entries' marks (`tag:`… in the box, a sort by label, tags or
/// comment, Group by Label or Tags): only then are the marks read and handed to the rows.
pub(super) fn reads_marks(filter: &str, sort: Sort, group: GroupBy) -> bool {
    group.reads_marks()
        || glint_model::columns::MARK_SORTS.contains(&sort.key)
        || glint_model::entries::has_marks_filter(filter)
}

/// Whether a sort goes by what files say of themselves (date taken, dimensions, duration, artist, album): only then
/// is every row's read and handed to the rows.
pub(super) fn reads_media(sort: Sort) -> bool {
    glint_model::columns::MEDIA_SORTS.contains(&sort.key)
}

/// The plugin's column that a sort goes by, if it does by one: only then is it read for every row and handed to the rows.
pub(super) fn reads_cells(sort: Sort) -> Option<OfPlugin> {
    match sort.key {
        SortKey::Plugin(column) => Some(column),
        _ => None,
    }
}

/// An entry's marks out of the map handed in (by its path); one not in it has none known.
pub(super) fn marks_reader(map: &HashMap<PathBuf, glint_model::marks::Marks>) -> Box<MarksOf<'_>> {
    Box::new(move |entry| map.get(&entry.path))
}

/// Makes the rows for `entries` under `spec`. `now` is the time for Group by date (ms since the epoch).
///
/// The steps, in order: sort (skipped for the listing's own order), hide hidden items, narrow by the filter, then group.
#[must_use]
pub fn build_rows(entries: &Arc<[FileEntry]>, spec: &RowSpec, now: i64) -> Rows {
    build_rows_while(entries, spec, now, &|| true)
}

/// [`build_rows`] for as long as `wanted` says so: a big folder's rows are made on a background thread, and the box
/// has other text before a slow build is done (every key typed starts one). Asked every few thousand entries and
/// before the sort; once it says no, what comes back is the listing as it is, to be thrown away.
pub(super) fn build_rows_while(
    entries: &Arc<[FileEntry]>,
    spec: &RowSpec,
    now: i64,
    wanted: &dyn Fn() -> bool,
) -> Rows {
    let as_listed = spec.is_as_listed();
    // `matcher` is `None` for text that filters nothing (empty, or asking the models).
    let of = spec.marked.as_ref().map(|m| marks_reader(&m.marks));
    let mark_reads = spec
        .marked
        .as_ref()
        .zip(of.as_deref())
        .map(|(m, of)| MarkReads { of, labels: &m.labels });
    let test_of = |filter: &str| match &of {
        Some(of) => matcher_marks(filter, None, Some(&**of), now),
        None => matcher(filter, None),
    };
    let test = Tests {
        by_contents: spec.inside.as_ref().and_then(|_| {
            let filters = typed_without(&spec.filter, |t| !is_filter_term(t) && !is_marks_term(t));
            test_of(&filters)
        }),
        by_name: test_of(&spec.filter),
    };
    let (mut hidden, mut other_kinds) = (0usize, 0usize);
    let diffs = spec.diffs.as_ref().map(|d| &d.comparison.diffs);
    let narrowing = test.by_name.is_some() || !spec.show_hidden || spec.choosing.is_some() || diffs.is_some();

    let mut order: Option<Vec<u32>> = None;
    if narrowing {
        let Some(kept) = kept_positions(entries, spec, &test, diffs, wanted) else {
            return Rows::identity(entries.clone());
        };
        (hidden, other_kinds) = (kept.hidden, kept.other_kinds);
        // Nothing was left out and the order is the listing's: the listing is the rows.
        if kept.order.len() != entries.len() || !as_listed {
            order = Some(kept.order);
        }
    } else if !as_listed {
        order = Some(
            (0..entries.len())
                .map(|i| u32::try_from(i).unwrap_or(u32::MAX))
                .collect(),
        );
    }

    if !as_listed {
        if !wanted() {
            return Rows::identity(entries.clone());
        }
        if let Some(order) = order.as_mut() {
            sort_order(entries, order, spec, mark_reads);
        }
    }

    let sorted = Rows {
        entries: entries.clone(),
        order: order.map(Arc::from),
        groups: None,
        inside: None,
        hidden,
        other_kinds,
        found: Hint::default(),
        id: new_id(),
        layout: 0,
    };
    if spec.group == GroupBy::None {
        return with_lines(sorted, spec);
    }
    with_lines(grouped(&sorted, spec, now, mark_reads), spec)
}

/// `rows` with the lines found inside files under their rows, when the search found any.
fn with_lines(rows: Rows, spec: &RowSpec) -> Rows {
    match spec.inside.as_ref().filter(|inside| inside.lines) {
        Some(inside) => with_hits(rows, inside),
        None => rows,
    }
}

/// `sorted` as an order over the listing's own entries, split into the groups of `spec`: no row is copied.
fn grouped(sorted: &Rows, spec: &RowSpec, now: i64, mark_reads: Option<MarkReads<'_, '_>>) -> Rows {
    let shown: Vec<&FileEntry> = sorted.iter().collect();
    let group_size = spec.sizes.as_ref().map(|s| {
        let sizes = s.sizes.clone();
        move |e: &FileEntry| -> Option<u64> { sizes.get(&e.name).copied() }
    });
    let GroupedOrder {
        order: picked,
        mut headers,
        mut lines,
        mut line_of,
    } = group_order_marked(
        &shown,
        spec.group,
        spec.folders_at,
        now,
        group_size.as_ref().map(|f| -> &GroupSizeOf { f }),
        mark_reads,
    );
    let in_entries = |at: usize| -> u32 {
        match &sorted.order {
            Some(order) => order.get(at).copied().unwrap_or(u32::MAX),
            None => u32::try_from(at).unwrap_or(u32::MAX),
        }
    };
    let order: Arc<[u32]> = picked.into_iter().map(in_entries).collect();
    if headers.iter().any(|header| spec.folds.contains(&header.key)) {
        (lines, line_of) = lay_lines(&mut headers, &spec.folds, order.len());
    }
    Rows {
        entries: sorted.entries.clone(),
        order: Some(order),
        groups: Some(Arc::new(GroupLayout {
            headers,
            lines,
            line_of,
            hit_lines: Vec::new(),
            sections: None,
        })),
        inside: None,
        hidden: sorted.hidden,
        other_kinds: sorted.other_kinds,
        found: Hint::default(),
        id: new_id(),
        layout: 0,
    }
}

/// The entries that stay in a narrowed list.
struct Kept {
    /// Their positions in the listing, in its order.
    order: Vec<u32>,
    /// How many were left out for being hidden.
    hidden: usize,
    /// How many were left out only for being what a dialog doesn't ask for.
    other_kinds: usize,
}

/// The tests that the filter box's text makes of an entry; `None` for one that keeps everything.
struct Tests<'a> {
    by_name: Option<EntryTest<'a>>,
    /// For a file found by what is in it, which needn't be named so: the box's filters alone.
    by_contents: Option<EntryTest<'a>>,
}

/// Which entries pass the hidden, comparison, filter and dialog tests of `spec`. `None` once `wanted` says no.
fn kept_positions(
    entries: &Arc<[FileEntry]>,
    spec: &RowSpec,
    tests: &Tests<'_>,
    diffs: Option<&HashMap<String, DiffStatus>>,
    wanted: &dyn Fn() -> bool,
) -> Option<Kept> {
    let (mut hidden, mut other_kinds) = (0usize, 0usize);
    let mut order = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        if i % 8192 == 0 && !wanted() {
            return None;
        }
        if !spec.show_hidden && is_hidden(entry) {
            hidden += 1;
            continue;
        }
        if diffs.is_some_and(|d| d.get(&entry.lower) == Some(&DiffStatus::Same)) {
            continue;
        }
        let by_contents = spec.inside.as_ref().is_some_and(|inside| inside.found_inside(entry));
        let test = if by_contents {
            &tests.by_contents
        } else {
            &tests.by_name
        };
        if test.as_ref().is_some_and(|test| !test(entry)) {
            continue;
        }
        if spec.choosing.as_ref().is_some_and(|choosing| !choosing.lists(entry)) {
            other_kinds += 1;
            continue;
        }
        order.push(u32::try_from(i).unwrap_or(u32::MAX));
    }
    Some(Kept {
        order,
        hidden,
        other_kinds,
    })
}

/// Puts `order` (positions in `entries`) in the order of `spec`'s sort. A stable sort, so ties keep the engine's
/// name order.
///
/// A sort that compares names (by name, or any sort whose ties go by name) makes every name's natural-order key
/// once and compares those: reading each name's digit runs again at every comparison cost most of the time of
/// sorting a big folder.
fn sort_order<'s>(entries: &[FileEntry], order: &mut Vec<u32>, spec: &'s RowSpec, marks: Option<MarkReads<'_, 's>>) {
    /// A row on its way into place: its entry, where it is in `entries`, and where it started in the sort.
    struct Slot<'e> {
        entry: &'e FileEntry,
        index: u32,
        start: usize,
    }
    let mut slots: Vec<Slot> = order
        .iter()
        .filter_map(|&index| entries.get(index as usize).map(|entry| (index, entry)))
        .enumerate()
        .map(|(start, (index, entry))| Slot { entry, index, start })
        .collect();
    let by_names = !spec.presorted || spec.sort.key == SortKey::Name;
    let keys = if by_names {
        NameKeys::new(slots.iter().map(|slot| slot.entry.lower.as_str()))
    } else {
        None
    };
    let name_order = |a: &Slot, b: &Slot| match &keys {
        Some(keys) => keys
            .compare(a.start, b.start)
            .then_with(|| a.entry.name.cmp(&b.entry.name)),
        None => by_name(a.entry, b.entry),
    };
    // What the files say, once handed in. A date taken of 0 says nothing, as in the Date taken column: that photo
    // goes by its date modified.
    let said = spec.media.as_ref().map(|media| &*media.0);
    let facts_of = said.map(|said| move |e: &FileEntry| said.get(&e.path));
    let taken_of = said.map(|said| move |e: &FileEntry| said.get(&e.path).and_then(|f| f.taken).filter(|&ms| ms != 0));
    let cells = spec.cells.as_ref().map(|cells| &*cells.values);
    let cell_of = cells.map(|cells| move |e: &FileEntry| cells.get(&e.path));
    let size_of = spec.sizes.as_ref().map(|sizes| |e: &FileEntry| sizes.size_of(e));
    let on_disk_of = spec.sizes.as_ref().map(|sizes| |e: &FileEntry| sizes.on_disk_of(e));
    let reads = Reads {
        size_of: size_of.as_ref().map(|f| -> &SizeOf { f }),
        on_disk_of: on_disk_of.as_ref().map(|f| -> &SizeOf { f }),
        taken_of: taken_of.as_ref().map(|f| -> &TakenOf { f }),
        facts_of: facts_of.as_ref().map(|f| -> &FactsOf { f }),
        marks,
        cell_of: cell_of.as_ref().map(|f| -> &CellOf { f }),
    };
    let compare = entry_order_by(
        spec.sort,
        spec.folders_at,
        spec.presorted,
        reads,
        |slot: &Slot| slot.entry,
        name_order,
    );
    slots.sort_by(compare);
    *order = slots.iter().map(|slot| slot.index).collect();
}

/// `rows` with what a search found inside files: each file's matching lines under its row (the first
/// [`HITS_SHOWN`], then a count of the rest). Rows that aren't grouped are put in the search's parts, each under
/// its header: the files found by name (in their order), then the ones found by a comment or a tag (`in_comments.rs`
/// marks them), then the ones found by their contents alone. A grouped list keeps its groups.
fn with_hits(rows: Rows, inside: &RowInside) -> Rows {
    let Placement {
        mut headers,
        slots,
        order,
        sections,
    } = place_rows(&rows, inside);
    let count = rows.len();
    let placed = Rows {
        entries: rows.entries.clone(),
        order,
        groups: None,
        inside: None,
        hidden: rows.hidden,
        other_kinds: rows.other_kinds,
        found: Hint::default(),
        id: new_id(),
        layout: 0,
    };
    let mut lines: Vec<i32> = Vec::with_capacity(slots.len());
    let mut line_of: Vec<i32> = vec![0; count];
    let mut hit_lines: Vec<HitLine> = Vec::new();
    for slot in slots {
        match slot {
            Slot::Header(i) => {
                if let Some(header) = headers.get_mut(i) {
                    header.line = lines.len();
                    let rows = header.first..header.first + header.count;
                    if let Some(folded) = line_of.get_mut(rows).filter(|_| header.folded) {
                        folded.fill(i32::try_from(lines.len()).unwrap_or(i32::MAX));
                    }
                }
                lines.push(-1 - i32::try_from(i).unwrap_or(0));
            }
            Slot::Row(row) => {
                if let Some(line) = line_of.get_mut(row) {
                    *line = i32::try_from(lines.len()).unwrap_or(i32::MAX);
                }
                lines.push(i32::try_from(row).unwrap_or(i32::MAX));
                push_hit_lines(&placed, row, inside, &mut lines, &mut hit_lines);
            }
        }
    }
    // Nothing to add: the rows as they were (a search whose files all went, say).
    if hit_lines.is_empty() && sections.is_none() {
        return rows;
    }
    // The lines under each row, by the row's place on screen: a copy of the map per view would keep it from
    // being changed in place while the search runs.
    let row_hits: Arc<[Arc<[Hit]>]> = (0..count)
        .map(|i| {
            let entry = match &placed.order {
                Some(order) => order.get(i).and_then(|at| placed.entries.get(*at as usize)),
                None => placed.entries.get(i),
            };
            entry
                .and_then(|entry| entry.path.to_str())
                .and_then(|path| inside.hits.get(path))
                .cloned()
                .unwrap_or_else(|| Arc::from(Vec::new()))
        })
        .collect();
    Rows {
        groups: Some(Arc::new(GroupLayout {
            headers,
            lines,
            line_of,
            hit_lines,
            sections,
        })),
        inside: Some(row_hits),
        ..placed
    }
}

/// Where each row goes, and the headers between them: (row or header) in display order.
enum Slot {
    Header(usize),
    Row(usize),
}

/// How a search with lines inside files lays out its rows.
struct Placement {
    headers: Vec<GroupHeader>,
    slots: Vec<Slot>,
    /// The rows' new order, when the parts moved them.
    order: Option<Arc<[u32]>>,
    sections: Option<Sections>,
}

/// Lays `rows` out under `inside`'s parts: a grouped list keeps its groups, any other is put in the search's parts.
fn place_rows(rows: &Rows, inside: &RowInside) -> Placement {
    let count = rows.len();
    let index_of = |i: usize| -> u32 {
        match &rows.order {
            Some(order) => order.get(i).copied().unwrap_or(u32::MAX),
            None => u32::try_from(i).unwrap_or(u32::MAX),
        }
    };
    let mut headers: Vec<GroupHeader> = Vec::new();
    let mut slots: Vec<Slot> = Vec::new();
    let mut order: Option<Arc<[u32]>> = rows.order.clone();
    let mut sections = None;
    if let Some(layout) = rows.groups.as_deref() {
        headers.clone_from(&layout.headers);
        for &at in &layout.lines {
            if at >= 0 {
                slots.push(Slot::Row(at.unsigned_abs() as usize));
            } else if at > HIT_BASE {
                slots.push(Slot::Header(at.unsigned_abs() as usize - 1));
            }
        }
    } else {
        let (mut named, mut commented, mut found): (Vec<u32>, Vec<u32>, Vec<u32>) =
            (Vec::new(), Vec::new(), Vec::new());
        for i in 0..count {
            let entry = rows.get(i);
            let by_contents = entry.is_some_and(|entry| inside.found_inside(entry));
            let by_comment = by_contents && entry.is_some_and(|entry| inside.found_by_comment(entry));
            if by_comment {
                commented.push(index_of(i));
            } else if by_contents {
                found.push(index_of(i));
            } else {
                named.push(index_of(i));
            }
        }
        if found.is_empty() && commented.is_empty() {
            slots.extend((0..count).map(Slot::Row));
        } else {
            // Each part: its header (when it has rows), then its rows, which follow one another in the new order.
            let mut part = |label: &str, rows: usize, first: usize| -> Option<usize> {
                if rows == 0 {
                    return None;
                }
                headers.push(GroupHeader {
                    label: label.to_string(),
                    count: rows,
                    first,
                    ..GroupHeader::default()
                });
                slots.push(Slot::Header(headers.len() - 1));
                slots.extend((first..first + rows).map(Slot::Row));
                Some(headers.len() - 1)
            };
            let names_header = part("Names", named.len(), 0);
            let comments_header = part("In comments", commented.len(), named.len());
            let inside_header = part("Inside files", found.len(), named.len() + commented.len());
            sections = Some(Sections {
                names: names_header,
                comments: comments_header,
                inside: inside_header.unwrap_or(usize::MAX),
            });
            named.append(&mut commented);
            named.append(&mut found);
            order = Some(Arc::from(named));
        }
    }
    Placement {
        headers,
        slots,
        order,
        sections,
    }
}

/// The lines under row `row`: its first [`HITS_SHOWN`] hits (all of them when it is expanded), then a count of the
/// rest.
fn push_hit_lines(placed: &Rows, row: usize, inside: &RowInside, lines: &mut Vec<i32>, hit_lines: &mut Vec<HitLine>) {
    let hits = placed
        .get(row)
        .and_then(|entry| inside.hits_in(entry))
        .map_or(0, |hits| hits.len());
    let shown = if placed.get(row).is_some_and(|entry| inside.shows_every_hit(entry)) {
        hits
    } else {
        hits.min(HITS_SHOWN)
    };
    let row_number = u32::try_from(row).unwrap_or(u32::MAX);
    for hit in 0..shown {
        lines.push(HIT_BASE - i32::try_from(hit_lines.len()).unwrap_or(0));
        hit_lines.push(HitLine {
            row: row_number,
            hit: u32::try_from(hit).unwrap_or(0),
            more: 0,
        });
    }
    if hits > shown {
        lines.push(HIT_BASE - i32::try_from(hit_lines.len()).unwrap_or(0));
        hit_lines.push(HitLine {
            row: row_number,
            hit: u32::try_from(shown).unwrap_or(0),
            more: u32::try_from(hits - shown).unwrap_or(u32::MAX),
        });
    }
}

#[cfg(test)]
mod tests;
