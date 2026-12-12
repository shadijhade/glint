//! The files a drive's marks are kept in, beside its snapshot.

use crate::le;
use crate::num;
use crate::snapshot::{LoadError, Meta, Pair};
use crate::tree::{Marked, Tree};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

/// The longest label, tags or comment a marks file may hold: 64 KB.
const MARKS_FIELD_MAX: usize = 64 << 10;

/// How a marks file starts, before its form.
const MAGIC: &[u8; 8] = b"GLINTMRK";

/// The form 0.17 to 0.21 wrote, which doesn't name the snapshot it goes with. It is still read as it always was.
const UNPAIRED: u32 = 1;

/// The form written now, which names the snapshot it goes with.
const PAIRED: u32 = 2;

/// What a marks file holds.
#[derive(Debug)]
pub(crate) struct MarksFile {
    /// The snapshot it goes with; None in the form that didn't say.
    pub(crate) with: Option<Pair>,
    /// Each marked record's marks, by record number.
    pub(crate) marks: HashMap<u32, Marked>,
    /// The records whose marks are read through the file system (`far.rs`).
    pub(crate) far: HashSet<u32>,
}

/// Marks beside a snapshot (little-endian): "GLINTMRK", form 2, the snapshot they go with (its `next_usn` and
/// `saved_at`), a count, then each record's number, label, tags and comment (each a length and its bytes), then the
/// far records: a count and their numbers.
pub(crate) fn encode_marks(marks: &HashMap<u32, Marked>, far: &HashSet<u32>, with: Pair) -> Vec<u8> {
    let mut out = Vec::with_capacity(48 + marks.len() * 28 + far.len() * 4);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&PAIRED.to_le_bytes());
    out.extend_from_slice(&with.next_usn.to_le_bytes());
    out.extend_from_slice(&with.saved_at.to_le_bytes());
    out.extend_from_slice(&(marks.len() as u64).to_le_bytes());
    for (n, marked) in marks {
        out.extend_from_slice(&n.to_le_bytes());
        for text in [&marked.label, &marked.tags, &marked.comment] {
            // The reader refuses a text over 64 KB, so a longer one is cut on a character boundary.
            let text = &text.as_bytes()[..text.floor_char_boundary(MARKS_FIELD_MAX)];
            out.extend_from_slice(&num::index_u32(text.len()).to_le_bytes());
            out.extend_from_slice(text);
        }
    }
    out.extend_from_slice(&(far.len() as u64).to_le_bytes());
    for n in far {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out
}

/// Writes the marks file `path`, replacing the one there once the new one is on the disk.
///
/// # Errors
///
/// Any error from writing and syncing the temporary file or renaming it to `path`. The file there is unchanged then.
pub(super) fn write_marks(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("marks.tmp");
    let mut file = fs::File::create(&tmp)?;
    file.write_all(bytes)?;
    // On the disk before it takes the old one's place, so a power cut can't leave a snapshot beside marks that never
    // reached the disk.
    file.sync_all()?;
    drop(file);
    fs::rename(tmp, path)
}

/// Removes the tags file beside the marks file `path`, which the marks file replaces.
/// A file that is already gone is not an error.
///
/// # Errors
///
/// Any error from removing it other than `NotFound`.
pub(super) fn remove_stale_tags(path: &Path) -> io::Result<()> {
    match fs::remove_file(path.with_extension("tags")) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Writes the marks of the snapshot `with` is of to `path`, and removes the old tags file.
///
/// # Errors
///
/// As `write_marks` and `remove_stale_tags`.
#[cfg(test)]
pub(super) fn save_marks(path: &Path, marks: &HashMap<u32, Marked>, far: &HashSet<u32>, with: Pair) -> io::Result<()> {
    write_marks(path, &encode_marks(marks, far, with))?;
    remove_stale_tags(path)
}

/// Puts into `tree`, read from the snapshot at `snapshot_path` that `meta` describes, the marks saved beside it. A
/// snapshot from before marks has no marks file, so they return as their files change or at the next disk read. The
/// tags that 0.16 kept, in a tags file, are read then.
///
/// # Errors
///
/// When the marks file is there but can't be used with this snapshot: `Io` when it can't be read, `Format` or
/// `Damaged` as [`read_marks`] gives them, and `OtherSnapshot` when it was saved with another snapshot. Its record
/// numbers may be other files' now, and leaving it out would lose marks, so the snapshot can't be used either.
pub(super) fn put_marks(tree: &mut Tree, snapshot_path: &Path, meta: &Meta) -> Result<(), LoadError> {
    let saved = match fs::read(snapshot_path.with_extension("marks")) {
        Ok(bytes) => read_marks(&bytes)?,
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            let tags = load_tags(&snapshot_path.with_extension("tags"));
            tree.marks = tags
                .into_iter()
                .map(|(n, tags)| {
                    (
                        n,
                        Marked {
                            tags,
                            ..Default::default()
                        },
                    )
                })
                .collect();
            tree.far = HashSet::new();
            return Ok(());
        }
        Err(e) => return Err(e.into()),
    };
    // The form before names no snapshot, and was always read with the one beside it.
    if saved.with.is_some_and(|with| with != Pair::from(meta)) {
        return Err(LoadError::OtherSnapshot);
    }
    (tree.marks, tree.far) = (saved.marks, saved.far);
    Ok(())
}

