//! File-system access for the explorer: one Win32 enumeration pass per folder (names, sizes,
//! dates and attributes all come with it), natural folders-first sorting, drives and previews.

#[cfg(test)]
use std::cmp::Ordering;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    /// Full path. Only search results carry it; a listing's entries all live in its folder.
    pub path: Option<String>,
    pub dir: bool,
    pub size: u64,
    /// Last write time in milliseconds since the Unix epoch, 0 when unknown.
    pub modified: i64,
    /// Windows FILE_ATTRIBUTE_* bits: hidden, system, read-only, online-only…
    pub attrs: u32,
}

/// Runs blocking file-system work off the async runtime's worker threads.
pub async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    crate::host::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

pub fn ms_since(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

/// Why a folder couldn't be listed. "denied": Windows doesn't let this user open it (the UI says so
/// in the tab, with Get access unless it's on another computer); anything else is said in words.
#[derive(Debug)]
pub struct ListError {
    pub kind: &'static str,
    pub message: String,
    /// The folder as asked for, made absolute.
    pub path: String,
    /// On another computer, which decides who may open it.
    pub remote: bool,
}

impl ListError {
    fn other(path: &str, message: String) -> ListError {
        ListError {
            kind: "other",
            message,
            path: path.to_string(),
            remote: false,
        }
    }
}

/// A folder listed: what was read, as it was read, for the caller to take as it is.
#[derive(Debug)]
pub enum Listing {
    /// A folder, sorted folders first in natural order: on disk (or a server's shares, or what the index has of a
    /// closed folder), in an archive, or on a remote connection.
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
        /// A folder on a remote connection: read-only, its files downloaded to be read.
        remote: bool,
        /// A folder in an archive (read-only): where the archive is in `path`, and how its list was read.
        archive: Option<InArchive>,
    },
    /// Items that each carry their own path (`Entry::path`): the Recycle Bin's, Recent's, the Gallery's.
    Items {
        /// The place listed (`recycle::PLACE`…).
        location: String,
        entries: Vec<Entry>,
        /// Where each item came from, one per entry, or none: the folder each was deleted from (the Recycle Bin).
        origins: Vec<String>,
        elapsed: f64,
    },
}

/// Lists a folder and hands what was read to `shape` on the thread that read it, so the interface makes its rows
/// there and a big folder costs one trip between threads. A path that goes into an archive lists the folder in
/// the archive. A link Windows won't list, such as "Documents and Settings" (kept for old apps, it lets no one
/// look inside), lists where it points; a folder Windows keeps this user out of lists what instant search's index
/// has in it, if it can. The Recycle Bin (`recycle::PLACE`), Recent (`recent::PLACE`) and the Gallery list their
/// items, each with a path of its own, and a remote connection's folder (`remote:<id>\…`) what's in it there.
pub async fn list_folder<T, F>(path: String, shape: F) -> Result<T, ListError>
where
    T: Send + 'static,
    F: FnOnce(Listing) -> T + Send + 'static,
{
    let asked = path.clone();
    if crate::remote::is_remote(path.trim()) {
        // A share opened through rclone that refuses its account says so as one opened through Windows would.
        let listing = crate::remote::listing(path.trim(), Instant::now()).await.map_err(|e| {
            match crate::remote::refused(path.trim(), &e) {
                Some(refusal) => share_error(path.trim(), refusal),
                None => ListError::other(path.trim(), e),
            }
        })?;
        return crate::host::async_runtime::spawn_blocking(move || shape(listing))
            .await
            .map_err(|e| ListError::other(&asked, e.to_string()));
    }
    crate::host::async_runtime::spawn_blocking(move || {
        // Read already, as Glint started (startup.rs), and the folder is as it was then.
        // Checked inside spawn_blocking because startup::take runs a stat (`folder_stamp`) on disk.
        if let Some(warm) = crate::startup::take(path.trim()) {
            return Ok(shape(warm));
        }
        read_listing(path).map(shape)
    })
    .await
    .map_err(|e| ListError::other(&asked, e.to_string()))?
}

