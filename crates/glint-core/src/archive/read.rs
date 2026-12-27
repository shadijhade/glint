//! Reading archives: their list of entries (the zip central directory; the 7z header in `sevenz.rs`, tars and
//! compressed files in `stream.rs`), and the data of the entries asked for, streamed out one at a time.

mod sevenz;

use super::cab::{self, Cabinet};
use super::codec::{Codec, Crc32Checked, Fused, Zstd};
use super::msi::{self, MsiSource};
use super::passwords::Kept;
use super::rar::{self, RarSource};
use super::stream::{self, Kind, Scan, StreamSource};
use super::tree::{ENCRYPTED, Item, UNREADABLE};
use super::{Bomb, Damage, Failure, Unreadable};
use glint_model::calendar::days_from_civil;
use glint_model::num::usize_from_u64;
use glint_model::paths::into_text;
pub(super) use sevenz::KeyInUse;
use sevenz::open_7z;
use sevenz_rust2::Archive as SevenZ;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use windows::Win32::Foundation::SYSTEMTIME;
use zip::read::ZipArchiveMetadata;
use zip::{CompressionMethod, HasZipMetadata, ZipArchive};

/// How Glint reads an archive. Its `code` names it to the UI: in a listing's header, and as the
/// engine of a disk-usage map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// A zip.
    Zip,
    /// A 7z.
    SevenZ,
    /// A tar, plain or compressed (.tar.gz…).
    Tar(Codec),
    /// One compressed file (.gz, .xz…), shown as a folder holding what it unpacks to.
    Single(Codec),
    /// A cabinet (.cab).
    Cab,
    /// A Windows Installer package or merge module, as the folders it installs.
    Msi,
    /// A RAR archive (RAR 4 or 5, a volume of a set too).
    Rar,
    /// A disk image, an installer or another format 7-Zip reads (image.rs, through 7z.exe).
    Image,
}

/// What a file's name says about it: Enter opens it like a folder (`Browse`), or opens it in its app
/// while "Open as archive" looks inside (`OnRequest`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    Browse,
    OnRequest,
}

/// Files that are zips by another name: Office and OpenDocument files, Java and Android packages,
/// NuGet packages, VSIX extensions, Python wheels, EPUBs, MSIX and `AppX` packages, Firefox add-ons,
/// KMZ and 3MF. Enter opens them in their app; "Open as archive" looks inside.
const ZIP_INSIDE: [&str; 36] = [
    "docx",
    "docm",
    "dotx",
    "dotm",
    "xlsx",
    "xlsm",
    "xltx",
    "xltm",
    "pptx",
    "pptm",
    "potx",
    "potm",
    "odt",
    "ods",
    "odp",
    "odg",
    "ott",
    "ots",
    "otp",
    "jar",
    "war",
    "ear",
    "apk",
    "aab",
    "nupkg",
    "vsix",
    "whl",
    "epub",
    "msix",
    "msixbundle",
    "appx",
    "appxbundle",
    "xpi",
    "kmz",
    "3mf",
    "ipa",
];

impl Format {
    /// What a name claims, by its extension. Every folder listed asks for every part of its path, so
    /// no copy of the name is made.
    #[must_use]
    pub fn claimed(name: &str) -> Option<(Format, Claim)> {
        let (stem, ext) = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty())?;
        let is = |e: &str| ext.eq_ignore_ascii_case(e);
        let tarred = stem.len() > 4
            && stem
                .as_bytes()
                .last_chunk::<4>()
                .is_some_and(|end| end.eq_ignore_ascii_case(b".tar"));
        let format = if is("zip") {
            Format::Zip
        } else if is("7z") {
            Format::SevenZ
        } else if is("tar") {
            Format::Tar(Codec::Plain)
        } else if is("tgz") {
            Format::Tar(Codec::Gz)
        } else if is("txz") {
            Format::Tar(Codec::Xz)
        } else if is("tbz") || is("tbz2") {
            Format::Tar(Codec::Bz2)
        } else if is("tzst") {
            Format::Tar(Codec::Zst)
        } else if is("cab") {
            Format::Cab
        } else if is("rar") {
            Format::Rar
        } else if let Some(codec) = Codec::ALL.into_iter().find(|c| *c != Codec::Plain && is(c.ext())) {
            if tarred {
                Format::Tar(codec)
            } else {
                Format::Single(codec)
            }
        } else if ZIP_INSIDE.iter().any(|z| is(z)) {
            return Some((Format::Zip, Claim::OnRequest));
        } else if is("msi") || is("msm") {
            // Enter runs the installer; "Open as archive" shows what it installs.
            return Some((Format::Msi, Claim::OnRequest));
        } else if super::image::BROWSED.iter().any(|e| is(e)) {
            Format::Image
        } else if super::image::ON_REQUEST.iter().any(|e| is(e)) {
            // Windows mounts discs and disks, and runs programs: "Open as archive" looks inside with 7-Zip.
            return Some((Format::Image, Claim::OnRequest));
        } else {
            return None;
        };
        Some((format, Claim::Browse))
    }

    /// What Enter opens like a folder, by the name.
    #[must_use]
    pub fn of(name: &str) -> Option<Format> {
        Format::claimed(name)
            .filter(|&(_, claim)| claim == Claim::Browse)
            .map(|(format, _)| format)
    }

    /// What a file is, by its first bytes, whatever it's called. A compressed stream is taken for a
    /// single file until opening it shows whether it unpacks to a tar (`stream::kind_of`).
    #[must_use]
    pub fn detect(head: &[u8]) -> Option<Format> {
        if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
            Some(Format::Zip)
        } else if head.starts_with(b"7z\xBC\xAF\x27\x1C") {
            Some(Format::SevenZ)
        } else if cab::is_cabinet(head) {
            Some(Format::Cab)
        } else if head.starts_with(b"Rar!\x1A\x07\x00") || head.starts_with(b"Rar!\x1A\x07\x01\x00") {
            Some(Format::Rar)
        } else if let Some(codec) = Codec::detect(head) {
            Some(Format::Single(codec))
        } else if super::tar::is_header(head) {
            Some(Format::Tar(Codec::Plain))
        } else {
            None
        }
    }

    /// The format's name as the window shows it, such as "zip", "tar.gz" or "disk image".
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::SevenZ => "7z",
            Format::Tar(Codec::Plain) => "tar",
            Format::Tar(Codec::Gz) => "tar.gz",
            Format::Tar(Codec::Xz) => "tar.xz",
            Format::Tar(Codec::Bz2) => "tar.bz2",
            Format::Tar(Codec::Zst) => "tar.zst",
            Format::Tar(Codec::Lz4) => "tar.lz4",
            Format::Single(codec) => codec.ext(),
            Format::Cab => "cab",
            Format::Msi => "msi",
            Format::Rar => "rar",
            Format::Image => "disk image",
        }
    }
}

