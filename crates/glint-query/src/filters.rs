//! The filters of a query, which test items on more than their names.

use crate::marks::MarksFilter;

/// What a query asks of items besides their names: `ext:pdf` (or `ext:jpg;png`), `size:>10mb`
/// (`>`, `>=`, `<`, `<=` or exactly; b, kb, mb, gb, tb in 1024s, as Explorer counts), `dm:7d` (modified
/// in the last 7 days; h, d, w, y) or `dm:>1y` (before that), and `file:` or `folder:`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filters {
    /// Lowercase extensions without the dot; a name needs one of them.
    pub exts: Vec<String>,
    /// Files only, of at least this many bytes.
    pub min_size: Option<u64>,
    /// Files only, of at most this many bytes.
    pub max_size: Option<u64>,
    /// Modified less than this many seconds ago.
    pub newer_than: Option<u64>,
    /// Modified more than this many seconds ago.
    pub older_than: Option<u64>,
    /// Files only or folders only.
    pub kind: Option<Kind>,
    /// Properties of photos, videos and songs (`Prop`), which only the app reads. The index and fd receive the
    /// query `without_props`.
    pub props: Vec<Prop>,
    /// `label:`, `tag:`, `comment:` and `has:`, and their `!` forms, tested against the record's marks.
    pub marks: MarksFilter,
}

/// The items `file:` and `folder:` keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Files only (`file:`).
    Files,
    /// Folders only (`folder:`).
    Folders,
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

/// When something was taken: from one day (included) to another (excluded), or more or less than so many
/// seconds ago.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    /// Between two days. A side that is `None` is open.
    Days {
        /// The first day, included.
        from: Option<Day>,
        /// The day after the last, excluded.
        to: Option<Day>,
    },
    /// Less than this many seconds ago.
    Within(u64),
    /// More than this many seconds ago.
    Before(u64),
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
    /// Whether the query has no filter.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.exts.is_empty()
            && self.min_size.is_none()
            && self.max_size.is_none()
            && self.newer_than.is_none()
            && self.older_than.is_none()
            && self.kind.is_none()
            && self.props.is_empty()
            && self.marks.is_empty()
    }

    /// `file:`, a size or a `Prop`, all of which only files have.
    #[must_use]
    pub fn files_only(&self) -> bool {
        self.kind == Some(Kind::Files) || self.min_size.is_some() || self.max_size.is_some() || !self.props.is_empty()
    }

    /// Whether an item passes by name, size and date. Marks are tested separately with `marks`.
    /// `folded` is the lowercase name when it isn't ASCII, and `age` is how many seconds ago it was modified.
    #[must_use]
    pub fn accepts(&self, name: &[u8], folded: Option<&[u8]>, dir: bool, size: u64, age: i64) -> bool {
        if (dir && self.files_only()) || (!dir && self.kind == Some(Kind::Folders)) {
            return false;
        }
        let name = folded.unwrap_or(name);
        let ext = |ext: &String| {
            name.len() > ext.len()
                && name[name.len() - ext.len() - 1] == b'.'
                && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext.as_bytes())
        };
        (self.exts.is_empty() || self.exts.iter().any(ext))
            && self.min_size.is_none_or(|min| size >= min)
            && self.max_size.is_none_or(|max| size <= max)
            && self
                .newer_than
                .is_none_or(|secs| age < i64::try_from(secs).unwrap_or(i64::MAX))
            && self
                .older_than
                .is_none_or(|secs| age > i64::try_from(secs).unwrap_or(i64::MAX))
    }
}
