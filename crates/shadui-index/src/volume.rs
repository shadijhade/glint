//! Raw access to an NTFS volume (needs an administrator or SYSTEM): one fast sequential read of the
//! whole $MFT, single records read through the file system (current, unlike the disk, whose copy of
//! the MFT can lag a few seconds behind), and the USN change journal. A ReFS volume (a Dev Drive) has
//! no MFT: refs.rs reads it its own way, behind the same calls.

#![deny(clippy::indexing_slicing)]

use crate::le;
use crate::record::{self, Geometry, Parsed, Run};
use crate::refs;
use crate::tree::{Builder, RecordState, Tree, split_ref};
use crate::win::{Handle, os_error, wide};
use rayon::prelude::*;
use std::alloc::{Layout, alloc_zeroed, dealloc};
use std::io;
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::sync::mpsc;
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, MAX_PATH};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_NO_BUFFERING, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetDriveTypeW,
    GetLogicalDrives, GetVolumeInformationW, OPEN_EXISTING, ReadFile,
};
use windows::Win32::System::IO::{CancelIoEx, DeviceIoControl, OVERLAPPED};
use windows::Win32::System::Ioctl::{
    CREATE_USN_JOURNAL_DATA, FSCTL_CREATE_USN_JOURNAL, FSCTL_GET_NTFS_FILE_RECORD, FSCTL_GET_NTFS_VOLUME_DATA,
    FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL, NTFS_FILE_RECORD_INPUT_BUFFER, NTFS_VOLUME_DATA_BUFFER,
    READ_USN_JOURNAL_DATA_V1, USN_JOURNAL_DATA_V0,
};
use windows::core::PCWSTR;

/// Bytes per sequential read of the $MFT.
const CHUNK: u64 = 8 << 20;
const DRIVE_FIXED: u32 = 3;
const ERROR_INVALID_PARAMETER: i32 = 87;
const ERROR_JOURNAL_DELETE_IN_PROGRESS: i32 = 1178;
const ERROR_JOURNAL_NOT_ACTIVE: i32 = 1179;
const ERROR_JOURNAL_ENTRY_DELETED: i32 = 1181;

/// Heap memory aligned for unbuffered reads.
pub struct AlignedBuf {
    ptr: *mut u8,
    layout: Layout,
}

// SAFETY: the buffer is bytes this value alone owns, as a `Vec<u8>` owns its own: nothing about it belongs to one
// thread.
unsafe impl Send for AlignedBuf {}

impl AlignedBuf {
    pub fn new(len: usize) -> Self {
        // 4096 is a power of two, and a read buffer is megabytes: far below the sizes a layout refuses.
        let layout = Layout::from_size_align(len.max(4096), 4096).expect("a read buffer's size fits a layout");
        // SAFETY: the layout's size is at least 4096, never zero.
        let ptr = unsafe { alloc_zeroed(layout) };
        assert!(!ptr.is_null(), "out of memory for a {}-byte read buffer", layout.size());
        AlignedBuf { ptr, layout }
    }
}

impl Deref for AlignedBuf {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        // SAFETY: `ptr` is the `layout.size()` zeroed bytes `new` allocated (it never keeps a null), owned by `self`
        // and borrowed with it.
        unsafe { std::slice::from_raw_parts(self.ptr, self.layout.size()) }
    }
}

impl DerefMut for AlignedBuf {
    fn deref_mut(&mut self) -> &mut [u8] {
        // SAFETY: `ptr` is the `layout.size()` zeroed bytes `new` allocated (it never keeps a null), owned by `self`
        // alone, which is borrowed mutably for as long as the slice.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.layout.size()) }
    }
}

impl Drop for AlignedBuf {
    fn drop(&mut self) {
        // SAFETY: `ptr` and `layout` are the ones `new` allocated with, and nothing borrows the bytes any more.
        unsafe { dealloc(self.ptr, self.layout) }
    }
}

/// A stretch of the $MFT: (offset in the $MFT, offset on disk, length), in bytes.
pub(crate) type Extent = (u64, u64, u64);

/// Where the journal stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Journal {
    pub id: u64,
    pub first_usn: i64,
    pub next_usn: i64,
}

#[derive(Debug)]
pub enum JournalError {
    /// The records we needed are gone: the journal wrapped past them, or was deleted or recreated.
    Lost,
    Io(io::Error),
}

pub struct Volume {
    handle: Handle,
    pub letter: char,
    pub geometry: Geometry,
    pub serial: u64,
    /// How much of the $MFT holds records (the rest was never written).
    mft_valid: u64,
    /// A ReFS volume's record numbers for its 128-bit file ids (refs.rs); None on NTFS.
    refs: Option<std::sync::Mutex<refs::Ids>>,
}

