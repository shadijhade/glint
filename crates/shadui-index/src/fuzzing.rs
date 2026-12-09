//! What the fuzz targets in `fuzz/` run (docs/fuzzing.md says how to run them). Each entry takes any bytes at
//! all, as a damaged or hostile volume or file could hold them, and must come back: a panic, a wait without end
//! or memory without bound is a bug in what it calls.
//!
//! The crate's own tests build this module too and run every entry over the seeds the targets start from. An
//! input that once failed is kept under tests/data/fuzz, with a test of its own next to the parser it broke.

#![forbid(unsafe_code)]

use crate::history::{self, History, Paths};
use crate::num;
use crate::query::{Excludes, NameMatcher};
use crate::record::{self, AttributeList, Parsed};
use crate::snapshot::{self, Checksum};
use crate::tree::{LINK_USED, ROOT, RecordState, Search, Tree, make_ref};
use crate::usn;
use crate::wtf8;
use glint_query::Filters;
use std::collections::HashMap;

/// One file record of the $MFT: fixups, header, attributes, names, sizes and marks, both the way a scan reads it
/// (a torn record fails) and the way a record from the file system is read; then its attribute list and where
/// its data runs put it on the disk.
///
/// # Panics
///
/// If a record that parses breaks what the parsers promise: a free record that names or sizes anything, say.
pub fn mft_record(data: &[u8]) {
    for strict in [true, false] {
        let mut record = data.to_vec();
        let Some(parsed) = record::parse(&mut record, strict) else {
            continue;
        };
        if !parsed.in_use {
            assert!(
                parsed.names.is_empty() && parsed.size.is_none(),
                "a free record says nothing"
            );
        }
        for name in &parsed.names {
            let units = wtf8::to_wide(name.name.as_bytes()).expect("a name is WTF-8");
            assert!(units.len() <= 255, "an NTFS name is 255 UTF-16 units at most");
        }
        if let Some(AttributeList::Resident(list)) = &parsed.attribute_list {
            let _ = record::extension_records(list, parsed.base);
        }
        // `record` has its fixups applied now, as the $MFT's own record has when its extents are read.
        let extents = record::data_extents(&record);
        #[cfg(windows)]
        {
            let _ = crate::volume::extends_mft(&record);
            for cluster in [512, 4096, 2 << 20] {
                for (at, disk, len) in crate::volume::byte_extents(cluster, &extents) {
                    assert!(
                        at.checked_add(len).is_some() && disk.checked_add(len).is_some(),
                        "an extent ends inside what a u64 can say"
                    );
                }
            }
        }
        #[cfg(not(windows))]
        let _ = extents;
    }
}

/// The size of a record in [`mft_scan`]'s input, the usual one on a drive.
#[cfg(windows)]
pub const SCAN_RECORD: usize = 1024;

/// The record number [`mft_scan`] gives its `i`th record: the root first, then the first records that are files'.
#[must_use]
#[cfg(windows)]
pub fn scan_number(i: usize) -> u32 {
    if i == 0 {
        ROOT
    } else {
        crate::tree::FIRST_USER_RECORD + num::index_u32(i) - 1
    }
}

/// A stretch of the $MFT, one record after another, read into an index the way a scan does; then the same
/// records again as the changes a journal brings, last first, so every name goes and comes back.
#[cfg(windows)]
pub fn mft_scan(data: &[u8]) {
    let count = data.len() / SCAN_RECORD;
    let mut builder = crate::tree::Builder::new(scan_number(count) as usize + 1);
    let mut read: Vec<(u32, Parsed)> = Vec::new();
    for (i, chunk) in data.as_chunks::<SCAN_RECORD>().0.iter().enumerate() {
        let mut record = chunk.to_vec();
        if let Some(parsed) = record::parse(&mut record, true) {
            read.push((scan_number(i), parsed.clone()));
            crate::volume::merge(&mut builder, u64::from(scan_number(i)), parsed);
        }
    }
    let mut tree = builder.finish();
    walk(&tree);
    for (number, parsed) in read.into_iter().rev() {
        if parsed.in_use && parsed.base == 0 {
            tree.set_record(number, &state_of(parsed));
        } else {
            tree.remove_record(number);
        }
    }
    walk(&tree);
    tree.recompute_totals();
    tree.compact();
    walk(&tree);
}

/// What a parsed base record says, as the index takes a change.
#[cfg(windows)]
fn state_of(parsed: Parsed) -> RecordState {
    RecordState {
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
    }
}

