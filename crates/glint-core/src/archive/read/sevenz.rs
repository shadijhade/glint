//! Reading 7z archives: the header check before the list of entries is unpacked, what each block holds and whether
//! Glint can decode it, and the entries of a block read through in order.

use super::super::codec::{Crc32Checked, Fused, Zstd};
use super::super::passwords::Kept;
use super::super::stream;
use super::super::tree::{ENCRYPTED, Item, UNREADABLE};
use super::super::{Bomb, Damage, Failure, Unreadable};
use super::{BlockInfo, ItemIndex, MAX_7Z_HEADER, MAX_ENTRIES, SevenZSource, Source};
use glint_model::num::usize_from_u64;
use lzma_rust2::filter::bcj::BcjReader;
use lzma_rust2::filter::delta::DeltaReader;
use sevenz_rust2::encoder_options::AesEncoderOptions;
use sevenz_rust2::{Archive as SevenZ, ArchiveEntry, ArchiveWriter, Block, BlockDecoder, EncoderMethod, Password};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The 7z methods this build can decompress (and filters it can undo).
fn sevenz_supported(id: &[u8]) -> bool {
    [
        EncoderMethod::ID_COPY,
        EncoderMethod::ID_LZMA,
        EncoderMethod::ID_LZMA2,
        EncoderMethod::ID_PPMD,
        EncoderMethod::ID_BZIP2,
        EncoderMethod::ID_DEFLATE,
        EncoderMethod::ID_BCJ_X86,
        EncoderMethod::ID_BCJ_ARM,
        EncoderMethod::ID_BCJ_ARM64,
        EncoderMethod::ID_BCJ_ARM_THUMB,
        EncoderMethod::ID_BCJ_PPC,
        EncoderMethod::ID_BCJ_IA64,
        EncoderMethod::ID_BCJ_SPARC,
        EncoderMethod::ID_BCJ_RISCV,
        EncoderMethod::ID_BCJ2,
        EncoderMethod::ID_DELTA,
        EncoderMethod::ID_LZ4,
    ]
    .contains(&id)
}

/// The filters 7-Zip may put before a compressor: undone after it, in a block Glint decodes itself.
const FILTERS: [&[u8]; 9] = [
    EncoderMethod::ID_BCJ_X86,
    EncoderMethod::ID_BCJ_ARM,
    EncoderMethod::ID_BCJ_ARM64,
    EncoderMethod::ID_BCJ_ARM_THUMB,
    EncoderMethod::ID_BCJ_PPC,
    EncoderMethod::ID_BCJ_IA64,
    EncoderMethod::ID_BCJ_SPARC,
    EncoderMethod::ID_BCJ_RISCV,
    EncoderMethod::ID_DELTA,
];

/// Whether Glint decodes `block` itself: a Zstandard block (as 7-Zip ZS and NanaZip write them, which
/// sevenz-rust2 would decode with the C library), alone or after filters, one coder feeding the next.
fn decoded_here(block: &Block) -> bool {
    let ids = || block.coders.iter().map(sevenz_rust2::Coder::encoder_method_id);
    ids().any(|id| id == EncoderMethod::ID_ZSTD)
        && ids().all(|id| id == EncoderMethod::ID_ZSTD || id == EncoderMethod::ID_COPY || FILTERS.contains(&id))
        && block.ordered_coder_iter().count() == block.coders.len()
}

fn sevenz_method_name(id: &[u8]) -> String {
    match EncoderMethod::by_id(id) {
        Some(m) if m.id() == EncoderMethod::ID_ZSTD => "Zstandard".into(),
        Some(m) => m.name().to_string(),
        None => id.iter().fold(String::from("method "), |mut name, b| {
            let _ = write!(name, "{b:02X}");
            name
        }),
    }
}

