//! Group by: the groups a folder's items fall into, and their headers, as File Explorer's Group by shows them:
//! headers over the rows.
//!
//! The group labels are plain English here. The UI layer translates them when it draws the header.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use chrono::{Datelike, Days, Local, NaiveDate, TimeZone};

use crate::entries::{FileEntry, FoldersAt, MarkReads};
use crate::file_types::{TYPE_GROUPS, kind_of, type_label};
use crate::marks::{Marks, shown};

/// What a folder's (or a search's) items are grouped by, as File Explorer's Group by: headers over the rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupBy {
    /// No headers.
    None,
    /// By the disk-usage map's color groups, with the folders before them, or after them where files come first.
    Kind,
    /// By how long ago the item was modified.
    Date,
    /// By size band, with folders by their calculated size when it is known.
    Size,
    /// By the type name that the Type column shows.
    Type,
    /// By label, in the labels' order, *No label* last. One nameless group until the rows' marks
    /// are handed in (`group_order_marked`).
    Label,
    /// By tags: a group for each set of them that items have, such as *config · rust*, by name, *No tags* last. One nameless
    /// group until the marks are handed in, as for the labels.
    Tags,
}

impl GroupBy {
    /// Whether the groups are made from the marks of the items.
    #[must_use]
    pub const fn reads_marks(self) -> bool {
        matches!(self, Self::Label | Self::Tags)
    }
}

/// One choice of the Group by menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupByOption {
    /// The grouping the choice applies.
    pub by: GroupBy,
    /// The choice's name in English, which the window translates.
    pub label: &'static str,
}

/// The Group by menu's choices, in order.
pub const GROUP_BYS: [GroupByOption; 7] = [
    GroupByOption {
        by: GroupBy::None,
        label: crate::english!("Nothing"),
    },
    GroupByOption {
        by: GroupBy::Kind,
        label: crate::english!("Kind"),
    },
    GroupByOption {
        by: GroupBy::Date,
        label: crate::english!("Date modified"),
    },
    GroupByOption {
        by: GroupBy::Size,
        label: crate::english!("Size"),
    },
    GroupByOption {
        by: GroupBy::Type,
        label: crate::english!("Type"),
    },
    GroupByOption {
        by: GroupBy::Label,
        label: crate::english!("Label"),
    },
    GroupByOption {
        by: GroupBy::Tags,
        label: crate::english!("Tags"),
    },
];

/// A group's place among the others and its header.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// The group's place among the others, lowest first.
    pub rank: i64,
    /// The header text. Fixed English text is translated when it is shown.
    pub label: Cow<'static, str>,
}

fn group(rank: i64, label: &'static str) -> Group {
    Group {
        rank,
        label: Cow::Borrowed(label),
    }
}

impl Group {
    /// Its header as the interface says it: a fixed name ("Today", "Folders") in the interface's language, a
    /// name made from the files (a type, a label's own name) as it is.
    fn said(&self) -> String {
        match &self.label {
            Cow::Borrowed(fixed) => crate::i18n::translate(crate::i18n::current(), fixed).to_string(),
            Cow::Owned(made) => made.clone(),
        }
    }
}

/// The Kind groups in the order the disk-usage map lists them.
fn kind_order() -> [&'static str; 12] {
    let g = &TYPE_GROUPS;
    [
        g.images.name,
        g.video.name,
        g.audio.name,
        g.archives.name,
        g.documents.name,
        g.code.name,
        g.programs.name,
        g.system.name,
        g.disks.name,
        g.data.name,
        g.fonts.name,
        g.other.name,
    ]
}

/// A folder's size for Size grouping: `None` when it isn't known (yet).
pub type SizeOf<'a> = dyn Fn(&FileEntry) -> Option<u64> + 'a;

/// Local midnight of a day, in ms (a midnight that doesn't exist that day, as in a DST gap, becomes 1 am, as
/// JavaScript's Date does).
fn local_midnight(year: i32, month: u32, day: u32) -> Option<i64> {
    let at = |hour| Local.with_ymd_and_hms(year, month, day, hour, 0, 0);
    let time = at(0).earliest().or_else(|| at(1).earliest())?;
    Some(time.timestamp_millis())
}

/// Local midnight of `date`, as `local_midnight` gives it.
fn midnight_of(date: NaiveDate) -> Option<i64> {
    local_midnight(date.year(), date.month(), date.day())
}

/// The edges of the date groups for a "now": made once per grouping, not once per row. Each edge is a local
/// midnight found in the calendar, so a daylight-saving day, 23 or 25 hours long, does not shift them.
struct DateBounds {
    start: i64,
    tomorrow: i64,
    yesterday: i64,
    week_start: i64,
    last_week_start: i64,
    month_start: i64,
    last_month: i64,
    year_start: i64,
    year: i32,
}

impl DateBounds {
    fn new(now: i64) -> Option<DateBounds> {
        let today = Local.timestamp_millis_opt(now).earliest()?;
        let date = today.date_naive();
        let (year, month, day) = (today.year(), today.month(), today.day());
        let start = local_midnight(year, month, day)?;
        // Monday starts the week; `num_days_from_sunday` is JavaScript's getDay().
        let monday = date.checked_sub_days(Days::new(u64::from((today.weekday().num_days_from_sunday() + 6) % 7)))?;
        let (last_year, last) = if month == 1 { (year - 1, 12) } else { (year, month - 1) };
        Some(DateBounds {
            start,
            tomorrow: midnight_of(date.succ_opt()?)?,
            yesterday: midnight_of(date.pred_opt()?)?,
            week_start: midnight_of(monday)?,
            last_week_start: midnight_of(monday.checked_sub_days(Days::new(7))?)?,
            month_start: local_midnight(year, month, 1)?,
            last_month: local_midnight(last_year, last, 1)?,
            year_start: local_midnight(year, 1, 1)?,
            year,
        })
    }

