//! A folder listed for the explorer: on disk or on a phone, a server's shares, a place such as the Recycle Bin, or a
//! folder in an archive, and why one couldn't be listed.

use super::network::{on_other_computer, shares};
use super::paths::{normalize_exact, normalize_path};
use super::sort::sort_entries;
use super::win::stat;
use super::{Entry, describe, ms_since, read_shown};
use crate::remote::smb::{Refusal, Trouble};
use crate::{archive, said};
use glint_model::english;
use glint_model::paths::{is_device_path, server_alone};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Why a folder couldn't be listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListError {
    /// What the failure calls for.
    pub kind: ListKind,
    /// The failure as a sentence for the tab.
    pub message: String,
    /// The folder as asked for, made absolute.
    pub path: String,
    /// On another computer, which decides who may open it.
    pub remote: bool,
}

/// What a listing's failure calls for. Anything else is said in its message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    /// Windows doesn't let this account open the folder: the tab says so, with Get access unless it's on another
    /// computer.
    Denied,
    /// A share's trouble the folder view helps with (signing in, waking its server: remote/smb.rs).
    Share(Trouble),
    /// Reading the archive it's in was stopped, which says nothing.
    Cancelled,
    /// The archive wants its password (none yet, or the one given doesn't open it): the tab asks for it.
    Password,
    /// A disk image or an installer before 7-Zip is installed: the tab offers to install it, then opens it.
    NoSevenZip,
    /// The folder isn't there, or the archive it's in, or the folder in that archive: a tab that showed it goes to the
    /// nearest folder above.
    Gone,
    /// Any other failure, which `message` says in words.
    Other,
}

impl ListError {
    /// A failure that is only words.
    pub fn other(path: &str, message: impl Into<String>) -> ListError {
        ListError {
            kind: ListKind::Other,
            message: message.into(),
            path: path.to_string(),
            remote: false,
        }
    }

    /// For an archive that couldn't be read.
    pub(super) fn of_archive(path: &str, failure: &archive::Failure) -> ListError {
        ListError {
            kind: match failure {
                archive::Failure::Cancelled => ListKind::Cancelled,
                wanted if wanted.wants_password() => ListKind::Password,
                archive::Failure::NoSevenZip => ListKind::NoSevenZip,
                archive::Failure::NotFound => ListKind::Gone,
                _ => ListKind::Other,
            },
            ..ListError::other(path, failure.to_string())
        }
    }

    /// For a folder Windows wouldn't list.
    pub(crate) fn of_io(path: &str, e: &io::Error) -> ListError {
        ListError {
            kind: if e.kind() == io::ErrorKind::NotFound {
                ListKind::Gone
            } else {
                ListKind::Other
            },
            ..ListError::other(path, describe(e))
        }
    }
}

/// A folder listed: what was read, as it was read, for the caller to take as it is.
#[derive(Debug)]
pub enum Listing {
    /// A folder, sorted folders first in natural order: on disk (or a server's shares, or what the index has of a
    /// closed folder) or in an archive.
    Folder {
        /// The folder as listed: made absolute, and where a link pointed when the link itself wouldn't list.
        path: String,
        /// Each without a path of its own: they all live in `path`.
        entries: Vec<Entry>,
        /// Milliseconds spent reading and sorting (or reading the archive's list of entries).
        elapsed: f64,
        /// Listed from instant search's index: Windows keeps the folder closed to this account, so it's read-only
        /// and nothing in it opens.
        from_index: bool,
        /// A folder in an archive (read-only): where the archive is in `path`, and how its list was read.
        archive: Option<InArchive>,
    },
    /// Items that each carry their own path (`Entry::path`): the Recycle Bin's, Recent's, the Gallery's.
    Items {
        /// The place listed (`recycle::PLACE`…).
        location: String,
        /// The items, each with its own path.
        entries: Vec<Entry>,
        /// Where each item came from, one per entry, or none: the folder each was deleted from (the Recycle Bin).
        origins: Vec<PathBuf>,
        /// How long the listing took, in milliseconds.
        elapsed: f64,
    },
}

/// Lists a folder and hands what was read to `shape` on the thread that read it, so the interface makes its rows
/// there and a big folder costs one trip between threads. A path that goes into an archive lists the folder in
/// the archive. A link Windows won't list, such as "Documents and Settings" (kept for old apps, it lets no one
/// look inside), lists where it points; a folder Windows keeps this user out of lists what instant search's index
/// has in it, if it can. The Recycle Bin (`recycle::PLACE`), Recent (`recent::PLACE`) and the Gallery list their
/// items, each with a path of its own.
///
/// # Errors
///
/// When the folder can't be listed ([`ListError`]), or when its thread fails.
pub async fn list_folder<T, F>(path: String, shape: F) -> Result<T, ListError>
where
    T: Send + 'static,
    F: FnOnce(Listing) -> T + Send + 'static,
{
    let asked = path.clone();
    crate::host::async_runtime::spawn_blocking(move || {
        // Read already, as Glint started (startup.rs), and the folder is as it was then.
        // Checked inside spawn_blocking because startup::take runs a stat (`folder_stamp`) on disk.
        if let Some(warm) = crate::startup::take(&path) {
            return Ok(shape(warm));
        }
        read_listing(&path).map(shape)
    })
    .await
    .map_err(|e| ListError::other(&asked, e.to_string()))?
}