/// What each block of a 7z archive holds, and whether Glint can decode it.
fn block_infos(archive: &SevenZ) -> Vec<BlockInfo> {
    let offsets = archive.stream_map.pack_stream_offsets();
    let firsts = archive.stream_map.block_first_pack_stream_index();
    let packed_total: u64 = archive.pack_sizes().iter().sum();
    archive
        .blocks
        .iter()
        .enumerate()
        .map(|(b, block)| {
            let start = firsts.get(b).and_then(|&p| offsets.get(p)).copied().unwrap_or(0);
            let end = firsts
                .get(b + 1)
                .and_then(|&p| offsets.get(p))
                .copied()
                .unwrap_or(packed_total);
            let here = decoded_here(block);
            let encrypted = block
                .coders
                .iter()
                .any(|c| c.encoder_method_id() == EncoderMethod::ID_AES256_SHA256);
            let problem = if here {
                None
            } else {
                block
                    .coders
                    .iter()
                    .map(sevenz_rust2::Coder::encoder_method_id)
                    .find(|&id| id != EncoderMethod::ID_AES256_SHA256 && !sevenz_supported(id))
                    .map(|id| Failure::Unsupported(sevenz_method_name(id)))
            };
            BlockInfo {
                unpacked: block.get_unpack_size(),
                packed: end.saturating_sub(start),
                encrypted,
                problem,
                here,
            }
        })
        .collect()
}

#[cfg(test)]
thread_local! {
    /// The steps the placing loop took, for its test.
    static PLACE_STEPS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Where each entry sits in its block: the block, and how many bytes of it are decompressed before the entry. A
/// block's entries are one run of the archive's list, in order, so one walk over them fills every block.
fn places(files: &[ArchiveEntry], file_block: &[Option<usize>]) -> Vec<Option<(usize, u64)>> {
    let mut place = vec![None; files.len()];
    let (mut block, mut before) = (None, 0u64);
    for ((at, file), &in_block) in place.iter_mut().zip(files).zip(file_block) {
        #[cfg(test)]
        PLACE_STEPS.with(|steps| steps.set(steps.get() + 1));
        let Some(b) = in_block else {
            // No stream of its own: between two blocks, or before the first.
            continue;
        };
        if block != Some(b) {
            block = Some(b);
            before = 0;
        }
        *at = Some((b, before));
        before = before.saturating_add(file.size);
    }
    place
}

/// Lists the 7z at `path`, with `password` for an encrypted list of entries.
///
/// # Errors
///
/// When it isn't a readable 7z, has more than `MAX_ENTRIES` entries, or needs a password it wasn't given, or was given
/// wrong.
pub(super) fn open_7z(path: &Path, password: Option<&Arc<Kept>>) -> Result<(Source, Vec<Item>), Failure> {
    let mut reader = BufReader::new(File::open(path)?);
    let encrypted_list = check_7z_header(&mut reader, password.is_some())?;
    reader.seek(SeekFrom::Start(0))?;
    let used = password.filter(|_| encrypted_list);
    let text = used.map(Kept::read).transpose()?;
    let _key = used.map(|_| KeyInUse::new());
    let archive = SevenZ::read(
        &mut reader,
        &text.as_deref().map_or_else(Password::empty, Password::from),
    )
    .map_err(|e| {
        // A wrong password unpacks the list of entries to noise, which fails however it fails.
        if encrypted_list {
            Failure::WrongPassword(String::new())
        } else {
            sevenz_failure(e)
        }
    })?;
    if archive.files.len() > MAX_ENTRIES {
        return Err(Failure::TooManyEntries(archive.files.len()));
    }
    let blocks = block_infos(&archive);
    // Where each entry sits in its block: everything before it there is decompressed to reach it.
    let place = places(&archive.files, &archive.stream_map.file_block_index);
    // Every entry keeps its index in the archive's list; anti-items (deletions recorded by an update)
    // get no path, so the tree leaves them out.
    let items = archive
        .files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let mut attrs = if f.has_windows_attributes {
                f.windows_attributes & 0xFF
            } else {
                0
            };
            match place.get(i).copied().flatten().map(|(b, _)| blocks.get(b)) {
                Some(Some(block)) if block.encrypted && password.is_none() => attrs |= ENCRYPTED,
                Some(Some(block)) if block.problem.is_none() => {}
                // A block with a problem, or one the archive doesn't have.
                Some(_) => attrs |= UNREADABLE,
                None => {}
            }
            let modified = if f.has_last_modified_date {
                glint_win::time::unix_ms(u64::from(f.last_modified_date)).unwrap_or(0)
            } else {
                0
            };
            let path = if f.is_anti_item { String::new() } else { f.name.clone() };
            Item {
                path,
                dir: f.is_directory,
                size: if f.is_directory { 0 } else { f.size },
                modified,
                attrs,
            }
        })
        .collect();
    Ok((
        Source::SevenZ(Box::new(SevenZSource {
            archive,
            place,
            blocks,
            password: password.cloned(),
        })),
        items,
    ))
}

