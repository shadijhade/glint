//! Adding files and folders to an existing zip or 7z, at its top or in a folder of it. A new archive is written next to
//! it under a temp name, with the original's entries copied as they are stored, then the new items packed as Compress
//! packs them, and the `.glint-marks` of the folder they go in merged with theirs. Only once the new archive reads back
//! as written, and no other program has written the original meanwhile, does `ReplaceFileW` put it in the original's
//! place, so a failure or Cancel leaves the archive as it was.

mod place;
mod sevenz;

use super::compress::{Error as CompressError, zip_items, zip_marks};
use super::extract::read_failure;
use super::pack::{Counted, Gathered, Item, Tally, check_read, gather, marks_entries, marks_entry, marks_lines};
use super::read::{Format, MAX_ENTRIES, zip_failure, zip_name};
use super::staging::{AddRequest, Packed};
use super::whole::held_whole;
use super::{Damage, Failure, Skipped, is_inside, locate};
use crate::fsx::{self, Transient};
use crate::said;
use glint_model::english;
use glint_model::marks::lines::{BESIDE_MAX_BYTES, Beside, read_beside};
use glint_model::paths::into_text;
use place::Place;
use std::cell::Cell;
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, IntoInnerError, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, SystemTime};
use zip::read::ZipFileEntry;
use zip::result::ZipError;
use zip::{ZipArchive, ZipWriter};

/// Why files couldn't be added to an archive, in the interface's language. An archive that can't be read fails with a
/// [`Failure`] instead, and a new archive that can't be written with a [`CompressError`].
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The archive is in a format Glint reads but doesn't add to.
    #[error("{}", said(english!("Glint can add files only to a zip or a 7z archive"), &[]))]
    Unsupported(Format),
    /// An entry of the archive, or a 7z's list of files, is password-protected, which the new archive couldn't keep.
    #[error("{}", said(english!("Files can't be added to a password-protected archive"), &[]))]
    Encrypted,
    /// The archive file is read-only.
    #[error("{}", said(english!("The archive is read-only"), &[]))]
    ReadOnly,
    /// A path to add is the archive, a folder that holds it, or something in it.
    #[error("{}", said(english!("An archive can't be added to itself"), &[]))]
    Itself,
    /// The zip lists two entries under one name, and a copy would keep only one of them.
    #[error("{}", said(english!("The archive lists two files under one name, so adding to it would lose one"), &[]))]
    SameNames,
    /// The `.glint-marks` of the folder that files are added to goes past the caps of what is read. A merged one would
    /// lose the lines past them, and a line there may mark a new item that takes its name.
    #[error("{}", said(english!("The archive's marks file is too big to change, so nothing was added"), &[]))]
    MarksTooBig,
    /// The `.glint-marks` of the folder that files are added to isn't UTF-8. A merged one would write its lines with
    /// replacement characters.
    #[error(
        "{}",
        said(english!("The archive's marks file isn't text Glint can read, so nothing was added"), &[])
    )]
    MarksNotText,
    /// The new archive didn't read back as it was written.
    #[error(
        "{}",
        said(english!("The new archive didn't read back as it was written, so the archive was left as it was"), &[])
    )]
    Mismatch,
    /// Another program wrote the archive while the new one was written, which would have lost that write.
    #[error(
        "{}",
        said(english!("The archive changed while files were added to it, so it was left as it was"), &[])
    )]
    Changed,
    /// The new archive couldn't take the original's place. Windows' text for why goes in as it gives it.
    #[error(
        "{}",
        said(english!("The new archive couldn't take the old one's place: {error}"), &[("error", &.0.to_string())])
    )]
    Swap(io::Error),
}

/// What writing the new archive into its temp file failed with, until it becomes a [`super::Error`].
#[derive(Debug)]
enum WriteError {
    /// The new archive couldn't be written, or the tab cancelled.
    Pack(CompressError),
    /// The original couldn't be read while it was copied.
    Source(Failure),
    /// The new archive didn't read back as written, or couldn't be swapped in.
    Add(Error),
}

/// Only a swap refused while another program holds the archive may get through when tried again. An archive that
/// changed stays changed.
impl Transient for WriteError {
    fn is_transient(&self) -> bool {
        matches!(self, WriteError::Add(Error::Swap(e)) if e.is_transient())
    }
}

impl From<CompressError> for WriteError {
    fn from(e: CompressError) -> Self {
        WriteError::Pack(e)
    }
}

impl From<io::Error> for WriteError {
    fn from(e: io::Error) -> Self {
        WriteError::Pack(CompressError::Io(e))
    }
}

impl From<WriteError> for super::Error {
    fn from(e: WriteError) -> Self {
        match e {
            WriteError::Pack(e) => e.into(),
            WriteError::Source(e) => e.into(),
            WriteError::Add(e) => e.into(),
        }
    }
}

/// The archives that files are being added to, by their real paths, and what says that one of them is done.
static TURNS: (Mutex<BTreeSet<PathBuf>>, Condvar) = (Mutex::new(BTreeSet::new()), Condvar::new());

/// A turn at one archive. Of two jobs that add to it at the same time, neither would have in its new archive what the
/// other adds, so the later one waits until the earlier one is done.
#[derive(Debug)]
struct Turn(PathBuf);

impl Turn {
    /// How long a job that waits goes without looking whether it was stopped.
    const LOOKS: Duration = Duration::from_millis(100);

    /// Waits for the turn at the archive whose real path is `archive`.
    ///
    /// # Errors
    ///
    /// [`Failure::Cancelled`] when `cancel` is set before the turn comes.
    fn at(archive: PathBuf, cancel: &AtomicBool) -> Result<Self, Failure> {
        let (turns, done) = &TURNS;
        let mut taken = turns.lock().unwrap_or_else(PoisonError::into_inner);
        while taken.contains(&archive) {
            if cancel.load(Ordering::Relaxed) {
                return Err(Failure::Cancelled);
            }
            (taken, _) = done
                .wait_timeout(taken, Self::LOOKS)
                .unwrap_or_else(PoisonError::into_inner);
        }
        taken.insert(archive.clone());
        Ok(Self(archive))
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let (turns, done) = &TURNS;
        turns.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.0);
        done.notify_all();
    }
}

