//! The filters of a query, which test items on more than their names.

use crate::marks::MarksFilter;
use crate::terms::fold_lower;

/// What a query asks of items besides their names: `ext:pdf` (or `ext:jpg;png`), `size:>10mb`
/// (`>`, `>=`, `<`, `<=` or exactly; b, kb, mb, gb, tb in 1024s, as Explorer counts), `dm:7d` (modified
/// in the last 7 days; h, d, w, y) or `dm:>1y` (before that), `file:` or `folder:`, the properties of photos,
/// videos and songs, and the marks. `parse` reads them from a query, and `Filters::default()` keeps everything.
/// Every term must hold, so `size:>1mb size:<5mb` is between the two and `file: folder:` keeps nothing, but each
/// `ext:` term adds extensions.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filters {
    /// Lowercase, without the dot.
    pub(crate) exts: Vec<String>,
    /// In bytes.
    pub(crate) size: Range,
    /// In whole seconds.
    pub(crate) age: Range,
    /// `file:`.
    pub(crate) only_files: bool,
    /// `folder:`.
    pub(crate) only_folders: bool,
    pub(crate) props: Vec<Prop>,
    pub(crate) marks: MarksFilter,
}

/// Whether an item is a file or a folder. `file:` keeps files only, and `folder:` folders only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A file.
    File,
    /// A folder.
    Folder,
}

impl Kind {
    /// `Folder` for a folder (`dir`), else `File`.
    #[must_use]
    pub const fn of_dir(dir: bool) -> Kind {
        if dir { Kind::Folder } else { Kind::File }
    }
}

/// An item as `Filters::accepts` tests it.
#[derive(Debug, Clone, Copy)]
pub struct Item<'a> {
    /// The name, in UTF-8 or the index's WTF-8.
    pub name: &'a [u8],
    /// The name in lower case, when the caller keeps one. `ext:` reads it instead of `name`.
    pub folded: Option<&'a [u8]>,
    /// A file or a folder.
    pub kind: Kind,
    /// The size in bytes: a file's own, or a folder's total where its source knows it.
    pub size: Option<u64>,
    /// How long ago the item was modified, in whole seconds; negative for a time after now. [`age_secs`] builds it.
    pub age_secs: i64,
}

/// The unit of the two times that [`age_secs`] takes one from the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeUnit {
    /// Milliseconds, as the window and archives keep Unix times.
    Millis,
    /// 100-nanosecond ticks, as a FILETIME counts them in the index.
    Ticks,
}

impl TimeUnit {
    /// How many of the unit make a second.
    const fn per_sec(self) -> i64 {
        match self {
            TimeUnit::Millis => 1_000,
            TimeUnit::Ticks => 10_000_000,
        }
    }
}

/// How long before `now` an item was `modified`, both in `unit`, in whole seconds as [`Item::age_secs`] holds it. The
/// difference saturates, so a time near either end of `i64` (a damaged record or header) is very old or very new
/// instead of wrapping around.
#[must_use]
pub const fn age_secs(now: i64, modified: i64, unit: TimeUnit) -> i64 {
    now.saturating_sub(modified) / unit.per_sec()
}

/// A property of a photo, video or song: `width:>1920` and `height:` in pixels, `duration:>5m` (seconds, or
/// s, m, h, or 1:30), `taken:2024` (also 2024-06, 2024-06-15, with `>` or `<`, or 7d and >1y as `dm:` takes),
/// and `camera:`, `artist:` and `album:` matching part of the text in any case.
#[derive(Debug, Clone, PartialEq)]
pub enum Prop {
    /// `width:`, in pixels.
    Width(Range),
    /// `height:`, in pixels.
    Height(Range),
    /// `duration:`, in seconds.
    Duration(Range),
    /// `taken:`, when a photo or video was taken.
    Taken(Taken),
    /// `camera:`, part of the camera's name.
    Camera(String),
    /// `artist:`, part of a song's artist.
    Artist(String),
    /// `album:`, part of a song's album.
    Album(String),
}

/// At least and at most, both included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Range {
    /// The smallest value in the range, if it has one.
    pub min: Option<u64>,
    /// The largest value in the range, if it has one.
    pub max: Option<u64>,
}

impl Range {
    /// Whether `n` is in the range.
    #[must_use]
    pub fn holds(&self, n: u64) -> bool {
        self.min.is_none_or(|min| n >= min) && self.max.is_none_or(|max| n <= max)
    }

    /// Whether a size that is known, `n`, is in the range. An item whose size is unknown passes no size
    /// filter, and every item when there is none.
    #[must_use]
    fn holds_known(&self, n: Option<u64>) -> bool {
        n.map_or_else(|| *self == Range::default(), |n| self.holds(n))
    }

    /// The numbers both ranges hold.
    pub(crate) fn and(self, other: Range) -> Range {
        Range {
            min: self.min.max(other.min),
            max: match (self.max, other.max) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            },
        }
    }

    /// Whether an age of `age_secs` whole seconds is in the range. A negative age, a time after now, is newer
    /// than any, so only a range without a lower bound holds it.
    #[must_use]
    pub fn holds_age(&self, age_secs: i64) -> bool {
        u64::try_from(age_secs).map_or_else(|_| self.min.is_none(), |age| self.holds(age))
    }
}

