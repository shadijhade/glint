//! What is pinned in File Explorer's Home, or Quick access in Windows 10, which Glint's sidebar can take over.

use crate::host::async_runtime::spawn_blocking;
use crate::shell::{Error, in_sta};
use glint_win::shell::home;
use std::path::PathBuf;

/// The folders pinned in File Explorer, in its order.
///
/// # Errors
///
/// When the shell can't list them, or the task fails.
pub async fn pinned_folders() -> Result<Vec<PathBuf>, Error> {
    spawn_blocking(read).await?
}

/// Reads them on `in_sta`'s thread, where COM is initialized.
///
/// # Errors
///
/// When the shell can't list them.
fn read() -> Result<Vec<PathBuf>, Error> {
    in_sta(|| Ok(home::pinned_folders()?))?
}
