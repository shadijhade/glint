//! Saves a volume's index to disk and loads it back, so a restart replays only the journal since the
//! snapshot instead of reading the whole MFT again.
//!
//! Layout (little-endian): magic, format version, growth horizon, volume serial number, journal id and
//! next USN the index is current to, save time, the five array lengths, then the records (28 bytes each),
//! the links (20 bytes each), the name arena, the growth marks (24 bytes each) and notes (16 bytes each),
//! and a checksum of everything before it.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]
#![cfg_attr(
    not(test),
    deny(clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_sign_loss)
)]

use crate::growth::{Growth, Mark, Note};
use crate::le;
use crate::tree::{IdMap, LINK_FOLDED, LINK_USED, Link, NONE, Rec, Tree};
use crate::wtf8;
use std::fs;
use std::io::{self, IntoInnerError, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"SHUIIDX\0";
/// Bumped whenever the meaning of the arrays changes.
///
/// - 2: NTFS-internal attribute bits dropped.
/// - 3: files created in a folder that took over a deleted file's record are no longer lost. One fresh scan
///   recovers what an older service lost that way.
/// - 4: folder sizes at daily marks.
/// - 5: links with the same name share it in the arena.
/// - 6: names are kept in WTF-8, unpaired surrogates included. An older snapshot with a name that holds U+FFFD
///   loads with `lossy_names` set, and one fresh scan brings back what the disk has there.
/// - 7: the copies names are matched by have İ and ı as i.
const FORMAT: u32 = 7;
/// The format before İ and ı were folded to i. It is still read, and the copies are folded anew once it is loaded.
const DOTTED: u32 = 6;
/// The format before names were kept in WTF-8. It is still read.
const LOSSY: u32 = 5;
/// The format before names were shared. It is still read, and names are shared once it is loaded.
const UNSHARED: u32 = 4;
/// What a format before 6 wrote for each unpaired surrogate in a name.
const REPLACEMENT: &[u8] = "\u{FFFD}".as_bytes();
pub(crate) const HEADER: usize = 8 + 4 + 4 + 8 * 4 + 8 * 5;
const REC: usize = 28;
const LINK: usize = 20;
const MARK: usize = 24;
const NOTE: usize = 16;

/// What a snapshot records about the volume and the moment it was saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Meta {
    /// The volume's serial number, to tell a snapshot of another volume.
    pub volume_serial: u64,
    /// The change journal's id, which differs once the journal is recreated.
    pub journal_id: u64,
    /// The journal position the index is current to.
    pub next_usn: i64,
    /// Unix milliseconds.
    pub saved_at: i64,
    /// Whether the snapshot is of a format from before names were kept in WTF-8 and one of its names holds U+FFFD,
    /// which may stand for an unpaired surrogate on the disk. Saving ignores it.
    pub lossy_names: bool,
}

/// Which snapshot a file saved beside it (ReFS's record ids, the marks, the history) goes with: the journal position
/// the snapshot is current to, and when it was saved. The files are written one after the other, and a crash between
/// them, or a save of one that fails, leaves files that don't go together, whose record numbers may have gone to other
/// files since. Such a file is refused and the drive is read again, or, for the history, its file references are
/// forgotten.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    /// The snapshot's [`Meta::next_usn`].
    pub next_usn: i64,
    /// The snapshot's [`Meta::saved_at`].
    pub saved_at: i64,
}

impl From<&Meta> for Pair {
    fn from(meta: &Meta) -> Pair {
        Pair {
            next_usn: meta.next_usn,
            saved_at: meta.saved_at,
        }
    }
}

/// A checksum that mixes the words in order, fast enough to be negligible next to the disk.
#[derive(Default)]
pub(crate) struct Checksum {
    hash: u64,
    pending: Vec<u8>,
}

impl Checksum {
    pub(crate) fn update(&mut self, mut bytes: &[u8]) {
        if !self.pending.is_empty() {
            let (first, rest) = bytes.split_at((8 - self.pending.len()).min(bytes.len()));
            self.pending.extend_from_slice(first);
            bytes = rest;
            if let Some(&word) = self.pending.first_chunk::<8>() {
                self.mix(u64::from_le_bytes(word));
                self.pending.clear();
            }
        }
        let (words, rest) = bytes.as_chunks::<8>();
        for word in words {
            self.mix(u64::from_le_bytes(*word));
        }
        self.pending.extend_from_slice(rest);
    }

