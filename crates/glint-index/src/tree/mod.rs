//! The index of one NTFS volume. It holds every file record (size, last write time, attributes) by MFT
//! record number, every name (hard links included) as a link from a record to its parent folder, and the
//! total size below every folder, all kept current as changes arrive.

#![forbid(unsafe_code)]

use crate::growth::{ABSENT, Growth, RecordHasher};
use crate::num;
use crate::query::{Excludes, NameMatcher};
use crate::wtf8::Wtf8Buf;
use glint_query::Filters;
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasherDefault;

mod arena;
mod builder;
mod disk;
mod marks;
mod search;
#[cfg(test)]
mod tests;
mod usage;

use arena::{Kids, make_room};
pub use builder::{Builder, parents_first};
pub use disk::{Disk, Taken, ToRead, settles_later};
pub use marks::Counting;
pub(crate) use marks::counted_names;

/// No record or link.
pub const NONE: u32 = u32::MAX;

/// How many folders one task of a search keeps what it knows of (`reachable`, `folder_info`) before it forgets them.
const REACHED_KEPT: usize = 4096;

/// The root folder's MFT record.
pub const ROOT: u32 = 5;
/// The root's sequence number, as on NTFS (record 5, sequence 5).
pub const ROOT_SEQ: u16 = 5;

/// Records below this are NTFS's own metadata ($MFT, $`LogFile`, $Extend…), except the root.
pub const FIRST_USER_RECORD: u32 = 16;

/// A parent chain deeper than this means corruption, such as a cycle. NTFS paths end far sooner.
const MAX_DEPTH: usize = 4096;

/// Flag of a record that holds a file or folder.
pub const REC_USED: u16 = 1;

/// Flag of a record that is a folder.
pub const REC_DIR: u16 = 2;

/// The largest size a record holds, 256 TiB. A file size or folder total above it is clamped to it.
pub const MAX_SIZE: u64 = (1 << 48) - 1;

/// The `FILE_ATTRIBUTE_*` bits a record keeps. The two bits above them, unused by Windows, hold the record's
/// flags.
const ATTRS: u32 = (1 << 30) - 1;

/// Flag of a link that is a live name, not a free slot.
pub const LINK_USED: u16 = 1;

/// The name isn't ASCII, so its lowercase form follows it in the arena after a u16 length.
pub const LINK_FOLDED: u16 = 2;

/// The attribute bit of folders (`FILE_ATTRIBUTE_DIRECTORY`).
pub const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
/// The attribute of a junction, a symbolic link and the like, which lead elsewhere.
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// A file record. There is one per MFT record, used or not, which is millions on a system drive, so it is
/// packed into 24 bytes. The sequence number shares a word with the size, and the flags use the attributes'
/// top bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rec {
    /// The size in the low 48 bits, the sequence number in the high 16.
    size_seq: u64,
    /// Last write time as a FILETIME (100 ns ticks since 1601).
    pub modified: i64,
    /// `FILE_ATTRIBUTE_*` bits, and the flags in the top two.
    attrs_flags: u32,
    /// The record's first name, NONE when it has none.
    pub first_link: u32,
}

impl Default for Rec {
    fn default() -> Self {
        Rec {
            size_seq: 0,
            modified: 0,
            attrs_flags: 0,
            first_link: NONE,
        }
    }
}

