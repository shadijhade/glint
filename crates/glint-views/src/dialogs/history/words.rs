//! A change in words: what happened, where it was, and the day and time it is shown under.

use super::{BIN_DIR, DAY};
use crate::kit::isolate_name;
use crate::kit::prelude::*;
use crate::platform::local_time::local_system_time;
use crate::t;
use glint_core::index::{HistoryEvent, HistoryKind as Kind};
use glint_model::calendar::days_from_civil;
use glint_model::format::{format_count, plural};
use glint_model::num::usize_from_u64;
use glint_model::paths::{base_name, parent_path};
use glint_win::locale::{Locale, Moment, Seconds};

/// A count in the user's own grouping.
pub(super) fn count_text(n: u32) -> String {
    format_count(usize::try_from(n).unwrap_or(usize::MAX))
}

/// `name`, and for a folder deleted with things in it how many: "old and 3 items in it".
fn with_items(name: &str, e: &HistoryEvent) -> String {
    if e.dir && e.items > 0 {
        t!(
            "{name} and {items} in it",
            name = name,
            items = plural(usize_from_u64(u64::from(e.items)), "item")
        )
        .to_string()
    } else {
        name.to_string()
    }
}

/// "3 more items", for a burst: what else went from one folder.
fn more_text(items: u32) -> String {
    plural(usize_from_u64(u64::from(items)), "more item")
}

/// The name and the place a change is shown with: "report.docx → final.docx" and the folder, or the file and "from →
/// to". Text is translated; the paths are as Windows gives them.
pub(super) fn describe(e: &HistoryEvent) -> (String, String) {
    match e.kind {
        Kind::Renamed => (
            // For translators: a name or a folder before a change and after it, as "a.txt → b.txt".
            t!(
                "{old} → {new}",
                old = isolate_name(base_name(&e.path)),
                new = isolate_name(base_name(e.to.as_deref().unwrap_or("")))
            )
            .to_string(),
            parent_path(&e.path),
        ),
        Kind::Moved => (
            base_name(&e.path).to_string(),
            // For translators: a name or a folder before a change and after it, as "a.txt → b.txt".
            t!(
                "{old} → {new}",
                old = isolate_name(parent_path(&e.path)),
                new = isolate_name(parent_path(e.to.as_deref().unwrap_or("")))
            )
            .to_string(),
        ),
        Kind::Recycled => (
            with_items(base_name(&e.path), e),
            t!("To the Recycle Bin from {folder}", folder = parent_path(&e.path)).to_string(),
        ),
        Kind::Restored => {
            let at = e.to.as_deref().unwrap_or(e.path.as_str());
            (
                base_name(at).to_string(),
                t!("Back in {folder}", folder = parent_path(at)).to_string(),
            )
        }
        Kind::Emptied if e.burst => (more_text(e.items), t!("Deleted from the Recycle Bin").to_string()),
        Kind::Emptied => match e.was.as_deref() {
            Some(was) => (
                with_items(base_name(was), e),
                t!(
                    "Deleted from the Recycle Bin; it was in {folder}",
                    folder = parent_path(was)
                )
                .to_string(),
            ),
            None => (
                with_items(base_name(&e.path), e),
                t!("Deleted from the Recycle Bin").to_string(),
            ),
        },
        Kind::Deleted if e.burst => (
            more_text(e.items),
            t!("Deleted in {folder}", folder = e.path.clone()).to_string(),
        ),
        Kind::Deleted => (with_items(base_name(&e.path), e), parent_path(&e.path)),
    }
}

/// The folder to open for something no longer there: the one it was in (for a burst, the folder it went from). None for
/// an emptied item whose old place isn't known.
pub(super) fn old_folder(e: &HistoryEvent) -> Option<String> {
    if e.burst {
        return Some(e.path.clone());
    }
    match e.kind {
        Kind::Emptied => e.was.as_deref().map(parent_path),
        _ => Some(parent_path(&e.path)),
    }
}

/// Whether `path` is inside a drive's Recycle Bin ("C:\$Recycle.Bin\…", any case): nowhere to show, since it's
/// restored from there.
pub(super) fn in_recycle_bin(path: &str) -> bool {
    let bytes = path.as_bytes();
    bytes.len() > 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && bytes[2] == b'\\'
        && path
            .get(3..)
            .and_then(|rest| rest.get(..BIN_DIR.len()))
            .is_some_and(|folder| folder.eq_ignore_ascii_case(BIN_DIR))
}

/// A heading for the day `ms` falls on, judged against `now`: Today, Yesterday, or the date alone in Windows'
/// long form. Days are local.
pub(super) fn day_heading(ms: i64, now: i64) -> SharedString {
    match local_day(now) - local_day(ms) {
        0 => t!("Today"),
        1 => t!("Yesterday"),
        _ => long_date(ms).into(),
    }
}

/// Which local day `ms` falls on, counted from 1970-01-01. A time Windows can't convert counts by UTC.
pub(super) fn local_day(ms: i64) -> i64 {
    match local_system_time(ms) {
        Some(t) => days_from_civil(i64::from(t.wYear), i64::from(t.wMonth), i64::from(t.wDay)),
        None => ms.div_euclid(DAY),
    }
}

/// Windows' own picture of a date (`long`) or of a time without seconds, for a locale (`None` is the user's).
pub(super) fn windows_text(
    st: &windows::Win32::Foundation::SYSTEMTIME,
    locale: Option<&str>,
    long: bool,
) -> Option<String> {
    let moment = Moment {
        year: st.wYear,
        month: st.wMonth,
        day_of_week: st.wDayOfWeek,
        day: st.wDay,
        hour: st.wHour,
        minute: st.wMinute,
        second: st.wSecond,
    };
    let locale = Locale::new(locale);
    let text = if long {
        locale.long_date(&moment)
    } else {
        locale.time(&moment, Seconds::Hidden)
    };
    text.ok()
}

/// The date alone in Windows' long form ("Saturday, October 3, 2026"), for an older day's heading.
pub(super) fn long_date(ms: i64) -> String {
    local_system_time(ms)
        .and_then(|st| windows_text(&st, None, true))
        .unwrap_or_default()
}

/// The time alone as Windows writes it ("4:15 PM"), for a change's row.
pub(super) fn time_of_day(ms: i64) -> String {
    local_system_time(ms)
        .and_then(|st| windows_text(&st, None, false))
        .unwrap_or_default()
}
