//! Search terms and filters: parsing a query, and building the tests that match entries.

use super::sort::{FactsOf, MarksOf};
use super::{FileEntry, MediaFacts};
use crate::format::now_ms;
use crate::marks::{Marks, Wanted};
use crate::num::nearest_f64;
use crate::text::{is_line_break, is_space, trim};
use chrono::{Datelike, Days, Local, Months, NaiveDate, TimeZone};
use regex::Regex;

/// Splits a query into terms; "double quotes" keep spaces in one term (matches the Rust side).
///
/// `tests/fixtures/filter-syntax.txt` guards this, `range` and `Range::contains` against shadui-index's copies.
#[must_use]
pub fn terms(query: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for c in query.chars() {
        if c == '"' {
            quoted = !quoted;
        } else if !quoted && is_space(c) {
            if !current.is_empty() {
                found.push(std::mem::take(&mut current));
            }
        } else {
            current.push(c);
        }
    }
    if !current.is_empty() {
        found.push(current);
    }
    found
}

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

fn size_unit(unit: &str) -> Option<f64> {
    Some(match unit {
        "" | "b" => 1.0,
        "k" | "kb" => 1024.0,
        "m" | "mb" => 1_048_576.0,
        "g" | "gb" => 1_073_741_824.0,
        "t" | "tb" => 1_099_511_627_776.0,
        _ => return None,
    })
}

/// Seconds in each age unit of `dm:` and `taken:` (h, d, w, y).
fn age_unit(unit: &str) -> Option<f64> {
    Some(match unit {
        "h" => 3600.0,
        "d" => 86_400.0,
        "w" => 7.0 * 86_400.0,
        "y" => 365.0 * 86_400.0,
        _ => return None,
    })
}

/// At least and at most, both included (query.rs's Range).
#[derive(Clone, Copy)]
struct Range {
    min: Option<f64>,
    max: Option<f64>,
}

impl Range {
    fn contains(&self, n: f64) -> bool {
        self.min.is_none_or(|min| n >= min) && self.max.is_none_or(|max| n <= max)
    }
}

/// Splits `>=1080` into its leading run of `<`, `>` and `=` and the rest. `None` for text with a line break.
fn split_op(value: &str) -> Option<(&str, &str)> {
    if value.chars().any(is_line_break) {
        return None;
    }
    let cut = value.find(|c| !matches!(c, '<' | '>' | '=')).unwrap_or(value.len());
    Some(value.split_at(cut))
}

/// `>1920`, `<=1080` or `1080` (exactly), each number read by `number`.
fn range(value: &str, number: impl Fn(&str) -> Option<f64>) -> Option<Range> {
    let (op, amount) = split_op(value)?;
    let n = number(amount)?;
    match op {
        ">" => Some(Range {
            min: Some(n + 1.0),
            max: None,
        }),
        ">=" => Some(Range {
            min: Some(n),
            max: None,
        }),
        "<" => (n > 0.0).then_some(Range {
            min: None,
            max: Some(n - 1.0),
        }),
        "<=" => Some(Range {
            min: None,
            max: Some(n),
        }),
        "" | "=" => Some(Range {
            min: Some(n),
            max: Some(n),
        }),
        _ => None,
    }
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
}

fn whole(text: &str) -> Option<f64> {
    if all_digits(text) { text.parse().ok() } else { None }
}

/// "90" or "90s", "5m", "1.5h", "1:30" or "1:02:03", in seconds.
///
/// An unknown unit is unreadable (`None`), and a search for it matches nothing.
fn seconds(text: &str) -> Option<f64> {
    if text.contains(':') {
        let parts: Vec<&str> = text.split(':').collect();
        if parts
            .iter()
            .enumerate()
            .any(|(i, p)| !all_digits(p) || (i > 0 && p.len() > 2))
        {
            return None;
        }
        return Some(
            parts
                .iter()
                .fold(0.0, |total, p| total * 60.0 + p.parse::<f64>().unwrap_or(f64::NAN)),
        );
    }
    let cut = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.'))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(cut);
    if number.is_empty() || !unit.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let scale = match unit.to_ascii_lowercase().as_str() {
        "" | "s" | "sec" => 1.0,
        "m" | "min" => 60.0,
        "h" | "hr" => 3600.0,
        _ => return None,
    };
    Some((number.parse::<f64>().ok()? * scale).round())
}

