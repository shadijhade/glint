//! A change in words: what happened, where it was, and the day and time it is shown under.

use super::*;

/// A count in the user's own grouping.
pub(super) fn count_text(n: u32) -> String {
    format_count(usize::try_from(n).unwrap_or(usize::MAX))
}

/// " and 3 items in it", for a folder deleted with things in it.
pub(super) fn items_in_text(items: u32) -> String {
    if items == 1 {
        t!("and {n} item in it", n = count_text(items)).to_string()
    } else {
        t!("and {n} items in it", n = count_text(items)).to_string()
    }
}

/// "3 more items", for a burst: what else went from one folder.
pub(super) fn more_text(items: u32) -> String {
    if items == 1 {
        t!("{n} more item", n = count_text(items)).to_string()
    } else {
        t!("{n} more items", n = count_text(items)).to_string()
    }
}

/// The name and the place a change is shown with: "report.docx → final.docx" and the folder, or the file and "from →
/// to". Text is translated; the paths are as Windows gives them.
pub fn describe(e: &HistoryEvent) -> (String, String) {
    let in_it = if e.dir && e.items > 0 {
        format!(" {}", items_in_text(e.items))
    } else {
        String::new()
    };
    match e.kind {
        Kind::Renamed => (
            format!("{} → {}", base_name(&e.path), base_name(e.to.as_deref().unwrap_or(""))),
            parent_path(&e.path),
        ),
        Kind::Moved => (
            base_name(&e.path).to_string(),
            format!(
                "{} → {}",
                parent_path(&e.path),
                parent_path(e.to.as_deref().unwrap_or(""))
            ),
        ),
        Kind::Recycled => (
            format!("{}{in_it}", base_name(&e.path)),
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
                format!("{}{in_it}", base_name(was)),
                t!(
                    "Deleted from the Recycle Bin; it was in {folder}",
                    folder = parent_path(was)
                )
                .to_string(),
            ),
            None => (
                format!("{}{in_it}", base_name(&e.path)),
                t!("Deleted from the Recycle Bin").to_string(),
            ),
        },
        Kind::Deleted if e.burst => (
            more_text(e.items),
            t!("Deleted in {folder}", folder = e.path.clone()).to_string(),
        ),
        Kind::Deleted => (format!("{}{in_it}", base_name(&e.path)), parent_path(&e.path)),
    }
}

/// The folder to open for something no longer there: the one it was in (for a burst, the folder it went from). None for
/// an emptied item whose old place isn't known.
pub fn old_folder(e: &HistoryEvent) -> Option<String> {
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
    use windows::Win32::Globalization::{DATE_LONGDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
    use windows::core::PCWSTR;
    let name = locale.map(glint_model::paths::nul_terminated);
    let name = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    let ask = |buf: Option<&mut [u16]>| -> i32 {
        // SAFETY: `st` lives across the call; the locale name is NULL or a NUL-terminated buffer kept alive by
        // `locale`'s copy above; the picture and calendar are NULL (Windows' own); `buf` is None or a writable
        // slice whose length Windows is told.
        unsafe {
            if long {
                GetDateFormatEx(
                    name,
                    DATE_LONGDATE,
                    Some(std::ptr::from_ref(st)),
                    PCWSTR::null(),
                    buf,
                    PCWSTR::null(),
                )
            } else {
                GetTimeFormatEx(name, TIME_NOSECONDS, Some(std::ptr::from_ref(st)), PCWSTR::null(), buf)
            }
        }
    };
    let needed = usize::try_from(ask(None)).ok().filter(|&n| n > 0)?;
    let mut buf = vec![0u16; needed];
    let written = usize::try_from(ask(Some(buf.as_mut_slice()))).ok()?;
    // The count includes the terminating NUL, which is not part of the text.
    String::from_utf16(buf.get(..written.min(needed).saturating_sub(1))?).ok()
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