    fn group(&self, t: i64) -> Group {
        if t >= self.tomorrow {
            return group(0, crate::english!("Later"));
        }
        if t >= self.start {
            return group(1, crate::english!("Today"));
        }
        if t >= self.yesterday {
            return group(2, crate::english!("Yesterday"));
        }
        if t >= self.week_start {
            return group(3, crate::english!("Earlier this week"));
        }
        if t >= self.last_week_start {
            return group(4, crate::english!("Last week"));
        }
        if t >= self.month_start {
            return group(5, crate::english!("Earlier this month"));
        }
        if t >= self.last_month {
            return group(6, crate::english!("Last month"));
        }
        if t >= self.year_start {
            return group(7, crate::english!("Earlier this year"));
        }
        // A time chrono can't place is "Unknown".
        let Some(year) = Local.timestamp_millis_opt(t).earliest().map(|d| d.year()) else {
            return group(99, crate::english!("Unknown"));
        };
        Group {
            rank: 8 + i64::from(self.year) - i64::from(year),
            label: Cow::Owned(year.to_string()),
        }
    }
}

/// The group of the folders, in a grouping that has one for them: before the others, or after them where files come
/// first.
fn folders_group(folders_at: FoldersAt) -> Group {
    let rank = if folders_at == FoldersAt::Last { i64::MAX } else { -1 };
    group(rank, crate::english!("Folders"))
}

fn size_group(size: u64) -> Group {
    if size == 0 {
        group(0, crate::english!("Empty"))
    } else if size < 16 << 10 {
        group(1, crate::english!("Tiny (under 16 KB)"))
    } else if size < 1 << 20 {
        group(2, crate::english!("Small (16 KB to 1 MB)"))
    } else if size < 128 << 20 {
        group(3, crate::english!("Medium (1 to 128 MB)"))
    } else if size < 1 << 30 {
        group(4, crate::english!("Large (128 MB to 1 GB)"))
    } else {
        group(5, crate::english!("Huge (over 1 GB)"))
    }
}

fn group_in(
    entry: &FileEntry,
    by: GroupBy,
    folders_at: FoldersAt,
    bounds: Option<&DateBounds>,
    size_of: Option<&SizeOf<'_>>,
    marks: Option<MarkReads<'_, '_>>,
) -> Group {
    match by {
        GroupBy::Kind => {
            if entry.dir {
                return folders_group(folders_at);
            }
            let name = kind_of(entry).group.name;
            let rank = kind_order()
                .iter()
                .position(|n| *n == name)
                .map_or(-1, |i| i64::try_from(i).unwrap_or(i64::MAX));
            group(rank, name)
        }
        GroupBy::Type => {
            if entry.dir {
                folders_group(folders_at)
            } else {
                Group {
                    rank: 0,
                    label: Cow::Owned(type_label(entry)),
                }
            }
        }
        GroupBy::Date => {
            if entry.modified == 0 {
                return group(99, crate::english!("Unknown"));
            }
            match bounds {
                Some(b) => b.group(entry.modified),
                None => group(99, crate::english!("Unknown")),
            }
        }
        GroupBy::Size => {
            // A folder's size is unknown (`None`) until it has been measured.
            let size = if entry.dir {
                match size_of.and_then(|f| f(entry)) {
                    Some(size) => size,
                    None => return folders_group(folders_at),
                }
            } else {
                entry.size
            };
            size_group(size)
        }
        // Without the marks, a label is one nameless group, as None is.
        GroupBy::Label if marks.is_some() => {
            let Some(m) = marks else { return group(0, "") };
            let none = Marks::default();
            let s = shown(m.labels, (m.of)(entry).unwrap_or(&none));
            match (s.label, s.place) {
                (Some(name), Some(at)) => Group {
                    rank: i64::try_from(at).unwrap_or(i64::MAX - 2),
                    label: Cow::Owned(name),
                },
                (Some(name), None) => Group {
                    rank: i64::try_from(m.labels.len()).unwrap_or(i64::MAX - 2),
                    label: Cow::Owned(name),
                },
                _ => Group {
                    rank: i64::try_from(m.labels.len()).map_or(i64::MAX, |n| n + 1),
                    label: Cow::Borrowed("No label"),
                },
            }
        }
        GroupBy::Tags if marks.is_some() => marks.map_or_else(|| group(0, ""), |m| tags_group(entry, m)),
        GroupBy::None | GroupBy::Label | GroupBy::Tags => group(0, ""),
    }
}

/// The group `entry` falls in. `now` is when the grouping is made (Unix ms, for dates), `size_of` a folder's size.
#[must_use]
#[cfg(test)]
pub fn group_of(entry: &FileEntry, by: GroupBy, now: i64, size_of: Option<&SizeOf<'_>>) -> Group {
    let bounds = if by == GroupBy::Date {
        DateBounds::new(now)
    } else {
        None
    };
    group_in(entry, by, FoldersAt::First, bounds.as_ref(), size_of, None)
}