/// Held while a 7z is read or written with a password. sevenz-rust2 keeps the last key it made of one for as long as the
/// app runs, for the archive's next block; once there is none of these any more, it keeps it no longer.
pub(in super::super) struct KeyInUse(());

/// How many there are.
static KEYS_IN_USE: Mutex<usize> = Mutex::new(0);

fn keys_in_use() -> MutexGuard<'static, usize> {
    KEYS_IN_USE.lock().unwrap_or_else(PoisonError::into_inner)
}

impl KeyInUse {
    pub(in super::super) fn new() -> Self {
        *keys_in_use() += 1;
        Self(())
    }
}

impl Drop for KeyInUse {
    fn drop(&mut self) {
        let mut left = keys_in_use();
        *left -= 1;
        // Whoever comes now waits until it's done.
        if *left == 0 {
            // It has no reason to fail: the archive is in memory, and nobody reads it.
            let _ = forget_key();
        }
    }
}

/// Has sevenz-rust2 make the key of a password that is no secret. It keeps one key, so that one takes the last one's place.
///
/// # Errors
///
/// When the archive it's made for can't be written.
fn forget_key() -> Result<(), sevenz_rust2::Error> {
    let no_secret = AesEncoderOptions {
        password: Password::from("-"),
        iv: [0; 16],
        salt: [0; 16],
        num_cycles_power: 0,
    };
    let mut archive = ArchiveWriter::new(io::Cursor::new(Vec::new()))?;
    archive.set_content_methods(vec![no_secret.into()]);
    archive.push_archive_entry(ArchiveEntry::new_file("-"), Some(&b"-"[..]))?;
    Ok(())
}

fn sevenz_failure(e: sevenz_rust2::Error) -> Failure {
    use sevenz_rust2::Error;
    match e {
        Error::PasswordRequired | Error::MaybeBadPassword(_) => Failure::Encrypted,
        Error::UnsupportedCompressionMethod(m) if m.contains("AES") => Failure::Encrypted,
        Error::UnsupportedCompressionMethod(m) => Failure::Unsupported(m),
        Error::Io(e, _) | Error::FileOpen(e, _) => Failure::from(e),
        Error::ChecksumVerificationFailed => Failure::Damaged(Damage::SomeChecksum),
        Error::NextHeaderCrcMismatch => Failure::Damaged(Damage::ListChecksum),
        Error::BadSignature(_) => Failure::Damaged(Damage::NotSevenZip),
        Error::UnsupportedVersion { major, minor } => Failure::Unreadable(Unreadable::SevenZipVersion { major, minor }),
        Error::MaxMemLimited { .. } => Failure::Bomb(Bomb::TooMuchMemory),
        other => Failure::Damaged(Damage::SevenZip(other.to_string())),
    }
}

/// A 7z's list of entries is usually compressed itself, and the archive says how big it unpacks to.
/// That's checked before the archive is read: a crafted few-kilobyte header could otherwise unpack
/// to more memory than the PC has. Also spots a list of entries that's encrypted, which takes a
/// password to read (true when it is, and there's one).
///
/// # Errors
///
/// When the file ends before its header or its list of entries, isn't a 7z, has a list that unpacks past the limit or
/// is damaged, or is encrypted and `password` is false.
fn check_7z_header(reader: &mut (impl Read + Seek), password: bool) -> Result<bool, Failure> {
    let len = reader.seek(SeekFrom::End(0))?;
    reader.seek(SeekFrom::Start(0))?;
    let mut start = [0u8; 32];
    reader
        .read_exact(&mut start)
        .map_err(|_| Failure::Damaged(Damage::EndsBeforeHeader))?;
    if &start[..6] != b"7z\xBC\xAF\x27\x1C" {
        return Err(Failure::Damaged(Damage::NotSevenZip));
    }
    let u64_at = |at: usize| {
        start
            .get(at..)
            .and_then(<[u8]>::first_chunk)
            .map(|bytes| u64::from_le_bytes(*bytes))
    };
    let (Some(offset), Some(size)) = (u64_at(12), u64_at(20)) else {
        return Err(Failure::Damaged(Damage::EndsBeforeHeader));
    };
    if size == 0 {
        // An empty archive, or one still being written: sevenz-rust2 looks for the header itself.
        return Ok(false);
    }
    let at = offset
        .checked_add(32)
        .filter(|&at| at.checked_add(size).is_some_and(|end| end <= len));
    let Some(at) = at else {
        return Err(Failure::Damaged(Damage::EndsBeforeList));
    };
    if size > MAX_7Z_HEADER {
        return Err(Failure::Bomb(Bomb::ListSize(size)));
    }
    reader.seek(SeekFrom::Start(at))?;
    // An encoded header's description is short; its first kilobytes are enough.
    let mut header = vec![0u8; size.min(64 << 10) as usize];
    reader.read_exact(&mut header)?;
    let Some((&0x17, encoded)) = header.split_first() else {
        return Ok(false);
    };
    let info = encoded_header_info(encoded).ok_or(Failure::Damaged(Damage::ListUnreadable))?;
    if info.encrypted && !password {
        return Err(Failure::EncryptedList(String::new()));
    }
    if info.largest > MAX_7Z_HEADER {
        return Err(Failure::Bomb(Bomb::ListUnpacks(info.largest)));
    }
    Ok(info.encrypted)
}