/// JavaScript's `new Date(year, ...)` reads years 0 to 99 as 1900 to 1999.
fn js_year(year: i32) -> i32 {
    if (0..=99).contains(&year) { 1900 + year } else { year }
}

/// Midnight here, in ms since the epoch, of `month0` (0 to 12, rolling into the next year) and `day` (1 or more,
/// rolling into the next month) of `year`: `new Date(year, month0, day).getTime()`.
fn midnight(year: i32, month0: u32, day: u32) -> Option<i64> {
    let date = NaiveDate::from_ymd_opt(js_year(year), 1, 1)?
        .checked_add_months(Months::new(month0))?
        .checked_add_days(Days::new(u64::from(day.checked_sub(1)?)))?;
    let naive = date.and_hms_opt(0, 0, 0)?;
    // A midnight that doesn't exist (a clock jumping over it) is the first moment after the jump, as in JavaScript.
    (0..4)
        .find_map(|h| {
            let shifted = naive.checked_add_signed(chrono::Duration::hours(h))?;
            Local.from_local_datetime(&shifted).earliest()
        })
        .map(|t| t.timestamp_millis())
}

/// `2024`, `2024-06` or `2024-06-15`: midnight here of its first day, and of the first day after.
///
/// Years 0000 to 0099 mean 1900 to 1999, as in JavaScript's `Date`.
fn period(text: &str) -> Option<(i64, i64)> {
    let b = text.as_bytes();
    let number = |from: usize, to: usize| -> Option<u32> {
        let digits = b.get(from..to).filter(|d| d.iter().all(u8::is_ascii_digit))?;
        std::str::from_utf8(digits).ok()?.parse().ok()
    };
    let dashed = |at: usize| b.get(at) == Some(&b'-');
    let year = i32::try_from(number(0, 4)?).ok()?;
    match b.len() {
        4 => Some((midnight(year, 0, 1)?, midnight(year + 1, 0, 1)?)),
        7 if dashed(4) => {
            let month = number(5, 7)?;
            if !(1..=12).contains(&month) {
                return None;
            }
            Some((midnight(year, month - 1, 1)?, midnight(year, month, 1)?))
        }
        10 if dashed(4) && dashed(7) => {
            let month = number(5, 7)?;
            if !(1..=12).contains(&month) {
                return None;
            }
            let day = number(8, 10)?;
            let last = NaiveDate::from_ymd_opt(js_year(year), month, 1)?
                .checked_add_months(Months::new(1))?
                .pred_opt()?;
            if day < 1 || day > last.day() {
                return None;
            }
            Some((midnight(year, month - 1, day)?, midnight(year, month - 1, day + 1)?))
        }
        _ => None,
    }
}

/// The keys of what photos, videos and songs say of themselves (query.rs's Prop), and the rest of the term.
fn split_prop(term: &str) -> Option<(&str, &str)> {
    let (key, value) = term.split_once(':')?;
    if !matches!(
        key,
        "width" | "height" | "duration" | "taken" | "camera" | "artist" | "album"
    ) || value.chars().any(is_line_break)
    {
        return None;
    }
    Some((key, value))
}

/// Whether a search holds a property filter (width:, taken:...), which needs files read to apply.
#[must_use]
pub fn has_prop_filter(query: &str) -> bool {
    terms(&query.to_lowercase()).iter().any(|t| split_prop(t).is_some())
}

/// Whether a search holds a filter (ext:, size:, dm:, file:, folder:) or a path (src\lib, path:docs), which an
/// instant search service older than the app doesn't read.
#[must_use]
pub fn has_filter_or_path(query: &str) -> bool {
    terms(&query.to_lowercase()).iter().any(|t| {
        let keyed = t.split_once(':').is_some_and(|(key, _)| {
            matches!(
                key,
                "ext" | "size" | "dm" | "file" | "files" | "folder" | "folders" | "path"
            )
        });
        keyed || t.contains(['\\', '/'])
    })
}

/// A test of what a file says.
pub type FactsTest = Box<dyn Fn(&MediaFacts) -> bool>;

/// `prop_test` at the time of the call.
#[must_use]
#[cfg(test)]
pub fn prop_test_now(key: &str, value: &str) -> Option<FactsTest> {
    prop_test(key, value, now_ms())
}