/// The file system a drive letter's volume has ("NTFS", "ReFS"…).
fn file_system(letter: char) -> Option<String> {
    let root = wide(format!(r"{letter}:\"));
    let mut fs = [0u16; MAX_PATH as usize + 1];
    // SAFETY: `root` ends in a NUL and outlives the call; the buffer goes as a slice, with its length.
    unsafe { GetVolumeInformationW(PCWSTR(root.as_ptr()), None, None, None, None, Some(&mut fs)) }.ok()?;
    Some(String::from_utf16_lossy(&fs).trim_end_matches('\0').to_string())
}

/// Local fixed drives the index reads, by letter: NTFS, and ReFS (Dev Drives).
pub fn fixed_indexed_drives() -> Vec<char> {
    // SAFETY: the call takes nothing and returns a bit mask.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (b'A' + i) as char)
        .filter(|&letter| {
            let root = wide(format!(r"{letter}:\"));
            // SAFETY: `root` ends in a NUL and outlives the call.
            if unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) } != DRIVE_FIXED {
                return false;
            }
            matches!(file_system(letter).as_deref(), Some("NTFS" | "ReFS"))
        })
        .collect()
}

impl Volume {
    pub fn open(letter: char) -> io::Result<Volume> {
        let path = wide(format!(r"\\.\{letter}:"));
        // SAFETY: `path` ends in a NUL and outlives the call; no security attributes and no template are passed.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_NO_BUFFERING,
                None,
            )
        }
        .map_err(os_error)?;
        let handle = Handle(handle);
        let mut data = NTFS_VOLUME_DATA_BUFFER::default();
        // SAFETY: `NTFS_VOLUME_DATA_BUFFER` is integers alone (five of 64 bits, four of 32, five of 64): 96 bytes
        // with no padding.
        let bytes = unsafe { as_bytes_mut(&mut data) };
        if let Err(e) = ioctl(&handle, FSCTL_GET_NTFS_VOLUME_DATA, NO_INPUT, bytes) {
            if file_system(letter).as_deref() != Some("ReFS") {
                return Err(e);
            }
            let root = wide(format!(r"{letter}:\"));
            let mut serial = 0u32;
            // SAFETY: `root` ends in a NUL and outlives the call; `serial` is a local the call writes.
            unsafe { GetVolumeInformationW(PCWSTR(root.as_ptr()), None, Some(&mut serial), None, None, None) }
                .map_err(os_error)?;
            let geometry = Geometry {
                bytes_per_sector: 0,
                bytes_per_cluster: 0,
                record_size: 0,
                mft_lcn: 0,
                total_sectors: 0,
            };
            return Ok(Volume {
                handle,
                letter,
                geometry,
                serial: serial as u64,
                mft_valid: 0,
                refs: Some(std::sync::Mutex::new(refs::Ids::default())),
            });
        }
        let geometry = Geometry {
            bytes_per_sector: data.BytesPerSector,
            bytes_per_cluster: data.BytesPerCluster,
            record_size: data.BytesPerFileRecordSegment,
            mft_lcn: data.MftStartLcn as u64,
            total_sectors: data.NumberSectors as u64,
        };
        if geometry.record_size < 1024 || !geometry.record_size.is_power_of_two() || geometry.bytes_per_cluster == 0 {
            return Err(io::Error::other(format!("unexpected NTFS geometry {geometry:?}")));
        }
        Ok(Volume {
            handle,
            letter,
            geometry,
            serial: data.VolumeSerialNumber as u64,
            mft_valid: data.MftValidDataLength as u64,
            refs: None,
        })
    }

    /// Whether it's a ReFS volume (read by refs.rs).
    pub fn is_refs(&self) -> bool {
        self.refs.is_some()
    }

    /// A ReFS volume's record numbers, saved next to its snapshot.
    pub fn save_ids(&self, path: &Path) -> io::Result<()> {
        match &self.refs {
            Some(ids) => ids.lock().unwrap_or_else(|e| e.into_inner()).save(path),
            None => Ok(()),
        }
    }

    /// Reads back a ReFS volume's record numbers with its snapshot; false when they aren't there (the
    /// snapshot can't be used without them).
    pub fn load_ids(&self, path: &Path) -> bool {
        match (&self.refs, refs::Ids::load(path)) {
            (Some(ids), Ok(loaded)) => {
                *ids.lock().unwrap_or_else(|e| e.into_inner()) = loaded;
                true
            }
            (Some(_), Err(_)) => false,
            (None, _) => true,
        }
    }

    /// Reads `buf.len()` bytes at `offset` (both sector-aligned, as unbuffered reads require).
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let mut overlapped = OVERLAPPED::default();
        overlapped.Anonymous.Anonymous.Offset = offset as u32;
        overlapped.Anonymous.Anonymous.OffsetHigh = (offset >> 32) as u32;
        let mut read = 0;
        // SAFETY: the volume isn't opened for overlapped I/O, so the read is over when the call returns: `overlapped`
        // only says where to read. The buffer goes as a slice and `read` is a local.
        unsafe { ReadFile(self.handle.0, Some(buf), Some(&mut read), Some(&mut overlapped)) }.map_err(os_error)?;
        if read as usize != buf.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "short read from the volume",
            ));
        }
        Ok(())
    }

    fn cluster(&self) -> u64 {
        self.geometry.bytes_per_cluster as u64
    }

    /// Reads `buf.len()` bytes at any `offset`. Unbuffered reads must be aligned, so this reads whole units (a
    /// cluster, or 4 KB if that is larger) and copies the requested bytes out of them.
    fn read_bytes(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let unit = self.cluster().max(4096);
        let before = offset % unit;
        let len = (before + buf.len() as u64).div_ceil(unit) * unit;
        let mut units = AlignedBuf::new(len as usize);
        self.read_at(offset - before, &mut units)?;
        let bytes = units.get(before as usize..before as usize + buf.len());
        buf.copy_from_slice(bytes.ok_or_else(past_the_buffer)?);
        Ok(())
    }

    /// Where the $MFT's bytes are on disk, and its size.
    fn mft_layout(&self) -> io::Result<(Vec<Extent>, u64)> {
        let record_size = self.geometry.record_size as usize;
        let start = self.geometry.mft_lcn * self.cluster();
        let mut first = vec![0; record_size];
        self.read_bytes(start, &mut first)?;
        if !record::apply_fixups(&mut first, true) {
            if let Ok(Some(mut fs_first)) = self.file_record(0) {
                if record::apply_fixups(&mut fs_first, false) {
                    first = fs_first;
                } else {
                    return Err(io::Error::other("the $MFT's own record is damaged"));
                }
            } else {
                return Err(io::Error::other("the $MFT's own record is damaged"));
            }
        }
        let mut extents = record::data_extents(&first);
        // A very fragmented $MFT continues its run list in extension records named by its
        // attribute list; those records lie in the part of the $MFT already mapped (or are read
        // directly through the file system driver).
        if let Some(parsed) = record::parse(&mut first.clone(), false) {
            let list = match parsed.attribute_list {
                Some(record::AttributeList::Resident(list)) => Some(list),
                Some(record::AttributeList::NonResident { runs, size }) => Some(self.read_runs(&runs, size)?),
                None => None,
            };
            if let Some(list) = list {
                let mut pending = record::extension_records(&list, 0);
                // First try reading each extension record via the NTFS driver, which works even when
                // the base $DATA extent itself was moved into an extension record (e.g. record 15).
                pending.retain(|&number| {
                    if let Ok(Some(mut ext)) = self.file_record(number)
                        && record::apply_fixups(&mut ext, false)
                    {
                        if extends_mft(&ext) {
                            extents.extend(record::data_extents(&ext));
                        }
                        return false;
                    }
                    true
                });
                // Fallback for records not returned by the driver: resolve iteratively as extents grow.
                loop {
                    let before = pending.len();
                    let layout = self.byte_extents(&extents);
                    pending.retain(|&number| {
                        let at = number * record_size as u64;
                        let disk_offset = layout
                            .iter()
                            .find(|&&(from, _, len)| at >= from && at < from + len)
                            .map(|&(from, disk, _)| disk + (at - from))
                            .or_else(|| (number < 16).then_some(start + at));
                        let Some(offset) = disk_offset else { return true };
                        let mut ext = vec![0; record_size];
                        if self.read_bytes(offset, &mut ext).is_err() {
                            return true;
                        }
                        if record::apply_fixups(&mut ext, true) && extends_mft(&ext) {
                            extents.extend(record::data_extents(&ext));
                        }
                        false
                    });
                    if pending.is_empty() || pending.len() == before {
                        break;
                    }
                }
            }
        }
        extents.sort_by_key(|e| e.0);
        let bytes = self.byte_extents(&extents);
        let size = extents
            .iter()
            .find_map(|e| e.1)
            .ok_or_else(|| io::Error::other("the $MFT has no size"))?;
        // Every record must be mapped: a hole would leave its records out of the index without a word.
        let wanted = size.min(if self.mft_valid > 0 { self.mft_valid } else { size });
        let mut mapped = 0;
        for &(at, _, len) in &bytes {
            if at > mapped {
                break;
            }
            mapped = mapped.max(at + len);
        }
        if mapped < wanted {
            return Err(io::Error::other("part of the $MFT can't be found"));
        }
        Ok((bytes, size))
    }

    fn byte_extents(&self, extents: &[(u64, Option<u64>, Vec<Run>)]) -> Vec<Extent> {
        byte_extents(self.cluster(), extents)
    }

    /// Fills `buf` with the $MFT's bytes from `start`, whichever extents they're in.
    fn read_mft(&self, layout: &[Extent], start: u64, buf: &mut [u8]) -> io::Result<()> {
        let end = start + buf.len() as u64;
        let covered: u64 = layout
            .iter()
            .map(|&(at, _, len)| (at + len).min(end).saturating_sub(at.max(start)))
            .sum();
        if covered < buf.len() as u64 {
            buf.fill(0); // holes must not keep the last chunk's records
        }
        for &(at, disk, len) in layout {
            let (from, to) = (at.max(start), (at + len).min(end));
            if from < to {
                let offset = disk + (from - at);
                let dst = buf.get_mut((from - start) as usize..(to - start) as usize);
                let dst = dst.ok_or_else(past_the_buffer)?;
                // Unbuffered reads on 4Kn drives require 4096-byte buffer, offset, and length alignment.
                if (from - start).is_multiple_of(4096) && dst.len().is_multiple_of(4096) && offset.is_multiple_of(4096)
                {
                    self.read_at(offset, dst)?;
                } else {
                    self.read_bytes(offset, dst)?;
                }
            }
        }
        Ok(())
    }

    /// Reads every record of the $MFT in one sequential pass (parsing in parallel while the next
    /// chunk is read) and builds the index. `progress` gets (records read, records in all) and
    /// returns false to stop.
    pub fn scan(&self, progress: &(dyn Fn(u64, u64) -> bool + Sync)) -> io::Result<Tree> {
        if let Some(ids) = &self.refs {
            let (tree, found) = refs::scan(self.letter, progress)?;
            *ids.lock().unwrap_or_else(|e| e.into_inner()) = found;
            return Ok(tree);
        }
        let (layout, size) = self.mft_layout()?;
        let record_size = self.geometry.record_size as u64;
        let total = size.min(if self.mft_valid > 0 { self.mft_valid } else { size }) / record_size;
        let end = total * record_size;
        let unit = self.cluster().max(record_size).max(4096);
        let piece = (CHUNK / unit).max(1) * unit;
        let pieces: Vec<(u64, u64)> = (0..end.div_ceil(piece))
            .map(|i| (i * piece, (end - i * piece).min(piece)))
            .collect();
        let mut builder = Builder::new(total as usize);
        // Records with the FILE signature that didn't parse (torn mid-write on a busy drive), reread
        // through the file system once the pass is done.
        let mut torn = Vec::new();

        std::thread::scope(|scope| {
            let (full_tx, full_rx) = mpsc::sync_channel::<io::Result<(u64, AlignedBuf, usize)>>(2);
            let (free_tx, free_rx) = mpsc::channel::<AlignedBuf>();
            for _ in 0..3 {
                let _ = free_tx.send(AlignedBuf::new(piece as usize));
            }
            let layout = &layout;
            scope.spawn(move || {
                for (start, len) in pieces {
                    let Ok(mut buf) = free_rx.recv() else { return };
                    let read = len.div_ceil(unit) * unit;
                    let result = buf
                        .get_mut(..read as usize)
                        .ok_or_else(past_the_buffer)
                        .and_then(|piece| self.read_mft(layout, start, piece))
                        .map(|()| (start, buf, len as usize));
                    let failed = result.is_err();
                    if full_tx.send(result).is_err() || failed {
                        return;
                    }
                }
            });
            for item in full_rx {
                let (start, mut buf, len) = item?;
                let first = start / record_size;
                let parsed: Vec<Option<Parsed>> = buf
                    .get_mut(..len)
                    .ok_or_else(past_the_buffer)?
                    .par_chunks_mut(record_size as usize)
                    .map(|r| record::parse(r, true))
                    .collect();
                for (i, parsed) in parsed.into_iter().enumerate() {
                    let number = first + i as u64;
                    if let Some(parsed) = parsed {
                        merge(&mut builder, number, parsed);
                    } else if buf.get(i * record_size as usize..i * record_size as usize + 4) == Some(b"FILE") {
                        torn.push(number);
                    }
                }
                let _ = free_tx.send(buf);
                if !progress((first + (len as u64 / record_size)).min(total), total) {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
                }
            }
            Ok::<(), io::Error>(())
        })?;
        // Known limit: a damaged $MFT can have many; past 10,000 the rest stay out (each costs a read).
        for number in torn.into_iter().take(10_000) {
            if let Some(parsed) = self
                .file_record(number)
                .ok()
                .flatten()
                .and_then(|mut clean| record::parse(&mut clean, false))
            {
                merge(&mut builder, number, parsed);
            }
        }
        Ok(builder.finish())
    }

    /// A record as the file system has it now (not the possibly older copy on disk). None when it
    /// isn't in use.
    fn file_record(&self, number: u64) -> io::Result<Option<Vec<u8>>> {
        let input = NTFS_FILE_RECORD_INPUT_BUFFER {
            FileReferenceNumber: number as i64,
        };
        // The output header is 12 bytes; Windows wants room for its padded size plus a record.
        let mut out = vec![0u8; 16 + self.geometry.record_size as usize];
        let len = ioctl(&self.handle, FSCTL_GET_NTFS_FILE_RECORD, Some(&input), &mut out)?;
        // For a record not in use, NTFS answers with the closest one before it that is.
        let (Some(returned), Some(size)) = (le::u64_at(&out, 0), le::u32_at(&out, 8)) else {
            return Ok(None);
        };
        let (returned, size) = (returned & 0xFFFF_FFFF_FFFF, size as usize);
        if returned != number || len < 12 {
            return Ok(None);
        }
        Ok(out.get(12..(12 + size).min(len)).map(<[u8]>::to_vec))
    }

    /// What record `number` holds now: None for a deleted file (or one the index doesn't keep).
    pub fn record_state(&self, number: u32) -> io::Result<Option<RecordState>> {
        if let Some(ids) = &self.refs {
            return refs::record_state(
                &self.handle,
                self.letter,
                &mut ids.lock().unwrap_or_else(|e| e.into_inner()),
                number,
            );
        }
        let Some(mut bytes) = self.file_record(number as u64)? else {
            return Ok(None);
        };
        let Some(parsed) = record::parse(&mut bytes, false).filter(|p| p.in_use && p.base == 0) else {
            return Ok(None);
        };
        let mut state = RecordState {
            seq: parsed.seq,
            dir: parsed.dir,
            attrs: parsed.attrs,
            modified: parsed.modified.unwrap_or(0),
            size: parsed.size.unwrap_or(0),
            names: parsed.names.into_iter().map(|n| (n.parent, n.name)).collect(),
            tags: parsed.tags,
            label: parsed.label,
            comment: parsed.comment,
            far: parsed.far,
        };
        let mut size = parsed.size;
        // Names and the data stream can sit in extension records, listed in the attribute list.
        let list = match parsed.attribute_list {
            Some(record::AttributeList::Resident(list)) => Some(list),
            Some(record::AttributeList::NonResident { runs, size }) => Some(self.read_runs(&runs, size)?),
            None => None,
        };
        for ext in list
            .map(|l| record::extension_records(&l, number as u64))
            .unwrap_or_default()
        {
            let Some(mut bytes) = self.file_record(ext)? else {
                continue;
            };
            let Some(parsed) = record::parse(&mut bytes, false) else {
                continue;
            };
            if !parsed.in_use || split_ref(parsed.base).0 != number as u64 {
                continue;
            }
            state.names.extend(parsed.names.into_iter().map(|n| (n.parent, n.name)));
            size = size.or(parsed.size);
            state.tags = state.tags.take().or(parsed.tags);
            state.label = state.label.take().or(parsed.label);
            state.comment = state.comment.take().or(parsed.comment);
            state.far |= parsed.far;
        }
        state.size = size.unwrap_or(0);
        Ok(Some(state))
    }

    /// The bytes of a non-resident attribute.
    fn read_runs(&self, runs: &[Run], size: u64) -> io::Result<Vec<u8>> {
        // Only attribute lists are read this way, and NTFS keeps those under 256 KiB.
        if size > 256 << 10 {
            return Err(io::Error::other("an attribute list is too big"));
        }
        let mut out = Vec::new();
        for run in runs {
            if out.len() as u64 >= size || run.clusters > (64 << 20) / self.cluster() {
                break;
            }
            let len = (run.clusters * self.cluster()) as usize;
            match run.lcn {
                Some(lcn) => {
                    let at = lcn
                        .checked_mul(self.cluster())
                        .ok_or_else(|| io::Error::other("an attribute list lies past any volume's end"))?;
                    let mut bytes = vec![0; len];
                    self.read_bytes(at, &mut bytes)?;
                    out.extend(bytes);
                }
                None => out.resize(out.len() + len, 0),
            }
        }
        out.truncate(size as usize);
        Ok(out)
    }

    /// The journal's position, or None when the volume has none.
    pub fn journal(&self) -> io::Result<Option<Journal>> {
        let mut data = USN_JOURNAL_DATA_V0::default();
        // SAFETY: `USN_JOURNAL_DATA_V0` is seven 64-bit integers, with no padding.
        let bytes = unsafe { as_bytes_mut(&mut data) };
        match ioctl(&self.handle, FSCTL_QUERY_USN_JOURNAL, NO_INPUT, bytes) {
            Ok(_) => Ok(Some(Journal {
                id: data.UsnJournalID,
                first_usn: data.FirstUsn,
                next_usn: data.NextUsn,
            })),
            Err(e)
                if matches!(
                    e.raw_os_error(),
                    Some(ERROR_JOURNAL_NOT_ACTIVE | ERROR_JOURNAL_DELETE_IN_PROGRESS)
                ) =>
            {
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    /// Turns the journal on, with Windows' own default size (32 MiB). That changes the volume, so it
    /// takes a handle with write access.
    pub fn create_journal(&self) -> io::Result<()> {
        let path = wide(format!(r"\\.\{}:", self.letter));
        // SAFETY: `path` ends in a NUL and outlives the call; no security attributes and no template are passed.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            )
        }
        .map_err(os_error)?;
        let input = CREATE_USN_JOURNAL_DATA {
            MaximumSize: 32 << 20,
            AllocationDelta: 8 << 20,
        };
        ioctl(&Handle(handle), FSCTL_CREATE_USN_JOURNAL, Some(&input), &mut []).map(|_| ())
    }

    /// A second handle on the volume for waiting on the journal (`Waiter`): a blocking read holds its handle's
    /// file object, so it can't share the one the index reads records through.
    pub fn waiter(&self) -> io::Result<Waiter> {
        let path = wide(format!(r"\\.\{}:", self.letter));
        // SAFETY: `path` ends in a NUL and outlives the call; no security attributes and no template are passed.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(path.as_ptr()),
                GENERIC_READ.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                Default::default(),
                None,
            )
        }
        .map_err(os_error)?;
        Ok(Waiter { handle: Handle(handle) })
    }

    /// Reads journal records from `start` into `buf`; returns the bytes filled (the next USN, then
    /// records, as `usn::parse_page` takes them).
    pub fn read_journal(&self, start: i64, id: u64, buf: &mut [u8]) -> Result<usize, JournalError> {
        let input = READ_USN_JOURNAL_DATA_V1 {
            StartUsn: start,
            ReasonMask: u32::MAX,
            ReturnOnlyOnClose: 0,
            Timeout: 0,
            BytesToWaitFor: 0,
            UsnJournalID: id,
            MinMajorVersion: 2,
            MaxMajorVersion: 3,
        };
        let len =
            ioctl(&self.handle, FSCTL_READ_USN_JOURNAL, Some(&input), buf).map_err(|e| match e.raw_os_error() {
                Some(
                    ERROR_JOURNAL_ENTRY_DELETED
                    | ERROR_JOURNAL_DELETE_IN_PROGRESS
                    | ERROR_JOURNAL_NOT_ACTIVE
                    | ERROR_INVALID_PARAMETER,
                ) => JournalError::Lost,
                _ => JournalError::Io(e),
            })?;
        // ReFS writes 128-bit ids (USN_RECORD_V3): the index reads them as its own record numbers.
        Ok(match &self.refs {
            Some(ids) => refs::translate_page(buf, len, &mut ids.lock().unwrap_or_else(|e| e.into_inner())),
            None => len,
        })
    }
}