/// The blocking part of `list_folder`: everything but a remote's folder.
fn read_listing(path: String) -> Result<Listing, ListError> {
    let started = Instant::now();
    if crate::recycle::is_place(path.trim()) {
        return crate::recycle::listing(started).map_err(|e| ListError::other(crate::recycle::PLACE, e));
    }
    if crate::recent::is_place(path.trim()) {
        return crate::recent::listing(started).map_err(|e| ListError::other(crate::recent::PLACE, e));
    }
    if crate::gallery::is_place(path.trim()) {
        return crate::gallery::listing(started).map_err(|e| ListError::other(crate::gallery::PLACE, e));
    }
    let path = normalize(&path).map_err(|e| ListError::other(&path, e))?;
    if let Some(listing) = crate::archive::list(&path, started) {
        return listing.map_err(|e| ListError::other(&path, e));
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
                kind: "other",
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
            remote: false,
            archive: None,
        });
    }
    let mut from_index = false;
    let (path, mut entries) = match read_dir(&path) {
        Ok(entries) => (path, entries),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            let remote = on_other_computer(&path);
            if let Some((entries, target)) =
                link_target(&path).and_then(|target| Some((read_dir(&target).ok()?, target)))
            {
                (target, entries)
            } else if let Some(entries) = (!remote).then(|| crate::index::listing(&path)).flatten() {
                from_index = true;
                (path, entries)
            } else if let Some(refused) = refused_share(&path, &e) {
                // A share that doesn't let this account in: the folder view offers signing in as someone else.
                return Err(refused);
            } else {
                return Err(ListError {
                    kind: "denied",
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
            Some(listing) => return listing.map_err(|e| ListError::other(&path, e)),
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
        remote: false,
        archive: None,
    })
}

/// A share's (or a server's) refusal as a listing's error: the trouble's word for the folder view, and why.
fn share_error(path: &str, refusal: crate::remote::smb::Refusal) -> ListError {
    ListError {
        kind: refusal.trouble.map_or("other", |t| t.kind()),
        message: refusal.message,
        path: path.to_string(),
        remote: true,
    }
}

/// Windows' error `e` for a path on a share (or a server) as a listing's error, when it's one the folder view can
/// help with.
fn refused_share(path: &str, e: &io::Error) -> Option<ListError> {
    let code = e.raw_os_error()? as u32;
    crate::remote::smb::listing_refused(path, code).map(|refusal| share_error(path, refusal))
}

/// A folder's own last-write time, in ms: every add, delete and rename in it changes it. Prefetched
/// listings are used only while it's as it was when they were read.
pub fn folder_stamp(path: String) -> Result<f64, String> {
    let modified = std::fs::metadata(normalize(&path)?)
        .and_then(|m| m.modified())
        .map_err(|e| e.to_string())?;
    Ok(modified
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0))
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
pub async fn count_dir(path: String) -> Result<Option<DirCounts>, String> {
    blocking(move || {
        let Ok(dir) = normalize(path.trim()) else {
            return Ok(None);
        };
        #[cfg(windows)]
        {
            Ok(win::count_dir_raw(&dir).ok())
        }
        #[cfg(not(windows))]
        {
            let Ok(entries) = read_dir(&dir) else { return Ok(None) };
            let mut counts = DirCounts::default();
            for entry in &entries {
                counts.add(entry.dir, entry.size);
            }
            Ok(Some(counts))
        }
    })
    .await
}

/// A folder in the sidebar's tree: its name, and whether it has folders of its own (None: not looked at,
/// or too much in it to tell quickly).
pub struct Subfolder {
    pub name: String,
    pub children: Option<bool>,
}

/// The folders in `path` for the sidebar's tree, in the list's order (hidden and system ones only when
/// asked), each with whether it has folders of its own: told within a fifth of a second for the first
/// ones, as File Explorer's tree does.
pub async fn list_subfolders(path: String, hidden: bool) -> Result<Vec<Subfolder>, String> {
    blocking(move || {
        let path = normalize(&path)?;
        // On a share reached by another name of its server, its folders are read there (the names are the same).
        let path = crate::remote::smb::ensure(&path)
            .map_err(|r| r.message)?
            .unwrap_or(path);
        #[cfg(windows)]
        let mut entries = win::read_subdirs(&path, hidden).map_err(|e| describe(&e))?;
        #[cfg(not(windows))]
        let mut entries = {
            let mut entries = read_dir(&path).map_err(|e| describe(&e))?;
            entries.retain(|e| e.dir && (hidden || e.attrs & 0x6 == 0));
            entries
        };
        sort_entries(&mut entries);
        let until = Instant::now() + std::time::Duration::from_millis(200);
        Ok(entries
            .into_iter()
            .map(|e| {
                let children = (Instant::now() < until)
                    .then(|| has_subfolder(&Path::new(&path).join(&e.name).to_string_lossy(), hidden))
                    .flatten();
                Subfolder { name: e.name, children }
            })
            .collect())
    })
    .await
}

/// Where a junction or symbolic link to a folder points, made absolute; None for anything else.
fn link_target(path: &str) -> Option<String> {
    if stat(path)?.attrs & 0x400 == 0 {
        return None;
    }
    let target = std::fs::read_link(path).ok()?;
    // A relative link is relative to the folder it's in.
    let target = match Path::new(path).parent() {
        Some(parent) => parent.join(target),
        None => target,
    };
    normalize(&target.to_string_lossy()).ok()
}

/// On a network share or a mapped network drive: that computer decides who may open what.
#[cfg(windows)]
pub fn on_other_computer(path: &str) -> bool {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::core::PCWSTR;
    const DRIVE_REMOTE: u32 = 4;
    if path.starts_with(r"\\") {
        return !path.starts_with(r"\\?\") || path.starts_with(r"\\?\UNC\");
    }
    path.get(..3)
        // SAFETY: the wide string is NUL-terminated, and the temporary that holds it lives until the call has returned.
        .is_some_and(|root| unsafe { GetDriveTypeW(PCWSTR(win::wide_str(root).as_ptr())) } == DRIVE_REMOTE)
}

#[cfg(not(windows))]
pub fn on_other_computer(_: &str) -> bool {
    false
}

/// The server `path` names on its own (`\\nas`, as File Explorer opens it to show its shares); None
/// for a share or anything below one, and for `\\?\` and `\\.\` paths.
fn server_of(path: &str) -> Option<&str> {
    let server = path.strip_prefix(r"\\")?.trim_end_matches(['\\', '/']);
    (!server.is_empty() && !server.contains(['\\', '/']) && server != "?" && server != ".").then_some(server)
}

/// The folders `server` shares, as File Explorer lists them; its administrative ones (C$, ADMIN$) are
/// marked hidden, and show with hidden files.
#[cfg(windows)]
fn shares(server: &str) -> io::Result<Vec<Entry>> {
    use windows::Win32::NetworkManagement::NetManagement::{MAX_PREFERRED_LENGTH, NERR_Success, NetApiBufferFree};
    use windows::Win32::Storage::FileSystem::{NetShareEnum, SHARE_INFO_1, STYPE_DISKTREE, STYPE_MASK, STYPE_SPECIAL};
    use windows::core::PCWSTR;
    const ERROR_MORE_DATA: u32 = 234;
    let name = win::wide_str(&format!(r"\\{server}"));
    let mut buffer: *mut u8 = std::ptr::null_mut();
    let (mut read, mut total) = (0u32, 0u32);
    // SAFETY: the out-parameters live through the call; what it fills in is freed below.
    let status = unsafe {
        NetShareEnum(
            PCWSTR(name.as_ptr()),
            1,
            &mut buffer,
            MAX_PREFERRED_LENGTH,
            &mut read,
            &mut total,
            None,
        )
    };
    let entries = if status == NERR_Success || status == ERROR_MORE_DATA {
        let infos = if buffer.is_null() {
            &[][..]
        } else {
            // SAFETY: on success the buffer holds `read` SHARE_INFO_1 records, their names in it too, until it is
            // freed below.
            unsafe { std::slice::from_raw_parts(buffer as *const SHARE_INFO_1, read as usize) }
        };
        Ok(infos
            .iter()
            .filter(|s| s.shi1_type.0 & STYPE_MASK.0 == STYPE_DISKTREE.0)
            .map(|s| {
                // SAFETY: the name is a NUL-terminated string inside the buffer `NetShareEnum` filled, which is freed
                // only after this.
                let name = unsafe { s.shi1_netname.to_string() }.unwrap_or_default();
                let admin = s.shi1_type.0 & STYPE_SPECIAL.0 != 0 || name.ends_with('$');
                Entry {
                    name,
                    path: None,
                    dir: true,
                    size: 0,
                    modified: 0,
                    attrs: if admin { 0x2 } else { 0 },
                }
            })
            .collect())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    };
    if !buffer.is_null() {
        // SAFETY: `buffer` is the allocation `NetShareEnum` returned, not null; it is freed once, after the last use of
        // what it holds (`entries` owns its strings).
        unsafe { NetApiBufferFree(Some(buffer as *const _)) };
    }
    entries
}

#[cfg(not(windows))]
fn shares(_: &str) -> io::Result<Vec<Entry>> {
    Err(io::ErrorKind::Unsupported.into())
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

pub struct Resolved {
    pub path: String,
    pub dir: bool,
}

/// Checks a typed or pasted location; a file resolves too, so the caller can open its folder. An
/// archive is a folder, as are the folders in it.
pub async fn resolve_path(path: String) -> Result<Resolved, String> {
    if crate::remote::is_remote(path.trim()) {
        return crate::remote::resolve(path.trim()).await;
    }
    blocking(move || {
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
        // A first read stopped (a big .tar.gz) is "cancelled" as it is: there's nothing to report.
        let archive_error = |e: String| {
            if e == "cancelled" {
                e
            } else {
                format!("Can't open “{path}”. {e}")
            }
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
                .unwrap_or_else(|| Err(format!("Can't find “{path}”.")))
                .map_err(archive_error),
            Err(e) => match stat(&path) {
                // Seen from its folder, but its own permissions keep this user out (C:\PerfLogs): it
                // opens, and says so.
                Some(entry) => Ok(Resolved { dir: entry.dir, path }),
                // Its folder can't be looked into either: opened as a folder, which says why.
                None if e.kind() == io::ErrorKind::PermissionDenied => Ok(Resolved { dir: true, path }),
                None => Err(format!("Can't find “{path}”. Check the spelling and try again.")),
            },
        }
    })
    .await
}

/// Why a file couldn't be read, in words (the preview pane shows it).
pub(crate) fn file_error(e: io::Error) -> String {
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
pub fn normalize(input: &str) -> Result<String, String> {
    // Not a path on disk, and one Windows would read as a file's stream ("remote" with ":<id>").
    if crate::remote::is_remote(input.trim()) {
        return Err("That's on a remote connection, which Glint only reads".into());
    }
    let trimmed = input.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return Err("No folder given".into());
    }
    let mut text = expand_vars(trimmed);
    if (text == "~" || text.starts_with("~/") || text.starts_with("~\\"))
        && let Some(home) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))
    {
        text = format!("{}{}", home.to_string_lossy(), &text[1..]);
    }
    if cfg!(windows) {
        text = text.replace('/', "\\");
        // "C:" alone means "the current folder on C:", but people mean the drive.
        if text.len() == 2 && text.ends_with(':') {
            text.push('\\');
        }
    }
    // A shadow copy's top (versions.rs) is a root like "C:\\", its closing backslash kept.
    if crate::versions::is_shadow_root(&text) {
        return Ok(format!("{}\\", text.trim_end_matches('\\')));
    }
    let mut path = std::path::absolute(&text)
        .map_err(|e| e.to_string())?
        .to_string_lossy()
        .into_owned();
    while path.len() > 1 && path.ends_with(['\\', '/']) && !is_drive_root(&path) {
        path.pop();
    }
    if path.as_bytes().get(1) == Some(&b':') {
        path[..1].make_ascii_uppercase();
    }
    Ok(path)
}

fn is_drive_root(path: &str) -> bool {
    path.len() == 3 && path.ends_with(":\\")
}

/// Expands Windows-style %NAME% variables; unknown names are left as typed.
pub(crate) fn expand_vars(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else { break };
        match std::env::var(&after[..end]) {
            Ok(value) if end > 0 => {
                out.push_str(&rest[..start]);
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            _ => {
                out.push_str(&rest[..=start]);
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Folders first, then names in natural order ("file2" before "file10"), ignoring case like Explorer.
///
/// Every name's key goes into a buffer of its block of names, and the sort moves small records (the key's
/// first 32 bytes as four numbers, which settle nearly every comparison even among names that share a long
/// start, such as WinSxS's, and where the rest of it is), not whole entries. A big folder's keys are made
/// and sorted on several threads (WinSxS's names are full of hex digits, each run a step of the key).
/// Then each entry moves once, into its place.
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
            // natural_key lowercases ASCII itself: only other names need a lowercase copy first.
            if e.name.is_ascii() {
                natural_key_into(&e.name, &mut keys);
            } else {
                natural_key_into(&e.name.to_lowercase(), &mut keys);
            }
            let key = &keys[start..];
            let index = (block * BLOCK + i) as u32;
            items.push(Item {
                head: head(key),
                block: block as u32,
                start: start as u32,
                end: keys.len() as u32,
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
pub fn entry_for_path(path: &str, dir_hint: bool) -> Entry {
    let name = Path::new(path)
        .file_name()
        .map_or_else(|| path.to_string(), |n| n.to_string_lossy().into_owned());
    let mut entry = stat(path).unwrap_or(Entry {
        name: String::new(),
        path: None,
        dir: dir_hint,
        size: 0,
        modified: 0,
        attrs: 0,
    });
    entry.name = name;
    entry.path = Some(path.to_string());
    entry
}

#[cfg(all(windows, test))]
use win::name_of;
#[cfg(windows)]
pub use win::{has_subfolder, probe, read_dir, stat, stat_sized};
#[cfg(windows)]
pub(crate) use win::{io_error, wide};

#[cfg(windows)]
mod win {
    use super::Entry;
    use std::ffi::OsStr;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, FILETIME};
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_DIRECTORY, FIND_FIRST_EX_LARGE_FETCH, FindClose, FindExInfoBasic, FindExSearchNameMatch,
        FindFirstFileExW, FindNextFileW, GetFileAttributesExW, GetFileExInfoStandard, WIN32_FILE_ATTRIBUTE_DATA,
        WIN32_FIND_DATAW,
    };
    use windows::core::PCWSTR;

    pub fn wide(path: &Path) -> Vec<u16> {
        long_path(path).as_os_str().encode_wide().chain(Some(0)).collect()
    }

    pub fn wide_str(text: &str) -> Vec<u16> {
        OsStr::new(text).encode_wide().chain(Some(0)).collect()
    }

    /// Paths past MAX_PATH only work with the \\?\ prefix (the app isn't long-path aware).
    fn long_path(path: &Path) -> PathBuf {
        let text = path.to_string_lossy();
        if text.len() < 248 || text.starts_with(r"\\?\") {
            path.to_path_buf()
        } else if let Some(unc) = text.strip_prefix(r"\\") {
            PathBuf::from(format!(r"\\?\UNC\{unc}"))
        } else {
            PathBuf::from(format!(r"\\?\{text}"))
        }
    }

    pub fn io_error(e: windows::core::Error) -> io::Error {
        let code = e.code().0 as u32;
        if code & 0xFFFF_0000 == 0x8007_0000 {
            io::Error::from_raw_os_error((code & 0xFFFF) as i32)
        } else {
            io::Error::other(e.message())
        }
    }

    fn unix_ms(time: FILETIME) -> i64 {
        let ticks = ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64;
        if ticks == 0 {
            0
        } else {
            (ticks / 10_000) as i64 - 11_644_473_600_000
        }
    }

    fn entry(name: String, attrs: u32, size_high: u32, size_low: u32, modified: FILETIME) -> Entry {
        let dir = attrs & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
        let size = if dir {
            0
        } else {
            ((size_high as u64) << 32) | size_low as u64
        };
        Entry {
            name,
            path: None,
            dir,
            size,
            modified: unix_ms(modified),
            attrs,
        }
    }

    /// Glint's attributes for cloud files (OneDrive's, Dropbox's…), in bits Windows doesn't use: one that's
    /// synced (a placeholder, or a file in a synced folder that's on its way), and one that isn't in sync
    /// yet (changed here, or never uploaded). glint-model's `entries::attr` has them too.
    pub const CLOUD: u32 = 0x0080_0000;
    pub const CLOUD_PENDING: u32 = 0x0100_0000;

    /// What tells cloud files' states (Windows 10 1709 and later), found once: a thread's placeholder
    /// mode, and a placeholder's state from its attributes and reparse tag.
    struct Placeholders {
        set_mode: unsafe extern "system" fn(i8) -> i8,
        state: unsafe extern "system" fn(u32, u32) -> u32,
    }

    type Found = unsafe extern "system" fn() -> isize;

    // SAFETY: the two functions are looked up by their documented names in system DLLs that stay loaded for the life of
    // the process, and each is cast to its documented signature: `CHAR RtlSetThreadPlaceholderCompatibilityMode(CHAR)`
    // and `CF_PLACEHOLDER_STATE CfGetPlaceholderStateFromAttributeTag(DWORD, DWORD)`.
    static PLACEHOLDERS: std::sync::LazyLock<Option<Placeholders>> = std::sync::LazyLock::new(|| unsafe {
        use windows::Win32::System::LibraryLoader::{
            GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
        };
        use windows::core::{s, w};
        let set_mode = GetProcAddress(
            GetModuleHandleW(w!("ntdll.dll")).ok()?,
            s!("RtlSetThreadPlaceholderCompatibilityMode"),
        )?;
        let state = GetProcAddress(
            LoadLibraryExW(w!("cldapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?,
            s!("CfGetPlaceholderStateFromAttributeTag"),
        )?;
        Some(Placeholders {
            set_mode: std::mem::transmute::<Found, unsafe extern "system" fn(i8) -> i8>(set_mode),
            state: std::mem::transmute::<Found, unsafe extern "system" fn(u32, u32) -> u32>(state),
        })
    });

    /// Windows hides cloud files' placeholders from a program unless its thread asks to see them (so that
    /// they look like plain files): this thread sees them until this is dropped.
    struct Exposed(Option<i8>);

    impl Exposed {
        fn new() -> Self {
            const PHCM_EXPOSE_PLACEHOLDERS: i8 = 2;
            Exposed(
                PLACEHOLDERS
                    .as_ref()
                    // SAFETY: the pointer is `RtlSetThreadPlaceholderCompatibilityMode`, found and typed in
                    // `PLACEHOLDERS`; it takes the mode by value.
                    .map(|p| unsafe { (p.set_mode)(PHCM_EXPOSE_PLACEHOLDERS) })
                    .filter(|&before| before >= 0),
            )
        }
    }

    impl Drop for Exposed {
        fn drop(&mut self) {
            if let (Some(p), Some(before)) = (PLACEHOLDERS.as_ref(), self.0) {
                // SAFETY: the pointer is `RtlSetThreadPlaceholderCompatibilityMode`, found and typed in `PLACEHOLDERS`;
                // it takes the mode by value.
                unsafe { (p.set_mode)(before) };
            }
        }
    }

    /// A listed item's attributes as Windows shows them to everyone else: a cloud file's placeholder
    /// without its reparse point (nor offline and sparse, which only the placeholder is), with CLOUD, and
    /// CLOUD_PENDING when it isn't in sync.
    fn shown(attrs: u32, tag: u32) -> u32 {
        const REPARSE_POINT: u32 = 0x400;
        const PLACEHOLDER_ONLY: u32 = 0x1000 | REPARSE_POINT | 0x200;
        // IO_REPARSE_TAG_CLOUD, and _1 to _F in its 0xF000 bits.
        const CLOUD_TAG: u32 = 0x9000_001A;
        const IN_SYNC: u32 = 0x8;
        let Some(p) = PLACEHOLDERS
            .as_ref()
            .filter(|_| attrs & REPARSE_POINT != 0 && tag & 0xFFFF_0FFF == CLOUD_TAG)
        else {
            return attrs;
        };
        // SAFETY: the pointer is `CfGetPlaceholderStateFromAttributeTag`, found and typed in `PLACEHOLDERS`; it takes
        // two numbers and reads no memory of ours.
        let state = unsafe { (p.state)(attrs, tag) };
        let attrs = (attrs & !PLACEHOLDER_ONLY) | CLOUD;
        if state & IN_SYNC == 0 {
            attrs | CLOUD_PENDING
        } else {
            attrs
        }
    }

    /// In a synced folder (where anything is a placeholder), a file or folder that isn't one yet is on its
    /// way: pending, as File Explorer shows it. Hidden system files (desktop.ini) never sync.
    fn mark_pending(entries: &mut [Entry]) {
        const HIDDEN_SYSTEM: u32 = 0x2 | 0x4;
        if entries.iter().any(|e| e.attrs & CLOUD != 0) {
            for e in entries.iter_mut().filter(|e| e.attrs & (CLOUD | HIDDEN_SYSTEM) == 0) {
                e.attrs |= CLOUD | CLOUD_PENDING;
            }
        }
    }

    /// A name from the UTF-16 units Windows lists it in. Nearly every name is ASCII, and its units are its bytes:
    /// those are copied as they are, which makes the string `String::from_utf16_lossy` makes without decoding
    /// each unit as a character.
    pub(super) fn name_of(units: &[u16]) -> String {
        if units.iter().all(|&unit| unit < 0x80) {
            // `unit < 0x80` above, so the cast loses nothing.
            let bytes: Vec<u8> = units.iter().map(|&unit| unit as u8).collect();
            // SAFETY: every byte is below 0x80, so the bytes are valid UTF-8.
            unsafe { String::from_utf8_unchecked(bytes) }
        } else {
            String::from_utf16_lossy(units)
        }
    }

    /// FindFirstFileExW with FindExInfoBasic (no 8.3 names) and LARGE_FETCH: 20–35% faster than std::fs::read_dir.
    /// Cloud files come with their states (`shown`).
    pub fn read_dir(dir: &str) -> io::Result<Vec<Entry>> {
        let pattern = wide(&Path::new(dir).join("*"));
        let mut data = WIN32_FIND_DATAW::default();
        let exposed = Exposed::new();
        // SAFETY: `pattern` is NUL-terminated (`wide`) and outlives the call; `data` is a `WIN32_FIND_DATAW`, the
        // structure `FindExInfoBasic` fills.
        let found = unsafe {
            FindFirstFileExW(
                PCWSTR(pattern.as_ptr()),
                FindExInfoBasic,
                &mut data as *mut _ as *mut _,
                FindExSearchNameMatch,
                None,
                FIND_FIRST_EX_LARGE_FETCH,
            )
        };
        let handle = match found {
            Ok(handle) => handle,
            // Drive roots have no "." and ".." entries, so an empty one finds nothing at all.
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() && Path::new(dir).is_dir() => return Ok(Vec::new()),
            Err(e) => return Err(io_error(e)),
        };
        let mut entries = Vec::new();
        let result = loop {
            let len = data
                .cFileName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(data.cFileName.len());
            let name = name_of(&data.cFileName[..len]);
            if name != "." && name != ".." {
                entries.push(entry(
                    name,
                    shown(data.dwFileAttributes, data.dwReserved0),
                    data.nFileSizeHigh,
                    data.nFileSizeLow,
                    data.ftLastWriteTime,
                ));
            }
            // SAFETY: `handle` came from `FindFirstFileExW` above and isn't closed yet; `data` is a live local.
            if let Err(e) = unsafe { FindNextFileW(handle, &mut data) } {
                break if e.code() == ERROR_NO_MORE_FILES.to_hresult() {
                    Ok(())
                } else {
                    Err(io_error(e))
                };
            }
        };
        // SAFETY: `handle` came from `FindFirstFileExW` and is closed once, here, after the last `FindNextFileW`.
        unsafe {
            let _ = FindClose(handle);
        }
        drop(exposed);
        mark_pending(&mut entries);
        result.map(|_| entries)
    }

    /// Counts folders, files, and total bytes in `dir` without allocating filenames or cloud-state queries.
    pub fn count_dir_raw(dir: &str) -> io::Result<super::DirCounts> {
        let pattern = wide(&Path::new(dir).join("*"));
        let mut data = WIN32_FIND_DATAW::default();
        // SAFETY: `pattern` is NUL-terminated (`wide`) and outlives the call; `data` is a `WIN32_FIND_DATAW`, the
        // structure `FindExInfoBasic` fills.
        let found = unsafe {
            FindFirstFileExW(
                PCWSTR(pattern.as_ptr()),
                FindExInfoBasic,
                &mut data as *mut _ as *mut _,
                FindExSearchNameMatch,
                None,
                FIND_FIRST_EX_LARGE_FETCH,
            )
        };
        let handle = match found {
            Ok(handle) => handle,
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() && Path::new(dir).is_dir() => {
                return Ok(super::DirCounts::default());
            }
            Err(e) => return Err(io_error(e)),
        };
        let mut counts = super::DirCounts::default();
        let result = loop {
            let c0 = data.cFileName[0];
            let dot = (c0 == b'.' as u16 && data.cFileName[1] == 0)
                || (c0 == b'.' as u16 && data.cFileName[1] == b'.' as u16 && data.cFileName[2] == 0);
            if !dot {
                let is_dir = data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
                let size = if is_dir {
                    0
                } else {
                    ((data.nFileSizeHigh as u64) << 32) | data.nFileSizeLow as u64
                };
                counts.add(is_dir, size);
            }
            // SAFETY: `handle` came from `FindFirstFileExW` above and isn't closed yet; `data` is a live local.
            if let Err(e) = unsafe { FindNextFileW(handle, &mut data) } {
                break if e.code() == ERROR_NO_MORE_FILES.to_hresult() {
                    Ok(())
                } else {
                    Err(io_error(e))
                };
            }
        };
        // SAFETY: `handle` came from `FindFirstFileExW` and is closed once, here, after the last `FindNextFileW`.
        unsafe {
            let _ = FindClose(handle);
        }
        result.map(|_| counts)
    }

    /// Lists only subdirectories of `dir`, skipping UTF-16 filename allocation for all files and hidden entries.
    pub fn read_subdirs(dir: &str, hidden: bool) -> io::Result<Vec<Entry>> {
        use windows::Win32::Storage::FileSystem::FindExSearchLimitToDirectories;
        let pattern = wide(&Path::new(dir).join("*"));
        let mut data = WIN32_FIND_DATAW::default();
        // SAFETY: `pattern` is NUL-terminated (`wide`) and outlives the call; `data` is a `WIN32_FIND_DATAW`, the
        // structure `FindExInfoBasic` fills.
        let found = unsafe {
            FindFirstFileExW(
                PCWSTR(pattern.as_ptr()),
                FindExInfoBasic,
                &mut data as *mut _ as *mut _,
                FindExSearchLimitToDirectories,
                None,
                FIND_FIRST_EX_LARGE_FETCH,
            )
        };
        let handle = match found {
            Ok(handle) => handle,
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() && Path::new(dir).is_dir() => return Ok(Vec::new()),
            Err(e) => return Err(io_error(e)),
        };
        let mut entries = Vec::new();
        let result = loop {
            let attrs = data.dwFileAttributes;
            if attrs & FILE_ATTRIBUTE_DIRECTORY.0 != 0 && (hidden || attrs & 0x6 == 0) {
                let c0 = data.cFileName[0];
                let dot = (c0 == b'.' as u16 && data.cFileName[1] == 0)
                    || (c0 == b'.' as u16 && data.cFileName[1] == b'.' as u16 && data.cFileName[2] == 0);
                if !dot {
                    let len = data
                        .cFileName
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(data.cFileName.len());
                    let name = name_of(&data.cFileName[..len]);
                    entries.push(entry(name, attrs, 0, 0, data.ftLastWriteTime));
                }
            }
            // SAFETY: `handle` came from `FindFirstFileExW` above and isn't closed yet; `data` is a live local.
            if let Err(e) = unsafe { FindNextFileW(handle, &mut data) } {
                break if e.code() == ERROR_NO_MORE_FILES.to_hresult() {
                    Ok(())
                } else {
                    Err(io_error(e))
                };
            }
        };
        // SAFETY: `handle` came from `FindFirstFileExW` and is closed once, here, after the last `FindNextFileW`.
        unsafe {
            let _ = FindClose(handle);
        }
        result.map(|_| entries)
    }

    /// Whether `dir` has a folder in it (a hidden or system one only when `hidden`), from its first 512
    /// entries: None when those are all files, or it can't be listed.
    pub fn has_subfolder(dir: &str, hidden: bool) -> Option<bool> {
        use windows::Win32::Storage::FileSystem::FindExSearchLimitToDirectories;
        let pattern = wide(&Path::new(dir).join("*"));
        let mut data = WIN32_FIND_DATAW::default();
        // SAFETY: `pattern` is NUL-terminated (`wide`) and outlives the call; `data` is a `WIN32_FIND_DATAW`, the
        // structure `FindExInfoBasic` fills.
        let handle = unsafe {
            FindFirstFileExW(
                PCWSTR(pattern.as_ptr()),
                FindExInfoBasic,
                &mut data as *mut _ as *mut _,
                FindExSearchLimitToDirectories,
                None,
                FIND_FIRST_EX_LARGE_FETCH,
            )
        };
        let handle = match handle {
            Ok(handle) => handle,
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => return Some(false),
            Err(_) => return None,
        };
        let mut found = None;
        for _ in 0..512 {
            let len = data
                .cFileName
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(data.cFileName.len());
            let name = &data.cFileName[..len];
            let dot = name == [b'.' as u16] || name == [b'.' as u16, b'.' as u16];
            if !dot
                && data.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0
                && (hidden || data.dwFileAttributes & 0x6 == 0)
            {
                found = Some(true);
                break;
            }
            // SAFETY: `handle` came from `FindFirstFileExW` above and isn't closed yet; `data` is a live local.
            if unsafe { FindNextFileW(handle, &mut data) }.is_err() {
                found = Some(false);
                break;
            }
        }
        // SAFETY: `handle` came from `FindFirstFileExW` and is closed once, here, after the last `FindNextFileW`.
        unsafe {
            let _ = FindClose(handle);
        }
        found
    }

    /// Whether `read_dir` can list `dir`, from its first entry only, and why not.
    pub fn probe(dir: &str) -> io::Result<()> {
        let pattern = wide(&Path::new(dir).join("*"));
        let mut data = WIN32_FIND_DATAW::default();
        // SAFETY: `pattern` is NUL-terminated (`wide`) and outlives the call; `data` is a `WIN32_FIND_DATAW`, the
        // structure `FindExInfoBasic` fills.
        let found = unsafe {
            FindFirstFileExW(
                PCWSTR(pattern.as_ptr()),
                FindExInfoBasic,
                &mut data as *mut _ as *mut _,
                FindExSearchNameMatch,
                None,
                Default::default(),
            )
        };
        match found {
            Ok(handle) => {
                // SAFETY: `handle` was just returned by `FindFirstFileExW` and is closed once, here.
                unsafe {
                    let _ = FindClose(handle);
                }
                Ok(())
            }
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() && Path::new(dir).is_dir() => Ok(()),
            Err(e) => Err(io_error(e)),
        }
    }

    /// Metadata without opening the file (GetFileAttributesExW), so it's cheap and never triggers a cloud download.
    pub fn stat(path: &str) -> Option<Entry> {
        stat_sized(path).map(|(entry, _)| entry)
    }

    /// `stat`, and the size Windows gives the item itself: for a folder, which `stat` sizes as 0, its own
    /// entry (its index of names: none for the smallest on NTFS, 4 KB and up for the rest).
    pub fn stat_sized(path: &str) -> Option<(Entry, u64)> {
        let mut data = WIN32_FILE_ATTRIBUTE_DATA::default();
        let wide = wide(Path::new(path));
        // SAFETY: `wide` is NUL-terminated and outlives the call; `data` is a `WIN32_FILE_ATTRIBUTE_DATA`, the
        // structure `GetFileExInfoStandard` fills.
        unsafe {
            GetFileAttributesExW(
                PCWSTR(wide.as_ptr()),
                GetFileExInfoStandard,
                &mut data as *mut _ as *mut _,
            )
        }
        .ok()?;
        let size = ((data.nFileSizeHigh as u64) << 32) | data.nFileSizeLow as u64;
        Some((
            entry(
                String::new(),
                data.dwFileAttributes,
                data.nFileSizeHigh,
                data.nFileSizeLow,
                data.ftLastWriteTime,
            ),
            size,
        ))
    }
}

#[cfg(not(windows))]
pub fn has_subfolder(dir: &str, hidden: bool) -> Option<bool> {
    let entries = std::fs::read_dir(dir).ok()?;
    Some(entries.flatten().any(|e| {
        e.file_type().is_ok_and(|t| t.is_dir()) && (hidden || !e.file_name().to_string_lossy().starts_with('.'))
    }))
}

#[cfg(not(windows))]
pub fn read_dir(dir: &str) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    for item in std::fs::read_dir(dir)?.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        let meta = item.metadata().ok();
        entries.push(portable_entry(name, meta.as_ref()));
    }
    Ok(entries)
}

#[cfg(not(windows))]
pub fn probe(dir: &str) -> io::Result<()> {
    std::fs::read_dir(dir).map(|_| ())
}

#[cfg(not(windows))]
pub fn stat(path: &str) -> Option<Entry> {
    stat_sized(path).map(|(entry, _)| entry)
}

#[cfg(not(windows))]
pub fn stat_sized(path: &str) -> Option<(Entry, u64)> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    let name = Path::new(path).file_name()?.to_string_lossy().into_owned();
    Some((portable_entry(name, Some(&meta)), meta.len()))
}

#[cfg(not(windows))]
fn portable_entry(name: String, meta: Option<&std::fs::Metadata>) -> Entry {
    let modified = meta
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64);
    // Dotfiles get Windows' hidden bit, so "show hidden items" works the same everywhere.
    let attrs = if name.starts_with('.') { 0x2 } else { 0 };
    let dir = meta.is_some_and(|m| m.is_dir());
    Entry {
        name,
        path: None,
        dir,
        size: if dir { 0 } else { meta.map_or(0, |m| m.len()) },
        modified,
        attrs,
    }
}

pub struct Drive {
    /// Root path, e.g. "C:\".
    pub path: String,
    pub label: String,
    /// fixed, removable, network, cdrom, ram or unknown.
    pub kind: &'static str,
    pub fs: String,
    pub total: u64,
    pub free: u64,
}

pub async fn list_drives() -> Result<Vec<Drive>, String> {
    blocking(|| Ok(drives())).await
}

#[cfg(windows)]
pub(crate) fn drives() -> Vec<Drive> {
    use std::sync::mpsc;
    use std::time::Duration;
    use windows::Win32::Storage::FileSystem::GetLogicalDrives;

    // SAFETY: the call takes nothing and returns a bit mask.
    let mask = unsafe { GetLogicalDrives() };
    let letters: Vec<char> = (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (b'A' + i) as char)
        .collect();
    // Each drive is asked on its own thread: a sleeping network share or an empty card reader
    // can take seconds to answer, and shouldn't hold up the others.
    let (tx, rx) = mpsc::channel();
    for (index, &letter) in letters.iter().enumerate() {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send((index, drive_info(letter)));
        });
    }
    drop(tx);
    let deadline = Instant::now() + Duration::from_millis(800);
    let mut found: Vec<Option<Drive>> = letters.iter().map(|_| None).collect();
    while let Ok((index, drive)) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        found[index] = Some(drive);
    }
    let mut list: Vec<Drive> = letters
        .iter()
        .zip(found)
        .map(|(letter, drive)| {
            drive.unwrap_or_else(|| Drive {
                path: format!("{letter}:\\"),
                label: String::new(),
                kind: "unknown",
                fs: String::new(),
                total: 0,
                free: 0,
            })
        })
        .collect();
    list.extend(wsl_distros());
    list
}