/// A property filter's test of what a file says (media.rs, as the search applies it), or `None` when it doesn't
/// read right: `width:>1920`, `height:`, `duration:>5m`, `taken:2024` (2024-06, 2024-06-15, after `>` or `<`, or
/// 7d and >1y as dm: goes), `camera:`, `artist:` and `album:` with some of their text. `now` is ms since the epoch.
///
/// Any other key is `None`.
pub fn prop_test(key: &str, value: &str, now: i64) -> Option<FactsTest> {
    match key {
        "width" | "height" => {
            let r = range(value, whole)?;
            let is_width = key == "width";
            Some(Box::new(move |f| {
                let n = if is_width { f.width } else { f.height };
                n.is_some_and(|n| r.contains(f64::from(n)))
            }))
        }
        "duration" => {
            let r = range(value, seconds)?;
            Some(Box::new(move |f| f.duration.is_some_and(|d| r.contains(d.floor()))))
        }
        "taken" => {
            let (op, amount) = split_op(value)?;
            let aged = amount
                .char_indices()
                .last()
                .and_then(|(at, unit)| Some((amount.get(..at)?, age_unit(unit.encode_utf8(&mut [0; 4]))?)))
                .filter(|(count, _)| all_digits(count));
            if let Some((count, unit)) = aged {
                let since = nearest_f64(now) - count.parse::<f64>().ok()? * unit * 1000.0;
                return Some(if op.starts_with('>') {
                    Box::new(move |f| f.taken.is_some_and(|t| nearest_f64(t) < since))
                } else {
                    Box::new(move |f| f.taken.is_some_and(|t| nearest_f64(t) >= since))
                });
            }
            let (start, end) = period(amount)?;
            let (from, to) = match op {
                "" | "=" => (Some(start), Some(end)),
                ">" => (Some(end), None),
                ">=" => (Some(start), None),
                "<" => (None, Some(start)),
                "<=" => (None, Some(end)),
                _ => return None,
            };
            Some(Box::new(move |f| {
                f.taken
                    .is_some_and(|t| from.is_none_or(|from| t >= from) && to.is_none_or(|to| t < to))
            }))
        }
        "camera" | "artist" | "album" => {
            let wanted = trim(value).to_lowercase();
            let field = key.to_string();
            Some(Box::new(move |f| {
                let text = match field.as_str() {
                    "camera" => &f.camera,
                    "artist" => &f.artist,
                    _ => &f.album,
                };
                text.as_ref().is_some_and(|t| t.to_lowercase().contains(&wanted))
            }))
        }
        _ => None,
    }
}

/// A test of one entry.
pub type EntryTest<'a> = Box<dyn Fn(&FileEntry) -> bool + 'a>;