/// A volume handle that waits for the journal to have something new, and can be told to stop waiting from
/// another thread.
pub struct Waiter {
    handle: Handle,
}

impl Waiter {
    /// Blocks until the journal has a record at or after `start` (at once if it has), then returns the bytes
    /// read into `buf` (the next USN, and whatever records fit). An error also ends the wait: the journal went
    /// away, its records at `start` were deleted, the volume left, or `cancel` was called.
    pub fn wait(&self, start: i64, id: u64, buf: &mut [u8]) -> io::Result<usize> {
        let input = READ_USN_JOURNAL_DATA_V1 {
            StartUsn: start,
            ReasonMask: u32::MAX,
            ReturnOnlyOnClose: 0,
            // 0 with a byte count to wait for: no time-out.
            Timeout: 0,
            BytesToWaitFor: 1,
            UsnJournalID: id,
            MinMajorVersion: 2,
            MaxMajorVersion: 3,
        };
        ioctl(&self.handle, FSCTL_READ_USN_JOURNAL, Some(&input), buf)
    }

    /// Ends a `wait` in progress on another thread (its call fails with ERROR_OPERATION_ABORTED). One that
    /// hasn't begun yet isn't caught: the caller repeats it until the thread has stopped.
    pub fn cancel(&self) {
        // SAFETY: the handle is open as long as `self` is; cancelling with no overlapped is for every
        // request the process has pending on it.
        let _ = unsafe { CancelIoEx(self.handle.0, None) };
    }
}