/// What a search, a listing and a map ask of an index, over every name it holds.
fn walk(tree: &Tree) {
    let mut cache = HashMap::new();
    for id in 0..num::index_u32(tree.links.len()) {
        if tree.link(id).flags & LINK_USED != 0 {
            let _ = tree.path(id, &mut cache);
        }
    }
    let _ = tree.list(ROOT);
    let _ = tree.count_below(ROOT);
    let _ = tree.usage(ROOT, 3, 64);
    let _ = tree.resolve("a");
    let _ = tree.stats();
    if let Some(matcher) = NameMatcher::new("a") {
        let (filters, excludes) = (Filters::default(), Excludes::default());
        let found = tree.search(&Search {
            matcher: &matcher,
            filters: &filters,
            now: 0,
            scope: ROOT,
            hidden: true,
            excludes: &excludes,
        });
        for id in found {
            let _ = tree.path(id, &mut cache);
        }
    }
}

/// The parts of the NTFS format that are read on their own: a run list, a $`FILE_NAME` value, an attribute list,
/// and the three streams Glint keeps a file's marks in.
///
/// # Panics
///
/// If a part that reads breaks what the format allows: a run with no clusters, a name past 255 units, a label, tag
/// list or comment past its limit.
pub fn ntfs_parts(data: &[u8]) {
    if let Ok(runs) = record::parse_runs(data) {
        assert!(
            runs.iter().all(|run| run.clusters > 0),
            "a run that is read has clusters"
        );
    }
    if let Some(name) = record::file_name(data) {
        let units = wtf8::to_wide(name.name.as_bytes()).expect("a name is WTF-8");
        assert!(units.len() <= 255, "an NTFS name is 255 UTF-16 units at most");
    }
    let _ = record::extension_records(data, 0);
    if let Some(label) = record::label_text(data) {
        assert!(label.len() <= 256 && !label.contains('\n'));
    }
    if let Some(tags) = record::tags_text(data) {
        assert!(tags.lines().count() <= 64);
    }
    if let Some(comment) = record::comment_text(data) {
        assert!(comment.len() <= record::COMMENT_KEPT);
    }
}

/// A small index for the journal's records to be told against: `C:\Users\me` and `C:\$Recycle.Bin\S-1-5-21-7`.
fn small_tree() -> Tree {
    let mut tree = Tree::default();
    let dir = |parent: u32, name: &str| RecordState {
        seq: 1,
        dir: true,
        names: vec![(make_ref(parent, if parent == ROOT { 5 } else { 1 }), name.into())],
        ..Default::default()
    };
    tree.set_record(
        ROOT,
        &RecordState {
            seq: 5,
            dir: true,
            ..Default::default()
        },
    );
    tree.set_record(20, &dir(ROOT, "Users"));
    tree.set_record(21, &dir(20, "me"));
    tree.set_record(30, &dir(ROOT, "$Recycle.Bin"));
    tree.set_record(31, &dir(30, "S-1-5-21-7"));
    tree
}

/// A page of the change journal: its records, the records they touched, and what was renamed, moved and deleted
/// as the history tells it, written and read back.
///
/// # Panics
///
/// If a history written from the records doesn't read back, or reads back with other events.
pub fn usn_page(data: &[u8]) {
    let Some((_, records)) = usn::parse_page(data) else {
        return;
    };
    let _ = usn::touched(&records, None);
    let _ = usn::touched(&records, records.first().map(|r| r.time));
    let tree = small_tree();
    let mut paths = Paths::new(&tree, 'C');
    paths.learn(&records);
    let mut history = History::default();
    history.feed(&records, &mut paths);
    let _ = history.find("a", 0, 16);
    let back = history::decode(&history::encode(&history)).expect("a history just written reads back");
    assert_eq!(back.len(), history.len(), "and holds what was written");
}

/// A page of a ReFS volume's journal (128-bit ids), rewritten in place as the index reads it.
///
/// # Panics
///
/// If translating a page makes it longer, or a length past the page's end reads further than the page.
#[cfg(windows)]
pub fn refs_journal(data: &[u8]) {
    let mut page = data.to_vec();
    let mut ids = crate::refs::Ids::with_root(1);
    let len = crate::refs::translate_page(&mut page, data.len(), &mut ids);
    assert!(len <= data.len(), "a page never grows");
    let _ = usn::parse_page(&page[..len]);
    // A length past the page's end reads no further than the page.
    let mut page = data.to_vec();
    let again = crate::refs::translate_page(&mut page, usize::MAX, &mut crate::refs::Ids::with_root(1));
    assert_eq!(again, len);
}

/// The file a ReFS volume's record numbers are kept in, next to its snapshot.
#[cfg(windows)]
pub fn refs_ids(data: &[u8]) {
    let _ = crate::refs::Ids::decode(data);
}

/// One buffer of a ReFS folder's entries, as the first read of a volume lists them.
///
/// # Panics
///
/// If more entries come out of a buffer than it can hold.
#[cfg(windows)]
pub fn refs_listing(data: &[u8]) {
    let (mut found, mut subfolders) = (Vec::new(), Vec::new());
    crate::refs::entries(data, 1, &mut found, &mut subfolders);
    // Entries don't overlap, and the shortest is its fixed part: so many fit, and no more.
    assert!(found.len() <= data.len() / 88 + 1 && subfolders.len() <= found.len());
}

