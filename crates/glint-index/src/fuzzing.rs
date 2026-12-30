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
use crate::snapshot::{self, Checksum, Pair};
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
        on_disk: parsed.on_disk,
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
        if tree.link(id).is_some_and(|link| link.flags & LINK_USED != 0) {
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
            scopes: &[ROOT],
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
    let with = Pair {
        next_usn: 1,
        saved_at: 2,
    };
    let back = history::decode(&history::encode(&history, with)).expect("a history just written reads back");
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

/// The file a ReFS volume's record numbers are kept in, next to its snapshot; a file that reads is then written
/// again, and a new id numbered.
///
/// # Panics
///
/// If a file that reads isn't written back as it was: it read as something `Ids::save` never writes.
#[cfg(windows)]
pub fn refs_ids(data: &[u8]) {
    let Some((with, mut ids)) = crate::refs::Ids::decode(data) else {
        return;
    };
    let mut again = Vec::new();
    ids.write_to(&mut again, with).expect("writing to memory works");
    assert!(again == data, "a file of ids is written back as it was read");
    ids.number(u128::MAX);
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
    if let Ok(read) = crate::engine::read_marks(data) {
        // A record takes at least 16 bytes of the file and a far number 4.
        assert!(read.marks.len() <= data.len() / 16 && read.far.len() <= data.len() / 4);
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
    let Ok(glint_query::Query { names, filters }) = glint_query::parse(lines.next().unwrap_or_default()) else {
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
                scopes: &[ROOT],
                hidden,
                excludes: &excludes,
            });
            for id in found {
                let _ = tree.path(id, &mut cache);
            }
        }
    }
}

/// A request as the service's pipe carries it: its length and JSON, read as the service reads them. Only read: an
/// update request is decoded, never applied.
pub fn pipe_request(data: &[u8]) {
    let mut bytes = data;
    let _ = crate::proto::read_request(&mut bytes);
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
mod tests;
