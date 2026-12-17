//! Reading cabinet files (.cab), Windows' own archive format: drivers, updates, and the files inside
//! MSI packages. A cabinet holds folders, each one compressed stream made of data blocks of up to
//! 32 KB (stored, MSZIP or LZX), and files, each a name and a place in one folder's stream.
//!
//! Glint reads cabinets itself rather than with the cab crate, which starts a folder over for every
//! file it reads: quadratic for the thousands of files in an MSI's cabinet. Here a folder is read
//! once, front to back, for everything wanted from it, like a solid 7z block.

use super::read::{LocalTime, zip_name};
use super::tree::{Item, UNREADABLE};
use super::{Damage, Failure, Unreadable};
use std::io::{self, Read, Seek, SeekFrom};

/// What a data block holds at most, decompressed.
const MAX_BLOCK: usize = 32 << 10;
/// The longest name read for a file (the format allows 256 bytes) or a cabinet (in a split set).
const MAX_NAME: usize = 1024;
/// MSZIP keeps the last 32 KB as each block's history.
const MSZIP_HISTORY: usize = 32 << 10;

const PREV_CABINET: u16 = 0x0001;
const NEXT_CABINET: u16 = 0x0002;
const RESERVE_PRESENT: u16 = 0x0004;
const NAME_IS_UTF8: u16 = 0x0080;

/// Whether `head` starts like a cabinet: "MSCF" and four zero bytes.
pub(super) fn is_cabinet(head: &[u8]) -> bool {
    head.starts_with(b"MSCF\0\0\0\0")
}

/// How a folder is compressed: the low four bits of its type, and LZX's window in bits 8 to 12.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Method {
    Stored,
    MsZip,
    Quantum,
    Lzx(u8),
    Unknown(u16),
}

impl Method {
    fn of(kind: u16) -> Method {
        match kind & 0x000F {
            0 => Method::Stored,
            1 => Method::MsZip,
            2 => Method::Quantum,
            3 => Method::Lzx(((kind >> 8) & 0x1F) as u8),
            _ => Method::Unknown(kind),
        }
    }

    /// Why Glint can't decompress it, if it can't.
    fn problem(self) -> Option<Failure> {
        match self {
            Method::Stored | Method::MsZip | Method::Lzx(15..=21) => None,
            other => Some(other.unsupported()),
        }
    }

    /// The failure that says Glint can't decompress it, naming it.
    fn unsupported(self) -> Failure {
        Failure::Unsupported(match self {
            Method::Stored => "no compression".into(),
            Method::MsZip => "MSZIP".into(),
            Method::Lzx(bits) => format!("LZX with a {bits}-bit window"),
            Method::Quantum => "Quantum".into(),
            Method::Unknown(kind) => format!("cabinet compression type {kind}"),
        })
    }
}

pub(super) struct Folder {
    /// Where its first data block is, and how many it has.
    data_at: u64,
    blocks: u16,
    pub method: Method,
    /// What its blocks take in the cabinet, and what its files add up to once decompressed.
    pub packed: u64,
    pub unpacked: u64,
}

/// A file: what the tree shows of it, and where its bytes are in which folder's stream.
pub(super) struct CabFile {
    pub item: Item,
    pub folder: usize,
    pub offset: u64,
    pub problem: Option<Failure>,
}

pub(super) struct Cabinet {
    pub folders: Vec<Folder>,
    pub files: Vec<CabFile>,
    /// Bytes each data block keeps before its data, as the cabinet's header says.
    block_reserve: u8,
}

/// The little-endian `u16` at `AT` in `b`. The place and the buffer's size are constants, so a number that would run
/// past the buffer fails the build.
#[expect(
    clippy::indexing_slicing,
    reason = "the check made when the code is built keeps both bytes inside `b`"
)]
fn le16<const AT: usize, const N: usize>(b: &[u8; N]) -> u16 {
    const { assert!(AT + 2 <= N, "the number runs past the buffer") };
    u16::from_le_bytes([b[AT], b[AT + 1]])
}

