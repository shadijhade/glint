//! ReFS volumes (Dev Drives among them), which have no MFT to read. The first read is a walk of every
//! folder, each listed in one call with what the index keeps (names, sizes, dates, attributes and
//! 128-bit file ids: `FileIdExtdDirectoryInfo`), on several threads at once. From then on the change
//! journal keeps it current, as on NTFS: its records (USN_RECORD_V3, with 128-bit ids) are translated
//! into the form the index reads, each id given a record number of the index's own, which is kept next
//! to the snapshot so the two always agree.
//!
//! A file read since a change gets its size and date from the file itself (opened by its id), and its
//! name and folder from the journal's latest record of it.

#![deny(clippy::indexing_slicing)]

use crate::le;
use crate::tree::{Builder, FIRST_USER_RECORD, ROOT, RecordState, Tree, make_ref};
use crate::win::{Handle, os_error, wide};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, mpsc};
use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, HANDLE};
use windows::Win32::Storage::FileSystem::{
    ExtendedFileIdType, FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_128, FILE_ID_DESCRIPTOR,
    FILE_ID_DESCRIPTOR_0, FILE_ID_INFO, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FILE_STANDARD_INFO, FileBasicInfo, FileIdExtdDirectoryInfo, FileIdExtdDirectoryRestartInfo,
    FileIdInfo, FileNameInfo, FileStandardInfo, GetFileInformationByHandleEx, OpenFileById, SYNCHRONIZE,
};
use windows::core::PCWSTR;

const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
/// The root's sequence number in the index, as on NTFS (record 5, sequence 5); every other ReFS record
/// has sequence 1.
const ROOT_SEQ: u16 = 5;

/// Each 128-bit file id's record number in the index, and back.
#[derive(Default)]
pub struct Ids {
    numbers: HashMap<u128, u32>,
    /// By record number (minus FIRST_USER_RECORD); the root's is kept apart.
    ids: Vec<u128>,
    root: u128,
    /// The latest name and folder (record number) the journal gave each record, for rereading it.
    names: HashMap<u32, (u32, String)>,
}

impl Ids {
    pub(crate) fn with_root(root: u128) -> Ids {
        Ids {
            root,
            ..Default::default()
        }
    }

    /// The record number for `id`, given one if it has none yet.
    pub fn number(&mut self, id: u128) -> u32 {
        if id == self.root {
            return ROOT;
        }
        if let Some(&n) = self.numbers.get(&id) {
            return n;
        }
        let n = FIRST_USER_RECORD + self.ids.len() as u32;
        self.ids.push(id);
        self.numbers.insert(id, n);
        n
    }

    fn id(&self, number: u32) -> Option<u128> {
        if number == ROOT {
            return Some(self.root);
        }
        self.ids.get(number.checked_sub(FIRST_USER_RECORD)? as usize).copied()
    }

    fn reference(&mut self, id: u128) -> u64 {
        let n = self.number(id);
        make_ref(n, if n == ROOT { ROOT_SEQ } else { 1 })
    }

    /// Saved next to the snapshot: the root's id, then every record's, by number.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let tmp = path.with_extension("ids.tmp");
        let mut out = io::BufWriter::new(fs::File::create(&tmp)?);
        out.write_all(b"GLINTIDS")?;
        out.write_all(&(self.ids.len() as u64).to_le_bytes())?;
        out.write_all(&self.root.to_le_bytes())?;
        for id in &self.ids {
            out.write_all(&id.to_le_bytes())?;
        }
        out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        fs::rename(tmp, path)
    }

    pub fn load(path: &Path) -> io::Result<Ids> {
        let mut bytes = Vec::new();
        fs::File::open(path)?.read_to_end(&mut bytes)?;
        Ids::decode(&bytes).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not a file of record ids"))
    }

    /// What `save` wrote; None for anything else, a count the bytes can't hold among it.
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

fn file_id(id: &FILE_ID_128) -> u128 {
    u128::from_le_bytes(id.Identifier)
}

