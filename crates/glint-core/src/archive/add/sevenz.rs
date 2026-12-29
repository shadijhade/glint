//! Adds to a 7z without unpacking it. The original's blocks go into the new 7z as they are packed, then the new items
//! as Compress packs them, with LZMA2 and a block for each file. A block that holds a `.glint-marks` that the merged one
//! replaces, or that lacks an entry's CRC, is unpacked and its other entries packed again.

use super::super::compress::{Error as CompressError, seven_z_items, seven_z_marks};
use super::super::extract::read_failure;
use super::super::pack::{Counted, Item, Tally, check_read};
use super::super::read::{Format, Source};
use super::super::staging::Packed;
use super::super::stream::Scan;
use super::super::tree::{self, ENCRYPTED};
use super::super::{Damage, Error as ArchiveError, Failure, Skipped, guarded};
use super::{Adding, Error, MARKS_READ, MarksEntries, OldMarks, WriteError, merged_marks};
use sevenz_rust2::{Archive as SevenZ, ArchiveEntry, ArchiveWriter, Password};
use std::fs::File;
use std::io::{self, BufReader, BufWriter, IntoInnerError, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

impl Adding<'_> {
    /// Writes the 7z again with what is added after its entries, and the marks of both merged.
    ///
    /// # Errors
    ///
    /// As [`super::add_to`].
    pub(super) fn into_7z(mut self) -> Result<Packed, ArchiveError> {
        let archive = &self.request.archive;
        let (source, entries) = open(archive)?;
        let Some(seven_z) = source.seven_z() else {
            return Err(Failure::Damaged(Damage::NotSevenZip).into());
        };
        let (place, marks_at) = self.place(entries.iter().map(|entry| (entry.path.as_str(), entry.dir)))?;
        let texts = read_texts(&source, archive, &marks_at, self.cancel)?;
        let (marks, replaced) = merged_marks(&self.gathered.items, &place, OldMarks::read(texts))?;
        let original = Original::new(archive, &source, seven_z, if replaced { marks_at } else { Vec::new() });
        let tally = self.tally(original.bytes());
        self.finish(Format::SevenZ, &tally, |file, items, skipped| {
            write_7z(file, &original, items, marks, &tally, skipped)
        })
    }
}

/// Opens the 7z at `archive` and lists its entries as a listing does.
///
/// # Errors
///
/// [`Error::Encrypted`] when an entry or the list of files is password-protected, or the failure to read the 7z.
fn open(archive: &Path) -> Result<(Source, Vec<tree::Item>), ArchiveError> {
    let (source, entries, _) = match guarded(|| Source::open(archive, Format::SevenZ, &Scan::new(0), None)) {
        Ok(opened) => opened,
        Err(Failure::Encrypted | Failure::EncryptedList(_)) => return Err(Error::Encrypted.into()),
        Err(failure) => return Err(failure.into()),
    };
    if entries.iter().any(|entry| entry.attrs & ENCRYPTED != 0) {
        return Err(Error::Encrypted.into());
    }
    Ok((source, entries))
}

/// Reads the entries `at` of the 7z, each to one byte past the size limit of a `.glint-marks` ([`MARKS_READ`]).
///
/// # Errors
///
/// When one can't be read, or `cancel` is set.
fn read_texts(
    source: &Source,
    archive: &Path,
    at: &[usize],
    cancel: &AtomicBool,
) -> Result<Vec<Vec<u8>>, ArchiveError> {
    let mut texts = Vec::with_capacity(at.len());
    let mut failed = None;
    let unread = source.read_each(
        archive,
        at,
        &mut |_, reader| {
            let mut text = Vec::new();
            match reader.take(MARKS_READ).read_to_end(&mut text) {
                Ok(_) => texts.push(text),
                // Read errors here come from unpacking, so they are judged as extraction judges them.
                Err(e) => failed = Some(read_failure(e)),
            }
            failed.is_none()
        },
        &mut |_| !cancel.load(Ordering::Relaxed),
    );
    if cancel.load(Ordering::Relaxed) {
        return Err(CompressError::Cancelled.into());
    }
    match failed.or_else(|| unread.into_iter().next().map(|(_, failure)| failure)) {
        Some(failure) => Err(failure.into()),
        None => Ok(texts),
    }
}