/// A header: its label, how many items it has and their size, where its first row is, and its own place in the list.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupHeader {
    /// The header text, in the interface's language.
    pub label: String,
    /// The header text in English, or as the files have it: what the group is told from the others by, whatever the
    /// interface speaks. Empty for a group without a name, which doesn't fold.
    pub key: String,
    /// The number of items in the group.
    pub count: usize,
    /// Their total size in bytes.
    pub size: u64,
    /// Index into `Grouped::rows` of the group's first row.
    pub first: usize,
    /// The header's own line in the list.
    pub line: usize,
    /// The group's rows aren't shown, only its header.
    pub folded: bool,
}

/// The groups that are folded, by [`GroupHeader::key`].
pub type Folds = Arc<BTreeSet<String>>;

/// Folds the groups in `folds` and unfolds the others, and lays the list out again: its lines, and each row's line, by
/// its place, as in [`GroupedOrder`]. The rows of a folded group stay where they are among the rows and have no line of
/// their own: theirs is the header's. `headers` follow one another and have `row_count` rows together.
pub fn lay_lines(headers: &mut [GroupHeader], folds: &BTreeSet<String>, row_count: usize) -> (Vec<i32>, Vec<i32>) {
    let mut lines: Vec<i32> = Vec::with_capacity(row_count + headers.len());
    let mut line_of: Vec<i32> = Vec::with_capacity(row_count);
    for (at, header) in headers.iter_mut().enumerate() {
        header.line = lines.len();
        header.folded = !header.key.is_empty() && folds.contains(&header.key);
        lines.push(-1 - line_number(at));
        let rows = header.first..header.first + header.count;
        if header.folded {
            line_of.resize(line_of.len() + header.count, line_number(header.line));
        } else {
            for row in rows {
                line_of.push(line_number(lines.len()));
                lines.push(line_number(row));
            }
        }
    }
    (lines, line_of)
}

/// Rows grouped: the rows, ordered group by group (each group keeping its order), and the headers.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grouped {
    /// The rows, ordered group by group.
    pub rows: Vec<FileEntry>,
    /// The group headers, in order.
    pub headers: Vec<GroupHeader>,
    /// Each list line: a row's index, or (as -1 - i) header i.
    pub lines: Vec<i32>,
    /// Each row's line.
    pub line_of: Vec<i32>,
}

/// JavaScript's `<` on strings compares UTF-16 code units, which differs from Rust's order for characters
/// beyond the Basic Multilingual Plane.
fn js_label_order(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

fn line_number(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// `rows` (sorted) grouped `by`: group order first, the sort within each.
///
/// The `rows` are copies of the caller's entries. The list itself uses [`group_order_marked`], which copies nothing.
#[must_use]
#[cfg(test)]
pub fn group_rows(rows: &[FileEntry], by: GroupBy, now: i64, size_of: Option<&SizeOf<'_>>) -> Grouped {
    let GroupedOrder {
        order,
        headers,
        lines,
        line_of,
    } = group_order_marked(rows, by, FoldersAt::First, now, size_of, None);
    Grouped {
        rows: order.iter().filter_map(|&at| rows.get(at).cloned()).collect(),
        headers,
        lines,
        line_of,
    }
}

/// Rows grouped as an order. `order` holds indexes into the rows, so a list of thousands is grouped without
/// copying an entry.
#[derive(Debug)]
pub struct GroupedOrder {
    /// The rows' indexes, ordered group by group.
    pub order: Vec<usize>,
    /// The group headers, in order.
    pub headers: Vec<GroupHeader>,
    /// Each list line: a row's place in `order`, or (as -1 - i) header i.
    pub lines: Vec<i32>,
    /// Each row's line, by its place in `order`.
    pub line_of: Vec<i32>,
}

/// The rows of one group, as their indexes and their total size.
struct Bucket {
    group: Group,
    indices: Vec<usize>,
    size: u64,
}

/// What `group_order_marked` keeps between rows, so each label is made once.
#[derive(Default)]
struct GroupLabels<'a> {
    /// Type labels by extension: 100k `.jpg` rows format their label once.
    types: HashMap<&'a str, Cow<'static, str>>,
    /// Prior-year labels: older-year dates don't reallocate `year.to_string()` per row.
    years: HashMap<i32, Cow<'static, str>>,
}

/// One group holding every row, in order: the list when nothing is grouped.
fn ungrouped_order<E: std::borrow::Borrow<FileEntry>>(rows: &[E], size_of: Option<&SizeOf<'_>>) -> GroupedOrder {
    if rows.is_empty() {
        return GroupedOrder {
            order: Vec::new(),
            headers: Vec::new(),
            lines: Vec::new(),
            line_of: Vec::new(),
        };
    }
    let mut total_size = 0u64;
    for entry in rows {
        let entry = entry.borrow();
        total_size += if entry.dir {
            size_of.and_then(|f| f(entry)).unwrap_or(0)
        } else {
            entry.size
        };
    }
    let mut headers = vec![GroupHeader {
        count: rows.len(),
        size: total_size,
        ..GroupHeader::default()
    }];
    let (lines, line_of) = lay_lines(&mut headers, &BTreeSet::new(), rows.len());
    GroupedOrder {
        order: (0..rows.len()).collect(),
        headers,
        lines,
        line_of,
    }
}

/// A file's group by its type, through the labels already made.
fn type_group<'a>(entry: &'a FileEntry, labels: &mut GroupLabels<'a>) -> Group {
    // Without an extension the label depends on the whole name (".env", "LICENSE"), so the name is the key.
    let ext = entry.ext();
    let key = if ext.is_empty() { entry.lower.as_str() } else { ext };
    let label = if let Some(cached) = labels.types.get(key) {
        cached.clone()
    } else {
        let made: Cow<'static, str> = Cow::Owned(type_label(entry));
        labels.types.insert(key, made.clone());
        made
    };
    Group { rank: 0, label }
}

