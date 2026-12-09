//! The window's filter, which narrows the entries on screen as a search for the same query would.
//!
//! `glint_query::parse` reads the query, and the tests here check an entry against its name and path terms, the
//! filters `Filters::accepts` applies, and the property and marks filters when their readers are given.

use super::sort::{FactsOf, MarksOf};
use super::{FileEntry, MediaFacts};
use crate::format::now_ms;
use crate::marks::Marks;
use crate::num::saturating_u64;
use crate::paths::into_text;
use chrono::{Local, NaiveDate, TimeDelta, TimeZone};
use glint_query::{
    Day, Item, Kind, MarksFilter, Prop, Query, Taken, clean_term, fold, is_filter_term, is_marks_term, is_path_term,
    is_prop_term, parse,
};
use regex::Regex;

pub use glint_query::terms;

/// A glob (`*` any run, `?` any one character) as an anchored regular expression over the whole text.
///
/// `?` matches one character, an emoji too, as a person typing it means.
fn glob_to_regex(glob: &str) -> Option<Regex> {
    const ANY: &str = "[^\\n\\r\\x{2028}\\x{2029}]";
    let mut source = String::from("\\A");
    for c in glob.chars() {
        match c {
            '*' => {
                source.push_str(ANY);
                source.push('*');
            }
            '?' => source.push_str(ANY),
            _ => source.push_str(&regex::escape(c.encode_utf8(&mut [0; 4]))),
        }
    }
    source.push_str("\\z");
    Regex::new(&source).ok()
}

/// Whether a search holds a property filter (width:, taken:...), which needs files read to apply.
#[must_use]
pub fn has_prop_filter(query: &str) -> bool {
    terms(query).iter().any(|t| is_prop_term(t))
}

/// Whether a search holds a filter (ext:, size:, dm:, file:, folder:) or a path (src\lib, path:docs), which an
/// instant search service older than the app doesn't read.
#[must_use]
pub fn has_filter_or_path(query: &str) -> bool {
    terms(query).iter().any(|t| is_filter_term(t) || is_path_term(t))
}

/// Whether a search holds a marks filter, which needs the marks of every row read to apply.
#[must_use]
pub fn has_marks_filter(query: &str) -> bool {
    terms(query).iter().any(|t| is_marks_term(t))
}

/// A test of what a file says.
pub type FactsTest = Box<dyn Fn(&MediaFacts) -> bool>;

/// The test of what a file says for the property filter `key:value` at `now` (ms since the epoch), or `None` when
/// `key` names no property or `value` doesn't fit its syntax.
#[must_use]
pub fn prop_test(key: &str, value: &str, now: i64) -> Option<FactsTest> {
    let prop = Prop::read(key, value)?.ok()?;
    Some(Box::new(move |facts| holds(&prop, facts, now)))
}

/// Whether `facts` hold `prop` at `now` (ms since the epoch), which is false when they lack its field.
fn holds(prop: &Prop, facts: &MediaFacts, now: i64) -> bool {
    let has = |text: Option<&str>, part: &str| text.is_some_and(|t| fold(t).contains(part));
    match prop {
        Prop::Width(range) => facts.width.is_some_and(|w| range.holds(w.into())),
        Prop::Height(range) => facts.height.is_some_and(|h| range.holds(h.into())),
        // A song of 187.4 seconds is 187 seconds long, as the search counts.
        Prop::Duration(range) => facts.duration.is_some_and(|d| range.holds(saturating_u64(d))),
        Prop::Taken(taken) => facts.taken.is_some_and(|ms| taken_in(*taken, ms, now)),
        Prop::Camera(part) => has(facts.camera.as_deref(), part),
        Prop::Artist(part) => has(facts.artist.as_deref(), part),
        Prop::Album(part) => has(facts.album.as_deref(), part),
    }
}

/// Whether `ms` (since the epoch) falls in `taken` at `now`.
fn taken_in(taken: Taken, ms: i64, now: i64) -> bool {
    let ago = |secs: u64| now.saturating_sub(i64::try_from(secs).unwrap_or(i64::MAX).saturating_mul(1000));
    match taken {
        Taken::Within(secs) => ms >= ago(secs),
        Taken::Before(secs) => ms < ago(secs),
        Taken::Days { from, to } => {
            from.is_none_or(|day| midnight(day).is_some_and(|start| ms >= start))
                && to.is_none_or(|day| midnight(day).is_some_and(|end| ms < end))
        }
    }
}

/// The local midnight that starts `day`, in ms since the epoch.
fn midnight(day: Day) -> Option<i64> {
    let naive = NaiveDate::from_ymd_opt(day.year(), day.month(), day.day())?.and_hms_opt(0, 0, 0)?;
    // A midnight that doesn't exist (a clock jumping over it) is the first whole hour after the jump.
    (0..4)
        .find_map(|h| {
            Local
                .from_local_datetime(&naive.checked_add_signed(TimeDelta::hours(h))?)
                .earliest()
        })
        .map(|t| t.timestamp_millis())
}