/// How a block of the original 7z goes into the new one.
enum BlockCopy {
    /// As it is packed.
    Packed,
    /// Unpacked, with these entries of it packed again, each in a block of its own.
    Repacked(Vec<usize>),
    /// Not at all, as none of its entries is kept.
    Dropped,
}

/// The original 7z, and how each of its blocks goes into the new one.
struct Original<'a> {
    path: &'a Path,
    /// The reader that unpacks a block whose entries are packed again.
    source: &'a Source,
    archive: &'a SevenZ,
    /// The entries with data in each block, in order.
    in_block: Vec<Vec<usize>>,
    copies: Vec<BlockCopy>,
    /// The `.glint-marks` entries that the merged one replaces, which are left out.
    dropped: Vec<usize>,
}

impl<'a> Original<'a> {
    /// Plans how each block of `archive` is copied with the entries `dropped` left out. A block is copied as packed
    /// unless it holds one of them, or lacks an entry's CRC, without which `push_raw_block` refuses it.
    fn new(path: &'a Path, source: &'a Source, archive: &'a SevenZ, dropped: Vec<usize>) -> Original<'a> {
        let mut in_block = vec![Vec::new(); archive.blocks.len()];
        for (i, entry) in archive.files.iter().enumerate() {
            if entry.has_stream
                && let Some(&Some(block)) = archive.stream_map.file_block_index.get(i)
                && let Some(entries) = in_block.get_mut(block)
            {
                entries.push(i);
            }
        }
        let copies = in_block
            .iter()
            .zip(&archive.blocks)
            .map(|(entries, block)| {
                let kept: Vec<usize> = entries.iter().copied().filter(|i| !dropped.contains(i)).collect();
                // A block of one entry may keep that entry's CRC as its own.
                let checked = entries.iter().all(|&i| archive.files.get(i).is_some_and(|f| f.has_crc))
                    || (entries.len() == 1 && block.has_crc);
                if kept.is_empty() {
                    BlockCopy::Dropped
                } else if kept.len() < entries.len() || !checked {
                    BlockCopy::Repacked(kept)
                } else {
                    BlockCopy::Packed
                }
            })
            .collect();
        Original {
            path,
            source,
            archive,
            in_block,
            copies,
            dropped,
        }
    }

    /// The bytes that copying it reads, which are the packed size of a block copied as packed and the size of the
    /// kept entries of a block packed again.
    fn bytes(&self) -> u64 {
        let sizes = self.archive.pack_sizes();
        let firsts = self.archive.stream_map.block_first_pack_stream_index();
        // A block's packed streams run up to the next block's first.
        let packed = |block: usize| {
            let start = firsts.get(block).copied().unwrap_or(sizes.len());
            let end = firsts.get(block + 1).copied().unwrap_or(sizes.len());
            sizes.get(start..end).map_or(0, |sizes| sizes.iter().sum())
        };
        self.copies
            .iter()
            .enumerate()
            .map(|(block, copy)| match copy {
                BlockCopy::Packed => packed(block),
                BlockCopy::Repacked(kept) => kept
                    .iter()
                    .filter_map(|&i| self.archive.files.get(i))
                    .map(|f| f.size)
                    .sum(),
                BlockCopy::Dropped => 0,
            })
            .sum()
    }
}

/// Writes the new 7z into `file` with the entries of `original` first, then `items` and `marks`, and reads it back.
///
/// # Errors
///
/// When the 7z can't be written, a block of the original can't be copied or unpacked, a file can't be read to its
/// end, nothing could be read, the tab cancels, or the new 7z doesn't read back as written.
fn write_7z(
    file: &mut File,
    original: &Original,
    items: &[Item],
    marks: MarksEntries,
    tally: &Tally,
    skipped: &mut Vec<Skipped>,
) -> Result<(), WriteError> {
    let mut writer = ArchiveWriter::new(BufWriter::with_capacity(1 << 20, &mut *file)).map_err(CompressError::from)?;
    let kept = copy_original(&mut writer, original, tally)?;
    let written = seven_z_items(&mut writer, items, tally, skipped)?;
    check_read(written, items, skipped)?;
    let count = kept.len() + items.iter().filter(|i| i.dir).count() + written + marks.len();
    seven_z_marks(&mut writer, marks)?;
    let file = writer.finish()?.into_inner().map_err(IntoInnerError::into_error)?;
    reads_back(file, original.archive, &kept, count)
}

/// Copies the entries of `original` into `writer`, each block as planned. Returns the entries copied, in the order
/// the new 7z lists them.
///
/// # Errors
///
/// When the 7z can't be written, a block of the original can't be copied or unpacked, or the tab cancels.
fn copy_original<W: Write + Seek>(
    writer: &mut ArchiveWriter<W>,
    original: &Original,
    tally: &Tally,
) -> Result<Vec<usize>, WriteError> {
    let archive = original.archive;
    // Closed when this returns, before the swap replaces the file.
    let file = File::open(original.path).map_err(|e| WriteError::Source(e.into()))?;
    let mut packed = Counted {
        inner: Noted::new(BufReader::with_capacity(256 << 10, file), Failure::from),
        tally,
    };
    let mut copied = vec![false; archive.blocks.len()];
    let mut kept = Vec::with_capacity(archive.files.len());
    for (i, entry) in archive.files.iter().enumerate() {
        if original.dropped.contains(&i) {
            continue;
        }
        let block = archive.stream_map.file_block_index.get(i).copied().flatten();
        let Some(block) = block.filter(|_| entry.has_stream) else {
            writer
                .push_archive_entry::<File>(entry.clone(), None)
                .map_err(CompressError::from)?;
            kept.push(i);
            continue;
        };
        // A block's entries are all copied with its first one, so an empty entry listed between them comes after them.
        let Some(done) = copied.get_mut(block) else {
            return Err(damaged(Damage::MissingBlock));
        };
        if !std::mem::replace(done, true) {
            kept.extend(copy_block(writer, original, block, &mut packed, tally)?);
        }
    }
    Ok(kept)
}

/// Copies `block` of `original` into `writer` as planned, reading a block copied as packed from `packed`. Returns the
/// entries copied.
///
/// # Errors
///
/// When the block can't be copied or unpacked, an entry can't be packed again, or the tab cancels.
fn copy_block<'a, W: Write + Seek, R: Read + Seek>(
    writer: &mut ArchiveWriter<W>,
    original: &'a Original,
    block: usize,
    packed: &mut Counted<Noted<R>>,
    tally: &Tally,
) -> Result<&'a [usize], WriteError> {
    // `copy_original` found the block among the archive's, which `copies` and `in_block` have one of each for.
    let (Some(copy), Some(in_block)) = (original.copies.get(block), original.in_block.get(block)) else {
        return Err(damaged(Damage::MissingBlock));
    };
    match copy {
        BlockCopy::Packed => {
            writer
                .push_raw_block(original.archive, block, packed, |entry| entry.name.clone())
                .map_err(|e| match e {
                    // Refused for a block that the list of files maps wrongly or that the file cuts short.
                    sevenz_rust2::Error::Other(_) if !tally.stopped() => damaged(Damage::BlockCutShort),
                    e => write_failure(e, packed.inner.failure.take(), tally),
                })?;
            Ok(in_block)
        }
        BlockCopy::Repacked(entries) => {
            repack(writer, original, entries, tally)?;
            Ok(entries)
        }
        BlockCopy::Dropped => Ok(&[]),
    }
}

