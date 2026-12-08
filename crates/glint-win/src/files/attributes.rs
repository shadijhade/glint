//! What Windows knows of a file or folder without opening it, so that asking never downloads a cloud file.

use crate::text::wide_path;
use std::io;
use std::path::Path;
use windows::Win32::Storage::FileSystem::{GetFileAttributesExW, GetFileExInfoStandard, WIN32_FILE_ATTRIBUTE_DATA};
use windows::core::PCWSTR;

/// A file's or folder's attributes, size and last write, as `GetFileAttributesExW` gives them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Metadata {
    /// Its `FILE_ATTRIBUTE_*` bits.
    pub attributes: u32,
    /// Its size in bytes. For a folder, the size of its own entry: its index of names.
    pub size: u64,
    /// When it was last written, in 100 ns ticks since 1601 (a `FILETIME`). 0 when the file system doesn't say.
    pub modified: u64,
}

/// What Windows knows of `path` without opening it.
///
/// # Errors
///
/// When there is nothing at `path`, or Windows can't read it.
pub fn metadata(path: &Path) -> io::Result<Metadata> {
    let mut data = WIN32_FILE_ATTRIBUTE_DATA::default();
    let wide = wide_path(path);
    // SAFETY: `wide` ends in a zero and outlives the call; `data` is a `WIN32_FILE_ATTRIBUTE_DATA`, the structure
    // `GetFileExInfoStandard` fills.
    unsafe { GetFileAttributesExW(PCWSTR(wide.as_ptr()), GetFileExInfoStandard, (&raw mut data).cast()) }?;
    let written = data.ftLastWriteTime;
    Ok(Metadata {
        attributes: data.dwFileAttributes,
        size: (u64::from(data.nFileSizeHigh) << 32) | u64::from(data.nFileSizeLow),
        modified: (u64::from(written.dwHighDateTime) << 32) | u64::from(written.dwLowDateTime),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_DIRECTORY;

    #[test]
    fn a_file_and_a_folder_are_known_without_opening_them() {
        let dir = std::env::temp_dir().join(format!("glint-win-metadata-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a test folder");
        let file = dir.join("five.txt");
        std::fs::write(&file, b"hello").expect("a file");
        let found = metadata(&file).expect("the file is known");
        assert_eq!((found.size, found.attributes & FILE_ATTRIBUTE_DIRECTORY.0), (5, 0));
        assert!(found.modified > 0);
        let folder = metadata(&dir).expect("the folder is known");
        assert_ne!(folder.attributes & FILE_ATTRIBUTE_DIRECTORY.0, 0);
        assert_eq!(
            metadata(&dir.join("missing")).map_err(|e| e.kind()),
            Err(io::ErrorKind::NotFound)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