struct EncodedHeader {
    largest: u64,
    encrypted: bool,
}

/// Reads the streams info of a 7z encoded header just far enough to know how big it unpacks to
/// and whether it's encrypted. None if it's malformed.
fn encoded_header_info(bytes: &[u8]) -> Option<EncodedHeader> {
    let mut r = Bytes { bytes, at: 0 };
    let mut info = EncodedHeader {
        largest: 0,
        encrypted: false,
    };
    let mut outs_per_folder = Vec::new();
    loop {
        match r.number()? {
            0x00 => return Some(info),
            // Substreams info comes last, after the sizes that matter here.
            0x08 if !outs_per_folder.is_empty() => return Some(info),
            // Pack info: position, count, then sizes and CRCs up to its end.
            0x06 => {
                r.number()?;
                let streams = r.count()?;
                loop {
                    match r.number()? {
                        0x00 => break,
                        0x09 => {
                            for _ in 0..streams {
                                r.number()?;
                            }
                        }
                        0x0A => r.skip_digests(streams)?,
                        _ => return None,
                    }
                }
            }
            // Unpack info: the folders' coders, then every output stream's size.
            0x07 => {
                if r.number()? != 0x0B {
                    return None;
                }
                let folders = r.count()?;
                if r.byte()? != 0 {
                    return None;
                }
                for _ in 0..folders {
                    let coders = r.count()?;
                    let (mut ins, mut outs) = (0usize, 0usize);
                    for _ in 0..coders {
                        let main = r.byte()?;
                        let id = r.take((main & 0x0F) as usize)?;
                        if id == EncoderMethod::ID_AES256_SHA256 {
                            info.encrypted = true;
                        }
                        let (i, o) = if main & 0x10 != 0 {
                            (r.count()?, r.count()?)
                        } else {
                            (1, 1)
                        };
                        ins = ins.checked_add(i)?;
                        outs = outs.checked_add(o)?;
                        if main & 0x20 != 0 {
                            let props = r.count()?;
                            r.take(props)?;
                        }
                    }
                    let pairs = outs.checked_sub(1)?;
                    for _ in 0..pairs {
                        r.number()?;
                        r.number()?;
                    }
                    let packed = ins.checked_sub(pairs)?;
                    if packed > 1 {
                        for _ in 0..packed {
                            r.number()?;
                        }
                    }
                    outs_per_folder.push(outs);
                }
                if r.number()? != 0x0C {
                    return None;
                }
                for &outs in &outs_per_folder {
                    for _ in 0..outs {
                        info.largest = info.largest.max(r.number()?);
                    }
                }
                loop {
                    match r.number()? {
                        0x00 => break,
                        0x0A => r.skip_digests(folders)?,
                        _ => return None,
                    }
                }
            }
            _ => return None,
        }
    }
}