/// Unpacks `entries` of `original`, which are entries with data in one block, and packs each again.
///
/// # Errors
///
/// When the block can't be unpacked, an entry can't be packed, or the tab cancels.
fn repack<W: Write + Seek>(
    writer: &mut ArchiveWriter<W>,
    original: &Original,
    entries: &[usize],
    tally: &Tally,
) -> Result<(), WriteError> {
    let mut failed = None;
    let unread = original.source.read_each(
        original.path,
        entries,
        &mut |i, reader| {
            // Read errors here come from unpacking, so they are judged as extraction judges them.
            let mut reader = Counted {
                inner: Noted::new(reader, read_failure),
                tally,
            };
            #[expect(
                clippy::indexing_slicing,
                reason = "`i` is one of `entries`, which are places in `files`"
            )]
            let entry = original.archive.files[i].clone();
            if let Err(e) = writer.push_archive_entry(entry, Some(&mut reader)) {
                failed = Some(write_failure(e, reader.inner.failure.take(), tally));
            }
            failed.is_none()
        },
        &mut |_| !tally.stopped(),
    );
    if tally.stopped() {
        return Err(CompressError::Cancelled.into());
    }
    match (failed, unread.into_iter().next()) {
        (Some(e), _) => Err(e),
        (None, Some((_, failure))) => Err(WriteError::Source(failure)),
        (None, None) => Ok(()),
    }
}