/// Adds what `request` asks for to its zip or 7z, reporting (bytes read, bytes in all) as it goes and stopping when
/// `cancel` is set. While another job adds to the same archive, this one waits.
///
/// # Errors
///
/// When the archive can't be added to (see [`Error`]) or read, or has no such folder, a path is inside another archive,
/// nothing that was asked for could be read, the new archive can't be written, or `cancel` is set. The archive is then
/// as it was.
pub(super) fn add_to(
    request: &AddRequest,
    cancel: &AtomicBool,
    progress: &dyn Fn(u64, u64),
) -> Result<Packed, super::Error> {
    let archive = &request.archive;
    let _turn = Turn::at(refuse(&request.paths, archive)?, cancel)?;
    // Taken before the archive is read, so that a write by another program while files are added is found.
    let stamp = Stamp::of(archive).map_err(Failure::from)?;
    let format = format_of(archive)?;
    if !matches!(format, Format::Zip | Format::SevenZ) {
        return Err(Error::Unsupported(format).into());
    }
    let gathered = gather(&request.paths);
    if gathered.items.is_empty() {
        let unread = gathered.skipped.into_iter().next();
        return Err(unread
            .map_or(CompressError::NothingRead, CompressError::NoneRead)
            .into());
    }
    let adding = Adding {
        request,
        stamp,
        gathered,
        cancel,
        progress,
    };
    if format == Format::Zip {
        adding.into_zip()
    } else {
        adding.into_7z()
    }
}

/// Refuses an archive inside another one or read-only, and a path to add that is the archive, holds it, or is inside
/// an archive. Gives the archive's real path.
///
/// # Errors
///
/// [`fsx::Error::ReadOnlyArchive`] for an archive inside another or a path inside another archive, [`Error::ReadOnly`],
/// [`Error::Itself`], or a failure to find the archive.
fn refuse(paths: &[PathBuf], archive: &Path) -> Result<PathBuf, super::Error> {
    // Paths into archives are text.
    if is_inside(&into_text(archive)) {
        return Err(fsx::Error::ReadOnlyArchive.into());
    }
    if fs::metadata(archive).map_err(Failure::from)?.permissions().readonly() {
        return Err(Error::ReadOnly.into());
    }
    // Real paths, so that another spelling of the archive's (a short name, a link on the way) is found too.
    let real = fs::canonicalize(archive).map_err(Failure::from)?;
    for path in paths {
        if let Some(found) = locate(&into_text(path))
            && !found.inner.is_empty()
        {
            let ours = fs::canonicalize(&found.outer).is_ok_and(|outer| outer == real);
            return Err(if ours {
                Error::Itself.into()
            } else {
                fsx::Error::ReadOnlyArchive.into()
            });
        }
        if fs::canonicalize(path).is_ok_and(|path| real.starts_with(path)) {
            return Err(Error::Itself.into());
        }
    }
    Ok(real)
}

/// The archive's format, by its first bytes.
///
/// # Errors
///
/// When it can't be read, or isn't an archive Glint reads.
fn format_of(archive: &Path) -> Result<Format, super::Error> {
    let mut head = Vec::with_capacity(4096);
    File::open(archive)
        .and_then(|f| f.take(4096).read_to_end(&mut head))
        .map_err(Failure::from)?;
    Format::detect(&head).ok_or(super::Error::NotAnArchive)
}

/// The `.glint-marks` entries of the folder that files are added to, read as one.
#[derive(Debug)]
struct OldMarks {
    /// Their lines, and the lines that can't be read, which a merge keeps as they are.
    beside: Beside,
    /// Whether an entry isn't UTF-8. Its lines are read with replacement characters, enough to tell the names they
    /// mark, and a merge that would write them is refused.
    not_text: bool,
}

impl OldMarks {
    /// The entries with `texts`, each read to one byte past the cap ([`MARKS_READ`]). None when the folder has none.
    fn read(texts: Vec<Vec<u8>>) -> Option<OldMarks> {
        let mut read = texts.into_iter().map(|text| match String::from_utf8(text) {
            Ok(text) => OldMarks {
                beside: read_beside(&text),
                not_text: false,
            },
            Err(error) => OldMarks {
                beside: read_beside(&String::from_utf8_lossy(error.as_bytes())),
                not_text: true,
            },
        });
        let mut old = read.next()?;
        for more in read {
            old.beside.lines.extend(more.beside.lines);
            old.beside.unread.extend(more.beside.unread);
            old.beside.refused += more.beside.refused;
            old.beside.past_caps |= more.beside.past_caps;
            old.not_text |= more.not_text;
        }
        Some(old)
    }
}

/// How much of a `.glint-marks` entry is read: one byte past the cap, so one that goes past it is told
/// ([`Beside::past_caps`]).
const MARKS_READ: u64 = BESIDE_MAX_BYTES as u64 + 1;

/// `.glint-marks` entries to write, each as its path in the archive and its text.
type MarksEntries = Vec<(String, Vec<u8>)>;

/// The `.glint-marks` entries that the new `items` bring, the one of the folder `place` they go in merged with its `old`
/// ones, and whether those give way to it. An old line for a name that a new item takes goes, as it would mark that item.
///
/// # Errors
///
/// [`Error::MarksTooBig`] when the `old` ones go past the caps of what is read, and [`Error::MarksNotText`] when they
/// aren't UTF-8 and the merged entry would take their place.
fn merged_marks(items: &[Item], place: &Place, old: Option<OldMarks>) -> Result<(MarksEntries, bool), Error> {
    let (mut beside, not_text) = old.map_or_else(|| (Beside::default(), false), |old| (old.beside, old.not_text));
    if beside.past_caps {
        return Err(Error::MarksTooBig);
    }
    let mut lines = marks_lines(items);
    let added = lines.remove(place.stored()).unwrap_or_default();
    let taken = place.names(items.iter().map(|i| i.name.as_str()));
    let before = beside.lines.len();
    beside.lines.retain(|line| !taken.contains(&line.name.to_lowercase()));
    let replaced = !added.is_empty() || beside.lines.len() != before;
    if replaced && not_text {
        return Err(Error::MarksNotText);
    }
    beside.lines.extend(added);
    let mut entries = marks_entries(lines);
    if replaced && !beside.lines.is_empty() {
        entries.insert(0, marks_entry(place.stored(), &beside));
    }
    Ok((entries, replaced))
}

/// The size and last-write time of a file, which a write to it changes.
#[derive(Debug, PartialEq, Eq)]
struct Stamp(u64, SystemTime);

impl Stamp {
    /// The stamp of the file at `path`.
    ///
    /// # Errors
    ///
    /// When its metadata can't be read.
    fn of(path: &Path) -> io::Result<Stamp> {
        let metadata = fs::metadata(path)?;
        Ok(Stamp(metadata.len(), metadata.modified()?))
    }
}