/// A cursor over 7z header bytes.
struct Bytes<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bytes<'_> {
    fn byte(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(b)
    }

    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let end = self.at.checked_add(n)?;
        let slice = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(slice)
    }

    /// 7z's variable-length number: the first byte's leading 1 bits say how many bytes follow.
    fn number(&mut self) -> Option<u64> {
        let first = self.byte()?;
        let mut mask = 0x80u8;
        let mut value = 0u64;
        for i in 0..8 {
            if first & mask == 0 {
                let high = u64::from(first & mask.wrapping_sub(1));
                return Some(value | (high << (8 * i)));
            }
            value |= u64::from(self.byte()?) << (8 * i);
            mask >>= 1;
        }
        Some(value)
    }

    /// A count of things that each take at least a byte: never more than the bytes left.
    fn count(&mut self) -> Option<usize> {
        let n = self.number()?;
        (n <= (self.bytes.len() - self.at) as u64).then_some(usize_from_u64(n))
    }

    fn skip_digests(&mut self, n: usize) -> Option<()> {
        let all = self.byte()? != 0;
        let defined = if all {
            n
        } else {
            let bits = self.take(n.div_ceil(8))?;
            (0..n)
                .filter(|i| bits.get(i / 8).is_some_and(|byte| byte & (0x80 >> (i % 8)) != 0))
                .count()
        };
        self.take(defined.checked_mul(4)?)?;
        Some(())
    }
}

impl SevenZSource {
    /// What keeps `block` from being read: its encryption, with no password, or a method, or that the archive doesn't
    /// have it.
    pub(super) fn block_problem(&self, block: usize) -> Option<Failure> {
        let Some(b) = self.blocks.get(block) else {
            return Some(Failure::Damaged(Damage::MissingBlock));
        };
        if b.encrypted && self.password.is_none() {
            Some(Failure::Encrypted)
        } else {
            b.problem.clone()
        }
    }

    pub(super) fn read_each(
        &self,
        file: &Path,
        items: &[ItemIndex],
        each: &mut dyn FnMut(ItemIndex, &mut dyn Read) -> bool,
        skipped: &mut dyn FnMut(u64) -> bool,
    ) -> Vec<(ItemIndex, Failure)> {
        let mut failed = Vec::new();
        let by_block = self.by_block(items, each, &mut failed);
        let encrypted = |block: &usize| self.blocks.get(*block).is_some_and(|b| b.encrypted);
        let used = self.password.as_ref().filter(|_| by_block.keys().any(encrypted));
        let opened = used.map(Kept::read).transpose();
        let (text, mut source) = match opened.and_then(|text| Ok((text, File::open(file)?))) {
            Ok((text, file)) => (text, BufReader::with_capacity(256 << 10, file)),
            Err(failure) => {
                failed.extend(by_block.into_values().flatten().map(|i| (i, failure.clone())));
                return failed;
            }
        };
        let _key = used.map(|_| KeyInUse::new());
        let password = text.as_deref().map_or_else(Password::empty, Password::from);
        let mut stopped = false;
        for (block, mut wanted) in by_block {
            if stopped {
                failed.extend(wanted.into_iter().map(|i| (i, Failure::Cancelled)));
                continue;
            }
            wanted.sort_unstable();
            let (unread, stop) = self.read_block(block, &wanted, &mut source, &password, each, skipped);
            failed.extend(unread);
            stopped = stop;
        }
        failed
    }

    /// `items` by the block each is in. An item whose block can't be read goes to `failed` at once, and an empty file
    /// (no data) goes to `each` at once.
    fn by_block(
        &self,
        items: &[ItemIndex],
        each: &mut dyn FnMut(ItemIndex, &mut dyn Read) -> bool,
        failed: &mut Vec<(ItemIndex, Failure)>,
    ) -> BTreeMap<usize, Vec<ItemIndex>> {
        let mut by_block: BTreeMap<usize, Vec<ItemIndex>> = BTreeMap::new();
        for &item in items {
            match self.place.get(item).copied().flatten() {
                Some((block, _)) => match self.block_problem(block) {
                    Some(problem) => failed.push((item, problem)),
                    None => by_block.entry(block).or_default().push(item),
                },
                // No data: an empty file.
                None => {
                    if !each(item, &mut io::empty()) {
                        failed.push((item, Failure::Cancelled));
                    }
                }
            }
        }
        by_block
    }