/// A filter term (ext:, size:, dm:, file:, folder:) as the index and fd read it (`shadui_index::query::parse`), for
/// what's on screen; `None` for a name term. One that doesn't read right matches nothing here (the search says
/// what's wrong with it). A property filter (width:, taken:...) asks what the file says (`facts`, `None` until it's
/// read): without them it's left to the search.
fn filter_test<'a, 'f: 'a>(term: &str, facts: Option<&'a FactsOf<'f>>, now: i64) -> Option<EntryTest<'a>> {
    if let Some((prop, wanted)) = split_prop(term) {
        let Some(facts) = facts else {
            return Some(Box::new(|_| true));
        };
        let test = prop_test(prop, wanted, now);
        return Some(Box::new(move |e| match &test {
            Some(test) if !e.dir => facts(e).is_some_and(test),
            _ => false,
        }));
    }
    let (key, value) = term.split_once(':')?;
    if !matches!(key, "ext" | "size" | "dm" | "file" | "files" | "folder" | "folders")
        || value.chars().any(is_line_break)
    {
        return None;
    }
    if key == "ext" {
        let exts: Vec<String> = value
            .split([';', ','])
            .map(|x| trim(x).trim_start_matches('.').to_string())
            .filter(|x| !x.is_empty())
            .collect();
        return Some(Box::new(move |e| {
            exts.is_empty()
                || exts
                    .iter()
                    .any(|x| e.lower.strip_suffix(x.as_str()).is_some_and(|rest| rest.ends_with('.')))
        }));
    }
    if key.starts_with("file") {
        return if value.is_empty() {
            Some(Box::new(|e| !e.dir))
        } else {
            None
        };
    }
    if key.starts_with("folder") {
        return if value.is_empty() {
            Some(Box::new(|e| e.dir))
        } else {
            None
        };
    }
    let nothing = || -> Option<EntryTest<'a>> { Some(Box::new(|_| false)) };
    let Some((op, amount)) = split_op(value) else {
        return nothing();
    };
    if key == "size" {
        let cut = amount
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(amount.len());
        let (number, unit) = amount.split_at(cut);
        if number.is_empty() || !unit.chars().all(|c| c.is_ascii_lowercase()) {
            return nothing();
        }
        let (Ok(n), Some(scale)) = (number.parse::<f64>(), size_unit(unit)) else {
            return nothing();
        };
        let bytes = (n * scale).floor();
        if bytes.is_nan() {
            return nothing();
        }
        let op = op.to_string();
        // Only files have a size of their own.
        return Some(Box::new(move |e| {
            let s = nearest_f64(e.size);
            !e.dir
                && match op.as_str() {
                    ">" => s > bytes,
                    ">=" => s >= bytes,
                    "<" => s < bytes,
                    "<=" => s <= bytes,
                    // Neither is NaN or negative, so the total order is the numeric one.
                    _ => s.total_cmp(&bytes).is_eq(),
                }
        }));
    }
    // dm:, the date modified, by age.
    let cut = amount.find(|c: char| !c.is_ascii_digit()).unwrap_or(amount.len());
    let (count, unit) = amount.split_at(cut);
    let scale = if count.is_empty() || unit.is_empty() || !unit.chars().all(|c| c.is_ascii_lowercase()) {
        None
    } else {
        age_unit(unit)
    };
    let (Some(scale), Ok(count)) = (scale, count.parse::<f64>()) else {
        return nothing();
    };
    let ms = count * scale * 1000.0;
    let now = nearest_f64(now);
    Some(if op.starts_with('>') {
        Box::new(move |e| now - nearest_f64(e.modified) > ms)
    } else {
        Box::new(move |e| now - nearest_f64(e.modified) < ms)
    })
}

/// A path term (`src\lib`, `path:docs`) cleaned up: `\\?\` and `path:` dropped, `/` made `\`, runs of `\`
/// squeezed (a leading pair, for network paths, kept), a trailing `\` cut off (except a drive's).
fn path_pattern(term: &str) -> String {
    let body = term.strip_prefix("path:").unwrap_or(term);
    let body = body.strip_prefix("\\\\?\\").unwrap_or(body);
    let chars: Vec<char> = body.chars().map(|c| if c == '/' { '\\' } else { c }).collect();
    let mut raw = String::with_capacity(body.len());
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c != '\\' {
            raw.push(c);
            i += 1;
            continue;
        }
        let run = chars
            .get(i..)
            .map_or(0, |rest| rest.iter().take_while(|&&c| c == '\\').count());
        // A run squeezes to one, but a run's first backslash can't be squeezed into the start of the text (or a line
        // break): there has to be a character before it.
        let protected = i == 0 || chars.get(i - 1).is_some_and(|&p| is_line_break(p));
        raw.push('\\');
        if protected && run > 1 {
            raw.push('\\');
        }
        i += run;
    }
    let drive_root = {
        let mut it = raw.chars();
        let first = (it.next(), it.next(), it.next(), it.next());
        matches!(first, (Some(d), Some(':'), Some('\\'), None) if d.is_ascii_lowercase())
    };
    if raw.encode_utf16().count() > 1 && !drive_root {
        raw.trim_end_matches('\\').to_string()
    } else {
        raw
    }
}

/// The same matching fd does for a search, applied to what's on screen: every term must match the name,
/// case-insensitively; terms with * or ? match the whole name, others any part of it. Filters (ext:pdf,
/// size:>10mb, dm:7d, file:, folder:) narrow it as the index does; width:, taken: and the like by `facts`, what
/// files say. `None` when the query filters nothing (empty, or asking the models).
#[must_use]
pub fn matcher<'a, 'f: 'a>(query: &str, facts: Option<&'a FactsOf<'f>>) -> Option<EntryTest<'a>> {
    matcher_at(query, facts, now_ms())
}

/// `matcher` at a given time (ms since the epoch), for the age filters (`dm:7d`).
#[must_use]
pub fn matcher_at<'a, 'f: 'a>(query: &str, facts: Option<&'a FactsOf<'f>>, now: i64) -> Option<EntryTest<'a>> {
    matcher_marks(query, facts, None, now)
}

