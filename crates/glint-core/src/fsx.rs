//! File-system access for the explorer: one Win32 enumeration pass per folder (names, sizes,
//! dates and attributes all come with it), natural folders-first sorting, drives and previews.

mod clouds;
mod create;
mod drives;
mod far;
mod folders;
mod listing;
mod lock;
mod lossy;
mod network;
mod on_disk;
mod paths;
mod sort;
mod text_preview;
mod unreported;
mod win;
mod write;

use crate::host::async_runtime::JoinError;
use crate::remote::smb::Refusal;
use crate::{archive, said};
pub use clouds::{CloudDrive, cloud_drives};
pub use create::{NewItem, create_entry, create_numbered};
pub(crate) use create::{before_extension, create_numbered_in, numbered};
pub(crate) use drives::external_disk;
pub use drives::{Drive, DriveKind, Late, are_awake, is_awake, list_drives};
pub use far::look_far;
pub use folders::{DirCounts, Subfolder, count_dir, folder_modified, folder_stamp, list_subfolders};
use glint_model::english;
use glint_model::entries::OnDisk;
pub(crate) use glint_model::natural::natural_key;
use glint_model::paths::{server_alone, share_root};
pub(crate) use listing::link_target;
pub use listing::{InArchive, ListError, ListKind, Listing, list_folder};
pub(crate) use lock::Locked;
pub(crate) use lossy::all_real_paths;
pub use lossy::real_paths;
pub use network::on_other_computer;
pub(crate) use network::shares_at;
pub use on_disk::want_on_disk;
pub(crate) use on_disk::{add_to as add_sizes_on_disk, read_shown, wants_on_disk};
pub use paths::{Resolved, as_there, gone, normalize, normalize_exact, peek_path, resolve_path};
pub(crate) use paths::{expand_vars, expand_vars_os, lowercase, outermost, trim_end_separators};
pub use sort::sort_entries;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;
pub(crate) use text_preview::text_start;
pub use text_preview::{MOST_TEXT, TextPreview, read_text_preview};
pub use unreported::{Unreported, unreported};
pub use win::{Fingerprint, fingerprint, has_subfolder, probe, read_dir, read_some, stat, stat_sized};
use windows::Win32::Foundation::WIN32_ERROR;
use windows::core::HRESULT;
pub(crate) use write::{Transient, once_let_go, patiently, replace_with, swap_in, temp_beside, through_temp};
pub use write::{replace_contents, write_whole};

/// A file or folder in a listing or a search result.
#[derive(Clone, Debug, Default)]
pub struct Entry {
    /// The name as Windows has it. It may hold an unpaired surrogate, which a `String` can't.
    pub name: OsString,
    /// Full path. Only search results carry it; a listing's entries all live in its folder.
    pub path: Option<PathBuf>,
    /// Whether it is a folder.
    pub dir: bool,
    /// The size in bytes. 0 for a folder.
    pub size: u64,
    /// Last write time in milliseconds since the Unix epoch, 0 when unknown.
    pub modified: i64,
    /// Windows `FILE_ATTRIBUTE_*` bits: hidden, system, read-only, online-only…
    pub attrs: u32,
    /// What a file takes up on the disk, in a listing for the window while Settings wants it ([`want_on_disk`]).
    pub on_disk: OnDisk,
}

