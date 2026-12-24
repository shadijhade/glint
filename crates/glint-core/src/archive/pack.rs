//! Helpers shared by every archive format that Glint writes. They gather files and folders from the disk under their
//! names in the archive, make the `.glint-marks` from their marks, date zip entries, and read files with progress and
//! Cancel.

use super::compress::Error;
use super::{Skipped, stream};
use glint_model::marks::BESIDE_NAME;
use glint_model::marks::lines::{Beside, Line, write_beside};
use glint_model::paths::into_text;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime};

/// Set only by the ignored measurement, to time a zip without the marks' step.
/// A static, as the measurement can't hand it to the zip's steps.
#[cfg(test)]
pub(super) static SKIP_MARKS: AtomicBool = AtomicBool::new(false);

/// One thing to put in the zip: where it is, its name in the zip (`/` between folders, a folder's
/// ending in `/`), and its size.
pub(super) struct Item {
    pub(super) path: PathBuf,
    pub(super) name: String,
    pub(super) dir: bool,
    pub(super) size: u64,
}

/// Each of `paths` with everything under it, named from the folder it's in. A junction or a symlinked
/// folder isn't followed (it can lead back up, or anywhere).
fn gather(path: &Path, name: String, out: &mut Vec<Item>, skipped: &mut Vec<Skipped>) {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(e) => return skipped.push(left_out(path, &e)),
    };
    let link = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0; // FILE_ATTRIBUTE_REPARSE_POINT
    if meta.is_dir() || (link && path.is_dir()) {
        if link {
            return;
        }
        out.push(Item {
            path: path.into(),
            name: format!("{name}/"),
            dir: true,
            size: 0,
        });
        match fs::read_dir(path) {
            Ok(entries) => {
                for entry in entries.flatten() {
                    let inside = format!("{name}/{}", into_text(entry.file_name()));
                    gather(&entry.path(), inside, out, skipped);
                }
            }
            Err(e) => skipped.push(left_out(path, &e)),
        }
    } else {
        let size = fs::metadata(path).map_or(0, |m| m.len());
        out.push(Item {
            path: path.into(),
            name,
            dir: false,
            size,
        });
    }
}

/// What was left out of the archive and why. The path is text, as the window shows it.
pub(super) fn left_out(path: &Path, error: &std::io::Error) -> Skipped {
    Skipped {
        path: into_text(path),
        reason: crate::fsx::words(error),
    }
}

/// The zip's date for a file: local time, as the format keeps it (1980 to 2107).
pub(super) fn zip_time(modified: SystemTime) -> Option<zip::DateTime> {
    let since = modified.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    let local = glint_win::time::local_time(i64::try_from(since.as_millis()).ok()?).ok()?;
    zip::DateTime::from_date_and_time(
        local.wYear,
        u8::try_from(local.wMonth).ok()?,
        u8::try_from(local.wDay).ok()?,
        u8::try_from(local.wHour).ok()?,
        u8::try_from(local.wMinute).ok()?,
        u8::try_from(local.wSecond).ok()?,
    )
    .ok()
}

/// The marks of `items` as `.glint-marks` lines, keyed by the folder of the archive that each line goes in ("" for its
/// top). A line names its item within that folder, so a folder's own marks go in its parent's lines. Items with no
/// marks have no line.
pub(super) fn marks_lines(items: &[Item]) -> BTreeMap<&str, Vec<Line>> {
    let mut folders: BTreeMap<&str, Vec<Line>> = BTreeMap::new();
    #[cfg(test)]
    if SKIP_MARKS.load(Ordering::Relaxed) {
        return folders;
    }
    // Marks take paths as text.
    let paths: Vec<String> = items.iter().map(|i| into_text(&i.path)).collect();
    for (item, marks) in items.iter().zip(crate::marks::read_many(&paths)) {
        if !marks.is_empty() {
            let name = item.name.trim_end_matches('/');
            let (folder, leaf) = name.rsplit_once('/').unwrap_or(("", name));
            folders.entry(folder).or_default().push(Line {
                name: leaf.into(),
                marks,
                ..Default::default()
            });
        }
    }
    folders
}

/// The `.glint-marks` entry of each folder in `lines` (from [`marks_lines`]), as (its name in the archive, its bytes).
pub(super) fn marks_entries(lines: BTreeMap<&str, Vec<Line>>) -> Vec<(String, Vec<u8>)> {
    lines
        .into_iter()
        .map(|(folder, lines)| {
            marks_entry(
                folder,
                &Beside {
                    version: 1,
                    lines,
                    ..Default::default()
                },
            )
        })
        .collect()
}