/// Archives with more entries than this aren't opened: each takes memory for as long as it's open.
pub(super) const MAX_ENTRIES: usize = 2_000_000;
/// The most a 7z header (its list of entries) may take once unpacked. A real one for a million
/// entries takes tens of megabytes; a crafted one could ask for more memory than the PC has.
pub(super) const MAX_7Z_HEADER: u64 = 512 << 20;
/// The most of a zip's end (its central directory and what follows) kept in memory while it's read.
const MAX_ZIP_DIRECTORY: u64 = 1 << 30;

/// An archive's data, ready to extract from.
pub(super) enum Source {
    Zip(ZipSource),
    SevenZ(Box<SevenZSource>),
    Stream(Box<StreamSource>),
    Cab(Box<CabSource>),
    Msi(Box<MsiSource>),
    Rar(Box<RarSource>),
    Image(Box<super::image::ImageSource>),
}

pub(super) struct ZipSource {
    meta: Arc<ZipArchiveMetadata>,
    /// Whether two entries share bytes: a trick of zip bombs (many entries pointing at the same
    /// compressed data) that real archives never use.
    pub overlapping: bool,
    /// What password-protected entries are decrypted with.
    password: Option<Arc<Kept>>,
}

pub(super) struct SevenZSource {
    archive: SevenZ,
    /// Each entry's block and how much of the block comes before it.
    place: Vec<Option<(usize, u64)>>,
    /// Each block's unpacked and packed sizes, and what keeps it from being read (a method).
    blocks: Vec<BlockInfo>,
    /// What encrypted blocks are decrypted with.
    password: Option<Arc<Kept>>,
}

#[derive(Debug, Clone, Default)]
struct BlockInfo {
    unpacked: u64,
    packed: u64,
    /// AES-encrypted: read only with a password.
    encrypted: bool,
    problem: Option<Failure>,
    /// Decoded by Glint itself rather than by sevenz-rust2 (`decoded_here`).
    here: bool,
}

/// One entry to read: its index in the archive.
pub(super) type ItemIndex = usize;