/// Whether an item with `marks` passes `filter`.
fn marked(filter: &MarksFilter, marks: &Marks) -> bool {
    filter.accepts_tags(
        marks.label.as_deref().unwrap_or(""),
        marks.tags.iter().map(String::as_str),
        marks.comment.as_deref().unwrap_or(""),
    )
}

/// A name term of a parsed query, folded to lower case. A path term (`src\lib`, `path:docs`) matches the whole
/// path, and a term with `*` or `?` is a glob.
enum NameTerm {
    /// Part of the name.
    Name(String),
    /// Part of the path, with `\` between its parts.
    Path(String),
    /// A glob over the whole name.
    NameGlob(Regex),
    /// A glob over the path, which may start and end anywhere in it.
    PathGlob(Regex),
    /// A glob too big to compile, which matches nothing.
    Unusable,
}

impl NameTerm {
    fn new(term: &str) -> NameTerm {
        let path = is_path_term(term);
        let text = fold(&clean_term(term));
        if !text.contains(['*', '?']) {
            return if path {
                NameTerm::Path(text)
            } else {
                NameTerm::Name(text)
            };
        }
        let glob = if path {
            let front = if text.starts_with('*') { "" } else { "*" };
            let back = if text.ends_with('*') { "" } else { "*" };
            glob_to_regex(&format!("{front}{text}{back}")).map(NameTerm::PathGlob)
        } else {
            glob_to_regex(&text).map(NameTerm::NameGlob)
        };
        glob.unwrap_or(NameTerm::Unusable)
    }

    fn matches(&self, e: &FileEntry) -> bool {
        // What was typed is text, so the path is matched as text.
        let path = || fold(&into_text(e.path.as_path())).replace('/', "\\");
        match self {
            NameTerm::Name(part) => e.lower.contains(part.as_str()),
            NameTerm::Path(part) => path().contains(part.as_str()),
            NameTerm::NameGlob(re) => re.is_match(&e.lower),
            NameTerm::PathGlob(re) => re.is_match(&path()),
            NameTerm::Unusable => false,
        }
    }
}

/// A test of one entry.
pub type EntryTest<'a> = Box<dyn Fn(&FileEntry) -> bool + 'a>;

/// The test of an entry for `query` at the time of the call, or `None` when the query filters nothing. A query
/// that `glint_query::parse` refuses matches nothing, and the search reports what is wrong with it. Without
/// `facts`, a property filter keeps every file.
#[must_use]
pub fn matcher<'a, 'f: 'a>(query: &str, facts: Option<&'a FactsOf<'f>>) -> Option<EntryTest<'a>> {
    matcher_at(query, facts, now_ms())
}

/// `matcher` at a given time (ms since the epoch), for the age filters (`dm:7d`).
#[must_use]
pub fn matcher_at<'a, 'f: 'a>(query: &str, facts: Option<&'a FactsOf<'f>>, now: i64) -> Option<EntryTest<'a>> {
    matcher_marks(query, facts, None, now)
}

/// `matcher_at`, with the rows' marks for `label:`, `tag:`, `comment:` and `has:` (and `!` before them). An entry
/// whose marks aren't read yet (`None`) is tested as one with none, and without a reader the marks terms keep every
/// entry.
#[must_use]
pub fn matcher_marks<'a, 'f: 'a>(
    query: &str,
    facts: Option<&'a FactsOf<'f>>,
    marks: Option<&'a MarksOf<'f>>,
    now: i64,
) -> Option<EntryTest<'a>> {
    let Ok(Query { names, filters }) = parse(query) else {
        return Some(Box::new(|_| false));
    };
    if names.is_empty() && filters.is_empty() {
        return None;
    }
    let names: Vec<NameTerm> = names.iter().map(|t| NameTerm::new(t)).collect();
    let facts = facts.filter(|_| !filters.props.is_empty());
    let marks = marks.filter(|_| !filters.marks.is_empty());
    let unmarked = Marks::default();
    Some(Box::new(move |e| {
        let item = Item {
            name: e.name.as_bytes(),
            folded: Some(e.lower.as_bytes()),
            kind: Kind::of_dir(e.dir),
            size: e.size,
            // The index counts an age in whole seconds.
            age_secs: now.saturating_sub(e.modified) / 1000,
        };
        filters.accepts(item)
            && facts.is_none_or(|of| of(e).is_some_and(|said| filters.props.iter().all(|p| holds(p, said, now))))
            && marks.is_none_or(|of| marked(&filters.marks, of(e).unwrap_or(&unmarked)))
            && names.iter().all(|n| n.matches(e))
    }))
}
