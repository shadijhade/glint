//! Reading a tar archive's entries as its headers go by: ustar, GNU long names and links, and PAX
//! headers (path, link, size and time), with every header's checksum checked. Glint reads tar itself
//! rather than with the tar crate, which reads a GNU long name or a PAX header into memory however
//! big it says it is.

use super::tree::{Item, UNREADABLE};
use super::{Bomb, Damage, Failure, Unreadable};
use glint_model::num::{saturating_i64, usize_from_u64};
use std::io::{self, Read};

/// The longest name a GNU long-name entry may give (Windows' paths stop well before).
const MAX_LONG_NAME: u64 = 64 << 10;
/// The biggest PAX header read.
const MAX_PAX: u64 = 1 << 20;
/// Sizes past this are taken for damage (no disk holds an entry that big).
const MAX_SIZE: u64 = 1 << 62;

/// Where an entry's bytes are in the (decompressed) tar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Data {
    /// `size` bytes at `offset`.
    At { offset: u64, size: u64 },
    /// A link's target, given as a small file holding it (as zips' links are extracted).
    Inline(Box<[u8]>),
    /// A hard link to an earlier entry: its bytes (resolved once all are read).
    LinkTo(String),
    /// Nothing to read: a folder, or what can't be extracted (`problem`).
    None,
}

/// One entry: what the tree shows of it, and where its bytes are.
#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub item: Item,
    pub data: Data,
    pub problem: Option<Failure>,
}

/// Whether a 512-byte block looks like a tar header: "ustar" at 257, or (old tars) a checksum that
/// adds up.
pub(super) fn is_header(block: &[u8]) -> bool {
    block.len() >= 512
        && (block.get(257..).is_some_and(|at| at.starts_with(b"ustar")) || checksum_ok(block))
        && block.iter().any(|&b| b != 0)
}

fn checksum_ok(block: &[u8]) -> bool {
    let Some(stored) = block.get(148..156).and_then(number) else {
        return false;
    };
    let unsigned: u64 = block
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if (148..156).contains(&i) {
                u64::from(b' ')
            } else {
                u64::from(b)
            }
        })
        .sum();
    let signed: i64 = block
        .iter()
        .enumerate()
        .map(|(i, &b)| {
            if (148..156).contains(&i) {
                i64::from(b' ')
            } else {
                i64::from(b.cast_signed())
            }
        })
        .sum();
    stored == unsigned || stored.cast_signed() == signed
}

/// A header's number: octal digits (spaces and NULs around them), or base-256 when the high bit of
/// the first byte is set (GNU's way for sizes past 8 GB).
fn number(field: &[u8]) -> Option<u64> {
    if let Some((&first, rest)) = field.split_first()
        && first & 0x80 != 0
    {
        let mut value = u64::from(first & 0x7F);
        for &b in rest {
            value = value.checked_mul(256)?.checked_add(u64::from(b))?;
        }
        return Some(value);
    }
    let digits = field
        .iter()
        .copied()
        .skip_while(|&b| b == b' ' || b == 0)
        .take_while(|&b| (b'0'..=b'7').contains(&b));
    let mut value = 0u64;
    let mut any = false;
    for d in digits {
        value = value.checked_mul(8)?.checked_add(u64::from(d - b'0'))?;
        any = true;
    }
    // An all-blank field is 0 (some writers leave the mtime of a link empty).
    Some(if any { value } else { 0 })
}

/// A header's time field (seconds since 1970) in milliseconds, 0 when it doesn't read. A base-256 field is two's
/// complement (GNU writes times before 1970 that way) and can hold more than `i64` does, so the time saturates at
/// the earliest and the latest there is.
fn header_time(field: &[u8]) -> i64 {
    let seconds = match field.split_first() {
        Some((&first, rest)) if first & 0x80 != 0 => {
            let mut value = i128::from(first & 0x7F);
            for &b in rest {
                value = value * 256 + i128::from(b);
            }
            if first & 0x40 != 0 {
                value -= 1i128 << (8 * field.len() - 1);
            }
            i64::try_from(value).unwrap_or(if value < 0 { i64::MIN } else { i64::MAX })
        }
        _ => i64::try_from(number(field).unwrap_or(0)).unwrap_or(i64::MAX),
    };
    seconds.saturating_mul(1000)
}

/// A NUL-ended text field.
fn text(field: &[u8]) -> &[u8] {
    field.split(|&b| b == 0).next().unwrap_or_default()
}

