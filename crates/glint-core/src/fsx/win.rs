use super::{DirCounts, Entry};
use glint_model::entries::OnDisk;
use glint_model::entries::attr::{CLOUD, CLOUD_PENDING, DIRECTORY, HIDDEN, LINK, OFFLINE, REPARSE_POINT, SYSTEM};
use glint_win::files::{self, ExposedPlaceholders, Found, Scan, SizedScan, Wanted};
use std::ffi::OsString;
use std::io;
use std::path::Path;

/// An entry with these attributes, size and last write. A folder is sized 0.
fn entry(name: OsString, attrs: u32, size: u64, modified: u64) -> Entry {
    let dir = attrs & DIRECTORY != 0;
    Entry {
        name,
        path: None,
        dir,
        size: if dir { 0 } else { size },
        modified: glint_win::time::unix_ms(modified).unwrap_or(0),
        attrs,
        on_disk: OnDisk::UNKNOWN,
    }
}

/// A listed item's attributes as Windows shows them to everyone else: a cloud file's placeholder
/// without its reparse point (nor offline and sparse, which only the placeholder is), with CLOUD, and
/// `CLOUD_PENDING` when it isn't in sync. A symbolic link and a junction have LINK.
fn shown(attrs: u32, tag: u32) -> u32 {
    const SPARSE_FILE: u32 = 0x200;
    // IO_REPARSE_TAG_MOUNT_POINT, which a junction has, and IO_REPARSE_TAG_SYMLINK.
    const LINKS: [u32; 2] = [0xA000_0003, 0xA000_000C];
    let Some(state) = files::placeholder_state(attrs, tag) else {
        let is_link = attrs & REPARSE_POINT != 0 && LINKS.contains(&tag);
        return if is_link { attrs | LINK } else { attrs };
    };
    let attrs = (attrs & !(OFFLINE | REPARSE_POINT | SPARSE_FILE)) | CLOUD;
    if state.in_sync() { attrs } else { attrs | CLOUD_PENDING }
}

/// In a synced folder (where anything is a placeholder), a file or folder that isn't one yet is on its
/// way: pending, as File Explorer shows it. Hidden system files (desktop.ini) and links never sync.
fn mark_pending(entries: &mut [Entry]) {
    if entries.iter().any(|e| e.attrs & CLOUD != 0) {
        for e in entries
            .iter_mut()
            .filter(|e| e.attrs & (CLOUD | HIDDEN | SYSTEM | LINK) == 0)
        {
            e.attrs |= CLOUD | CLOUD_PENDING;
        }
    }
}

/// Whether `found` is a folder the listing shows: a hidden or system one only when `hidden`.
fn shown_folder(found: Found<'_>, hidden: bool) -> bool {
    !found.is_dot() && found.is_folder() && (hidden || found.attributes() & (HIDDEN | SYSTEM) == 0)
}

/// A scan of `dir`, or `None` for a folder with no entries at all: a drive root has no "." and "..", so an empty one
/// finds nothing.
///
/// # Errors
///
/// When `dir` can't be opened or listed.
fn scan(dir: &Path, wanted: Wanted) -> io::Result<Option<Scan>> {
    match Scan::open(dir, wanted) {
        Ok(scan) => Ok(Some(scan)),
        Err(e) if Scan::found_nothing(&e) && dir.is_dir() => Ok(None),
        Err(e) => Err(e),
    }
}

/// `FindFirstFileExW` with `FindExInfoBasic` (no 8.3 names) and `LARGE_FETCH`: 20–35% faster than `std::fs::read_dir`.
/// Cloud files come with their states (`shown`).
///
/// # Errors
///
/// When `dir` can't be opened or listed.
pub fn read_dir(dir: &Path) -> io::Result<Vec<Entry>> {
    read_some(dir, usize::MAX)
}

/// The first `most` items of `dir`, in the order its file system gives them (NTFS: by name), as [`read_dir`] gives all
/// of them: for a look into a folder that may hold a hundred thousand.
///
/// # Errors
///
/// When `dir` can't be opened or listed.
pub fn read_some(dir: &Path, most: usize) -> io::Result<Vec<Entry>> {
    let exposed = ExposedPlaceholders::on_this_thread();
    let Some(mut scan) = scan(dir, Wanted::All)? else {
        return Ok(Vec::new());
    };
    let mut entries = Vec::new();
    while entries.len() < most
        && let Some(found) = scan.next_entry()
    {
        let found = found?;
        if !found.is_dot() {
            let attrs = shown(found.attributes(), found.reparse_tag());
            entries.push(entry(found.name(), attrs, found.size(), found.modified()));
        }
    }
    drop(scan);
    drop(exposed);
    mark_pending(&mut entries);
    Ok(entries)
}

/// [`read_dir`], with what each file takes up on the disk where Windows says it, which takes as long.
///
/// # Errors
///
/// As [`read_dir`].
pub(super) fn read_dir_sized(dir: &Path) -> io::Result<Vec<Entry>> {
    // Whatever keeps this listing from it, the other one lists the folder, or says why nothing does.
    sized(dir).or_else(|_| read_dir(dir))
}