/// Why an operation in this module failed. The window shows the text, Glint's words in the interface's language and
/// Windows' as it gives them.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No folder was given.
    #[error("{}", said(english!("No folder given"), &[]))]
    NoFolder,
    /// There is nothing at the path. Holds the path as resolved.
    #[error("{}", said(english!("Can't find “{path}”. Check the spelling and try again."), &[("path", .0.as_str())]))]
    NotFound(String),
    /// Someone stopped reading an archive, so there is nothing to show.
    #[error("{}", crate::cancel::CANCELLED)]
    Cancelled,
    /// An archive couldn't be opened.
    #[error(
        "{}",
        said(english!("Can't open “{path}”. {error}"), &[("path", path.as_str()), ("error", &error.to_string())])
    )]
    Archive {
        /// The archive's path.
        path: String,
        /// Why it can't be opened.
        error: archive::Failure,
    },
    /// A file in an archive couldn't be read.
    #[error(transparent)]
    InArchive(#[from] archive::Failure),
    /// It would change what is in an archive, which can't be done there.
    #[error("{}", said(READ_ONLY, &[]))]
    ReadOnlyArchive,
    /// A share would be added, renamed, moved or deleted, which only its server does. Holds the server.
    #[error("{}", only_on_server(.0))]
    OnlyOnServer(String),
    /// The name has a character Windows doesn't allow, or is empty.
    #[error("{}", said(english!("That name isn't allowed"), &[]))]
    BadName,
    /// Every name that was tried was taken.
    #[error("{}", said(english!("Couldn't find a free name"), &[]))]
    NoFreeName,
    /// A folder couldn't be read.
    #[error("{}", describe(.0))]
    Folder(#[source] io::Error),
    /// A file couldn't be read or written.
    #[error("{}", file_error(.0))]
    File(#[source] io::Error),
    /// An I/O error, in Windows' words.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
    /// Windows couldn't sign in to a share.
    #[error(transparent)]
    Share(#[from] Refusal),
}

/// The milliseconds since `start`.
#[must_use]
pub fn ms_since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

/// Drops the result of deleting a file or folder that isn't needed any more (a temporary, a partial copy, a
/// folder an operation made for itself) through [`unreported`](fn@unreported). One that is already gone counts as
/// deleted.
///
/// A failure leaves a leftover that costs disk space only, and the caller has nothing to do about it. Don't use it
/// for anything the user asked to delete.
pub(crate) fn tidy(result: io::Result<()>) {
    let gone = result.or_else(|e| {
        if e.kind() == io::ErrorKind::NotFound {
            Ok(())
        } else {
            Err(e)
        }
    });
    unreported(gone, Unreported::Scratch);
}

/// Whether `error` is Windows refusing what was asked of a file because of another open handle of it: one that doesn't
/// share it (`ERROR_SHARING_VIOLATION`), or a lock on the part read or written (`ERROR_LOCK_VIOLATION`). Unlike
/// [`Transient`] it leaves out a refused access.
pub(crate) fn held_open(error: &io::Error) -> bool {
    use windows::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
    error.raw_os_error().is_some_and(|code| {
        [ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION]
            .iter()
            .any(|held| held.0.cast_signed() == code)
    })
}

impl Error {
    /// Whether it failed for want of an archive's password: none yet, or the one given doesn't open it.
    #[must_use]
    pub fn wants_password(&self) -> bool {
        matches!(self, Error::Archive { error, .. } | Error::InArchive(error) if error.wants_password())
    }
}

/// What a change inside an archive is answered with.
pub const READ_ONLY: &str = english!("Glint can't change what's in this archive. Copy items out of it to change them.");

/// What a change to a share itself, rather than to what is in it, is answered with.
pub(crate) fn only_on_server(server: &str) -> String {
    said(
        english!("Shared folders are added, renamed and removed on {server} itself"),
        &[("server", server)],
    )
}

/// The server that alone may do an operation on the paths `touched`, which would put something beside its shares, or
/// rename, move or delete one of them (`leaving`). Windows' copy engine can do neither, but it may empty the share before
/// it says so, and waits without end for an answer about an item put beside one.
pub(crate) fn server_that_must<'a>(touched: &'a [String], leaving: &'a [String]) -> Option<&'a str> {
    let beside = touched.iter().find_map(|path| server_alone(path));
    beside.or_else(|| {
        leaving
            .iter()
            .find_map(|path| share_root(path))
            .map(|(server, _)| server)
    })
}

/// Why a file couldn't be read, as a sentence in the interface's language. None where only Windows has words for it.
#[must_use]
pub fn why_unread(e: &io::Error) -> Option<String> {
    let why = match e.kind() {
        io::ErrorKind::NotFound => english!("This file doesn't exist (anymore)."),
        io::ErrorKind::PermissionDenied => english!("You don't have permission to read this file."),
        // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION.
        _ if matches!(e.raw_os_error(), Some(32 | 33)) => {
            english!("Another app is using this file, so it can't be read right now.")
        }
        _ => return None,
    };
    Some(said(why, &[]))
}

/// What `e` says. Windows' errors in Windows' own sentence, in the language of this PC, without the "(os error 5)" that
/// Rust's text for them ends with.
pub(crate) fn words(e: &io::Error) -> String {
    let sentence = e.raw_os_error().map(|code| {
        // A negative code is an `HRESULT` already.
        let hresult = if code < 0 {
            HRESULT(code)
        } else {
            WIN32_ERROR(code.cast_unsigned()).to_hresult()
        };
        hresult.message()
    });
    sentence
        .filter(|sentence| !sentence.is_empty())
        .unwrap_or_else(|| e.to_string())
}

/// [`why_unread`], or Windows' own words.
pub(crate) fn file_error(e: &io::Error) -> String {
    why_unread(e).unwrap_or_else(|| words(e))
}

/// Why a folder couldn't be read, in words in the interface's language, or in Windows' own.
pub(crate) fn describe(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => said(english!("This folder doesn't exist (anymore)."), &[]),
        io::ErrorKind::PermissionDenied => said(english!("You don't have permission to open this folder."), &[]),
        _ => words(e),
    }
}

/// Builds a search result from a path, with metadata when it can still be read.
#[must_use]
pub fn entry_for_path(path: &Path, dir_hint: bool) -> Entry {
    let mut entry = stat(path).unwrap_or_else(|| Entry {
        dir: dir_hint,
        ..Entry::default()
    });
    entry.name = path.file_name().unwrap_or(path.as_os_str()).to_os_string();
    entry.path = Some(path.to_path_buf());
    entry
}

#[cfg(test)]
mod tests;
