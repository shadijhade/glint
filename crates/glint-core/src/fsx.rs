//! File-system access for the explorer: one Win32 enumeration pass per folder (names, sizes,
//! dates and attributes all come with it), natural folders-first sorting, drives and previews.

use crate::archive;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::remote::smb::{Refusal, Trouble};
#[cfg(test)]
use std::cmp::Ordering;
use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU32;
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct Entry {
    /// The name as Windows has it. It may hold an unpaired surrogate, which a `String` can't.
    pub name: OsString,
    /// Full path. Only search results carry it; a listing's entries all live in its folder.
    pub path: Option<PathBuf>,
    pub dir: bool,
    pub size: u64,
    /// Last write time in milliseconds since the Unix epoch, 0 when unknown.
    pub modified: i64,
    /// Windows `FILE_ATTRIBUTE`_* bits: hidden, system, read-only, online-only…
    pub attrs: u32,
}

/// Why an operation in this module failed. The window shows the text.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("No folder given")]
    NoFolder,
    #[error("Can't find “{0}”. Check the spelling and try again.")]
    NotFound(String),
    /// Someone stopped reading an archive, so there is nothing to show.
    #[error("cancelled")]
    Cancelled,
    #[error("Can't open “{path}”. {error}")]
    Archive { path: String, error: archive::Failure },
    /// A file in an archive couldn't be read.
    #[error(transparent)]
    InArchive(#[from] archive::Failure),
    #[error("{}", READ_ONLY)]
    ReadOnlyArchive,
    #[error("That name isn't allowed")]
    BadName,
    #[error("Couldn't find a free name")]
    NoFreeName,
    /// A folder couldn't be read.
    #[error("{}", describe(.0))]
    Folder(#[source] io::Error),
    /// A file couldn't be read or written.
    #[error("{}", file_error(.0))]
    File(#[source] io::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Task(#[from] JoinError),
    /// Windows couldn't sign in to a share.
    #[error(transparent)]
    Share(#[from] Refusal),
}

/// Runs blocking file-system work off the async runtime's worker threads. This is for modules whose errors are still
/// text. With typed errors, `spawn_blocking(f).await?` does the same.
///
/// # Errors
///
/// The error `f` returns, or a message when its thread fails.
pub async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    crate::host::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

#[must_use]
pub fn ms_since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

/// Drops the result of deleting a file or folder that isn't needed any more (a temporary, a partial copy, a
/// folder an operation made for itself).
///
/// A failure leaves a leftover that costs disk space only, and the caller has nothing to do about it. Don't use it
/// for anything the user asked to delete.
pub(crate) fn tidy(result: io::Result<()>) {
    drop(result);
}

/// Why a folder couldn't be listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListError {
    pub kind: ListKind,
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
    Other,
}

impl Error {
    /// Whether it failed for want of an archive's password: none yet, or the one given doesn't open it.
    #[must_use]
    pub fn wants_password(&self) -> bool {
        matches!(self, Error::Archive { error, .. } | Error::InArchive(error) if error.wants_password())
    }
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
    fn of_archive(path: &str, failure: &archive::Failure) -> ListError {
        ListError {
            kind: match failure {
                archive::Failure::Cancelled => ListKind::Cancelled,
                wanted if wanted.wants_password() => ListKind::Password,
                archive::Failure::NoSevenZip => ListKind::NoSevenZip,
                _ => ListKind::Other,
            },
            ..ListError::other(path, failure.to_string())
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
        entries: Vec<Entry>,
        /// Where each item came from, one per entry, or none: the folder each was deleted from (the Recycle Bin).
        origins: Vec<PathBuf>,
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
        if let Some(warm) = crate::startup::take(path.trim()) {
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
fn read_listing(path: &str) -> Result<Listing, ListError> {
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
    let path = normalize(path).map_err(|e| ListError::other(path, e.to_string()))?;
    if let Some(listing) = crate::archive::list(&path, started) {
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
    if let Some(server) = server_of(&path) {
        let mut entries = shares(server).map_err(|e| match refused_share(&path, &e) {
            Some(refused) => refused,
            None => ListError {
                kind: ListKind::Other,
                message: format!("Glint couldn't list the shares on {server}: {e}"),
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
    let (path, mut entries) = match read_dir(Path::new(&path)) {
        Ok(entries) => (path, entries),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            let remote = on_other_computer(&path);
            if let Some((entries, target)) =
                link_target(Path::new(&path)).and_then(|target| Some((read_dir(&target).ok()?, target)))
            {
                (glint_model::paths::into_text(target), entries)
            } else if let Some(entries) = (!remote).then(|| crate::index::listing(&path)).flatten() {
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
        Err(e) => match crate::archive::sniff(&path)
            .then(|| crate::archive::list(&path, started))
            .flatten()
        {
            Some(listing) => return listing.map_err(|e| ListError::of_archive(&path, &e)),
            // A share Windows wouldn't open: why, in words the folder view can act on (a sign-in, a guest-only
            // server, one that's asleep…).
            None => return Err(refused_share(&path, &e).unwrap_or_else(|| ListError::other(&path, describe(&e)))),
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

/// A folder's own last-write time, in ms: every add, delete and rename in it changes it. Prefetched
/// listings are used only while it's as it was when they were read.
///
/// # Errors
///
/// When `path` can't be resolved or its folder can't be read.
pub fn folder_stamp(path: &str) -> Result<f64, Error> {
    let modified = folder_modified(path)?;
    Ok(modified
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0))
}

/// A folder's own last-write time, as the file system gave it.
///
/// # Errors
///
/// When `path` can't be resolved or its folder can't be read.
pub fn folder_modified(path: &str) -> Result<std::time::SystemTime, Error> {
    Ok(std::fs::metadata(normalize(path)?)?.modified()?)
}

/// What a folder holds, counted: its folders, its files and their bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DirCounts {
    pub folders: usize,
    pub files: usize,
    pub bytes: u64,
}

impl DirCounts {
    pub fn add(&mut self, dir: bool, size: u64) {
        if dir {
            self.folders += 1;
        } else {
            self.files += 1;
            self.bytes = self.bytes.saturating_add(size);
        }
    }
}

/// Counts what a folder holds (the preview of a selected folder) when it's a folder on disk that can be read: as
/// it's read, neither sorted nor packed into a listing. `None` for anything else (an archive, a remote, a place,
/// one Windows keeps closed), which the caller lists and counts.
///
/// # Errors
///
/// When the task that counts fails.
pub async fn count_dir(path: String) -> Result<Option<DirCounts>, JoinError> {
    spawn_blocking(move || {
        let dir = normalize(path.trim()).ok()?;
        win::count_dir_raw(Path::new(&dir)).ok()
    })
    .await
}

/// A folder in the sidebar's tree: its name, and whether it has folders of its own (None: not looked at,
/// or too much in it to tell quickly).
#[derive(Debug)]
pub struct Subfolder {
    pub name: OsString,
    pub children: Option<bool>,
}

/// The folders in `path` for the sidebar's tree, in the list's order (hidden and system ones only when
/// asked), each with whether it has folders of its own: told within a fifth of a second for the first
/// ones, as File Explorer's tree does.
///
/// # Errors
///
/// When `path` can't be resolved or its folders can't be listed, or from the task that lists them.
pub async fn list_subfolders(path: String, hidden: bool) -> Result<Vec<Subfolder>, Error> {
    spawn_blocking(move || {
        let path = normalize(&path)?;
        // On a share reached by another name of its server, its folders are read there (the names are the same).
        let path = PathBuf::from(crate::remote::smb::ensure(&path)?.unwrap_or(path));
        let mut entries = win::read_subdirs(&path, hidden).map_err(Error::Folder)?;
        sort_entries(&mut entries);
        let until = Instant::now() + std::time::Duration::from_millis(200);
        Ok(entries
            .into_iter()
            .map(|e| {
                let children = (Instant::now() < until)
                    .then(|| has_subfolder(&path.join(&e.name), hidden))
                    .flatten();
                Subfolder { name: e.name, children }
            })
            .collect())
    })
    .await?
}

/// Where a junction or symbolic link to a folder points, made absolute; None for anything else.
fn link_target(path: &Path) -> Option<PathBuf> {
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

/// On a network share or a mapped network drive: that computer decides who may open what.
#[must_use]
pub fn on_other_computer(path: &str) -> bool {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::core::PCWSTR;
    const DRIVE_REMOTE: u32 = 4;
    if path.starts_with(r"\\") {
        return !path.starts_with(r"\\?\") || path.starts_with(r"\\?\UNC\");
    }
    path.get(..3)
        // SAFETY: the wide string is NUL-terminated, and the temporary that holds it lives until the call has returned.
        .is_some_and(|root| unsafe { GetDriveTypeW(PCWSTR(nul_terminated(root).as_ptr())) } == DRIVE_REMOTE)
}

/// The server `path` names on its own (`\\nas`, as File Explorer opens it to show its shares); None
/// for a share or anything below one, and for `\\?\` and `\\.\` paths.
fn server_of(path: &str) -> Option<&str> {
    let server = path.strip_prefix(r"\\")?.trim_end_matches(['\\', '/']);
    (!server.is_empty() && !server.contains(['\\', '/']) && server != "?" && server != ".").then_some(server)
}

/// The folders `server` shares, as File Explorer lists them; its administrative ones (C$, ADMIN$) are
/// marked hidden, and show with hidden files.
///
/// # Errors
///
/// When Windows can't list the server's shares.
fn shares(server: &str) -> io::Result<Vec<Entry>> {
    use windows::Win32::NetworkManagement::NetManagement::{MAX_PREFERRED_LENGTH, NERR_Success, NetApiBufferFree};
    use windows::Win32::Storage::FileSystem::{NetShareEnum, SHARE_INFO_1, STYPE_DISKTREE, STYPE_MASK, STYPE_SPECIAL};
    use windows::core::PCWSTR;
    const ERROR_MORE_DATA: u32 = 234;
    let name = nul_terminated(format!(r"\\{server}"));
    let mut buffer: *mut SHARE_INFO_1 = std::ptr::null_mut();
    let (mut read, mut total) = (0u32, 0u32);
    // SAFETY: the out-parameters live through the call; what it fills in is freed below.
    let status = unsafe {
        NetShareEnum(
            PCWSTR(name.as_ptr()),
            1,
            (&raw mut buffer).cast(),
            MAX_PREFERRED_LENGTH,
            &raw mut read,
            &raw mut total,
            None,
        )
    };
    let entries = if status == NERR_Success || status == ERROR_MORE_DATA {
        let infos = if buffer.is_null() {
            &[][..]
        } else {
            // SAFETY: on success the buffer holds `read` SHARE_INFO_1 records, their names in it too, until it is
            // freed below.
            unsafe { std::slice::from_raw_parts(buffer, read as usize) }
        };
        Ok(infos
            .iter()
            .filter(|s| s.shi1_type.0 & STYPE_MASK.0 == STYPE_DISKTREE.0)
            .map(|s| {
                // SAFETY: the name is a NUL-terminated string inside the buffer `NetShareEnum` filled, which is freed
                // only after this.
                let units = unsafe { s.shi1_netname.as_wide() };
                let admin = s.shi1_type.0 & STYPE_SPECIAL.0 != 0 || units.last() == Some(&u16::from(b'$'));
                Entry {
                    name: std::os::windows::ffi::OsStringExt::from_wide(units),
                    path: None,
                    dir: true,
                    size: 0,
                    modified: 0,
                    attrs: if admin { 0x2 } else { 0 },
                }
            })
            .collect())
    } else {
        Err(io::Error::from_raw_os_error(status.cast_signed()))
    };
    if !buffer.is_null() {
        // SAFETY: `buffer` is the allocation `NetShareEnum` returned, not null; it is freed once, after the last use of
        // what it holds (`entries` owns its strings).
        unsafe { NetApiBufferFree(Some(buffer.cast_const().cast())) };
    }
    entries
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
    pub read_ms: f64,
}

/// What a change inside an archive is answered with.
pub const READ_ONLY: &str = "Archives open read-only in Glint. Copy items out of the archive to change them.";

#[derive(Debug)]
pub struct Resolved {
    pub path: String,
    pub dir: bool,
}

/// Checks a typed or pasted location; a file resolves too, so the caller can open its folder. An
/// archive is a folder, as are the folders in it.
///
/// # Errors
///
/// When `path` can't be resolved, doesn't exist ([`Error::NotFound`]), or is an archive that can't be opened.
pub async fn resolve_path(path: String) -> Result<Resolved, Error> {
    spawn_blocking(move || {
        if crate::recycle::is_place(path.trim()) {
            return Ok(Resolved {
                path: crate::recycle::PLACE.into(),
                dir: true,
            });
        }
        let path = normalize(&path)?;
        // On a server Glint noted before that doesn't answer now: a folder at once, which says it's asleep and can wake
        // it (remote/smb.rs), rather than Windows' half-minute wait to say the path isn't there.
        if crate::remote::smb::asleep(&path).is_some() {
            return Ok(Resolved { path, dir: true });
        }
        let archive_error = |error| match error {
            archive::Failure::Cancelled => Error::Cancelled,
            error => Error::Archive {
                path: path.clone(),
                error,
            },
        };
        if let Some(found) = crate::archive::resolve(&path) {
            return found.map_err(archive_error);
        }
        match std::fs::metadata(&path) {
            Ok(meta) => Ok(Resolved {
                dir: meta.is_dir(),
                path,
            }),
            Err(_) if crate::archive::sniff(&path) => crate::archive::resolve(&path)
                .unwrap_or_else(|| Err(archive::Failure::Io(format!("Can't find “{path}”."))))
                .map_err(archive_error),
            Err(e) => match stat(Path::new(&path)) {
                // Seen from its folder, but its own permissions keep this user out (C:\PerfLogs): it
                // opens, and says so.
                Some(entry) => Ok(Resolved { dir: entry.dir, path }),
                // Its folder can't be looked into either: opened as a folder, which says why.
                None if e.kind() == io::ErrorKind::PermissionDenied => Ok(Resolved { dir: true, path }),
                None => Err(Error::NotFound(path)),
            },
        }
    })
    .await?
}

/// Why a file couldn't be read, in words (the preview pane shows it).
pub(crate) fn file_error(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => "This file doesn't exist (anymore).".into(),
        io::ErrorKind::PermissionDenied => "You don't have permission to read this file.".into(),
        // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION.
        _ if matches!(e.raw_os_error(), Some(32 | 33)) => {
            "Another app is using this file, so it can't be read right now.".into()
        }
        _ => e.to_string(),
    }
}

pub(crate) fn describe(e: &io::Error) -> String {
    match e.kind() {
        io::ErrorKind::NotFound => "This folder doesn't exist (anymore).".into(),
        io::ErrorKind::PermissionDenied => "You don't have permission to open this folder.".into(),
        _ => e.to_string(),
    }
}

/// Turns what someone typed or pasted into an absolute path: quotes trimmed, %VARS% and ~ expanded,
/// "c:" made "C:\", slashes flipped, and no trailing separator except on drive roots.
///
/// # Errors
///
/// When `input` is empty ([`Error::NoFolder`]) or its absolute path can't be made.
pub fn normalize(input: &str) -> Result<String, Error> {
    let trimmed = input.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return Err(Error::NoFolder);
    }
    let mut text = expand_vars(trimmed);
    if let Some(below) = text.strip_prefix('~')
        && (below.is_empty() || below.starts_with(['/', '\\']))
        && let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))
    {
        text = format!("{}{below}", home.to_string_lossy());
    }
    text = text.replace('/', "\\");
    // "C:" alone means "the current folder on C:", but people mean the drive.
    if text.len() == 2 && text.ends_with(':') {
        text.push('\\');
    }
    Ok(glint_model::paths::into_text(normalize_path(Path::new(&text))?))
}

/// A path made absolute, with no trailing separator except on a drive root and the drive's letter in upper case. Every
/// unit of its names is kept, so it serves a path from the disk (a link's target) as well as one someone typed.
///
/// # Errors
///
/// When its absolute path can't be made.
fn normalize_path(path: &Path) -> io::Result<PathBuf> {
    // A shadow copy's top (versions.rs) is a root like "C:\\", its closing backslash kept.
    if let Some(text) = path.to_str()
        && crate::versions::is_shadow_root(text)
    {
        return Ok(format!("{}\\", text.trim_end_matches('\\')).into());
    }
    let (backslash, slash, colon) = (u16::from(b'\\'), u16::from(b'/'), u16::from(b':'));
    let mut units: Vec<u16> = std::path::absolute(path)?.as_os_str().encode_wide().collect();
    let drive_root = |units: &[u16]| units.len() == 3 && units.get(1) == Some(&colon);
    while units.len() > 1 && units.last().is_some_and(|&unit| unit == backslash || unit == slash) && !drive_root(&units)
    {
        units.pop();
    }
    if units.get(1) == Some(&colon)
        && let Some(letter) = units.first_mut()
        && let Ok(byte) = u8::try_from(*letter)
    {
        *letter = u16::from(byte.to_ascii_uppercase());
    }
    Ok(OsString::from_wide(&units).into())
}

/// Expands Windows-style %NAME% variables; unknown names are left as typed.
pub(crate) fn expand_vars(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('%')
        && let Some((name, beyond)) = after.split_once('%')
    {
        out.push_str(before);
        match std::env::var(name) {
            Ok(value) if !name.is_empty() => {
                out.push_str(&value);
                rest = beyond;
            }
            _ => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// [`expand_vars`] for a path from the disk (a shortcut's target), with every unit of it kept.
pub(crate) fn expand_vars_os(path: &OsStr) -> OsString {
    /// `units` split at their first `%`, which neither part holds.
    fn split(units: &[u16]) -> Option<(&[u16], &[u16])> {
        let at = units.iter().position(|&unit| unit == u16::from(b'%'))?;
        Some((units.get(..at)?, units.get(at + 1..)?))
    }
    let units: Vec<u16> = path.encode_wide().collect();
    let mut out = Vec::with_capacity(units.len());
    let mut rest = units.as_slice();
    while let Some((before, after)) = split(rest)
        && let Some((name, beyond)) = split(after)
    {
        out.extend_from_slice(before);
        let name = String::from_utf16(name).ok().filter(|name| !name.is_empty());
        if let Some(value) = name.and_then(std::env::var_os) {
            out.extend(value.encode_wide());
            rest = beyond;
        } else {
            out.push(u16::from(b'%'));
            rest = after;
        }
    }
    out.extend_from_slice(rest);
    OsString::from_wide(&out)
}

/// Folders first, then names in natural order ("file2" before "file10"), ignoring case like Explorer.
///
/// Every name's key goes into a buffer of its block of names, and the sort moves small records (the key's
/// first 32 bytes as four numbers, which settle nearly every comparison even among names that share a long
/// start, such as WinSxS's, and where the rest of it is), not whole entries. A big folder's keys are made
/// and sorted on several threads (WinSxS's names are full of hex digits, each run a step of the key).
/// Then each entry moves once, into its place.
///
/// # Panics
///
/// If a folder has 2^32 or more entries, or a block's keys pass 4 GB, which no folder does.
pub fn sort_entries(entries: &mut Vec<Entry>) {
    use rayon::prelude::*;
    struct Item {
        head: [u64; 4],
        block: u32,
        start: u32,
        end: u32,
        index: u32,
        dir: bool,
    }
    const BLOCK: usize = 4096;
    const BIG: usize = 20_000;
    let keyed = |block: usize, names: &[Entry]| -> (Vec<u8>, Vec<Item>) {
        let mut keys: Vec<u8> = Vec::with_capacity(names.iter().map(|e| e.name.len() + 4).sum());
        let mut items: Vec<Item> = Vec::with_capacity(names.len());
        for (i, e) in names.iter().enumerate() {
            let start = keys.len();
            // natural_key lowercases ASCII itself: only other names need a lowercase copy first. A name that isn't
            // valid Unicode sorts by its text.
            if let Some(name) = e.name.to_str().filter(|name| name.is_ascii()) {
                natural_key_into(name, &mut keys);
            } else {
                natural_key_into(&e.name.to_string_lossy().to_lowercase(), &mut keys);
            }
            let key = &keys[start..];
            let index = u32::try_from(block * BLOCK + i).expect("a folder has fewer than 2^32 entries");
            items.push(Item {
                head: head(key),
                block: u32::try_from(block).expect("a folder has fewer than 2^32 entries"),
                start: u32::try_from(start).expect("a block's keys are far under 4 GB"),
                end: u32::try_from(keys.len()).expect("a block's keys are far under 4 GB"),
                index,
                dir: e.dir,
            });
        }
        (keys, items)
    };
    let blocks: Vec<(Vec<u8>, Vec<Item>)> = if entries.len() >= BIG {
        entries
            .par_chunks(BLOCK)
            .enumerate()
            .map(|(n, names)| keyed(n, names))
            .collect()
    } else {
        entries
            .chunks(BLOCK)
            .enumerate()
            .map(|(n, names)| keyed(n, names))
            .collect()
    };
    let mut items: Vec<Item> = Vec::with_capacity(entries.len());
    let mut keys: Vec<Vec<u8>> = Vec::with_capacity(blocks.len());
    for (block_keys, block_items) in blocks {
        keys.push(block_keys);
        items.extend(block_items);
    }
    {
        let key = |item: &Item| &keys[item.block as usize][item.start as usize..item.end as usize];
        let order = |a: &Item, b: &Item| {
            b.dir
                .cmp(&a.dir)
                .then(a.head.cmp(&b.head))
                .then_with(|| key(a).cmp(key(b)))
                .then_with(|| entries[a.index as usize].name.cmp(&entries[b.index as usize].name))
        };
        if items.len() >= BIG {
            items.par_sort_unstable_by(order);
        } else {
            items.sort_unstable_by(order);
        }
    }
    let mut slots: Vec<Option<Entry>> = entries.drain(..).map(Some).collect();
    entries.extend(items.iter().filter_map(|item| slots[item.index as usize].take()));
}

pub(crate) use glint_model::natural::natural_key;
use glint_model::natural::{head, natural_key_into};
use glint_model::paths::nul_terminated;

/// Compares strings with digit runs compared as numbers. Byte order elsewhere is code point order.
#[cfg(test)]
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (si, sj) = (i, j);
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let (na, nb) = (trim_zeros(&a[si..i]), trim_zeros(&b[sj..j]));
            let ord = na.len().cmp(&nb.len()).then_with(|| na.cmp(nb));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            if a[i] != b[j] {
                return a[i].cmp(&b[j]);
            }
            i += 1;
            j += 1;
        }
    }
    (a.len() - i).cmp(&(b.len() - j))
}

#[cfg(test)]
fn trim_zeros(digits: &[u8]) -> &[u8] {
    let start = digits.iter().position(|&d| d != b'0').unwrap_or(digits.len());
    &digits[start..]
}

/// Builds a search result from a path, with metadata when it can still be read.
#[must_use]
pub fn entry_for_path(path: &Path, dir_hint: bool) -> Entry {
    let mut entry = stat(path).unwrap_or(Entry {
        name: OsString::new(),
        path: None,
        dir: dir_hint,
        size: 0,
        modified: 0,
        attrs: 0,
    });
    entry.name = path.file_name().unwrap_or(path.as_os_str()).to_os_string();
    entry.path = Some(path.to_path_buf());
    entry
}

#[cfg(test)]
use win::name_of;
pub use win::{has_subfolder, probe, read_dir, stat, stat_sized};
pub(crate) use win::{io_error, wide};

mod win;

/// What kind of volume a [`Drive`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriveKind {
    Fixed,
    Removable,
    Network,
    Cdrom,
    Ram,
    Wsl,
    Unknown,
}

/// A drive, or a WSL distribution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drive {
    /// Root path, e.g. "C:\" or "\\wsl.localhost\Ubuntu".
    pub path: String,
    pub label: String,
    pub kind: DriveKind,
    pub fs: String,
    pub total: u64,
    pub free: u64,
}

/// The drives of this PC, on a thread of the engine's.
///
/// # Errors
///
/// When the task that lists the drives fails.
pub async fn list_drives() -> Result<Vec<Drive>, JoinError> {
    spawn_blocking(drives).await
}

pub(crate) fn drives() -> Vec<Drive> {
    use windows::Win32::Storage::FileSystem::GetLogicalDrives;
    static ASKED: AtomicU32 = AtomicU32::new(0);

    // SAFETY: the call takes nothing and returns a bit mask.
    let mask = unsafe { GetLogicalDrives() };
    let letters: Vec<char> = (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (b'A' + i) as char)
        .collect();
    let mut list = ask_each(&letters, &ASKED, drive_info);
    list.extend(wsl_distros());
    list
}

/// Asks `info` about each drive on a thread of its own, for 800 ms in all: a sleeping network share or an empty
/// card reader can take seconds to answer, and shouldn't hold up the others. A drive that hasn't answered by then is
/// given without its name and size. So is one whose thread is still out from an earlier call (its bit in `asked`),
/// at once and without being asked again: a server that doesn't answer keeps the thread for some 20 seconds, and
/// every call in that time would leave one more waiting.
fn ask_each(
    letters: &[char],
    asked: &'static AtomicU32,
    info: impl Fn(char) -> Drive + Clone + Send + 'static,
) -> Vec<Drive> {
    use std::sync::atomic::Ordering::SeqCst;
    use std::sync::mpsc;
    use std::time::Duration;

    let (tx, rx) = mpsc::channel();
    for (index, &letter) in letters.iter().enumerate() {
        let bit = 1 << (u32::from(letter) - u32::from('A'));
        if asked.fetch_or(bit, SeqCst) & bit != 0 {
            continue;
        }
        let (tx, info) = (tx.clone(), info.clone());
        crate::named_thread("drive-info", move || {
            // The letter can be asked again however this ended.
            let drive = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| info(letter)));
            asked.fetch_and(!bit, SeqCst);
            if let Ok(drive) = drive {
                let _ = tx.send((index, drive));
            }
        });
    }
    drop(tx);
    let deadline = Instant::now() + Duration::from_millis(800);
    let mut found: Vec<Option<Drive>> = letters.iter().map(|_| None).collect();
    while let Ok((index, drive)) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        found[index] = Some(drive);
    }
    letters
        .iter()
        .zip(found)
        .map(|(letter, drive)| {
            drive.unwrap_or_else(|| Drive {
                path: format!("{letter}:\\"),
                label: String::new(),
                kind: DriveKind::Unknown,
                fs: String::new(),
                total: 0,
                free: 0,
            })
        })
        .collect()
}

/// Installed WSL Linux distributions (`\\wsl.localhost\<name>`), read directly from the registry in
/// sub-millisecond time without waking the WSL2 VM.
fn wsl_distros() -> Vec<Drive> {
    use windows_registry::CURRENT_USER;

    let lxss = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let Ok(root) = CURRENT_USER.open(lxss) else {
        return Vec::new();
    };
    let mut distros = Vec::new();
    for sub in root.keys().into_iter().flatten().take(64) {
        if !sub.starts_with('{') {
            continue;
        }
        if let Some(name) = crate::verbs::reg::get_string(&format!(r"{lxss}\{sub}"), "DistributionName") {
            let trimmed = name.trim();
            if !trimmed.is_empty() && !trimmed.to_ascii_lowercase().starts_with("docker-desktop") {
                distros.push(Drive {
                    path: format!(r"\\wsl.localhost\{trimmed}"),
                    label: trimmed.to_string(),
                    kind: DriveKind::Wsl,
                    fs: "WSL".into(),
                    total: 0,
                    free: 0,
                });
            }
        }
    }
    distros.sort_by_key(|d| d.label.to_ascii_lowercase());
    distros
}

fn drive_info(letter: char) -> Drive {
    use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW};
    use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
    use windows::core::{PCWSTR, PWSTR};

    let path = format!("{letter}:\\");
    let root = nul_terminated(&path);
    let mut label = [0u16; 261];
    let mut fs = [0u16; 261];
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `root` is NUL-terminated and outlives the calls; the two name buffers go as slices, with their lengths;
    // `free` and `total` are locals the last call writes.
    let kind = unsafe {
        // No "There is no disk in the drive" dialogs for empty card readers.
        let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, None);
        let kind = match GetDriveTypeW(PCWSTR(root.as_ptr())) {
            2 => DriveKind::Removable,
            3 => DriveKind::Fixed,
            4 => DriveKind::Network,
            5 => DriveKind::Cdrom,
            6 => DriveKind::Ram,
            _ => DriveKind::Unknown,
        };
        let _ = GetVolumeInformationW(PCWSTR(root.as_ptr()), Some(&mut label), None, None, None, Some(&mut fs));
        let _ = GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), Some(&raw mut free), Some(&raw mut total), None);
        kind
    };
    let text = |buf: &[u16]| String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]);
    let mut label = text(&label);
    if kind == DriveKind::Network && label.is_empty() {
        // Mapped drives are best known by their share, e.g. \\server\projects.
        let local = nul_terminated(format!("{letter}:"));
        let mut remote = [0u16; 512];
        let mut len = u32::try_from(remote.len()).unwrap_or(u32::MAX);
        // SAFETY: `local` is NUL-terminated and outlives the call; `remote` is 512 units long and `len` says so.
        if unsafe { WNetGetConnectionW(PCWSTR(local.as_ptr()), Some(PWSTR(remote.as_mut_ptr())), &raw mut len) }.is_ok()
        {
            label = text(&remote);
        }
    }
    Drive {
        path,
        label,
        kind,
        fs: text(&fs),
        total,
        free,
    }
}