/// Reads a marks file in place.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = (self.0.get(..n)?, self.0.get(n..)?);
        self.0 = rest;
        Some(head)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    fn text(&mut self) -> Option<Box<str>> {
        let len = self.u32()? as usize;
        if len > MARKS_FIELD_MAX {
            return None;
        }
        Some(String::from_utf8_lossy(self.take(len)?).into())
    }

    /// The records and the far numbers, which end the file in the form that names its snapshot.
    fn records(&mut self, with: Option<Pair>) -> Option<MarksFile> {
        // A record takes at least 16 bytes and a far number 4, so a count the file can't hold means it is damaged.
        let count = usize::try_from(self.u64()?).ok().filter(|&c| c <= self.0.len() / 16)?;
        let mut marks = HashMap::with_capacity(count);
        for _ in 0..count {
            let n = self.u32()?;
            let (label, tags, comment) = (self.text()?, self.text()?, self.text()?);
            marks.insert(n, Marked { label, tags, comment });
        }
        let far_count = usize::try_from(self.u64()?).ok().filter(|&c| c <= self.0.len() / 4)?;
        let mut far = HashSet::with_capacity(far_count);
        for _ in 0..far_count {
            far.insert(self.u32()?);
        }
        (with.is_none() || self.0.is_empty()).then_some(MarksFile { with, marks, far })
    }
}

/// Reads what [`encode_marks`] wrote, or a file in the form before it.
///
/// # Errors
///
/// `Format` when `bytes` aren't a marks file of either form, and `Damaged` when its records don't read: cut short, a
/// count the bytes can't hold, a text past 64 KB, or bytes after the last far number in the form written now.
pub(crate) fn read_marks(bytes: &[u8]) -> Result<MarksFile, LoadError> {
    let damaged = || LoadError::Damaged("its records don't read");
    let mut r = Reader(bytes);
    if r.take(MAGIC.len()) != Some(MAGIC.as_slice()) {
        return Err(LoadError::Format);
    }
    let with = match r.u32() {
        Some(UNPAIRED) => None,
        Some(PAIRED) => {
            let (next_usn, saved_at) = (r.i64(), r.i64());
            Some(Pair {
                next_usn: next_usn.ok_or_else(damaged)?,
                saved_at: saved_at.ok_or_else(damaged)?,
            })
        }
        _ => return Err(LoadError::Format),
    };
    r.records(with).ok_or_else(damaged)
}

/// The tags 0.16 kept beside a snapshot, read when there is no marks file yet.
pub(super) fn load_tags(path: &Path) -> HashMap<u32, Box<str>> {
    fs::read(path).map(|bytes| read_tags(&bytes)).unwrap_or_default()
}

/// The records of a 0.16 tags file ("GLINTTAG", a count, then each record's number, length and text).
/// Reading stops at the first record that is cut short.
pub(crate) fn read_tags(bytes: &[u8]) -> HashMap<u32, Box<str>> {
    let mut tags = HashMap::new();
    if bytes.get(..8) != Some(b"GLINTTAG") {
        return tags;
    }
    let mut at = 16;
    while let (Some(n), Some(len)) = (le::u32_at(bytes, at), le::u32_at(bytes, at + 4)) {
        let len = len as usize;
        let Some(text) = bytes.get(at + 8..at + 8 + len) else {
            break;
        };
        tags.insert(n, String::from_utf8_lossy(text).into());
        at += 8 + len;
    }
    tags
}
