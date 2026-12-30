//! Paths of records, listing a folder, counting below it, and the disk usage of a folder.

use super::disk::Sizing;
use super::{
    FILE_ATTRIBUTE_REPARSE_POINT, FIRST_USER_RECORD, LINK_USED, Link, MAX_DEPTH, NONE, ROOT, Rec, Tree, UsageItem,
};
use crate::growth::RecordHasher;
use crate::{num, wtf8};
use glint_query::fold_lower;
use rayon::prelude::*;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::hash::BuildHasherDefault;

/// The names in a path below a drive's root, whichever slashes are between them.
fn parts(relative: &[u8]) -> impl DoubleEndedIterator<Item = &[u8]> {
    relative
        .split(|&b| b == b'\\' || b == b'/')
        .filter(|part| !part.is_empty())
}

impl Tree {
    /// Path of folder `dir` below the root in WTF-8 (empty for the root), if it hangs off the root.
    pub fn dir_path<'c, S: std::hash::BuildHasher>(
        &self,
        dir: u32,
        cache: &'c mut HashMap<u32, Vec<u8>, S>,
    ) -> Option<&'c [u8]> {
        if !cache.contains_key(&dir) {
            let mut chain = Vec::new();
            let mut at = dir;
            let mut path = loop {
                if let Some(path) = cache.get(&at) {
                    break path.clone();
                }
                if at == ROOT {
                    break Vec::new();
                }
                let rec = self.recs.get(at as usize)?;
                if !rec.used() || rec.first_link == NONE || chain.len() >= MAX_DEPTH {
                    return None;
                }
                chain.push(rec.first_link);
                at = self.links[rec.first_link as usize].parent;
            };
            for &id in chain.iter().rev() {
                if !path.is_empty() {
                    path.push(b'\\');
                }
                path.extend_from_slice(self.name_bytes(id));
                cache.insert(self.links[id as usize].rec, path.clone());
            }
            cache.entry(dir).or_insert(path);
        }
        cache.get(&dir).map(Vec::as_slice)
    }

    /// Path of a name below the root in WTF-8, e.g. `Users\me\notes.txt`.
    pub fn path<S: std::hash::BuildHasher>(&self, id: u32, cache: &mut HashMap<u32, Vec<u8>, S>) -> Option<Vec<u8>> {
        let link = self.links[id as usize];
        let dir = self.dir_path(link.parent, cache)?;
        let mut path = Vec::with_capacity(dir.len() + 1 + link.len as usize);
        path.extend_from_slice(dir);
        if !path.is_empty() {
            path.push(b'\\');
        }
        path.extend_from_slice(self.name_bytes(id));
        Some(path)
    }

    /// Writes `drive` + the path of `id` into `buf` in WTF-8 (reusing its allocation). Returns `false` if
    /// unreachable.
    pub fn write_path_into<S: std::hash::BuildHasher>(
        &self,
        id: u32,
        drive: &str,
        cache: &mut HashMap<u32, Vec<u8>, S>,
        buf: &mut Vec<u8>,
    ) -> bool {
        let link = self.links[id as usize];
        let Some(dir) = self.dir_path(link.parent, cache) else {
            return false;
        };
        buf.clear();
        buf.reserve(drive.len() + dir.len() + 1 + link.len as usize);
        buf.extend_from_slice(drive.as_bytes());
        buf.extend_from_slice(dir);
        if !dir.is_empty() {
            buf.push(b'\\');
        }
        buf.extend_from_slice(self.name_bytes(id));
        true
    }

    fn name_is(&self, id: u32, lower: &str, folded: &str) -> bool {
        match self.folded(id) {
            // Names a search takes as alike (İ and i) can be two folders, so the names themselves decide.
            Some(copy) => copy == folded.as_bytes() && self.name(id).to_lowercase() == lower,
            None => self.name_bytes(id).eq_ignore_ascii_case(lower.as_bytes()),
        }
    }

    /// The folder at `relative` (below the root, any case, `\` or `/`), if the index has it.
    #[must_use]
    pub fn resolve(&self, relative: &str) -> Option<u32> {
        self.resolve_wtf8(relative.as_bytes())
    }

    /// The folder at `relative`, in WTF-8, as `resolve` finds it. A folder whose name is exactly the part given
    /// comes before one that matches only in another case or as text, where each unpaired surrogate is U+FFFD.
    #[must_use]
    pub fn resolve_wtf8(&self, relative: &[u8]) -> Option<u32> {
        parts(relative).try_fold(ROOT, |dir, part| self.folder_in(dir, part))
    }

    /// The folder right inside `dir` that is named `part`, as `named` finds it.
    fn folder_in(&self, dir: u32, part: &[u8]) -> Option<u32> {
        let id = self.named(self.kids.of(dir), part)?;
        Some(self.links[id as usize].rec)
    }

    /// The one of the names `ids` that is `part`, in WTF-8: exactly, or else in another case or as text.
    fn named(&self, ids: &[u32], part: &[u8]) -> Option<u32> {
        let exactly = ids.iter().find(|&&id| self.name_bytes(id) == part);
        let found = exactly.or_else(|| {
            let lower = wtf8::lossy(part).to_lowercase();
            let folded = fold_lower(&lower);
            ids.iter().find(|&&id| self.name_is(id, &lower, &folded))
        });
        found.copied()
    }

    /// Whether the file at `relative`, in WTF-8, is there. None when it isn't in the index and a folder on the way is a
    /// link, as what that leads to is elsewhere.
    #[must_use]
    pub fn has_file(&self, relative: &[u8]) -> Option<bool> {
        let mut folders = parts(relative);
        let Some(name) = folders.next_back() else {
            return Some(false);
        };
        let mut dir = ROOT;
        for part in folders {
            match self.folder_in(dir, part) {
                Some(next) => dir = next,
                None => return self.absent_from(dir),
            }
        }
        match self.named(&self.list(dir), name) {
            Some(id) => Some(!self.recs[self.links[id as usize].rec as usize].dir()),
            None => self.absent_from(dir),
        }
    }

    /// What it means that something isn't in the folder `dir`: it isn't there, or `dir` is a link and it may be.
    fn absent_from(&self, dir: u32) -> Option<bool> {
        let is_link = |rec: &Rec| rec.attrs() & FILE_ATTRIBUTE_REPARSE_POINT != 0;
        (!self.rec(dir).is_some_and(is_link)).then_some(false)
    }

    /// The folders right inside `dir`, with the total size of each.
    #[must_use]
    pub fn child_dirs(&self, dir: u32) -> Vec<(String, u64)> {
        self.kids
            .of(dir)
            .iter()
            .map(|&id| {
                (
                    self.name(id).into_owned(),
                    self.recs[self.links[id as usize].rec as usize].size(),
                )
            })
            .collect()
    }

    /// Number of direct user-file links inside `dir`, computed in O(child folders) from `desc_counts`.
    fn direct_file_count(&self, dir: u32) -> u64 {
        let total = self.count_below(dir).0;
        if total == 0 {
            return 0;
        }
        let in_kids: u64 = self
            .kids
            .of(dir)
            .iter()
            .map(|&id| self.count_below(self.links[id as usize].rec).0)
            .sum();
        total.saturating_sub(in_kids)
    }

    /// Every name right inside folder `dir`, files and folders, empty ones too, as a listing of the
    /// folder shows them (NTFS's own records left out): for a folder Windows keeps a user out of.
    #[must_use]
    pub fn list(&self, dir: u32) -> Vec<u32> {
        const CHUNK: usize = 1 << 14;
        let folders = self.kids.of(dir);
        // The counts only size the list. Like the totals they can be off until the next recount, for example
        // when a batch reuses a record, so they never decide whether to look for files.
        let mut out: Vec<u32> = Vec::with_capacity(folders.len() + num::usize_from_u64(self.direct_file_count(dir)));
        out.extend(
            folders
                .iter()
                .copied()
                .filter(|&id| self.links[id as usize].rec >= FIRST_USER_RECORD),
        );
        // Files aren't listed per folder, to keep the index compact. One parallel pass finds them.
        let files: Vec<Vec<u32>> = self
            .links
            .par_chunks(CHUNK)
            .enumerate()
            .map(|(chunk, links)| {
                let inside = |link: &Link| {
                    link.flags & LINK_USED != 0
                        && link.parent == dir
                        && link.rec >= FIRST_USER_RECORD
                        && !self.recs[link.rec as usize].dir()
                };
                links
                    .iter()
                    .enumerate()
                    .filter(|(_, link)| inside(link))
                    .map(|(i, _)| num::index_u32(chunk * CHUNK + i))
                    .collect()
            })
            .collect();
        for batch in files {
            out.extend(batch);
        }
        out
    }

    /// How many files and folders are below folder `dir`, all the way down, as a walk of it counts them: a
    /// file with names in more than one place below it once for each, and NTFS's own records left out.
    /// Maintained incrementally in `desc_counts`, so this is an O(1) lookup.
    #[must_use]
    pub fn count_below(&self, dir: u32) -> (u64, u64) {
        self.desc_counts
            .get(&dir)
            .map_or((0, 0), |&(files, folders)| (u64::from(files), u64::from(folders)))
    }

    /// A disk-usage map of folder `dir`: the files and folders in it and in its folders, down to
    /// `depth` levels, without empty ones. Only the `max` biggest are kept, with the folders they're
    /// in; the rest still count in their folders' sizes, and the second value says whether any were
    /// left out. The first item is `dir` itself; then each folder's items follow together, biggest
    /// first, and every folder comes before what's in it.
    #[must_use]
    pub fn usage(&self, dir: u32, depth: u32, max: usize) -> (Vec<UsageItem>, bool) {
        self.usage_by(&Sizing::Length, dir, depth, max)
    }

    /// [`Tree::usage`] made with `sizes`.
    pub(super) fn usage_by(&self, sizes: &Sizing<'_>, dir: u32, depth: u32, max: usize) -> (Vec<UsageItem>, bool) {
        if !self.rec(dir).is_some_and(|r| r.used() && r.dir()) {
            return (Vec::new(), false);
        }
        let total = sizes.folder(self, dir);
        let mut items = vec![UsageItem {
            link: NONE,
            parent: NONE,
            size: total,
            dir: true,
        }];
        if max == 0 {
            return (items, total != 0);
        }
        let mut walk = self.usage_folders(sizes, dir, (depth, max), &mut items);
        walk.left_out |= self.usage_files(sizes, &walk, &mut items);
        let limited = walk.left_out || items.len() - 1 > max;
        let keep = biggest_items(&items, max);
        (self.usage_by_folder(&items, &keep), limited)
    }

    /// Adds the folders of `usage` to `items`, biggest first, from the folder lists. Once `max` items are
    /// known, anything smaller than the smallest of the biggest `max` so far (`floor`) can't make the map,
    /// and neither can anything inside it: neither is looked at, so deep maps cost little more than
    /// shallow ones.
    fn usage_folders(
        &self,
        sizes: &Sizing<'_>,
        dir: u32,
        (depth, max): (u32, usize),
        items: &mut Vec<UsageItem>,
    ) -> UsageWalk {
        let mut biggest: BinaryHeap<Reverse<u64>> = BinaryHeap::with_capacity(max + 1);
        let mut walk = UsageWalk {
            open: HashMap::default(),
            floor: 0,
            left_out: false,
        };
        let mut frontier = BinaryHeap::from([(sizes.folder(self, dir), dir, 0u32, 0u32)]);
        while let Some((size, folder, at, level)) = frontier.pop() {
            if size < walk.floor {
                walk.left_out = true;
                continue;
            }
            // A folder seen twice is a cycle, which only corruption makes.
            if walk.open.insert(folder, at).is_some() {
                continue;
            }
            for &id in self.kids.of(folder) {
                let rec = self.links[id as usize].rec;
                let size = sizes.folder(self, rec);
                if size == 0 {
                    continue;
                }
                if size < walk.floor {
                    walk.left_out = true;
                    continue;
                }
                items.push(UsageItem {
                    link: id,
                    parent: at,
                    size,
                    dir: true,
                });
                biggest.push(Reverse(size));
                if biggest.len() > max {
                    biggest.pop();
                }
                if biggest.len() == max {
                    walk.floor = biggest.peek().map_or(0, |s| s.0);
                }
                if level + 1 < depth {
                    frontier.push((size, rec, num::index_u32(items.len() - 1), level + 1));
                }
            }
        }
        walk
    }

    /// Adds the files in the folders `walk` opened to `items`, and says whether any were left out for being
    /// smaller than `walk.floor`. Files aren't listed by folder: one pass over every name finds them (never
    /// skipped on the counts, which can be off until the next recount).
    fn usage_files(&self, sizes: &Sizing<'_>, walk: &UsageWalk, items: &mut Vec<UsageItem>) -> bool {
        const CHUNK: usize = 1 << 14;
        let mut wanted = vec![0u64; self.recs.len().div_ceil(64)];
        for &folder in walk.open.keys() {
            wanted[folder as usize / 64] |= 1 << (folder % 64);
        }
        let files: Vec<(Vec<(u32, u64)>, bool)> = self
            .links
            .par_chunks(CHUNK)
            .enumerate()
            .map(|(chunk, links)| {
                let (mut found, mut smaller) = (Vec::new(), false);
                for (i, link) in links.iter().enumerate() {
                    let parent = link.parent as usize;
                    if link.flags & LINK_USED == 0
                        || parent >= self.recs.len()
                        || wanted[parent / 64] & (1 << (parent % 64)) == 0
                    {
                        continue;
                    }
                    if link.rec < FIRST_USER_RECORD || self.recs[link.rec as usize].dir() {
                        continue;
                    }
                    let id = num::index_u32(chunk * CHUNK + i);
                    let size = sizes.file(self, id, link);
                    if size == 0 {
                        continue;
                    }
                    if size < walk.floor {
                        smaller = true;
                    } else {
                        found.push((id, size));
                    }
                }
                (found, smaller)
            })
            .collect();
        let mut left_out = false;
        for (found, smaller) in files {
            left_out |= smaller;
            for (id, size) in found {
                items.push(UsageItem {
                    link: id,
                    parent: walk.open[&self.links[id as usize].parent],
                    size,
                    dir: false,
                });
            }
        }
        left_out
    }

    /// Each folder's kept items together, biggest first (then by name), breadth first.
    fn usage_by_folder(&self, items: &[UsageItem], keep: &[bool]) -> Vec<UsageItem> {
        let mut start = vec![0u32; items.len() + 1];
        for (i, item) in items.iter().enumerate().skip(1) {
            if keep[i] {
                start[item.parent as usize + 1] += 1;
            }
        }
        for i in 0..items.len() {
            start[i + 1] += start[i];
        }
        let mut fill = start.clone();
        let mut inside = vec![0u32; start[items.len()] as usize];
        for (i, item) in items.iter().enumerate().skip(1) {
            if keep[i] {
                let slot = &mut fill[item.parent as usize];
                inside[*slot as usize] = num::index_u32(i);
                *slot += 1;
            }
        }
        let mut map = Vec::with_capacity(inside.len() + 1);
        map.push(items[0]);
        let mut queue = vec![0u32];
        let mut at = 0;
        while at < queue.len() {
            let folder = queue[at] as usize;
            let range = &mut inside[start[folder] as usize..start[folder + 1] as usize];
            range.sort_unstable_by(|&a, &b| {
                let (a, b) = (&items[a as usize], &items[b as usize]);
                b.size
                    .cmp(&a.size)
                    .then_with(|| self.name_bytes(a.link).cmp(self.name_bytes(b.link)))
            });
            for &i in range.iter() {
                map.push(UsageItem {
                    parent: num::index_u32(at),
                    ..items[i as usize]
                });
                queue.push(i);
            }
            at += 1;
        }
        map
    }
}

/// The folders a disk-usage map opens, and what it leaves out.
struct UsageWalk {
    /// Every folder whose files are wanted, with its place in the map's items.
    open: HashMap<u32, u32, BuildHasherDefault<RecordHasher>>,
    /// Anything smaller can't make the map.
    floor: u64,
    left_out: bool,
}

/// Which of a disk-usage map's `items` stay: the biggest `max`, and the folders they're in (a folder is
/// never smaller than its items, but sizes can tie).
fn biggest_items(items: &[UsageItem], max: usize) -> Vec<bool> {
    let mut keep = vec![true; items.len()];
    if items.len() - 1 > max {
        let mut order: Vec<u32> = (1..num::index_u32(items.len())).collect();
        order.select_nth_unstable_by(max, |&a, &b| {
            items[b as usize].size.cmp(&items[a as usize].size).then(a.cmp(&b))
        });
        keep.fill(false);
        keep[0] = true;
        for &i in &order[..max] {
            keep[i as usize] = true;
        }
        for &i in &order[..max] {
            let mut up = items[i as usize].parent;
            while up != NONE && !keep[up as usize] {
                keep[up as usize] = true;
                up = items[up as usize].parent;
            }
        }
    }
    keep
}