/// The `.glint-marks` entry of `folder` ("" for the archive's top) holding `beside`, as (its name, its bytes).
pub(super) fn marks_entry(folder: &str, beside: &Beside) -> (String, Vec<u8>) {
    let name = if folder.is_empty() {
        BESIDE_NAME.to_string()
    } else {
        format!("{folder}/{BESIDE_NAME}")
    };
    (name, write_beside(beside).into_bytes())
}

/// Hidden and archive: the MS-DOS attributes of a `.glint-marks` entry (zip, 7z).
pub(super) const HIDDEN_ENTRY: u32 = 0x22;

/// What goes into the archive: each of `paths` with everything under it, and what was left out of it. An item's name
/// in the archive is text, as the zip and tar formats keep names in UTF-8 and the 7z writer takes a `String`.
pub(super) fn items_of(paths: &[PathBuf]) -> (Vec<Item>, Vec<Skipped>) {
    let mut items = Vec::new();
    let mut skipped = Vec::new();
    for path in paths {
        let name = into_text(path.file_name().unwrap_or(path.as_os_str()));
        gather(path, name, &mut items, &mut skipped);
    }
    // A .glint-marks on disk is not copied: the archive's own is made from the items that are there.
    items.retain(|i| {
        i.dir
            || !i
                .name
                .rsplit('/')
                .next()
                .is_some_and(|n| n.eq_ignore_ascii_case(BESIDE_NAME))
    });
    (items, skipped)
}

/// Fails when there are files to add but none of them was read.
///
/// # Errors
///
/// `Error::NoneRead` with the first file that was left out, or `Error::NothingRead` when none was.
pub(super) fn check_read(written: usize, items: &[Item], skipped: &[Skipped]) -> Result<(), Error> {
    if written > 0 || items.iter().all(|i| i.dir) {
        return Ok(());
    }
    Err(skipped.first().cloned().map_or(Error::NothingRead, Error::NoneRead))
}

/// The progress of writing an archive in bytes done of the total, reported at most every 100 ms, with the Cancel of
/// the tab.
pub(super) struct Tally<'a> {
    done: Cell<u64>,
    total: u64,
    reported: Cell<Instant>,
    cancel: &'a AtomicBool,
    progress: &'a dyn Fn(u64, u64),
}

impl<'a> Tally<'a> {
    pub(super) fn new(total: u64, cancel: &'a AtomicBool, progress: &'a dyn Fn(u64, u64)) -> Tally<'a> {
        Tally {
            done: Cell::new(0),
            total,
            reported: Cell::new(Instant::now()),
            cancel,
            progress,
        }
    }

    /// Counts `n` more bytes done.
    pub(super) fn add(&self, n: u64) {
        let done = self.done.get() + n;
        self.done.set(done);
        if self.reported.get().elapsed().as_millis() >= 100 {
            (self.progress)(done, self.total);
            self.reported.set(Instant::now());
        }
    }

    /// Whether the tab has cancelled.
    pub(super) fn stopped(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// `e`, or [`Error::Cancelled`] once the tab has cancelled, as a read that Cancel stopped fails like any other.
    pub(super) fn cancelled_or(&self, e: impl Into<Error>) -> Error {
        if self.stopped() { Error::Cancelled } else { e.into() }
    }

    /// Reports the whole total as done.
    pub(super) fn finish(&self) {
        (self.progress)(self.total, self.total);
    }
}

/// Reads a file into an archive, counting what it read in a [`Tally`] and stopping on its Cancel.
pub(super) struct Counted<'a, R> {
    pub(super) inner: R,
    pub(super) tally: &'a Tally<'a>,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.tally.stopped() {
            return Err(stream::stopped());
        }
        let n = self.inner.read(buf)?;
        self.tally.add(n as u64);
        Ok(n)
    }
}

/// An archive being copied is read where its entries are, and only what is read counts.
impl<R: Seek> Seek for Counted<'_, R> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_time_goes_in_a_zip_as_this_pcs_local_time_from_1980() {
        use chrono::{Datelike, Timelike};
        // 2023-11-14 22:13:20.250 UTC: an even second, as a zip keeps them.
        let modified = SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(1_700_000_000_250);
        let local = chrono::DateTime::<chrono::Local>::from(modified);
        let time = zip_time(modified).expect("a time a zip keeps");
        let date = (
            u16::try_from(local.year()).unwrap(),
            u8::try_from(local.month()).unwrap(),
            u8::try_from(local.day()).unwrap(),
        );
        assert_eq!((time.year(), time.month(), time.day()), date);
        let clock = (
            u8::try_from(local.hour()).unwrap(),
            u8::try_from(local.minute()).unwrap(),
            u8::try_from(local.second()).unwrap(),
        );
        assert_eq!((time.hour(), time.minute(), time.second()), clock);
        assert!(zip_time(SystemTime::UNIX_EPOCH).is_none(), "before 1980");
    }
}
