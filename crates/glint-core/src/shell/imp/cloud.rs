//! Cloud files kept on this device, freed, or left to Windows.

use super::super::{Error, WindowsError};
use glint_win::files;
use std::path::PathBuf;

/// Sets the cloud files `paths` to stay on this device ("keep"), to free their space ("free"), or to leave that to
/// Windows (anything else).
///
/// # Errors
///
/// `Error::CloudFileNotFound` for a path that isn't there, and `CloudPin` when its attributes can't be set.
pub(crate) fn set_cloud_pin(paths: &[PathBuf], state: &str) -> Result<(), Error> {
    const FILE_ATTRIBUTE_PINNED: u32 = 0x0008_0000;
    const FILE_ATTRIBUTE_UNPINNED: u32 = 0x0010_0000;
    let (set, clear) = match state {
        "keep" => (FILE_ATTRIBUTE_PINNED, FILE_ATTRIBUTE_UNPINNED),
        "free" => (FILE_ATTRIBUTE_UNPINNED, FILE_ATTRIBUTE_PINNED),
        _ => (0, FILE_ATTRIBUTE_PINNED | FILE_ATTRIBUTE_UNPINNED),
    };
    for path in paths {
        let Ok(cur) = files::attributes(path) else {
            return Err(Error::CloudFileNotFound(path.to_string_lossy().into_owned()));
        };
        files::set_attributes(path, (cur | set) & !clear).map_err(|e| Error::CloudPin {
            path: path.to_string_lossy().into_owned(),
            error: WindowsError::from(windows::core::Error::from(e)),
        })?;
    }
    Ok(())
}