impl Rec {
    /// A record with every field set. `flags` are `REC_USED` and `REC_DIR`.
    #[must_use]
    pub fn new(size: u64, modified: i64, attrs: u32, first_link: u32, seq: u16, flags: u16) -> Rec {
        let mut rec = Rec {
            modified,
            first_link,
            ..Rec::default()
        };
        rec.set_size(size);
        rec.set_seq(seq);
        rec.set_attrs(attrs);
        rec.set_flags(flags);
        rec
    }
    /// Whether the record holds a file or folder.
    #[must_use]
    pub fn used(&self) -> bool {
        self.flags() & REC_USED != 0
    }
    /// Whether the record is a folder.
    #[must_use]
    pub fn dir(&self) -> bool {
        self.flags() & REC_DIR != 0
    }
    /// Files: bytes in the unnamed data stream. Folders: everything below them, every hard link counted
    /// where it is (as Explorer and pdu count them).
    #[must_use]
    pub fn size(&self) -> u64 {
        self.size_seq & MAX_SIZE
    }
    /// Sets the size, clamped to `MAX_SIZE`.
    pub fn set_size(&mut self, size: u64) {
        self.size_seq = self.size_seq & !MAX_SIZE | size.min(MAX_SIZE);
    }
    /// Bumped by NTFS whenever the record is reused for another file.
    #[must_use]
    pub fn seq(&self) -> u16 {
        (self.size_seq >> 48) as u16
    }
    /// Sets the sequence number.
    pub fn set_seq(&mut self, seq: u16) {
        self.size_seq = (self.size_seq & MAX_SIZE) | (u64::from(seq) << 48);
    }
    /// `FILE_ATTRIBUTE_*` bits; folders always carry `FILE_ATTRIBUTE_DIRECTORY`.
    #[must_use]
    pub fn attrs(&self) -> u32 {
        self.attrs_flags & ATTRS
    }
    /// Sets the attribute bits, dropping the two the flags use.
    pub fn set_attrs(&mut self, attrs: u32) {
        self.attrs_flags = self.attrs_flags & !ATTRS | attrs & ATTRS;
    }
    /// `REC_USED` and `REC_DIR`.
    #[must_use]
    pub fn flags(&self) -> u16 {
        (self.attrs_flags >> 30) as u16
    }
    /// Sets the flags, dropping any bit other than `REC_USED` and `REC_DIR`.
    pub fn set_flags(&mut self, flags: u16) {
        self.attrs_flags = (self.attrs_flags & ATTRS) | ((u32::from(flags) & 3) << 30);
    }
}

/// One name of a record, a hard link from the record to its folder. Few records have more than one name, so
/// the successor of each name that isn't last is kept in a side table (`Tree::next_name`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    /// The record the name belongs to.
    pub rec: u32,
    /// The record number of the folder the name is in, `NONE` when it has none.
    pub parent: u32,
    /// Where the name starts in the arena.
    pub name: u32,
    /// Its length in bytes (WTF-8).
    pub len: u16,
    /// `LINK_USED` and `LINK_FOLDED`.
    pub flags: u16,
}

/// A map keyed by record number or link id. Those spread evenly enough that a hash of one multiply suffices.
pub(crate) type IdMap = HashMap<u32, u32, BuildHasherDefault<RecordHasher>>;

/// The state of a file record, read from the MFT or re-read after the journal reports a change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordState {
    /// The record's sequence number.
    pub seq: u16,
    /// Whether it is a folder.
    pub dir: bool,
    /// `FILE_ATTRIBUTE_*` bits.
    pub attrs: u32,
    /// Last write time as a FILETIME.
    pub modified: i64,
    /// The unnamed data stream's size. Ignored for folders, whose size is the total below them.
    pub size: u64,
    /// What the file takes up on the volume, when that was read.
    pub on_disk: Option<u64>,
    /// Every name as (parent's file reference, name): one per hard link, DOS 8.3 aliases left out.
    pub names: Vec<(u64, Wtf8Buf)>,
    /// Glint's tags (one per line), from the file's `glint.tags` stream.
    pub tags: Option<String>,
    /// Its label, from the file's `glint.label` stream.
    pub label: Option<String>,
    /// Its comment, from the file's `glint.comment` stream.
    pub comment: Option<String>,
    /// What a mark stream holds isn't in the record itself, or not yet, so it is read through the file system.
    pub far: bool,
}