/// Installed WSL Linux distributions (`\\wsl.localhost\<name>`), read directly from the registry in
/// sub-millisecond time without waking the WSL2 VM.
#[cfg(windows)]
fn wsl_distros() -> Vec<Drive> {
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegEnumKeyExW, RegOpenKeyExW,
    };
    use windows::core::{HSTRING, PWSTR};

    let lxss = r"Software\Microsoft\Windows\CurrentVersion\Lxss";
    let mut root = HKEY::default();
    // SAFETY: the key's name is a NUL-terminated `HSTRING` that lives until the call returns; `root` is a local the
    // call writes.
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(lxss), None, KEY_READ, &mut root) }.is_err() {
        return Vec::new();
    }
    let mut distros = Vec::new();
    for i in 0..64 {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        // SAFETY: `buf` is 256 units long and `len` says so; `root` was opened above and isn't closed yet.
        if unsafe { RegEnumKeyExW(root, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) }.is_err() {
            break;
        }
        let sub = String::from_utf16_lossy(&buf[..len as usize]);
        if !sub.starts_with('{') {
            continue;
        }
        if let Some(name) = crate::verbs::reg::get_string(&format!(r"{lxss}\{sub}"), "DistributionName") {
            let trimmed = name.trim();
            if !trimmed.is_empty() && !trimmed.to_ascii_lowercase().starts_with("docker-desktop") {
                distros.push(Drive {
                    path: format!(r"\\wsl.localhost\{trimmed}"),
                    label: trimmed.to_string(),
                    kind: "wsl",
                    fs: "WSL".into(),
                    total: 0,
                    free: 0,
                });
            }
        }
    }
    // SAFETY: `root` was opened above and is closed once, here, after its last use.
    let _ = unsafe { RegCloseKey(root) };
    distros.sort_by_key(|d| d.label.to_ascii_lowercase());
    distros
}