impl Source {
    /// Reads the archive's list of entries (for a compressed tar, its whole stream, with progress and
    /// Stop through `scan`). The format comes back corrected by the file's first bytes: a ".zip" that's
    /// a 7z, a ".gz" that holds a tar. With `password`, password-protected entries (and a 7z's or RAR's
    /// encrypted list of entries) are read with it, and aren't marked as locked.
    ///
    /// # Errors
    ///
    /// When the archive can't be read: it's damaged, isn't what it says it is, has too many entries, or needs a
    /// password or a tool that isn't there.
    pub(super) fn open(
        path: &Path,
        format: Format,
        scan: &Scan,
        password: Option<&Arc<Kept>>,
    ) -> Result<(Source, Vec<Item>, Format), Failure> {
        let format = match File::open(path).and_then(|f| {
            let mut head = Vec::with_capacity(4096);
            f.take(4096).read_to_end(&mut head).map(|_| head)
        }) {
            Ok(head) => match Format::detect(&head) {
                Some(found @ (Format::Zip | Format::SevenZ | Format::Cab | Format::Rar)) if format == Format::Image => {
                    found
                }
                // What 7-Zip was asked to read stays its own: a disc's or a program's first bytes say little.
                _ if format == Format::Image => format,
                Some(found @ (Format::Zip | Format::SevenZ | Format::Cab | Format::Msi | Format::Rar)) => found,
                Some(Format::Single(_) | Format::Tar(_)) => Format::Tar(Codec::Plain),
                Some(Format::Image) | None => format,
            },
            Err(e) => return Err(Failure::from(e)),
        };
        match format {
            Format::Zip => open_zip(path, password).map(|(s, items)| (s, items, format)),
            Format::SevenZ => open_7z(path, password).map(|(s, items)| (s, items, format)),
            Format::Cab => open_cab(path).map(|(s, items)| (s, items, format)),
            Format::Msi => msi::open(path, MAX_ENTRIES).map(|(s, items)| (Source::Msi(Box::new(s)), items, format)),
            Format::Rar => {
                rar::open(path, MAX_ENTRIES, password).map(|(s, items)| (Source::Rar(Box::new(s)), items, format))
            }
            Format::Image => {
                super::image::open(path, MAX_ENTRIES).map(|(s, items)| (Source::Image(Box::new(s)), items, format))
            }
            Format::Tar(_) | Format::Single(_) => {
                let kind = stream::kind_of(path).ok_or(Failure::Damaged(Damage::NotTarOrCompressed))?;
                let (source, items) = StreamSource::open(path, kind, scan, MAX_ENTRIES)?;
                let format = match kind {
                    Kind::Tar(codec) => Format::Tar(codec),
                    Kind::Single(codec) => Format::Single(codec),
                };
                Ok((Source::Stream(Box::new(source)), items, format))
            }
        }
    }

    /// What extracting `item` costs, in bytes to decompress: its size, plus, in a solid 7z block, a
    /// compressed tar or a cabinet's folder, everything before it (which must be decompressed to reach it).
    pub(super) fn cost(&self, item: ItemIndex, size: u64) -> u64 {
        match self {
            Source::Zip(_) | Source::Image(_) => size,
            Source::SevenZ(s) => s
                .place
                .get(item)
                .copied()
                .flatten()
                .map_or(size, |(_, before)| before.saturating_add(size)),
            Source::Stream(s) => s.cost(item, size),
            Source::Cab(c) => c
                .cabinet
                .files
                .get(item)
                .map_or(size, |f| f.offset.saturating_add(size)),
            Source::Msi(m) => m.cost(item, size),
            Source::Rar(r) => r.cost(item, size),
        }
    }

    /// A 7z's blocks and entries as sevenz-rust2 lists them, for its blocks to be copied as they are packed. None for
    /// any other format.
    pub(super) fn seven_z(&self) -> Option<&SevenZ> {
        match self {
            Source::SevenZ(s) => Some(&s.archive),
            _ => None,
        }
    }

    /// The solid block `item` is in: a 7z block, a compressed tar's one stream, or a cabinet's folder
    /// (None in a zip, a plain tar, or for an empty 7z file).
    pub(super) fn block_of(&self, item: ItemIndex) -> Option<usize> {
        match self {
            Source::Zip(_) | Source::Image(_) => None,
            Source::SevenZ(s) => s.place.get(item).copied().flatten().map(|(block, _)| block),
            Source::Stream(s) => s.block_of(item),
            Source::Cab(c) => c.cabinet.files.get(item).map(|f| f.folder),
            Source::Msi(m) => m.block_of(item),
            Source::Rar(r) => r.block_of(item),
        }
    }

    /// How many times over `item` expands what's stored of it (a 7z block's for a 7z entry, the whole
    /// stream's for a compressed tar's).
    pub(super) fn ratio(&self, item: ItemIndex, size: u64) -> u64 {
        match self {
            Source::Zip(z) => z.meta.entry(item).map_or(1, |e| size / e.compressed_size().max(1)),
            Source::SevenZ(s) => s
                .place
                .get(item)
                .copied()
                .flatten()
                .and_then(|(block, _)| s.blocks.get(block))
                .map_or(1, |b| b.unpacked / b.packed.max(1)),
            Source::Stream(s) => s.ratio(),
            Source::Cab(c) => c
                .cabinet
                .files
                .get(item)
                .and_then(|f| c.cabinet.folders.get(f.folder))
                .map_or(1, |f| f.unpacked / f.packed.max(1)),
            Source::Msi(m) => m.ratio(item),
            Source::Rar(r) => r.ratio(),
            Source::Image(_) => 1,
        }
    }

    /// Whether `item` is password-protected, whether or not there's a password for it.
    pub(super) fn encrypted(&self, item: ItemIndex) -> bool {
        match self {
            Source::Zip(z) => z.meta.entry(item).is_ok_and(|e| e.encrypted()),
            Source::SevenZ(s) => s
                .place
                .get(item)
                .copied()
                .flatten()
                .and_then(|(block, _)| s.blocks.get(block))
                .is_some_and(|b| b.encrypted),
            Source::Rar(r) => r.encrypted(item),
            _ => false,
        }
    }

    /// Why `item` can't be extracted at all, if it can't: encrypted (with no password), an unknown
    /// method, or (zip) an archive whose entries overlap.
    pub(super) fn problem(&self, item: ItemIndex) -> Option<Failure> {
        match self {
            Source::Zip(z) => z.problem(item),
            Source::SevenZ(s) => s
                .place
                .get(item)
                .copied()
                .flatten()
                .and_then(|(block, _)| s.block_problem(block)),
            Source::Stream(s) => s.problem(item),
            Source::Cab(c) => c.cabinet.files.get(item).and_then(|f| f.problem.clone()),
            Source::Msi(m) => m.problem(item),
            Source::Rar(r) => r.problem(item),
            Source::Image(i) => i.problem(item),
        }
    }