/// Whether a search holds a marks filter, which needs every row's marks read to apply (`RowFacts::ask_all`).
#[must_use]
pub fn has_marks_filter(query: &str) -> bool {
    !Wanted::parse(&terms(&query.to_lowercase())).0.is_empty()
}

/// `matcher_at`, with the rows' marks for `label:`, `tag:`, `comment:` and `has:` (and `!` before them). An entry
/// whose marks aren't read yet (`None`) is asked as one with none; without a reader the marks terms accept every
/// entry (they are left to the search, as a property filter without `facts` is).
#[must_use]
pub fn matcher_marks<'a, 'f: 'a>(
    query: &str,
    facts: Option<&'a FactsOf<'f>>,
    marks: Option<&'a MarksOf<'f>>,
    now: i64,
) -> Option<EntryTest<'a>> {
    let all = terms(&query.to_lowercase());
    if all.is_empty() {
        return None;
    }
    let (wanted, parts) = Wanted::parse(&all);
    let mut tests: Vec<EntryTest<'a>> = Vec::new();
    if let (false, Some(marks)) = (wanted.is_empty(), marks) {
        let none = Marks::default();
        tests.push(Box::new(move |e| wanted.accepts(marks(e).unwrap_or(&none))));
    }
    tests.extend(parts.into_iter().map(|term| -> EntryTest<'a> {
        if let Some(filter) = filter_test(&term, facts, now) {
            return filter;
        }
        if term.contains(['\\', '/']) || term.starts_with("path:") {
            let clean = path_pattern(&term);
            if clean.is_empty() {
                return Box::new(|_| true);
            }
            let slashed = |e: &FileEntry| e.path.to_lowercase().replace('/', "\\");
            if !clean.contains(['*', '?']) {
                return Box::new(move |e| slashed(e).contains(&clean));
            }
            let front = if clean.starts_with('*') { "" } else { "*" };
            let back = if clean.ends_with('*') { "" } else { "*" };
            return match glob_to_regex(&format!("{front}{clean}{back}")) {
                Some(re) => Box::new(move |e| re.is_match(&slashed(e))),
                None => Box::new(|_| false),
            };
        }
        if !term.contains(['*', '?']) {
            return Box::new(move |e| e.lower.contains(&term));
        }
        match glob_to_regex(&term) {
            Some(re) => Box::new(move |e| re.is_match(&e.lower)),
            None => Box::new(|_| false),
        }
    }));
    Some(Box::new(move |e| tests.iter().all(|test| test(e))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A whole number of plain digits, nothing else.
    fn digits(text: &str) -> Option<f64> {
        text.bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| text.parse::<u32>().ok().map(f64::from))
            .flatten()
    }

    /// `5`, or `-` for none.
    fn end(text: &str) -> Option<f64> {
        (text != "-").then(|| f64::from(text.parse::<u32>().unwrap()))
    }

    #[test]
    fn the_fixture_is_answered_as_the_service_answers_it() {
        let text = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/filter-syntax.txt"
        ));
        let mut ran = 0;
        for (n, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let f: Vec<&str> = line.split('|').map(str::trim).collect();
            let at = format!("line {}: {line}", n + 1);
            match f[0] {
                "terms" => {
                    assert_eq!(f.len(), 3, "{at}");
                    let want: Vec<&str> = if f[2].is_empty() {
                        vec![]
                    } else {
                        f[2].split(" ; ").collect()
                    };
                    assert_eq!(terms(f[1]), want, "{at}");
                }
                "range" => {
                    assert_eq!(f.len(), 4, "{at}");
                    let got = match f[1] {
                        "digits" => range(f[2], digits),
                        "seconds" => range(f[2], seconds),
                        other => panic!("{at}: number {other}"),
                    };
                    let got = got.map_or("none".to_string(), |r| {
                        let show = |n: Option<f64>| n.map_or("-".to_string(), |n| format!("{n}"));
                        format!("{}..{}", show(r.min), show(r.max))
                    });
                    assert_eq!(got, f[3], "{at}");
                }
                "holds" => {
                    assert_eq!(f.len(), 5, "{at}");
                    let r = Range {
                        min: end(f[1]),
                        max: end(f[2]),
                    };
                    assert_eq!(r.contains(end(f[3]).unwrap()), f[4] == "yes", "{at}");
                }
                other => panic!("{at}: case {other}"),
            }
            ran += 1;
        }
        assert!(ran >= 75, "only {ran} cases ran");
    }
}