    fn mix(&mut self, word: u64) {
        self.hash = (self.hash.rotate_left(23) ^ word).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }

    pub(crate) fn finish(mut self) -> u64 {
        let mut last = [0u8; 8];
        for (to, from) in last.iter_mut().zip(&self.pending) {
            *to = *from;
        }
        self.mix(u64::from_le_bytes(last) ^ self.pending.len() as u64);
        self.hash
    }
}

/// Writes the snapshot to `path` atomically (a temporary file, then a rename).
///
/// # Errors
///
/// Any error from creating, writing or syncing the temporary file, or from renaming it to `path`.
pub fn save(path: &Path, tree: &Tree, meta: &Meta) -> io::Result<()> {
    write(path, tree, meta)?.finish()
}

/// A snapshot written to its temporary file but not yet flushed to disk or renamed into place.
#[derive(Debug)]
pub struct Written {
    file: fs::File,
    temp: std::path::PathBuf,
    path: std::path::PathBuf,
}

impl Written {
    /// Flushes the file to disk (`FlushFileBuffers`, up to half a second for a big index), then renames it into
    /// place. It needs no tree. The engine calls it after releasing the tree lock, so a writer arriving
    /// meanwhile doesn't block every search behind it.
    ///
    /// # Errors
    ///
    /// Any error from syncing the file or renaming it into place.
    pub fn finish(self) -> io::Result<()> {
        self.file.sync_all()?;
        drop(self.file);
        fs::rename(&self.temp, &self.path)
    }
}

/// Writes the snapshot of `tree` to `path`'s temporary file. [`Written::finish`] completes [`save`].
///
/// # Errors
///
/// Any error from creating or writing the temporary file.
pub fn write(path: &Path, tree: &Tree, meta: &Meta) -> io::Result<Written> {
    let temp = path.with_extension("tmp");
    let mut file = io::BufWriter::with_capacity(1 << 20, fs::File::create(&temp)?);
    let mut sum = Checksum::default();
    let mut put = |file: &mut io::BufWriter<fs::File>, bytes: &[u8]| -> io::Result<()> {
        sum.update(bytes);
        file.write_all(bytes)
    };

    let (horizon, marks, notes) = tree.growth.parts();
    let mut header = Vec::with_capacity(HEADER);
    header.extend_from_slice(MAGIC);
    header.extend_from_slice(&FORMAT.to_le_bytes());
    header.extend_from_slice(&u32::from(horizon).to_le_bytes());
    for value in [
        meta.volume_serial,
        meta.journal_id,
        meta.next_usn.cast_unsigned(),
        meta.saved_at.cast_unsigned(),
    ] {
        header.extend_from_slice(&value.to_le_bytes());
    }
    for len in [
        tree.recs.len(),
        tree.links.len(),
        tree.names.len(),
        marks.len(),
        notes.len(),
    ] {
        header.extend_from_slice(&(len as u64).to_le_bytes());
    }
    put(&mut file, &header)?;

    let mut buf = Vec::with_capacity(REC * 4096);
    for chunk in tree.recs.chunks(4096) {
        buf.clear();
        for r in chunk {
            buf.extend_from_slice(&r.size().to_le_bytes());
            buf.extend_from_slice(&r.modified.to_le_bytes());
            buf.extend_from_slice(&r.attrs().to_le_bytes());
            buf.extend_from_slice(&r.first_link.to_le_bytes());
            buf.extend_from_slice(&r.seq().to_le_bytes());
            buf.extend_from_slice(&r.flags().to_le_bytes());
        }
        put(&mut file, &buf)?;
    }
    for (i, chunk) in tree.links.chunks(4096).enumerate() {
        buf.clear();
        for (j, l) in chunk.iter().enumerate() {
            buf.extend_from_slice(&l.rec.to_le_bytes());
            buf.extend_from_slice(&l.parent.to_le_bytes());
            buf.extend_from_slice(&l.name.to_le_bytes());
            buf.extend_from_slice(&l.len.to_le_bytes());
            buf.extend_from_slice(&l.flags.to_le_bytes());
            let next = u32::try_from(i * 4096 + j).map_or(NONE, |id| tree.next_name(id));
            buf.extend_from_slice(&next.to_le_bytes());
        }
        put(&mut file, &buf)?;
    }
    put(&mut file, &tree.names)?;
    buf.clear();
    for m in marks {
        buf.extend_from_slice(&u64::from(m.epoch).to_le_bytes());
        buf.extend_from_slice(&m.at.to_le_bytes());
        buf.extend_from_slice(&m.total.to_le_bytes());
    }
    put(&mut file, &buf)?;
    for chunk in notes.chunks(4096) {
        buf.clear();
        for n in chunk {
            buf.extend_from_slice(&n.rec.to_le_bytes());
            buf.extend_from_slice(&n.seq.to_le_bytes());
            buf.extend_from_slice(&n.epoch.to_le_bytes());
            buf.extend_from_slice(&n.before.to_le_bytes());
        }
        put(&mut file, &buf)?;
    }
    file.write_all(&sum.finish().to_le_bytes())?;
    let file = file.into_inner().map_err(IntoInnerError::into_error)?;
    Ok(Written {
        file,
        temp,
        path: path.to_path_buf(),
    })
}