/// SeBackupPrivilege, which the service holds, switched on: folders open whoever they belong to.
fn enable_backup_privilege() {
    use windows::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES,
        TOKEN_QUERY,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // SAFETY: the token is opened for this process and owned by `token` until the block ends; `privileges` is a local
    // with room for the one privilege it says it holds; `name` ends in a NUL and outlives the lookup.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token).is_err() {
            return;
        }
        let token = Handle(token);
        let mut privileges = TOKEN_PRIVILEGES {
            PrivilegeCount: 1,
            ..Default::default()
        };
        let name = wide("SeBackupPrivilege");
        if LookupPrivilegeValueW(
            PCWSTR::null(),
            PCWSTR(name.as_ptr()),
            &mut privileges.Privileges[0].Luid,
        )
        .is_ok()
        {
            privileges.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
            let _ = AdjustTokenPrivileges(token.0, false, Some(&privileges), 0, None, None);
        }
    }
}

fn open_dir(path: &str) -> io::Result<Handle> {
    fs::OpenOptions::new()
        .access_mode((FILE_LIST_DIRECTORY | SYNCHRONIZE).0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
        .map(Handle::from)
}

/// One entry of a folder, as the walk finds it.
pub(crate) struct Found {
    parent: u128,
    id: u128,
    name: String,
    attrs: u32,
    size: u64,
    modified: i64,
}

/// Lists one folder; its subfolders (path, id) go to `subfolders`.
fn list(path: &str, parent: u128, out: &mut Vec<Found>, subfolders: &mut Vec<(String, u128)>) -> io::Result<()> {
    let handle = open_dir(path)?;
    let mut buf = vec![0u64; 8192]; // 64 KB, 8-byte aligned
    let mut class = FileIdExtdDirectoryRestartInfo;
    loop {
        let bytes = buf.len() * 8;
        // SAFETY: `handle` is the open folder; the buffer is the `bytes` the call is told, aligned to 8 as an array of
        // `u64`.
        if let Err(e) = unsafe { GetFileInformationByHandleEx(handle.0, class, buf.as_mut_ptr().cast(), bytes as u32) }
        {
            if e.code() == ERROR_NO_MORE_FILES.to_hresult() {
                return Ok(());
            }
            return Err(os_error(e));
        }
        class = FileIdExtdDirectoryInfo;
        // SAFETY: the same buffer seen as bytes: a `u64` has no padding and a `u8` no alignment.
        let raw = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), bytes) };
        entries(raw, path, parent, out, subfolders);
    }
}

/// Where an entry's name starts (`FILE_ID_EXTD_DIR_INFO`: the next entry's offset, dates, sizes, attributes, the
/// name's length in bytes, the 128-bit id at 72, then the name).
const ENTRY_NAME: usize = 88;