/// The error for a range outside a read buffer.
fn past_the_buffer() -> io::Error {
    io::Error::other("a read went past its buffer")
}

/// Where a file's extents lie in bytes, from its runs in clusters of `cluster` bytes (sparse runs take room in
/// the file and none on the disk). Every extent ends inside what a u64 can say, in the file and on the disk: a
/// run that would not is damage, and it and the runs after it map nothing (the hole fails the scan, as any hole
/// in the $MFT does).
pub(crate) fn byte_extents(cluster: u64, extents: &[(u64, Option<u64>, Vec<Run>)]) -> Vec<Extent> {
    let mut out = Vec::new();
    for (vcn, _, runs) in extents {
        let Some(mut at) = vcn.checked_mul(cluster) else {
            continue;
        };
        for run in runs {
            let Some((len, end)) = run
                .clusters
                .checked_mul(cluster)
                .and_then(|len| Some((len, at.checked_add(len)?)))
            else {
                break;
            };
            if let Some(lcn) = run.lcn {
                let Some(disk) = lcn.checked_mul(cluster).filter(|disk| disk.checked_add(len).is_some()) else {
                    break;
                };
                out.push((at, disk, len));
            }
            at = end;
        }
    }
    out
}

/// Whether an extension record belongs to the $MFT itself (record 0), so its $DATA runs are the
/// $MFT's: a damaged attribute list mustn't map in some other file's.
pub(crate) fn extends_mft(record: &[u8]) -> bool {
    record::header(record).is_some_and(|h| split_ref(h.base).0 == 0)
}