fn name(bytes: &[u8]) -> String {
    super::read::zip_name(bytes, true)
}

/// Reads exactly `n` bytes into a buffer, failing at the end of the tar.
///
/// # Errors
///
/// When the tar ends before `n` bytes or can't be read.
fn read_vec(reader: &mut impl Read, n: u64) -> Result<Vec<u8>, Failure> {
    let mut buf = Vec::with_capacity(usize_from_u64(n));
    reader.take(n).read_to_end(&mut buf)?;
    if buf.len() as u64 != n {
        return Err(Failure::Damaged(Damage::EndsEarly));
    }
    Ok(buf)
}

/// How `walk` passes over data it doesn't need: by reading it (a compressed stream), or with a
/// seek (a plain tar on disk). Returns how many bytes it passed.
pub(super) type Skip<'a, R> = &'a mut dyn FnMut(&mut R, u64) -> io::Result<u64>;

/// Passes over `n` bytes by reading them.
///
/// # Errors
///
/// When `reader` fails.
pub(super) fn read_through<R: Read>(reader: &mut R, n: u64) -> io::Result<u64> {
    io::copy(&mut reader.take(n), &mut io::sink())
}

/// Passes over `n` bytes with `skip_by`.
///
/// # Errors
///
/// When the tar ends first, or `skip_by` fails.
fn skip<R: Read>(reader: &mut R, n: u64, skip_by: Skip<'_, R>) -> Result<(), Failure> {
    if n > 0 && skip_by(reader, n)? != n {
        return Err(Failure::Damaged(Damage::EndsEarly));
    }
    Ok(())
}

/// The bytes an entry of `size` takes: whole 512-byte blocks.
///
/// # Errors
///
/// When they are more than a `u64` counts.
fn padded(size: u64) -> Result<u64, Failure> {
    size.div_ceil(512).checked_mul(512).ok_or_else(past_any_disk)
}

/// `at` moved on by `by` bytes, the stream's position after them.
///
/// # Errors
///
/// When it is past what a `u64` counts.
fn moved(at: u64, by: u64) -> Result<u64, Failure> {
    at.checked_add(by).ok_or_else(past_any_disk)
}

/// A tar whose entries reach past what any disk holds.
fn past_any_disk() -> Failure {
    Failure::Damaged(Damage::TarPastAnyDisk)
}

/// A PAX `size` record's value.
#[derive(Clone, Copy)]
enum PaxSize {
    /// A size no greater than [`MAX_SIZE`].
    Bytes(u64),
    /// One that doesn't read as a number, or is past [`MAX_SIZE`], as a header's own size can't be.
    Wrong,
}

/// PAX records ("length key=value\n"): path, linkpath, size and mtime are what Glint uses.
#[derive(Default)]
struct Pax {
    path: Option<String>,
    link: Option<String>,
    size: Option<PaxSize>,
    mtime: Option<i64>,
}

fn parse_pax(bytes: &[u8], into: &mut Pax) {
    let mut rest = bytes;
    // Each record's length counts the whole record: the length itself, the space and the newline.
    while let Some(space) = rest.iter().position(|&b| b == b' ') {
        let len = rest
            .get(..space)
            .and_then(|l| std::str::from_utf8(l).ok())
            .and_then(|l| l.parse::<usize>().ok());
        let Some((record, after)) = len
            .filter(|&len| len > space)
            .and_then(|len| rest.split_at_checked(len))
        else {
            return;
        };
        let record = record.get(space + 1..).unwrap_or_default();
        let record = record.strip_suffix(b"\n").unwrap_or(record);
        let mut halves = record.splitn(2, |&b| b == b'=');
        if let (Some(key), Some(value)) = (halves.next(), halves.next()) {
            match key {
                b"path" => into.path = Some(name(value)),
                b"linkpath" => into.link = Some(name(value)),
                b"size" => {
                    let size = std::str::from_utf8(value).ok().and_then(|v| v.parse::<u64>().ok());
                    into.size = Some(size.filter(|&s| s <= MAX_SIZE).map_or(PaxSize::Wrong, PaxSize::Bytes));
                }
                b"mtime" => {
                    into.mtime = std::str::from_utf8(value)
                        .ok()
                        .and_then(|v| v.parse::<f64>().ok())
                        .map(|s| saturating_i64(s * 1000.0));
                }
                _ => {}
            }
        }
        rest = after;
    }
}

