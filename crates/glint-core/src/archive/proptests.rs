//! Property tests over what reads an archive's bytes: whatever they are, reading ends in entries or an error, never a
//! panic. Whole archives are listed and copied out of as the window does, one of each kind Glint reads
//! (`sample_archives`, RAR and installer packages among them) damaged in many places at once, or a format's first
//! bytes followed by anything. Tars and cabinets are also read in memory, many more times.

use super::Format;
use super::cab;
use super::read::MAX_ENTRIES;
use super::tar::{self, Data};
use super::tests::{ext_of, list_and_copy_out, sample_archives, scratch};
use proptest::prelude::*;
use proptest::sample::Index;
use std::fs;
use std::io::{self, Cursor, Read};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// One archive of each kind Glint reads, made once for every case.
fn samples() -> &'static [Vec<u8>] {
    static SAMPLES: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    SAMPLES.get_or_init(|| sample_archives(&scratch("proptest-samples")))
}

/// Where a byte is damaged: anywhere, or among the first or the last bytes, where most formats keep their headers and
/// their lists of entries.
#[derive(Debug, Clone)]
enum At {
    Anywhere(Index),
    FromStart(usize),
    FromEnd(usize),
}

impl At {
    /// The place in `len` bytes, which must be at least one.
    fn of(&self, len: usize) -> usize {
        match self {
            At::Anywhere(at) => at.index(len),
            At::FromStart(n) => (*n).min(len - 1),
            At::FromEnd(n) => len.saturating_sub(n + 1),
        }
    }
}

fn any_at() -> impl Strategy<Value = At> {
    prop_oneof![
        any::<Index>().prop_map(At::Anywhere),
        (0..1024usize).prop_map(At::FromStart),
        (0..1024usize).prop_map(At::FromEnd),
    ]
}

/// `original` with each of `damage`'s bytes put in its place, then cut off at `cut`.
fn damaged(original: &[u8], damage: &[(At, u8)], cut: Option<&Index>) -> Vec<u8> {
    let mut bytes = original.to_vec();
    for (at, byte) in damage {
        let at = at.of(bytes.len());
        bytes[at] = *byte;
    }
    if let Some(cut) = cut {
        bytes.truncate(cut.index(bytes.len() + 1));
    }
    bytes
}

/// Saves `bytes` as an archive named by `ext`, lists it and copies out what it lists, in a folder of its own.
fn list_and_copy_out_bytes(bytes: &[u8], ext: &str) {
    static CASE: AtomicUsize = AtomicUsize::new(0);
    let dir = scratch(&format!("proptest-{}", CASE.fetch_add(1, Ordering::Relaxed)));
    let path = dir.join(format!("archive.{ext}"));
    fs::write(&path, bytes).unwrap();
    list_and_copy_out(&path);
}

/// The first bytes of each format Glint tells by them, and an installer package's (a compound file's).
const STARTS: &[&[u8]] = &[
    b"PK\x03\x04",
    b"PK\x05\x06",
    b"7z\xBC\xAF\x27\x1C\x00\x04",
    b"MSCF\0\0\0\0",
    b"Rar!\x1A\x07\x00",
    b"Rar!\x1A\x07\x01\x00",
    &[0x1F, 0x8B, 0x08],
    b"\xFD7zXZ\x00",
    b"BZh9",
    &[0x28, 0xB5, 0x2F, 0xFD],
    &[0x04, 0x22, 0x4D, 0x18],
    b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1",
];

proptest! {
    // Each case writes an archive, lists it and copies out what it lists (a RAR through its worker process).
    #[test]
    fn an_archive_damaged_anywhere_is_read_or_refused(
        pick in any::<Index>(),
        damage in prop::collection::vec((any_at(), any::<u8>()), 0..6),
        cut in prop::option::of(any::<Index>()),
    ) {
        let original = pick.get(samples());
        list_and_copy_out_bytes(&damaged(original, &damage, cut.as_ref()), &ext_of(original));
    }

    #[test]
    fn any_bytes_after_a_formats_first_bytes_are_read_or_refused(
        start in prop::sample::select(STARTS),
        rest in prop::collection::vec(any::<u8>(), 0..2048),
    ) {
        let bytes = [start, rest.as_slice()].concat();
        list_and_copy_out_bytes(&bytes, &ext_of(&bytes));
    }
}

/// A name as a tar may give it: folders, ways out of a folder, and letters of one to four bytes.
fn any_tar_name() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        3 => "[a-z]{1,4}",
        1 => prop::sample::select(&["/", "..", ".", "./", "公司", "😀", " ", "\\"][..]).prop_map(str::to_string),
    ];
    prop::collection::vec(piece, 0..8).prop_map(|pieces| pieces.concat())
}