/// The little-endian `u32` at `AT` in `b`, checked when built as [`le16`] is.
#[expect(
    clippy::indexing_slicing,
    reason = "the check made when the code is built keeps the four bytes inside `b`"
)]
fn le32<const AT: usize, const N: usize>(b: &[u8; N]) -> u32 {
    const { assert!(AT + 4 <= N, "the number runs past the buffer") };
    u32::from_le_bytes([b[AT], b[AT + 1], b[AT + 2], b[AT + 3]])
}

fn damaged(what: Damage) -> Failure {
    Failure::Damaged(what)
}

fn split() -> Failure {
    Failure::Unreadable(Unreadable::SplitCabinet)
}

/// A NUL-ended name, read a byte at a time (the reader is buffered).
///
/// # Errors
///
/// When the reader ends before the name does, or the name is longer than a cabinet allows.
fn read_name(r: &mut impl Read) -> Result<Vec<u8>, Failure> {
    let mut name = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        r.read_exact(&mut byte).map_err(|_| damaged(Damage::EndsInName))?;
        match byte[0] {
            0 => return Ok(name),
            b if name.len() < MAX_NAME => name.push(b),
            _ => return Err(damaged(Damage::NameTooLong)),
        }
    }
}

/// What a cabinet's header says that reading the rest of it needs.
struct Header {
    files_at: u64,
    folder_count: usize,
    file_count: usize,
    flags: u16,
    folder_reserve: u8,
    block_reserve: u8,
}

/// Reads the header, and the names of the neighbouring cabinets of a split set after it.
///
/// # Errors
///
/// When the data isn't a cabinet of format version 1, lists more than `max_entries` files, ends in its header, or can't
/// be read.
fn read_header(r: &mut (impl Read + Seek), max_entries: usize) -> Result<Header, Failure> {
    let mut head = [0u8; 36];
    r.read_exact(&mut head).map_err(|_| damaged(Damage::EndsBeforeHeader))?;
    if !is_cabinet(&head) {
        return Err(damaged(Damage::NotCabinet));
    }
    let (minor, major) = (head[24], head[25]);
    if major != 1 {
        return Err(Failure::Unreadable(Unreadable::CabinetVersion { major, minor }));
    }
    let files_at = u64::from(le32::<16, _>(&head));
    let (folder_count, file_count, flags) = (
        usize::from(le16::<26, _>(&head)),
        usize::from(le16::<28, _>(&head)),
        le16::<30, _>(&head),
    );
    if file_count > max_entries {
        return Err(Failure::TooManyEntries(file_count));
    }
    let (mut folder_reserve, mut block_reserve) = (0u8, 0u8);
    if flags & RESERVE_PRESENT != 0 {
        let mut sizes = [0u8; 4];
        r.read_exact(&mut sizes).map_err(|_| damaged(Damage::EndsInHeader))?;
        folder_reserve = sizes[2];
        block_reserve = sizes[3];
        r.seek(SeekFrom::Current(i64::from(le16::<0, _>(&sizes))))?;
    }
    // The names of the cabinets and disks before and after it in a split set.
    let names = 2 * (usize::from(flags & PREV_CABINET != 0) + usize::from(flags & NEXT_CABINET != 0));
    for _ in 0..names {
        read_name(r)?;
    }
    Ok(Header {
        files_at,
        folder_count,
        file_count,
        flags,
        folder_reserve,
        block_reserve,
    })
}