    /// Streams the entries in `items` out of the archive file at `file`, in the order cheapest to
    /// read (by position in a zip, block by block in a 7z, where everything before an entry in its
    /// block has to be read through). `each` gets each one's reader, which yields its bytes and
    /// fails at the end if they don't match the archive's checksum; returning false stops. Returns
    /// a failure for each item `each` didn't get to (or that failed before it could be read).
    pub(super) fn read_each(
        &self,
        file: &Path,
        items: &[ItemIndex],
        each: &mut dyn FnMut(ItemIndex, &mut dyn Read) -> bool,
        skipped: &mut dyn FnMut(u64) -> bool,
    ) -> Vec<(ItemIndex, Failure)> {
        match self {
            Source::Zip(z) => z.read_each(file, items, each),
            Source::SevenZ(s) => s.read_each(file, items, each, skipped),
            Source::Stream(s) => s.read_each(file, items, each, skipped),
            Source::Cab(c) => c.read_each(file, items, each, skipped),
            Source::Msi(m) => m.read_each(file, items, each, skipped),
            Source::Rar(r) => r.read_each(items, each, skipped),
            Source::Image(i) => i.read_each(items, each, skipped),
        }
    }
}

/// Serves reads from the end of a zip file (its central directory and the records after it) out of
/// memory: the zip crate reads the directory a few bytes at a time with a seek between, which makes
/// 50,000 entries take 150 ms straight from the file, and 13 ms this way.
struct ZipTail {
    file: File,
    len: u64,
    start: u64,
    tail: Vec<u8>,
    pos: u64,
}

impl ZipTail {
    /// Reads the end of the zip at `path`, where its list of entries is.
    ///
    /// # Errors
    ///
    /// When `path` can't be opened or read.
    fn open(path: &Path) -> io::Result<ZipTail> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        // The end-of-directory record sits in the last 64 KiB (plus its own 22 bytes); with a ZIP64
        // record before it, the directory's size is in that one.
        let probe = len.min((64 << 10) + 22 + 20 + 56 + 4096);
        let mut tail = vec![0; probe as usize];
        file.seek(SeekFrom::Start(len - probe))?;
        file.read_exact(&mut tail)?;
        let directory = directory_size(&tail).unwrap_or(0).min(MAX_ZIP_DIRECTORY);
        let want = (directory + probe).min(len);
        if want > probe {
            let mut more = vec![0; usize_from_u64(want - probe)];
            file.seek(SeekFrom::Start(len - want))?;
            file.read_exact(&mut more)?;
            more.extend_from_slice(&tail);
            tail = more;
        }
        Ok(ZipTail {
            file,
            len,
            start: len - want,
            tail,
            pos: 0,
        })
    }

    /// The bytes of the file from `at`, if they're in memory.
    fn bytes_at(&self, at: u64, len: usize) -> Option<&[u8]> {
        let from = usize::try_from(at.checked_sub(self.start)?).ok()?;
        self.tail.get(from..from.checked_add(len)?)
    }
}

/// The central directory's size, from the end-of-directory record (or its ZIP64 one) in `tail`.
fn directory_size(tail: &[u8]) -> Option<u64> {
    let at = tail.windows(4).rposition(|w| w == b"PK\x05\x06")?;
    let (before, eocd) = tail.split_at_checked(at)?;
    let size = u32::from_le_bytes(eocd.get(12..16)?.try_into().ok()?);
    if size != u32::MAX {
        return Some(u64::from(size));
    }
    // ZIP64: the locator (20 bytes) just before, the record before that.
    let record = before.windows(4).rposition(|w| w == b"PK\x06\x06")?;
    Some(u64::from_le_bytes(tail.get(record + 40..record + 48)?.try_into().ok()?))
}

impl Read for ZipTail {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.start {
            // A seek may go past the end of the file, where a read finds nothing.
            let Some(mut rest) = self.tail.get(usize_from_u64(self.pos - self.start)..) else {
                return Ok(0);
            };
            let n = rest.read(buf)?;
            self.pos += n as u64;
            return Ok(n);
        }
        self.file.seek(SeekFrom::Start(self.pos))?;
        // Never past the start of what's in memory, so the next read comes from there.
        let room = usize_from_u64((self.start - self.pos).min(buf.len() as u64));
        let n = self.file.read(buf.get_mut(..room).unwrap_or_default())?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for ZipTail {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let (pos, back) = match to {
            SeekFrom::Start(p) => (Some(p), false),
            SeekFrom::End(d) => (self.len.checked_add_signed(d), d < 0),
            SeekFrom::Current(d) => (self.pos.checked_add_signed(d), d < 0),
        };
        // Only a damaged zip's records point before the start of the file or past what a file can hold.
        let damage = if back { Damage::EndsEarly } else { Damage::PastAnyDisk };
        self.pos = pos.ok_or_else(|| Failure::Damaged(damage).into_io())?;
        Ok(self.pos)
    }
}

