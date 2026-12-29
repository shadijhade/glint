//! Helpers shared by every archive format that Glint writes. They gather files and folders from the disk under their
//! names in the archive, make the `.glint-marks` from their marks, date zip entries, and read files with progress and
//! Cancel.

use super::compress::Error;
use super::staging::Packed;
use super::tree::clean_path;
use super::{Skipped, stream};
use crate::fsx;
use glint_model::marks::BESIDE_NAME;
use glint_model::marks::lines::{Beside, Line, write_beside};
use glint_model::paths::into_text;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime};

/// Set only by the ignored measurement, to time a zip without the marks' step.
/// A static, as the measurement can't hand it to the zip's steps.
#[cfg(test)]
pub(super) static SKIP_MARKS: AtomicBool = AtomicBool::new(false);

/// One thing to put in the archive.
pub(super) struct Item {
    /// Where it is on the disk.
    pub(super) path: PathBuf,
    /// Its name in the archive, with `/` between folders and at the end of a folder's.
    pub(super) name: String,
    pub(super) dir: bool,
    pub(super) size: u64,
    /// When a file was last written. None for a folder, or when Windows didn't say.
    pub(super) modified: Option<SystemTime>,
}

/// A path that was asked for, as it was gathered.
pub(super) struct Top {
    pub(super) path: PathBuf,
    /// Its place in [`Gathered::items`]: its own item, then everything under it. Empty for a path that was left out, a
    /// link to a folder or a `.glint-marks`.
    items: Range<usize>,
    /// Whether those are all that is at the path. A link to a folder is left out, and so is what can't be read, and a
    /// name that isn't text is in the archive with other characters.
    pub(super) complete: bool,
}

/// What goes into an archive: each path that was asked for with everything under it, and what was left out.
#[derive(Default)]
pub(super) struct Gathered {
    pub(super) items: Vec<Item>,
    pub(super) tops: Vec<Top>,
    pub(super) skipped: Vec<Skipped>,
}

/// Gathers each of `paths` with everything under it, named from the folder it's in. An item's name in the archive is
/// text, as the zip and tar formats keep names in UTF-8 and the 7z writer takes a `String`.
pub(super) fn gather(paths: &[PathBuf]) -> Gathered {
    let mut gathered = Gathered::default();
    for path in paths {
        let start = gathered.items.len();
        let own = path.file_name().unwrap_or(path.as_os_str());
        let read = gathered.take(path, into_text(own));
        gathered.tops.push(Top {
            path: path.clone(),
            items: start..gathered.items.len(),
            complete: read && own.to_str().is_some(),
        });
    }
    gathered
}

impl Gathered {
    /// Takes what is at `path`, as `name` in the archive, with everything under it, and says whether that was all of it.
    /// A junction or a symlinked folder isn't followed, as it can lead back up, or anywhere. A folder that is kept in a
    /// cloud is no link, though Windows marks it alike.
    fn take(&mut self, path: &Path, name: String) -> bool {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) => return self.leave_out(path, &e),
        };
        if meta.is_symlink() && path.is_dir() {
            return false;
        }
        if meta.is_dir() {
            self.items.push(Item {
                path: path.into(),
                name: format!("{name}/"),
                dir: true,
                size: 0,
                modified: None,
            });
            let entries = match fs::read_dir(path) {
                Ok(entries) => entries,
                Err(e) => return self.leave_out(path, &e),
            };
            return entries.fold(true, |all, entry| match entry {
                Ok(entry) => {
                    let own = entry.file_name();
                    let is_text = own.to_str().is_some();
                    self.take(&entry.path(), format!("{name}/{}", into_text(own))) && is_text && all
                }
                Err(e) => self.leave_out(path, &e),
            });
        }
        // A .glint-marks on disk is not copied: the archive's own is made from the items that are there.
        let own = name.rsplit('/').next().unwrap_or(&name);
        if own.eq_ignore_ascii_case(BESIDE_NAME) {
            return true;
        }
        let meta = fs::metadata(path).ok();
        self.items.push(Item {
            path: path.into(),
            name,
            dir: false,
            size: meta.as_ref().map_or(0, fs::Metadata::len),
            modified: meta.and_then(|meta| meta.modified().ok()),
        });
        true
    }

    /// Notes that something at `path` was left out because of `error`, so not all of it was taken.
    fn leave_out(&mut self, path: &Path, error: &std::io::Error) -> bool {
        self.skipped.push(left_out(path, error));
        false
    }

    /// The items of `top`, its own first.
    pub(super) fn items_of(&self, top: &Top) -> &[Item] {
        self.items.get(top.items.clone()).unwrap_or_default()
    }

    /// The bytes of all the files.
    pub(super) fn bytes(&self) -> u64 {
        self.items.iter().map(|item| item.size).sum()
    }

    /// Gives what was asked for its names in the archive's folder `place`, which is its path as the archive has it, or
    /// nothing for the archive's top. A name that is `taken` there (in lowercase) gets the next free number, as a new file
    /// on disk does ("report (2).pdf"), and so does one that an item before it has. What a folder holds moves with it.
    pub(super) fn name_in(&mut self, place: &str, mut taken: HashSet<String>) {
        // The number that each name in lowercase was last given, so that thousands of one name don't each count from one.
        let mut given: HashMap<String, u32> = HashMap::new();
        for top in &self.tops {
            let Some(items) = self.items.get_mut(top.items.clone()) else {
                continue;
            };
            let Some(first) = items.first() else { continue };
            let name = first.name.trim_end_matches('/').to_string();
            let kind = if first.dir {
                fsx::NewItem::Folder
            } else {
                fsx::NewItem::File
            };
            // Numbering a name that is text keeps it text.
            let numbered = |n| into_text(fsx::numbered(&name, kind, n));
            let last = given.entry(name.to_lowercase()).or_insert(0);
            // There are fewer names than numbers, so one is always free.
            let number = (*last + 1..u32::MAX)
                .find(|&n| !taken.contains(&numbered(n).to_lowercase()))
                .unwrap_or(1);
            *last = number;
            let free = numbered(number);
            taken.insert(free.to_lowercase());
            let own = if place.is_empty() {
                free
            } else {
                format!("{place}/{free}")
            };
            if own != name {
                for item in items {
                    if let Some(rest) = item.name.strip_prefix(name.as_str()) {
                        item.name = format!("{own}{rest}");
                    }
                }
            }
        }
    }

    /// What came of packing it into `archive`, which holds `whole` of the paths that were asked for whole.
    pub(super) fn packed(self, archive: String, whole: Vec<PathBuf>) -> Packed {
        let own = self.tops.iter().filter_map(|top| self.items_of(top).first());
        Packed {
            items: own
                .map(|item| format!("{archive}\\{}", clean_path(&item.name).join("\\")))
                .collect(),
            bytes: self.bytes(),
            archive,
            skipped: self.skipped,
            whole,
        }
    }
}

/// What was left out of the archive and why. The path is text, as the window shows it.
pub(super) fn left_out(path: &Path, error: &std::io::Error) -> Skipped {
    Skipped {
        path: into_text(path),
        reason: fsx::words(error),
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
/// the tab. What is read can come to a little more than the total, as parts of an archive are read twice, and is reported
/// as all of it.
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
            (self.progress)(done.min(self.total), self.total);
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

/// Reads a file into an archive, or an archive back, counting what it read in a [`Tally`] and stopping on its Cancel.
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
