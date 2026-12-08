//! What a query asks of items besides their names.

use crate::marks::MarksFilter;

/// What a query asks of items besides their names: `ext:pdf` (or `ext:jpg;png`), `size:>10mb`
/// (`>`, `>=`, `<`, `<=` or exactly; b, kb, mb, gb, tb in 1024s, as Explorer counts), `dm:7d` (modified
/// in the last 7 days; h, d, w, y) or `dm:>1y` (before that), and `file:` or `folder:`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filters {
    /// Lowercase extensions without the dot; a name needs one of them.
    pub exts: Vec<String>,
    /// Files only, of at least and at most this many bytes.
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    /// Modified less than, or more than, this many seconds ago.
    pub newer_than: Option<u64>,
    pub older_than: Option<u64>,
    pub kind: Option<Kind>,
    /// What photos, videos and songs say of themselves (`Prop`), which the app reads: the index and fd
    /// are given the query `without_props`.
    pub props: Vec<Prop>,
    /// Glint's tags (`tag:work`, `tag:red;blue`): each group needs one of its tags (any case).
    pub tags: Vec<Vec<String>>,
    /// `label:`, `tag:`, `comment:` and `has:`, and their `!` forms: asked of the record's marks.
    pub marks: MarksFilter,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Files,
    Folders,
}

/// What a photo, video or song says of itself: `width:>1920` and `height:` in pixels, `duration:>5m`
/// (seconds, or s, m, h, or 1:30), `taken:2024` (2024-06, 2024-06-15, after `>` or `<` too, or 7d and
/// >1y as dm: goes), and `camera:`, `artist:` and `album:` with some of their text (any case).
#[derive(Debug, Clone, PartialEq)]
pub enum Prop {
    Width(Range),
    Height(Range),
    /// In seconds.
    Duration(Range),
    Taken(Taken),
    Camera(String),
    Artist(String),
    Album(String),
}

/// At least and at most, both included.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Range {
    pub min: Option<u64>,
    pub max: Option<u64>,
}

impl Range {
    #[must_use]
    pub fn holds(&self, n: u64) -> bool {
        self.min.is_none_or(|min| n >= min) && self.max.is_none_or(|max| n <= max)
    }
}

/// A day (year, month, day), at midnight where the app is.
pub type Day = (i32, u32, u32);

/// When something was taken: from one day (included) to another (not), or more or less than so many
/// seconds ago.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Taken {
    Days { from: Option<Day>, to: Option<Day> },
    Within(u64),
    Before(u64),
}

/// The keys of `Prop`s.
pub(crate) const PROPS: &[&str] = &["width", "height", "duration", "taken", "camera", "artist", "album"];

impl Filters {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.exts.is_empty()
            && self.min_size.is_none()
            && self.max_size.is_none()
            && self.newer_than.is_none()
            && self.older_than.is_none()
            && self.kind.is_none()
            && self.props.is_empty()
            && self.tags.is_empty()
            && self.marks.is_empty()
    }

    /// `file:`, or a size or a `Prop`, which only files have.
    #[must_use]
    pub fn files_only(&self) -> bool {
        self.kind == Some(Kind::Files) || self.min_size.is_some() || self.max_size.is_some() || !self.props.is_empty()
    }

    /// Whether an item passes by name, size and date. Marks are asked of `marks`, with the record's.
    /// `folded` is its name's lowercase form when the name isn't ASCII, and
    /// `age` how many seconds ago it was modified.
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