pub struct TextPreview {
    pub text: String,
    pub truncated: bool,
    pub binary: bool,
    /// What the text was read as, when it isn't plain UTF-8 ("windows-1256", "UTF-16LE"…).
    pub encoding: Option<String>,
    /// Whether that was a guess (an older encoding, without a mark to say so).
    pub guessed: bool,
}

impl std::fmt::Debug for TextPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextPreview")
            .field("text_len", &self.text.len())
            .field("truncated", &self.truncated)
            .field("binary", &self.binary)
            .field("encoding", &self.encoding)
            .field("guessed", &self.guessed)
            .finish()
    }
}

/// The start of a file as text for the preview pane: in its own encoding (detected, or `encoding` when
/// one's chosen), and binary files are detected, not decoded.
///
/// # Errors
///
/// When `path` can't be opened or read, or from the task that reads it.
pub async fn read_text_preview(path: String, max_bytes: usize, encoding: Option<String>) -> Result<TextPreview, Error> {
    spawn_blocking(move || {
        let limit = max_bytes.clamp(1024, 4 << 20);
        if let Some(read) = crate::archive::read_prefix(&path, limit) {
            let (bytes, truncated) = read?;
            return Ok(decode_text_as(&bytes, truncated, encoding.as_deref()));
        }
        let file = std::fs::File::open(&path).map_err(Error::File)?;
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(Error::File)?;
        let truncated = bytes.len() > limit;
        bytes.truncate(limit);
        Ok(decode_text_as(&bytes, truncated, encoding.as_deref()))
    })
    .await?
}