/// What extended headers say about the next entry (and, for the time, about every one after).
#[derive(Default)]
struct Pending {
    long_name: Option<String>,
    long_link: Option<String>,
    pax: Pax,
    global_mtime: Option<i64>,
}

/// Reads the data of an extended header of `kind` (`size` bytes, padded to blocks) into `pending`,
/// and returns the bytes it took in the stream.
///
/// # Errors
///
/// When the header is bigger than a tar's names or extended headers may be, or the tar ends in it or can't be read.
fn read_extended<R: Read>(
    reader: &mut R,
    kind: u8,
    size: u64,
    skip_by: Skip<'_, R>,
    pending: &mut Pending,
) -> Result<u64, Failure> {
    if matches!(kind, b'L' | b'K') && size > MAX_LONG_NAME {
        return Err(Failure::Bomb(Bomb::TarName(size)));
    }
    if matches!(kind, b'x' | b'g') && size > MAX_PAX {
        return Err(Failure::Bomb(Bomb::TarHeader(size)));
    }
    let bytes = read_vec(reader, size)?;
    let whole = padded(size)?;
    skip(reader, whole - size, skip_by)?;
    match kind {
        // GNU long name and link name: the next header's, in this entry's data.
        b'L' => pending.long_name = Some(name(text(&bytes))),
        b'K' => pending.long_link = Some(name(text(&bytes))),
        // PAX: for the next entry ('x'), or for every one after ('g', of which only the time counts).
        b'x' => parse_pax(&bytes, &mut pending.pax),
        _ => {
            let mut global = Pax::default();
            parse_pax(&bytes, &mut global);
            pending.global_mtime = global.mtime.or(pending.global_mtime);
        }
    }
    Ok(whole)
}

/// The entry a header block of `kind` describes, whose data starts `data_at` bytes into the stream
/// (none for devices, FIFOs and volume labels), and how many bytes of data it stores.
///
/// # Errors
///
/// When a PAX header gives the entry a size that doesn't read, or that no disk holds.
fn entry_of(
    block: &[u8; 512],
    kind: u8,
    size: u64,
    data_at: u64,
    pending: &mut Pending,
) -> Result<(u64, Option<Entry>), Failure> {
    let ustar = block[257..263] == *b"ustar\0";
    // Each pending name is taken even when another wins, so none is left over for the next entry.
    let long_name = pending.long_name.take();
    let path = pending.pax.path.take().or(long_name).unwrap_or_else(|| {
        let own = text(&block[..100]);
        // ustar's prefix holds the folders of a path too long for the name field.
        let prefix = if ustar { text(&block[345..500]) } else { &[] };
        if prefix.is_empty() {
            name(own)
        } else {
            format!("{}/{}", name(prefix), name(own))
        }
    });
    let long_link = pending.long_link.take();
    let link = pending
        .pax
        .link
        .take()
        .or(long_link)
        .unwrap_or_else(|| name(text(&block[157..257])));
    let size = match pending.pax.size.take() {
        Some(PaxSize::Bytes(size)) => size,
        Some(PaxSize::Wrong) => return Err(Failure::Damaged(Damage::PaxNoSize)),
        None => size,
    };
    let modified = pending
        .pax
        .mtime
        .take()
        .or(pending.global_mtime)
        .unwrap_or_else(|| header_time(&block[136..148]));
    // Only what Windows has: read-only when nobody may write it.
    let mode = number(&block[100..108]).unwrap_or(0o644);
    let attrs = u32::from(mode & 0o222 == 0);
    // What the entry's own header says it stores (a hard link's data is its target's).
    let stored = match kind {
        b'1' | b'2' | b'3' | b'4' | b'5' | b'6' => 0,
        _ => size,
    };
    let item = |dir: bool, size: u64, attrs: u32| Item {
        path: path.clone(),
        dir,
        size,
        modified,
        attrs,
    };
    let entry = match kind {
        b'5' | b'D' => Entry {
            item: item(true, 0, attrs),
            data: Data::None,
            problem: None,
        },
        // A symlink: a small file holding where it points.
        b'2' => Entry {
            item: item(false, link.len() as u64, attrs),
            data: Data::Inline(link.into_bytes().into_boxed_slice()),
            problem: None,
        },
        b'1' => Entry {
            item: item(false, 0, attrs),
            data: Data::LinkTo(link),
            problem: None,
        },
        // Devices and FIFOs have no data worth a file; a volume label isn't an entry.
        b'3' | b'4' | b'6' | b'V' => return Ok((stored, None)),
        b'S' | b'M' => {
            let what = if kind == b'S' {
                Unreadable::SparseTarFile
            } else {
                Unreadable::SplitTar
            };
            Entry {
                item: item(false, size, attrs | UNREADABLE),
                data: Data::None,
                problem: Some(Failure::Unreadable(what)),
            }
        }
        // Regular files, contiguous files, and (as POSIX says to) any type not known.
        _ => Entry {
            item: item(false, size, attrs),
            data: Data::At { offset: data_at, size },
            problem: None,
        },
    };
    Ok((stored, Some(entry)))
}