/// Splits a 64-bit file reference into the record number and its sequence number.
#[must_use]
pub fn split_ref(reference: u64) -> (u64, u16) {
    (reference & 0xFFFF_FFFF_FFFF, (reference >> 48) as u16)
}

/// A file reference of record `number` with sequence number `seq`, the inverse of `split_ref`.
#[must_use]
pub fn make_ref(number: u32, seq: u16) -> u64 {
    u64::from(number) | (u64::from(seq) << 48)
}

/// The index of one volume.
#[derive(Default)]
pub struct Tree {
    pub(crate) recs: Vec<Rec>,
    pub(crate) links: Vec<Link>,
    pub(crate) names: Vec<u8>,
    free: Vec<u32>,
    /// The record's next name after a link, for the links that aren't their record's last.
    pub(crate) next_names: IdMap,
    /// Each folder's child folders (as links), for resolving paths and listing folder sizes.
    kids: Kids,
    /// Incrementally maintained `(descendant_files, descendant_folders)` below each folder, with the semantics
    /// of `count_below`: user records only, hard links counted per link. This makes `count_below()` O(1) with no
    /// per-file memory.
    desc_counts: HashMap<u32, (u32, u32), BuildHasherDefault<RecordHasher>>,
    /// Arena bytes no live link uses any more.
    garbage: usize,
    /// Live named file and folder counts (`rec.used() && rec.first_link != NONE`), updated on each change so
    /// `Tree::stats()` is O(1) and doesn't scan every MFT record.
    files: u64,
    folders: u64,
    /// Folder sizes at daily marks, recorded as they change.
    pub growth: Growth,
    /// What files take up on the volume, once an app has asked for it. Not saved with the snapshot.
    disk: Option<Disk>,
    /// The marks of marked records. Unmarked records take no space here.
    pub marks: HashMap<u32, Marked>,
    /// Records whose marks aren't in the record itself, because a stream or an attribute list is stored
    /// elsewhere, or a stream isn't written there yet. They are read through the file system (far.rs).
    pub far: HashSet<u32>,
    /// For each record being read through the file system, how many times its marks were stored since
    /// the read began (far.rs). A read that sees this move is dropped, as what it read is older.
    pub(crate) reads: IdMap,
    /// Items a drive read couldn't put in the index, such as a folder that couldn't be listed or a
    /// record that couldn't be read. Not saved with the snapshot.
    pub left_out: u64,
}

// The counts, not the records: a volume's tree holds millions.
impl std::fmt::Debug for Tree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tree")
            .field("files", &self.files)
            .field("folders", &self.folders)
            .field("records", &self.recs.len())
            .field("name_bytes", &self.names.len())
            .field("garbage", &self.garbage)
            .finish_non_exhaustive()
    }
}

/// The marks of a record, from its `glint.*` streams. A field is empty when the record has none.
/// Only marked records have one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marked {
    /// The label's name.
    pub label: Box<str>,
    /// One tag per line, as stored in the stream.
    pub tags: Box<str>,
    /// The comment's first 4 KB.
    pub comment: Box<str>,
}

/// A `Marked` from three strings.
#[cfg(test)]
pub(crate) fn marks_of(label: &str, tags: &str, comment: &str) -> Marked {
    Marked {
        label: label.into(),
        tags: tags.into(),
        comment: comment.into(),
    }
}

/// A match's place in a ranked search (`Tree::search_ranked`): lower is better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank {
    /// How well the name matches the typed text, and its position.
    pub score: u32,
    /// The path's length. Among equal matches the shorter path ranks first.
    pub len: u32,
    /// The link of the matching name.
    pub id: u32,
}

/// A name search over one volume.
#[derive(Debug)]
pub struct Search<'a> {
    /// The terms a name must match.
    pub matcher: &'a NameMatcher,
    /// ext:, size:, dm:, file: and folder:, with `now` (a FILETIME) the time ages count from.
    pub filters: &'a Filters,
    /// The time ages count from, as a FILETIME.
    pub now: i64,
    /// The folders to search below, all in one scan; ROOT for the whole volume. A name below several is found once.
    pub scopes: &'a [u32],
    /// Include hidden files and folders (and everything inside hidden folders).
    pub hidden: bool,
    /// The names and paths to skip.
    pub excludes: &'a Excludes,
}

