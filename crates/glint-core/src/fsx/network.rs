//! Whether a path is on another computer, and the folders a server shares.

use super::sort::sort_entries;
use super::{Entry, Error};
use crate::remote::smb;
use glint_index::query::Excludes;
use glint_model::entries::attr::HIDDEN;
use glint_model::paths::{into_text, server_alone};
use glint_win::volumes::{DriveType, drive_type};
use std::io;
use std::path::Path;

/// On a network share or a mapped network drive: that computer decides who may open what.
#[must_use]
pub fn on_other_computer(path: &str) -> bool {
    if path.starts_with(r"\\") {
        return !path.starts_with(r"\\?\") || path.starts_with(r"\\?\UNC\");
    }
    path.get(..3)
        .is_some_and(|root| drive_type(Path::new(root)) == DriveType::Remote)
}

/// The folders `server` shares, as File Explorer lists them; its administrative ones (C$, ADMIN$) are
/// marked hidden, and show with hidden files.
///
/// # Errors
///
/// When Windows can't list the server's shares.
pub(super) fn shares(server: &str) -> io::Result<Vec<Entry>> {
    Ok(glint_win::network::shares(server)?
        .into_iter()
        .map(|share| Entry {
            name: share.name,
            path: None,
            dir: true,
            size: 0,
            modified: 0,
            attrs: if share.hidden { HIDDEN } else { 0 },
        })
        .collect())
}

/// What the server that `path` names on its own (`\\nas`) shares, each with its path and in the list's order: the hidden
/// ones only when asked, and none with a name that `exclude` leaves out. The server is signed in to first. None for any
/// other path.
///
/// # Errors
///
/// When Windows doesn't sign in to the server, or can't list what it shares.
pub(crate) fn shares_at(path: &str, hidden: bool, exclude: &[String]) -> Option<Result<Vec<Entry>, Error>> {
    server_alone(path)?;
    let read = || {
        // Reached by another name of the server, its shares are at that name.
        let path = smb::ensure(path)?.unwrap_or_else(|| path.to_owned());
        let mut shared = shares(smb::server_of(&path)).map_err(Error::Folder)?;
        let excludes = Excludes::new(exclude);
        shared.retain(|share| {
            (hidden || share.attrs & HIDDEN == 0) && !excludes.name(into_text(&share.name).as_bytes(), None)
        });
        sort_entries(&mut shared);
        for share in &mut shared {
            share.path = Some(Path::new(&path).join(&share.name));
        }
        Ok(shared)
    };
    Some(read())
}