/// Adds one scanned record to the index being built: a base record as itself, an extension record's
/// names and data size to its base record.
pub(crate) fn merge(builder: &mut Builder, number: u64, parsed: Parsed) {
    if !parsed.in_use || number >= u32::MAX as u64 {
        return;
    }
    let owner = if parsed.base == 0 {
        let number = number as u32;
        builder.record(
            number,
            parsed.seq,
            parsed.dir,
            parsed.attrs,
            parsed.modified.unwrap_or(0),
        );
        number
    } else {
        match split_ref(parsed.base).0 {
            base if base < u32::MAX as u64 => base as u32,
            _ => return,
        }
    };
    if let Some(size) = parsed.size {
        builder.size(owner, size);
    }
    if let Some(tags) = parsed.tags {
        builder.tags(owner, tags);
    }
    if let Some(label) = parsed.label {
        builder.label(owner, label);
    }
    if let Some(comment) = parsed.comment {
        builder.comment(owner, comment);
    }
    if parsed.far {
        builder.far(owner);
    }
    for name in parsed.names {
        builder.name(owner, name.parent, &name.name);
    }
}

/// A structure Windows fills in, as the bytes it writes.
///
/// # Safety
/// `T` must be made of integers alone, with no padding between or after them: any bytes at all are then a `T`.
unsafe fn as_bytes_mut<T>(value: &mut T) -> &mut [u8] {
    // SAFETY: the bytes are `value`'s own, borrowed for as long as it is; by this function's contract every one of
    // them is initialized, and whatever is written to them leaves a valid `T`.
    unsafe { std::slice::from_raw_parts_mut(value as *mut T as *mut u8, size_of::<T>()) }
}

