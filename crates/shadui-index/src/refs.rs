//! ReFS volumes, including Dev Drives, which have no MFT to read. The first read walks every folder on several
//! threads, listing each in one call with what the index keeps: names, sizes, dates, attributes and 128-bit file
//! ids (`FileIdExtdDirectoryInfo`). After that the change journal keeps the index current, as on NTFS. Its
//! records (`USN_RECORD_V3`, with 128-bit ids) are translated into the form the index reads. Each id gets a
//! record number of the index's own, saved next to the snapshot so the two always agree.
//!
//! A file read after a change gets its size and date from the file itself, opened by its id. Its name and
//! folder come from the journal's latest record of it, or from the file system's own record when the journal
//! named none or named a hard link that no longer leads to it.

#![forbid(unsafe_code)]
#![deny(clippy::indexing_slicing)]

use crate::le;
use crate::num;
use crate::tree::{Builder, FIRST_USER_RECORD, ROOT, ROOT_SEQ, RecordState, Tree, make_ref};
use crate::win::{self, AlignedBuf, Handle, SyncHandle, os_error};
use crate::wtf8::Wtf8Buf;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{self, IntoInnerError, Read, Write};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, PoisonError, mpsc};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES,
    FileIdExtdDirectoryInfo, FileIdExtdDirectoryRestartInfo, FileIdInfo, SYNCHRONIZE,
};
use windows::Win32::System::Ioctl::READ_FILE_USN_DATA;

const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// A two-way map between 128-bit file ids and record numbers in the index.
#[derive(Default)]
pub struct Ids {
    numbers: HashMap<u128, u32>,
    /// Ids by record number minus `FIRST_USER_RECORD`. The root's id is kept separately.
    by_record: Vec<u128>,
    root: u128,
    /// The latest name and folder (record number) the journal gave each record, for rereading it.
    names: HashMap<u32, (u32, Wtf8Buf)>,
    /// The records whose latest name came with a hard link change: it names the link given, or the one taken away,
    /// so it is kept only while it still leads to the file.
    linked: HashSet<u32>,
}

impl Ids {
    pub(crate) fn with_root(root: u128) -> Ids {
        Ids {
            root,
            ..Default::default()
        }
    }

    /// The record number for `id`, assigned if it has none yet.
    pub fn number(&mut self, id: u128) -> u32 {
        if id == self.root {
            return ROOT;
        }
        if let Some(&n) = self.numbers.get(&id) {
            return n;
        }
        let n = FIRST_USER_RECORD + num::index_u32(self.by_record.len());
        self.by_record.push(id);
        self.numbers.insert(id, n);
        n
    }

    fn id(&self, number: u32) -> Option<u128> {
        if number == ROOT {
            return Some(self.root);
        }
        self.by_record
            .get(number.checked_sub(FIRST_USER_RECORD)? as usize)
            .copied()
    }

    /// How a log names record `number`: by its 128-bit file id as `fsutil file queryfileid` prints it, as the record
    /// numbers are the index's own; by the number when it has no id.
    pub(crate) fn label(&self, number: u32) -> String {
        match self.id(number) {
            Some(id) => format!("file id {id:#034x}"),
            None => format!("record {number}"),
        }
    }

    fn reference(&mut self, id: u128) -> u64 {
        let n = self.number(id);
        make_ref(n, if n == ROOT { ROOT_SEQ } else { 1 })
    }

    /// Saved next to the snapshot: the root's id, then every record's, by number.
    ///
    /// # Errors
    ///
    /// Any error from writing the file, or from syncing and renaming it.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let tmp = path.with_extension("ids.tmp");
        let mut out = io::BufWriter::new(fs::File::create(&tmp)?);
        out.write_all(b"GLINTIDS")?;
        out.write_all(&(self.by_record.len() as u64).to_le_bytes())?;
        out.write_all(&self.root.to_le_bytes())?;
        for id in &self.by_record {
            out.write_all(&id.to_le_bytes())?;
        }
        out.into_inner().map_err(IntoInnerError::into_error)?.sync_all()?;
        fs::rename(tmp, path)
    }

    /// Reads the ids `save` wrote.
    ///
    /// # Errors
    ///
    /// Any error from reading `path`, and `InvalidData` when it isn't a file of record ids.
    pub fn load(path: &Path) -> io::Result<Ids> {
        let mut bytes = Vec::new();
        fs::File::open(path)?.read_to_end(&mut bytes)?;
        Ids::decode(&bytes).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not a file of record ids"))
    }

    /// Decodes what `save` wrote. `None` for anything else, including a count the bytes can't hold.
    pub(crate) fn decode(bytes: &[u8]) -> Option<Ids> {
        if bytes.get(..8) != Some(b"GLINTIDS") {
            return None;
        }
        let count = usize::try_from(le::u64_at(bytes, 8)?).ok()?;
        if count.checked_mul(16).and_then(|ids| ids.checked_add(32)) != Some(bytes.len()) {
            return None;
        }
        let mut ids = Ids::with_root(le::u128_at(bytes, 16)?);
        for chunk in bytes.get(32..)?.as_chunks::<16>().0 {
            ids.number(u128::from_le_bytes(*chunk));
        }
        Some(ids)
    }
}