/// Each folder's first data block, block count and method, as its entry in the list says.
///
/// # Errors
///
/// When the data ends in its list of folders or can't be read.
fn read_spans(r: &mut (impl Read + Seek), header: &Header) -> Result<Vec<(u64, u16, Method)>, Failure> {
    let mut spans = Vec::with_capacity(header.folder_count);
    for _ in 0..header.folder_count {
        let mut f = [0u8; 8];
        r.read_exact(&mut f).map_err(|_| damaged(Damage::EndsInFolders))?;
        r.seek(SeekFrom::Current(i64::from(header.folder_reserve)))?;
        spans.push((
            u64::from(le32::<0, _>(&f)),
            le16::<4, _>(&f),
            Method::of(le16::<6, _>(&f)),
        ));
    }
    Ok(spans)
}

/// Reads the list of files, which starts at `header.files_at` in a cabinet `len` bytes long.
///
/// # Errors
///
/// When the list of files is past the end of the cabinet or is cut short, or the data can't be read.
fn read_files(r: &mut (impl Read + Seek), header: &Header, len: u64) -> Result<Vec<CabFile>, Failure> {
    if header.files_at >= len {
        return Err(damaged(Damage::ListPastEnd));
    }
    r.seek(SeekFrom::Start(header.files_at))?;
    let mut local = LocalTime::default();
    let mut files = Vec::with_capacity(header.file_count);
    for _ in 0..header.file_count {
        let mut f = [0u8; 16];
        r.read_exact(&mut f).map_err(|_| damaged(Damage::EndsInFiles))?;
        let (size, offset, folder, date, time, attribs) = (
            u64::from(le32::<0, _>(&f)),
            u64::from(le32::<4, _>(&f)),
            le16::<8, _>(&f),
            le16::<10, _>(&f),
            le16::<12, _>(&f),
            le16::<14, _>(&f),
        );
        let name = zip_name(&read_name(r)?, attribs & NAME_IS_UTF8 != 0);
        let modified = zip::DateTime::try_from_msdos(date, time).map_or(0, |t| local.unix_ms(t));
        // Only what Windows has: read-only, hidden, system and archive.
        let attrs = u32::from(attribs & 0x27);
        // Files that begin in the cabinet before, or go on into the next, have their folder in code.
        let (folder, problem) = match folder {
            0xFFFD | 0xFFFF => (0, Some(split())),
            0xFFFE => (header.folder_count.saturating_sub(1), Some(split())),
            n if n as usize >= header.folder_count => (0, Some(damaged(Damage::FolderMissing))),
            n => (n as usize, None),
        };
        files.push(CabFile {
            item: Item {
                path: name,
                dir: false,
                size,
                modified,
                attrs,
            },
            folder,
            offset,
            problem,
        });
    }
    Ok(files)
}

/// The folders with their packed and unpacked sizes, worked out from where the data starts and
/// what the files say.
fn sized_folders(spans: &[(u64, u16, Method)], files: &[CabFile], len: u64) -> Vec<Folder> {
    // A folder's data ends where the next folder's begins: the starts, sorted once, answer that
    // for every folder.
    let mut starts: Vec<u64> = spans.iter().map(|span| span.0).collect();
    starts.sort_unstable();
    // And one pass over the files gives each folder the end of what it holds unpacked.
    let mut unpacked = vec![0u64; spans.len()];
    for file in files {
        compared();
        if let Some(most) = unpacked.get_mut(file.folder) {
            *most = (*most).max(file.offset.saturating_add(file.item.size));
        }
    }
    spans
        .iter()
        .enumerate()
        .map(|(i, &(data_at, blocks, method))| {
            let end = starts.get(next_start(&starts, data_at)).copied().unwrap_or(len);
            Folder {
                data_at,
                blocks,
                method,
                packed: end.saturating_sub(data_at),
                unpacked: unpacked.get(i).copied().unwrap_or(0),
            }
        })
        .collect()
}