/// An entry's group by its label: labels in the order the user keeps them, then those not kept, then none.
fn label_group(entry: &FileEntry, marks: MarkReads<'_, '_>) -> Group {
    let none = Marks::default();
    let (label, place) = crate::marks::shown_label(marks.labels, (marks.of)(entry).unwrap_or(&none));
    match (label, place) {
        (Some(name), Some(at)) => Group {
            rank: i64::try_from(at).unwrap_or(i64::MAX - 2),
            label: Cow::Owned(name.to_owned()),
        },
        (Some(name), None) => Group {
            rank: i64::try_from(marks.labels.len()).unwrap_or(i64::MAX - 2),
            label: Cow::Owned(name.to_owned()),
        },
        _ => Group {
            rank: i64::try_from(marks.labels.len()).map_or(i64::MAX, |n| n + 1),
            label: Cow::Borrowed("No label"),
        },
    }
}

/// An entry's group by its tags: that of all items with just these, as `config · rust`. An item in the group of each of its
/// tags would be several rows, and whatever takes the rows would take it several times.
fn tags_group(entry: &FileEntry, marks: MarkReads<'_, '_>) -> Group {
    let mut tags = (marks.of)(entry).map_or_else(Vec::new, |of| shown(marks.labels, of).tags);
    if tags.is_empty() {
        return group(1, crate::english!("No tags"));
    }
    // Whichever was put on first.
    tags.sort_by_cached_key(|tag| tag.to_lowercase());
    Group {
        rank: 0,
        label: Cow::Owned(tags.join(" · ")),
    }
}

/// An entry's group by its modified time, with a group per year before this one.
fn date_group(entry: &FileEntry, bounds: Option<&DateBounds>, labels: &mut GroupLabels<'_>) -> Group {
    let unknown = || group(99, crate::english!("Unknown"));
    if entry.modified == 0 {
        return unknown();
    }
    let Some(b) = bounds else {
        return unknown();
    };
    // Before the oldest special window (in January it reaches back into December) a row is only a year,
    // and the cached year label stands in for what `DateBounds` would say.
    if entry.modified >= b.last_month.min(b.year_start) {
        return b.group(entry.modified);
    }
    let Some(year) = Local.timestamp_millis_opt(entry.modified).earliest().map(|d| d.year()) else {
        return unknown();
    };
    let label = labels
        .years
        .entry(year)
        .or_insert_with(|| Cow::Owned(year.to_string()))
        .clone();
    Group {
        rank: 8 + i64::from(b.year) - i64::from(year),
        label,
    }
}

/// The buckets in group order, with the headers and lines of the list they make.
fn order_buckets(mut buckets: Vec<Bucket>, row_count: usize) -> GroupedOrder {
    buckets.sort_by(|a, b| {
        a.group
            .rank
            .cmp(&b.group.rank)
            .then_with(|| js_label_order(&a.group.label, &b.group.label))
    });

    let mut order: Vec<usize> = Vec::with_capacity(row_count);
    let mut headers: Vec<GroupHeader> = Vec::with_capacity(buckets.len());

    for bucket in buckets {
        if headers.last().is_none_or(|header| header.key != bucket.group.label) {
            headers.push(GroupHeader {
                label: bucket.group.said(),
                key: bucket.group.label.into_owned(),
                first: order.len(),
                ..GroupHeader::default()
            });
        }
        if let Some(header) = headers.last_mut() {
            header.count += bucket.indices.len();
            header.size += bucket.size;
        }
        order.extend(bucket.indices);
    }
    let (lines, line_of) = lay_lines(&mut headers, &BTreeSet::new(), order.len());
    GroupedOrder {
        order,
        headers,
        lines,
        line_of,
    }
}