/// The 128-bit id of an open folder.
///
/// # Errors
///
/// When Windows can't give the folder's file id, or its answer is too short to hold one.
fn id_of(folder: &Handle) -> io::Result<u128> {
    let mut info = AlignedBuf::new(size_of::<FILE_ID_INFO>());
    win::file_information(folder, FileIdInfo, &mut info).map_err(os_error)?;
    // `FILE_ID_INFO` holds the volume's serial number, in 8 bytes, and then the id.
    le::u128_at(&info, 8).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

/// Opens the folder `path` for listing, by name. A junction or link at the end of `path` is opened as itself,
/// never as its target. The walk runs as SYSTEM and a user's link can point anywhere, including a network share.
/// A link higher up in `path` is still followed, so the walk uses this only for the drive's root and
/// `open_dir_by_id` for every other folder.
///
/// # Errors
///
/// Any error from opening it, such as a folder that isn't there.
fn open_dir(path: &str) -> io::Result<Handle> {
    fs::OpenOptions::new()
        .access_mode((FILE_LIST_DIRECTORY | SYNCHRONIZE).0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(path)
        .map(Handle::from)
}

/// Opens the folder with id `id` for listing, on the volume of `volume`. The walk uses this for every folder
/// except the root. The id came from the listing of the folder above, so a folder renamed or replaced by a
/// junction since then is not followed.
///
/// # Errors
///
/// Any error from opening it, such as a folder that is gone.
fn open_dir_by_id(volume: &Handle, id: u128) -> io::Result<Handle> {
    win::open_by_id(volume, id, (FILE_LIST_DIRECTORY | SYNCHRONIZE).0)
        .map(Handle::from)
        .map_err(os_error)
}

/// One entry of a folder, as the walk finds it.
pub(crate) struct Found {
    parent: u128,
    id: u128,
    name: Wtf8Buf,
    attrs: u32,
    size: u64,
    modified: i64,
}

/// Lists the folder with id `id` on the volume of `volume`. The ids of its subfolders go to `subfolders`.
///
/// # Errors
///
/// Any error from opening the folder or reading its entries, other than that there are no more.
fn list(volume: &Handle, id: u128, out: &mut Vec<Found>, subfolders: &mut Vec<u128>) -> io::Result<()> {
    list_open(&open_dir_by_id(volume, id)?, id, out, subfolders)
}

/// Lists `folder`, an open folder whose id is `id`. The ids of its subfolders go to `subfolders`.
///
/// # Errors
///
/// Any error from reading its entries, other than that there are no more (or, when it lists none at all, from reading
/// its id).
fn list_open(folder: &Handle, id: u128, out: &mut Vec<Found>, subfolders: &mut Vec<u128>) -> io::Result<()> {
    let mut buf = AlignedBuf::new(64 << 10);
    let mut class = FileIdExtdDirectoryRestartInfo;
    loop {
        match win::file_information(folder, class, &mut buf) {
            Ok(()) => entries(&buf, id, out, subfolders),
            Err(e) if e.code() == ERROR_NO_MORE_FILES.to_hresult() => return Ok(()),
            // No entries from the start: an empty drive's root, which has no "." and ".." either. A device that has
            // gone answers with the same error, but then the folder's id can't be read either.
            Err(e) if class == FileIdExtdDirectoryRestartInfo && e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => {
                return id_of(folder).map(|_| ());
            }
            Err(e) => return Err(os_error(e)),
        }
        class = FileIdExtdDirectoryInfo;
    }
}

/// Where an entry's name starts (`FILE_ID_EXTD_DIR_INFO`: the next entry's offset, dates, sizes, attributes, the
/// name's length in bytes, the 128-bit id at 72, then the name).
const ENTRY_NAME: usize = 88;

/// Reads the entries of the folder with id `parent` from one buffer of them into `out`, and the ids of its
/// subfolders into `subfolders`.
pub(crate) fn entries(raw: &[u8], parent: u128, out: &mut Vec<Found>, subfolders: &mut Vec<u128>) {
    let mut at = 0usize;
    // An entry Windows cut short ends the buffer: what came before it is kept.
    while let Some(entry) = raw.get(at..) {
        let (Some(next), Some(modified), Some(size), Some(attrs), Some(name_len), Some(id)) = (
            le::u32_at(entry, 0),
            le::i64_at(entry, 24),
            le::i64_at(entry, 40),
            le::u32_at(entry, 56),
            le::u32_at(entry, 60),
            le::u128_at(entry, 72),
        ) else {
            break;
        };
        let (next, name_len) = (next as usize, name_len as usize);
        let Some(name) = entry.get(ENTRY_NAME..ENTRY_NAME + name_len) else {
            break;
        };
        let name: Wtf8Buf = name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        if name != "." && name != ".." {
            let dir = attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
            if dir && attrs & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
                subfolders.push(id);
            }
            out.push(Found {
                parent,
                id,
                attrs,
                size: if dir { 0 } else { size.max(0).cast_unsigned() },
                modified,
                name,
            });
        }
        // The next entry starts after this one's name. An offset that says otherwise would read the same bytes
        // again as other entries, each with a name of its own to keep: the walk ends there.
        if next < ENTRY_NAME + name_len {
            break;
        }
        at += next;
    }
}

/// Reads the whole volume `letter:` into an index, with the record number given to each id.
/// `progress` receives (items found, 0) and returns false to stop.
///
/// # Errors
///
/// As `walk`.
pub fn scan(letter: char, progress: &(dyn Fn(u64, u64) -> bool + Sync)) -> io::Result<(Tree, Ids)> {
    walk(&format!(r"\\?\{letter}:\"), progress)
}

/// The folders the walk's threads still have to list.
struct Queue {
    folders: VecDeque<u128>,
    /// Every folder queued so far. A folder moved during the walk, from one already listed to one not yet listed,
    /// is found in both. Listing it twice would put everything in it into the index twice.
    queued: HashSet<u128>,
    busy: usize,
    stopped: bool,
}

impl Queue {
    /// Queues each of `folders` that wasn't queued before.
    fn add(&mut self, folders: Vec<u128>) {
        for folder in folders {
            if self.queued.insert(folder) {
                self.folders.push_back(folder);
            }
        }
    }
}

/// Reads everything below the folder `root_path` (a drive's root; in tests, a folder) into an index, as `scan`.
///
/// # Errors
///
/// Any error from opening `root_path`, reading its id or listing it, and `Interrupted` when `progress` says to stop.
fn walk(root_path: &str, progress: &(dyn Fn(u64, u64) -> bool + Sync)) -> io::Result<(Tree, Ids)> {
    // The service holds this privilege, which lets the walk open folders that belong to other users. Without it, as
    // in a test, such folders are left out like any other folder that can't be listed.
    let _ = win::enable_privilege("SeBackupPrivilege");
    // The root is opened by its path and listed through that handle. A root that can't be listed fails the walk,
    // rather than leaving the drive indexed as empty. Every folder below it is opened by its id, with this handle
    // as the volume.
    let volume = open_dir(root_path)?;
    let root = id_of(&volume)?;
    let (mut all, mut first) = (Vec::new(), Vec::new());
    list_open(&volume, root, &mut all, &mut first)?;
    // Folders wait in one queue for the threads. Each thread sends its results to the collector here.
    let mut queue = Queue {
        folders: VecDeque::new(),
        queued: HashSet::from([root]),
        busy: 0,
        stopped: false,
    };
    queue.add(first);
    let queue = Mutex::new(queue);
    let wake = Condvar::new();
    let found = AtomicU64::new(all.len() as u64);
    let interrupted = std::sync::atomic::AtomicBool::new(false);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8));
    std::thread::scope(|scope| {
        let (tx, rx) = mpsc::channel::<Vec<Found>>();
        for _ in 0..threads {
            let (tx, queue, wake, found, volume) = (tx.clone(), &queue, &wake, &found, &volume);
            scope.spawn(move || {
                loop {
                    let id = {
                        let mut q = queue.lock().unwrap_or_else(PoisonError::into_inner);
                        loop {
                            if q.stopped {
                                return;
                            }
                            if let Some(next) = q.folders.pop_front() {
                                q.busy += 1;
                                break next;
                            }
                            if q.busy == 0 {
                                q.stopped = true;
                                wake.notify_all();
                                return;
                            }
                            q = wake.wait(q).unwrap_or_else(PoisonError::into_inner);
                        }
                    };
                    let (mut out, mut subfolders) = (Vec::new(), Vec::new());
                    // A folder that can't be listed, because it is in use or gone, is left out as fd leaves it out.
                    let _ = list(volume, id, &mut out, &mut subfolders);
                    found.fetch_add(out.len() as u64, Ordering::Relaxed);
                    let _ = tx.send(out);
                    let mut q = queue.lock().unwrap_or_else(PoisonError::into_inner);
                    q.add(subfolders);
                    q.busy -= 1;
                    wake.notify_all();
                }
            });
        }
        drop(tx);
        for batch in rx {
            all.extend(batch);
            if !interrupted.load(Ordering::Relaxed) && !progress(found.load(Ordering::Relaxed), 0) {
                interrupted.store(true, Ordering::Relaxed);
                let mut q = queue.lock().unwrap_or_else(PoisonError::into_inner);
                q.stopped = true;
                wake.notify_all();
            }
        }
    });
    if interrupted.load(Ordering::Relaxed) {
        return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
    }
    let mut ids = Ids::with_root(root);
    for f in &all {
        ids.number(f.id);
    }
    let mut builder = Builder::new(FIRST_USER_RECORD as usize + ids.by_record.len());
    for f in &all {
        let n = ids.number(f.id);
        let dir = f.attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
        builder.record(n, 1, dir, f.attrs, f.modified);
        if !dir {
            builder.size(n, f.size);
        }
        let parent = ids.reference(f.parent);
        builder.name(n, parent, &f.name);
    }
    Ok((builder.finish(), ids))
}

/// Rewrites a page of ReFS journal records (`USN_RECORD_V3`) in place into the NTFS form the index reads
/// (`USN_RECORD_V2`, with 64-bit references built from the record numbers in `ids`), and notes each record's
/// latest name and folder. Returns the page's new length.
pub fn translate_page(page: &mut [u8], len: usize, ids: &mut Ids) -> usize {
    let len = len.min(page.len());
    // The next USN comes first, in 8 bytes. A page without even that has no records to rewrite, and stays as
    // short as it is.
    if len < 8 {
        return len;
    }
    let (mut read, mut write) = (8usize, 8usize);
    while read + 76 <= len {
        let Some(rec_len) = le::u32_at(page, read) else { break };
        let rec_len = rec_len as usize;
        if rec_len < 8 || read + rec_len > len {
            break;
        }
        if le::u16_at(page, read + 4) != Some(3) {
            // Already the NTFS form, or a form the index doesn't read. Copied unchanged.
            page.copy_within(read..read + rec_len, write);
            write += rec_len;
            read += rec_len;
            continue;
        }
        let Some(r) = page.get(read..read + rec_len).map(<[u8]>::to_vec) else {
            break;
        };
        // A version 3 record is 76 bytes and then its name. One that says otherwise is left out, as one whose
        // name lies outside it is.
        let fields = (
            le::u128_at(&r, 8),
            le::u128_at(&r, 24),
            le::u32_at(&r, 56),
            le::u16_at(&r, 72),
            le::u16_at(&r, 74),
            r.get(40..72), // USN, time, reason, source, security id, attributes
        );
        let (Some(file), Some(parent), Some(reason), Some(name_size), Some(name_off), Some(shared)) = fields else {
            read += rec_len;
            continue;
        };
        let (name_len, name_off) = (usize::from(name_size), usize::from(name_off));
        let Some(name_bytes) = r.get(name_off..name_off + name_len).filter(|_| name_off >= 76) else {
            read += rec_len;
            continue;
        };
        let (n, parent_n) = (ids.number(file), ids.number(parent));
        let (file_ref, parent_ref) = (ids.reference(file), ids.reference(parent));
        if reason & crate::usn::REASON_FILE_DELETE != 0 {
            ids.names.remove(&n);
            ids.linked.remove(&n);
        } else if reason & crate::usn::REASON_RENAME_OLD_NAME == 0 {
            let name = name_bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            ids.names.insert(n, (parent_n, name));
            if reason & crate::usn::REASON_HARD_LINK_CHANGE != 0 {
                ids.linked.insert(n);
            } else {
                ids.linked.remove(&n);
            }
        }
        let out_size = (60 + u32::from(name_size)).div_ceil(8) * 8;
        let out_len = out_size as usize;
        // The version 2 record, whose name starts at offset 60.
        let mut v2 = Vec::with_capacity(out_len);
        v2.extend_from_slice(&out_size.to_le_bytes());
        v2.extend_from_slice(&2u32.to_le_bytes());
        v2.extend_from_slice(&file_ref.to_le_bytes());
        v2.extend_from_slice(&parent_ref.to_le_bytes());
        v2.extend_from_slice(shared);
        v2.extend_from_slice(&name_size.to_le_bytes());
        v2.extend_from_slice(&60u16.to_le_bytes());
        v2.extend_from_slice(name_bytes);
        v2.resize(out_len, 0);
        // It is shorter than the version 3 record, so it fits in place.
        let Some(out) = page.get_mut(write..write + out_len) else {
            break;
        };
        out.copy_from_slice(&v2);
        write += out_len;
        read += rec_len;
    }
    write
}

/// What record `number` holds now: its size, date and attributes from the file (opened by its id on
/// `volume`), its name and folder from the journal (or from the file system's record of the file, when the journal
/// didn't say or named a hard link that no longer leads to it). A file with more than one name (hard links) is given
/// only one of them. None once the file is gone.
///
/// # Errors
///
/// Any error from opening the file by its id, other than that it is gone, from reading its attributes, or from asking
/// the file system which folder it is in when the journal's name can't be used: the record is then left as it is,
/// rather than taken out of its folder.
pub fn record_state(volume: &Handle, ids: &mut Ids, number: u32) -> io::Result<Option<RecordState>> {
    state_with(volume, ids, number, place_of)
}

/// [`record_state`], asking `read_place` for a file's name and folder when the journal's can't be used.
///
/// # Errors
///
/// As [`record_state`], with `read_place`'s errors for the file system's.
fn state_with(
    volume: &Handle,
    ids: &mut Ids,
    number: u32,
    read_place: fn(&SyncHandle, &mut Ids) -> io::Result<(u32, Wtf8Buf)>,
) -> io::Result<Option<RecordState>> {
    let Some(id) = ids.id(number) else { return Ok(None) };
    let opened = win::open_by_id(volume, id, FILE_READ_ATTRIBUTES.0);
    let file = match opened {
        Ok(file) => file,
        // Deleted or never present, so it leaves the index.
        Err(e) if matches!(e.code().0.cast_unsigned() & 0xFFFF, 2 | 3 | 87 | 1168) => return Ok(None),
        Err(e) => return Err(os_error(e)),
    };
    let metadata = file.metadata()?;
    let attrs = metadata.file_attributes();
    let dir = attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
    let place = match ids.names.get(&number).cloned() {
        Some(place) if ids.linked.contains(&number) && !leads_to(volume, ids, &place, id) => {
            Some(read_place(&file, ids)?)
        }
        Some(place) => Some(place),
        // The root is in no folder, and the walk gives it no name either.
        None if number == ROOT => None,
        None => Some(read_place(&file, ids)?),
    };
    let names = place
        .map(|(parent, name)| vec![(make_ref(parent, if parent == ROOT { ROOT_SEQ } else { 1 }), name)])
        .unwrap_or_default();
    Ok(Some(RecordState {
        seq: if number == ROOT { ROOT_SEQ } else { 1 },
        dir,
        attrs,
        modified: i64::try_from(metadata.last_write_time()).unwrap_or(i64::MAX),
        size: if dir { 0 } else { metadata.file_size() },
        names,
        ..Default::default()
    }))
}

/// Whether `name` in the folder with record number `parent` is the file with id `id`: the folder is opened by its id
/// and the name in it as itself, so only that folder's entry is looked at and no link is followed. False when either
/// can't be opened, and for a name that isn't one entry's (see [`is_entry_name`]).
fn leads_to(volume: &Handle, ids: &Ids, (parent, name): &(u32, Wtf8Buf), id: u128) -> bool {
    if !is_entry_name(name) {
        return false;
    }
    let Some(folder) = ids.id(*parent).and_then(|folder| open_dir_by_id(volume, folder).ok()) else {
        return false;
    };
    win::open_in(&folder, &name.to_os_string()).is_ok_and(|entry| id_of(&entry).is_ok_and(|found| found == id))
}

/// Whether `name` can be the name of one entry in a folder: not empty, `.` or `..`, and without a separator or a
/// stream's colon. In WTF-8 those ASCII bytes never appear inside another character, so the bytes are checked.
fn is_entry_name(name: &Wtf8Buf) -> bool {
    !matches!(name.as_bytes(), b"" | b"." | b"..") && !name.as_bytes().iter().any(|b| matches!(b, b'\\' | b'/' | b':'))
}

/// A file's name and folder when the journal didn't say: from the file system's own record of the file
/// (`FSCTL_READ_FILE_USN_DATA`, asked of the file opened by its id), so nothing is opened by its path and no folder
/// swapped for a link can lead elsewhere.
///
/// # Errors
///
/// Any error from the call, and `InvalidData` when what it gives isn't a version 3 record with its name inside it.
fn place_of(file: &SyncHandle, ids: &mut Ids) -> io::Result<(u32, Wtf8Buf)> {
    // Version 3 only, whose ids are 128-bit as ReFS's are.
    let ask = READ_FILE_USN_DATA {
        MinMajorVersion: 3,
        MaxMajorVersion: 3,
    };
    let mut record = AlignedBuf::new(1024);
    let len = win::read_file_usn_data(file, ask, &mut record)?;
    let (parent, name) = record
        .get(..len)
        .and_then(usn_place)
        .ok_or(io::ErrorKind::InvalidData)?;
    Ok((ids.number(parent), name))
}

/// The folder's id and the name in a `USN_RECORD_V3` (its version at 4, the folder's id at 24, the name's length and
/// offset in bytes at 72 and 74); None for a record of another version, or one whose name lies outside it.
fn usn_place(record: &[u8]) -> Option<(u128, Wtf8Buf)> {
    let (version, parent) = (le::u16_at(record, 4)?, le::u128_at(record, 24)?);
    let (size, offset) = (
        usize::from(le::u16_at(record, 72)?),
        usize::from(le::u16_at(record, 74)?),
    );
    let name = record.get(offset..offset + size).filter(|_| version == 3)?;
    Some((
        parent,
        name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect(),
    ))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::Foundation::GENERIC_READ;

    pub(crate) fn v3(usn: i64, file: u128, parent: u128, reason: u32, name: &str) -> Vec<u8> {
        v3_wide(usn, file, parent, reason, &name.encode_utf16().collect::<Vec<_>>())
    }

    /// A version 3 record whose name is `name`, which may hold unpaired surrogates.
    fn v3_wide(usn: i64, file: u128, parent: u128, reason: u32, name: &[u16]) -> Vec<u8> {
        let units: Vec<u8> = name.iter().copied().flat_map(u16::to_le_bytes).collect();
        let len = (76 + units.len()).div_ceil(8) * 8;
        let mut r = vec![0u8; len];
        r[0..4].copy_from_slice(&u32::try_from(len).unwrap().to_le_bytes());
        r[4..6].copy_from_slice(&3u16.to_le_bytes());
        r[8..24].copy_from_slice(&file.to_le_bytes());
        r[24..40].copy_from_slice(&parent.to_le_bytes());
        r[40..48].copy_from_slice(&usn.to_le_bytes());
        r[56..60].copy_from_slice(&reason.to_le_bytes());
        r[68..72].copy_from_slice(&0x20u32.to_le_bytes());
        r[72..74].copy_from_slice(&u16::try_from(units.len()).unwrap().to_le_bytes());
        r[74..76].copy_from_slice(&76u16.to_le_bytes());
        r[76..76 + units.len()].copy_from_slice(&units);
        r
    }

    /// A file's record gives its folder and name; a record of another version or cut short gives none, and a handle
    /// the call doesn't work on fails, so `record_state` leaves the record as it is rather than guess.
    #[test]
    fn a_files_place_comes_from_its_own_record_and_fails_rather_than_guess() {
        let record = v3(1, 7, 42, 0, "naïve.txt");
        assert_eq!(usn_place(&record), Some((42, Wtf8Buf::from("naïve.txt"))));
        let mut v2 = record.clone();
        v2[4] = 2;
        assert_eq!(usn_place(&v2), None);
        assert_eq!(usn_place(&record[..80]), None, "a name past the end");
        let nul = SyncHandle::open("NUL", GENERIC_READ.0, 0).unwrap();
        assert!(place_of(&nul, &mut Ids::with_root(1)).is_err());
    }

    /// A name that isn't valid UTF-16 comes from a listing, the journal and a file's own record as it is, and only
    /// a name that one entry can have is opened to check a hard link.
    #[test]
    fn names_that_arent_valid_unicode_are_kept() {
        let units = [u16::from(b'a'), 0xD800, u16::from(b'b')];
        let name = Wtf8Buf::from_wide(&units);
        assert_eq!(usn_place(&v3_wide(1, 7, 42, 0, &units)), Some((42, name.clone())));

        let mut page = 1i64.to_le_bytes().to_vec();
        page.extend(v3_wide(2, 7, 1, crate::usn::REASON_FILE_CREATE, &units));
        let mut ids = Ids::with_root(1);
        let len = page.len();
        translate_page(&mut page, len, &mut ids);
        let file = ids.number(7);
        assert_eq!(ids.names.get(&file), Some(&(ROOT, name.clone())));

        let mut raw = vec![0u8; 256];
        raw[60..64].copy_from_slice(&6u32.to_le_bytes());
        for (i, unit) in units.iter().enumerate() {
            raw[ENTRY_NAME + 2 * i..ENTRY_NAME + 2 * i + 2].copy_from_slice(&unit.to_le_bytes());
        }
        let (mut found, mut subfolders) = (Vec::new(), Vec::new());
        entries(&raw, 1, &mut found, &mut subfolders);
        assert_eq!(found.iter().map(|f| &f.name).collect::<Vec<_>>(), [&name]);

        assert!(is_entry_name(&name) && is_entry_name(&"a.txt".into()));
        for name in ["", ".", "..", "a/b", "a\\b", "a:stream"] {
            assert!(!is_entry_name(&name.into()), "{name}");
        }
    }

    /// On a real folder, such a name is listed, read from the file's own record and opened as itself to check the
    /// name a hard link change gave.
    #[test]
    fn a_name_that_isnt_valid_unicode_is_read_from_the_disk_as_it_is() {
        // NTFS supports the same calls as ReFS, so this reads a temporary folder.
        let dir = std::env::temp_dir().join(format!("shadui-index-refs-wtf8-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let units = [u16::from(b'a'), 0xD800, u16::from(b'b')];
        fs::write(dir.join(OsString::from_wide(&units)), b"1").unwrap();
        let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();
        let folder = open_dir(&path).unwrap();
        let root = id_of(&folder).unwrap();
        let (mut found, mut subfolders) = (Vec::new(), Vec::new());
        list(&folder, root, &mut found, &mut subfolders).unwrap();
        let name = Wtf8Buf::from_wide(&units);
        assert_eq!(found.iter().map(|f| &f.name).collect::<Vec<_>>(), [&name]);

        let mut ids = Ids::with_root(root);
        let file = ids.number(found[0].id);
        let in_root = (make_ref(ROOT, ROOT_SEQ), name.clone());
        let state = record_state(&folder, &mut ids, file).unwrap().unwrap();
        assert_eq!(state.names, std::slice::from_ref(&in_root));

        let mut page = 1i64.to_le_bytes().to_vec();
        let reason = crate::usn::REASON_HARD_LINK_CHANGE | crate::usn::REASON_CLOSE;
        page.extend(v3_wide(2, found[0].id, root, reason, &units));
        let len = page.len();
        translate_page(&mut page, len, &mut ids);
        // Asked only when the journal's name doesn't open as the file.
        let fails: fn(&SyncHandle, &mut Ids) -> io::Result<(u32, Wtf8Buf)> = |_, _| Err(io::ErrorKind::Other.into());
        let state = state_with(&folder, &mut ids, file, fails).unwrap().unwrap();
        assert_eq!(state.names, [in_root]);
        drop(folder);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A log names a record by its file id, as `fsutil file queryfileid` prints it, so the file can be found.
    #[test]
    fn a_record_is_named_by_its_file_id() {
        let mut ids = Ids::with_root(5);
        let number = ids.number(0x000a_0000_0000_0a8c);
        assert_eq!(ids.label(number), "file id 0x0000000000000000000a000000000a8c");
        assert_eq!(ids.label(ROOT), "file id 0x00000000000000000000000000000005");
        assert_eq!(ids.label(number + 1), format!("record {}", number + 1));
    }

    /// A file whose folder can't be read fails, so the engine leaves its record as it is rather than take it out of
    /// its folder; one the journal named isn't asked about.
    #[test]
    fn a_file_whose_folder_cant_be_read_fails_rather_than_lose_its_name() {
        let dir = std::env::temp_dir().join(format!("shadui-index-refs-unplaced-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("f.txt"), b"x").unwrap();
        let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();
        let folder = open_dir(&path).unwrap();
        let root = id_of(&folder).unwrap();
        let (mut found, mut subfolders) = (Vec::new(), Vec::new());
        list(&folder, root, &mut found, &mut subfolders).unwrap();

        let mut ids = Ids::with_root(root);
        let file = ids.number(found[0].id);
        let fails: fn(&SyncHandle, &mut Ids) -> io::Result<(u32, Wtf8Buf)> = |_, _| Err(io::ErrorKind::Other.into());
        let failed = state_with(&folder, &mut ids, file, fails).map(drop);
        assert_eq!(failed.unwrap_err().kind(), io::ErrorKind::Other);
        ids.names.insert(file, (ROOT, "f.txt".into()));
        let state = state_with(&folder, &mut ids, file, fails).unwrap().unwrap();
        assert_eq!(state.names, [(make_ref(ROOT, ROOT_SEQ), Wtf8Buf::from("f.txt"))]);
        drop(folder);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// The journal's record of a hard link change names the link given or the one taken away: a name given is kept
    /// without asking the file system, and a name taken away gives way to one the file still has, however many it has.
    #[test]
    fn a_hard_link_change_keeps_a_name_the_file_has() {
        let dir = std::env::temp_dir().join(format!("shadui-index-refs-links-{}", std::process::id()));
        let [one, two, three] = [("a", "one.txt"), ("b", "twö.txt"), ("c", "three.txt")].map(|(folder, name)| {
            fs::create_dir_all(dir.join(folder)).unwrap();
            dir.join(folder).join(name)
        });
        fs::write(&one, b"12").unwrap();
        let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();
        let folder = open_dir(&path).unwrap();
        let root = id_of(&folder).unwrap();
        let (mut found, mut subfolders) = (Vec::new(), Vec::new());
        list(&folder, root, &mut found, &mut subfolders).unwrap();
        let [a_id, b_id, c_id] = ["a", "b", "c"].map(|name| found.iter().find(|f| f.name == name).unwrap().id);
        let (mut in_a, mut deeper) = (Vec::new(), Vec::new());
        list(&folder, a_id, &mut in_a, &mut deeper).unwrap();
        let file_id = in_a[0].id;

        let mut ids = Ids::with_root(root);
        let file = ids.number(file_id);
        let [a, b, c] = [a_id, b_id, c_id].map(|id| ids.number(id));
        let link_change = |ids: &mut Ids, usn: i64, parent: u128, name: &str| {
            let mut page = 1i64.to_le_bytes().to_vec();
            let reason = crate::usn::REASON_HARD_LINK_CHANGE | crate::usn::REASON_CLOSE;
            page.extend(v3(usn, file_id, parent, reason, name));
            let len = page.len();
            translate_page(&mut page, len, ids);
        };
        let fails: fn(&SyncHandle, &mut Ids) -> io::Result<(u32, Wtf8Buf)> = |_, _| Err(io::ErrorKind::Other.into());
        let names = |state: Option<RecordState>| state.unwrap().names;
        let [in_a, in_b, in_c] = [(a, "one.txt"), (b, "twö.txt"), (c, "three.txt")]
            .map(|(parent, name)| (make_ref(parent, 1), Wtf8Buf::from(name)));

        fs::hard_link(&one, &two).unwrap();
        link_change(&mut ids, 2, b_id, "twö.txt");
        assert_eq!(
            names(state_with(&folder, &mut ids, file, fails).unwrap()),
            std::slice::from_ref(&in_b)
        );
        fs::hard_link(&one, &three).unwrap();
        link_change(&mut ids, 3, c_id, "three.txt");
        assert_eq!(names(state_with(&folder, &mut ids, file, fails).unwrap()), [in_c]);
        // Taken away with two names left: one of those.
        fs::remove_file(&three).unwrap();
        link_change(&mut ids, 4, c_id, "three.txt");
        let left = names(record_state(&folder, &mut ids, file).unwrap());
        assert!(left == [in_a.clone()] || left == [in_b], "{left:?}");
        fs::remove_file(&two).unwrap();
        link_change(&mut ids, 5, b_id, "twö.txt");
        assert_eq!(names(record_state(&folder, &mut ids, file).unwrap()), [in_a]);

        // Only one entry of the folder opened by its id is looked at.
        assert!(leads_to(&folder, &ids, &(a, "one.txt".into()), file_id));
        assert!(!leads_to(&folder, &ids, &(b, "twö.txt".into()), file_id), "gone");
        assert!(
            !leads_to(&folder, &ids, &(ROOT, r"a\one.txt".into()), file_id),
            "a path"
        );
        assert!(
            !leads_to(&folder, &ids, &(a, "one.txt::$DATA".into()), file_id),
            "a stream"
        );
        assert!(!leads_to(&folder, &ids, &(c, "..".into()), file_id));
        drop(folder);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn lists_a_folder_and_reads_its_items_by_id() {
        // NTFS supports the same calls as ReFS, so this reads a temporary folder.
        let dir = std::env::temp_dir().join(format!("shadui-index-refs-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("ünï.txt"), b"12345").unwrap();
        let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();
        let folder = open_dir(&path).unwrap();
        let root = id_of(&folder).unwrap();

        let (mut found, mut subfolders) = (Vec::new(), Vec::new());
        list(&folder, root, &mut found, &mut subfolders).unwrap();
        found.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
        let items: Vec<(&[u8], u64, u128)> = found.iter().map(|f| (f.name.as_bytes(), f.size, f.parent)).collect();
        assert_eq!(items, [(b"sub".as_slice(), 0, root), ("ünï.txt".as_bytes(), 5, root)]);
        assert_eq!(subfolders, [found[0].id]);

        let mut ids = Ids::with_root(1);
        let (sub, file) = (ids.number(found[0].id), ids.number(found[1].id));
        // The journal hasn't named them: each one's name and folder come from the file system's record of it.
        let sub = record_state(&folder, &mut ids, sub).unwrap().unwrap();
        let state = record_state(&folder, &mut ids, file).unwrap().unwrap();
        assert!(sub.dir && sub.size == 0 && sub.names[0].1 == "sub");
        assert!(!state.dir && state.size == 5 && state.names[0].1 == "ünï.txt");
        assert_eq!((state.modified, state.attrs), (found[1].modified, found[1].attrs));
        assert_eq!((sub.modified, sub.attrs), (found[0].modified, found[0].attrs));
        assert_eq!(state.names[0].0, sub.names[0].0, "both are in the same folder");
        assert_eq!(state.names[0].0, make_ref(ids.number(root), 1), "the folder listed");
        // Made only now: a file made in `sub` changes its date, which its folder's listing shows only a little later.
        fs::write(dir.join("sub").join("deep.txt"), b"1").unwrap();
        let (mut inside, mut deeper) = (Vec::new(), Vec::new());
        list(&folder, found[0].id, &mut inside, &mut deeper).unwrap();
        let deep = ids.number(inside[0].id);
        let deep = record_state(&folder, &mut ids, deep).unwrap().unwrap();
        assert_eq!(
            deep.names,
            [(make_ref(ids.number(found[0].id), 1), Wtf8Buf::from("deep.txt"))]
        );

        let missing = ids.number(u128::MAX >> 1);
        assert!(record_state(&folder, &mut ids, missing).unwrap().is_none());
        let missing = open_dir(&format!(r"{path}\missing")).map(drop);
        assert_eq!(missing.unwrap_err().kind(), io::ErrorKind::NotFound);
        drop(folder);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_junction_is_read_as_itself_never_as_the_folder_it_points_to() {
        // Any user can make a junction (a symbolic link needs a privilege or developer mode), on NTFS as on ReFS.
        let dir = std::env::temp_dir().join(format!("shadui-index-refs-junction-{}", std::process::id()));
        fs::create_dir_all(dir.join("target")).unwrap();
        fs::write(dir.join("target").join("inside.txt"), b"x").unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(dir.join("link"))
            .arg(dir.join("target"))
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
        let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();
        let folder = open_dir(&path).unwrap();
        let root = id_of(&folder).unwrap();

        let (mut found, mut subfolders) = (Vec::new(), Vec::new());
        list(&folder, root, &mut found, &mut subfolders).unwrap();
        let [link, target] = ["link", "target"].map(|name| found.iter().find(|f| f.name == name).unwrap());
        assert_ne!(link.attrs & FILE_ATTRIBUTE_REPARSE_POINT, 0);
        assert_eq!(subfolders, [target.id], "the walk doesn't go into a junction");

        // Listed by its id (a folder turned into a junction after the walk saw it), it shows nothing of the target.
        let (mut inside, mut deeper) = (Vec::new(), Vec::new());
        let listed = list(&folder, link.id, &mut inside, &mut deeper);
        let names: Vec<&Wtf8Buf> = inside.iter().map(|f| &f.name).collect();
        assert!(listed.is_err() || names.is_empty(), "{names:?}");

        // Read again by its id, as after a journal record: the junction's own attributes and name.
        let mut ids = Ids::with_root(1);
        let number = ids.number(link.id);
        let state = record_state(&folder, &mut ids, number).unwrap().unwrap();
        assert_ne!(state.attrs & FILE_ATTRIBUTE_REPARSE_POINT, 0);
        assert_eq!(state.names[0], (make_ref(ids.number(root), 1), Wtf8Buf::from("link")));
        drop(folder);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_folder_swapped_for_a_junction_after_the_walk_listed_it_is_not_followed() {
        let dir = std::env::temp_dir().join(format!("shadui-index-refs-swap-{}", std::process::id()));
        let (p, t) = (dir.join("P"), dir.join("T"));
        fs::create_dir_all(p.join("F").join("G")).unwrap();
        fs::create_dir_all(t.join("G")).unwrap();
        fs::write(p.join("F").join("G").join("real.txt"), b"r").unwrap();
        fs::write(t.join("G").join("planted.txt"), b"p").unwrap();
        let path = fs::canonicalize(&p).unwrap().to_string_lossy().into_owned();
        let volume = open_dir(&path).unwrap();
        let root = id_of(&volume).unwrap();

        // The walk lists P, then F (its id comes from P's listing), and so learns G's id from F's listing.
        let (mut in_p, mut in_f, mut in_g) = (Vec::new(), Vec::new(), Vec::new());
        let (mut sub_p, mut sub_f, mut sub_g) = (Vec::new(), Vec::new(), Vec::new());
        list(&volume, root, &mut in_p, &mut sub_p).unwrap();
        list(&volume, sub_p[0], &mut in_f, &mut sub_f).unwrap();
        let g = sub_f[0];

        // Then F is renamed and a junction to T takes its place.
        fs::rename(p.join("F"), p.join("F2")).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(p.join("F"))
            .arg(&t)
            .output()
            .unwrap();
        assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));

        list(&volume, g, &mut in_g, &mut sub_g).unwrap();
        let names: Vec<&Wtf8Buf> = in_g.iter().map(|f| &f.name).collect();
        assert_eq!(names, ["real.txt"]);
        drop(volume);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// The whole walk, from a folder as from a drive's root: every item in the index once, in its folder.
    #[test]
    fn walks_a_folder_and_indexes_each_item_once() {
        let dir = std::env::temp_dir().join(format!("shadui-index-refs-walk-{}", std::process::id()));
        fs::create_dir_all(dir.join("a").join("b")).unwrap();
        fs::create_dir_all(dir.join("a").join("c")).unwrap();
        fs::write(dir.join("a").join("b").join("x.txt"), b"12").unwrap();
        fs::write(dir.join("y.txt"), b"1").unwrap();
        let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();

        let (tree, _) = walk(&path, &|_, _| true).unwrap();
        let mut cache = HashMap::new();
        let mut paths: Vec<String> = (0..u32::try_from(tree.recs.len()).unwrap())
            .flat_map(|n| tree.links_of(n))
            .filter_map(|link| tree.path(link, &mut cache))
            .map(|path| String::from_utf8(path).unwrap())
            .collect();
        paths.sort();
        assert_eq!(paths, ["a", r"a\b", r"a\b\x.txt", r"a\c", "y.txt"]);
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A root that opens but can't be listed (here a file) fails the walk, rather than giving an index with nothing
    /// in it.
    #[test]
    fn a_root_that_cant_be_listed_fails_the_walk() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), r"\Cargo.toml");
        id_of(&open_dir(path).unwrap()).unwrap();
        assert!(walk(path, &|_, _| true).is_err());
    }

    /// A folder found again (moved during the walk, from a folder listed to one not listed yet), or the root found
    /// below itself, is queued once.
    #[test]
    fn a_folder_found_twice_is_queued_once() {
        let mut queue = Queue {
            folders: VecDeque::new(),
            queued: HashSet::from([1]),
            busy: 0,
            stopped: false,
        };
        queue.add(vec![2, 3, 2, 1]);
        queue.add(vec![3, 4]);
        assert_eq!(Vec::from(queue.folders), [2, 3, 4]);
    }

    #[test]
    fn a_damaged_journal_record_is_left_out_and_the_rest_of_the_page_is_read() {
        let root = 0xAAAA_0000_0000_0000_0000_0000_0000_0001u128;
        let file = 0x9999_0000_0000_0000_0000_0000_0000_0002u128;
        let mut page = 777i64.to_le_bytes().to_vec();
        // A version 3 record shorter than its own fixed part...
        let mut short = vec![0u8; 16];
        short[0..4].copy_from_slice(&16u32.to_le_bytes());
        short[4..6].copy_from_slice(&3u16.to_le_bytes());
        page.extend(short);
        // ...one whose name is said to start inside that part...
        let mut inside = v3(10, file, root, crate::usn::REASON_FILE_CREATE, "a.txt");
        inside[74..76].copy_from_slice(&0u16.to_le_bytes());
        page.extend(inside);
        // ...and one whose name runs past its end.
        let mut past = v3(11, file, root, crate::usn::REASON_FILE_CREATE, "b.txt");
        past[72..74].copy_from_slice(&4000u16.to_le_bytes());
        page.extend(past);
        page.extend(v3(12, file, root, crate::usn::REASON_FILE_CREATE, "kept.txt"));
        let (len, mut again) = (page.len(), page.clone());

        let new_len = translate_page(&mut page, len, &mut Ids::with_root(root));
        let (_, records) = crate::usn::parse_page(&page[..new_len]).unwrap();
        let names: Vec<&str> = records.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["kept.txt"]);
        // A length past the page's own end reads no further than the page.
        assert_eq!(
            translate_page(&mut again, len + 4096, &mut Ids::with_root(root)),
            new_len
        );
    }

    #[test]
    fn a_file_of_ids_whose_count_cannot_be_right_is_refused() {
        let path = std::env::temp_dir().join(format!("glint-ids-test-{}.bin", std::process::id()));
        let mut bytes = b"GLINTIDS".to_vec();
        bytes.extend(u64::MAX.to_le_bytes());
        bytes.extend([0u8; 16]);
        fs::write(&path, &bytes).unwrap();
        let loaded = Ids::load(&path);
        crate::remove_test_files(&path);
        assert_eq!(loaded.err().map(|e| e.kind()), Some(io::ErrorKind::InvalidData));
    }

    #[test]
    fn a_page_shorter_than_its_head_stays_as_short() {
        // The `refs_journal` fuzz target's first find: no bytes at all came back as a page of 8, which the
        // index would have read out of what the buffer held before.
        for len in 0..8 {
            let mut page = vec![0xAB; len];
            assert_eq!(translate_page(&mut page, len, &mut Ids::with_root(1)), len);
        }
        let mut page = vec![0u8; 64];
        assert_eq!(translate_page(&mut page, 3, &mut Ids::with_root(1)), 3);
    }

    #[test]
    fn an_entry_whose_next_is_inside_it_ends_the_listing() {
        let mut raw = vec![0u8; 256];
        raw[0..4].copy_from_slice(&8u32.to_le_bytes());
        raw[60..64].copy_from_slice(&2u32.to_le_bytes());
        raw[88] = b'a';
        let (mut found, mut subfolders) = (Vec::new(), Vec::new());
        entries(&raw, 1, &mut found, &mut subfolders);
        // The zeroes 8 bytes on are not read as another entry, one with no name.
        assert_eq!(found.iter().map(|f| &f.name).collect::<Vec<_>>(), ["a"]);
    }

    #[test]
    fn translates_refs_journal_pages_for_the_index() {
        let root = 0xAAAA_0000_0000_0000_0000_0000_0000_0001u128;
        let mut ids = Ids::with_root(root);
        let folder = 0x1234_5678_9ABC_DEF0_1111_2222_3333_4444u128;
        let file = 0x9999_0000_0000_0000_0000_0000_0000_0002u128;
        let mut page = 777i64.to_le_bytes().to_vec();
        page.extend(v3(10, folder, root, crate::usn::REASON_FILE_CREATE, "src"));
        page.extend(v3(
            11,
            file,
            folder,
            crate::usn::REASON_FILE_CREATE | crate::usn::REASON_CLOSE,
            "main.rs",
        ));
        page.extend(v3(12, file, folder, crate::usn::REASON_RENAME_OLD_NAME, "main.rs"));
        page.extend(v3(13, file, folder, crate::usn::REASON_RENAME_NEW_NAME, "lib.rs"));
        let len = page.len();
        let new_len = translate_page(&mut page, len, &mut ids);
        let (next, records) = crate::usn::parse_page(&page[..new_len]).unwrap();
        assert_eq!(next, 777);
        let refs: Vec<_> = records
            .iter()
            .map(|r| {
                (
                    crate::tree::split_ref(r.file),
                    crate::tree::split_ref(r.parent),
                    r.name.as_str(),
                    r.usn,
                )
            })
            .collect();
        assert_eq!(
            refs,
            [
                ((16, 1), (u64::from(ROOT), ROOT_SEQ), "src", 10),
                ((17, 1), (16, 1), "main.rs", 11),
                ((17, 1), (16, 1), "main.rs", 12),
                ((17, 1), (16, 1), "lib.rs", 13)
            ]
        );
        assert_eq!(
            ids.names.get(&17),
            Some(&(16, Wtf8Buf::from("lib.rs"))),
            "the latest name, not the old one"
        );
        // Saved and read back, the numbers stay.
        let path = std::env::temp_dir().join(format!("glint-refs-ids-{}.ids", std::process::id()));
        ids.save(&path).unwrap();
        let mut back = Ids::load(&path).unwrap();
        assert_eq!(
            (back.number(folder), back.number(file), back.number(root)),
            (16, 17, ROOT)
        );
        crate::remove_test_files(&path);
    }
}