/// Writes the new archive into a temp file next to `archive` with `write`, then `check`s it there and swaps it into
/// `archive`'s place if `archive` still has the `stamp` it had before it was read. A panic in an archive writer fails
/// like an error, so the temp file is removed all the same.
///
/// # Errors
///
/// What `write` or `check` fails with, [`CompressError::CompressorPanicked`] when `write` panics, [`Error::Changed`] when
/// another program wrote `archive` meanwhile, or [`Error::Swap`] when the new archive can't take its place.
fn rewrite(
    archive: &Path,
    stamp: &Stamp,
    write: impl FnOnce(&mut File) -> Result<(), WriteError>,
    check: impl FnOnce(&Path) -> Result<(), WriteError>,
) -> Result<(), super::Error> {
    // A swap that is tried again finds the same archive, so it is checked once.
    let check = Cell::new(Some(check));
    fsx::through_temp(
        archive,
        |file: &mut File| {
            catch_unwind(AssertUnwindSafe(|| write(file)))
                .unwrap_or_else(|_| Err(CompressError::CompressorPanicked.into()))
        },
        |temp| {
            check.take().map_or(Ok(()), |check| check(temp))?;
            // An archive that is gone is left to the swap, which fails for it.
            if Stamp::of(archive).is_ok_and(|now| now != *stamp) {
                return Err(WriteError::Add(Error::Changed));
            }
            glint_win::files::replace(archive, temp).map_err(|e| WriteError::Add(Error::Swap(e)))
        },
    )?;
    Ok(())
}

/// Files and folders on their way into an archive.
struct Adding<'a> {
    request: &'a AddRequest,
    /// What the archive's file was before it was read.
    stamp: Stamp,
    gathered: Gathered,
    cancel: &'a AtomicBool,
    progress: &'a dyn Fn(u64, u64),
}

impl<'a> Adding<'a> {
    /// The progress of writing the archive again, of which `original` bytes are read, with what is added to it and with
    /// reading that back when it is checked.
    fn tally(&self, original: u64) -> Tally<'a> {
        let added = self.gathered.bytes();
        let read_back = if self.request.check { added } else { 0 };
        Tally::new(original + added + read_back, self.cancel, self.progress)
    }

    /// Gives what is added free names in its folder, found among the archive's `entries`, each given as its path and
    /// whether it is a folder. Returns the folder, and which of the entries are its `.glint-marks`.
    ///
    /// # Errors
    ///
    /// [`Failure::NotFound`] when the archive has no such folder.
    fn place<'e>(
        &mut self,
        entries: impl Iterator<Item = (&'e str, bool)> + Clone,
    ) -> Result<(Place, Vec<usize>), Failure> {
        let place = Place::find(&self.request.folder, entries.clone())?;
        let taken = place.names(entries.clone().map(|(path, _)| path));
        self.gathered.name_in(place.stored(), taken);
        let marks_at = entries
            .enumerate()
            .filter(|&(_, (path, dir))| !dir && place.is_marks(path))
            .map(|(at, _)| at)
            .collect();
        Ok((place, marks_at))
    }

    /// Writes the new archive with `write`, which gets its file, what is added, and the list for what can't be read, and
    /// puts it in the old one's place. With [`AddRequest::check`] it is read back before, so that an archive that doesn't
    /// hold what was added never takes that place.
    ///
    /// # Errors
    ///
    /// As [`rewrite`], [`Error::Mismatch`] when the new archive doesn't read back, or [`CompressError::Cancelled`].
    fn finish(
        self,
        format: Format,
        tally: &Tally,
        write: impl FnOnce(&mut File, &[Item], &mut Vec<Skipped>) -> Result<(), WriteError>,
    ) -> Result<Packed, super::Error> {
        let Adding {
            request,
            stamp,
            mut gathered,
            ..
        } = self;
        let mut skipped = std::mem::take(&mut gathered.skipped);
        let mut whole = Vec::new();
        rewrite(
            &request.archive,
            &stamp,
            |file| write(file, &gathered.items, &mut skipped),
            |temp| {
                if request.check {
                    whole = held_whole(temp, format, None, &gathered, tally).map_err(|failure| match failure {
                        Failure::Cancelled => WriteError::Pack(CompressError::Cancelled),
                        _ => WriteError::Add(Error::Mismatch),
                    })?;
                }
                Ok(())
            },
        )?;
        gathered.skipped = skipped;
        tally.finish();
        // The window takes paths as text.
        Ok(gathered.packed(into_text(&request.archive), whole))
    }

    /// Writes the zip again with its entries copied as they are stored, then what is added and the marks of both merged.
    /// A `.glint-marks` that the merged one replaces isn't copied.
    ///
    /// # Errors
    ///
    /// As [`add_to`].
    fn into_zip(mut self) -> Result<Packed, super::Error> {
        let file = File::open(&self.request.archive).map_err(Failure::from)?;
        let tally = self.tally(file.metadata().map_err(Failure::from)?.len());
        let failed = |e: ZipError| -> super::Error {
            if tally.stopped() {
                CompressError::Cancelled.into()
            } else {
                zip_failure(e).into()
            }
        };
        let reader = Counted {
            inner: BufReader::new(file),
            tally: &tally,
        };
        let mut original = ZipArchive::new(reader).map_err(failed)?;
        if original.len() > MAX_ENTRIES {
            return Err(Failure::TooManyEntries(original.len()).into());
        }
        let mut entries = Vec::with_capacity(original.len());
        for i in 0..original.len() {
            let entry = original.by_index_data(i).map_err(failed)?;
            if entry.encrypted() {
                return Err(Error::Encrypted.into());
            }
            let name = zip_name(entry.name_raw(), entry.flags().as_u16() & 0x800 != 0);
            entries.push((name, entry.is_dir()));
        }
        if original.has_duplicate_names() {
            return Err(Error::SameNames.into());
        }
        if original.has_overlapping_files().map_err(failed)? {
            // A copy of each would store the bytes they share twice, and one that runs into the list of files is cut
            // short.
            return Err(Failure::Damaged(Damage::Overlapping).into());
        }
        let (place, marks_at) = self.place(entries.iter().map(|(name, dir)| (name.as_str(), *dir)))?;
        let mut texts = Vec::with_capacity(marks_at.len());
        for &i in &marks_at {
            let mut text = Vec::new();
            let read = original
                .by_index(i)
                .map_err(failed)?
                .take(MARKS_READ)
                .read_to_end(&mut text);
            read.map_err(|e| -> super::Error {
                // Read errors here come from decompressing, so they are judged as extraction judges them.
                if tally.stopped() {
                    CompressError::Cancelled.into()
                } else {
                    read_failure(e).into()
                }
            })?;
            texts.push(text);
        }
        let (marks, replaced) = merged_marks(&self.gathered.items, &place, OldMarks::read(texts))?;
        let dropped = if replaced { marks_at } else { Vec::new() };
        self.finish(Format::Zip, &tally, |file, items, skipped| {
            write_zip(file, original, &dropped, items, marks, &tally, skipped)
        })
    }
}

/// What a copied zip entry must still be in the new zip.
#[derive(PartialEq, Eq)]
struct Kept {
    name: Vec<u8>,
    crc32: u32,
    size: u64,
    compressed: u64,
}

impl Kept {
    fn of(entry: &ZipFileEntry<'_>) -> Kept {
        Kept {
            name: entry.name_raw().to_vec(),
            crc32: entry.crc32(),
            size: entry.size(),
            compressed: entry.compressed_size(),
        }
    }
}

