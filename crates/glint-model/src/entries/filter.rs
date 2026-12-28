//! The window's filter, which narrows the entries on screen as a search for the same query would.
//!
//! `glint_query::parse` reads the query, and the tests here check an entry against its name and path terms, the
//! filters `Filters::accepts` applies, and the property and marks filters when their readers are given.

use super::sort::{FactsOf, MarksOf};
use super::{FileEntry, MediaFacts};
use crate::format::now_ms;
use crate::marks::Marks;
use crate::marks::wanted::passes;
use crate::num::saturating_u64;
use crate::paths::into_text;
use chrono::{Local, NaiveDate, TimeDelta, TimeZone};
use glint_query::{Day, Item, Kind, Prop, Query, Taken, TimeUnit, age_secs, clean_term, fold, fold_lower, parse};
use glint_win::locale::decomposed;
use regex::Regex;
use std::cell::OnceCell;

pub use glint_query::{is_filter_term, is_marks_term, is_path_term, is_prop_term, terms};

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

/// The extensions of the files that the `ext:` filters of a search keep, lowercase and without the dot: the last one of
/// each, `gz` for `ext:tar.gz`. None when it has no such filter, or one that can't be read.
#[must_use]
pub fn extensions_kept(query: &str) -> Vec<String> {
    let query = parse(query).unwrap_or_default();
    let last = |ext: &String| ext.rsplit('.').next().unwrap_or(ext).to_owned();
    query.filters.exts().iter().map(last).collect()
}

/// A filter prefix whose value hasn't been typed yet ("ext:", "size:>"), as the search reads its keys.
fn is_incomplete_filter(term: &str) -> bool {
    let Some((key, value)) = term.split_once(':') else {
        return false;
    };
    // A marks key (`label:`, `!has:`…) with nothing after it matches nothing yet. `tag:` alone stays as it was.
    if is_marks_term(term) {
        return value.is_empty() && !key.trim_start_matches('!').eq_ignore_ascii_case("tag");
    }
    // A key that takes a value: `file:` and `folder:` take none, so with one they aren't filters.
    let takes_value = is_prop_term(term) || is_filter_term(&format!("{key}:1")) || key.eq_ignore_ascii_case("path");
    takes_value && value.chars().all(|c| matches!(c, '<' | '>' | '='))
}

/// `query` as it was typed, its quotes and spaces too, without the terms that are `left_out`.
#[must_use]
pub fn typed_without(query: &str, left_out: fn(&str) -> bool) -> String {
    let mut quoted = false;
    // Cut where `terms` cuts; the space stays with the term before it.
    let typed = query.split_inclusive(|c: char| {
        quoted ^= c == '"';
        c.is_whitespace() && !quoted
    });
    let kept: String = typed.filter(|term| !terms(term).iter().any(|t| left_out(t))).collect();
    kept.trim().to_string()
}

/// The query to search as you type: the finished terms as they were typed. Empty when none is finished yet.
#[must_use]
pub fn ready_query(trimmed: &str) -> String {
    typed_without(trimmed, is_incomplete_filter)
}

/// A test of what a file says.
pub type FactsTest = Box<dyn Fn(&MediaFacts) -> bool>;

/// The test of what a file says for the property filter `key:value` at `now` (ms since the epoch), or `None` when
/// `key` names no property or `value` doesn't fit its syntax.
#[must_use]
pub fn prop_test(key: &str, value: &str, now: i64) -> Option<FactsTest> {
    let prop = Prop::read(key, value)?.ok()?;
    let span = Span::of(&prop, &Local);
    Some(Box::new(move |facts| holds_with(facts, &prop, now, span)))
}

impl MediaFacts {
    /// Whether these facts hold `prop` at `now` (ms since the epoch), a day starting at midnight in the PC's time
    /// zone. False when they lack what `prop` asks about. The window's filter and the engine's search both ask here.
    #[must_use]
    pub fn holds(&self, prop: &Prop, now: i64) -> bool {
        holds_in(self, prop, now, &Local)
    }

    /// `holds`, with `span` what `prop` spans ([`Span::of`]), found once for many files.
    #[must_use]
    pub fn holds_with(&self, prop: &Prop, now: i64, span: Option<Span>) -> bool {
        holds_with(self, prop, now, span)
    }
}

/// `MediaFacts::holds`, a day starting at midnight in `zone`.
fn holds_in<Tz: TimeZone>(facts: &MediaFacts, prop: &Prop, now: i64, zone: &Tz) -> bool {
    holds_with(facts, prop, now, Span::of(prop, zone))
}

