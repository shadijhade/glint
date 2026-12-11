//! Cloud files kept on this device, freed, or left to Windows.

use super::super::{Error, PinState, WindowsError};
use glint_win::files;
use std::io;
use std::path::PathBuf;

/// Sets the cloud files `paths` to stay on this device, to free their space, or to leave that to Windows, as `state`
/// says.
///
/// # Errors
///
/// `Error::CloudPin` for the first path whose attributes can't be read or set, with Windows' error.
pub(crate) fn set_cloud_pin(paths: &[PathBuf], state: PinState) -> Result<(), Error> {
    const FILE_ATTRIBUTE_PINNED: u32 = 0x0008_0000;
    const FILE_ATTRIBUTE_UNPINNED: u32 = 0x0010_0000;
    let (set, clear) = match state {
        PinState::Keep => (FILE_ATTRIBUTE_PINNED, FILE_ATTRIBUTE_UNPINNED),
        PinState::Free => (FILE_ATTRIBUTE_UNPINNED, FILE_ATTRIBUTE_PINNED),
        PinState::Auto => (0, FILE_ATTRIBUTE_PINNED | FILE_ATTRIBUTE_UNPINNED),
    };
    for path in paths {
        let failed = |e: io::Error| Error::CloudPin {
            path: path.clone(),
            error: WindowsError::from(windows::core::Error::from(e)),
        };
        let current = files::attributes(path).map_err(failed)?;
        files::set_attributes(path, (current | set) & !clear).map_err(failed)?;
    }
    Ok(())
}
