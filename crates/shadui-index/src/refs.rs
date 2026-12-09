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
pub(crate) struct Ids {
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
    pub(crate) fn number(&mut self, id: u128) -> u32 {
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
    pub(crate) fn save(&self, path: &Path) -> io::Result<()> {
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
    pub(crate) fn load(path: &Path) -> io::Result<Ids> {
        let mut bytes = Vec::new();
        fs::File::open(path)?.read_to_end(&mut bytes)?;
        Ids::decode(&bytes).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not a file of record ids"))
    }

    /// Decodes what `save` wrote. `None` for anything else, including a count the bytes can't hold and an id
    /// given twice.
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
            let numbered = ids.by_record.len();
            ids.number(u128::from_le_bytes(*chunk));
            // Each id is the next record's. One given before, or the root's, would take no number of its own and
            // give every id after it the number before its own, so names would go to the wrong files.
            if ids.by_record.len() == numbered {
                return None;
            }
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
pub(crate) fn scan(letter: char, progress: &(dyn Fn(u64, u64) -> bool + Sync)) -> io::Result<(Tree, Ids)> {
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
pub(crate) fn translate_page(page: &mut [u8], len: usize, ids: &mut Ids) -> usize {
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
pub(crate) fn record_state(volume: &Handle, ids: &mut Ids, number: u32) -> io::Result<Option<RecordState>> {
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
pub(crate) mod tests;