    /// Reads `wanted` (sorted) out of `block`, reading through the entries between them. Returns the items that weren't
    /// read, each with why, and whether `each` or `skipped` stopped the reading.
    fn read_block(
        &self,
        block: usize,
        wanted: &[ItemIndex],
        source: &mut BufReader<File>,
        password: &Password,
        each: &mut dyn FnMut(ItemIndex, &mut dyn Read) -> bool,
        skipped: &mut dyn FnMut(u64) -> bool,
    ) -> (Vec<(ItemIndex, Failure)>, bool) {
        let mut stopped = false;
        // `by_block` passes only blocks without a problem, which `block_problem` finds in `blocks`.
        let (Some(&first), Some(info)) = (
            self.archive.stream_map.block_first_file_index.get(block),
            self.blocks.get(block),
        ) else {
            let missing = Failure::Damaged(Damage::MissingBlock);
            return (wanted.iter().map(|&i| (i, missing.clone())).collect(), stopped);
        };
        let last = *wanted.last().unwrap_or(&first);
        let mut next = first;
        let mut done = Vec::new();
        let mut on_entry = |entry: &ArchiveEntry, reader: &mut dyn Read| -> Result<bool, sevenz_rust2::Error> {
            let index = next;
            next += 1;
            if wanted.binary_search(&index).is_ok() {
                done.push(index);
                // Damage stops the block here: lzma-rust2 can loop forever when read on after an error.
                let mut fused = Fused::new(reader);
                let go = each(index, &mut fused);
                if let Some(e) = fused.error() {
                    return Err(e.into());
                }
                if !go {
                    stopped = true;
                    return Ok(false);
                }
            } else {
                // Read through what's not wanted: what comes after it in the block depends on it.
                let mut sink = stream::Progress {
                    skipped: &mut *skipped,
                    stop: false,
                };
                let copied = io::copy(&mut reader.take(entry.size), &mut sink);
                // Checked before the error, because a stop is also an error but isn't damage or a wrong password.
                if sink.stop {
                    stopped = true;
                    return Ok(false);
                }
                copied?;
            }
            Ok(index < last)
        };
        let decoded = if info.here {
            block_entries_here(&self.archive, block, source, &mut on_entry)
        } else {
            BlockDecoder::new(1, block, &self.archive, password, source).for_each_entries(&mut on_entry)
        };
        let unread = if let Err(e) = decoded {
            // A wrong password decrypts to noise, which fails however it fails.
            let failure = if info.encrypted {
                Failure::WrongPassword(String::new())
            } else {
                sevenz_failure(e)
            };
            wanted
                .iter()
                .filter(|i| !done.contains(i))
                .map(|&i| (i, failure.clone()))
                .collect()
        } else {
            wanted
                .iter()
                .filter(|i| !done.contains(i))
                .map(|&i| (i, Failure::Cancelled))
                .collect()
        };
        (unread, stopped)
    }
}