/// The blocking part of `list_folder`.
///
/// # Errors
///
/// When `path` can't be resolved or listed, or is a share Windows refuses.
pub(super) fn read_listing(path: &str) -> Result<Listing, ListError> {
    let started = Instant::now();
    if crate::recycle::is_place(path.trim()) {
        return crate::recycle::listing(started).map_err(|e| ListError::other(crate::recycle::PLACE, e.to_string()));
    }
    if crate::recent::is_place(path.trim()) {
        return crate::recent::listing(started).map_err(|e| ListError::other(crate::recent::PLACE, e.to_string()));
    }
    if crate::gallery::is_place(path.trim()) {
        return Ok(crate::gallery::listing(started));
    }
    let path = normalize_exact(path).map_err(|e| ListError::other(path, e.to_string()))?;
    if is_device_path(&path) {
        return crate::device::listing(&path, started);
    }
    if let Some(listing) = archive::list(&path, started) {
        return listing.map_err(|e| ListError::of_archive(&path, &e));
    }
    // A server noted before that doesn't answer now is said to be asleep at once, not after Windows' half-minute try.
    if let Some(refusal) = crate::remote::smb::asleep(&path) {
        return Err(share_error(&path, refusal));
    }
    // A Windows share Glint has a connection for: signed in to first, once a session (remote/smb.rs). On a share
    // Windows reached by another name of its server (it was signed in there as someone else), the folder is read
    // there, and the tab goes along.
    let path = match crate::remote::smb::ensure(&path) {
        Ok(moved) => moved.unwrap_or(path),
        Err(refusal) => return Err(share_error(&path, refusal)),
    };
    if let Some(server) = server_alone(&path) {
        let mut entries = shares(server).map_err(|e| match refused_share(&path, &e) {
            Some(refused) => refused,
            None => ListError {
                kind: ListKind::Other,
                message: said(
                    english!("Glint couldn't list the shares on {server}: {error}"),
                    &[("server", server), ("error", &e.to_string())],
                ),
                path: path.clone(),
                remote: true,
            },
        })?;
        sort_entries(&mut entries);
        crate::remote::smb::opened(&path);
        return Ok(Listing::Folder {
            path,
            entries,
            elapsed: ms_since(started),
            from_index: false,
            archive: None,
        });
    }
    let mut from_index = false;
    let (path, mut entries) = match read_shown(Path::new(&path)) {
        Ok(entries) => (path, entries),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            let remote = on_other_computer(&path);
            if let Some((entries, target)) =
                link_target(Path::new(&path)).and_then(|target| Some((read_shown(&target).ok()?, target)))
            {
                (glint_model::paths::into_text(target), entries)
            } else if let Some(entries) = (!remote).then(|| crate::index::listing(Path::new(&path))).flatten() {
                from_index = true;
                (path, entries)
            } else if let Some(refused) = refused_share(&path, &e) {
                // A share that doesn't let this account in: the folder view offers signing in as someone else.
                return Err(refused);
            } else {
                return Err(ListError {
                    kind: ListKind::Denied,
                    message: describe(&e),
                    remote,
                    path,
                });
            }
        }
        // A path into (or to) an archive not named like one: a renamed zip, or one opened with
        // "Open as archive". Its first bytes say so, and it's remembered from then on.
        Err(e) => match archive::sniff(&path).then(|| archive::list(&path, started)).flatten() {
            Some(listing) => return listing.map_err(|e| ListError::of_archive(&path, &e)),
            // A share Windows wouldn't open: why, in words the folder view can act on (a sign-in, a guest-only
            // server, one that's asleep…).
            None => return Err(refused_share(&path, &e).unwrap_or_else(|| ListError::of_io(&path, &e))),
        },
    };
    if path.starts_with(r"\\") {
        crate::remote::smb::opened(&path);
    }
    sort_entries(&mut entries);
    // Marks that waited for an item of this folder move into it now: nothing while none waits.
    crate::marks::wake::listed(&path);
    Ok(Listing::Folder {
        path,
        entries,
        elapsed: ms_since(started),
        from_index,
        archive: None,
    })
}

/// A share's (or a server's) refusal as a listing's error: the trouble for the folder view, and why.
fn share_error(path: &str, refusal: Refusal) -> ListError {
    ListError {
        kind: refusal.trouble.map_or(ListKind::Other, ListKind::Share),
        message: refusal.message,
        path: path.to_string(),
        remote: true,
    }
}

/// Windows' error `e` for a path on a share (or a server) as a listing's error, when it's one the folder view can
/// help with.
fn refused_share(path: &str, e: &io::Error) -> Option<ListError> {
    let code = e.raw_os_error()?.cast_unsigned();
    crate::remote::smb::listing_refused(path, code).map(|refusal| share_error(path, refusal))
}

/// Where a junction or a symbolic link points, made absolute; None for anything else. Only the link itself is read,
/// never the place it names.
pub(crate) fn link_target(path: &Path) -> Option<PathBuf> {
    if stat(path)?.attrs & 0x400 == 0 {
        return None;
    }
    let target = std::fs::read_link(path).ok()?;
    // A relative link is relative to the folder it's in.
    let target = match path.parent() {
        Some(parent) => parent.join(target),
        None => target,
    };
    normalize_path(&target).ok()
}

/// Where a folder in an archive is: the archive opened like a folder, and how its list of entries was read.
#[derive(Clone, Debug, PartialEq)]
pub struct InArchive {
    /// The archive's own path (an archive in an archive included), the start of the folder's.
    pub path: String,
    /// The archive file on disk everything is in (the same, unless archives nest).
    pub outer: String,
    /// The format's label ("zip", "tar.gz", "disk image"…: `archive::Format::label`).
    pub format: &'static str,
    /// Files and folders in the whole archive.
    pub entries: u32,
    /// Its list of entries was already in memory; otherwise it took `read_ms` to read.
    pub cached: bool,
    /// How long the list of entries took to read, in milliseconds. 0 when it was `cached`.
    pub read_ms: f64,
}