/// Zstandard: method 93, and 20, its number before 2020. The zip crate's own Zstandard support is C,
/// so it's built without it, and Glint decodes these entries itself (`codec::Zstd`).
fn is_zstd(method: CompressionMethod) -> bool {
    matches!(method, CompressionMethod::ZSTD | CompressionMethod::ZSTD_DEPRECATED)
}

/// Why an entry with this encryption flag and method can't be read, if it can't. (The zip crate marks
/// methods it can't decompress as unsupported, and keeps their number.)
fn zip_problem(encrypted: bool, method: CompressionMethod) -> Option<Failure> {
    if encrypted {
        return Some(Failure::Encrypted);
    }
    match method {
        _ if is_zstd(method) => None,
        // AES without the extra field that names its real method: nothing a password could decode.
        CompressionMethod::AES => Some(Failure::Encrypted),
        CompressionMethod::STORE
        | CompressionMethod::SHRINK
        | CompressionMethod::REDUCE_1
        | CompressionMethod::REDUCE_2
        | CompressionMethod::REDUCE_3
        | CompressionMethod::REDUCE_4
        | CompressionMethod::IMPLODE
        | CompressionMethod::DEFLATE
        | CompressionMethod::DEFLATE64
        | CompressionMethod::BZIP2
        | CompressionMethod::LZMA
        | CompressionMethod::XZ
        | CompressionMethod::PPMD => None,
        other => Some(Failure::Unsupported(zip_method_name(other.into_compression().as_u16()))),
    }
}

fn zip_method_name(method: u16) -> String {
    match method {
        10 => "PKWARE DCL Implode".into(),
        18 => "IBM TERSE".into(),
        19 => "IBM LZ77".into(),
        94 => "MP3".into(),
        96 => "JPEG (WinZip)".into(),
        97 => "WavPack".into(),
        n => format!("method {n}"),
    }
}

/// Lists the zip at `path`, with `password` for encrypted entries.
///
/// # Errors
///
/// When it isn't a readable zip, has more than `MAX_ENTRIES` entries, or can't be read.
fn open_zip(path: &Path, password: Option<&Arc<Kept>>) -> Result<(Source, Vec<Item>), Failure> {
    let tail = ZipTail::open(path)?;
    let archive = ZipArchive::new(tail).map_err(zip_failure)?;
    let meta = archive.metadata();
    let tail = archive.into_inner();
    if meta.len() > MAX_ENTRIES {
        return Err(Failure::TooManyEntries(meta.len()));
    }
    let mut zone = LocalTime::default();
    let mut items = Vec::with_capacity(meta.len());
    let mut spans = Vec::with_capacity(meta.len());
    for i in 0..meta.len() {
        let entry = meta.entry(i).map_err(zip_failure)?;
        let data = entry.get_metadata();
        let name = zip_name(entry.name_raw(), data.flags.as_u16() & 0x800 != 0);
        let extra = tail.bytes_at(data.central_header_start, 46).and_then(|header| {
            let [name_0, name_1, extra_0, extra_1] = *header.get(28..)?.first_chunk()?;
            let name_len = u16::from_le_bytes([name_0, name_1]);
            let extra_len = usize::from(u16::from_le_bytes([extra_0, extra_1]));
            tail.bytes_at(data.central_header_start + 46 + u64::from(name_len), extra_len)
        });
        let modified = extra
            .and_then(precise_time)
            .unwrap_or_else(|| entry.last_modified().map_or(0, |t| zone.unix_ms(t)));
        let mut attrs = match entry.system() {
            // DOS attributes in the low byte, as Windows and most zip tools write them.
            zip::System::Dos => entry.external_attributes() & 0xFF,
            _ => 0,
        };
        if entry.encrypted() && password.is_none() {
            attrs |= ENCRYPTED;
        } else if zip_problem(false, entry.compression()).is_some()
            || (entry.encrypted() && is_zstd(entry.compression()))
        {
            attrs |= UNREADABLE;
        }
        let dir = entry.is_dir();
        if !dir && entry.compressed_size() > 0 {
            spans.push((
                data.header_start,
                data.header_start
                    .saturating_add(30 + entry.name_raw().len() as u64)
                    .saturating_add(entry.compressed_size()),
            ));
        }
        items.push(Item {
            path: name,
            dir,
            size: if dir { 0 } else { entry.size() },
            modified,
            attrs,
        });
    }
    spans.sort_unstable();
    let overlapping = spans.iter().zip(spans.iter().skip(1)).any(|(a, b)| b.0 < a.1);
    Ok((
        Source::Zip(ZipSource {
            meta,
            overlapping,
            password: password.cloned(),
        }),
        items,
    ))
}