/// The items of `dir` with what they take up on the disk.
///
/// # Errors
///
/// When Windows can't list `dir` this way.
fn sized(dir: &Path) -> io::Result<Vec<Entry>> {
    let exposed = ExposedPlaceholders::on_this_thread();
    let mut scan = SizedScan::open(dir)?;
    let mut entries = Vec::new();
    while let Some(found) = scan.next_entry() {
        let found = found?;
        if !found.is_dot() {
            let attrs = shown(found.attributes(), found.reparse_tag());
            entries.push(Entry {
                on_disk: if found.is_folder() {
                    OnDisk::UNKNOWN
                } else {
                    OnDisk::of(found.on_disk())
                },
                ..entry(found.name(), attrs, found.size(), found.modified())
            });
        }
    }
    drop(exposed);
    mark_pending(&mut entries);
    Ok(entries)
}

/// Counts folders, files, and total bytes in `dir` without allocating filenames or cloud-state queries.
///
/// # Errors
///
/// When `dir` can't be opened or listed.
pub(super) fn count_dir_raw(dir: &Path) -> io::Result<DirCounts> {
    let mut counts = DirCounts::default();
    let Some(mut scan) = scan(dir, Wanted::All)? else {
        return Ok(counts);
    };
    while let Some(found) = scan.next_entry() {
        let found = found?;
        if !found.is_dot() {
            counts.add(found.is_folder(), found.size());
        }
    }
    Ok(counts)
}

/// Lists only subdirectories of `dir`, skipping UTF-16 filename allocation for all files and hidden entries.
///
/// # Errors
///
/// When `dir` can't be opened or listed.
pub(super) fn read_subdirs(dir: &Path, hidden: bool) -> io::Result<Vec<Entry>> {
    let mut entries = Vec::new();
    let Some(mut scan) = scan(dir, Wanted::Folders)? else {
        return Ok(entries);
    };
    while let Some(found) = scan.next_entry() {
        let found = found?;
        if shown_folder(found, hidden) {
            entries.push(entry(found.name(), found.attributes(), 0, found.modified()));
        }
    }
    Ok(entries)
}

/// Whether `dir` has a folder in it (a hidden or system one only when `hidden`), from its first 512
/// entries: None when those are all files, or it can't be listed.
#[must_use]
pub fn has_subfolder(dir: &Path, hidden: bool) -> Option<bool> {
    let mut scan = match Scan::open(dir, Wanted::Folders) {
        Ok(scan) => scan,
        Err(e) if Scan::found_nothing(&e) => return Some(false),
        Err(_) => return None,
    };
    for _ in 0..512 {
        match scan.next_entry() {
            Some(Ok(found)) if shown_folder(found, hidden) => return Some(true),
            Some(Ok(_)) => {}
            // No more entries, or one that can't be read.
            Some(Err(_)) | None => return Some(false),
        }
    }
    // No folder among the first 512 entries: one that ends there has none, and a longer one isn't looked through.
    match scan.next_entry() {
        Some(Ok(_)) => None,
        Some(Err(_)) | None => Some(false),
    }
}

/// Whether `read_dir` can list `dir`, from its first entry only, and why not.
///
/// # Errors
///
/// When `dir` can't be opened or its first entry can't be read.
pub fn probe(dir: &Path) -> io::Result<()> {
    match Scan::first(dir) {
        Err(e) if Scan::found_nothing(&e) && dir.is_dir() => Ok(()),
        probed => probed,
    }
}

/// Metadata without opening the file (`GetFileAttributesExW`), so it's cheap and never triggers a cloud download.
#[must_use]
pub fn stat(path: &Path) -> Option<Entry> {
    stat_sized(path).map(|(entry, _)| entry)
}

/// `stat`, and the size Windows gives the item itself: for a folder, which `stat` sizes as 0, its own
/// entry (its index of names: none for the smallest on NTFS, 4 KB and up for the rest).
#[must_use]
pub fn stat_sized(path: &Path) -> Option<(Entry, u64)> {
    let found = files::metadata(path).ok()?;
    Some((
        entry(OsString::new(), found.attributes, found.size, found.modified),
        found.size,
    ))
}

/// What tells an item from another one that has its name by now, and a file from itself before it was written to. A
/// rename, a move and a stay in the Recycle Bin leave it as it is, and so does a change of its marks; only a folder that
/// goes to another drive is made anew there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fingerprint {
    /// Of a file.
    File {
        /// Its size in bytes.
        size: u64,
        /// When it was last written, in 100 ns ticks since 1601.
        written: u64,
    },
    /// Of a folder.
    Folder {
        /// When it was made, in the same ticks. Its last write changes with every item that comes or goes in it.
        made: u64,
    },
}

/// The [`Fingerprint`] of what is at `path`, without opening it. `None` when nothing is, or Windows won't say.
#[must_use]
pub fn fingerprint(path: &Path) -> Option<Fingerprint> {
    let found = files::metadata(path).ok()?;
    Some(if found.attributes & DIRECTORY == 0 {
        Fingerprint::File {
            size: found.size,
            written: found.modified,
        }
    } else {
        Fingerprint::Folder { made: found.created }
    })
}