/// Walks a tar's headers from the start of `reader` (decompressed), passing over its data with
/// `skip_by`, and returns every entry in the order stored. `max_entries` keeps a crafted tar from
/// filling memory.
///
/// # Errors
///
/// When a header's checksum or size is wrong, a name or extended header is too big, the tar ends too early or can't be
/// read, or it has more than `max_entries` entries.
pub(super) fn walk<R: Read>(reader: &mut R, max_entries: usize, skip_by: Skip<'_, R>) -> Result<Vec<Entry>, Failure> {
    let mut entries = Vec::new();
    let mut at = 0u64;
    let mut pending = Pending::default();
    let mut block = [0u8; 512];
    loop {
        // The end: a block of zeros (two, by the book; one, or none, from tools that stop early).
        let got = read_block(reader, &mut block)?;
        if !got || block.iter().all(|&b| b == 0) {
            break;
        }
        at = moved(at, 512)?;
        if !checksum_ok(&block) {
            return Err(Failure::Damaged(Damage::TarChecksum));
        }
        let kind = block[156];
        let size = number(&block[124..136])
            .filter(|&s| s <= MAX_SIZE)
            .ok_or(Failure::Damaged(Damage::TarNoSize))?;
        if matches!(kind, b'L' | b'K' | b'x' | b'g') {
            at = moved(at, read_extended(reader, kind, size, skip_by, &mut pending)?)?;
            continue;
        }
        let (stored, entry) = entry_of(&block, kind, size, at, &mut pending)?;
        let whole = padded(stored)?;
        skip(reader, whole, skip_by)?;
        at = moved(at, whole)?;
        let Some(entry) = entry else { continue };
        if entries.len() >= max_entries {
            return Err(Failure::TooManyEntries(entries.len() + 1));
        }
        entries.push(entry);
    }
    resolve_links(&mut entries);
    Ok(entries)
}

/// Reads one block; false at a clean end of the stream.
///
/// # Errors
///
/// When `reader` fails.
fn read_block(reader: &mut impl Read, block: &mut [u8; 512]) -> Result<bool, Failure> {
    let mut got = 0;
    while got < 512 {
        match reader.read(block.get_mut(got..).unwrap_or_default()) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(Failure::from(e)),
        }
    }
    match got {
        0 => Ok(false),
        512 => Ok(true),
        _ => Err(Failure::Damaged(Damage::EndsInTarHeader)),
    }
}

/// A hard link reads its target's bytes: the last entry before it with that path. One whose target
/// isn't there can't be extracted.
fn resolve_links(entries: &mut [Entry]) {
    let clean = |p: &str| p.trim_start_matches("./").trim_matches('/').to_string();
    // Each path's last entry so far: a place in `entries` before the one being resolved.
    let mut by_path: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for i in 0..entries.len() {
        let Some((before, [entry, ..])) = entries.split_at_mut_checked(i) else {
            break;
        };
        if let Data::LinkTo(target) = entry.data.clone() {
            match by_path
                .get(&clean(&target))
                .and_then(|&t| before.get(t))
                .map(|t| (t.data.clone(), t.item.size))
            {
                Some((Data::At { offset, size }, _)) => {
                    entry.data = Data::At { offset, size };
                    entry.item.size = size;
                }
                Some((Data::Inline(bytes), size)) => {
                    entry.data = Data::Inline(bytes);
                    entry.item.size = size;
                }
                _ => {
                    entry.data = Data::None;
                    entry.item.attrs |= UNREADABLE;
                    entry.problem = Some(Failure::Damaged(Damage::LinkToNothing(target.clone())));
                }
            }
        }
        if !entry.item.dir {
            by_path.insert(clean(&entry.item.path), i);
        }
    }
}