/// A day of the proleptic Gregorian calendar, which `taken:` compares from its local midnight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day {
    year: i32,
    month: u32,
    /// The day of the month, from 1.
    date: u32,
}

impl Day {
    /// Day `day` of `month` (1 to 12) in `year`, or `None` when that month has no such day.
    #[must_use]
    pub fn new(year: i32, month: u32, day: u32) -> Option<Day> {
        ((1..=12).contains(&month) && (1..=days_in(year, month)).contains(&day)).then_some(Day {
            year,
            month,
            date: day,
        })
    }

    /// The year, where 0 is 1 BC.
    #[must_use]
    pub fn year(self) -> i32 {
        self.year
    }

    /// The month, from 1 to 12.
    #[must_use]
    pub fn month(self) -> u32 {
        self.month
    }

    /// The day of the month, from 1.
    #[must_use]
    pub fn day(self) -> u32 {
        self.date
    }

    /// The day after this one, or `None` past the last year an `i32` holds.
    pub(crate) fn next(self) -> Option<Day> {
        if self.date < days_in(self.year, self.month) {
            Day::new(self.year, self.month, self.date + 1)
        } else if self.month < 12 {
            Day::new(self.year, self.month + 1, 1)
        } else {
            Day::new(self.year.checked_add(1)?, 1, 1)
        }
    }
}

/// How many days `month` (1 to 12) has in `year`.
pub(crate) fn days_in(year: i32, month: u32) -> u32 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// When something was taken: from one day (included) to another (excluded), or so long ago.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    /// Between two days. A side that is `None` is open.
    Days {
        /// The first day, included.
        from: Option<Day>,
        /// The day after the last, excluded.
        to: Option<Day>,
    },
    /// How long ago, in whole seconds.
    Age(Range),
}

/// The keys of `Prop`s.
#[derive(Clone, Copy, Debug)]
pub(crate) enum PropKey {
    Width,
    Height,
    Duration,
    Taken,
    Camera,
    Artist,
    Album,
}

impl PropKey {
    /// The property that `key`, in lower case, names, or `None` when it names none.
    pub(crate) fn of(key: &str) -> Option<PropKey> {
        Some(match key {
            "width" => PropKey::Width,
            "height" => PropKey::Height,
            "duration" => PropKey::Duration,
            "taken" => PropKey::Taken,
            "camera" => PropKey::Camera,
            "artist" => PropKey::Artist,
            "album" => PropKey::Album,
            _ => return None,
        })
    }
}

impl Filters {
    /// The extensions `ext:` asks for, lowercase and without the dot. A name needs one of them, if there are any.
    #[must_use]
    pub fn exts(&self) -> &[String] {
        &self.exts
    }

    /// The sizes `size:` keeps, in bytes.
    #[must_use]
    pub fn size(&self) -> Range {
        self.size
    }

    /// How long ago `dm:` asks that an item was modified, in whole seconds.
    #[must_use]
    pub fn age(&self) -> Range {
        self.age
    }

    /// Whether an item of `kind` can pass. `file:` keeps no folder and `folder:` no file, and a property keeps
    /// no folder either, as only files have them. A size by itself means files, as it always did; with `folder:`
    /// it keeps the folders whose total is known where they were read.
    #[must_use]
    pub fn keeps(&self, kind: Kind) -> bool {
        match kind {
            Kind::File => !self.only_folders,
            Kind::Folder => {
                !self.only_files && self.props.is_empty() && (self.only_folders || self.size == Range::default())
            }
        }
    }

    /// The properties of photos, videos and songs (`width:`, `taken:`…), which only the app reads. The index and
    /// fd are given the query `without_props`.
    #[must_use]
    pub fn props(&self) -> &[Prop] {
        &self.props
    }

    /// `label:`, `tag:`, `comment:` and `has:`, and their `!` forms, which an item's marks must pass.
    #[must_use]
    pub fn marks(&self) -> &MarksFilter {
        &self.marks
    }

    /// These filters with `marks` in place of their own marks filter.
    #[must_use]
    pub fn with_marks(self, marks: MarksFilter) -> Filters {
        Filters { marks, ..self }
    }

    /// Whether a filter that `is_filter_term` names is set: `ext:`, `size:`, `dm:`, `file:` or `folder:`.
    #[must_use]
    pub fn has_filter_terms(&self) -> bool {
        !self.exts.is_empty()
            || self.size != Range::default()
            || self.age != Range::default()
            || self.only_files
            || self.only_folders
    }

    /// Whether the query has no filter.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.has_filter_terms() && self.props.is_empty() && self.marks.is_empty()
    }

    /// Whether `item` passes by its name's extension, its kind, size and age. Marks and properties are tested
    /// apart, with `marks` and `props`.
    #[must_use]
    pub fn accepts(&self, item: Item<'_>) -> bool {
        if !self.keeps(item.kind) {
            return false;
        }
        let name = item.folded.unwrap_or(item.name);
        let ext = |ext: &String| {
            let ext = fold_lower(ext);
            name.len() > ext.len()
                && name[name.len() - ext.len() - 1] == b'.'
                && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext.as_bytes())
        };
        (self.exts.is_empty() || self.exts.iter().any(ext))
            && self.size.holds_known(item.size)
            && self.age.holds_age(item.age_secs)
    }
}