/// `bytes` with the checksum of everything before its last eight bytes written into them: what a damaged file
/// would have to hold to get past the checksum.
fn with_checksum(bytes: &[u8]) -> Option<Vec<u8>> {
    let end = bytes.len().checked_sub(8)?;
    let mut sum = Checksum::default();
    sum.update(&bytes[..end]);
    let mut fixed = bytes.to_vec();
    fixed[end..].copy_from_slice(&sum.finish().to_le_bytes());
    Some(fixed)
}

/// A saved index: first as it is (nearly every change fails its size or its checksum), then with its checksum
/// put right, so what the loader checks behind it is reached, and an index that loads is searched and changed.
pub fn snapshot(data: &[u8]) {
    let _ = snapshot::decode(data);
    let Some(fixed) = with_checksum(data) else { return };
    let Ok((mut tree, _)) = snapshot::decode(&fixed) else {
        return;
    };
    walk(&tree);
    for n in 0..num::index_u32(tree.record_count()) {
        if n % 2 == 0 {
            tree.remove_record(n);
        }
    }
    walk(&tree);
    tree.recompute_totals();
    tree.compact();
    walk(&tree);
}

/// A saved history of what was renamed, moved and deleted: as it is, then with its checksum put right.
pub fn history_file(data: &[u8]) {
    let _ = history::decode(data);
    if let Some(Ok(history)) = with_checksum(data).map(|fixed| history::decode(&fixed)) {
        let _ = history.find("a", 0, 16);
        let _ = history.oldest();
    }
}

/// The marks kept beside a snapshot, and the tags file 0.16 kept there.
///
/// # Panics
///
/// If more marks or far numbers come out of the file than its length can hold.
#[cfg(windows)]
pub fn marks_file(data: &[u8]) {
    if let Some((marks, far)) = crate::engine::read_marks(data) {
        // A record takes at least 16 bytes of the file and a far number 4.
        assert!(marks.len() <= data.len() / 16 && far.len() <= data.len() / 4);
    }
    let _ = crate::engine::read_tags(data);
}

/// Bytes read the way `BackupRead` hands out a file's streams.
#[cfg(windows)]
struct Streams<'a>(&'a [u8]);

#[cfg(windows)]
impl crate::far::Backup for Streams<'_> {
    fn read(&mut self, buf: &mut [u8]) -> usize {
        let n = buf.len().min(self.0.len());
        let (head, rest) = self.0.split_at(n);
        buf[..n].copy_from_slice(head);
        self.0 = rest;
        n
    }

    fn seek(&mut self, n: u64) -> u64 {
        let moved = usize::try_from(n).unwrap_or(usize::MAX).min(self.0.len());
        self.0 = &self.0[moved..];
        moved as u64
    }
}

/// A file's stream listing, and its streams as a backup read walks them for the three that are marks.
///
/// # Panics
///
/// If a label or comment past its limit comes out of the streams.
#[cfg(windows)]
pub fn far_streams(data: &[u8]) {
    let _ = crate::far::walk_listing(data);
    let marked = crate::far::collect(&mut Streams(data));
    assert!(marked.label.len() <= 256 && marked.comment.len() <= record::COMMENT_KEPT);
}

/// 2026-01-01 as a FILETIME, the "now" that date filters count back from.
const NOW: i64 = 134_116_992_000_000_000;

/// A search as a client sends it: the query on the first line and an exclude pattern on each line after it. The
/// query's words and filters, and the name matchers made from them (with the near one a fuzzy search tries next),
/// each run over a small index of files, with hidden items and without.
pub fn query(data: &[u8]) {
    let text = String::from_utf8_lossy(data);
    let mut lines = text.lines();
    let Ok((names, filters)) = glint_query::parse(lines.next().unwrap_or_default()) else {
        return;
    };
    let excludes = Excludes::new(&lines.map(str::to_owned).collect::<Vec<_>>());
    let tree = files_tree();
    let mut cache = HashMap::new();
    let near = NameMatcher::near(names.clone());
    for matcher in std::iter::once(NameMatcher::from_terms(names)).chain(near) {
        for hidden in [true, false] {
            let found = tree.search(&Search {
                matcher: &matcher,
                filters: &filters,
                now: NOW,
                scope: ROOT,
                hidden,
                excludes: &excludes,
            });
            for id in found {
                let _ = tree.path(id, &mut cache);
            }
        }
    }
}