#[cfg(test)]
pub(super) mod testing {
    /// A tar header block for `path`, of `kind`, `size` bytes, with a correct checksum.
    pub(crate) fn header(path: &str, kind: u8, size: u64, link: &str) -> [u8; 512] {
        let mut block = [0u8; 512];
        block[..path.len().min(100)].copy_from_slice(&path.as_bytes()[..path.len().min(100)]);
        block[100..107].copy_from_slice(b"0000644");
        block[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
        block[136..147].copy_from_slice(b"14727123000");
        block[156] = kind;
        block[157..157 + link.len()].copy_from_slice(link.as_bytes());
        block[257..263].copy_from_slice(b"ustar\0");
        block[263..265].copy_from_slice(b"00");
        summed(block)
    }

    /// `block` with its checksum made right for what it holds.
    pub(crate) fn summed(mut block: [u8; 512]) -> [u8; 512] {
        block[148..156].copy_from_slice(b"        ");
        let sum: u64 = block.iter().map(|&b| u64::from(b)).sum();
        block[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        block
    }

    /// A tar of these headers, each followed by its data padded to a block, and the two empty blocks that end it.
    pub(crate) fn tar_of(parts: &[(&[u8; 512], &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        for (head, data) in parts {
            out.extend_from_slice(*head);
            out.extend_from_slice(data);
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
        out.extend([0u8; 1024]);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{header, summed, tar_of};
    use super::*;

    #[test]
    fn reads_numbers_in_octal_and_base_256() {
        assert_eq!(number(b"00000001750\0"), Some(1000));
        assert_eq!(number(b"   1750 \0"), Some(1000));
        assert_eq!(number(b"\0\0\0\0"), Some(0));
        assert_eq!(number(&[0x80, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0]), Some(2 << 32));
    }

    #[test]
    fn a_gnu_time_before_1970_reads_negative() {
        // GNU writes a time before 1970 as two's complement in base-256, where all ones is -1 second.
        assert_eq!(header_time(&[0xFF; 12]), -1000);
        assert_eq!(header_time(&[0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), 0);
    }

    #[test]
    fn a_time_past_what_a_clock_holds_saturates() {
        let dated = |name: &str, field: [u8; 12]| {
            let mut block = header(name, b'0', 0, "");
            block[136..148].copy_from_slice(&field);
            summed(block)
        };
        let base_256 = |n: u64| {
            let mut field = [0x80; 12];
            field[1..4].fill(0);
            field[4..].copy_from_slice(&n.to_be_bytes());
            field
        };
        // A PAX record counts its own length's digits and the space: 2 + 1 + 13 = 16.
        let pax = "16 mtime=-1e300\n";
        let tar = tar_of(&[
            (&dated("seconds.txt", base_256(1_700_000_000)), b""),
            (&dated("past-millis.txt", base_256(i64::MAX.cast_unsigned())), b""),
            (&dated("past-i64.txt", base_256(u64::MAX)), b""),
            (&header("pax", b'x', pax.len() as u64, ""), pax.as_bytes()),
            (&header("ancient.txt", b'0', 0, ""), b""),
        ]);
        let entries = walk(&mut tar.as_slice(), 100, &mut read_through).unwrap();
        let times: Vec<i64> = entries.iter().map(|e| e.item.modified).collect();
        assert_eq!(times, [1_700_000_000_000, i64::MAX, i64::MAX, i64::MIN]);
    }

    #[test]
    fn walks_files_folders_links_and_long_names() {
        let long = format!("{}/deep.txt", "folder".repeat(30));
        // A PAX record counts its own length's digits and the space: 2 + 1 + 19 = 22.
        let pax = format!("{} path=pax-named.txt\n", "path=pax-named.txt\n".len() + 3);
        let tar = tar_of(&[
            (&header("docs/", b'5', 0, ""), b""),
            (&header("docs/a.txt", b'0', 5, ""), b"hello"),
            (
                &header("././@LongLink", b'L', long.len() as u64 + 1, ""),
                format!("{long}\0").as_bytes(),
            ),
            (&header("short", b'0', 3, ""), b"abc"),
            (&header("pax", b'x', pax.len() as u64, ""), pax.as_bytes()),
            (&header("ignored.txt", b'0', 2, ""), b"hi"),
            (&header("docs/link", b'2', 0, "a.txt"), b""),
            (&header("docs/hard.txt", b'1', 0, "docs/a.txt"), b""),
            (&header("dev", b'3', 0, ""), b""),
        ]);
        let entries = walk(&mut tar.as_slice(), 100, &mut read_through).unwrap();
        let paths: Vec<&str> = entries.iter().map(|e| e.item.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "docs/",
                "docs/a.txt",
                long.as_str(),
                "pax-named.txt",
                "docs/link",
                "docs/hard.txt"
            ]
        );
        assert!(entries[0].item.dir);
        assert_eq!(entries[1].data, Data::At { offset: 1024, size: 5 });
        assert_eq!(entries[4].data, Data::Inline(b"a.txt".to_vec().into_boxed_slice()));
        assert_eq!(
            (entries[5].data.clone(), entries[5].item.size),
            (Data::At { offset: 1024, size: 5 }, 5),
            "a hard link reads its target"
        );
        assert_eq!(entries[1].item.modified, 0o14_727_123_000 * 1000);
    }

    #[test]
    fn refuses_what_a_crafted_tar_could_do() {
        // A long name claiming gigabytes, a PAX header too, a bad checksum, data cut short.
        let huge = tar_of(&[(&header("././@LongLink", b'L', 4 << 30, ""), b"")]);
        assert!(matches!(
            walk(&mut huge.as_slice(), 100, &mut read_through),
            Err(Failure::Bomb(_))
        ));
        let pax = tar_of(&[(&header("pax", b'x', 2 << 20, ""), b"")]);
        assert!(matches!(
            walk(&mut pax.as_slice(), 100, &mut read_through),
            Err(Failure::Bomb(_))
        ));
        let mut bad = header("a.txt", b'0', 1, "");
        bad[0] = b'b';
        assert!(matches!(
            walk(&mut tar_of(&[(&bad, b"x")]).as_slice(), 100, &mut read_through),
            Err(Failure::Damaged(_))
        ));
        let cut = &tar_of(&[(&header("a.txt", b'0', 5000, ""), &[1; 5000])])[..2000];
        assert!(walk(&mut &cut[..], 100, &mut read_through).is_err());
        let many: Vec<_> = (0..5).map(|i| header(&format!("{i}.txt"), b'0', 0, "")).collect();
        let parts: Vec<(&[u8; 512], &[u8])> = many.iter().map(|h| (h, &b""[..])).collect();
        assert!(matches!(
            walk(&mut tar_of(&parts).as_slice(), 3, &mut read_through),
            Err(Failure::TooManyEntries(_))
        ));
        // A hard link to nothing can't be extracted; sparse files say so.
        let tar = tar_of(&[
            (&header("lost", b'1', 0, "nowhere"), b""),
            (&header("sparse", b'S', 10, ""), &[0; 10]),
        ]);
        let entries = walk(&mut tar.as_slice(), 100, &mut read_through).unwrap();
        assert!(
            entries
                .iter()
                .all(|e| e.problem.is_some() && e.item.attrs & UNREADABLE != 0)
        );
        assert!(is_header(&header("x", b'0', 0, "")) && !is_header(&[0u8; 512]) && !is_header(b"hello"));
    }

    /// A PAX record `key=value`, its length counting its own digits, the space and the line end.
    fn pax_record(key: &str, value: &str) -> String {
        let body = format!(" {key}={value}\n");
        let mut len = body.len() + 1;
        while len.to_string().len() + body.len() != len {
            len = len.to_string().len() + body.len();
        }
        format!("{len}{body}")
    }

    /// A tar of one file whose PAX header gives its size as `size`, with `data` after it.
    fn sized_by_pax(size: &str, data: &[u8]) -> Vec<u8> {
        let pax = pax_record("size", size);
        let pax_header = header("pax", b'x', pax.len() as u64, "");
        tar_of(&[(&pax_header, pax.as_bytes()), (&header("big.bin", b'0', 0, ""), data)])
    }

    /// A PAX size is held to what a header's own size may be: one past it, or one that doesn't read, is damage.
    /// The largest a `u64` holds overflowed the entry's blocks before.
    #[test]
    fn a_pax_size_is_held_to_what_a_header_may_give() {
        let read = |tar: Vec<u8>| walk(&mut tar.as_slice(), 100, &mut read_through);
        assert!(matches!(read(sized_by_pax("3", b"abc")), Ok(entries) if entries[0].item.size == 3));
        for size in [u64::MAX.to_string(), (MAX_SIZE + 1).to_string(), "12x".into()] {
            assert!(
                matches!(read(sized_by_pax(&size, b"")), Err(Failure::Damaged(_))),
                "size={size}"
            );
        }
        assert_eq!(padded(MAX_SIZE).ok(), Some(MAX_SIZE));
        assert!(padded(u64::MAX).is_err() && moved(u64::MAX, 1).is_err());
    }
}
