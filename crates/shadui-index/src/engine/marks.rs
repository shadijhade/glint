//! The files a drive's marks are kept in, beside its snapshot.

use crate::le;
use crate::num;
use crate::tree::Marked;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;

/// The longest label, tags or comment a marks file may hold: 64 KB.
const MARKS_FIELD_MAX: usize = 64 << 10;

/// Marks beside a snapshot (little-endian): "GLINTMRK", version 1, a count, then each record's number, label,
/// tags and comment (each a length and its bytes), then the far records: a count and their numbers.
pub(crate) fn encode_marks(marks: &HashMap<u32, Marked>, far: &HashSet<u32>) -> Vec<u8> {
    let mut out = Vec::with_capacity(32 + marks.len() * 28 + far.len() * 4);
    out.extend_from_slice(b"GLINTMRK");
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&(marks.len() as u64).to_le_bytes());
    for (n, marked) in marks {
        out.extend_from_slice(&n.to_le_bytes());
        for text in [&marked.label, &marked.tags, &marked.comment] {
            // The three kinds of text are far below 64 KB (a label 256 bytes, tags 64 lines, a comment 4 KB).
            let text = &text.as_bytes()[..text.len().min(MARKS_FIELD_MAX)];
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

/// Writes the marks file `path`, replacing the one there.
///
/// # Errors
///
/// Any error from writing the temporary file or renaming it to `path`: the marks are not saved then.
pub(super) fn write_marks(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_extension("marks.tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}

/// Removes the tags file beside the marks file `path`, which the marks file replaces. One that is already gone is
/// what's wanted.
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

/// Writes the marks of a snapshot to `path`, and removes the old tags file.
///
/// # Errors
///
/// As `write_marks` and `remove_stale_tags`.
#[cfg(test)]
pub(super) fn save_marks(path: &Path, marks: &HashMap<u32, Marked>, far: &HashSet<u32>) -> io::Result<()> {
    write_marks(path, &encode_marks(marks, far))?;
    remove_stale_tags(path)
}

/// What `save_marks` wrote; no marks at all for a file that is missing or damaged in any way.
pub(super) fn load_marks(path: &Path) -> (HashMap<u32, Marked>, HashSet<u32>) {
    fs::read(path)
        .ok()
        .and_then(|bytes| read_marks(&bytes))
        .unwrap_or_default()
}

pub(crate) fn read_marks(bytes: &[u8]) -> Option<(HashMap<u32, Marked>, HashSet<u32>)> {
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
        fn text(&mut self) -> Option<Box<str>> {
            let len = self.u32()? as usize;
            if len > MARKS_FIELD_MAX {
                return None;
            }
            Some(String::from_utf8_lossy(self.take(len)?).into())
        }
    }
    let mut r = Reader(bytes);
    if r.take(8)? != b"GLINTMRK" || r.u32()? != 1 {
        return None;
    }
    // A record takes at least 16 bytes, a far number 4: a count the file can't hold is a damaged file.
    let count = usize::try_from(r.u64()?).ok().filter(|&c| c <= r.0.len() / 16)?;
    let mut marks = HashMap::with_capacity(count);
    for _ in 0..count {
        let n = r.u32()?;
        let (label, tags, comment) = (r.text()?, r.text()?, r.text()?);
        marks.insert(n, Marked { label, tags, comment });
    }
    let far_count = usize::try_from(r.u64()?).ok().filter(|&c| c <= r.0.len() / 4)?;
    let mut far = HashSet::with_capacity(far_count);
    for _ in 0..far_count {
        far.insert(r.u32()?);
    }
    Some((marks, far))
}

/// The tags 0.16 kept beside a snapshot, read when there is no marks file yet.
pub(super) fn load_tags(path: &Path) -> HashMap<u32, Box<str>> {
    fs::read(path).map(|bytes| read_tags(&bytes)).unwrap_or_default()
}

/// A 0.16 tags file's records ("GLINTTAG", a count, then each record's number, length and text), as far as they
/// go: a record cut short ends them.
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