/// For an [`ioctl`] that takes no input.
const NO_INPUT: Option<&()> = None;

/// DeviceIoControl on a synchronous handle, its input a structure (or [`NO_INPUT`]); returns the bytes written to
/// `output`.
fn ioctl<I>(handle: &Handle, code: u32, input: Option<&I>, output: &mut [u8]) -> io::Result<usize> {
    let mut returned = 0u32;
    // SAFETY: the input is a live structure, passed by its address and its size: Windows reads it as it is, and no
    // slice of bytes is made of it here (a structure's padding isn't bytes Rust may read). The output goes with its
    // slice's length, and with no `OVERLAPPED` on a synchronous handle the call is over when it returns.
    unsafe {
        DeviceIoControl(
            handle.0,
            code,
            input.map(|input| (input as *const I).cast()),
            input.map_or(0, |_| size_of::<I>() as u32),
            (!output.is_empty()).then_some(output.as_mut_ptr().cast()),
            output.len() as u32,
            Some(&mut returned),
            None,
        )
    }
    .map_err(os_error)?;
    Ok(returned as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::tests::RecordBuilder;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::IntoRawHandle;
    use windows::Win32::Foundation::HANDLE;

    /// Writes `disk` to a file, opens it with the flags a drive is opened with, and passes it to `work` as a volume
    /// with 1 KB clusters and records.
    fn with_volume<T>(tag: &str, disk: &[u8], mft_lcn: u64, work: impl FnOnce(&Volume) -> T) -> T {
        let path = std::env::temp_dir().join(format!("shadui-index-volume-{tag}-{}", std::process::id()));
        std::fs::write(&path, disk).unwrap();
        let file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_NO_BUFFERING.0)
            .open(&path)
            .unwrap();
        let volume = Volume {
            handle: Handle(HANDLE(file.into_raw_handle())),
            letter: 'T',
            geometry: Geometry {
                bytes_per_sector: 512,
                bytes_per_cluster: 1024,
                record_size: 1024,
                mft_lcn,
                total_sectors: 0,
            },
            serial: 0,
            mft_valid: 0,
            refs: None,
        };
        let result = work(&volume);
        drop(volume);
        std::fs::remove_file(&path).unwrap();
        result
    }

    #[test]
    fn reads_bytes_at_any_offset() {
        let disk: Vec<u8> = (0..64 << 10).map(|i| (i % 251) as u8).collect();
        with_volume("bytes", &disk, 0, |volume| {
            for (offset, len) in [
                (0, 1),
                (0, 4096),
                (1024, 1024),
                (4095, 2),
                (5120, 9000),
                (60 << 10, 4096),
            ] {
                let mut bytes = vec![0; len];
                volume.read_bytes(offset as u64, &mut bytes).unwrap();
                assert!(bytes == disk[offset..offset + len], "{len} bytes at {offset}");
            }
            // Reading past the end is an error.
            for offset in [64 << 10, (64 << 10) - 1] {
                assert!(volume.read_bytes(offset, &mut [0; 1024]).is_err());
            }
        });
    }

    /// Encodes `runs`, given as (first cluster on the disk, number of clusters), as mapping pairs.
    fn mapping(runs: &[(u64, u64)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut last = 0;
        for &(lcn, clusters) in runs {
            out.push(0x32);
            out.extend_from_slice(&(clusters as u16).to_le_bytes());
            out.extend_from_slice(&(lcn as i32 - last).to_le_bytes()[..3]);
            last = lcn as i32;
        }
        out.push(0);
        out
    }

    #[test]
    fn scans_a_fragmented_mft() {
        const ROOT: u64 = 5 | 5 << 48;
        const RECORDS: u64 = 9_000; // more than one read of `CHUNK`
        // When the tests run elevated, NTFS might accept `FSCTL_GET_NTFS_FILE_RECORD` on this file and return a
        // record of the real drive. Records 16 to 23 are normally unused there, so neither of these is found.
        const EXTENSION: u64 = 20;
        const TORN: u64 = 22;
        // Each extent as (first record, first cluster on the disk, number of clusters). Only the third is aligned
        // to 4 KB. The extension record lists the last two, and is itself in the first.
        let extents = [(0, 7, 34), (34, 4_103, 4_966), (5_000, 44, 3_192), (8_192, 9_074, 808)];
        let runs = |from: usize, to: usize| {
            let runs: Vec<(u64, u64)> = extents[from..to].iter().map(|&(_, lcn, n)| (lcn, n)).collect();
            mapping(&runs)
        };
        let record = |number: u64| match number {
            0 => RecordBuilder::new(1024, 1, 1, 0)
                .attribute_list(&[(record::ATTR_DATA, 0), (record::ATTR_DATA, EXTENSION | 1 << 48)])
                .file_name(ROOT, 3, "$MFT")
                .data_runs("", 0, RECORDS * 1024, &runs(0, 2))
                .build(),
            5 => RecordBuilder::new(1024, 5, 3, 0).file_name(ROOT, 3, ".").build(),
            EXTENSION => RecordBuilder::new(1024, 1, 1, 1 << 48)
                .data_runs("", 5_000, 0, &runs(2, 4))
                .build(),
            n => RecordBuilder::new(1024, 1, 1, 0)
                .file_name(ROOT, 1, &format!("{n}.txt"))
                .data(&[0; 8][..n as usize % 8])
                .build(),
        };
        let mut disk = vec![0xEE; 9_900 * 1024];
        for (first, lcn, count) in extents {
            for i in 0..count {
                let at = (lcn + i) as usize * 1024;
                disk[at..at + 1024].copy_from_slice(&record(first + i));
                if first + i == TORN {
                    disk[at + 1022] ^= 1;
                }
            }
        }
        let tree = with_volume("scan", &disk, 7, |volume| volume.scan(&|_, _| true)).unwrap();
        for n in crate::tree::FIRST_USER_RECORD..RECORDS as u32 {
            let names: Vec<&str> = tree.links_of(n).map(|id| tree.name(id)).collect();
            if matches!(u64::from(n), EXTENSION | TORN) {
                assert!(names.is_empty(), "record {n}: {names:?}");
            } else {
                assert_eq!(names, [format!("{n}.txt")]);
                assert_eq!(tree.rec(n).unwrap().size(), u64::from(n) % 8);
            }
        }
    }

    #[test]
    fn runs_that_end_past_a_u64_map_nothing() {
        // A record the `mft_record` fuzz target found: its data is said to start at a cluster whose byte offset
        // no u64 holds. The entry checks every extent it is given.
        crate::fuzzing::mft_record(include_bytes!("../tests/data/fuzz/mft-record-vcn-overflow.bin"));
        let run = |lcn, clusters| Run { lcn, clusters };
        let extents = [
            // The extent's own start doesn't fit.
            (u64::MAX, None, vec![run(Some(1), 1)]),
            // The second run's length doesn't: it and the run after it are left out.
            (
                0,
                Some(8192),
                vec![run(Some(4), 2), run(None, u64::MAX), run(Some(9), 1)],
            ),
            // The place on the disk doesn't.
            (2, None, vec![run(Some(u64::MAX), 1)]),
        ];
        assert_eq!(byte_extents(4096, &extents), [(0, 4 * 4096, 2 * 4096)]);
    }
}