#[must_use]
#[cfg(test)]
pub fn decode_text(bytes: &[u8], truncated: bool) -> TextPreview {
    decode_text_as(bytes, truncated, None)
}

/// `decode_text`, read as `encoding` when one's given (and known).
fn decode_text_as(bytes: &[u8], truncated: bool, encoding: Option<&str>) -> TextPreview {
    if let Some(label) = encoding
        && let Some(text) = crate::textenc::decode_as(bytes, label)
    {
        return TextPreview {
            text,
            truncated,
            binary: false,
            encoding: Some(label.to_string()),
            guessed: false,
        };
    }
    let decoded = crate::textenc::decode(bytes, truncated);
    let shown = (decoded.encoding != "UTF-8" && !decoded.binary).then(|| decoded.encoding.to_string());
    TextPreview {
        text: decoded.text,
        truncated,
        binary: decoded.binary,
        encoding: shown,
        guessed: decoded.guessed,
    }
}

/// Creates a folder or an empty file in `parent`, numbering the name like Explorer ("New folder (2)") if it's taken.
///
/// # Errors
///
/// Any error from [`create_numbered`], or from the task that runs it.
pub async fn create_entry(parent: String, name: String, dir: bool) -> Result<String, Error> {
    spawn_blocking(move || create_numbered(&parent, &name, dir)).await?
}