/// Reads the entries of folder `path` (whose id is `parent`) from one buffer of them into `out`, and its
/// subfolders into `subfolders`.
pub(crate) fn entries(
    raw: &[u8],
    path: &str,
    parent: u128,
    out: &mut Vec<Found>,
    subfolders: &mut Vec<(String, u128)>,
) {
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
        let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        let name = String::from_utf16_lossy(&units);
        if name != "." && name != ".." {
            let dir = attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
            if dir && attrs & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
                subfolders.push((format!("{}\\{name}", path.trim_end_matches('\\')), id));
            }
            out.push(Found {
                parent,
                id,
                attrs,
                size: if dir { 0 } else { size.max(0) as u64 },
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

/// Reads the whole volume `letter:` into an index, with the record numbers it gave each id.
/// `progress` gets (items found, 0) and returns false to stop.
pub fn scan(letter: char, progress: &(dyn Fn(u64, u64) -> bool + Sync)) -> io::Result<(Tree, Ids)> {
    enable_backup_privilege();
    let root_path = format!(r"\\?\{letter}:\");
    let root = {
        let handle = open_dir(&root_path)?;
        let mut info = FILE_ID_INFO::default();
        // SAFETY: `handle` is the open folder, and `info` a local of the size passed, the structure `FileIdInfo` fills.
        unsafe {
            GetFileInformationByHandleEx(
                handle.0,
                FileIdInfo,
                (&mut info as *mut FILE_ID_INFO).cast(),
                size_of::<FILE_ID_INFO>() as u32,
            )
        }
        .map_err(os_error)?;
        file_id(&info.FileId)
    };
    // Folders wait in one queue for the threads; each sends what it found to the collector here.
    struct Queue {
        folders: VecDeque<(String, u128)>,
        busy: usize,
        stopped: bool,
    }
    let queue = Mutex::new(Queue {
        folders: VecDeque::from([(root_path, root)]),
        busy: 0,
        stopped: false,
    });
    let wake = Condvar::new();
    let found = AtomicU64::new(0);
    let interrupted = std::sync::atomic::AtomicBool::new(false);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().clamp(2, 8));
    let mut all: Vec<Found> = Vec::new();
    std::thread::scope(|scope| {
        let (tx, rx) = mpsc::channel::<Vec<Found>>();
        for _ in 0..threads {
            let (tx, queue, wake, found) = (tx.clone(), &queue, &wake, &found);
            scope.spawn(move || {
                loop {
                    let (path, id) = {
                        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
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
                            q = wake.wait(q).unwrap_or_else(|e| e.into_inner());
                        }
                    };
                    let (mut out, mut subfolders) = (Vec::new(), Vec::new());
                    // A folder that can't be listed (in use, gone since) is left out, as fd leaves it.
                    let _ = list(&path, id, &mut out, &mut subfolders);
                    found.fetch_add(out.len() as u64, Ordering::Relaxed);
                    let _ = tx.send(out);
                    let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                    q.folders.extend(subfolders);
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
                let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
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
    let mut builder = Builder::new(FIRST_USER_RECORD as usize + ids.ids.len());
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

/// Rewrites a page of ReFS journal records (USN_RECORD_V3) in place as the NTFS form the index reads
/// (USN_RECORD_V2: 64-bit references, made of the record numbers `ids` gives), noting each record's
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
            // Already the NTFS form (or one the index doesn't read): moved as it is.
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
        let (Some(file), Some(parent), Some(reason), Some(name_len), Some(name_off), Some(shared)) = fields else {
            read += rec_len;
            continue;
        };
        let (name_len, name_off) = (name_len as usize, name_off as usize);
        let Some(name_bytes) = r.get(name_off..name_off + name_len).filter(|_| name_off >= 76) else {
            read += rec_len;
            continue;
        };
        let (file_ref, parent_ref) = (ids.reference(file), ids.reference(parent));
        let (n, parent_n) = (
            crate::tree::split_ref(file_ref).0 as u32,
            crate::tree::split_ref(parent_ref).0 as u32,
        );
        let units: Vec<u16> = name_bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        if reason & crate::usn::REASON_FILE_DELETE != 0 {
            ids.names.remove(&n);
        } else if reason & crate::usn::REASON_RENAME_OLD_NAME == 0 {
            ids.names.insert(n, (parent_n, String::from_utf16_lossy(&units)));
        }
        let out_len = (60 + name_len).div_ceil(8) * 8;
        // The version 2 record. Its name starts at 60.
        let mut v2 = Vec::with_capacity(out_len);
        v2.extend_from_slice(&(out_len as u32).to_le_bytes());
        v2.extend_from_slice(&2u32.to_le_bytes());
        v2.extend_from_slice(&file_ref.to_le_bytes());
        v2.extend_from_slice(&parent_ref.to_le_bytes());
        v2.extend_from_slice(shared);
        v2.extend_from_slice(&(name_len as u16).to_le_bytes());
        v2.extend_from_slice(&60u16.to_le_bytes());
        v2.extend_from_slice(name_bytes);
        v2.resize(out_len, 0);
        // It is shorter than the version 3 record, so it fits.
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
/// `volume`), its name and folder from the journal (or, not told there, from the file's own path).
/// None once the file is gone.
pub fn record_state(volume: &Handle, letter: char, ids: &mut Ids, number: u32) -> io::Result<Option<RecordState>> {
    let Some(id) = ids.id(number) else { return Ok(None) };
    let descriptor = FILE_ID_DESCRIPTOR {
        dwSize: size_of::<FILE_ID_DESCRIPTOR>() as u32,
        Type: ExtendedFileIdType,
        Anonymous: FILE_ID_DESCRIPTOR_0 {
            ExtendedFileId: FILE_ID_128 {
                Identifier: id.to_le_bytes(),
            },
        },
    };
    // SAFETY: `volume` is the caller's open handle; `descriptor` is a local with its size set; no security attributes
    // are passed.
    let file = match unsafe {
        OpenFileById(
            volume.0,
            &descriptor,
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            FILE_FLAG_BACKUP_SEMANTICS,
        )
    } {
        Ok(handle) => Handle(handle),
        // Deleted (or never there): out of the index.
        Err(e) if matches!(e.code().0 as u32 & 0xFFFF, 2 | 3 | 87 | 1168) => return Ok(None),
        Err(e) => return Err(os_error(e)),
    };
    let mut basic = FILE_BASIC_INFO::default();
    let mut standard = FILE_STANDARD_INFO::default();
    // SAFETY: `file` was just opened; `basic` and `standard` are locals of the sizes passed, the structures the two
    // classes fill.
    unsafe {
        GetFileInformationByHandleEx(
            file.0,
            FileBasicInfo,
            (&mut basic as *mut FILE_BASIC_INFO).cast(),
            size_of::<FILE_BASIC_INFO>() as u32,
        )
        .map_err(os_error)?;
        GetFileInformationByHandleEx(
            file.0,
            FileStandardInfo,
            (&mut standard as *mut FILE_STANDARD_INFO).cast(),
            size_of::<FILE_STANDARD_INFO>() as u32,
        )
        .map_err(os_error)?;
    }
    let dir = standard.Directory;
    let named = match ids.names.get(&number).cloned() {
        Some(named) => Some(named),
        None => name_from_path(&file, letter, ids),
    };
    let names = named
        .map(|(parent, name)| vec![(make_ref(parent, if parent == ROOT { ROOT_SEQ } else { 1 }), name)])
        .unwrap_or_default();
    Ok(Some(RecordState {
        seq: if number == ROOT { ROOT_SEQ } else { 1 },
        dir,
        attrs: basic.FileAttributes,
        modified: basic.LastWriteTime,
        size: if dir { 0 } else { standard.EndOfFile.max(0) as u64 },
        names,
        ..Default::default()
    }))
}

/// A file's name and folder from its own path, when the journal didn't say.
fn name_from_path(file: &Handle, letter: char, ids: &mut Ids) -> Option<(u32, String)> {
    let mut buf = vec![0u32; 2048];
    // SAFETY: `file` is the caller's open handle; the buffer is the `buf.len() * 4` bytes the call is told, aligned to
    // 4 as an array of `u32`.
    unsafe { GetFileInformationByHandleEx(file.0, FileNameInfo, buf.as_mut_ptr().cast(), (buf.len() * 4) as u32) }
        .ok()?;
    let len = *buf.first()? as usize / 2;
    // SAFETY: the name starts 4 bytes in, after its length (`FILE_NAME_INFO`), aligned for `u16` there; the length is
    // held to the 4094 units the buffer has after those 4 bytes.
    let units = unsafe { std::slice::from_raw_parts(buf.as_ptr().add(1).cast::<u16>(), len.min(4094)) };
    let path = String::from_utf16_lossy(units);
    let (folder, name) = path.rsplit_once('\\')?;
    let folder = open_dir(&format!(r"\\?\{letter}:{}\", folder)).ok()?;
    let mut info = FILE_ID_INFO::default();
    // SAFETY: `folder` was just opened, and `info` is a local of the size passed, the structure `FileIdInfo` fills.
    unsafe {
        GetFileInformationByHandleEx(
            folder.0,
            FileIdInfo,
            (&mut info as *mut FILE_ID_INFO).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    }
    .ok()?;
    Some((ids.number(file_id(&info.FileId)), name.to_string()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn v3(usn: i64, file: u128, parent: u128, reason: u32, name: &str) -> Vec<u8> {
        let units: Vec<u8> = name.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let len = (76 + units.len()).div_ceil(8) * 8;
        let mut r = vec![0u8; len];
        r[0..4].copy_from_slice(&(len as u32).to_le_bytes());
        r[4..6].copy_from_slice(&3u16.to_le_bytes());
        r[8..24].copy_from_slice(&file.to_le_bytes());
        r[24..40].copy_from_slice(&parent.to_le_bytes());
        r[40..48].copy_from_slice(&usn.to_le_bytes());
        r[56..60].copy_from_slice(&reason.to_le_bytes());
        r[68..72].copy_from_slice(&0x20u32.to_le_bytes());
        r[72..74].copy_from_slice(&(units.len() as u16).to_le_bytes());
        r[74..76].copy_from_slice(&76u16.to_le_bytes());
        r[76..76 + units.len()].copy_from_slice(&units);
        r
    }

    #[test]
    fn lists_a_folder_and_reads_its_items_by_id() {
        // NTFS supports the same calls as ReFS, so this reads a temporary folder.
        let dir = std::env::temp_dir().join(format!("shadui-index-refs-{}", std::process::id()));
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("ünï.txt"), b"12345").unwrap();
        let path = fs::canonicalize(&dir).unwrap().to_string_lossy().into_owned();
        let letter = path.strip_prefix(r"\\?\").unwrap().chars().next().unwrap();
        let folder = open_dir(&path).unwrap();

        let (mut found, mut subfolders) = (Vec::new(), Vec::new());
        list(&path, 7, &mut found, &mut subfolders).unwrap();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        let items: Vec<(&str, u64, u128)> = found.iter().map(|f| (f.name.as_str(), f.size, f.parent)).collect();
        assert_eq!(items, [("sub", 0, 7), ("ünï.txt", 5, 7)]);
        assert_eq!(subfolders, [(format!(r"{path}\sub"), found[0].id)]);

        let mut ids = Ids::with_root(1);
        let (sub, file) = (ids.number(found[0].id), ids.number(found[1].id));
        let sub = record_state(&folder, letter, &mut ids, sub).unwrap().unwrap();
        let state = record_state(&folder, letter, &mut ids, file).unwrap().unwrap();
        assert!(sub.dir && sub.size == 0 && sub.names[0].1 == "sub");
        assert!(!state.dir && state.size == 5 && state.names[0].1 == "ünï.txt");
        assert_eq!(state.modified, found[1].modified);
        assert_eq!(state.names[0].0, sub.names[0].0, "both are in the same folder");

        let missing = ids.number(u128::MAX >> 1);
        assert!(record_state(&folder, letter, &mut ids, missing).unwrap().is_none());
        let missing = open_dir(&format!(r"{path}\missing")).map(drop);
        assert_eq!(missing.unwrap_err().kind(), io::ErrorKind::NotFound);
        drop(folder);
        fs::remove_dir_all(&dir).unwrap();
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
        let _ = fs::remove_file(&path);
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
        entries(&raw, r"\\?\R:\", 1, &mut found, &mut subfolders);
        // The zeroes 8 bytes on are not read as another entry, one with no name.
        assert_eq!(found.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["a"]);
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
                ((16, 1), (ROOT as u64, ROOT_SEQ), "src", 10),
                ((17, 1), (16, 1), "main.rs", 11),
                ((17, 1), (16, 1), "main.rs", 12),
                ((17, 1), (16, 1), "lib.rs", 13)
            ]
        );
        assert_eq!(
            ids.names.get(&17),
            Some(&(16, "lib.rs".to_string())),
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
        let _ = fs::remove_file(&path);
    }
}