/// Decodes a block Glint reads itself (`decoded_here`) and hands each of its entries to `each`, as
/// sevenz-rust2's `for_each_entries` does: the packed stream goes through each coder in turn (none
/// past the size the archive gives its output), and each entry is cut to its size and checked against
/// its CRC32 once read to its end.
///
/// # Errors
///
/// When the block can't be read or decoded, an entry fails its CRC32, or `each` fails.
fn block_entries_here<R: Read + Seek>(
    archive: &SevenZ,
    block: usize,
    source: &mut R,
    each: &mut dyn FnMut(&ArchiveEntry, &mut dyn Read) -> Result<bool, sevenz_rust2::Error>,
) -> Result<bool, sevenz_rust2::Error> {
    let b = archive
        .blocks
        .get(block)
        .ok_or_else(|| sevenz_rust2::Error::Other("no such block".into()))?;
    let pack = archive.stream_map.block_first_pack_stream_index().get(block).copied();
    let at = pack.and_then(|p| {
        Some((
            archive.stream_map.pack_stream_offsets().get(p)?,
            archive.pack_sizes().get(p)?,
        ))
    });
    let (offset, size) = at
        .and_then(|(&offset, &size)| {
            Some((
                sevenz_rust2::SIGNATURE_HEADER_SIZE
                    .checked_add(archive.pack_pos())?
                    .checked_add(offset)?,
                size,
            ))
        })
        .ok_or_else(|| sevenz_rust2::Error::Other("block offset out of range".into()))?;
    source.seek(SeekFrom::Start(offset))?;
    let mut reader: Box<dyn Read + '_> = Box::new(source.by_ref().take(size));
    for (index, coder) in b.ordered_coder_iter() {
        let id = coder.encoder_method_id();
        reader = if id == EncoderMethod::ID_ZSTD {
            Box::new(Fused::new(Zstd::new(BufReader::new(reader))))
        } else if id == EncoderMethod::ID_DELTA {
            // A distance of 1 to 256, stored less one.
            Box::new(DeltaReader::new(
                reader,
                coder.properties().first().map_or(1, |&d| d as usize + 1),
            ))
        } else if id == EncoderMethod::ID_BCJ_X86 {
            Box::new(BcjReader::new_x86(reader, 0))
        } else if id == EncoderMethod::ID_BCJ_ARM {
            Box::new(BcjReader::new_arm(reader, 0))
        } else if id == EncoderMethod::ID_BCJ_ARM64 {
            Box::new(BcjReader::new_arm64(reader, 0))
        } else if id == EncoderMethod::ID_BCJ_ARM_THUMB {
            Box::new(BcjReader::new_arm_thumb(reader, 0))
        } else if id == EncoderMethod::ID_BCJ_PPC {
            Box::new(BcjReader::new_ppc(reader, 0))
        } else if id == EncoderMethod::ID_BCJ_IA64 {
            Box::new(BcjReader::new_ia64(reader, 0))
        } else if id == EncoderMethod::ID_BCJ_SPARC {
            Box::new(BcjReader::new_sparc(reader, 0))
        } else if id == EncoderMethod::ID_BCJ_RISCV {
            Box::new(BcjReader::new_riscv(reader, 0))
        } else {
            reader
        };
        reader = Box::new(reader.take(b.get_unpack_size_at_index(index)));
    }
    let first = archive
        .stream_map
        .block_first_file_index
        .get(block)
        .copied()
        .unwrap_or(0);
    let count = BlockDecoder::new(1, block, archive, &Password::empty(), &mut io::Cursor::new([0u8; 0])).entry_count();
    let files = archive
        .files
        .get(first..first.saturating_add(count))
        .ok_or_else(|| sevenz_rust2::Error::Other("block entries out of range".into()))?;
    for file in files {
        if !(file.has_stream && file.size > 0) {
            if !each(file, &mut io::empty())? {
                return Ok(false);
            }
            continue;
        }
        // A block of one file may keep that file's CRC as the block's own.
        let crc = if file.has_crc {
            Some(file.crc)
        } else {
            (b.has_crc && count == 1).then_some(b.crc)
        }
        // A 7z CRC is 32 bits wide.
        .and_then(|crc| u32::try_from(crc).ok());
        let mut entry = (&mut reader).take(file.size);
        let go = match crc {
            Some(crc) => each(file, &mut Crc32Checked::new(&mut entry, crc))?,
            None => each(file, &mut entry)?,
        };
        if !go {
            return Ok(false);
        }
        // Whatever `each` left of the entry, so the next starts where it should.
        io::copy(&mut entry, &mut io::sink())?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn reads_7z_numbers() {
        let mut r = Bytes {
            bytes: &[0x05, 0x80, 0xFF, 0xC1, 0x02, 0x03, 0xFF, 1, 2, 3, 4, 5, 6, 7, 8],
            at: 0,
        };
        assert_eq!(r.number(), Some(5));
        assert_eq!(r.number(), Some(0xFF));
        assert_eq!(r.number(), Some(0x01_0302));
        assert_eq!(r.number(), Some(0x0807_0605_0403_0201));
        assert_eq!(r.number(), None);
    }

    #[test]
    fn finds_how_big_an_encoded_header_unpacks() {
        // Pack info (pos 0, 1 stream, size 10), one folder with LZMA, unpacked size 300, CRC.
        let mut header = vec![0x06, 0x00, 0x01, 0x09, 0x0A, 0x00];
        header.extend([
            0x07, 0x0B, 0x01, 0x00, 0x01, 0x23, 0x03, 0x01, 0x01, 0x05, 0x5D, 0x00, 0x10, 0x00, 0x00,
        ]);
        header.extend([0x0C, 0x81, 0x2C, 0x0A, 0x01, 0xAA, 0xBB, 0xCC, 0xDD, 0x00, 0x00]);
        let info = encoded_header_info(&header).unwrap();
        assert_eq!((info.largest, info.encrypted), (300, false));
        // The same with AES in front of LZMA (two coders, one bind pair).
        let mut aes = vec![0x06, 0x00, 0x01, 0x09, 0x0A, 0x00];
        aes.extend([
            0x07, 0x0B, 0x01, 0x00, 0x02, 0x24, 0x06, 0xF1, 0x07, 0x01, 0x01, 0x00, 0x23, 0x03, 0x01, 0x01, 0x05, 0x5D,
            0x00, 0x10, 0x00, 0x00, 0x01, 0x00,
        ]);
        aes.extend([0x0C, 0x20, 0x81, 0x2C, 0x00, 0x00]);
        let info = encoded_header_info(&aes).unwrap();
        assert_eq!((info.largest, info.encrypted), (300, true));
        // As sevenz-rust2 writes it: substreams info (a CRC) after the sizes.
        let written = [
            0x06, 0x1d, 0x01, 0x09, 0x69, 0x0a, 0x01, 0xe6, 0x3d, 0xc5, 0x79, 0x00, 0x07, 0x0b, 0x01, 0x00, 0x01, 0x23,
            0x03, 0x01, 0x01, 0x05, 0x5d, 0x00, 0x00, 0x80, 0x00, 0x0c, 0x80, 0x9c, 0x00, 0x08, 0x0a, 0x01, 0xda, 0x88,
            0xa1, 0x05, 0x00, 0x00,
        ];
        let info = encoded_header_info(&written).unwrap();
        assert_eq!((info.largest, info.encrypted), (156, false));
        // Truncated anywhere: refused, never a panic.
        for cut in 0..header.len() {
            let _ = encoded_header_info(&header[..cut]);
        }
        // A count bigger than what's left can't be.
        assert!(encoded_header_info(&[0x07, 0x0B, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F]).is_none());
    }

    /// The steps the placing loop took since the last call.
    fn taken_steps() -> u64 {
        PLACE_STEPS.with(std::cell::Cell::take)
    }

    #[test]
    fn placing_entries_walks_the_files_once_and_not_once_for_each_block() {
        // 200,000 files in 2,000 blocks of a hundred: starting each block from the archive's first entry is
        // 100 * (0 + 1 + … + 1999) + 200,000 steps, about 2e8.
        let files: Vec<ArchiveEntry> = (0..200_000)
            .map(|n| {
                let mut file = ArchiveEntry::new_file(&format!("file-{n}.txt"));
                file.size = 1;
                file
            })
            .collect();
        let file_block: Vec<Option<usize>> = (0..files.len()).map(|i| Some(i / 100)).collect();
        let place = places(&files, &file_block);
        let steps = taken_steps();
        assert!(steps < 1_000_000, "{steps} steps");
        assert_eq!(place.len(), files.len());
        assert_eq!(place[0], Some((0, 0)));
        assert_eq!(place[99], Some((0, 99)));
        assert_eq!(place[100], Some((1, 0)));
        assert_eq!(place[150], Some((1, 50)));
        assert_eq!(place[199_999], Some((1999, 99)));
    }

    /// Bytes as a 7z header has them: its property ids, small numbers, the first bytes of long ones, AES's and LZMA's
    /// method ids, and anything.
    fn any_header_bytes() -> impl Strategy<Value = Vec<u8>> {
        const PIECES: &[u8] = &[
            0x00, 0x01, 0x02, 0x04, 0x06, 0x07, 0x08, 0x09, 0x0A, 0x0B, 0x0C, 0x17, 0x23, 0x24, 0x5D, 0x80, 0xC0, 0xFF,
        ];
        let byte = prop_oneof![3 => prop::sample::select(PIECES), 1 => any::<u8>()];
        prop::collection::vec(byte, 0..200)
    }

    proptest! {
        #[test]
        fn an_encoded_header_of_any_bytes_is_read_or_refused(bytes in any_header_bytes()) {
            let _ = encoded_header_info(&bytes);
        }

        #[test]
        fn a_start_header_saying_anything_is_checked_or_refused(
            offset in prop_oneof![0u64..64, any::<u64>()],
            size in prop_oneof![0u64..300, any::<u64>()],
            next in any_header_bytes(),
            encoded: bool,
            password: bool,
        ) {
            let mut bytes = b"7z\xBC\xAF\x27\x1C\x00\x04".to_vec();
            // The start header's CRC, which sevenz-rust2 checks, not this.
            bytes.extend([0; 4]);
            bytes.extend(offset.to_le_bytes());
            bytes.extend(size.to_le_bytes());
            bytes.extend([0; 4]);
            if encoded {
                bytes.push(0x17);
            }
            bytes.extend(next);
            let _ = check_7z_header(&mut io::Cursor::new(bytes), password);
        }
    }
}
