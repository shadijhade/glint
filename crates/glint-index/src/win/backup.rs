//! A file's streams, read the way backup programs read them.

use super::SyncHandle;
use std::ffi::c_void;
use windows::Win32::Storage::FileSystem::{BackupRead, BackupSeek};

/// A file's streams, read in order with `BackupRead`: for each, a `WIN32_STREAM_ID` header, the stream's name and
/// its data. Dropping it ends the read and frees what Windows keeps for it.
pub(crate) struct BackupReader {
    /// Synchronous, because on an overlapped handle Windows could write to a buffer after `BackupRead` or `BackupSeek`
    /// returned.
    file: SyncHandle,
    /// What Windows keeps between calls on `file`, null until the first one.
    context: *mut c_void,
}

impl BackupReader {
    /// A reader of the streams of `file`, which needs read access for any of them to be read.
    #[must_use]
    pub(crate) fn new(file: SyncHandle) -> BackupReader {
        BackupReader {
            file,
            context: std::ptr::null_mut(),
        }
    }

    /// Reads up to `buf.len()` bytes of the streams: how many it read, 0 at their end.
    ///
    /// # Errors
    ///
    /// Any error from `BackupRead`, such as that the file wasn't opened to be read.
    pub(crate) fn read(&mut self, buf: &mut [u8]) -> windows::core::Result<usize> {
        let mut got = 0u32;
        // SAFETY: the file is open as long as `self` is, and synchronous, so Windows writes nothing to `buf` or `got`
        // after the call returns. `buf` goes with its length, `got` is a local, and `context` is null or what an
        // earlier call on this file left in it.
        unsafe { BackupRead(self.file.raw(), buf, &raw mut got, false, false, &raw mut self.context) }?;
        Ok((got as usize).min(buf.len()))
    }

    /// Moves over up to `n` bytes, never out of the stream it is in: how many it moved, which is fewer at the
    /// stream's end and 0 when it can't move at all.
    pub(crate) fn seek(&mut self, n: u64) -> u64 {
        let (mut low, mut high) = (0u32, 0u32);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the low and high halves of a u64 are u32s"
        )]
        let (asked_low, asked_high) = (n as u32, (n >> 32) as u32);
        // It answers false when it moved less than asked, having set what it did move.
        // SAFETY: the file is open as long as `self` is, and synchronous, so Windows writes nothing to the two outputs
        // after the call returns. They are locals, and `context` is null or what an earlier call on this file left in
        // it.
        let _ = unsafe {
            BackupSeek(
                self.file.raw(),
                asked_low,
                asked_high,
                &raw mut low,
                &raw mut high,
                &raw mut self.context,
            )
        };
        (u64::from(high) << 32) | u64::from(low)
    }
}

impl Drop for BackupReader {
    fn drop(&mut self) {
        if !self.context.is_null() {
            let mut got = 0u32;
            // An abort that fails leaves nothing to undo, as the file is closed next.
            // SAFETY: the abort frees the context the earlier calls made, and nothing is read into the empty buffer.
            let _ = unsafe {
                BackupRead(
                    self.file.raw(),
                    &mut [],
                    &raw mut got,
                    true,
                    false,
                    &raw mut self.context,
                )
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::GENERIC_READ;
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_READ_ATTRIBUTES};

    #[test]
    fn reads_a_files_data_stream_and_moves_over_it() {
        let path = std::env::temp_dir().join(format!("glint-backup-read-{}.txt", std::process::id()));
        std::fs::write(&path, b"abcdef").unwrap();
        let file = SyncHandle::open(&path, GENERIC_READ.0, FILE_FLAG_BACKUP_SEMANTICS.0).unwrap();
        let mut reader = BackupReader::new(file);
        // The data stream's header: `BACKUP_DATA` (1), its attributes, its size (8 bytes) and an empty name.
        let mut header = [0u8; 20];
        assert_eq!(reader.read(&mut header).unwrap(), 20);
        assert_eq!(header[..4], 1u32.to_le_bytes());
        assert_eq!(header[8..16], 6u64.to_le_bytes());
        assert_eq!(header[16..], 0u32.to_le_bytes());
        assert_eq!(reader.seek(4), 4);
        let mut rest = [0u8; 8];
        assert_eq!(reader.read(&mut rest).unwrap(), 2);
        assert_eq!(rest[..2], *b"ef");
        // At the end of the stream it moves no further.
        assert_eq!(reader.seek(10), 0);
        drop(reader);
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn data_of_a_file_opened_for_its_attributes_alone_is_an_error() {
        let path = std::env::temp_dir().join(format!("glint-backup-refused-{}.txt", std::process::id()));
        std::fs::write(&path, b"abc").unwrap();
        let file = SyncHandle::open(&path, FILE_READ_ATTRIBUTES.0, FILE_FLAG_BACKUP_SEMANTICS.0).unwrap();
        let mut reader = BackupReader::new(file);
        // The header holds what the file's attributes say, which such a handle may read.
        assert_eq!(reader.read(&mut [0u8; 20]).unwrap(), 20);
        assert!(reader.read(&mut [0u8; 8]).is_err());
        drop(reader);
        std::fs::remove_file(&path).unwrap();
    }
}