/// Writes the new zip into `file` with the entries of `original` as they are stored, except those `dropped`, then
/// `items` and `marks`, and reads it back.
///
/// # Errors
///
/// When the zip can't be written, a file can't be read to its end, nothing could be read, the tab cancels, or the new
/// zip doesn't read back as written.
fn write_zip<R: Read + Seek>(
    file: &mut File,
    mut original: ZipArchive<R>,
    dropped: &[usize],
    items: &[Item],
    marks: MarksEntries,
    tally: &Tally,
    skipped: &mut Vec<Skipped>,
) -> Result<(), WriteError> {
    let mut zip = ZipWriter::new(BufWriter::new(&mut *file));
    zip.set_raw_comment(original.comment().into())
        .map_err(CompressError::from)?;
    let mut kept = Vec::with_capacity(original.len());
    for i in (0..original.len()).filter(|i| !dropped.contains(i)) {
        kept.push(Kept::of(&original.by_index_data(i).map_err(CompressError::from)?));
        // Only the original is read here, so an error is a failure to read it.
        let entry = original.by_index_raw(i).map_err(|e| {
            if tally.stopped() {
                CompressError::Cancelled.into()
            } else {
                WriteError::Source(zip_failure(e))
            }
        })?;
        zip.raw_copy_file(entry).map_err(|e| tally.cancelled_or(e))?;
    }
    // Closed before the swap, which replaces it.
    drop(original);
    let written = zip_items(&mut zip, items, None, tally, skipped)?;
    check_read(written, items, skipped)?;
    let count = kept.len() + items.iter().filter(|i| i.dir).count() + written + marks.len();
    zip_marks(&mut zip, marks, None)?;
    let file = zip
        .finish()
        .map_err(CompressError::from)?
        .into_inner()
        .map_err(IntoInnerError::into_error)?;
    file.seek(SeekFrom::Start(0))?;
    let mut copy = ZipArchive::new(BufReader::new(file)).map_err(|_| WriteError::Add(Error::Mismatch))?;
    let same = copy.len() == count
        && kept
            .iter()
            .enumerate()
            .all(|(i, kept)| copy.by_index_data(i).is_ok_and(|entry| Kept::of(&entry) == *kept))
        && copy.has_overlapping_files().is_ok_and(|overlap| !overlap);
    if same {
        Ok(())
    } else {
        Err(WriteError::Add(Error::Mismatch))
    }
}

#[cfg(test)]
mod testing {
    use super::{AddRequest, Packed, add_to};
    use crate::archive::{Error as ArchiveError, Skipped};
    use glint_model::marks::Marks;
    use glint_model::marks::lines::{BESIDE_MAX_BYTES, BESIDE_MAX_LINES};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::AtomicBool;

    /// The request to add `paths` at the top of `archive`, with nothing to go.
    pub(super) fn request(paths: &[&Path], archive: &Path) -> AddRequest {
        AddRequest {
            paths: paths.iter().map(|p| p.to_path_buf()).collect(),
            archive: archive.to_path_buf(),
            folder: String::new(),
            check: false,
        }
    }

    /// Adds `paths` at the top of `archive`, with no Cancel and no progress. Returns the bytes of the files and those
    /// that were left out.
    ///
    /// # Errors
    ///
    /// As [`add_to`].
    pub(super) fn add(paths: &[&Path], archive: &Path) -> Result<(u64, Vec<Skipped>), ArchiveError> {
        let packed = add_to(&request(paths, archive), &AtomicBool::new(false), &|_, _| {})?;
        Ok((packed.bytes, packed.skipped))
    }

    /// Adds `paths` in the `folder` of `archive` and reads it back.
    ///
    /// # Errors
    ///
    /// As [`add_to`].
    pub(super) fn add_checked(paths: &[&Path], archive: &Path, folder: &str) -> Result<Packed, ArchiveError> {
        let request = AddRequest {
            folder: folder.into(),
            check: true,
            ..request(paths, archive)
        };
        add_to(&request, &AtomicBool::new(false), &|_, _| {})
    }

    /// A copy in `dir` of the test archive `name`.
    pub(super) fn fixture(name: &str, dir: &Path) -> PathBuf {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src")
            .join("archive")
            .join("fixtures")
            .join(name);
        let dest = dir.join(name);
        fs::copy(source, &dest).unwrap();
        dest
    }

    /// A label and tags, with no comment.
    pub(super) fn marks(label: Option<&str>, tags: &[&str]) -> Marks {
        Marks {
            label: label.map(Into::into),
            tags: tags.iter().map(ToString::to_string).collect(),
            comment: None,
        }
    }

    /// Texts of a top `.glint-marks` that go past the caps of what is read, one by its bytes and one by its lines. Each
    /// marks `a.txt` and holds more lines past the cap.
    pub(super) fn past_the_caps() -> [String; 2] {
        let head = "{\"glint-marks\":1}\n{\"name\":\"a.txt\",\"label\":\"Blue\"}\n";
        let long = format!(
            "{head}{{\"name\":\"b.txt\",\"comment\":\"{}\"}}\n",
            "x".repeat(BESIDE_MAX_BYTES)
        );
        let many = (0..BESIDE_MAX_LINES).fold(head.to_string(), |mut text, n| {
            text.push_str("{\"name\":\"");
            text.push_str(&n.to_string());
            text.push_str(".txt\",\"label\":\"Red\"}\n");
            text
        });
        [long, many]
    }

    /// `len` bytes of noise, which doesn't compress, so packing it takes long enough for progress to be reported.
    pub(super) fn noise(len: usize) -> Vec<u8> {
        let mut seed = 0x9E37_79B9_u32;
        (0..len)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed.to_le_bytes()[0]
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{add, add_checked, fixture, marks, noise, past_the_caps, request};
    use super::*;
    use crate::archive::compress::testing::{compress_as, lines_of, mark, zip_text};
    use crate::archive::extract::testing::Scratch;
    use crate::archive::pack::zip_time;
    use crate::archive::{Error as ArchiveError, archive_add};
    use crate::host::ipc::Channel;
    use crate::xray::DownloadMark;
    use glint_model::archives::CompressFormat;
    use glint_model::marks::Marks;
    use glint_model::marks::lines::{Line, write_beside};
    use std::io::Write;
    use std::sync::atomic::Ordering;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, DateTime};

