//! Cloud files kept on this device, freed, or left to Windows.

use super::super::Error;
use std::path::PathBuf;
use windows::core::PCWSTR;

/// Sets the cloud files `paths` to stay on this device ("keep"), to free their space ("free"), or to leave that to
/// Windows (anything else).
///
/// # Errors
///
/// `Error::CloudFileNotFound` for a path that isn't there, and `CloudPin` when its attributes can't be set.
pub fn set_cloud_pin(paths: &[PathBuf], state: &str) -> Result<(), Error> {
    use windows::Win32::Storage::FileSystem::{
        FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW, INVALID_FILE_ATTRIBUTES, SetFileAttributesW,
    };

    const FILE_ATTRIBUTE_PINNED: u32 = 0x0008_0000;
    const FILE_ATTRIBUTE_UNPINNED: u32 = 0x0010_0000;
    let (set, clear) = match state {
        "keep" => (FILE_ATTRIBUTE_PINNED, FILE_ATTRIBUTE_UNPINNED),
        "free" => (FILE_ATTRIBUTE_UNPINNED, FILE_ATTRIBUTE_PINNED),
        _ => (0, FILE_ATTRIBUTE_PINNED | FILE_ATTRIBUTE_UNPINNED),
    };
    for path in paths {
        let wide = glint_win::text::wide_path(path);
        // SAFETY: `wide` is NUL-terminated (`wide_path`) and outlives both calls.
        unsafe {
            let cur = GetFileAttributesW(PCWSTR(wide.as_ptr()));
            if cur == INVALID_FILE_ATTRIBUTES {
                return Err(Error::CloudFileNotFound(path.to_string_lossy().into_owned()));
            }
            SetFileAttributesW(PCWSTR(wide.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES((cur | set) & !clear)).map_err(
                |e| Error::CloudPin {
                    path: path.to_string_lossy().into_owned(),
                    error: e.into(),
                },
            )?;
        }
    }
    Ok(())
}
