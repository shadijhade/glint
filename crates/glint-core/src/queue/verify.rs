//! Checking a copy against its original by BLAKE3, with the copy read from the disk past Windows' cache.

use super::{FileError, Job};
use std::path::Path;

/// Whether a copy reads the same as its original: the copy read from the disk itself (past Windows'
/// cache, which would answer with what was written), both by BLAKE3.
///
/// # Errors
///
/// When either file can't be read, or the job is stopped.
pub(super) fn same(original: &Path, copy: &Path, job: &Job) -> Result<bool, FileError> {
    let a = hash(original, false, job)?;
    let b = hash(copy, true, job)?;
    Ok(a == b)
}

/// BLAKE3 of the file, read from the disk past Windows' cache when `from_disk` is set.
///
/// # Errors
///
/// When the file can't be opened or read, memory for the buffer runs out, or the job is stopped.
fn hash(path: &Path, from_disk: bool, job: &Job) -> Result<blake3::Hash, FileError> {
    use std::cell::RefCell;
    use std::io::Read;
    const CHUNK: usize = 1 << 20;

    struct AlignedBuf {
        ptr: *mut u8,
        layout: std::alloc::Layout,
    }
    impl AlignedBuf {
        /// A zeroed buffer of `CHUNK` bytes, aligned to a page.
        ///
        /// # Errors
        ///
        /// When memory for it runs out ([`FileError::OutOfMemory`]).
        fn new() -> Result<Self, FileError> {
            let layout = std::alloc::Layout::from_size_align(CHUNK, 4096).map_err(|_| FileError::OutOfMemory)?;
            // SAFETY: the layout's size is `CHUNK`, which isn't zero.
            let ptr = unsafe { std::alloc::alloc_zeroed(layout) };
            if ptr.is_null() {
                return Err(FileError::OutOfMemory);
            }
            Ok(Self { ptr, layout })
        }
        fn as_mut_slice(&mut self) -> &mut [u8] {
            // SAFETY: `ptr` is the `CHUNK` zeroed bytes `new` allocated; they belong to `self` alone, which is borrowed
            // for as long as the slice.
            unsafe { std::slice::from_raw_parts_mut(self.ptr, CHUNK) }
        }
    }
    impl Drop for AlignedBuf {
        fn drop(&mut self) {
            // SAFETY: `ptr` and `layout` are the ones `new` allocated with, and nothing borrows the bytes any more.
            unsafe { std::alloc::dealloc(self.ptr, self.layout) };
        }
    }
    thread_local! {
        static BUF: RefCell<Option<AlignedBuf>> = const { RefCell::new(None) };
    }

    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    // FILE_FLAG_NO_BUFFERING reads whole sectors into a buffer aligned to them: a page-aligned one, in
    // a multiple of 4 KB.
    if from_disk {
        use std::os::windows::fs::OpenOptionsExt;
        options.custom_flags(0x2000_0000);
    }
    let mut file = options.open(path)?;
    BUF.with(|slot| {
        let mut guard = slot.borrow_mut();
        let buffer = match &mut *guard {
            Some(buffer) => buffer,
            empty => empty.insert(AlignedBuf::new()?),
        }
        .as_mut_slice();
        let mut hasher = blake3::Hasher::new();
        loop {
            if job.stop() {
                return Err(FileError::Cancelled);
            }
            match file.read(buffer)? {
                0 => return Ok(hasher.finalize()),
                n => hasher.update(&buffer[..n]),
            };
        }
    })
}