/// One item of a disk-usage map (see `Tree::usage`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsageItem {
    /// The item's name; NONE for the folder the map is of.
    pub link: u32,
    /// The index in the map of the containing folder. NONE for the folder the map is of.
    pub parent: u32,
    /// Files: their size. Folders: everything below them.
    pub size: u64,
    /// Whether it is a folder.
    pub dir: bool,
}

/// The size of a tree.
#[derive(Debug, Default, Clone, Copy, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeStats {
    /// Files with a name.
    pub files: u64,
    /// Folders with a name.
    pub folders: u64,
    /// Names, each hard link counted.
    pub names: u64,
    /// Bytes of memory the tree holds, an estimate.
    pub memory: u64,
}

impl Tree {
    /// Rebuilds the lookups from saved arrays (see `snapshot`).
    pub(crate) fn from_parts(recs: Vec<Rec>, links: Vec<Link>, names: Vec<u8>, next_names: IdMap) -> Tree {
        let mut tree = Tree {
            recs,
            links,
            names,
            next_names,
            ..Default::default()
        };
        // Links share names (see `compact`), so each name counts once, by its start offset.
        let mut counted = vec![0u64; tree.names.len() / 64 + 1];
        let mut live = 0;
        let mut folders = Vec::new();
        for (id, link) in tree.links.iter().enumerate() {
            if link.flags & LINK_USED == 0 {
                tree.free.push(num::index_u32(id));
                continue;
            }
            let (word, bit) = (link.name as usize / 64, 1u64 << (link.name % 64));
            if counted[word] & bit == 0 {
                counted[word] |= bit;
                live += Tree::stored_len(&tree.names, link);
            }
            if tree.recs[link.rec as usize].dir() && link.parent != NONE {
                folders.push((link.parent, num::index_u32(id)));
            }
        }
        tree.garbage = tree.names.len().saturating_sub(live);
        tree.kids = Kids::from_pairs(folders);
        for rec in tree.recs.iter().filter(|r| r.used() && r.first_link != NONE) {
            if rec.dir() {
                tree.folders += 1;
            } else {
                tree.files += 1;
            }
        }
        tree.recompute_desc_counts();
        tree
    }

    #[inline]
    fn adjust_count(&mut self, before: Rec, after: Rec) {
        if before.used() && before.first_link != NONE {
            if before.dir() {
                self.folders -= 1;
            } else {
                self.files -= 1;
            }
        }
        if after.used() && after.first_link != NONE {
            if after.dir() {
                self.folders += 1;
            } else {
                self.files += 1;
            }
        }
    }

    /// The record `n`, `None` past the last one.
    #[must_use]
    pub fn rec(&self, n: u32) -> Option<&Rec> {
        self.recs.get(n as usize)
    }

    /// The link `id`, `None` past the last one.
    #[must_use]
    pub fn link(&self, id: u32) -> Option<&Link> {
        self.links.get(id as usize)
    }

    /// How many records there are, in use or not.
    #[must_use]
    pub fn record_count(&self) -> usize {
        self.recs.len()
    }

