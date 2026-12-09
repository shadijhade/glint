//! Get access: into a folder Windows keeps this user out of (C:\PerfLogs, another account's profile),
//! as File Explorer's Continue button does it. Their account is given read access to the folder and
//! what's in it, for good (see `shadui_index::access`); Windows asks for administrator approval unless
//! the folder is theirs to change.

use crate::fsx;
use crate::host::Window;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use shadui_index::access::{self, Failure};
use std::path::Path;

/// Why access couldn't be given.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The folder path couldn't be resolved.
    #[error(transparent)]
    Fsx(#[from] fsx::Error),
    /// The helper that grants access failed or was declined.
    #[error(transparent)]
    Failed(#[from] Failure),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// "granted": the folder opens now. "refused": even administrators may not change who opens it
/// (System Volume Information, `WindowsApps`). "stillDenied": the account may open it now, yet a rule in
/// its permissions denies it. Fails with [`Failure::Cancelled`] when the approval was declined.
///
/// # Errors
///
/// When `path` can't be resolved, the helper that grants access can't be found or started, or the approval is
/// declined ([`Failure::Cancelled`]).
pub async fn grant_access(window: Window, path: String) -> Result<&'static str, Error> {
    let owner = window.hwnd().ok().map(|h| h.0 as isize);
    spawn_blocking(move || {
        let path = fsx::normalize(&path)?;
        let bundled = || crate::index::bundled().map_err(std::io::Error::other);
        match access::request(bundled, Path::new(&path), owner) {
            Ok(()) => Ok(if fsx::probe(Path::new(&path)).is_ok() {
                "granted"
            } else {
                "stillDenied"
            }),
            Err(Failure::Refused) => Ok("refused"),
            Err(Failure::Cancelled) => Err(Failure::Cancelled.into()),
            // Something inside couldn't be changed: the folder opens, and that item says so when opened.
            Err(_) if fsx::probe(Path::new(&path)).is_ok() => Ok("granted"),
            Err(failure) => Err(failure.into()),
        }
    })
    .await?
}