/// The failure for a zip that the zip crate couldn't read.
pub(super) fn zip_failure(e: zip::result::ZipError) -> Failure {
    use zip::result::ZipError;
    match e {
        ZipError::Io(e) => Failure::from(e),
        ZipError::CompressionMethodNotSupported(n) => Failure::Unsupported(zip_method_name(n)),
        ZipError::UnsupportedArchive(what) if what.contains("multi-disk") => Failure::Unreadable(Unreadable::SplitZip),
        ZipError::UnsupportedArchive(what) if what == ZipError::PASSWORD_REQUIRED => Failure::Encrypted,
        ZipError::UnsupportedArchive(what) => Failure::Unreadable(Unreadable::Zip(what)),
        ZipError::InvalidPassword => Failure::WrongPassword(String::new()),
        // No end-of-directory record: cut short, or not a zip at all.
        ZipError::InvalidArchive(what) if what.contains("EOCD") => Failure::Damaged(Damage::ZipListMissing),
        other => Failure::Damaged(Damage::Zip(other.to_string())),
    }
}

/// A name as the zip stores it: UTF-8 when flagged so (or when it simply is valid UTF-8, as many
/// tools write it without the flag); otherwise the PC's OEM code page, which is what File Explorer
/// and 7-Zip use for names from old Windows zip tools. Tar names are read the same way.
pub(super) fn zip_name(raw: &[u8], utf8: bool) -> String {
    if let Ok(name) = std::str::from_utf8(raw) {
        return name.to_string();
    }
    if utf8 {
        return String::from_utf8_lossy(raw).into_owned();
    }
    oem_name(raw)
}

fn oem_name(raw: &[u8]) -> String {
    match glint_win::locale::from_oem(raw) {
        // A name an archive lists is text, and Windows' code pages make no unpaired surrogates.
        Some(name) => into_text(name),
        None => String::from_utf8_lossy(raw).into_owned(),
    }
}

/// The exact modification time from a zip entry's extra fields, when it has one: NTFS (0x000a,
/// 100 ns ticks in UTC, written by Windows tools) or Info-ZIP's extended timestamp (0x5455, Unix
/// seconds). Without them a zip only has a local date and time to 2 seconds.
fn precise_time(mut extra: &[u8]) -> Option<i64> {
    let mut unix = None;
    // Each field: its id and its size (two bytes each), then that many bytes.
    while let Some((&[id_0, id_1, size_0, size_1], rest)) = extra.split_first_chunk() {
        let size = usize::from(u16::from_le_bytes([size_0, size_1]));
        let Some((field, after)) = rest.split_at_checked(size) else {
            break;
        };
        match u16::from_le_bytes([id_0, id_1]) {
            0x000a => {
                // 4 reserved bytes, then tagged attributes; tag 1 holds mtime, atime, ctime. A
                // malformed field is passed over, not the end of every field after it.
                if let Some(mut tags) = field.get(4..) {
                    while let Some((&[tag_0, tag_1, len_0, len_1], rest)) = tags.split_first_chunk() {
                        let Some((body, next)) = rest.split_at_checked(usize::from(u16::from_le_bytes([len_0, len_1])))
                        else {
                            break;
                        };
                        if u16::from_le_bytes([tag_0, tag_1]) == 1
                            && let Some(ticks) = body.first_chunk()
                            && let Some(ms) = glint_win::time::unix_ms(u64::from_le_bytes(*ticks))
                        {
                            return Some(ms);
                        }
                        tags = next;
                    }
                }
            }
            0x5455 if field.first().is_some_and(|flags| flags & 1 != 0) => {
                if let Some(seconds) = field.get(1..).and_then(<[u8]>::first_chunk) {
                    unix = Some(i64::from(i32::from_le_bytes(*seconds)) * 1000);
                }
            }
            _ => {}
        }
        extra = after;
    }
    unix
}

/// Turns a zip's (or a cabinet's) local date and time into a moment, in this PC's time zone (as File
/// Explorer shows them), remembering each hour's offset so a big archive isn't converted entry by entry.
#[derive(Default)]
pub(super) struct LocalTime {
    offsets: std::collections::HashMap<(u16, u8, u8, u8), i64>,
    last: Option<((u16, u8, u8, u8), i64)>,
}

impl LocalTime {
    pub(super) fn unix_ms(&mut self, t: zip::DateTime) -> i64 {
        let days = days_from_civil(i64::from(t.year()), i64::from(t.month()), i64::from(t.day()));
        let wall =
            ((days * 24 + i64::from(t.hour())) * 60 + i64::from(t.minute())) * 60_000 + i64::from(t.second()) * 1000;
        let hour = (t.year(), t.month(), t.day(), t.hour());
        let offset = match self.last {
            Some((h, offset)) if h == hour => offset,
            _ => *self.offsets.entry(hour).or_insert_with(|| local_offset_ms(t)),
        };
        self.last = Some((hour, offset));
        wall - offset
    }
}

/// How far ahead of UTC this PC's clock is at that local time, in milliseconds.
fn local_offset_ms(t: zip::DateTime) -> i64 {
    let local = SYSTEMTIME {
        wYear: t.year(),
        wMonth: u16::from(t.month()),
        wDay: u16::from(t.day()),
        wHour: u16::from(t.hour()),
        ..Default::default()
    };
    glint_win::time::utc_offset_ms(&local).unwrap_or(0)
}