/// Checks that the new 7z in `file` lists `count` entries, the first of them the `kept` entries of `original` as they
/// were.
///
/// # Errors
///
/// [`Error::Mismatch`] when it doesn't, or the error that seeking `file` hits.
fn reads_back(file: &mut File, original: &SevenZ, kept: &[usize], count: usize) -> Result<(), WriteError> {
    file.seek(SeekFrom::Start(0))?;
    let copy =
        SevenZ::read(&mut BufReader::new(file), &Password::empty()).map_err(|_| WriteError::Add(Error::Mismatch))?;
    let same = copy.files.len() == count
        && kept
            .iter()
            .zip(&copy.files)
            .all(|(&i, entry)| original.files.get(i).is_some_and(|was| is_copy_of(entry, was)));
    if same {
        Ok(())
    } else {
        Err(WriteError::Add(Error::Mismatch))
    }
}

/// Whether `copy` has the name, kind, size, modification date, attributes and CRC of `was`. An entry packed again may
/// have gained a CRC.
fn is_copy_of(copy: &ArchiveEntry, was: &ArchiveEntry) -> bool {
    copy.name == was.name
        && copy.is_directory == was.is_directory
        && copy.is_anti_item == was.is_anti_item
        && copy.has_stream == was.has_stream
        && copy.size == was.size
        && (!was.has_crc || (copy.has_crc && copy.crc == was.crc))
        && (copy.has_last_modified_date, copy.last_modified_date)
            == (was.has_last_modified_date, was.last_modified_date)
        && (copy.has_windows_attributes, copy.windows_attributes)
            == (was.has_windows_attributes, was.windows_attributes)
}

/// The error for damage in the original 7z, which `what` is.
fn damaged(what: Damage) -> WriteError {
    WriteError::Source(Failure::Damaged(what))
}

/// Why copying from the original 7z failed. Cancel comes first, then the `failure` that reading the original hit, and
/// the writer's own error `e` only when neither applies.
fn write_failure(e: sevenz_rust2::Error, failure: Option<Failure>, tally: &Tally) -> WriteError {
    match failure {
        _ if tally.stopped() => CompressError::Cancelled.into(),
        Some(failure) => WriteError::Source(failure),
        None => CompressError::from(e).into(),
    }
}

/// A reader of the original 7z that keeps why a read failed, so that damage in it is told apart from a failure to
/// write the new one.
struct Noted<R> {
    inner: R,
    /// The failure that a read error means for the original.
    failure_of: fn(io::Error) -> Failure,
    failure: Option<Failure>,
}

impl<R> Noted<R> {
    fn new(inner: R, failure_of: fn(io::Error) -> Failure) -> Noted<R> {
        Noted {
            inner,
            failure_of,
            failure: None,
        }
    }

    /// Keeps the failure that `e` means, and gives the writer an error of `e`'s kind that carries it.
    fn note(&mut self, e: io::Error) -> io::Error {
        let kind = e.kind();
        let failure = (self.failure_of)(e);
        self.failure = Some(failure.clone());
        io::Error::new(kind, failure)
    }
}

impl<R: Read> Read for Noted<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self.inner.read(buf) {
            Err(e) if e.kind() != io::ErrorKind::Interrupted => Err(self.note(e)),
            read => read,
        }
    }
}

impl<R: Seek> Seek for Noted<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.inner.seek(to).map_err(|e| self.note(e))
    }
}