    /// The record's names, as links.
    pub fn links_of(&self, n: u32) -> impl Iterator<Item = u32> + '_ {
        let mut next = self.recs.get(n as usize).map_or(NONE, |r| r.first_link);
        std::iter::from_fn(move || {
            let id = next;
            (id != NONE).then(|| {
                next = self.next_name(id);
                id
            })
        })
    }

    /// The record's name after link `id`, NONE after its last.
    #[must_use]
    pub fn next_name(&self, id: u32) -> u32 {
        self.next_names.get(&id).copied().unwrap_or(NONE)
    }

    fn set_next_name(&mut self, id: u32, next: u32) {
        if next == NONE {
            self.next_names.remove(&id);
        } else {
            self.next_names.insert(id, next);
        }
    }

    /// A folder's parent folder (NONE for the root or a record with no name).
    #[must_use]
    pub fn parent(&self, n: u32) -> u32 {
        match self.recs.get(n as usize) {
            Some(r) if n != ROOT && r.first_link != NONE => self.links[r.first_link as usize].parent,
            _ => NONE,
        }
    }

    fn ensure(&mut self, n: u32) {
        if self.recs.len() <= n as usize {
            let missing = n as usize + 1 - self.recs.len();
            make_room(&mut self.recs, missing);
            self.recs.resize(n as usize + 1, Rec::default());
        }
    }

    /// The parent record a name points at, or NONE when that record now holds another file.
    fn parent_number(&self, parent: u64) -> u32 {
        let (number, seq) = split_ref(parent);
        let number = u32::try_from(number).unwrap_or(NONE);
        match self.recs.get(number as usize) {
            Some(r) if r.used() && seq != 0 && r.seq() != seq => NONE,
            _ => number,
        }
    }

    fn add_link(&mut self, rec: u32, parent: u32, name: &[u8]) {
        let (at, len, flags) = self.push_name(name);
        let link = Link {
            rec,
            parent,
            name: at,
            len,
            flags,
        };
        let id = if let Some(id) = self.free.pop() {
            self.links[id as usize] = link;
            id
        } else {
            make_room(&mut self.links, 1);
            self.links.push(link);
            num::index_u32(self.links.len() - 1)
        };
        // The new name goes first.
        let r = self.recs[rec as usize];
        self.set_next_name(id, r.first_link);
        self.recs[rec as usize].first_link = id;
        self.adjust_count(r, self.recs[rec as usize]);
        if parent != NONE {
            if r.dir() {
                self.kids.add(parent, id);
                let (sub_f, sub_d) = self.desc_counts.get(&rec).copied().unwrap_or((0, 0));
                let self_d = i64::from(rec >= FIRST_USER_RECORD);
                self.add_counts_up(parent, i64::from(sub_f), i64::from(sub_d) + self_d);
            } else if rec >= FIRST_USER_RECORD {
                self.add_counts_up(parent, 1, 0);
            }
        }
        if r.size() != 0 {
            self.add_up(parent, r.size().cast_signed());
        }
    }

    fn remove_link(&mut self, id: u32) {
        let link = self.links[id as usize];
        let r = self.recs[link.rec as usize];
        let after = self.next_name(id);
        self.next_names.remove(&id);
        if r.first_link == id {
            self.recs[link.rec as usize].first_link = after;
            self.adjust_count(r, self.recs[link.rec as usize]);
        } else {
            let mut at = r.first_link;
            while at != NONE {
                let next = self.next_name(at);
                if next == id {
                    self.set_next_name(at, after);
                    break;
                }
                at = next;
            }
        }
        if link.parent != NONE {
            if r.dir() {
                self.kids.remove(link.parent, id);
                let (sub_f, sub_d) = self.desc_counts.get(&link.rec).copied().unwrap_or((0, 0));
                let self_d = i64::from(link.rec >= FIRST_USER_RECORD);
                self.add_counts_up(link.parent, -i64::from(sub_f), -(i64::from(sub_d) + self_d));
            } else if link.rec >= FIRST_USER_RECORD {
                self.add_counts_up(link.parent, -1, 0);
            }
        }
        if r.size() != 0 {
            self.add_up(link.parent, -r.size().cast_signed());
        }
        // Counted as unused even if other links share the name. Compacting corrects the count.
        self.garbage += Tree::stored_len(&self.names, &link);
        self.links[id as usize] = Link {
            rec: NONE,
            parent: NONE,
            name: 0,
            len: 0,
            flags: 0,
        };
        self.free.push(id);
    }

    /// Adds `(d_files, d_folders)` to `dir` and every folder above it.
    fn add_counts_up(&mut self, mut dir: u32, d_files: i64, d_folders: i64) {
        if d_files == 0 && d_folders == 0 {
            return;
        }
        for _ in 0..MAX_DEPTH {
            if dir == NONE {
                return;
            }
            let rec = self.recs.get(dir as usize).copied();
            // A record not in use yet may be a folder still to come; it keeps what's below it.
            if let Some(r) = rec
                && r.used()
                && !r.dir()
            {
                return;
            }
            let (f, d) = self.desc_counts.get(&dir).copied().unwrap_or((0, 0));
            let nf = u32::try_from((i64::from(f) + d_files).max(0)).unwrap_or(u32::MAX);
            let nd = u32::try_from((i64::from(d) + d_folders).max(0)).unwrap_or(u32::MAX);
            if nf == 0 && nd == 0 {
                self.desc_counts.remove(&dir);
            } else {
                self.desc_counts.insert(dir, (nf, nd));
            }
            let Some(r) = rec else {
                return;
            };
            if dir == ROOT || r.first_link == NONE {
                return;
            }
            dir = self.links[r.first_link as usize].parent;
        }
    }

    /// Adds `delta` bytes to `dir` and every folder above it.
    fn add_up(&mut self, mut dir: u32, delta: i64) {
        for _ in 0..MAX_DEPTH {
            let Some(rec) = self.recs.get_mut(dir as usize) else {
                return;
            };
            // A record not in use yet may be a folder still to come; it keeps what's below it.
            if rec.used() && !rec.dir() {
                return;
            }
            if rec.used() {
                self.growth.note(dir, rec.seq(), rec.size());
            }
            rec.set_size(rec.size().saturating_add_signed(delta));
            if dir == ROOT || rec.first_link == NONE {
                return;
            }
            dir = self.links[rec.first_link as usize].parent;
        }
    }

    /// Sets record `n` to `state` and keeps folder totals correct for a new file, a deleted or renamed name,
    /// a move or a size change.
    pub fn set_record(&mut self, n: u32, state: &RecordState) {
        if n < FIRST_USER_RECORD && n != ROOT {
            return;
        }
        self.ensure(n);
        let old = self.recs[n as usize];
        if old.used() && (old.seq() != state.seq || old.dir() != state.dir) {
            self.remove_record(n);
        }
        let used = self.recs[n as usize].used();
        // Sizes first. Kept names get the difference, and added names are counted at the new size.
        if !state.dir {
            self.desc_counts.remove(&n);
            // A record's stored size is clamped to MAX_SIZE, so folders gain or lose the clamped amount. A damaged
            // record can claim any size, and the difference of two clamped sizes always fits.
            let size = state.size.min(MAX_SIZE);
            let delta = size.cast_signed()
                - if used {
                    self.recs[n as usize].size().cast_signed()
                } else {
                    0
                };
            self.recs[n as usize].set_size(size);
            if let Some(disk) = &mut self.disk {
                disk.put(n, size, state.on_disk);
            }
            if used && delta != 0 {
                let parents: Vec<u32> = self.links_of(n).map(|id| self.links[id as usize].parent).collect();
                for parent in parents {
                    self.add_up(parent, delta);
                }
            }
        }
        // (A folder new to the index starts with whatever its contents added up to already.)
        if state.far {
            // Marks read through the file system stay, and are read again later.
            let mut marked = self.marks.get(&n).cloned().unwrap_or_default();
            if let Some(label) = &state.label {
                marked.label = label.as_str().into();
            }
            if let Some(tags) = &state.tags {
                marked.tags = tags.as_str().into();
            }
            if let Some(comment) = &state.comment {
                marked.comment = comment.as_str().into();
            }
            self.store_marks(n, marked);
            self.far.insert(n);
        } else {
            let marked = Marked {
                label: state.label.as_deref().unwrap_or("").into(),
                tags: state.tags.as_deref().unwrap_or("").into(),
                comment: state.comment.as_deref().unwrap_or("").into(),
            };
            self.store_marks(n, marked);
            self.far.remove(&n);
        }
        let before_flags = self.recs[n as usize];
        let rec = &mut self.recs[n as usize];
        rec.set_seq(state.seq);
        rec.modified = state.modified;
        rec.set_attrs(state.attrs | if state.dir { FILE_ATTRIBUTE_DIRECTORY } else { 0 });
        rec.set_flags(REC_USED | if state.dir { REC_DIR } else { 0 });
        let after_flags = *rec;
        self.adjust_count(before_flags, after_flags);
        if n == ROOT {
            return;
        }
        // A folder that's new wasn't there at the last mark.
        if state.dir && !used {
            self.growth.note(n, state.seq, ABSENT);
        }
        let mut wanted: Vec<(u32, &[u8])> = state
            .names
            .iter()
            .map(|(parent, name)| (self.parent_number(*parent), name.as_bytes()))
            .filter(|&(p, _)| p != n)
            .collect();
        let current: Vec<u32> = self.links_of(n).collect();
        for id in current {
            let link = self.links[id as usize];
            match wanted
                .iter()
                .position(|&(p, name)| p == link.parent && name == self.name_bytes(id))
            {
                Some(i) => {
                    wanted.swap_remove(i);
                }
                None => self.remove_link(id),
            }
        }
        for (parent, name) in wanted {
            self.add_link(n, parent, name);
        }
    }

    /// Drops a deleted file or folder.
    pub fn remove_record(&mut self, n: u32) {
        if !self.recs.get(n as usize).is_some_and(Rec::used) {
            return;
        }
        let links: Vec<u32> = self.links_of(n).collect();
        for id in links {
            self.remove_link(id);
        }
        let before = self.recs[n as usize];
        self.recs[n as usize] = Rec::default();
        self.adjust_count(before, Rec::default());
        self.desc_counts.remove(&n);
        self.marks.remove(&n);
        self.far.remove(&n);
        if let Some(disk) = &mut self.disk {
            disk.forget(n);
        }
    }

    /// Recounts every folder's total and descendant counts from scratch, after a full scan and
    /// periodically to correct drift from changes the journal described incompletely.
    pub fn recompute_totals(&mut self) {
        for rec in &mut self.recs {
            if rec.dir() || !rec.used() {
                rec.set_size(0);
            }
        }
        self.desc_counts.clear();
        // Each folder first gets the sizes of its direct files.
        for i in 0..self.links.len() {
            let link = self.links[i];
            if link.flags & LINK_USED == 0 || link.parent == NONE {
                continue;
            }
            let rec = self.recs[link.rec as usize];
            if rec.dir() {
                continue;
            }
            if let Some(parent) = self.recs.get_mut(link.parent as usize)
                && parent.dir()
            {
                if rec.size() != 0 {
                    parent.set_size(parent.size() + rec.size());
                }
                if link.rec >= FIRST_USER_RECORD {
                    self.desc_counts.entry(link.parent).or_default().0 += 1;
                }
            }
        }
        // Then each folder adds its total and counts to its parent, deepest folders first.
        let depths = self.depths();
        let mut order: Vec<u32> = (0..num::index_u32(self.recs.len()))
            .filter(|&n| depths[n as usize] != u32::MAX && n != ROOT)
            .collect();
        order.sort_unstable_by_key(|&n| std::cmp::Reverse(depths[n as usize]));
        for n in order {
            let parent = self.parent(n);
            if parent == NONE {
                continue;
            }
            let size = self.recs[n as usize].size();
            if size != 0 {
                let up = &mut self.recs[parent as usize];
                up.set_size(up.size() + size);
            }
            let (sub_files, sub_folders) = self.desc_counts.get(&n).copied().unwrap_or((0, 0));
            let add_folders = sub_folders + u32::from(n >= FIRST_USER_RECORD);
            if sub_files != 0 || add_folders != 0 {
                let entry = self.desc_counts.entry(parent).or_default();
                entry.0 += sub_files;
                entry.1 += add_folders;
            }
        }
    }

    /// Rebuilds per-folder descendant `(files, folders)` counts without touching saved folder sizes.
    fn recompute_desc_counts(&mut self) {
        self.desc_counts.clear();
        for i in 0..self.links.len() {
            let link = self.links[i];
            if link.flags & LINK_USED == 0 || link.parent == NONE || link.rec < FIRST_USER_RECORD {
                continue;
            }
            let rec = self.recs[link.rec as usize];
            if rec.dir() {
                continue;
            }
            if self.recs.get(link.parent as usize).is_some_and(Rec::dir) {
                self.desc_counts.entry(link.parent).or_default().0 += 1;
            }
        }
        let depths = self.depths();
        let mut order: Vec<u32> = (0..num::index_u32(self.recs.len()))
            .filter(|&n| depths[n as usize] != u32::MAX && n != ROOT)
            .collect();
        order.sort_unstable_by_key(|&n| std::cmp::Reverse(depths[n as usize]));
        for n in order {
            let parent = self.parent(n);
            if parent == NONE {
                continue;
            }
            let (sub_files, sub_folders) = self.desc_counts.get(&n).copied().unwrap_or((0, 0));
            let add_folders = sub_folders + u32::from(n >= FIRST_USER_RECORD);
            if sub_files != 0 || add_folders != 0 {
                let entry = self.desc_counts.entry(parent).or_default();
                entry.0 += sub_files;
                entry.1 += add_folders;
            }
        }
    }

    /// Depth below the root of every folder reachable from it, `u32::MAX` for the rest.
    fn depths(&self) -> Vec<u32> {
        const UNKNOWN: u32 = u32::MAX - 1;
        let mut depths = vec![u32::MAX; self.recs.len()];
        for (n, rec) in self.recs.iter().enumerate() {
            if rec.dir() {
                depths[n] = UNKNOWN;
            }
        }
        if let Some(root) = depths.get_mut(ROOT as usize) {
            *root = 0;
        }
        let mut chain = Vec::new();
        for n in 0..num::index_u32(self.recs.len()) {
            if depths[n as usize] != UNKNOWN {
                continue;
            }
            chain.clear();
            let mut at = n;
            // Climb to a folder with a known depth. Any other end leaves the chain unreachable.
            let base = loop {
                match depths.get(at as usize) {
                    Some(&UNKNOWN) if chain.len() < MAX_DEPTH => {
                        chain.push(at);
                        depths[at as usize] = u32::MAX; // visited: a cycle ends here
                        at = self.parent(at);
                    }
                    Some(&d) if d != u32::MAX && d != UNKNOWN => break Some(d),
                    _ => break None,
                }
            };
            for (i, &dir) in chain.iter().rev().enumerate() {
                depths[dir as usize] = base.map_or(u32::MAX, |d| d + 1 + num::index_u32(i));
            }
        }
        depths
    }

    /// The counts and memory of the tree.
    #[must_use]
    pub fn stats(&self) -> TreeStats {
        TreeStats {
            files: self.files,
            folders: self.folders,
            names: (self.links.len() - self.free.len()) as u64,
            memory: (self.recs.capacity() * size_of::<Rec>()
                + self.links.capacity() * size_of::<Link>()
                + self.names.capacity()
                + self.free.capacity() * 4
                + self.next_names.capacity() * 10
                + self.kids.memory()
                + self.desc_counts.capacity() * 13
                + self.disk.as_ref().map_or(0, Disk::memory)) as u64
                + self.growth.memory(),
        }
    }
}