/// `rows` (sorted, entries or references to them) grouped `by`, as an order ([`GroupedOrder`]). `folders_at` is where
/// the rows have their folders, and so where a group of folders goes. `marks` gives each row's label and tags for
/// `GroupBy::Label` and `GroupBy::Tags`; without them the rows are one nameless group.
pub fn group_order_marked<E: std::borrow::Borrow<FileEntry>>(
    rows: &[E],
    by: GroupBy,
    folders_at: FoldersAt,
    now: i64,
    size_of: Option<&SizeOf<'_>>,
    marks: Option<MarkReads<'_, '_>>,
) -> GroupedOrder {
    // Fast path: ungrouped (or grouping by marks without them) keeps all rows in one bucket with no sort.
    if by == GroupBy::None || (by.reads_marks() && marks.is_none()) {
        return ungrouped_order(rows, size_of);
    }

    let bounds = if by == GroupBy::Date {
        DateBounds::new(now)
    } else {
        None
    };

    // Single-pass O(N) bucketing preserves intra-group order without sorting all N rows; only the K
    // unique group headers are sorted afterwards (O(K log K)).
    let mut buckets: Vec<Bucket> = Vec::new();
    let mut by_key: HashMap<(i64, Cow<'static, str>), usize> = HashMap::new();
    let mut labels = GroupLabels::default();

    for (i, raw) in rows.iter().enumerate() {
        let entry = raw.borrow();
        let mut computed_dir_size: Option<Option<u64>> = None;
        let grp = match (by, marks) {
            (GroupBy::Type, _) if !entry.dir => type_group(entry, &mut labels),
            (GroupBy::Size, _) if entry.dir => {
                let measured = size_of.and_then(|f| f(entry));
                computed_dir_size = Some(measured);
                match measured {
                    Some(sz) => size_group(sz),
                    None => folders_group(folders_at),
                }
            }
            (GroupBy::Label, Some(m)) => label_group(entry, m),
            (GroupBy::Tags, Some(m)) => tags_group(entry, m),
            (GroupBy::Date, _) => date_group(entry, bounds.as_ref(), &mut labels),
            _ => group_in(entry, by, folders_at, bounds.as_ref(), size_of, marks),
        };
        let entry_size = if entry.dir {
            match computed_dir_size {
                Some(measured) => measured.unwrap_or(0),
                None => size_of.and_then(|f| f(entry)).unwrap_or(0),
            }
        } else {
            entry.size
        };
        let bucket_idx = if let Some(&idx) = by_key.get(&(grp.rank, grp.label.clone())) {
            idx
        } else {
            let idx = buckets.len();
            by_key.insert((grp.rank, grp.label.clone()), idx);
            buckets.push(Bucket {
                group: grp,
                indices: Vec::new(),
                size: 0,
            });
            idx
        };
        let bucket = &mut buckets[bucket_idx];
        bucket.indices.push(i);
        bucket.size += entry_size;
    }

    order_buckets(buckets, rows.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entries::{RawEntry, with_details};

    const HOUR: i64 = 3_600_000;
    const DAY: i64 = 86_400_000;

    /// A file (or a folder, with a trailing `/`) with a modified time.
    fn entry(name: &str, modified: i64) -> FileEntry {
        let (name, dir) = name.strip_suffix('/').map_or((name, false), |n| (n, true));
        with_details(
            RawEntry {
                name: name.into(),
                dir,
                modified,
                ..RawEntry::default()
            },
            "C:\\x",
        )
    }

    fn sized(name: &str, size: u64) -> FileEntry {
        let mut e = entry(name, 1);
        e.size = size;
        e
    }

    /// Local time, like `new Date(y, m - 1, d, h, min)`.
    fn local_ms(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        Local
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .earliest()
            .map_or(0, |t| t.timestamp_millis())
    }

    /// A Wednesday.
    fn now() -> i64 {
        local_ms(2026, 11, 11, 15, 0)
    }

    fn label(e: &FileEntry, by: GroupBy) -> String {
        group_of(e, by, now(), None).label.into_owned()
    }

    /// The first local day in the years scanned whose length in ms satisfies `want`, as its first moment and
    /// the first moment of the next day. None when this PC's zone has no such day (a zone without daylight
    /// saving has only 24-hour days).
    fn a_day_where(want: impl Fn(NaiveDate, i64) -> bool) -> Option<(i64, i64)> {
        for year in 2000..=2030 {
            for month in 1..=12 {
                for day in 1..=28 {
                    let Some(date) = NaiveDate::from_ymd_opt(year, month, day) else {
                        continue;
                    };
                    let (Some(start), Some(next)) = (midnight_of(date), date.succ_opt().and_then(midnight_of)) else {
                        continue;
                    };
                    if want(date, next - start) {
                        return Some((start, next));
                    }
                }
            }
        }
        None
    }

    #[test]
    fn date_groups_end_today_at_the_next_midnight() {
        let Some((start, next)) = a_day_where(|_, length| length != DAY) else {
            return;
        };
        let bounds = DateBounds::new(start + HOUR).expect("a local date");
        let hours = (next - start) / HOUR;
        // Half an hour before the next midnight is still today, though on a 25-hour day it is over 24 hours
        // after this one began.
        let late = next - 1_800_000;
        assert_eq!(bounds.group(late).label.as_ref(), "Today", "late on a {hours}-hour day");
        // Half an hour after it is not today, though on a 23-hour day it is under 24 hours after this one began.
        let early = next + 1_800_000;
        assert_ne!(
            bounds.group(early).label.as_ref(),
            "Today",
            "early after a {hours}-hour day"
        );
    }

    #[test]
    fn the_week_starts_at_mondays_midnight_across_a_spring_forward() {
        // A spring-forward day with two days of its week on either side: counting the days back from
        // tomorrow as 24 hours each lands an hour before Monday's midnight, and Monday is too far back to
        // be yesterday.
        let midweek = |date: NaiveDate, length: i64| {
            length < DAY
                && matches!(
                    date.weekday(),
                    chrono::Weekday::Tue
                        | chrono::Weekday::Wed
                        | chrono::Weekday::Thu
                        | chrono::Weekday::Fri
                        | chrono::Weekday::Sat
                )
        };
        let Some((_, next)) = a_day_where(midweek) else {
            return;
        };
        let now = next + 12 * HOUR;
        let bounds = DateBounds::new(now).expect("a local date");
        let today = Local.timestamp_millis_opt(now).earliest().expect("a local date");
        let monday = today
            .date_naive()
            .checked_sub_days(Days::new(u64::from((today.weekday().num_days_from_sunday() + 6) % 7)))
            .expect("a date");
        let midnight = midnight_of(monday).expect("Monday has a midnight");
        // Half an hour before Monday is in the week before, though on a spring-forward week it is under
        // seven 24-hour days before today.
        assert_eq!(bounds.group(midnight - 1_800_000).label.as_ref(), "Last week");
    }

    #[test]
    fn the_order_over_references_is_the_grouping_of_the_entries() {
        let now = now();
        let rows = vec![
            entry("old.txt", now - 400 * DAY),
            entry("today.png", now - HOUR),
            entry("docs/", now - DAY),
            entry("b.png", now - 2 * HOUR),
        ];
        let refs: Vec<&FileEntry> = rows.iter().collect();
        for by in [GroupBy::Date, GroupBy::Kind, GroupBy::Type, GroupBy::None] {
            let copied = group_rows(&rows, by, now, None);
            let ordered = group_order_marked(&refs, by, FoldersAt::First, now, None, None);
            let names: Vec<&str> = ordered.order.iter().map(|&at| rows[at].name.as_str()).collect();
            let copied_names: Vec<&str> = copied.rows.iter().map(|r| r.name.as_str()).collect();
            assert_eq!(names, copied_names, "{by:?}");
            assert_eq!(
                (ordered.lines, ordered.line_of),
                (copied.lines, copied.line_of),
                "{by:?}"
            );
            assert_eq!(ordered.headers.len(), copied.headers.len(), "{by:?}");
        }
    }

    #[test]
    fn group_by_rows_ordered_group_by_group_with_a_header_line_over_each() {
        let day = DAY;
        let now = now();
        let rows = vec![
            entry("old.txt", now - 400 * day),
            entry("today.png", now - HOUR),
            entry("docs/", now - day),
            entry("b.png", now - 2 * HOUR),
        ];
        let by_date = group_rows(&rows, GroupBy::Date, now, None);
        let headers: Vec<(&str, usize)> = by_date.headers.iter().map(|h| (h.label.as_str(), h.count)).collect();
        assert_eq!(headers, vec![("Today", 2), ("Yesterday", 1), ("2025", 1)]);
        let names: Vec<&str> = by_date.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["today.png", "b.png", "docs", "old.txt"]);
        // Lines: header, row, row, header, row, header, row; each row has its own line.
        assert_eq!(by_date.lines, vec![-1, 0, 1, -2, 2, -3, 3]);
        assert_eq!(by_date.line_of, vec![1, 2, 4, 6]);
        let by_kind = group_rows(&rows, GroupBy::Kind, now, None);
        assert_eq!(by_kind.headers[0].label, "Folders");
        assert_eq!(label(&sized("big.iso", 1 << 31), GroupBy::Size), "Huge (over 1 GB)");
    }

    #[test]
    fn headers_know_their_first_row_count_and_size() {
        let rows = vec![sized("a.png", 100), sized("b.txt", 50), sized("c.png", 7)];
        let g = group_rows(&rows, GroupBy::Kind, now(), None);
        let summary: Vec<(&str, usize, u64, usize)> = g
            .headers
            .iter()
            .map(|h| (h.label.as_str(), h.count, h.size, h.first))
            .collect();
        assert_eq!(summary, vec![("Images", 2, 107, 0), ("Code and text", 1, 50, 2)]);
        assert_eq!(g.lines, vec![-1, 0, 1, -2, 2]);
    }

    #[test]
    fn group_by_none_keeps_one_nameless_group_in_order() {
        let rows = vec![entry("b", 1), entry("a", 1)];
        let g = group_rows(&rows, GroupBy::None, now(), None);
        assert_eq!(g.headers.len(), 1);
        assert_eq!(g.headers[0].label, "");
        assert_eq!(g.rows[0].name, "b");
        assert_eq!(group_rows(&[], GroupBy::Date, now(), None).lines, Vec::<i32>::new());
    }

    #[test]
    fn the_menu_lists_every_choice() {
        let labels: Vec<&str> = GROUP_BYS.iter().map(|g| g.label).collect();
        assert_eq!(
            labels,
            vec!["Nothing", "Kind", "Date modified", "Size", "Type", "Label", "Tags"]
        );
        assert_eq!(GROUP_BYS[0].by, GroupBy::None);
        assert_eq!(GROUP_BYS[6].by, GroupBy::Tags);
    }

    #[test]
    fn kind_puts_folders_first_then_the_disk_map_order() {
        let g = group_of(&entry("docs/", 1), GroupBy::Kind, now(), None);
        assert_eq!((g.rank, g.label.as_ref()), (-1, "Folders"));
        let g = group_of(&entry("a.png", 1), GroupBy::Kind, now(), None);
        assert_eq!((g.rank, g.label.as_ref()), (0, "Images"));
        let g = group_of(&entry("a.mp3", 1), GroupBy::Kind, now(), None);
        assert_eq!((g.rank, g.label.as_ref()), (2, "Audio"));
        let g = group_of(&entry("a.zzzz", 1), GroupBy::Kind, now(), None);
        assert_eq!((g.rank, g.label.as_ref()), (11, "Other files"));
    }

    #[test]
    fn type_groups_by_the_type_column_text() {
        let g = group_of(&entry("docs/", 1), GroupBy::Type, now(), None);
        assert_eq!((g.rank, g.label.as_ref()), (-1, "Folders"));
        let e = entry("a.png", 1);
        let g = group_of(&e, GroupBy::Type, now(), None);
        assert_eq!((g.rank, g.label.into_owned()), (0, type_label(&e)));
        // Different types sort by their labels.
        let rows = vec![entry("z.zzzz", 1), entry("a.png", 1), entry("d/", 1)];
        let sorted = group_rows(&rows, GroupBy::Type, now(), None);
        assert_eq!(sorted.headers[0].label, "Folders");
        assert_eq!(sorted.rows[0].name, "d");
        assert_eq!(sorted.headers.len(), 3);
    }

    #[test]
    fn date_groups_are_judged_against_today() {
        let at = |y, m, d, h| entry("f", local_ms(y, m, d, h, 0));
        let check = |e: &FileEntry, rank: i64, name: &str| {
            let g = group_of(e, GroupBy::Date, now(), None);
            assert_eq!((g.rank, g.label.as_ref()), (rank, name));
        };
        // Wednesday 11 November 2026; the week starts on Monday the 9th.
        check(&at(2026, 11, 12, 9), 0, "Later");
        check(&at(2026, 11, 11, 0), 1, "Today");
        check(&at(2026, 11, 10, 12), 2, "Yesterday");
        check(&at(2026, 11, 9, 10), 3, "Earlier this week");
        check(&at(2026, 11, 5, 10), 4, "Last week");
        check(&at(2026, 11, 2, 0), 4, "Last week");
        check(&at(2026, 11, 1, 10), 5, "Earlier this month");
        check(&at(2026, 10, 20, 10), 6, "Last month");
        check(&at(2026, 3, 3, 10), 7, "Earlier this year");
        check(&at(2025, 12, 31, 10), 9, "2025");
        check(&at(2024, 6, 1, 10), 10, "2024");
        check(&entry("nodate", 0), 99, "Unknown");
    }

    #[test]
    fn date_groups_in_january_look_back_to_december_as_last_month() {
        let now = local_ms(2026, 1, 14, 12, 0); // a Wednesday
        // Through the list's own path, not only the test-only group_of.
        let rows = vec![
            entry("jan.txt", local_ms(2026, 1, 5, 9, 0)),
            entry("dec.txt", local_ms(2025, 12, 20, 9, 0)),
        ];
        let g = group_order_marked(&rows, GroupBy::Date, FoldersAt::First, now, None, None);
        let headers: Vec<&str> = g.headers.iter().map(|h| h.label.as_str()).collect();
        assert_eq!(headers, ["Last week", "Last month"]);
        let g = group_of(&entry("f", local_ms(2025, 11, 20, 9, 0)), GroupBy::Date, now, None);
        assert_eq!((g.rank, g.label.as_ref()), (9, "2025"));
    }

    #[test]
    fn date_groups_order_newest_first() {
        let rows = vec![
            entry("y2024", local_ms(2024, 5, 5, 9, 0)),
            entry("later", local_ms(2026, 12, 1, 9, 0)),
            entry("month", local_ms(2026, 11, 1, 9, 0)),
            entry("today", local_ms(2026, 11, 11, 9, 0)),
        ];
        let g = group_rows(&rows, GroupBy::Date, now(), None);
        let labels: Vec<&str> = g.headers.iter().map(|h| h.label.as_str()).collect();
        assert_eq!(labels, vec!["Later", "Today", "Earlier this month", "2024"]);
    }

    #[test]
    fn size_groups_split_at_the_documented_edges() {
        let size = |n: u64| label(&sized("f", n), GroupBy::Size);
        assert_eq!(size(0), "Empty");
        assert_eq!(size(1), "Tiny (under 16 KB)");
        assert_eq!(size((16 << 10) - 1), "Tiny (under 16 KB)");
        assert_eq!(size(16 << 10), "Small (16 KB to 1 MB)");
        assert_eq!(size((1 << 20) - 1), "Small (16 KB to 1 MB)");
        assert_eq!(size(1 << 20), "Medium (1 to 128 MB)");
        assert_eq!(size((128 << 20) - 1), "Medium (1 to 128 MB)");
        assert_eq!(size(128 << 20), "Large (128 MB to 1 GB)");
        assert_eq!(size((1 << 30) - 1), "Large (128 MB to 1 GB)");
        assert_eq!(size(1 << 30), "Huge (over 1 GB)");
        let g = group_of(&sized("f", 5 << 20), GroupBy::Size, now(), None);
        assert_eq!(g.rank, 3);
    }

    #[test]
    fn size_groups_use_the_measured_size_of_folders() {
        let folder = entry("docs/", 1);
        // Not measured (no sizes, or none for this folder): the Folders group.
        let g = group_of(&folder, GroupBy::Size, now(), None);
        assert_eq!((g.rank, g.label.as_ref()), (-1, "Folders"));
        let unknown: &SizeOf<'_> = &|_| None;
        let g = group_of(&folder, GroupBy::Size, now(), Some(unknown));
        assert_eq!((g.rank, g.label.as_ref()), (-1, "Folders"));
        // Measured: grouped like a file, an empty one included.
        let big: &SizeOf<'_> = &|_| Some(200 << 20);
        let g = group_of(&folder, GroupBy::Size, now(), Some(big));
        assert_eq!((g.rank, g.label.as_ref()), (4, "Large (128 MB to 1 GB)"));
        let zero: &SizeOf<'_> = &|_| Some(0);
        assert_eq!(group_of(&folder, GroupBy::Size, now(), Some(zero)).label, "Empty");
    }

    #[test]
    fn headers_add_up_folder_sizes_and_count_unmeasured_ones_as_nothing() {
        let rows = vec![entry("a/", 1), entry("b/", 1), sized("f.txt", 10)];
        let sizes: &SizeOf<'_> = &|e| (e.name == "a").then_some(1000);
        let g = group_rows(&rows, GroupBy::Size, now(), Some(sizes));
        let summary: Vec<(&str, usize, u64)> = g.headers.iter().map(|h| (h.label.as_str(), h.count, h.size)).collect();
        // "b" has no size yet, so it stays under Folders and adds 0; "a" (1000 bytes) is Tiny, like the file.
        assert_eq!(summary, vec![("Folders", 1, 0), ("Tiny (under 16 KB)", 2, 1010)]);
    }

    #[test]
    fn the_folders_have_the_last_group_where_files_come_first() {
        let rows = [entry("a.txt", 1), entry("z.png", 1), entry("docs/", 1)];
        for by in [GroupBy::Kind, GroupBy::Type, GroupBy::Size] {
            let heads = |folders_at| {
                let g = group_order_marked(&rows, by, folders_at, now(), None, None);
                let at = g.headers.iter().position(|h| h.label == "Folders");
                (at, g.headers.len() - 1)
            };
            assert_eq!(heads(FoldersAt::First).0, Some(0), "{by:?}");
            assert_eq!(
                heads(FoldersAt::Among).0,
                Some(0),
                "{by:?}: a group can't be among the others"
            );
            let (at, last) = heads(FoldersAt::Last);
            assert_eq!(at, Some(last), "{by:?}");
        }
    }

    #[test]
    fn rows_keep_their_order_inside_a_group() {
        let rows = vec![
            entry("c.png", 1),
            entry("a.png", 1),
            entry("b.txt", 1),
            entry("b.png", 1),
        ];
        let g = group_rows(&rows, GroupBy::Kind, now(), None);
        let names: Vec<&str> = g.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["c.png", "a.png", "b.png", "b.txt"]);
    }

    #[test]
    fn labels_compare_like_javascript_strings() {
        // U+FF5E (a BMP character) is above U+D83D (an emoji's first UTF-16 unit); Rust's own order disagrees.
        assert_eq!(js_label_order("\u{FF5E}", "\u{1F600}"), Ordering::Greater);
        assert_eq!("\u{FF5E}".cmp("\u{1F600}"), Ordering::Less);
    }

    fn marked_rows(rows: &[(&str, Option<&str>)]) -> (Vec<FileEntry>, HashMap<String, Marks>) {
        let list = rows.iter().map(|(n, _)| entry(n, 1)).collect();
        let map = rows
            .iter()
            .filter_map(|(n, l)| {
                l.map(|l| {
                    (
                        n.to_string(),
                        Marks {
                            label: Some(l.to_string()),
                            ..Marks::default()
                        },
                    )
                })
            })
            .collect();
        (list, map)
    }

    #[test]
    fn grouping_by_label_goes_by_the_labels_order_then_unknown_ones_then_no_label() {
        let mut labels = crate::marks::default_labels();
        labels[0].name = "Important".into();
        labels[0].was = vec!["Red".into()];
        let (rows, map) = marked_rows(&[
            ("a", Some("Blue")),
            ("b", Some("Zeta")),
            ("c", Some("Red")),
            ("d", None),
            ("e", Some("Alpha")),
            ("f", Some("blue")),
            ("g", Some("Red")),
            ("unread", None),
        ]);
        let of = |e: &FileEntry| map.get(&e.name);
        let reads = MarkReads {
            of: &of,
            labels: &labels,
        };
        let g = group_order_marked(&rows, GroupBy::Label, FoldersAt::First, now(), None, Some(reads));
        let heads: Vec<(&str, usize)> = g.headers.iter().map(|h| (h.label.as_str(), h.count)).collect();
        assert_eq!(
            heads,
            [
                ("Important", 2),
                ("Blue", 2),
                ("Alpha", 1),
                ("Zeta", 1),
                ("No label", 2)
            ]
        );
        assert_eq!(g.order, [2, 6, 0, 5, 4, 1, 3, 7]);
    }

    /// [#230](https://github.com/shadijhade/glint/issues/230)
    #[test]
    fn grouping_by_tags_has_each_item_once_with_those_that_have_the_same_tags() {
        let labels = crate::marks::default_labels();
        let tagged: HashMap<&str, Marks> = [
            ("a", ["rust", "config"].as_slice()),
            ("b", &["Config"]),
            ("c", &["config", "rust"]),
            ("d", &["rust"]),
            // A color is the item's label, and no tag.
            ("f", &["Red"]),
            ("g", &["Red", "rust"]),
        ]
        .into_iter()
        .map(|(name, tags)| {
            let tags = tags.iter().map(ToString::to_string).collect();
            (
                name,
                Marks {
                    tags,
                    ..Marks::default()
                },
            )
        })
        .collect();
        let rows: Vec<FileEntry> = ["a", "b", "c", "d", "e", "f", "g"]
            .iter()
            .map(|name| entry(name, 1))
            .collect();
        let of = |e: &FileEntry| tagged.get(e.name.as_str());
        let reads = MarkReads {
            of: &of,
            labels: &labels,
        };
        let g = group_order_marked(&rows, GroupBy::Tags, FoldersAt::First, now(), None, Some(reads));
        let heads: Vec<(&str, usize)> = g.headers.iter().map(|h| (h.label.as_str(), h.count)).collect();
        assert_eq!(
            heads,
            [("Config", 1), ("config · rust", 2), ("rust", 2), ("No tags", 2)]
        );
        assert_eq!(g.order, [1, 0, 2, 3, 6, 4, 5]);
    }

    #[test]
    fn grouping_by_marks_without_them_is_one_nameless_group() {
        let rows = [entry("a", 1), entry("b", 1)];
        for by in [GroupBy::Label, GroupBy::Tags] {
            let g = group_order_marked(&rows, by, FoldersAt::First, now(), None, None);
            assert_eq!(g.headers.len(), 1);
            assert_eq!(g.headers[0].label, "");
        }
    }
}