/// [`small_tree`] with files under `C:\Users\me`: names with spaces, cases, accents and several dots, sizes from
/// none to past 4 GiB, dates on both sides of [`NOW`], a hidden system file, a folder with a file in it, and each
/// kind of mark.
fn files_tree() -> Tree {
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    const ARCHIVE: u32 = 0x20;
    const DAY: i64 = 864_000_000_000;
    let mut tree = small_tree();
    let mut add = |number: u32, parent: u32, name: &str, state: RecordState| {
        let names = vec![(make_ref(parent, 1), name.into())];
        tree.set_record(number, &RecordState { seq: 1, names, ..state });
    };
    let file = |size: u64, days_ago: i64| RecordState {
        attrs: ARCHIVE,
        size,
        modified: NOW - days_ago * DAY,
        ..Default::default()
    };
    add(40, 21, "report 2024.docx", file(48_000, 400));
    add(41, 21, "Photo.JPG", file(3_200_000, 1));
    add(
        42,
        21,
        "notes.txt",
        RecordState {
            tags: Some("work\nhome".into()),
            label: Some("Red".into()),
            comment: Some("call back".into()),
            ..file(0, 0)
        },
    );
    add(
        43,
        21,
        "desktop.ini",
        RecordState {
            attrs: HIDDEN | SYSTEM,
            ..file(282, 3000)
        },
    );
    add(44, 21, "Ünïcode ñame.tar.zst", file(10 << 30, -2));
    add(
        45,
        21,
        "Projects",
        RecordState {
            dir: true,
            ..Default::default()
        },
    );
    add(46, 45, "main.rs", file(1_024, 30));
    tree.recompute_totals();
    tree
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::tests::RecordBuilder;
    use crate::tree::FIRST_USER_RECORD;
    use std::collections::HashSet;
    use std::path::{Path, PathBuf};

    /// A target's name, the entry it runs and the inputs it starts from.
    type Target = (&'static str, fn(&[u8]), Vec<Vec<u8>>);

    const IN_USE: u16 = 1;
    const DIRECTORY: u16 = 2;
    const WIN32: u8 = 1;
    const ROOT_REF: u64 = 0x5 | (5 << 48);

    /// A reference to [`mft_scan`]'s `i`th record, sequence 1.
    fn scanned(i: usize) -> u64 {
        make_ref(scan_number(i), 1)
    }

    fn records() -> Vec<Vec<u8>> {
        let runs = [0x21, 0x10, 0x00, 0x01, 0x11, 0x20, 0x80, 0x01, 0x05, 0x00];
        vec![
            RecordBuilder::new(1024, 7, IN_USE, 0)
                .std_info(133_000_000_000_000_000, 0x20)
                .file_name(ROOT_REF, WIN32, "Long file name.txt")
                .file_name(ROOT_REF, 2, "LONGFI~1.TXT")
                .file_name(scanned(1), 0, "a much longer hard link name.txt")
                .data(b"hello")
                .build(),
            RecordBuilder::new(1024, 1, IN_USE | DIRECTORY, 0)
                .std_info(1, 0x10)
                .file_name(ROOT_REF, 3, "Üsers")
                .build(),
            RecordBuilder::new(1024, 1, IN_USE, 0)
                .std_info(1, 0x20)
                .file_name(scanned(1), WIN32, "big.iso")
                .data_runs("Zone.Identifier", 0, 99, &runs)
                .data_runs("", 0, 4_700_000_000, &runs)
                .build(),
            RecordBuilder::new(1024, 1, IN_USE, 0)
                .file_name(scanned(1), WIN32, "marked.txt")
                .data(b"x")
                .stream("glint.label", b"Important\n")
                .stream("glint.tags", b"work\nhome\n")
                .stream("Glint.Comment", "Hi\r\nthére\r\n".as_bytes())
                .build(),
            RecordBuilder::new(1024, 1, IN_USE, 0)
                .std_info(1, 0)
                .file_name(scanned(1), WIN32, "listed.bin")
                .far_stream("glint.comment", 9000)
                .attribute_list(&[(0x10, 50), (0x30, 0x3d | (1 << 48)), (0x80, 62), (0x30, 50)])
                .build(),
            // An extension record: a name and a later extent of record 2's.
            RecordBuilder::new(1024, 3, IN_USE, scanned(2))
                .file_name(ROOT_REF, WIN32, "second name.iso")
                .data_runs("", 16, 0, &runs)
                .build(),
            RecordBuilder::new(1024, 9, 0, 0)
                .file_name(ROOT_REF, WIN32, "deleted.txt")
                .build(),
            RecordBuilder::new(4096, 2, IN_USE | DIRECTORY, 0)
                .file_name(ROOT_REF, WIN32, "a folder in a 4 KB record")
                .build(),
        ]
    }

    fn scans() -> Vec<Vec<u8>> {
        let root = RecordBuilder::new(1024, 5, IN_USE | DIRECTORY, 0)
            .file_name(ROOT_REF, 3, ".")
            .build();
        let all: Vec<Vec<u8>> = records().into_iter().filter(|r| r.len() == SCAN_RECORD).collect();
        let whole = [vec![root.clone()], all.clone()].concat().concat();
        // Two folders, each in the other, and a file in one of them.
        let knot = [
            root,
            RecordBuilder::new(1024, 1, IN_USE | DIRECTORY, 0)
                .file_name(scanned(2), WIN32, "a")
                .build(),
            RecordBuilder::new(1024, 1, IN_USE | DIRECTORY, 0)
                .file_name(scanned(1), WIN32, "b")
                .build(),
            RecordBuilder::new(1024, 1, IN_USE, 0)
                .file_name(scanned(1), WIN32, "in a knot.txt")
                .data(b"12345")
                .build(),
        ]
        .concat();
        vec![whole, knot, all[..2].concat()]
    }

    fn parts() -> Vec<Vec<u8>> {
        let mut name = vec![0u8; 0x42];
        name[0..8].copy_from_slice(&ROOT_REF.to_le_bytes());
        name[0x40] = 5;
        name[0x41] = WIN32;
        name.extend("né.txt".encode_utf16().take(5).flat_map(u16::to_le_bytes));
        let mut list = Vec::new();
        for (kind, reference) in [(0x30u32, 0x3du64 | (1 << 48)), (0x80, 62), (0x10, 50)] {
            let mut entry = [0u8; 0x20];
            entry[0..4].copy_from_slice(&kind.to_le_bytes());
            entry[4..6].copy_from_slice(&0x20u16.to_le_bytes());
            entry[0x10..0x18].copy_from_slice(&reference.to_le_bytes());
            list.extend(entry);
        }
        vec![
            vec![
                0x21, 0x10, 0x00, 0x01, 0x11, 0x20, 0x80, 0x01, 0x05, 0x11, 0x01, 0x10, 0x00,
            ],
            vec![0x48, 0xFF, 0xFF, 0xFF, 0x7F, 1, 2, 3, 4, 5, 6, 7, 8, 0x00],
            name,
            list,
            b"  Important \r\nsecond\n".to_vec(),
            "work\nhome\n\né\n".as_bytes().to_vec(),
            "é".repeat(300).into_bytes(),
        ]
    }

    fn journal_pages() -> Vec<Vec<u8>> {
        use crate::usn::tests::record;
        let file = |n: u32| make_ref(n, 1);
        let mut page = 9000i64.to_le_bytes().to_vec();
        for r in [
            record(100, file(200), file(21), usn::REASON_FILE_CREATE, "new folder"),
            record(
                110,
                file(201),
                file(200),
                usn::REASON_FILE_CREATE | usn::REASON_CLOSE,
                "notes.txt",
            ),
            record(120, file(201), file(200), usn::REASON_RENAME_OLD_NAME, "notes.txt"),
            record(
                130,
                file(201),
                file(21),
                usn::REASON_RENAME_NEW_NAME | usn::REASON_CLOSE,
                "moved.txt",
            ),
            record(140, file(201), file(21), usn::REASON_RENAME_OLD_NAME, "moved.txt"),
            record(
                150,
                file(201),
                file(31),
                usn::REASON_RENAME_NEW_NAME | usn::REASON_CLOSE,
                "$RAB12.txt",
            ),
            record(
                160,
                file(201),
                file(31),
                usn::REASON_FILE_DELETE | usn::REASON_CLOSE,
                "$RAB12.txt",
            ),
            record(
                170,
                file(200),
                file(21),
                usn::REASON_FILE_DELETE | usn::REASON_CLOSE,
                "new folder",
            ),
        ] {
            page.extend(r);
        }
        let mut short = 1i64.to_le_bytes().to_vec();
        short.extend(record(
            1,
            file(40),
            ROOT_REF,
            usn::REASON_FILE_DELETE | usn::REASON_CLOSE,
            "été.txt",
        ));
        short.extend([0u8; 4]);
        vec![page, short]
    }

    #[cfg(windows)]
    fn refs_pages() -> Vec<Vec<u8>> {
        use crate::refs::tests::v3;
        let (root, folder, file) = (1u128, 0x1234_5678_9ABC_DEF0_1111_2222_3333_4444u128, 2u128 << 100);
        let mut page = 777i64.to_le_bytes().to_vec();
        page.extend(v3(10, folder, root, usn::REASON_FILE_CREATE, "src"));
        page.extend(v3(
            11,
            file,
            folder,
            usn::REASON_FILE_CREATE | usn::REASON_CLOSE,
            "main.rs",
        ));
        page.extend(v3(12, file, folder, usn::REASON_RENAME_OLD_NAME, "main.rs"));
        page.extend(v3(13, file, folder, usn::REASON_RENAME_NEW_NAME, "lib.rs"));
        page.extend(v3(
            14,
            file,
            folder,
            usn::REASON_FILE_DELETE | usn::REASON_CLOSE,
            "lib.rs",
        ));
        // An NTFS record among them is moved as it is.
        let mut mixed = 5i64.to_le_bytes().to_vec();
        mixed.extend(crate::usn::tests::record(
            1,
            0x28 | (1 << 48),
            ROOT_REF,
            usn::REASON_FILE_CREATE,
            "v2.txt",
        ));
        mixed.extend(v3(2, file, root, usn::REASON_FILE_CREATE, "v3.txt"));
        vec![page, mixed]
    }

    #[cfg(windows)]
    fn ids_files() -> Vec<Vec<u8>> {
        let file = |ids: &[u128]| {
            let mut bytes = b"GLINTIDS".to_vec();
            bytes.extend((ids.len() as u64).to_le_bytes());
            bytes.extend(1u128.to_le_bytes());
            bytes.extend(ids.iter().flat_map(|id| id.to_le_bytes()));
            bytes
        };
        vec![file(&[]), file(&[7, 8 << 64, u128::MAX])]
    }

    /// One `FILE_ID_EXTD_DIR_INFO` entry, `next` bytes before the one after it (0 for the last).
    #[cfg(windows)]
    fn dir_entry(name: &str, attrs: u32, size: i64, id: u128, last: bool) -> Vec<u8> {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let len = (88 + units.len()).div_ceil(8) * 8;
        let mut e = vec![0u8; len];
        e[0..4].copy_from_slice(&(if last { 0 } else { u32::try_from(len).unwrap() }).to_le_bytes());
        e[24..32].copy_from_slice(&133_000_000_000_000_000i64.to_le_bytes());
        e[40..48].copy_from_slice(&size.to_le_bytes());
        e[56..60].copy_from_slice(&attrs.to_le_bytes());
        e[60..64].copy_from_slice(&(u32::try_from(units.len()).unwrap()).to_le_bytes());
        e[72..88].copy_from_slice(&id.to_le_bytes());
        e[88..88 + units.len()].copy_from_slice(&units);
        e
    }

    #[cfg(windows)]
    fn listings() -> Vec<Vec<u8>> {
        vec![
            [
                dir_entry(".", 0x10, 0, 1, false),
                dir_entry("..", 0x10, 0, 1, false),
                dir_entry("src", 0x10, 0, 2, false),
                dir_entry("a link", 0x410, 0, 3, false),
                dir_entry("Cargo.toml", 0x20, 1234, 4, true),
            ]
            .concat(),
            dir_entry("été.txt", 0x20, -1, 5, true),
        ]
    }

    fn snapshots() -> Vec<Vec<u8>> {
        // A folder of its own each time: tests run side by side.
        static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("glint-fuzz-seeds-{}-{call}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("C.idx");
        let mut tree = small_tree();
        let file = |parent: u32, name: &str, size: u64| RecordState {
            seq: 1,
            size,
            modified: 9,
            attrs: 0x20,
            names: vec![(make_ref(parent, 1), name.into())],
            ..Default::default()
        };
        tree.set_record(40, &file(21, "a.txt", 42));
        tree.growth.mark(1, 42);
        tree.set_record(40, &file(21, "a.txt", 50));
        tree.set_record(41, &file(21, "été.txt", 8));
        tree.set_record(
            42,
            &RecordState {
                seq: 1,
                size: 5,
                names: vec![(ROOT_REF, "one.lnk".into()), (ROOT_REF, "two.lnk".into())],
                ..Default::default()
            },
        );
        tree.set_record(43, &file(21, "gone.txt", 8));
        tree.remove_record(43);
        // A name that isn't valid Unicode, kept with its unpaired surrogate.
        tree.set_record(
            44,
            &RecordState {
                seq: 1,
                size: 1,
                names: vec![(make_ref(21, 1), wtf8::Wtf8Buf::from_wide(&[u16::from(b'x'), 0xD800]))],
                ..Default::default()
            },
        );
        let meta = snapshot::Meta {
            volume_serial: 0xABCD,
            journal_id: 7,
            next_usn: 123_456,
            saved_at: 1,
            lossy_names: false,
        };
        snapshot::save(&path, &tree, &meta).unwrap();
        let full = std::fs::read(&path).unwrap();
        snapshot::save(&path, &Tree::default(), &meta).unwrap();
        let empty = std::fs::read(&path).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        // The format before names were shared is still read.
        let mut unshared = full.clone();
        unshared[8..12].copy_from_slice(&4u32.to_le_bytes());
        vec![full, empty, with_checksum(&unshared).unwrap()]
    }

    fn histories() -> Vec<Vec<u8>> {
        let tree = small_tree();
        let mut history = History::default();
        for page in journal_pages() {
            let (_, records) = usn::parse_page(&page).unwrap();
            let mut paths = Paths::new(&tree, 'C');
            paths.learn(&records);
            history.feed(&records, &mut paths);
        }
        assert!(!history.is_empty(), "the seed has events in it");
        vec![history::encode(&history), history::encode(&History::default())]
    }

    fn queries() -> Vec<Vec<u8>> {
        [
            "notes",
            "report 2024",
            "\"report 2024\"",
            "*.docx",
            "photo ext:jpg",
            "ext:txt;rs",
            "Ü*",
            "size:>1gb",
            "size:0",
            "size:1kb..5mb",
            "dm:today",
            "dm:>2025-06-01",
            "dm:2024",
            "taken:2024",
            "width:>1000 height:<2000",
            "duration:>1m",
            "artist:x camera:canon",
            "folder:",
            "files:",
            r"path:Users\me",
            r"C:\Users\me\*",
            "Users/me/main",
            "tag:work",
            "tags:home label:red",
            "lbl:red",
            "comment:call",
            "cmt:back",
            "has:tag",
            "has:mark",
            "has:comment",
            "reprot",
            "*",
            "a?b*c",
            "notes\n*.tmp\nProjects",
        ]
        .map(|query| query.as_bytes().to_vec())
        .into()
    }

    /// The names [`query`]'s index gives for `query`, sorted.
    fn found(query: &str, hidden: bool) -> Vec<String> {
        let tree = files_tree();
        let (names, filters) = glint_query::parse(query).unwrap();
        let matcher = NameMatcher::from_terms(names);
        let (excludes, mut cache) = (Excludes::default(), HashMap::new());
        let search = Search {
            matcher: &matcher,
            filters: &filters,
            now: NOW,
            scope: ROOT,
            hidden,
            excludes: &excludes,
        };
        let mut found: Vec<String> = tree
            .search(&search)
            .into_iter()
            .filter_map(|id| tree.path(id, &mut cache))
            .map(|path| String::from_utf8_lossy(&path).rsplit('\\').next().unwrap().to_owned())
            .collect();
        found.sort();
        found
    }

    #[test]
    fn the_query_targets_index_answers_by_name_mark_size_and_hidden() {
        assert_eq!(found("notes", true), ["notes.txt"]);
        assert_eq!(found("tag:work", true), ["notes.txt"]);
        assert_eq!(found("main", true), ["main.rs"]);
        assert!(found("size:>1gb", true).contains(&"Ünïcode ñame.tar.zst".to_owned()));
        assert_eq!(found("desktop", true), ["desktop.ini"]);
        assert!(
            found("desktop", false).is_empty(),
            "a hidden file is left out unless hidden items are asked for"
        );
    }

    #[cfg(windows)]
    fn marks_files() -> Vec<Vec<u8>> {
        use crate::tree::Marked;
        let marked = |label: &str, tags: &str, comment: &str| Marked {
            label: label.into(),
            tags: tags.into(),
            comment: comment.into(),
        };
        let marks = HashMap::from([(40, marked("Red", "work\nhome", "")), (41, marked("", "", "né"))]);
        let far = HashSet::from([41, 99]);
        let mut tags = b"GLINTTAG".to_vec();
        tags.extend(2u64.to_le_bytes());
        for (n, text) in [(40u32, "work\nhome"), (41, "é")] {
            tags.extend(n.to_le_bytes());
            tags.extend(u32::try_from(text.len()).unwrap().to_le_bytes());
            tags.extend(text.as_bytes());
        }
        vec![
            crate::engine::encode_marks(&marks, &far),
            crate::engine::encode_marks(&HashMap::new(), &HashSet::default()),
            tags,
        ]
    }

    /// A stream as `BackupRead` gives it: its header, its name, its data.
    #[cfg(windows)]
    fn stream(id: u32, name: &str, data: &[u8]) -> Vec<u8> {
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut out = [id.to_le_bytes(), 0u32.to_le_bytes()].concat();
        out.extend(i64::try_from(data.len()).unwrap().to_le_bytes());
        out.extend(u32::try_from(name.len()).unwrap().to_le_bytes());
        out.extend(name);
        out.extend(data);
        out
    }

    /// One `FILE_STREAM_INFO` entry.
    #[cfg(windows)]
    fn stream_info(name: &str, last: bool) -> Vec<u8> {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let len = (24 + units.len()).div_ceil(8) * 8;
        let mut e = vec![0u8; len];
        e[0..4].copy_from_slice(&(if last { 0 } else { u32::try_from(len).unwrap() }).to_le_bytes());
        e[4..8].copy_from_slice(&(u32::try_from(units.len()).unwrap()).to_le_bytes());
        e[24..24 + units.len()].copy_from_slice(&units);
        e
    }

    #[cfg(windows)]
    fn streams() -> Vec<Vec<u8>> {
        vec![
            [
                stream(1, "", b"the file's own data"),
                stream(4, ":Zone.Identifier:$DATA", b"[ZoneTransfer]"),
                stream(4, ":glint.label:$DATA", b"Red\n"),
                stream(4, ":Glint.Tags:$DATA", b"work\nhome\n"),
                stream(4, ":glint.comment:$DATA", "né".as_bytes()),
            ]
            .concat(),
            [
                stream_info("::$DATA", false),
                stream_info(":glint.label:$DATA", false),
                stream_info(":GLINT.COMMENT:$DATA", true),
            ]
            .concat(),
        ]
    }

    fn targets() -> Vec<Target> {
        let mut targets: Vec<Target> = vec![
            ("mft_record", mft_record, records()),
            ("ntfs_parts", ntfs_parts, parts()),
            ("usn_page", usn_page, journal_pages()),
            ("snapshot", snapshot, snapshots()),
            ("history_file", history_file, histories()),
            ("query", query, queries()),
        ];
        #[cfg(windows)]
        targets.extend([
            ("mft_scan", mft_scan as fn(&[u8]), scans()),
            ("refs_journal", refs_journal, refs_pages()),
            ("refs_ids", refs_ids, ids_files()),
            ("refs_listing", refs_listing, listings()),
            ("marks_file", marks_file, marks_files()),
            ("far_streams", far_streams, streams()),
        ]);
        targets
    }

    fn fuzz_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("fuzz")
    }

    #[test]
    fn every_entry_takes_its_seeds() {
        for (name, entry, seeds) in targets() {
            assert!(!seeds.is_empty(), "{name} has seeds");
            for seed in &seeds {
                entry(seed);
                // And the starts of each, as a read cut short would leave them.
                for cut in (0..seed.len()).step_by(seed.len() / 64 + 1) {
                    entry(&seed[..cut]);
                }
            }
        }
    }

    #[test]
    fn the_seeds_say_what_they_are_meant_to() {
        // A seed that no longer parses would leave its target fuzzing nothing but the first check.
        for mut record in records() {
            assert!(record::parse(&mut record, true).is_some());
        }
        for page in journal_pages() {
            assert!(usn::parse_page(&page).is_some_and(|(_, records)| !records.is_empty()));
        }
        for bytes in snapshots() {
            assert!(snapshot::decode(&bytes).is_ok());
        }
        for bytes in histories() {
            assert!(history::decode(&bytes).is_ok());
        }
        assert!(record::parse_runs(&parts()[0]).is_ok());
        #[cfg(windows)]
        {
            let scan = &scans()[0];
            let records = scan.as_chunks::<SCAN_RECORD>().0;
            let parsed = records
                .iter()
                .filter(|r| record::parse(&mut r.to_vec(), true).is_some());
            assert_eq!(parsed.count(), scan.len() / SCAN_RECORD);
            assert_eq!(scan_number(1), FIRST_USER_RECORD);
            for bytes in ids_files() {
                assert!(crate::refs::Ids::decode(&bytes).is_some());
            }
            assert!(
                crate::engine::read_marks(&marks_files()[0])
                    .is_some_and(|(marks, far)| marks.len() == 2 && far.len() == 2)
            );
            assert_eq!(crate::engine::read_tags(&marks_files()[2]).len(), 2);
            assert_eq!(crate::far::walk_listing(&streams()[1]), [true, false, true]);
            assert_eq!(&*crate::far::collect(&mut Streams(&streams()[0])).label, "Red");
            let (mut found, mut subfolders) = (Vec::new(), Vec::new());
            crate::refs::entries(&listings()[0], 1, &mut found, &mut subfolders);
            assert_eq!((found.len(), subfolders.len()), (3, 1));
        }
    }

    /// Writes each target's seeds where `cargo fuzz run <target>` looks first, `fuzz/corpus/<target>`:
    /// `cargo test -p shadui-index --lib fuzzing::tests::write_the_seeds -- --ignored`.
    #[test]
    #[ignore = "writes the fuzz targets' seeds, for a fuzzing session"]
    fn write_the_seeds() {
        for (name, _, seeds) in targets() {
            let dir = fuzz_dir().join("corpus").join(name);
            std::fs::create_dir_all(&dir).unwrap();
            for (i, seed) in seeds.iter().enumerate() {
                std::fs::write(dir.join(format!("seed-{i:02}")), seed).unwrap();
            }
        }
    }

    #[test]
    fn every_entry_has_its_target_and_every_target_its_entry() {
        let manifest = std::fs::read_to_string(fuzz_dir().join("Cargo.toml")).unwrap();
        let mut named: Vec<&str> = manifest
            .lines()
            .filter_map(|line| line.strip_prefix("name = \"")?.strip_suffix('"'))
            .filter(|name| *name != "shadui-index-fuzz")
            .collect();
        named.sort_unstable();
        let mut entries: Vec<&str> = [
            "mft_record",
            "ntfs_parts",
            "usn_page",
            "snapshot",
            "history_file",
            "query",
            "mft_scan",
            "refs_journal",
            "refs_ids",
            "refs_listing",
            "marks_file",
            "far_streams",
        ]
        .to_vec();
        entries.sort_unstable();
        assert_eq!(named, entries);
        for name in entries {
            let target = std::fs::read_to_string(fuzz_dir().join("fuzz_targets").join(format!("{name}.rs"))).unwrap();
            assert!(
                target.contains(&format!("target!({name})")),
                "{name}.rs runs fuzzing::{name}"
            );
        }
    }
}