#[cfg(test)]
mod tests {
    use super::super::add_to;
    use super::super::testing::{add, add_checked, fixture, marks, noise, past_the_caps, request};
    use super::*;
    use crate::archive::compress::testing::{lines_of, mark};
    use crate::archive::extract::testing::Scratch;
    use glint_model::marks::Marks;
    use glint_model::marks::lines::{Beside, Line, write_beside};
    use glint_model::paths::into_text;
    use sevenz_rust2::{ArchiveReader, NtTime, SIGNATURE_HEADER_SIZE, SourceReader};
    use std::cell::Cell;
    use std::collections::BTreeMap;
    use std::fs;
    use std::time::{Duration, UNIX_EPOCH};

    /// A 7z at `path` holding `entries` as (name, bytes), a name ending in `/` a folder and no bytes an empty file, all
    /// dated 2 January 2020 with an attribute. With `solid`, its folders and empty files come first, then its files in
    /// one block, as 7-Zip writes them; without, they come in order, a block for each file, as Compress writes them.
    fn write_7z(path: &Path, entries: &[(&str, &[u8])], solid: bool) {
        let date = NtTime::try_from(UNIX_EPOCH + Duration::from_secs(1_577_934_246)).unwrap();
        let entry = |name: &str| {
            let mut entry = match name.strip_suffix('/') {
                Some(dir) => ArchiveEntry::new_directory(dir),
                None => ArchiveEntry::new_file(name),
            };
            (entry.has_last_modified_date, entry.last_modified_date) = (true, date);
            entry.has_windows_attributes = true;
            entry.windows_attributes = if entry.is_directory { 0x10 } else { 0x20 };
            entry
        };
        let has_data = |name: &str, bytes: &[u8]| !name.ends_with('/') && !bytes.is_empty();
        let mut writer = ArchiveWriter::create(path).unwrap();
        if solid {
            let (files, others): (Vec<_>, Vec<_>) = entries.iter().partition(|&&(name, bytes)| has_data(name, bytes));
            for &&(name, _) in &others {
                writer.push_archive_entry::<&[u8]>(entry(name), None).unwrap();
            }
            if !files.is_empty() {
                let readers = files.iter().map(|&&(_, bytes)| SourceReader::new(bytes)).collect();
                writer
                    .push_archive_entries(files.iter().map(|&&(name, _)| entry(name)).collect(), readers)
                    .unwrap();
            }
        } else {
            for &(name, bytes) in entries {
                let reader = has_data(name, bytes).then_some(bytes);
                writer.push_archive_entry(entry(name), reader).unwrap();
            }
        }
        writer.finish().unwrap();
    }

    /// What the tests check of a 7z entry.
    #[derive(Debug, PartialEq)]
    struct Listed {
        name: String,
        dir: bool,
        data: bool,
        size: u64,
        crc: Option<u64>,
        modified: Option<NtTime>,
        attributes: Option<u32>,
    }

    /// Each entry of the 7z at `path`, in the order it lists them.
    fn listed(path: &Path) -> Vec<Listed> {
        SevenZ::open(path)
            .unwrap()
            .files
            .iter()
            .map(|e| Listed {
                name: e.name.clone(),
                dir: e.is_directory,
                data: e.has_stream,
                size: e.size,
                crc: e.has_crc.then_some(e.crc),
                modified: e.has_last_modified_date.then_some(e.last_modified_date),
                attributes: e.has_windows_attributes.then_some(e.windows_attributes),
            })
            .collect()
    }

    fn names_of(entries: &[Listed]) -> Vec<&str> {
        entries.iter().map(|e| e.name.as_str()).collect()
    }

    /// The bytes of each file in the 7z at `path`, by name.
    fn texts_of(path: &Path) -> BTreeMap<String, Vec<u8>> {
        let mut texts = BTreeMap::new();
        ArchiveReader::open(path, Password::empty())
            .unwrap()
            .for_each_entries(|entry, reader| {
                let mut bytes = Vec::new();
                reader.read_to_end(&mut bytes)?;
                if !entry.is_directory {
                    texts.insert(entry.name.clone(), bytes);
                }
                Ok(true)
            })
            .unwrap();
        texts
    }

