//! Checking a copy against its original by BLAKE3, with the copy read from the disk past Windows' cache.

use super::{FileError, Job};
use glint_win::text::exact_path;
use std::cell::RefCell;
use std::io::Read;
use std::path::Path;

/// The bytes read at a time.
const CHUNK: usize = 1 << 20;
/// A page, the buffer's alignment, which suits a read past Windows' cache from a disk with sectors of up to 4 KB.
const PAGE: usize = 4096;

/// `CHUNK` bytes that start on a page, in an allocation a page larger.
struct AlignedBuf(Vec<u8>);

impl AlignedBuf {
    /// A zeroed buffer.
    ///
    /// # Errors
    ///
    /// When memory for it runs out ([`FileError::OutOfMemory`]).
    fn new() -> Result<Self, FileError> {
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(CHUNK + PAGE)
            .map_err(|_| FileError::OutOfMemory)?;
        bytes.resize(CHUNK + PAGE, 0);
        Ok(Self(bytes))
    }

    /// The `CHUNK` bytes from the first page boundary on.
    fn as_mut_slice(&mut self) -> &mut [u8] {
        let skipped = (PAGE - self.0.as_ptr().addr() % PAGE) % PAGE;
        &mut self.0[skipped..skipped + CHUNK]
    }
}

thread_local! {
    /// Each copying thread's buffer, kept for its next file, so that a job of many files allocates it once.
    static BUF: RefCell<Option<AlignedBuf>> = const { RefCell::new(None) };
}

/// Whether a copy reads the same as its original: the copy read from the disk itself (past Windows'
/// cache, which would answer with what was written), both by BLAKE3. `read` hears of the bytes read, as they come.
///
/// # Errors
///
/// When either file can't be read, or the job is stopped.
pub(super) fn same(original: &Path, copy: &Path, job: &Job, read: &dyn Fn(usize)) -> Result<bool, FileError> {
    let a = hash(original, false, job, read)?;
    let b = hash(copy, true, job, read)?;
    Ok(a == b)
}

/// BLAKE3 of the file, read from the disk past Windows' cache when `from_disk` is set. It waits while the job is paused.
///
/// # Errors
///
/// When the file can't be opened or read, memory for the buffer runs out, or the job is stopped.
fn hash(path: &Path, from_disk: bool, job: &Job, read: &dyn Fn(usize)) -> Result<blake3::Hash, FileError> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    // FILE_FLAG_NO_BUFFERING reads whole sectors into a buffer aligned to them: a page-aligned one, in
    // a multiple of 4 KB.
    if from_disk {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x2000_0000);
    }
    let mut file = options.open(exact_path(path))?;
    BUF.with(|slot| {
        let mut guard = slot.borrow_mut();
        let buffer = match &mut *guard {
            Some(buffer) => buffer,
            empty => empty.insert(AlignedBuf::new()?),
        }
        .as_mut_slice();
        let mut hasher = blake3::Hasher::new();
        loop {
            if !job.hold() {
                return Err(FileError::Cancelled);
            }
            match file.read(buffer)? {
                0 => return Ok(hasher.finalize()),
                n => {
                    hasher.update(&buffer[..n]);
                    read(n);
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buffer_starts_on_a_page_and_holds_a_chunk() {
        let mut buffer = AlignedBuf::new().expect("a buffer");
        let bytes = buffer.as_mut_slice();
        assert_eq!((bytes.len(), bytes.as_ptr().addr() % PAGE), (CHUNK, 0));
    }
}