/// What an entry's data may be: anything, or PAX records, right or wrong in their lengths.
fn any_tar_data() -> impl Strategy<Value = Vec<u8>> {
    let record = (
        prop::sample::select(&["path", "linkpath", "size", "mtime", "x"][..]),
        "[0-9a-z./ ]{0,12}",
        -2isize..3,
    )
        .prop_map(|(key, value, off)| {
            let body = format!(" {key}={value}\n");
            // The length counts itself, two digits here, then the rest: `off` makes it wrong.
            let len = (body.len() + 2).saturating_add_signed(off);
            format!("{len}{body}").into_bytes()
        });
    prop_oneof![
        prop::collection::vec(any::<u8>(), 0..1200),
        prop::collection::vec(record, 0..6).prop_map(|records| records.concat()),
    ]
}

/// Entries of a tar: a name, a kind (files, folders, links, long names and PAX headers, or anything), a size that
/// may not be the data's, the data, a link's target, and header bytes overwritten before the checksum is made right.
fn any_tar_part() -> impl Strategy<Value = ([u8; 512], Vec<u8>)> {
    (
        any_tar_name(),
        prop_oneof![
            4 => prop::sample::select(&b"0512LKxg"[..]),
            1 => any::<u8>(),
        ],
        prop::option::of(0u64..2000),
        any_tar_data(),
        any_tar_name(),
        prop::collection::vec((0..512usize, any::<u8>()), 0..4),
    )
        .prop_map(|(name, kind, size, data, link, overwritten)| {
            let size = size.unwrap_or(data.len() as u64);
            let mut head = tar::testing::header(&name, kind, size, &link);
            for (at, byte) in overwritten {
                head[at] = byte;
            }
            (tar::testing::summed(head), data)
        })
}

proptest! {
    #[test]
    fn a_tar_whose_headers_add_up_but_say_anything_is_read_or_refused(
        parts in prop::collection::vec(any_tar_part(), 0..8),
        cut in prop::option::of(any::<Index>()),
    ) {
        let parts: Vec<(&[u8; 512], &[u8])> = parts.iter().map(|(head, data)| (head, data.as_slice())).collect();
        let mut bytes = tar::testing::tar_of(&parts);
        if let Some(cut) = cut {
            bytes.truncate(cut.index(bytes.len() + 1));
        }
        let mut through = tar::read_through::<&[u8]>;
        if let Ok(entries) = tar::walk(&mut bytes.as_slice(), MAX_ENTRIES, &mut through) {
            for entry in entries {
                // Each hard link was pointed at its target's bytes, or marked as what can't be read.
                prop_assert!(!matches!(entry.data, Data::LinkTo(_)), "{:?}", entry.data);
                if let Data::At { offset, size } = entry.data {
                    let end = offset.checked_add(size);
                    prop_assert!(end.is_some_and(|end| end <= bytes.len() as u64), "{:?}", entry.data);
                }
            }
        }
    }

    #[test]
    fn a_damaged_cabinet_is_read_in_memory_or_refused(
        pick in any::<Index>(),
        damage in prop::collection::vec((any_at(), any::<u8>()), 0..6),
        cut in prop::option::of(any::<Index>()),
    ) {
        let cabinets: Vec<&Vec<u8>> = samples()
            .iter()
            .filter(|bytes| Format::detect(bytes) == Some(Format::Cab))
            .collect();
        let bytes = damaged(pick.get(&cabinets), &damage, cut.as_ref());
        if let Ok(cabinet) = cab::read(&mut Cursor::new(bytes.as_slice()), MAX_ENTRIES) {
            for folder in 0..cabinet.folders.len() {
                if let Ok(reader) = cabinet.folder_reader(Cursor::new(bytes.as_slice()), folder) {
                    // A folder's blocks unpack to 32 KiB each: enough of them is a lot.
                    let _ = io::copy(&mut reader.take(4 << 20), &mut io::sink());
                }
            }
            for file in &cabinet.files {
                prop_assert!(file.problem.is_some() || file.folder < cabinet.folders.len());
            }
        }
    }
}

#[test]
fn the_samples_hold_an_archive_of_each_kind() {
    let samples = samples();
    for ext in [
        "zip", "7z", "cab", "rar", "msi", "tar", "tar.gz", "tar.xz", "tar.zst", "tar.bz2", "tar.lz4",
    ] {
        assert!(samples.iter().any(|bytes| ext_of(bytes) == ext), "no {ext}");
    }
}