/// `MediaFacts::holds`, with `span` what `prop` spans when it is `taken:` between days ([`Span::of`]).
fn holds_with(facts: &MediaFacts, prop: &Prop, now: i64, span: Option<Span>) -> bool {
    let has = |text: Option<&str>, part: &str| text.is_some_and(|t| fold(t).contains(part));
    match prop {
        Prop::Width(range) => facts.width.is_some_and(|w| range.holds(w.into())),
        Prop::Height(range) => facts.height.is_some_and(|h| range.holds(h.into())),
        // A song of 187.4 seconds is 187 seconds long, as the search counts.
        Prop::Duration(range) => facts.duration.is_some_and(|d| range.holds(saturating_u64(d))),
        // In whole seconds, as the index counts a modified time's age.
        Prop::Taken(Taken::Age(range)) => facts
            .taken
            .is_some_and(|ms| range.holds_age(age_secs(now, ms, TimeUnit::Millis))),
        Prop::Taken(Taken::Days { .. }) => facts.taken.is_some_and(|ms| span.is_some_and(|span| span.holds(ms))),
        Prop::Camera(part) => has(facts.camera.as_deref(), part),
        Prop::Artist(part) => has(facts.artist.as_deref(), part),
        Prop::Album(part) => has(facts.album.as_deref(), part),
    }
}

/// The times that `taken:` between days spans, found once for all the files it tests, as the start of each day is
/// asked of the time zone ([`MediaFacts::holds_with`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    /// From the start of the first day, included, to the start of the day after the last, excluded, in ms since the
    /// epoch. A side that is None is open.
    Times {
        /// The first time in the span, or None from the beginning.
        from: Option<i64>,
        /// The first time after the span, or None to the end.
        to: Option<i64>,
    },
    /// A day that has no start in the zone, so no time is in the span.
    Empty,
}

impl Span {
    /// What `prop` spans, a day starting at midnight in `zone`. None when it isn't `taken:` between days.
    pub fn of<Tz: TimeZone>(prop: &Prop, zone: &Tz) -> Option<Span> {
        let Prop::Taken(Taken::Days { from, to }) = prop else {
            return None;
        };
        let start = |day: Option<Day>| day.map(|day| midnight(zone, day).ok_or(())).transpose();
        Some(match (start(*from), start(*to)) {
            (Ok(from), Ok(to)) => Span::Times { from, to },
            _ => Span::Empty,
        })
    }

    /// Whether `ms` (since the epoch) is in the span.
    fn holds(self, ms: i64) -> bool {
        match self {
            Span::Times { from, to } => from.is_none_or(|start| ms >= start) && to.is_none_or(|end| ms < end),
            Span::Empty => false,
        }
    }
}

/// The midnight in `zone` that starts `day`, in ms since the epoch.
fn midnight<Tz: TimeZone>(zone: &Tz, day: Day) -> Option<i64> {
    let naive = NaiveDate::from_ymd_opt(day.year(), day.month(), day.day())?.and_hms_opt(0, 0, 0)?;
    // A midnight that doesn't exist (a clock jumping over it) is the first whole hour after the jump.
    (0..4)
        .find_map(|h| {
            zone.from_local_datetime(&naive.checked_add_signed(TimeDelta::hours(h))?)
                .earliest()
        })
        .map(|t| t.timestamp_millis())
}

/// A name term of a parsed query, folded to lower case. A path term (`src\lib`, `path:docs`) matches the whole
/// path, and a term with `*` or `?` is a glob.
enum NameTerm {
    /// Part of the name.
    Name(Part),
    /// Part of the path, with `\` between its parts.
    Path(Part),
    /// A glob over the whole name.
    NameGlob(Regex),
    /// A glob over the path, which may start and end anywhere in it.
    PathGlob(Regex),
    /// A glob too big to compile, which matches nothing.
    Unusable,
}

/// A text that is looked for in names.
struct Part {
    typed: String,
    /// The same as a Mac writes it, in its archives and on its sticks, where that is another text. It looks the same.
    apart: Option<String>,
}

impl Part {
    fn new(typed: String) -> Part {
        Part {
            apart: decomposed(&typed),
            typed,
        }
    }

    fn is_in(&self, text: &str) -> bool {
        text.contains(self.typed.as_str()) || self.apart.as_deref().is_some_and(|apart| text.contains(apart))
    }
}