/// Why a file saved by the service, such as a snapshot, the marks beside it or a drive's history, can't be used.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// The file can't be read.
    #[error("it can't be read: {0}")]
    Io(#[from] io::Error),
    /// The file isn't a snapshot of this format.
    #[error("it isn't of this format")]
    Format,
    /// The header's counts don't add up to the file's size.
    #[error("its size doesn't match its header")]
    Size,
    /// The stored checksum differs from the contents'.
    #[error("its checksum doesn't match")]
    Checksum,
    /// The checksum is valid, but the contents can't be followed safely.
    #[error("{0}")]
    Damaged(&'static str),
    /// The file was saved beside another snapshot than the one it is read with.
    #[error("it was saved with another snapshot")]
    OtherSnapshot,
}

/// Reads the snapshot saved at `path`.
///
/// # Errors
///
/// `Io` when the file can't be read, `Format` when it isn't a snapshot of this format, `Size` or `Checksum` when its
/// size or checksum doesn't match, and `Damaged` when what it says can't be followed.
pub fn load(path: &Path) -> Result<(Tree, Meta), LoadError> {
    let file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    // Decoded while reading, so the raw file and the index never occupy memory together.
    decode_from(io::BufReader::with_capacity(1 << 20, file), len)
}

/// A snapshot read from `bytes`.
///
/// # Errors
///
/// As `load`, but for `Io`.
#[cfg(any(test, fuzzing))]
pub(crate) fn decode(bytes: &[u8]) -> Result<(Tree, Meta), LoadError> {
    decode_from(bytes, bytes.len() as u64)
}

/// Reads a snapshot's sections in order, summing them for the checksum.
struct Input<R> {
    from: R,
    sum: Checksum,
}

impl<R: io::Read> Input<R> {
    /// Reads exactly `buf.len()` bytes, and sums them.
    ///
    /// # Errors
    ///
    /// When the input ends before `buf` is full, or can't be read.
    fn fill(&mut self, buf: &mut [u8]) -> io::Result<()> {
        self.from.read_exact(buf)?;
        self.sum.update(buf);
        Ok(())
    }

    /// `count` items of `size` bytes, each made by `item` from its index and bytes.
    ///
    /// # Errors
    ///
    /// As `fill`.
    fn items<T>(&mut self, count: usize, size: usize, mut item: impl FnMut(usize, &[u8]) -> T) -> io::Result<Vec<T>> {
        let mut items = Vec::with_capacity(count);
        let mut chunk = vec![0u8; size * 4096];
        while items.len() < count {
            // Only the last chunk is shorter.
            chunk.truncate((count - items.len()).min(4096) * size);
            self.fill(&mut chunk)?;
            for one in chunk.chunks_exact(size) {
                items.push(item(items.len(), one));
            }
        }
        Ok(items)
    }
}

// The readers below take a header or one `chunks_exact` item that the caller has in full. A field past its
// end would be a bug in this file's layouts, not damage in a snapshot.
const WITHIN: &str = "the field lies inside its fixed-size header or item";

/// The 16-bit little-endian number in `bytes` at `at`.
///
/// # Panics
///
/// If `bytes` holds no number at `at`. Every caller reads inside a header or a chunk it has sized.
fn u16_in(bytes: &[u8], at: usize) -> u16 {
    le::u16_at(bytes, at).expect(WITHIN)
}

/// The 32-bit little-endian number in `bytes` at `at`.
///
/// # Panics
///
/// If `bytes` holds no number at `at`. Every caller reads inside a header or a chunk it has sized.
fn u32_in(bytes: &[u8], at: usize) -> u32 {
    le::u32_at(bytes, at).expect(WITHIN)
}

/// The 64-bit little-endian number in `bytes` at `at`.
///
/// # Panics
///
/// If `bytes` holds no number at `at`. Every caller reads inside a header or a chunk it has sized.
fn u64_in(bytes: &[u8], at: usize) -> u64 {
    le::u64_at(bytes, at).expect(WITHIN)
}

/// Checks that everything the index will follow stays in bounds.
///
/// # Errors
///
/// `Damaged` when a record or link points outside the links, records or names, when a name isn't WTF-8, or when a
/// record's names don't form a chain of its own links that ends.
fn check_links(rec_list: &[Rec], link_list: &[Link], arena: &[u8], next_names: &IdMap) -> Result<(), LoadError> {
    const LINK_OUT_OF_BOUNDS: &str = "a link is out of bounds";
    // Everything the index follows must stay in bounds, whatever the file says.
    let valid_link = |id: u32| id == NONE || (id as usize) < link_list.len();
    if !rec_list.iter().all(|r| valid_link(r.first_link)) {
        return Err(LoadError::Damaged("a record points past its links"));
    }
    if !next_names.values().all(|&next| valid_link(next)) {
        return Err(LoadError::Damaged(LINK_OUT_OF_BOUNDS));
    }
    for link in link_list.iter().filter(|l| l.flags & LINK_USED != 0) {
        let name_end = link.name as usize + usize::from(link.len);
        let folded_ok = link.flags & LINK_FOLDED == 0
            || le::u16_at(arena, name_end).is_some_and(|len| name_end + 2 + usize::from(len) <= arena.len());
        let ok = (link.rec as usize) < rec_list.len()
            && (link.parent == NONE || (link.parent as usize) < rec_list.len())
            && arena.get(link.name as usize..name_end).is_some_and(wtf8::is_wtf8)
            && folded_ok;
        if !ok {
            return Err(LoadError::Damaged(LINK_OUT_OF_BOUNDS));
        }
    }
    // Each record's names must be a terminated chain of its own links in use. Anything else would run past the
    // end of the links or loop forever.
    for (n, rec) in rec_list.iter().enumerate() {
        let (mut id, mut steps) = (rec.first_link, 0);
        while id != NONE {
            let its_own = link_list
                .get(id as usize)
                .is_some_and(|link| link.flags & LINK_USED != 0 && link.rec as usize == n);
            if !its_own || steps == link_list.len() {
                return Err(LoadError::Damaged("its names are tangled"));
            }
            (id, steps) = (next_names.get(&id).copied().unwrap_or(NONE), steps + 1);
        }
    }
    Ok(())
}

/// The decoded header of a snapshot.
struct Header {
    meta: Meta,
    format: u32,
    /// How many days of growth marks the snapshot keeps.
    horizon: u32,
    recs: usize,
    links: usize,
    names: usize,
    marks: usize,
    notes: usize,
}

impl Header {
    /// Reads the header of a snapshot of `len` bytes, and checks that its counts add up to `len`.
    ///
    /// # Errors
    ///
    /// `Format` when `h` isn't a snapshot header of this format, and `Size` when its counts can't add up to `len`.
    fn parse(h: &[u8], len: u64) -> Result<Header, LoadError> {
        let format = u32_in(h, 8);
        if !h.starts_with(MAGIC) || ![FORMAT, DOTTED, LOSSY, UNSHARED].contains(&format) {
            return Err(LoadError::Format);
        }
        let meta = Meta {
            volume_serial: u64_in(h, 16),
            journal_id: u64_in(h, 24),
            next_usn: u64_in(h, 32).cast_signed(),
            saved_at: u64_in(h, 40).cast_signed(),
            lossy_names: false,
        };
        let count = |at| usize::try_from(u64_in(h, at)).map_err(|_| LoadError::Size);
        let (recs, links, names) = (count(48)?, count(56)?, count(64)?);
        let (marks, notes) = (count(72)?, count(80)?);
        let body = recs.checked_mul(REC).and_then(|r| {
            let growth = marks.checked_mul(MARK)?.checked_add(notes.checked_mul(NOTE)?)?;
            links
                .checked_mul(LINK)?
                .checked_add(r)?
                .checked_add(names)?
                .checked_add(growth)
        });
        // So nothing below allocates more than the file can hold.
        if body.and_then(|b| b.checked_add(HEADER + 8)).map(|n| n as u64) != Some(len) {
            return Err(LoadError::Size);
        }
        Ok(Header {
            meta,
            format,
            horizon: u32_in(h, 12),
            recs,
            links,
            names,
            marks,
            notes,
        })
    }
}

/// A snapshot of `len` bytes from `from`.
///
/// # Errors
///
/// As `load`, but for what the reader raises: `Io` when `from` ends early or can't be read.
fn decode_from(from: impl io::Read, len: u64) -> Result<(Tree, Meta), LoadError> {
    let mut input = Input {
        from,
        sum: Checksum::default(),
    };
    if len < (HEADER + 8) as u64 {
        return Err(LoadError::Format);
    }
    let mut header = [0u8; HEADER];
    input.fill(&mut header)?;
    let Header {
        mut meta,
        format,
        horizon,
        recs,
        links,
        names,
        marks,
        notes,
    } = Header::parse(&header, len)?;

    let rec_list = input.items(recs, REC, |_, b| {
        Rec::new(
            u64_in(b, 0),
            u64_in(b, 8).cast_signed(),
            u32_in(b, 16),
            u32_in(b, 20),
            u16_in(b, 24),
            u16_in(b, 26),
        )
    })?;
    let mut next_names = IdMap::default();
    let link_list = input.items(links, LINK, |id, b| {
        let link = Link {
            rec: u32_in(b, 0),
            parent: u32_in(b, 4),
            name: u32_in(b, 8),
            len: u16_in(b, 12),
            flags: u16_in(b, 14),
        };
        let next = u32_in(b, 16);
        if next != NONE
            && link.flags & LINK_USED != 0
            && let Ok(id) = u32::try_from(id)
        {
            next_names.insert(id, next);
        }
        link
    })?;
    let mut arena = vec![0u8; names];
    input.fill(&mut arena)?;
    // Only a name with U+FFFD can differ from the disk, so an older snapshot without one needs no fresh scan.
    meta.lossy_names = format <= LOSSY && arena.windows(REPLACEMENT.len()).any(|bytes| bytes == REPLACEMENT);
    let mark_list = input.items(marks, MARK, |_, b| Mark {
        epoch: u16_in(b, 0),
        at: u64_in(b, 8).cast_signed(),
        total: u64_in(b, 16),
    })?;
    let note_list = input.items(notes, NOTE, |_, b| Note {
        rec: u32_in(b, 0),
        seq: u16_in(b, 4),
        epoch: u16_in(b, 6),
        before: u64_in(b, 8),
    })?;
    let mut stored = [0u8; 8];
    input.from.read_exact(&mut stored)?;
    if input.sum.finish() != u64::from_le_bytes(stored) {
        return Err(LoadError::Checksum);
    }
    // Inconsistent notes only lose the growth history. The index itself is fine.
    let growth = u16::try_from(horizon)
        .ok()
        .and_then(|horizon| Growth::from_parts(horizon, mark_list, note_list))
        .unwrap_or_default();

    check_links(&rec_list, &link_list, &arena, &next_names)?;
    if format != FORMAT {
        Tree::refold(&mut arena, &link_list);
    }
    let mut tree = Tree::from_parts(rec_list, link_list, arena, next_names);
    if format == UNSHARED {
        tree.compact();
    }
    tree.growth = growth;
    Ok((tree, meta))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::{Excludes, NameMatcher};
    use crate::tree::{ROOT, RecordState, Search, make_ref};
    use crate::wtf8::Wtf8Buf;
    use glint_query::Filters;
    use std::collections::HashMap;
    use std::path::PathBuf;

    fn sample() -> Tree {
        let mut tree = Tree::default();
        tree.set_record(
            ROOT,
            &RecordState {
                seq: 5,
                dir: true,
                ..Default::default()
            },
        );
        tree.set_record(
            20,
            &RecordState {
                seq: 1,
                dir: true,
                names: vec![(make_ref(ROOT, 5), "Üsers".into())],
                ..Default::default()
            },
        );
        tree.set_record(
            21,
            &RecordState {
                seq: 1,
                size: 42,
                modified: 9,
                attrs: 0x20,
                names: vec![(make_ref(20, 1), "a.txt".into())],
                ..Default::default()
            },
        );
        tree.set_record(
            22,
            &RecordState {
                seq: 1,
                size: 8,
                names: vec![(make_ref(20, 1), "gone.txt".into())],
                ..Default::default()
            },
        );
        tree.remove_record(22);
        tree
    }

    fn sample_meta() -> Meta {
        Meta {
            volume_serial: 0xABCD,
            journal_id: 7,
            next_usn: 123_456,
            saved_at: 1,
            lossy_names: false,
        }
    }

    /// An empty folder for one test's snapshot.
    fn scratch_dir(test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glint-index-snapshot-{}-{test}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The snapshot in `bytes` marked as of `format`, with its checksum put right.
    fn with_format(bytes: &[u8], format: u32) -> Vec<u8> {
        let mut bytes = bytes.to_vec();
        bytes[8..12].copy_from_slice(&format.to_le_bytes());
        let end = bytes.len() - 8;
        let mut sum = Checksum::default();
        sum.update(&bytes[..end]);
        let sum = sum.finish();
        bytes[end..].copy_from_slice(&sum.to_le_bytes());
        bytes
    }

    #[test]
    fn round_trips() {
        let dir = scratch_dir("round-trips");
        let path = dir.join("C.idx");
        let meta = sample_meta();
        let mut tree = sample();
        // A mark, then a.txt grows. The folder's earlier size is noted.
        tree.growth.mark(1, 42);
        tree.set_record(
            21,
            &RecordState {
                seq: 1,
                size: 50,
                modified: 9,
                attrs: 0x20,
                names: vec![(make_ref(20, 1), "a.txt".into())],
                ..Default::default()
            },
        );
        // And a file with two names, the second in the side table.
        tree.set_record(
            24,
            &RecordState {
                seq: 1,
                size: 5,
                names: vec![
                    (make_ref(ROOT, 5), "one.lnk".into()),
                    (make_ref(ROOT, 5), "two.lnk".into()),
                ],
                ..Default::default()
            },
        );
        save(&path, &tree, &meta).unwrap();
        let (loaded, loaded_meta) = load(&path).unwrap();
        assert_eq!(loaded_meta, meta);
        assert_eq!(loaded.recs, tree.recs);
        assert_eq!(loaded.links, tree.links);
        assert_eq!(loaded.next_names, tree.next_names);
        assert_eq!(
            loaded.links_of(24).map(|id| loaded.name(id)).collect::<Vec<_>>(),
            ["two.lnk", "one.lnk"]
        );
        assert_eq!(loaded.resolve("üsers"), Some(20));
        let matcher = NameMatcher::new("txt").unwrap();
        let excludes = Excludes::default();
        let found = loaded.search(&Search {
            matcher: &matcher,
            filters: &Filters::default(),
            now: 0,
            scopes: &[ROOT],
            hidden: true,
            excludes: &excludes,
        });
        assert_eq!(
            found
                .iter()
                .map(|&id| String::from_utf8(loaded.path(id, &mut HashMap::new()).unwrap()).unwrap())
                .collect::<Vec<_>>(),
            [r"Üsers\a.txt"]
        );
        assert_eq!(loaded.rec(20).unwrap().size(), 50);
        assert_eq!(loaded.growth.last().map(|m| (m.at, m.total)), Some((1, 42)));
        assert_eq!(loaded.growth.then(20, 1, 0, 50), Some(42));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn damaged_snapshots_are_refused() {
        let dir = scratch_dir("damaged");
        let path = dir.join("C.idx");
        save(&path, &sample(), &sample_meta()).unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes[HEADER + 3] ^= 1;
        assert!(matches!(decode(&bytes), Err(LoadError::Checksum)));
        assert!(decode(&bytes[..bytes.len() - 1]).is_err());
        assert!(decode(b"nothing").is_err());
        // A snapshot with a valid checksum but a name chain that loops is refused.
        let mut looped = sample();
        let first = looped.recs[21].first_link;
        looped.next_names.insert(first, first);
        save(&path, &looped, &sample_meta()).unwrap();
        assert!(matches!(load(&path), Err(LoadError::Damaged("its names are tangled"))));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn snapshots_from_before_names_were_shared_still_load() {
        let dir = scratch_dir("unshared");
        let path = dir.join("C.idx");
        let meta = sample_meta();
        let excludes = Excludes::default();
        let mut twice = sample();
        twice.set_record(
            23,
            &RecordState {
                seq: 1,
                size: 3,
                names: vec![(make_ref(ROOT, 5), "a.txt".into())],
                ..Default::default()
            },
        );
        save(&path, &twice, &meta).unwrap();
        let bytes = with_format(&fs::read(&path).unwrap(), UNSHARED);
        let (old, _) = decode(&bytes).unwrap();
        // "gone.txt" (gone) and the second "a.txt" aren't kept.
        assert_eq!(old.names.len(), twice.names.len() - "gone.txt".len() - "a.txt".len());
        let found = old.search(&Search {
            matcher: &NameMatcher::new("a.txt").unwrap(),
            filters: &Filters::default(),
            now: 0,
            scopes: &[ROOT],
            hidden: true,
            excludes: &excludes,
        });
        let mut paths: Vec<String> = found
            .iter()
            .map(|&id| String::from_utf8(old.path(id, &mut HashMap::new()).unwrap()).unwrap())
            .collect();
        paths.sort();
        assert_eq!(paths, ["a.txt", r"Üsers\a.txt"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A snapshot from before names were kept in WTF-8 wrote U+FFFD for an unpaired surrogate, so it loads marked
    /// only when one of its names holds U+FFFD.
    #[test]
    fn an_older_snapshot_is_marked_lossy_only_when_a_name_holds_u_fffd() {
        let dir = scratch_dir("lossy");
        let path = dir.join("C.idx");
        save(&path, &sample(), &sample_meta()).unwrap();
        let plain = fs::read(&path).unwrap();
        let mut odd = sample();
        odd.set_record(
            23,
            &RecordState {
                seq: 1,
                names: vec![(make_ref(20, 1), "b\u{FFFD}.txt".into())],
                ..Default::default()
            },
        );
        save(&path, &odd, &sample_meta()).unwrap();
        let replaced = fs::read(&path).unwrap();
        assert!(!decode(&plain).unwrap().1.lossy_names);
        assert!(
            !decode(&replaced).unwrap().1.lossy_names,
            "U+FFFD is a name's own in format 6"
        );
        for format in [UNSHARED, LOSSY] {
            let (tree, meta) = decode(&with_format(&plain, format)).unwrap();
            assert!(!meta.lossy_names, "format {format}");
            assert_eq!(tree.resolve("üsers"), Some(20));
            let (tree, meta) = decode(&with_format(&replaced, format)).unwrap();
            assert!(meta.lossy_names, "format {format} with U+FFFD");
            assert_eq!(tree.resolve("üsers"), Some(20));
        }
        for format in [UNSHARED - 1, FORMAT + 1] {
            assert!(matches!(decode(&with_format(&plain, format)), Err(LoadError::Format)));
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A snapshot from before İ and ı were folded to i has the old copies after its names. It loads with new ones.
    #[test]
    fn an_older_snapshot_is_folded_anew() {
        let dir = scratch_dir("folded");
        let path = dir.join("C.idx");
        let mut tree = sample();
        for (n, name, folded) in [
            (23, "İstanbul.txt", "i\u{307}stanbul.txt"),
            (24, "IŞIK.txt", "işik.txt"),
            (25, "ılık.txt", "ılık.txt"),
        ] {
            tree.set_record(
                n,
                &RecordState {
                    seq: 1,
                    names: vec![(make_ref(20, 1), name.into())],
                    ..Default::default()
                },
            );
            let id = tree.links_of(n).next().unwrap() as usize;
            tree.links[id].name = u32::try_from(tree.names.len()).unwrap();
            tree.names.extend_from_slice(name.as_bytes());
            tree.names
                .extend_from_slice(&u16::try_from(folded.len()).unwrap().to_le_bytes());
            tree.names.extend_from_slice(folded.as_bytes());
        }
        save(&path, &tree, &sample_meta()).unwrap();
        let bytes = fs::read(&path).unwrap();
        for format in [UNSHARED, LOSSY, DOTTED] {
            let (loaded, meta) = decode(&with_format(&bytes, format)).unwrap();
            assert!(!meta.lossy_names, "format {format}");
            for (query, name) in [("istanbul", "İstanbul.txt"), ("ışık", "IŞIK.txt"), ("ılık", "ılık.txt")] {
                let found = loaded.search(&Search {
                    matcher: &NameMatcher::new(query).unwrap(),
                    filters: &Filters::default(),
                    now: 0,
                    scopes: &[ROOT],
                    hidden: true,
                    excludes: &Excludes::default(),
                });
                let names: Vec<_> = found.iter().map(|&id| loaded.name(id)).collect();
                assert_eq!(names, [name], "{query} in format {format}");
            }
            assert_eq!(loaded.resolve("üsers"), Some(20));
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A name that isn't valid Unicode is saved with its unpaired surrogate and loads as it was, found by its text.
    #[test]
    fn a_name_that_isnt_valid_unicode_is_saved_as_it_is() {
        let dir = scratch_dir("wtf8");
        let path = dir.join("C.idx");
        let mut tree = sample();
        let name = Wtf8Buf::from_wide(&[u16::from(b'b'), 0xDC00, u16::from(b'.'), u16::from(b't')]);
        tree.set_record(
            23,
            &RecordState {
                seq: 1,
                size: 3,
                names: vec![(make_ref(20, 1), name.clone())],
                ..Default::default()
            },
        );
        save(&path, &tree, &sample_meta()).unwrap();
        let (loaded, _) = load(&path).unwrap();
        let link = loaded.links_of(23).next().unwrap();
        assert_eq!(loaded.name_bytes(link), name.as_bytes());
        let mut path_bytes = r"Üsers\".as_bytes().to_vec();
        path_bytes.extend_from_slice(name.as_bytes());
        assert_eq!(loaded.path(link, &mut HashMap::new()), Some(path_bytes));
        let excludes = Excludes::default();
        let found = loaded.search(&Search {
            matcher: &NameMatcher::new("b\u{FFFD}.t").unwrap(),
            filters: &Filters::default(),
            now: 0,
            scopes: &[ROOT],
            hidden: true,
            excludes: &excludes,
        });
        assert_eq!(found, [link]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn checksum_doesnt_depend_on_how_bytes_arrive() {
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7).to_le_bytes()[0]).collect();
        let mut whole = Checksum::default();
        whole.update(&data);
        let mut pieces = Checksum::default();
        for piece in data.chunks(13) {
            pieces.update(piece);
        }
        assert_eq!(whole.finish(), pieces.finish());
    }
}
