//! Whether a path is on another computer, the server a path names on its own, and the folders a server shares.

use super::Entry;
use glint_model::entries::attr::HIDDEN;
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

/// The server `path` names on its own (`\\nas`, as File Explorer opens it to show its shares); None
/// for a share or anything below one, and for `\\?\` and `\\.\` paths.
pub(super) fn server_of(path: &str) -> Option<&str> {
    let server = path.strip_prefix(r"\\")?.trim_end_matches(['\\', '/']);
    (!server.is_empty() && !server.contains(['\\', '/']) && server != "?" && server != ".").then_some(server)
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