    /// The bytes of each block of the 7z at `path` as they are packed, for blocks of one packed stream.
    fn packed_blocks(path: &Path) -> Vec<Vec<u8>> {
        let archive = SevenZ::open(path).unwrap();
        let bytes = fs::read(path).unwrap();
        let offsets = archive.stream_map.pack_stream_offsets();
        archive
            .stream_map
            .block_first_pack_stream_index()
            .iter()
            .map(|&first| {
                let start = usize::try_from(SIGNATURE_HEADER_SIZE + archive.pack_pos() + offsets[first]).unwrap();
                let len = usize::try_from(archive.pack_sizes()[first]).unwrap();
                bytes[start..start + len].to_vec()
            })
            .collect()
    }

    /// The text of a `.glint-marks` that marks each of `lines`, given as (name, marks).
    fn marks_text(lines: Vec<(&str, Marks)>) -> String {
        write_beside(&Beside {
            version: 1,
            lines: lines
                .into_iter()
                .map(|(name, marks)| Line {
                    name: name.into(),
                    marks,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        })
    }

    #[test]
    fn files_and_a_folder_go_after_the_7zs_entries_whose_blocks_are_copied_as_they_were_packed() {
        let dir = Scratch::new("add-7z");
        let seven = dir.join("bundle.7z");
        write_7z(
            &seven,
            &[
                ("docs/", b""),
                ("empty.txt", b""),
                ("docs/a.txt", b"alpha alpha alpha"),
                ("docs/b.txt", b"beta"),
            ],
            true,
        );
        let before = listed(&seven);
        let blocks = packed_blocks(&seven);
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let photos = dir.join("photos");
        fs::create_dir_all(photos.join("empty")).unwrap();
        fs::write(photos.join("p.jpg"), "jpg").unwrap();
        let missing = dir.join("missing.txt");
        let (bytes, skipped) = add(&[&new, &photos, &missing], &seven).unwrap();
        assert_eq!(bytes, 6);
        assert_eq!(
            skipped.iter().map(|s| s.path.as_str()).collect::<Vec<_>>(),
            [into_text(&missing)]
        );
        let after = listed(&seven);
        assert_eq!(
            after[..4],
            before[..],
            "names, sizes, CRCs, dates and attributes as they were"
        );
        assert_eq!(
            names_of(&after),
            [
                "docs",
                "empty.txt",
                "docs/a.txt",
                "docs/b.txt",
                "new.txt",
                "photos",
                "photos/empty",
                "photos/p.jpg"
            ]
        );
        assert_eq!(
            packed_blocks(&seven)[0],
            blocks[0],
            "the solid block copied byte for byte"
        );
        let texts = texts_of(&seven);
        assert_eq!(texts["docs/a.txt"], b"alpha alpha alpha");
        assert_eq!(texts["docs/b.txt"], b"beta");
        assert_eq!(texts["empty.txt"], b"");
        assert_eq!(texts["new.txt"], b"new");
        assert_eq!(texts["photos/p.jpg"], b"jpg");
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 3, "no temp file is left");
    }

    #[test]
    fn an_empty_7z_takes_the_files() {
        let dir = Scratch::new("add-7z-empty");
        let seven = dir.join("empty.7z");
        write_7z(&seven, &[], false);
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        add(&[&new], &seven).unwrap();
        assert_eq!(names_of(&listed(&seven)), ["new.txt"]);
        assert_eq!(texts_of(&seven)["new.txt"], b"new");
    }

    #[test]
    fn a_name_taken_at_the_top_of_a_7z_is_numbered_and_its_entries_are_kept() {
        let dir = Scratch::new("add-7z-names");
        let seven = dir.join("bundle.7z");
        write_7z(&seven, &[("report.pdf", b"old report"), ("Photos/x.jpg", b"x")], false);
        let before = listed(&seven);
        let blocks = packed_blocks(&seven);
        let new = dir.join("new");
        fs::create_dir_all(new.join("photos")).unwrap();
        fs::write(new.join("report.pdf"), "new report").unwrap();
        fs::write(new.join("photos").join("y.jpg"), "y").unwrap();
        add(&[&new.join("report.pdf"), &new.join("photos")], &seven).unwrap();
        let after = listed(&seven);
        assert_eq!(after[..2], before[..]);
        assert_eq!(packed_blocks(&seven)[..2], blocks[..], "the old entries byte for byte");
        assert_eq!(
            names_of(&after[2..]),
            ["report (2).pdf", "photos (2)", "photos (2)/y.jpg"]
        );
        let texts = texts_of(&seven);
        assert_eq!(texts["report.pdf"], b"old report");
        assert_eq!(texts["report (2).pdf"], b"new report");
        assert_eq!(texts["photos (2)/y.jpg"], b"y");
    }

    #[test]
    fn files_go_into_a_folder_of_the_7z_beside_what_it_holds() {
        let dir = Scratch::new("add-7z-folder");
        let seven = dir.join("bundle.7z");
        write_7z(
            &seven,
            &[("Docs/", b""), ("Docs/a.txt", b"alpha"), ("a.txt", b"top")],
            true,
        );
        let new = dir.join("a.txt");
        fs::write(&new, "new").unwrap();
        let packed = add_checked(&[&new], &seven, "docs").unwrap();
        assert_eq!(
            names_of(&listed(&seven)),
            ["Docs", "Docs/a.txt", "a.txt", "Docs/a (2).txt"]
        );
        assert_eq!(texts_of(&seven)["Docs/a (2).txt"], b"new");
        assert_eq!(packed.items, [into_text(seven.join("Docs").join("a (2).txt"))]);
        assert_eq!(packed.whole, [new]);
    }

    #[test]
    fn the_new_items_marks_join_a_7zs_whether_its_marks_have_a_block_of_their_own_or_share_one() {
        let dir = Scratch::new("add-7z-marks");
        let top = marks_text(vec![
            ("a.txt", marks(Some("Red"), &[])),
            ("b.txt", marks(Some("Blue"), &[])),
        ]);
        let new = dir.join("b.txt");
        fs::write(&new, "b").unwrap();
        mark(&new, None, &["x"], None);
        for solid in [false, true] {
            let seven = dir.join(format!("bundle-{solid}.7z"));
            write_7z(
                &seven,
                &[("a.txt", b"a"), (".glint-marks", top.as_bytes()), ("c.txt", b"c")],
                solid,
            );
            let before = listed(&seven);
            add(&[&new], &seven).unwrap();
            let after = listed(&seven);
            assert_eq!(
                names_of(&after),
                ["a.txt", "c.txt", "b.txt", ".glint-marks"],
                "solid: {solid}"
            );
            // A shared block is packed again, so its entries are compared by their listing, not their packed bytes.
            assert_eq!(after[0], before[0], "solid: {solid}");
            assert_eq!(after[1], before[2], "solid: {solid}");
            let texts = texts_of(&seven);
            assert_eq!(
                lines_of(&String::from_utf8_lossy(&texts[".glint-marks"])),
                [
                    ("a.txt".to_string(), marks(Some("Red"), &[])),
                    ("b.txt".to_string(), marks(None, &["x"]))
                ],
                "solid: {solid}"
            );
            assert_eq!(texts["a.txt"], b"a");
            assert_eq!(texts["c.txt"], b"c");
            assert_eq!(texts["b.txt"], b"b");
        }
    }

    #[test]
    fn a_7z_with_password_protected_files_or_list_is_refused_and_left_as_it_was() {
        let dir = Scratch::new("add-7z-encrypted");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        for name in ["encrypted.7z", "encrypted-list.7z"] {
            let seven = fixture(name, &dir);
            let before = fs::read(&seven).unwrap();
            let result = add(&[&new], &seven);
            assert!(
                matches!(result, Err(ArchiveError::Add(Error::Encrypted))),
                "{name}: {result:?}"
            );
            assert_eq!(fs::read(&seven).unwrap(), before, "{name}");
        }
    }

    #[test]
    fn a_cancel_part_way_leaves_the_7z_as_it_was_and_no_temp_file() {
        let dir = Scratch::new("add-7z-cancel");
        let seven = dir.join("bundle.7z");
        write_7z(&seven, &[("a.txt", b"a")], false);
        let before = fs::read(&seven).unwrap();
        let big = dir.join("big.bin");
        fs::write(&big, noise(32 << 20)).unwrap();
        let cancel = AtomicBool::new(false);
        let reported = Cell::new(0);
        let result = add_to(&request(&[&big], &seven), &cancel, &|done, total| {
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
        assert_eq!(fs::read(&seven).unwrap(), before);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2, "no temp file is left");
    }

    #[test]
    fn a_7z_cut_short_or_with_a_damaged_block_to_pack_again_is_refused() {
        let dir = Scratch::new("add-7z-damaged");
        let new = dir.join("b.txt");
        fs::write(&new, "b").unwrap();
        mark(&new, None, &["x"], None);
        let seven = dir.join("bundle.7z");
        // Marks with a line, so that they have data and share the block.
        let top = marks_text(vec![("a.txt", marks(Some("Red"), &[]))]);
        // LZMA2 stores noise uncompressed, so a byte changed in it damages a.txt and no other entry.
        let noise = noise(4096);
        write_7z(&seven, &[(".glint-marks", top.as_bytes()), ("a.txt", &noise)], true);
        let whole = fs::read(&seven).unwrap();
        let middle = {
            let archive = SevenZ::open(&seven).unwrap();
            usize::try_from(SIGNATURE_HEADER_SIZE + archive.pack_pos() + archive.pack_sizes()[0] / 2).unwrap()
        };
        // Its list of files, at its end, cut short.
        let cut = &whole[..whole.len() - 20];
        fs::write(&seven, cut).unwrap();
        let result = add(&[&new], &seven);
        assert!(
            matches!(result, Err(ArchiveError::Failure(Failure::Damaged(_)))),
            "{result:?}"
        );
        assert_eq!(fs::read(&seven).unwrap(), cut);
        // A byte of a.txt changed in the block it shares with the marks. The new line has that block packed again,
        // where the marks still read and a.txt fails its CRC.
        let mut flipped = whole.clone();
        flipped[middle] ^= 0x55;
        fs::write(&seven, &flipped).unwrap();
        let result = add(&[&new], &seven);
        assert!(
            matches!(result, Err(ArchiveError::Failure(Failure::Damaged(_)))),
            "{result:?}"
        );
        assert_eq!(fs::read(&seven).unwrap(), flipped);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2, "no temp file is left");
    }

    /// A merged top `.glint-marks` would lose the lines past the caps of what is read, so a 7z whose own goes past
    /// them, by its bytes or its lines, is left as it was.
    #[test]
    fn a_7z_whose_top_marks_go_past_the_caps_is_refused_and_left_as_it_was() {
        let dir = Scratch::new("add-7z-big-marks");
        let new = dir.join("a.txt");
        fs::write(&new, "new").unwrap();
        mark(&new, Some("Red"), &[], None);
        for (at, top) in past_the_caps().iter().enumerate() {
            let seven = dir.join(format!("bundle-{at}.7z"));
            write_7z(&seven, &[("b.txt", b"b"), (".glint-marks", top.as_bytes())], false);
            let before = fs::read(&seven).unwrap();
            let result = add(&[&new], &seven);
            assert!(
                matches!(result, Err(ArchiveError::Add(Error::MarksTooBig))),
                "{at}: {result:?}"
            );
            assert_eq!(fs::read(&seven).unwrap(), before);
        }
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 3, "no temp file is left");
    }

    #[test]
    fn damaged_marks_at_the_top_of_a_7z_are_refused_as_damage() {
        let dir = Scratch::new("add-7z-damaged-marks");
        let new = dir.join("new.txt");
        fs::write(&new, "new").unwrap();
        let seven = dir.join("bundle.7z");
        // LZMA2 stores noise as it is, so a byte changed in it fails the CRC of the marks and no other check.
        let noise = noise(4096);
        write_7z(&seven, &[("a.txt", b"a"), (".glint-marks", &noise)], false);
        let mut damaged = fs::read(&seven).unwrap();
        let at = damaged.windows(8).position(|w| w == &noise[2048..2056]).unwrap();
        damaged[at] ^= 0x55;
        fs::write(&seven, &damaged).unwrap();
        let result = add(&[&new], &seven);
        assert!(
            matches!(result, Err(ArchiveError::Failure(Failure::Damaged(_)))),
            "{result:?}"
        );
        assert_eq!(fs::read(&seven).unwrap(), damaged);
        assert_eq!(fs::read_dir(&*dir).unwrap().count(), 2, "no temp file is left");
    }
}
