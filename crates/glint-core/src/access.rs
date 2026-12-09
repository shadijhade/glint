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

/// What Get access came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// The folder opens now.
    Granted,
    /// Even administrators may not change who opens it (System Volume Information, `WindowsApps`).
    Refused,
    /// The account may open it now, yet a rule in its permissions denies it.
    StillDenied,
}

/// Gives this account read access to the folder at `path`, and says what came of it.
///
/// # Errors
///
/// When `path` can't be resolved, the helper that grants access can't be found or started, or the approval is
/// declined ([`Failure::Cancelled`]).
pub async fn grant_access(window: Window, path: String) -> Result<Access, Error> {
    let owner = window.hwnd().ok().map(|h| h.0 as isize);
    spawn_blocking(move || {
        let path = fsx::normalize(&path)?;
        let bundled = || crate::index::bundled().map_err(std::io::Error::other);
        match access::request(bundled, Path::new(&path), owner) {
            Ok(()) => Ok(if fsx::probe(Path::new(&path)).is_ok() {
                Access::Granted
            } else {
                Access::StillDenied
            }),
            Err(Failure::Refused) => Ok(Access::Refused),
            Err(Failure::Cancelled) => Err(Failure::Cancelled.into()),
            // Something inside couldn't be changed: the folder opens, and that item says so when opened.
            Err(_) if fsx::probe(Path::new(&path)).is_ok() => Ok(Access::Granted),
            Err(failure) => Err(failure.into()),
        }
    })
    .await?
}