    /// A zip at `path` holding `entries` as (name, bytes), a name ending in `/` a folder, the rest deflated, all dated
    /// 2 January 2020, and with a comment.
    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let mut zip = ZipWriter::new(File::create(path).unwrap());
        zip.set_raw_comment(b"made for a test".to_vec().into()).unwrap();
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .last_modified_time(DateTime::from_date_and_time(2020, 1, 2, 3, 4, 6).unwrap());
        for &(name, bytes) in entries {
            if name.ends_with('/') {
                zip.add_directory(name, options).unwrap();
            } else {
                zip.start_file(name, options).unwrap();
                zip.write_all(bytes).unwrap();
            }
        }
        zip.finish().unwrap();
    }

    /// The name, stored bytes and date of each entry of the zip, in the order it lists them.
    fn stored(zip: &Path) -> Vec<(String, Vec<u8>, Option<DateTime>)> {
        let mut zip = ZipArchive::new(File::open(zip).unwrap()).unwrap();
        (0..zip.len())
            .map(|i| {
                let mut entry = zip.by_index_raw(i).unwrap();
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes).unwrap();
                (entry.name().unwrap().into_owned(), bytes, entry.last_modified())
            })
            .collect()
    }

    fn names(entries: &[(String, Vec<u8>, Option<DateTime>)]) -> Vec<&str> {
        entries.iter().map(|(name, ..)| name.as_str()).collect()
    }

    #[test]
    fn files_and_a_folder_go_after_the_zips_entries_which_are_copied_as_they_were_stored() {
        let dir = Scratch::new("add-zip");
        let zip = dir.join("bundle.zip");
        write_zip(
            &zip,
            &[("a.txt", b"alpha alpha alpha"), ("dir/", b""), ("dir/b.txt", b"beta")],
        );
        let before = stored(&zip);
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let photos = dir.join("photos");
        fs::create_dir_all(photos.join("empty")).unwrap();
        fs::write(photos.join("p.jpg"), "jpg").unwrap();
        let missing = dir.join("missing.txt");
        let (bytes, skipped) = add(&[&new, &photos, &missing], &zip).unwrap();
        assert_eq!(bytes, 6);
        assert_eq!(
            skipped.iter().map(|s| s.path.as_str()).collect::<Vec<_>>(),
            [into_text(&missing)]
        );
        let after = stored(&zip);
        assert_eq!(after[..3], before[..], "names, bytes and dates as they were");
        assert_eq!(
            names(&after),
            [
                "a.txt",
                "dir/",
                "dir/b.txt",
                "new.txt",
                "photos/",
                "photos/empty/",
                "photos/p.jpg"
            ]
        );
        assert_eq!(zip_text(&zip, "new.txt").as_deref(), Some("new"));
        assert_eq!(zip_text(&zip, "photos/p.jpg").as_deref(), Some("jpg"));
        assert_eq!(zip_text(&zip, "a.txt").as_deref(), Some("alpha alpha alpha"));
        let modified = fs::metadata(&new).unwrap().modified().unwrap();
        assert_eq!(after[3].2, zip_time(modified), "dated as Compress dates a file");
        assert_eq!(
            ZipArchive::new(File::open(&zip).unwrap()).unwrap().comment(),
            b"made for a test"
        );
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 3, "no temp file is left");
    }

    #[test]
    fn files_are_added_in_the_tabs_lane_and_told_where_they_went() {
        let dir = Scratch::new("add-zip-staged");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let packed = crate::host::async_runtime::block_on(archive_add(
            request(&[&new], &zip),
            "add".into(),
            Channel::new(|_| Ok(())),
        ))
        .unwrap();
        let expected = Packed {
            archive: into_text(&zip),
            items: vec![into_text(zip.join("new.txt"))],
            skipped: Vec::new(),
            bytes: 3,
            whole: Vec::new(),
        };
        assert_eq!(packed, expected);
        assert_eq!(names(&stored(&zip)), ["a.txt", "new.txt"]);
    }

    #[test]
    fn a_downloaded_zip_keeps_its_mark_when_files_are_added_to_it() {
        let dir = Scratch::new("add-zip-marked");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        crate::xray::mark_downloaded(&zip).unwrap();
        let mark = DownloadMark::on(&zip);
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        add(&[&new], &zip).unwrap();
        assert_eq!(names(&stored(&zip)), ["a.txt", "new.txt"]);
        assert_eq!(DownloadMark::on(&zip), mark);
    }

    #[test]
    fn a_name_taken_at_the_top_is_numbered_and_the_old_entry_is_kept_byte_for_byte() {
        let dir = Scratch::new("add-zip-names");
        let zip = dir.join("bundle.zip");
        write_zip(
            &zip,
            &[
                ("report.pdf", b"old report"),
                ("Photos/x.jpg", b"x"),
                ("NOTES.TXT", b"old notes"),
            ],
        );
        let before = stored(&zip);
        let new = dir.join("new");
        fs::create_dir_all(new.join("photos")).unwrap();
        fs::write(new.join("report.pdf"), "new report").unwrap();
        fs::write(new.join("photos").join("y.jpg"), "y").unwrap();
        fs::write(new.join("notes.txt"), "new notes").unwrap();
        add(
            &[&new.join("report.pdf"), &new.join("photos"), &new.join("notes.txt")],
            &zip,
        )
        .unwrap();
        let after = stored(&zip);
        assert_eq!(after[..3], before[..]);
        assert_eq!(
            names(&after)[3..],
            ["report (2).pdf", "photos (2)/", "photos (2)/y.jpg", "notes (2).txt"]
        );
        assert_eq!(zip_text(&zip, "report (2).pdf").as_deref(), Some("new report"));
        assert_eq!(zip_text(&zip, "photos (2)/y.jpg").as_deref(), Some("y"));
        assert_eq!(zip_text(&zip, "notes (2).txt").as_deref(), Some("new notes"));
        add(&[&new.join("report.pdf")], &zip).unwrap();
        assert_eq!(names(&stored(&zip)).last(), Some(&"report (3).pdf"));
        assert_eq!(stored(&zip)[..3], before[..]);
    }

    /// A folder is given as the window shows it and written as the zip has it, so that it stays one for every program.
    #[test]
    fn files_go_into_a_folder_of_the_zip_beside_what_it_holds() {
        let dir = Scratch::new("add-zip-folder");
        let zip = dir.join("bundle.zip");
        let line = |name: &str, label| Line {
            name: name.into(),
            marks: marks(Some(label), &[]),
            ..Default::default()
        };
        let [top, old] = [line("x.jpg", "Green"), line("x.jpg", "Red")].map(|line| {
            write_beside(&Beside {
                version: 1,
                lines: vec![line],
                ..Default::default()
            })
        });
        write_zip(
            &zip,
            &[
                ("x.jpg", b"top"),
                (".glint-marks", top.as_bytes()),
                ("Photos/2024/x.jpg", b"x"),
                ("Photos/2024/.glint-marks", old.as_bytes()),
            ],
        );
        let (photo, trip) = (dir.join("new").join("x.jpg"), dir.join("new").join("Trip"));
        fs::create_dir_all(&trip).unwrap();
        fs::write(&photo, "new x").unwrap();
        fs::write(trip.join("t.jpg"), "t").unwrap();
        mark(&photo, Some("Blue"), &[], None);
        let packed = add_checked(&[&photo, &trip], &zip, "photos\\2024").unwrap();
        assert_eq!(
            names(&stored(&zip)),
            [
                "x.jpg",
                ".glint-marks",
                "Photos/2024/x.jpg",
                "Photos/2024/x (2).jpg",
                "Photos/2024/Trip/",
                "Photos/2024/Trip/t.jpg",
                "Photos/2024/.glint-marks"
            ]
        );
        let folder = zip.join("Photos").join("2024");
        assert_eq!(
            packed.items,
            ["x (2).jpg", "Trip"].map(|name| into_text(folder.join(name)))
        );
        assert_eq!(packed.whole, [photo, trip]);
        assert_eq!(zip_text(&zip, ".glint-marks"), Some(top), "the top's marks stay");
        assert_eq!(
            lines_of(&zip_text(&zip, "Photos/2024/.glint-marks").unwrap()),
            [
                ("x (2).jpg".to_string(), marks(Some("Blue"), &[])),
                ("x.jpg".to_string(), marks(Some("Red"), &[]))
            ]
        );
    }

    #[test]
    fn a_folder_that_the_archive_does_not_have_is_refused() {
        let dir = Scratch::new("add-zip-no-folder");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a"), ("docs/b.txt", b"b")]);
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let before = fs::read(&zip).unwrap();
        for folder in ["gone", "a.txt", "docs\\b.txt"] {
            let result = add_checked(&[&new], &zip, folder);
            assert!(
                matches!(result, Err(ArchiveError::Failure(Failure::NotFound))),
                "{folder}: {result:?}"
            );
        }
        assert_eq!(fs::read(&zip).unwrap(), before);
    }

    #[test]
    fn jobs_that_add_to_one_archive_at_the_same_time_take_turns() {
        let dir = Scratch::new("add-turns");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let new = ["1.txt", "2.txt", "3.txt", "4.txt"].map(|name| dir.join(name));
        for file in &new {
            fs::write(file, noise(1 << 14)).unwrap();
        }
        std::thread::scope(|scope| {
            for file in &new {
                scope.spawn(|| add(&[file], &zip).unwrap());
            }
        });
        let after = stored(&zip);
        let mut names = names(&after);
        names.sort_unstable();
        assert_eq!(names, ["1.txt", "2.txt", "3.txt", "4.txt", "a.txt"]);
    }

    #[test]
    fn a_job_that_waits_for_its_turn_can_be_stopped() {
        let dir = Scratch::new("add-turn-stopped");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let never = AtomicBool::new(false);
        let turn = Turn::at(fs::canonicalize(&zip).unwrap(), &never).unwrap();
        let result = add_to(&request(&[&new], &zip), &AtomicBool::new(true), &|_, _| {});
        assert!(
            matches!(result, Err(ArchiveError::Failure(Failure::Cancelled))),
            "{result:?}"
        );
        drop(turn);
        add(&[&new], &zip).unwrap();
        assert_eq!(names(&stored(&zip)), ["a.txt", "new.txt"]);
    }

    #[test]
    fn a_new_archive_that_fails_its_check_never_takes_the_old_ones_place() {
        let dir = Scratch::new("add-unchecked");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let before = fs::read(&zip).unwrap();
        let write = |file: &mut File| Ok(file.write_all(b"the new archive")?);
        let result = rewrite(&zip, &Stamp::of(&zip).unwrap(), write, |temp| {
            assert_eq!(fs::read(temp)?, b"the new archive");
            Err(WriteError::Add(Error::Mismatch))
        });
        assert!(matches!(result, Err(ArchiveError::Add(Error::Mismatch))), "{result:?}");
        assert_eq!(fs::read(&zip).unwrap(), before);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 1, "no temp file is left");
    }

    #[test]
    fn the_new_items_marks_join_the_zips_and_a_line_for_a_name_they_take_goes() {
        let dir = Scratch::new("add-zip-marks");
        let zip = dir.join("bundle.zip");
        let line = |name: &str, marks: Marks| Line {
            name: name.into(),
            marks,
            ..Default::default()
        };
        // b.txt and c.txt have lines but no entries, as an older tool may leave them.
        let top = write_beside(&Beside {
            version: 1,
            lines: vec![
                line("a.txt", marks(Some("Red"), &[])),
                line("b.txt", marks(Some("Blue"), &[])),
                line("C.txt", marks(None, &["old"])),
            ],
            ..Default::default()
        });
        write_zip(&zip, &[("a.txt", b"a"), (".glint-marks", top.as_bytes())]);
        let new = dir.join("new");
        fs::create_dir_all(new.join("f")).unwrap();
        fs::write(new.join("b.txt"), "b").unwrap();
        fs::write(new.join("c.txt"), "c").unwrap();
        fs::write(new.join("f").join("g.txt"), "g").unwrap();
        mark(&new.join("b.txt"), None, &["x"], None);
        mark(&new.join("f").join("g.txt"), Some("Green"), &[], None);
        // A sidecar on disk is the disk's, not the archive's.
        let other = dir.join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join(".glint-marks"), "glint-marks 1\n").unwrap();
        let paths = [
            new.join("b.txt"),
            new.join("c.txt"),
            new.join("f"),
            other.join(".glint-marks"),
        ];
        add(&paths.iter().map(PathBuf::as_path).collect::<Vec<_>>(), &zip).unwrap();
        assert_eq!(
            lines_of(&zip_text(&zip, ".glint-marks").unwrap()),
            [
                ("a.txt".to_string(), marks(Some("Red"), &[])),
                ("b.txt".to_string(), marks(None, &["x"]))
            ]
        );
        assert_eq!(
            lines_of(&zip_text(&zip, "f/.glint-marks").unwrap()),
            [("g.txt".to_string(), marks(Some("Green"), &[]))]
        );
        let after = stored(&zip);
        assert_eq!(
            names(&after),
            [
                "a.txt",
                "b.txt",
                "c.txt",
                "f/",
                "f/g.txt",
                ".glint-marks",
                "f/.glint-marks"
            ]
        );
        // Unmarked items that take no name with a line leave the zip's marks as they are stored.
        fs::write(new.join("d.txt"), "d").unwrap();
        add(&[&new.join("d.txt")], &zip).unwrap();
        let again = stored(&zip);
        assert_eq!(again[..after.len()], after[..]);
        assert_eq!(names(&again).last(), Some(&"d.txt"));
    }

    #[test]
    fn a_zip_with_a_password_protected_entry_is_refused_and_left_as_it_was() {
        let dir = Scratch::new("add-zip-encrypted");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        for name in ["aes.zip", "zipcrypto.zip"] {
            let zip = fixture(name, &dir);
            let before = fs::read(&zip).unwrap();
            let result = add(&[&new], &zip);
            assert!(
                matches!(result, Err(ArchiveError::Add(Error::Encrypted))),
                "{name}: {result:?}"
            );
            assert_eq!(fs::read(&zip).unwrap(), before, "{name}");
        }
    }

    #[test]
    fn a_tar_and_a_file_that_is_no_archive_are_refused() {
        let dir = Scratch::new("add-zip-tar");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let tar = dir.join("bundle.tar.zst");
        compress_as(
            std::slice::from_ref(&new),
            &tar,
            CompressFormat::TarZst,
            None,
            &AtomicBool::new(false),
            &|_, _| {},
        )
        .unwrap();
        let before = fs::read(&tar).unwrap();
        let result = add(&[&new], &tar);
        assert!(
            matches!(result, Err(ArchiveError::Add(Error::Unsupported(_)))),
            "{result:?}"
        );
        assert_eq!(fs::read(&tar).unwrap(), before);
        let text = dir.join("notes.zip");
        fs::write(&text, "not a zip at all").unwrap();
        let result = add(&[&new], &text);
        assert!(matches!(result, Err(ArchiveError::NotAnArchive)), "{result:?}");
        assert_eq!(fs::read(&text).unwrap(), b"not a zip at all");
    }

    #[test]
    fn a_folder_that_went_is_left_out_of_a_zip_and_a_7z_alike() {
        use crate::archive::compress::seven_z_items;
        use sevenz_rust2::ArchiveWriter;
        use std::io::Cursor;

        let dir = Scratch::new("compress-gone-folder");
        let folder = dir.join("gone");
        fs::create_dir(&folder).unwrap();
        let Gathered { items, skipped, .. } = gather(std::slice::from_ref(&folder));
        assert!(skipped.is_empty() && items.len() == 1 && items[0].dir);
        // Gone between being gathered and being written, as a folder may be.
        fs::remove_dir(&folder).unwrap();
        let cancel = AtomicBool::new(false);
        let tally = Tally::new(0, &cancel, &|_: u64, _: u64| {});
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let mut left_out = Vec::new();
        assert_eq!(zip_items(&mut zip, &items, None, &tally, &mut left_out).unwrap(), 0);
        assert_eq!(left_out.len(), 1, "the zip reports the folder");
        let mut seven = ArchiveWriter::new(Cursor::new(Vec::new())).unwrap();
        let mut left_out = Vec::new();
        assert_eq!(seven_z_items(&mut seven, &items, &tally, &mut left_out).unwrap(), 0);
        assert_eq!(left_out.len(), 1, "the 7z reports the folder");
    }

    #[test]
    fn a_cancel_part_way_leaves_the_zip_as_it_was_and_no_temp_file() {
        let dir = Scratch::new("add-zip-cancel");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let before = fs::read(&zip).unwrap();
        let big = dir.join("big.bin");
        fs::write(&big, noise(32 << 20)).unwrap();
        let cancel = AtomicBool::new(false);
        let reported = Cell::new(0);
        let result = add_to(&request(&[&big], &zip), &cancel, &|done, total| {
            if done < total {
                reported.set(done);
                cancel.store(true, Ordering::Relaxed);
            }
        });
        assert!(
            matches!(result, Err(ArchiveError::Compress(CompressError::Cancelled))),
            "{result:?}"
        );
        assert!(reported.get() > 0, "it was cancelled part way");
        assert_eq!(fs::read(&zip).unwrap(), before);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2, "no temp file is left");
    }

    #[test]
    fn a_panic_in_the_writer_leaves_the_archive_as_it_was_and_no_temp_file() {
        let dir = Scratch::new("add-panic");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let before = fs::read(&zip).unwrap();
        let write = |file: &mut File| {
            file.write_all(b"half a zip")?;
            panic!("the writer failed part way");
        };
        let result = rewrite(&zip, &Stamp::of(&zip).unwrap(), write, |_| Ok(()));
        assert!(
            matches!(result, Err(ArchiveError::Compress(CompressError::CompressorPanicked))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), before);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 1, "no temp file is left");
    }

    #[test]
    fn an_archive_written_by_another_program_meanwhile_keeps_that_write() {
        let dir = Scratch::new("add-changed");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let stamp = Stamp::of(&zip).unwrap();
        let write = |file: &mut File| {
            // Another program appends to the archive while the new one is written.
            fs::OpenOptions::new().append(true).open(&zip)?.write_all(b"more")?;
            file.write_all(b"the new archive")?;
            Ok(())
        };
        let result = rewrite(&zip, &stamp, write, |_| Ok(()));
        assert!(matches!(result, Err(ArchiveError::Add(Error::Changed))), "{result:?}");
        assert!(fs::read(&zip).unwrap().ends_with(b"more"), "the other write is kept");
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 1, "no temp file is left");
    }

    /// The swap is tried again only while another program may hold the archive: one that changed stays changed.
    #[test]
    fn only_a_swap_refused_for_a_held_archive_is_tried_again() {
        use windows::Win32::Foundation::ERROR_SHARING_VIOLATION;
        let held = io::Error::from_raw_os_error(ERROR_SHARING_VIOLATION.0.cast_signed());
        assert!(WriteError::Add(Error::Swap(held)).is_transient());
        assert!(!WriteError::Add(Error::Changed).is_transient());
        assert!(!WriteError::Add(Error::Swap(io::ErrorKind::NotFound.into())).is_transient());
    }

    #[test]
    fn a_damaged_zip_or_one_with_two_entries_under_one_name_is_refused() {
        let dir = Scratch::new("add-zip-damaged");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a"), ("b.txt", b"b")]);
        let whole = fs::read(&zip).unwrap();
        // Its list of files, at its end, cut short.
        let cut = &whole[..whole.len() - 60];
        fs::write(&zip, cut).unwrap();
        let result = add(&[&new], &zip);
        assert!(
            matches!(result, Err(ArchiveError::Failure(Failure::Damaged(_)))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), cut);
        // Both names, in its headers and its list, made the same.
        let mut twins = whole.clone();
        for at in 0..twins.len() - 4 {
            if &twins[at..at + 5] == b"b.txt" {
                twins[at] = b'a';
            }
        }
        fs::write(&zip, &twins).unwrap();
        let result = add(&[&new], &zip);
        assert!(matches!(result, Err(ArchiveError::Add(Error::SameNames))), "{result:?}");
        assert_eq!(fs::read(&zip).unwrap(), twins);
    }

    #[test]
    fn a_damaged_header_of_a_zip_entry_without_data_is_refused_as_damage() {
        let dir = Scratch::new("add-zip-damaged-header");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"alpha"), ("empty/", b"")]);
        let mut damaged = fs::read(&zip).unwrap();
        // The folder's local header, which no check before the copy reads, as the folder has no data.
        let headers: Vec<usize> = (0..damaged.len() - 4)
            .filter(|&at| &damaged[at..at + 4] == b"PK\x03\x04")
            .collect();
        assert_eq!(headers.len(), 2);
        damaged[headers[1] + 3] = 0;
        fs::write(&zip, &damaged).unwrap();
        let result = add(&[&new], &zip);
        assert!(
            matches!(result, Err(ArchiveError::Failure(Failure::Damaged(_)))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), damaged);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2, "no temp file is left");
    }

    /// A merged top `.glint-marks` would lose the lines past the caps of what is read, so a zip whose own goes past
    /// them, by its bytes or its lines, is left as it was.
    #[test]
    fn a_zip_whose_top_marks_go_past_the_caps_is_refused_and_left_as_it_was() {
        let dir = Scratch::new("add-zip-big-marks");
        let new = dir.join("a.txt");
        fs::write(&new, "new").unwrap();
        mark(&new, Some("Red"), &[], None);
        for (at, top) in past_the_caps().iter().enumerate() {
            let zip = dir.join(format!("bundle-{at}.zip"));
            write_zip(&zip, &[("b.txt", b"b"), (".glint-marks", top.as_bytes())]);
            let before = fs::read(&zip).unwrap();
            let result = add(&[&new], &zip);
            assert!(
                matches!(result, Err(ArchiveError::Add(Error::MarksTooBig))),
                "{at}: {result:?}"
            );
            assert_eq!(fs::read(&zip).unwrap(), before);
        }
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 3, "no temp file is left");
    }

    /// The bytes of the entry `name` of the zip, as it holds them.
    fn entry_bytes(zip: &Path, name: &str) -> Vec<u8> {
        let mut zip = ZipArchive::new(File::open(zip).unwrap()).unwrap();
        let mut bytes = Vec::new();
        zip.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
        bytes
    }

    /// A top `.glint-marks` that isn't UTF-8 stays as it is stored when nothing new goes into it, and a merge that
    /// would write it again is refused. It was read with replacement characters and written back with them.
    #[test]
    fn a_zip_whose_top_marks_arent_utf8_keeps_them_whole_or_is_left_as_it_was() {
        let dir = Scratch::new("add-zip-marks-not-text");
        let zip = dir.join("bundle.zip");
        // "café" in Latin-1, as another program may write it.
        let top: &[u8] = b"{\"glint-marks\":1}\n{\"name\":\"b.txt\",\"comment\":\"caf\xe9\"}\n";
        write_zip(&zip, &[("b.txt", b"b"), (".glint-marks", top)]);
        let plain = dir.join("c.txt");
        fs::write(&plain, "c").unwrap();
        add(&[&plain], &zip).unwrap();
        assert_eq!(entry_bytes(&zip, ".glint-marks"), top);

        let marked = dir.join("a.txt");
        fs::write(&marked, "a").unwrap();
        mark(&marked, Some("Red"), &[], None);
        let before = fs::read(&zip).unwrap();
        let result = add(&[&marked], &zip);
        assert!(
            matches!(result, Err(ArchiveError::Add(Error::MarksNotText))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), before);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 3, "no temp file is left");
    }

    /// A merge keeps the lines it can't read of every top `.glint-marks`, as they are. Only the first entry's were
    /// kept.
    #[test]
    fn a_merge_keeps_the_lines_it_cannot_read_of_every_top_marks_entry() {
        let dir = Scratch::new("add-zip-marks-unread");
        let zip = dir.join("bundle.zip");
        let first = "{\"glint-marks\":1}\nnot a line of the first\n{\"name\":\"b.txt\",\"label\":\"Blue\"}\n";
        let second = "{\"glint-marks\":1}\nnot a line of the second\n";
        write_zip(
            &zip,
            &[
                ("b.txt", b"b"),
                (".glint-marks", first.as_bytes()),
                (".GLINT-MARKS", second.as_bytes()),
            ],
        );
        let marked = dir.join("a.txt");
        fs::write(&marked, "a").unwrap();
        mark(&marked, Some("Red"), &[], None);
        add(&[&marked], &zip).unwrap();
        let text = zip_text(&zip, ".glint-marks").unwrap();
        assert_eq!(
            read_beside(&text).unread,
            ["not a line of the first", "not a line of the second"]
        );
        assert_eq!(
            lines_of(&text),
            [
                ("a.txt".to_string(), marks(Some("Red"), &[])),
                ("b.txt".to_string(), marks(Some("Blue"), &[]))
            ]
        );
        assert_eq!(
            zip_text(&zip, ".GLINT-MARKS"),
            None,
            "the merged entry takes the place of both"
        );
    }

    #[test]
    fn damaged_marks_at_the_top_of_a_zip_are_refused_as_damage() {
        let dir = Scratch::new("add-zip-damaged-marks");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let zip = dir.join("bundle.zip");
        // Deflate stores noise as it is, so a byte changed in it fails the CRC of the marks and no other check.
        let noise = noise(4096);
        write_zip(&zip, &[("a.txt", b"a"), (".glint-marks", &noise)]);
        let mut damaged = fs::read(&zip).unwrap();
        let at = damaged.windows(8).position(|w| w == &noise[2048..2056]).unwrap();
        damaged[at] ^= 0x55;
        fs::write(&zip, &damaged).unwrap();
        let result = add(&[&new], &zip);
        assert!(
            matches!(result, Err(ArchiveError::Failure(Failure::Damaged(_)))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), damaged);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2, "no temp file is left");
    }

    #[test]
    fn the_archive_a_folder_holding_it_or_something_in_it_is_not_added_to_it() {
        let dir = Scratch::new("add-zip-itself");
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("a.txt", b"a")]);
        let other = dir.join("other.zip");
        write_zip(&other, &[("b.txt", b"b")]);
        let before = fs::read(&zip).unwrap();
        for path in [zip.clone(), dir.to_path_buf(), zip.join("a.txt")] {
            let result = add(&[&path], &zip);
            assert!(
                matches!(result, Err(ArchiveError::Add(Error::Itself))),
                "{path:?}: {result:?}"
            );
        }
        let result = add(&[&other.join("b.txt")], &zip);
        assert!(
            matches!(result, Err(ArchiveError::Fsx(fsx::Error::ReadOnlyArchive))),
            "{result:?}"
        );
        assert_eq!(fs::read(&zip).unwrap(), before);
    }

    #[test]
    fn an_archive_inside_an_archive_or_a_read_only_one_is_refused() {
        let dir = Scratch::new("add-zip-read-only");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let zip = dir.join("bundle.zip");
        write_zip(&zip, &[("inner.zip", b"PK\x05\x06")]);
        let result = add(&[&new], &zip.join("inner.zip"));
        assert!(
            matches!(result, Err(ArchiveError::Fsx(fsx::Error::ReadOnlyArchive))),
            "{result:?}"
        );
        let before = fs::read(&zip).unwrap();
        let mut permissions = fs::metadata(&zip).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&zip, permissions).unwrap();
        let result = add(&[&new], &zip);
        assert!(matches!(result, Err(ArchiveError::Add(Error::ReadOnly))), "{result:?}");
        assert_eq!(fs::read(&zip).unwrap(), before);
    }
}
