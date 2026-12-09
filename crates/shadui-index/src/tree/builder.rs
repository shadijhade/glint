//! Building a tree from a whole volume's records, and ordering a batch of changes parents first.

use super::arena::Kids;
use super::{
    FILE_ATTRIBUTE_DIRECTORY, FIRST_USER_RECORD, Link, NONE, REC_DIR, REC_USED, ROOT, ROOT_SEQ, Rec, RecordState, Tree,
    split_ref,
};
use crate::num;
use crate::wtf8::Wtf8Buf;
use std::collections::HashMap;

/// Puts each record of a batch after the folders it's in now, where they're in the batch too. NTFS
/// gives a deleted file's record to whatever comes next, so a folder made right after a delete may
/// have a record the batch first saw as the file deleted before it; read in first, what was made
/// in the folder would find that file still there and be left in no folder at all.
pub fn parents_first(batch: Vec<(u32, Option<RecordState>)>) -> Vec<(u32, Option<RecordState>)> {
    const NEW: u8 = 0;
    const OPEN: u8 = 1;
    const PLACED: u8 = 2;
    let at: HashMap<u32, usize> = batch.iter().enumerate().map(|(i, (n, _))| (*n, i)).collect();
    // Depth first, without recursion: a record is placed once the folders it's in are. A cycle
    // (a move between two reads) just ends where it closes.
    let mut mark = vec![NEW; batch.len()];
    let mut order = Vec::with_capacity(batch.len());
    let mut stack = Vec::new();
    for start in 0..batch.len() {
        stack.push((start, false));
        while let Some((i, parents_placed)) = stack.pop() {
            if parents_placed {
                mark[i] = PLACED;
                order.push(i);
                continue;
            }
            if mark[i] != NEW {
                continue;
            }
            mark[i] = OPEN;
            stack.push((i, true));
            for (parent, _) in batch[i].1.iter().flat_map(|s| s.names.iter()) {
                if let Some(&j) = u32::try_from(split_ref(*parent).0).ok().and_then(|n| at.get(&n))
                    && mark[j] == NEW
                {
                    stack.push((j, false));
                }
            }
        }
    }
    let mut batch: Vec<_> = batch.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| batch[i].take()).collect()
}

/// Collects a whole volume's records as the MFT scan finds them, in any order, then links names to
/// their folders once every record is known.
pub struct Builder {
    pub(super) tree: Tree,
    /// (record, parent reference, name start, length, flags) per name, linked in `finish`.
    pending: Vec<(u32, u64, u32, u16, u16)>,
}

impl std::fmt::Debug for Builder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Builder")
            .field("tree", &self.tree)
            .field("pending", &self.pending.len())
            .finish()
    }
}

impl Builder {
    /// A builder for a volume of `records` MFT records, with the root folder in place.
    #[must_use]
    pub fn new(records: usize) -> Self {
        // About 25 bytes of name per record on a typical system drive.
        let mut recs = vec![Rec::default(); records];
        // The root is there even if its record can't be read, so the drive's top folders keep their
        // parent: record 5, sequence 5 on every NTFS volume.
        if let Some(root) = recs.get_mut(ROOT as usize) {
            root.set_seq(ROOT_SEQ);
            root.set_attrs(FILE_ATTRIBUTE_DIRECTORY);
            root.set_flags(REC_USED | REC_DIR);
        }
        let tree = Tree {
            recs,
            names: Vec::with_capacity(records * 25),
            ..Default::default()
        };
        Builder {
            tree,
            pending: Vec::with_capacity(records),
        }
    }

    /// Record `n`, if it's one of the records scanned: an extension record naming a base record
    /// beyond them (a damaged disk) must not make room for billions of records.
    fn slot(&mut self, n: u32) -> Option<&mut Rec> {
        if n < FIRST_USER_RECORD && n != ROOT {
            return None;
        }
        self.tree.recs.get_mut(n as usize)
    }

    /// Record `n`'s tags (a record and its extension records may each bring one field: they add up).
    pub fn tags(&mut self, n: u32, tags: String) {
        if self.slot(n).is_some() {
            self.tree.marks.entry(n).or_default().tags = tags.into();
        }
    }

    /// Record `n`'s label.
    pub fn label(&mut self, n: u32, label: String) {
        if self.slot(n).is_some() {
            self.tree.marks.entry(n).or_default().label = label.into();
        }
    }

    /// Record `n`'s comment.
    pub fn comment(&mut self, n: u32, comment: String) {
        if self.slot(n).is_some() {
            self.tree.marks.entry(n).or_default().comment = comment.into();
        }
    }

    /// Record `n`'s marks aren't all in its records.
    pub fn far(&mut self, n: u32) {
        if self.slot(n).is_some() {
            self.tree.far.insert(n);
        }
    }

    /// A base record in use.
    pub fn record(&mut self, n: u32, seq: u16, dir: bool, attrs: u32, modified: i64) {
        if let Some(rec) = self.slot(n) {
            rec.set_seq(seq);
            rec.modified = modified;
            rec.set_attrs(attrs | if dir { FILE_ATTRIBUTE_DIRECTORY } else { 0 });
            rec.set_flags(REC_USED | if dir { REC_DIR } else { 0 });
        }
    }

    /// The unnamed data stream's size, from the base record or one of its extension records.
    pub fn size(&mut self, n: u32, size: u64) {
        if let Some(rec) = self.slot(n) {
            rec.set_size(size);
        }
    }

    /// A name of record `n` (from the base record or an extension record).
    pub fn name(&mut self, n: u32, parent: u64, name: &Wtf8Buf) {
        if n == ROOT || self.slot(n).is_none() {
            return;
        }
        let (at, len, flags) = self.tree.push_name(name.as_bytes());
        self.pending.push((n, parent, at, len, flags));
    }

    /// Links every name to its folder and returns the tree.
    #[must_use]
    pub fn finish(mut self) -> Tree {
        let mut tree = std::mem::take(&mut self.tree);
        for (i, rec) in tree.recs.iter_mut().enumerate() {
            if !rec.used() {
                *rec = Rec::default();
            } else if rec.dir() || i == ROOT as usize {
                rec.set_size(0);
            }
        }
        tree.links.reserve(self.pending.len());
        let mut folders = Vec::new();
        for &(n, parent, at, len, flags) in &self.pending {
            let rec = tree.recs[n as usize];
            let parent = tree.parent_number(parent);
            if !rec.used() || parent == n {
                continue;
            }
            let id = num::index_u32(tree.links.len());
            tree.links.push(Link {
                rec: n,
                parent,
                name: at,
                len,
                flags,
            });
            if rec.first_link != NONE {
                tree.next_names.insert(id, rec.first_link);
            } else if rec.dir() {
                tree.folders += 1;
            } else {
                tree.files += 1;
            }
            tree.recs[n as usize].first_link = id;
            if rec.dir() && parent != NONE {
                folders.push((parent, id));
            }
        }
        tree.kids = Kids::from_pairs(folders);
        tree.recompute_totals();
        // Each name once; and a little room kept for what changes next, the rest given back.
        tree.compact();
        let links = tree.links.len();
        tree.links.shrink_to(links + links / 16);
        tree
    }
}