impl ZipSource {
    fn problem(&self, item: ItemIndex) -> Option<Failure> {
        if self.overlapping {
            return Some(Failure::Bomb(Bomb::Overlapping));
        }
        let entry = self.meta.entry(item).ok()?;
        // Glint decodes Zstandard itself, from the stored bytes, which a password would leave encrypted.
        if entry.encrypted() && self.password.is_some() && is_zstd(entry.compression()) {
            return Some(Failure::Unsupported("Zstandard, behind a password".into()));
        }
        zip_problem(entry.encrypted() && self.password.is_none(), entry.compression())
    }

    fn read_each(
        &self,
        file: &Path,
        items: &[ItemIndex],
        each: &mut dyn FnMut(ItemIndex, &mut dyn Read) -> bool,
    ) -> Vec<(ItemIndex, Failure)> {
        let mut failed = Vec::new();
        let encrypted = |item: ItemIndex| self.meta.entry(item).is_ok_and(|e| e.encrypted());
        let all_failed = |failure: Failure| items.iter().map(|&i| (i, failure.clone())).collect();
        let password = self.password.as_ref().filter(|_| items.iter().any(|&i| encrypted(i)));
        let password = match password.map(Kept::read).transpose() {
            Ok(password) => password,
            Err(failure) => return all_failed(failure),
        };
        let reader = match File::open(file) {
            Ok(f) => BufReader::with_capacity(256 << 10, f),
            Err(e) => return all_failed(Failure::from(e)),
        };
        #[expect(unsafe_code, reason = "zip's constructor that reuses metadata read before")]
        // SAFETY: `self.meta` was parsed from the archive file at `file`, and is used again only while that file is
        // the one it was read from, as far as its size and date tell: `open::opened` compares them before handing the
        // archive out, and a temp copy is never written to again. The window between that check and this open is
        // assumed to hold no change that keeps both size and date; the zip reader makes that same assumption when it
        // reuses metadata.
        let mut zip = unsafe { ZipArchive::unsafe_new_with_metadata(reader, self.meta.clone()) };
        // In the order they're stored, so the file is read front to back.
        let mut order: Vec<ItemIndex> = items.to_vec();
        order.sort_by_key(|&i| self.meta.entry(i).map_or(0, |e| e.get_metadata().header_start));
        let mut stopped = false;
        for item in order {
            if stopped {
                failed.push((item, Failure::Cancelled));
                continue;
            }
            if let Some(problem) = self.problem(item) {
                failed.push((item, problem));
                continue;
            }
            let zstd = self.meta.entry(item).is_ok_and(|e| is_zstd(e.compression()));
            let read = if zstd {
                // The stored bytes, decoded here, then checked against the entry's CRC32.
                zip.by_index_raw(item).map(|raw| {
                    let crc = raw.crc32();
                    stopped = !each(item, &mut Crc32Checked::new(Zstd::new(BufReader::new(raw)), crc));
                })
            } else if let Some(password) = password.as_deref().filter(|_| encrypted(item)) {
                zip.by_index_decrypt(item, password.as_bytes())
                    .map(|mut entry| stopped = !each(item, &mut entry))
            } else {
                zip.by_index(item).map(|mut entry| stopped = !each(item, &mut entry))
            };
            if let Err(e) = read {
                failed.push((item, zip_failure(e)));
            }
        }
        failed
    }
}

pub(super) struct CabSource {
    cabinet: Cabinet,
}

/// Lists the cabinet at `path`.
///
/// # Errors
///
/// When `path` can't be opened or isn't a readable cabinet.
fn open_cab(path: &Path) -> Result<(Source, Vec<Item>), Failure> {
    let cabinet = cab::read(&mut BufReader::new(File::open(path)?), MAX_ENTRIES)?;
    let items = cabinet.files.iter().map(|f| f.item.clone()).collect();
    Ok((Source::Cab(Box::new(CabSource { cabinet })), items))
}