/// What [`create_entry`] does, for Compress (a zip) and Extract here (a folder) too.
///
/// # Errors
///
/// When `name` isn't a valid name ([`Error::BadName`]), `parent` is a read-only archive, no free name is left, or
/// Windows can't create it.
pub fn create_numbered(parent: &str, name: &str, dir: bool) -> Result<String, Error> {
    if name.is_empty() || name.contains(['\\', '/', ':']) || name == "." || name == ".." {
        return Err(Error::BadName);
    }
    if crate::archive::is_read_only(parent) {
        return Err(Error::ReadOnlyArchive);
    }
    for n in 1..10_000 {
        let path = Path::new(parent).join(numbered(name, dir, n));
        let created = if dir {
            std::fs::create_dir(&path)
        } else {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map(|_| ())
        };
        match created {
            Ok(()) => return Ok(path.to_string_lossy().into_owned()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.into()),
        }
    }
    Err(Error::NoFreeName)
}

/// `name`, or its `n`th form: "name (2).txt" (a folder's whole name is its stem).
pub(crate) fn numbered(name: &str, dir: bool, n: u32) -> String {
    if n == 1 {
        return name.to_string();
    }
    let (stem, ext) = match name.rfind('.') {
        Some(dot) if !dir && dot > 0 => name.split_at(dot),
        _ => (name, ""),
    };
    format!("{stem} ({n}){ext}")
}

#[cfg(test)]
mod tests;