impl NameTerm {
    fn new(term: &str) -> NameTerm {
        let path = is_path_term(term);
        let text = fold(&clean_term(term));
        if !text.contains(['*', '?']) {
            let part = Part::new(text);
            return if path {
                NameTerm::Path(part)
            } else {
                NameTerm::Name(part)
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

    /// Whether `e`, whose folded name is `name`, matches the term. `path` holds the entry's path as [`folded_path`]
    /// gives it, made the first time a term asks for it.
    fn matches(&self, e: &FileEntry, name: &str, path: &OnceCell<String>) -> bool {
        let folded = || path.get_or_init(|| folded_path(e)).as_str();
        match self {
            NameTerm::Name(part) => part.is_in(name),
            NameTerm::Path(part) => part.is_in(folded()),
            NameTerm::NameGlob(re) => re.is_match(name),
            NameTerm::PathGlob(re) => re.is_match(folded()),
            NameTerm::Unusable => false,
        }
    }
}

/// An entry's path as a path term matches it: folded, with `\` between its parts.
fn folded_path(e: &FileEntry) -> String {
    // What was typed is text, so the path is matched as text.
    let path = fold(&into_text(e.path.as_path()));
    if path.contains('/') {
        path.replace('/', "\\")
    } else {
        path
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
    let facts = facts.filter(|_| !filters.props().is_empty());
    // Found once for all the entries, as the start of each day is asked of the time zone.
    let spans: Vec<Option<Span>> = filters.props().iter().map(|prop| Span::of(prop, &Local)).collect();
    let marks = marks.filter(|_| !filters.marks().is_empty());
    let unmarked = Marks::default();
    Some(Box::new(move |e| {
        let name = fold_lower(&e.lower);
        let item = Item {
            name: e.name.as_bytes(),
            folded: Some(name.as_bytes()),
            kind: Kind::of_dir(e.dir),
            // A folder is 0 where only its entry was listed, and its total where it was read (the index,
            // an archive): 0 can't tell an empty folder from an unsized one, so it is no size.
            size: if e.dir && e.size == 0 { None } else { Some(e.size) },
            age_secs: age_secs(now, e.modified, TimeUnit::Millis),
        };
        let path = OnceCell::new();
        filters.accepts(item)
            && facts.is_none_or(|of| {
                of(e).is_some_and(|said| {
                    let mut props = filters.props().iter().zip(&spans);
                    props.all(|(prop, &span)| holds_with(said, prop, now, span))
                })
            })
            && marks.is_none_or(|of| passes(filters.marks(), of(e).unwrap_or(&unmarked)))
            && names.iter().all(|n| n.matches(e, &name, &path))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{FixedOffset, MappedLocalTime, NaiveDateTime};

    /// A zone whose clocks jump from 00:00 to 01:00 on 2024-03-10, at 03:00 UTC: three hours behind UTC before
    /// the jump and two after, so that day has no midnight.
    #[derive(Clone, Copy)]
    struct SkipsMidnight;

    impl SkipsMidnight {
        fn jump() -> NaiveDateTime {
            NaiveDate::from_ymd_opt(2024, 3, 10)
                .unwrap()
                .and_hms_opt(0, 0, 0)
                .unwrap()
        }

        fn behind(hours: i32) -> FixedOffset {
            FixedOffset::west_opt(hours * 3600).unwrap()
        }
    }

    impl TimeZone for SkipsMidnight {
        type Offset = FixedOffset;

        fn from_offset(_: &FixedOffset) -> Self {
            SkipsMidnight
        }

        fn offset_from_local_date(&self, local: &NaiveDate) -> MappedLocalTime<FixedOffset> {
            self.offset_from_local_datetime(&local.and_hms_opt(0, 0, 0).unwrap())
        }

        fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> MappedLocalTime<FixedOffset> {
            if *local < Self::jump() {
                MappedLocalTime::Single(Self::behind(3))
            } else if *local < Self::jump() + TimeDelta::hours(1) {
                MappedLocalTime::None
            } else {
                MappedLocalTime::Single(Self::behind(2))
            }
        }

        fn offset_from_utc_date(&self, utc: &NaiveDate) -> FixedOffset {
            self.offset_from_utc_datetime(&utc.and_hms_opt(0, 0, 0).unwrap())
        }

        fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> FixedOffset {
            Self::behind(if *utc < Self::jump() + TimeDelta::hours(3) {
                3
            } else {
                2
            })
        }
    }

    /// `hour` o'clock UTC on `day` March 2024, in ms since the epoch.
    fn utc(day: u32, hour: u32) -> i64 {
        NaiveDate::from_ymd_opt(2024, 3, day)
            .unwrap()
            .and_hms_opt(hour, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis()
    }

    #[test]
    fn a_day_whose_midnight_a_clock_skips_starts_at_the_first_hour_after_the_jump() {
        let march = |day| Day::new(2024, 3, day).unwrap();
        assert_eq!(midnight(&SkipsMidnight, march(9)), Some(utc(9, 3)));
        assert_eq!(
            midnight(&SkipsMidnight, march(10)),
            Some(utc(10, 3)),
            "01:00, two hours behind"
        );
        assert_eq!(midnight(&SkipsMidnight, march(11)), Some(utc(11, 2)));
        let photo = MediaFacts {
            taken: Some(utc(10, 3) + 30 * 60_000),
            ..MediaFacts::default()
        };
        let holds = |value| holds_in(&photo, &Prop::read("taken", value).unwrap().unwrap(), 0, &SkipsMidnight);
        assert!(holds("2024-03-10") && holds(">=2024-03-10") && holds("2024-03"));
        assert!(!holds("2024-03-09") && !holds("<2024-03-10") && !holds(">2024-03-10"));
    }
}