impl CabSource {
    /// Folder by folder, each read once from its start for what's wanted from it, in order.
    fn read_each(
        &self,
        file: &Path,
        items: &[ItemIndex],
        each: &mut dyn FnMut(ItemIndex, &mut dyn Read) -> bool,
        skipped: &mut dyn FnMut(u64) -> bool,
    ) -> Vec<(ItemIndex, Failure)> {
        let mut failed = Vec::new();
        let mut by_folder: BTreeMap<usize, Vec<(u64, u64, ItemIndex)>> = BTreeMap::new();
        for &item in items {
            match self.cabinet.files.get(item) {
                None => failed.push((item, Failure::NotFound)),
                Some(f) => match &f.problem {
                    Some(problem) => failed.push((item, problem.clone())),
                    // Nothing to decompress for an empty file.
                    None if f.item.size == 0 => {
                        if !each(item, &mut io::empty()) {
                            failed.push((item, Failure::Cancelled));
                        }
                    }
                    None => by_folder
                        .entry(f.folder)
                        .or_default()
                        .push((f.offset, f.item.size, item)),
                },
            }
        }
        let mut stopped = false;
        for (folder, mut wanted) in by_folder {
            wanted.sort_unstable();
            while !wanted.is_empty() && !stopped {
                let opened = File::open(file).and_then(|f| {
                    self.cabinet
                        .folder_reader(BufReader::with_capacity(256 << 10, f), folder)
                });
                // Fused: a block that fails to decompress isn't followed by reads of the next.
                let mut reader = match opened {
                    Ok(reader) => Fused::new(reader),
                    Err(e) => {
                        let failure = Failure::from(e);
                        failed.extend(wanted.drain(..).map(|(_, _, i)| (i, failure.clone())));
                        break;
                    }
                };
                let (go, again) = stream::serve_in_order(&mut reader, &wanted, false, each, skipped, &mut failed);
                stopped = !go;
                wanted = again;
            }
            if stopped {
                failed.extend(wanted.into_iter().map(|(_, _, i)| (i, Failure::Cancelled)));
            }
        }
        failed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_precise_zip_times() {
        // NTFS: reserved, tag 1 (24 bytes): mtime 2024-01-01T00:00:00Z.
        let ticks: u64 = (1_704_067_200_000 + 11_644_473_600_000) * 10_000;
        let mut ntfs = vec![0x0a, 0x00, 32, 0x00, 0, 0, 0, 0, 0x01, 0x00, 24, 0x00];
        ntfs.extend(ticks.to_le_bytes());
        ntfs.extend([0u8; 16]);
        assert_eq!(precise_time(&ntfs), Some(1_704_067_200_000));
        let ut = [0x55, 0x54, 5, 0, 1, 0x00, 0x2D, 0x92, 0x65];
        assert_eq!(precise_time(&ut), Some(1_704_078_592_000));
        // A malformed NTFS field is passed over, and the Info-ZIP time after it still counts.
        let mut bad_ntfs = vec![0x0a, 0x00, 8, 0x00, 0, 0, 0, 0, 0x01, 0x00, 0xFF, 0x00];
        bad_ntfs.extend(ut);
        assert_eq!(precise_time(&bad_ntfs), Some(1_704_078_592_000));
        // An NTFS time that converts to nothing doesn't hide the Info-ZIP time beside it either.
        let mut no_time = vec![0x0a, 0x00, 32, 0x00, 0, 0, 0, 0, 0x01, 0x00, 24, 0x00];
        no_time.extend(u64::MAX.to_le_bytes());
        no_time.extend([0u8; 16]);
        no_time.extend(ut);
        assert_eq!(precise_time(&no_time), Some(1_704_078_592_000));
        assert_eq!(precise_time(&[0x55, 0x54, 9, 0]), None);
        assert_eq!(precise_time(&[]), None);
    }

    #[test]
    fn a_read_of_the_tail_at_or_past_the_end_of_the_file_finds_nothing() {
        let path = std::env::temp_dir().join(format!("glint-zip-tail-{}.bin", std::process::id()));
        std::fs::write(&path, b"0123456789").unwrap();
        let mut tail = ZipTail::open(&path).unwrap();
        let mut buf = [0u8; 4];
        tail.seek(SeekFrom::Start(6)).unwrap();
        assert_eq!((tail.read(&mut buf).unwrap(), &buf), (4, b"6789"));
        // The zip crate seeks where a damaged ZIP64 record says the list of files starts.
        for to in [SeekFrom::Start(10), SeekFrom::Start(11), SeekFrom::End(5)] {
            tail.seek(to).unwrap();
            assert_eq!(tail.read(&mut buf).unwrap(), 0, "{to:?}");
        }
        let _ = std::fs::remove_file(&path);
    }

    /// A seek that a damaged zip asks for before the start of the file, or past what a file can hold, fails as damage,
    /// which is said in the interface's language. It failed with Glint's own English, shown as if Windows had said it.
    #[test]
    fn a_seek_out_of_the_file_is_damage() {
        let path = std::env::temp_dir().join(format!("glint-zip-seek-{}.bin", std::process::id()));
        std::fs::write(&path, b"0123456789").unwrap();
        let mut tail = ZipTail::open(&path).unwrap();
        let before = Failure::from(tail.seek(SeekFrom::End(-11)).unwrap_err());
        assert!(matches!(before, Failure::Damaged(Damage::EndsEarly)), "{before:?}");
        tail.seek(SeekFrom::Start(u64::MAX)).unwrap();
        let past = Failure::from(tail.seek(SeekFrom::Current(1)).unwrap_err());
        assert!(matches!(past, Failure::Damaged(Damage::PastAnyDisk)), "{past:?}");
        // A seek that fails leaves the reader where it was.
        assert_eq!(tail.stream_position().unwrap(), u64::MAX);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn names_unreadable_methods() {
        assert!(matches!(
            zip_problem(true, CompressionMethod::Stored),
            Some(Failure::Encrypted)
        ));
        assert!(
            zip_problem(false, CompressionMethod::ZSTD).is_none(),
            "Glint decodes Zstandard itself"
        );
        assert!(matches!(zip_problem(false, CompressionMethod::MP3), Some(Failure::Unsupported(m)) if m == "MP3"));
        assert!(matches!(
            zip_problem(false, CompressionMethod::AES),
            Some(Failure::Encrypted)
        ));
        assert!(zip_problem(false, CompressionMethod::LZMA).is_none());
        assert!(zip_problem(false, CompressionMethod::Deflated).is_none());
        assert!(zip_problem(false, CompressionMethod::Bzip2).is_none());
    }
}