/// Where the least start after `at` is in `starts`, which is sorted: how many of them are at or
/// before it.
fn next_start(starts: &[u64], at: u64) -> usize {
    let (mut low, mut high) = (0, starts.len());
    while low < high {
        let middle = low + (high - low) / 2;
        compared();
        if starts.get(middle).is_some_and(|&start| start <= at) {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    low
}

/// Counts one look at a span or a file in [`sized_folders`], for the test that holds it to one
/// pass.
fn compared() {
    #[cfg(test)]
    COMPARED.with(|looks| looks.set(looks.get() + 1));
}

#[cfg(test)]
thread_local! {
    /// How many spans and files [`sized_folders`] looked at.
    static COMPARED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Reads a cabinet's header, folders and files (nothing is decompressed).
///
/// # Errors
///
/// When the data isn't a cabinet of format version 1, lists more than `max_entries` files, is cut short, or can't be
/// read.
pub(super) fn read(r: &mut (impl Read + Seek), max_entries: usize) -> Result<Cabinet, Failure> {
    let len = r.seek(SeekFrom::End(0))?;
    r.seek(SeekFrom::Start(0))?;
    let header = read_header(r, max_entries)?;
    let spans = read_spans(r, &header)?;
    let mut files = read_files(r, &header, len)?;
    let folders = sized_folders(&spans, &files, len);
    for file in &mut files {
        // A folder that begins in the cabinet before can't be decompressed without it.
        let continued = header.flags & PREV_CABINET != 0 && file.folder == 0;
        if file.problem.is_none() {
            file.problem = match folders.get(file.folder) {
                None => Some(damaged(Damage::NoFolders)),
                Some(_) if continued => Some(split()),
                Some(folder) => folder.method.problem(),
            };
        }
        if file.problem.is_some() {
            file.item.attrs |= UNREADABLE;
        }
    }
    Ok(Cabinet {
        folders,
        files,
        block_reserve: header.block_reserve,
    })
}

impl Cabinet {
    /// A reader of folder `folder`'s stream out of `source`, the cabinet's bytes, which it seeks to the folder's first
    /// data block.
    ///
    /// # Errors
    ///
    /// A carried [`Damage::FolderMissing`] when the cabinet has no such folder, and the error that seeking hits.
    pub(super) fn folder_reader<R: Read + Seek>(&self, mut source: R, folder: usize) -> io::Result<FolderReader<R>> {
        let f = self
            .folders
            .get(folder)
            .ok_or_else(|| damaged(Damage::FolderMissing).into_io())?;
        source.seek(SeekFrom::Start(f.data_at))?;
        Ok(FolderReader {
            source,
            method: f.method,
            blocks_left: f.blocks,
            reserve: vec![0; usize::from(self.block_reserve)],
            data: Vec::new(),
            block: Vec::new(),
            at: 0,
            mszip: None,
            lzx: None,
        })
    }
}

/// The cabinet checksum: 32-bit words XORed together, and the last one to three bytes put in
/// highest first.
fn checksum(parts: &[&[u8]]) -> u32 {
    let (mut sum, mut word, mut n) = (0u32, 0u32, 0u32);
    for &b in parts.iter().flat_map(|p| p.iter()) {
        word |= u32::from(b) << (8 * n);
        n += 1;
        if n == 4 {
            sum ^= word;
            (word, n) = (0, 0);
        }
    }
    sum ^ match n {
        1 => word & 0xFF,
        2 => ((word & 0xFF) << 8) | ((word >> 8) & 0xFF),
        3 => ((word & 0xFF) << 16) | (word & 0xFF00) | ((word >> 16) & 0xFF),
        _ => 0,
    }
}

/// MSZIP: each block is a Deflate stream of its own after "CK", with the last 32 KB before it as
/// its history.
struct MsZip {
    inflate: flate2::Decompress,
    history: Vec<u8>,
}

impl MsZip {
    fn new() -> MsZip {
        MsZip {
            inflate: flate2::Decompress::new(false),
            history: Vec::with_capacity(MSZIP_HISTORY),
        }
    }

    /// Inflates the MSZIP block `data`, which holds `size` bytes once decompressed, into `out`.
    ///
    /// # Errors
    ///
    /// When the block doesn't start with MSZIP's signature, can't be inflated, or doesn't inflate to `size` bytes.
    fn decode(&mut self, data: &[u8], size: usize, out: &mut Vec<u8>) -> io::Result<()> {
        let deflated = data
            .strip_prefix(b"CK")
            .ok_or_else(|| damaged(Damage::MsZipSignature).into_io())?;
        self.inflate.reset(false);
        if !self.history.is_empty() {
            self.inflate
                .set_dictionary(&self.history)
                .map_err(|e| damaged(Damage::MsZip(e.to_string())).into_io())?;
        }
        out.clear();
        out.reserve(size + 1);
        self.inflate
            .decompress_vec(deflated, out, flate2::FlushDecompress::Finish)
            .map_err(|e| damaged(Damage::MsZip(e.to_string())).into_io())?;
        if out.len() != size {
            return Err(damaged(Damage::MsZipSize).into_io());
        }
        let keep = (self.history.len() + out.len())
            .saturating_sub(MSZIP_HISTORY)
            .min(self.history.len());
        self.history.drain(..keep);
        let recent = out.get(out.len().saturating_sub(MSZIP_HISTORY)..).unwrap_or_default();
        self.history.extend_from_slice(recent);
        Ok(())
    }
}

/// A folder's stream, decompressed a block at a time as it's read, from its first data block on
/// ([`Cabinet::folder_reader`]).
pub(super) struct FolderReader<R> {
    source: R,
    method: Method,
    blocks_left: u16,
    reserve: Vec<u8>,
    data: Vec<u8>,
    block: Vec<u8>,
    at: usize,
    mszip: Option<MsZip>,
    lzx: Option<Box<lzxd::Lzxd>>,
}

impl<R: Read> FolderReader<R> {
    /// Decompresses the next data block; false after the last.
    ///
    /// # Errors
    ///
    /// When the block can't be read or decompressed, goes on in the next cabinet file, or fails its checksum.
    fn next_block(&mut self) -> io::Result<bool> {
        if self.blocks_left == 0 {
            return Ok(false);
        }
        self.blocks_left -= 1;
        let mut head = [0u8; 8];
        self.source.read_exact(&mut head)?;
        let (sum, packed16, unpacked16) = (le32::<0, _>(&head), le16::<4, _>(&head), le16::<6, _>(&head));
        let (packed, unpacked) = (usize::from(packed16), usize::from(unpacked16));
        if unpacked == 0 {
            return Err(damaged(Damage::NextCabinet).into_io());
        }
        if unpacked > MAX_BLOCK {
            return Err(damaged(Damage::BlockTooBig).into_io());
        }
        self.source.read_exact(&mut self.reserve)?;
        self.data.resize(packed, 0);
        self.source.read_exact(&mut self.data)?;
        if sum != 0
            && checksum(&[&self.reserve, &self.data]) ^ (u32::from(packed16) | (u32::from(unpacked16) << 16)) != sum
        {
            return Err(damaged(Damage::BlockChecksum).into_io());
        }
        self.at = 0;
        match self.method {
            Method::Stored if packed == unpacked => {
                self.block.clear();
                self.block.extend_from_slice(&self.data);
            }
            Method::Stored => return Err(damaged(Damage::StoredBlockSize).into_io()),
            Method::MsZip => self
                .mszip
                .get_or_insert_with(MsZip::new)
                .decode(&self.data, unpacked, &mut self.block)?,
            Method::Lzx(bits) => {
                let window = match bits {
                    15 => lzxd::WindowSize::KB32,
                    16 => lzxd::WindowSize::KB64,
                    17 => lzxd::WindowSize::KB128,
                    18 => lzxd::WindowSize::KB256,
                    19 => lzxd::WindowSize::KB512,
                    20 => lzxd::WindowSize::MB1,
                    21 => lzxd::WindowSize::MB2,
                    _ => return Err(self.method.unsupported().into_io()),
                };
                let lzx = self.lzx.get_or_insert_with(|| Box::new(lzxd::Lzxd::new(window)));
                let out = lzx
                    .decompress_next(&self.data, unpacked)
                    .map_err(|e| damaged(Damage::Lzx(e.to_string())).into_io())?;
                if out.len() != unpacked {
                    return Err(damaged(Damage::LzxSize).into_io());
                }
                self.block.clear();
                self.block.extend_from_slice(out);
            }
            Method::Quantum | Method::Unknown(_) => return Err(self.method.unsupported().into_io()),
        }
        Ok(true)
    }
}

impl<R: Read> Read for FolderReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.at >= self.block.len() {
            if !self.next_block()? {
                return Ok(0);
            }
        }
        // The loop above leaves `at` inside the block.
        let n = self.block.get(self.at..).unwrap_or_default().read(buf)?;
        self.at += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_like_the_cabinet_spec() {
        // The cab crate's vectors: the two size fields, then the data.
        assert_eq!(checksum(&[b"\x0e\0\x0e\0Hello, world!\n"]), 0x7f2e_1a4c);
        assert_eq!(
            checksum(&[b"\x1d\0\x1d\0Hello, world!\n", b"See you later!\n"]),
            0x3509_541a
        );
        assert_eq!(checksum(&[b""]), 0);
    }

    #[test]
    fn knows_the_methods() {
        assert_eq!(Method::of(0x1503), Method::Lzx(21));
        assert_eq!(Method::of(1), Method::MsZip);
        assert!(
            Method::of(2)
                .problem()
                .is_some_and(|p| p.to_string().contains("Quantum"))
        );
        assert!(
            Method::of(0x1603).problem().is_some(),
            "a 22-bit LZX window is past what cabinets use"
        );
        assert!(Method::of(0x0F03).problem().is_none());
    }

    /// A file of `size` bytes at `offset` in `folder`.
    fn file_in(folder: usize, offset: u64, size: u64) -> CabFile {
        CabFile {
            item: Item {
                path: format!("f{folder}.txt"),
                dir: false,
                size,
                modified: 0,
                attrs: 0,
            },
            folder,
            offset,
            problem: None,
        }
    }

    /// How many spans and files one `sized_folders` looked at.
    fn looks(spans: &[(u64, u16, Method)], files: &[CabFile]) -> usize {
        COMPARED.with(|looks| looks.set(0));
        let _ = sized_folders(spans, files, 1 << 30);
        COMPARED.with(std::cell::Cell::get)
    }

    #[test]
    fn a_cabinets_folder_sizes_look_at_each_span_and_file_once() {
        let folders = 1_000;
        let files = 10_000;
        let spans: Vec<(u64, u16, Method)> = (0..folders)
            .map(|i| ((i as u64 + 1) * 1_000, 1, Method::Stored))
            .collect();
        let files: Vec<CabFile> = (0..files).map(|i| file_in(i % folders, i as u64 * 8, 4)).collect();
        let taken = looks(&spans, &files);
        assert!(taken < 100_000, "{taken} looks at them");
        // The numbers are right too: a folder ends where the next starts (the last at the cabinet's
        // end), and holds the furthest of its files.
        let sized = sized_folders(&spans, &files, 1 << 30);
        assert_eq!(sized.len(), folders);
        for (i, folder) in sized.iter().enumerate() {
            let end = if i + 1 < folders {
                (i as u64 + 2) * 1_000
            } else {
                1 << 30
            };
            assert_eq!(folder.packed, end - folder.data_at, "folder {i}");
            let most = files
                .iter()
                .filter(|file| file.folder == i)
                .map(|file| file.offset + file.item.size)
                .max()
                .unwrap_or(0);
            assert_eq!(folder.unpacked, most, "folder {i}");
        }
    }
}