#[cfg(windows)]
fn drive_info(letter: char) -> Drive {
    use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW};
    use windows::Win32::System::Diagnostics::Debug::{SEM_FAILCRITICALERRORS, SetThreadErrorMode};
    use windows::core::{PCWSTR, PWSTR};

    let path = format!("{letter}:\\");
    let root = win::wide_str(&path);
    let mut label = [0u16; 261];
    let mut fs = [0u16; 261];
    let (mut free, mut total) = (0u64, 0u64);
    // SAFETY: `root` is NUL-terminated and outlives the calls; the two name buffers go as slices, with their lengths;
    // `free` and `total` are locals the last call writes.
    let kind = unsafe {
        // No "There is no disk in the drive" dialogs for empty card readers.
        let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, None);
        let kind = match GetDriveTypeW(PCWSTR(root.as_ptr())) {
            2 => "removable",
            3 => "fixed",
            4 => "network",
            5 => "cdrom",
            6 => "ram",
            _ => "unknown",
        };
        let _ = GetVolumeInformationW(PCWSTR(root.as_ptr()), Some(&mut label), None, None, None, Some(&mut fs));
        let _ = GetDiskFreeSpaceExW(
            PCWSTR(root.as_ptr()),
            Some(&mut free as *mut u64),
            Some(&mut total as *mut u64),
            None,
        );
        kind
    };
    let text = |buf: &[u16]| String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())]);
    let mut label = text(&label);
    if kind == "network" && label.is_empty() {
        // Mapped drives are best known by their share, e.g. \\server\projects.
        let local = win::wide_str(&format!("{letter}:"));
        let mut remote = [0u16; 512];
        let mut len = remote.len() as u32;
        // SAFETY: `local` is NUL-terminated and outlives the call; `remote` is 512 units long and `len` says so.
        if unsafe { WNetGetConnectionW(PCWSTR(local.as_ptr()), Some(PWSTR(remote.as_mut_ptr())), &mut len) }.is_ok() {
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

#[cfg(not(windows))]
fn drives() -> Vec<Drive> {
    vec![Drive {
        path: "/".into(),
        label: "Root".into(),
        kind: "fixed",
        fs: String::new(),
        total: 0,
        free: 0,
    }]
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

/// The start of a file as text for the preview pane: in its own encoding (detected, or `encoding` when
/// one's chosen), and binary files are detected, not decoded.
pub async fn read_text_preview(
    path: String,
    max_bytes: usize,
    encoding: Option<String>,
) -> Result<TextPreview, String> {
    // A remote's file: its first bytes, asked for as a range.
    if crate::remote::is_remote(&path) {
        let (bytes, truncated) = crate::remote::read_prefix(&path, max_bytes.clamp(1024, 4 << 20)).await?;
        return Ok(decode_text_as(&bytes, truncated, encoding.as_deref()));
    }
    blocking(move || {
        let limit = max_bytes.clamp(1024, 4 << 20);
        if let Some(read) = crate::archive::read_prefix(&path, limit) {
            let (bytes, truncated) = read?;
            return Ok(decode_text_as(&bytes, truncated, encoding.as_deref()));
        }
        let file = std::fs::File::open(&path).map_err(file_error)?;
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(file_error)?;
        let truncated = bytes.len() > limit;
        bytes.truncate(limit);
        Ok(decode_text_as(&bytes, truncated, encoding.as_deref()))
    })
    .await
}

#[cfg(test)]
pub fn decode_text(bytes: &[u8], truncated: bool) -> TextPreview {
    decode_text_as(bytes, truncated, None)
}

/// [`decode_text`], read as `encoding` when one's given (and known).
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
pub async fn create_entry(parent: String, name: String, dir: bool) -> Result<String, String> {
    blocking(move || create_numbered(&parent, &name, dir)).await
}

/// What [`create_entry`] does, for Compress (a zip) and Extract here (a folder) too.
pub fn create_numbered(parent: &str, name: &str, dir: bool) -> Result<String, String> {
    if name.is_empty() || name.contains(['\\', '/', ':']) || name == "." || name == ".." {
        return Err("That name isn't allowed".into());
    }
    if crate::archive::is_read_only(parent) {
        return Err(READ_ONLY.into());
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
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Couldn't find a free name".into())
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

/// Moves `from` into `parent` as `name`, or as "name (2)" and on when that's taken: nothing's replaced.
pub fn move_numbered(from: &Path, parent: &Path, name: &str, dir: bool) -> Result<PathBuf, String> {
    for n in 1..10_000 {
        let to = parent.join(numbered(name, dir, n));
        match crate::batch_rename::move_no_replace(from, &to) {
            Ok(()) => return Ok(to),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(file_error(e)),
        }
    }
    Err("Couldn't find a free name".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        let mut entries: Vec<Entry> = list
            .iter()
            .map(|n| Entry {
                name: n.trim_end_matches('/').into(),
                path: None,
                dir: n.ends_with('/'),
                size: 0,
                modified: 0,
                attrs: 0,
            })
            .collect();
        sort_entries(&mut entries);
        entries.into_iter().map(|e| e.name).collect()
    }

    #[cfg(windows)]
    #[test]
    fn names_from_units_are_the_lossy_ones() {
        let samples = [
            "",
            "a",
            "Report_2026.PDF",
            ".gitignore",
            "a b (2).txt",
            "é",
            "日本語.txt",
            "\u{1F600} x",
            "mixed é ascii",
        ];
        for sample in samples {
            let units: Vec<u16> = sample.encode_utf16().collect();
            assert_eq!(name_of(&units), String::from_utf16_lossy(&units), "{sample:?}");
        }
        // An unpaired surrogate (Windows allows one in a name) turns into the replacement character either way.
        let lone = [b'a' as u16, 0xD800, b'b' as u16];
        assert_eq!(name_of(&lone), "a\u{FFFD}b");
    }

    /// What reading a name costs, as it was and as it is, over 100,000 ASCII names. Prints the numbers.
    #[cfg(windows)]
    #[test]
    fn names_from_units_cost_little() {
        let names: Vec<Vec<u16>> = (0..100_000)
            .map(|i| format!("IMG_{i:06}_holiday.JPG").encode_utf16().collect())
            .collect();
        let time = |convert: &dyn Fn(&[u16]) -> String| {
            let mut best = f64::MAX;
            for _ in 0..9 {
                let started = Instant::now();
                let total: usize = names.iter().map(|units| convert(units).len()).sum();
                std::hint::black_box(total);
                best = best.min(ms_since(started));
            }
            best
        };
        let lossy = time(&|units| String::from_utf16_lossy(units));
        let fast = time(&|units| name_of(units));
        println!("100,000 names: String::from_utf16_lossy {lossy:.2} ms, name_of {fast:.2} ms");
    }

    /// Reading folders for real (FOLDERS=a;b), and a made-up one of 100,000 files when MAKE=1. Prints the best of 9.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn read_dir_speed_on_real_folders() {
        let mut folders: Vec<String> = std::env::var("FOLDERS")
            .unwrap_or_default()
            .split(';')
            .filter(|f| !f.is_empty())
            .map(String::from)
            .collect();
        let made = std::env::temp_dir().join(format!("glint-100k-{}", std::process::id()));
        if std::env::var("MAKE").is_ok() {
            std::fs::create_dir_all(&made).unwrap();
            let started = Instant::now();
            for i in 0..100_000 {
                std::fs::File::create(made.join(format!("IMG_{i:06}_holiday.JPG"))).unwrap();
            }
            println!("made 100,000 files in {:.1} s", started.elapsed().as_secs_f64());
            folders.push(made.to_string_lossy().into_owned());
        }
        for folder in &folders {
            let mut best = f64::MAX;
            let mut count = 0;
            for run in 0..9 {
                let started = Instant::now();
                count = read_dir(folder).unwrap().len();
                let took = ms_since(started);
                if run == 0 {
                    println!("{folder}: first read {took:.1} ms");
                }
                best = best.min(took);
            }
            println!("{folder} ({count} items): best of 9 {best:.1} ms");
        }
        if made.exists() {
            let _ = std::fs::remove_dir_all(&made);
        }
    }

    #[test]
    fn a_folder_on_disk_is_counted_and_anything_else_is_left_to_its_listing() {
        let dir = std::env::temp_dir().join(format!("glint-count-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join("a.txt"), "12345").unwrap();
        std::fs::write(dir.join("b.bin"), vec![0u8; 100]).unwrap();
        let counted = crate::host::async_runtime::block_on(count_dir(dir.to_string_lossy().into_owned())).unwrap();
        assert_eq!(
            counted,
            Some(DirCounts {
                folders: 2,
                files: 2,
                bytes: 105
            })
        );
        let missing = dir.join("nope").to_string_lossy().into_owned();
        assert_eq!(crate::host::async_runtime::block_on(count_dir(missing)).unwrap(), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sorts_folders_first_in_natural_order() {
        assert_eq!(
            names(&["file10.txt", "File2.txt", "b/", "file1.txt", "A/", "file02.txt", "zeta"]),
            ["A", "b", "file1.txt", "File2.txt", "file02.txt", "file10.txt", "zeta"]
        );
    }

    /// The sort as it was: whole entries moved, each with its own key.
    fn sort_by_whole_keys(entries: &mut Vec<Entry>) {
        let key = |name: &str| {
            if name.is_ascii() {
                natural_key(name)
            } else {
                natural_key(&name.to_lowercase())
            }
        };
        let mut keyed: Vec<(Vec<u8>, Entry)> = entries.drain(..).map(|e| (key(&e.name), e)).collect();
        keyed.sort_unstable_by(|(ka, a), (kb, b)| {
            b.dir
                .cmp(&a.dir)
                .then_with(|| ka.cmp(kb))
                .then_with(|| a.name.cmp(&b.name))
        });
        entries.extend(keyed.into_iter().map(|(_, e)| e));
    }

    fn entry(name: String, dir: bool) -> Entry {
        Entry {
            name,
            path: None,
            dir,
            size: 0,
            modified: 0,
            attrs: 0,
        }
    }

    /// Small and big (several threads) lists of names that differ only late, by digits, case or
    /// accents, sort exactly as before.
    #[test]
    fn sorts_as_the_whole_key_sort_did() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let parts = [
            "amd64_microsoft-windows-",
            "file",
            "File",
            "IMG_",
            "é",
            "z",
            "0",
            "007",
            "10",
            "9",
            ".",
            " ",
            "-",
            "a",
            "ß",
            "日本",
        ];
        for count in [0, 1, 7, 500, 25_000] {
            let names: Vec<Entry> = (0..count)
                .map(|_| {
                    let name: String = (0..1 + next() % 6)
                        .map(|_| parts[(next() % parts.len() as u64) as usize])
                        .collect();
                    entry(name, next() % 5 == 0)
                })
                .collect();
            let (mut new, mut old) = (names.clone(), names);
            sort_entries(&mut new);
            sort_by_whole_keys(&mut old);
            let names = |list: &[Entry]| list.iter().map(|e| (e.dir, e.name.clone())).collect::<Vec<_>>();
            assert_eq!(names(&new), names(&old), "{count} names");
        }
    }

    /// The sort's time on real folders (FOLDERS=a;b), as it was and as it is.
    #[test]
    #[ignore]
    fn sort_speed_on_real_folders() {
        for folder in std::env::var("FOLDERS").expect("FOLDERS").split(';') {
            let entries = read_dir(folder).unwrap();
            let time = |sort: &dyn Fn(&mut Vec<Entry>)| {
                let mut best = f64::MAX;
                for _ in 0..7 {
                    let mut copy = entries.clone();
                    let started = Instant::now();
                    sort(&mut copy);
                    best = best.min(ms_since(started));
                }
                best
            };
            let keys = time(&|list: &mut Vec<Entry>| {
                let mut buffer = Vec::new();
                for e in list.iter() {
                    natural_key_into(&e.name, &mut buffer);
                }
                std::hint::black_box(&buffer);
            });
            let moves = time(&|list: &mut Vec<Entry>| {
                let mut slots: Vec<Option<Entry>> = list.drain(..).map(Some).collect();
                list.extend(slots.iter_mut().rev().filter_map(Option::take));
            });
            println!(
                "{folder} ({} items): as it was {:.2} ms, now {:.2} ms (keys {keys:.2} ms, moving entries {moves:.2} ms)",
                entries.len(),
                time(&sort_by_whole_keys),
                time(&sort_entries)
            );
        }
    }

    #[test]
    fn compares_digit_runs_as_numbers() {
        assert_eq!(natural_cmp("img9", "img10"), Ordering::Less);
        assert_eq!(natural_cmp("v1.10", "v1.9"), Ordering::Greater);
        assert_eq!(natural_cmp("a", "a1"), Ordering::Less);
        assert_eq!(
            natural_cmp("99999999999999999999999", "100000000000000000000000"),
            Ordering::Less
        );
        assert_eq!(natural_cmp("é", "z"), Ordering::Greater);
    }

    #[test]
    fn sort_keys_order_like_natural_cmp() {
        let samples = [
            "", "a", "a1", "a01", "a1b", "a12", "a2", "a/", "a:", "a 1", "a-1", "a.1", "a_1", "file9", "file10",
            "file010", "v1.9", "v1.10", "0", "00", "000x", "9", "10", "1a", "x99y", "x100y", "é", "z", "~", "ab",
            "a1.txt", "a1-copy",
        ];
        for a in samples {
            for b in samples {
                assert_eq!(natural_key(a).cmp(&natural_key(b)), natural_cmp(a, b), "{a:?} vs {b:?}");
            }
        }
    }

    #[test]
    fn expands_variables() {
        // SAFETY: sound on Windows, the one system this builds for: it keeps the environment behind its own lock, so a
        // test on another thread may read it meanwhile.
        unsafe { std::env::set_var("SHADUI_TEST_VAR", "X") };
        assert_eq!(expand_vars("%SHADUI_TEST_VAR%\\a"), "X\\a");
        assert_eq!(expand_vars("%NOPE_NOT_SET%\\a%"), "%NOPE_NOT_SET%\\a%");
        assert_eq!(expand_vars("100% done"), "100% done");
    }

    #[cfg(windows)]
    #[test]
    fn normalizes_paths() {
        assert_eq!(normalize("c:").unwrap(), "C:\\");
        assert_eq!(normalize(" \"C:/Windows/\" ").unwrap(), "C:\\Windows");
        assert_eq!(normalize("C:\\Windows\\System32\\..").unwrap(), "C:\\Windows");
        assert_eq!(normalize("C:\\").unwrap(), "C:\\");
        assert!(normalize("  ").is_err());
        let shadow = r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy3\";
        assert_eq!(normalize(shadow).unwrap(), shadow);
        assert_eq!(normalize(shadow.trim_end_matches('\\')).unwrap(), shadow);
        assert_eq!(
            normalize(&format!("{shadow}Users\\")).unwrap(),
            format!("{shadow}Users")
        );
    }

    #[test]
    fn knows_a_server_from_its_shares() {
        assert_eq!(server_of(r"\\nas"), Some("nas"));
        assert_eq!(server_of(r"\\nas\"), Some("nas"));
        for not in [
            r"\\nas\media",
            r"\\nas\media\films",
            r"\\?\C:\Windows",
            r"\\.\pipe",
            r"\\",
            r"C:\",
            "remote:x",
        ] {
            assert_eq!(server_of(not), None, "{not}");
        }
        // This PC's own shares (where its Server service runs): folders, the administrative ones hidden.
        if let Ok(shares) = shares("localhost") {
            assert!(
                shares
                    .iter()
                    .all(|s| s.dir && (s.attrs & 0x2 != 0) == s.name.ends_with('$')),
                "{:?}",
                shares.iter().map(|s| &s.name).collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn decodes_text_previews() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFhi", false).text, "hi");
        assert_eq!(decode_text(b"\xFF\xFEh\0i\0", false).text, "hi");
        assert!(decode_text(b"MZ\0\0\x03", false).binary);
    }

    #[test]
    fn lists_subfolders_for_the_tree() {
        let dir = std::env::temp_dir().join(format!("glint-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("b").join("inner")).unwrap();
        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::create_dir_all(dir.join("10")).unwrap();
        std::fs::create_dir_all(dir.join("9")).unwrap();
        std::fs::write(dir.join("file.txt"), "x").unwrap();
        std::fs::write(dir.join("a").join("only a file.txt"), "x").unwrap();
        let listed =
            crate::host::async_runtime::block_on(list_subfolders(dir.to_string_lossy().into_owned(), false)).unwrap();
        let names: Vec<(&str, Option<bool>)> = listed.iter().map(|s| (s.name.as_str(), s.children)).collect();
        assert_eq!(
            names,
            [
                ("9", Some(false)),
                ("10", Some(false)),
                ("a", Some(false)),
                ("b", Some(true))
            ]
        );
        assert_eq!(has_subfolder(&dir.join("missing").to_string_lossy(), false), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lists_and_stats_a_folder() {
        let dir = std::env::temp_dir().join(format!("shadui-fsx-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), b"hello").unwrap();
        let mut entries = read_dir(dir.to_str().unwrap()).unwrap();
        sort_entries(&mut entries);
        assert_eq!(
            entries
                .iter()
                .map(|e| (e.name.as_str(), e.dir, e.size))
                .collect::<Vec<_>>(),
            [("sub", true, 0), ("a.txt", false, 5)]
        );
        assert!(entries[1].modified > 1_600_000_000_000);
        let file = entry_for_path(dir.join("a.txt").to_str().unwrap(), false);
        assert_eq!((file.name.as_str(), file.size, file.dir), ("a.txt", 5, false));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_is_handed_over_as_it_was_read() {
        let dir = std::env::temp_dir().join(format!("glint-listing-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("b.txt"), b"hello").unwrap();
        std::fs::write(dir.join("a10.txt"), b"x").unwrap();
        std::fs::write(dir.join("a2.txt"), b"xy").unwrap();
        let path = dir.to_str().unwrap().to_string();
        let Ok(Listing::Folder {
            path: listed,
            entries,
            from_index,
            remote,
            archive,
            ..
        }) = read_listing(path.clone())
        else {
            panic!("a folder on disk comes as its entries");
        };
        assert_eq!(listed, normalize(&path).unwrap());
        assert!(!from_index && !remote && archive.is_none());
        // Sorted as the list shows them: folders first, then natural order.
        assert_eq!(
            entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(),
            ["sub", "a2.txt", "a10.txt", "b.txt"]
        );
        // A folder that isn't there is an error that says so.
        let missing = read_listing(dir.join("missing").to_string_lossy().into_owned());
        assert!(matches!(missing, Err(ref e) if e.kind == "other" && !e.message.is_empty()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
