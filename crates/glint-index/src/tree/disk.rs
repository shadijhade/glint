//! What the files of a volume take up on it. Most take up their size to the next cluster. The others are files that
//! are compressed or sparse, files whose data is in the cloud, and small ones whose data fits in their own record. Only
//! those are kept, and only once an app asks for sizes on disk, so a volume nobody asks about costs nothing.

use super::{FIRST_USER_RECORD, LINK_USED, Link, NONE, Rec, RecordState, Tree, UsageItem};
use crate::growth::RecordHasher;
use crate::num;
use rayon::prelude::*;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasherDefault;
use std::sync::atomic::{AtomicU64, Ordering};

/// How much of a file's record its header, dates and name usually take. A file no larger than the rest of it usually has
/// its data there.
const RECORD_HEAD: u32 = 384;

/// The attributes of files that can take up less than their size: sparse, a reparse point (files in the cloud, and those
/// that Windows compressed itself), compressed, offline, and read from the cloud when opened.
const IN_PART: u32 = 0x200 | 0x400 | 0x800 | 0x1000 | 0x0040_0000;

/// How many names one task of a pass over all of them takes.
const CHUNK: usize = 1 << 14;

/// What the files of one volume take up on it.
#[derive(Debug)]
pub struct Disk {
    /// The volume's cluster, in bytes.
    cluster: u64,
    /// How long a file's record is: no larger file has its data in it. 0 where files always have clusters, as on ReFS.
    record: u64,
    /// The largest file that usually has its data in its record.
    in_record: u64,
    /// What the files take up that don't take up the usual ([`Disk::usual`]), by record.
    others: HashMap<u32, u64, BuildHasherDefault<RecordHasher>>,
    /// The record to go on reading from. None once every file was read that can be one of them.
    next: Option<u32>,
}

/// Whether the file with this `state` may take up more or less soon, without another word of it in the volume's journal.
/// Windows gives a sparse file its clusters, and takes from a compressed one those it doesn't need, only when it writes
/// what changed to the volume.
#[must_use]
pub fn settles_later(state: &RecordState) -> bool {
    !state.dir && state.attrs & (0x200 | 0x800) != 0
}

impl Disk {
    fn new(cluster: u32, record_size: u32) -> Disk {
        Disk {
            cluster: u64::from(cluster.max(1)),
            record: u64::from(record_size),
            in_record: u64::from(record_size.saturating_sub(RECORD_HEAD)),
            others: HashMap::default(),
            next: Some(0),
        }
    }

    /// What a file of `size` bytes usually takes up.
    fn usual(&self, size: u64) -> u64 {
        if size <= self.in_record {
            // Its record has it, and nothing beside the table of files is taken up.
            0
        } else {
            size.next_multiple_of(self.cluster)
        }
    }

    /// Whether `rec` is a file that can take up something else than the usual, so what it takes up has to be read.
    fn is_open(&self, rec: &Rec) -> bool {
        rec.used() && !rec.dir() && rec.size() != 0 && (rec.attrs() & IN_PART != 0 || rec.size() <= self.record)
    }

    /// Keeps what the file `n` of `size` bytes takes up; None when that isn't known, which leaves it the usual.
    pub(super) fn put(&mut self, n: u32, size: u64, taken: Option<u64>) {
        match taken.filter(|&taken| taken != self.usual(size)) {
            Some(taken) => {
                self.others.insert(n, taken);
            }
            None => self.forget(n),
        }
    }

    /// Record `n` is no file any more.
    pub(super) fn forget(&mut self, n: u32) {
        self.others.remove(&n);
    }

    /// Bytes of memory it takes, an estimate.
    pub(super) fn memory(&self) -> usize {
        self.others.capacity() * 17
    }
}

/// The files that [`Tree::disk_to_read`] asks for.
#[derive(Debug, PartialEq, Eq)]
pub struct ToRead {
    /// Their records.
    pub files: Vec<u32>,
    /// The record to go on from, None when these are the last ones.
    next: Option<u32>,
}

impl ToRead {
    /// Where to go on once the first `read` of the files were read: at the next one, or after them. None when no more
    /// are left.
    #[must_use]
    pub fn after(&self, read: usize) -> Option<u32> {
        self.files.get(read).copied().or(self.next)
    }
}

/// What a folder takes up, and each folder right inside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    /// Everything below the folder. A file with several names there is counted once.
    pub total: u64,
    /// Everything below each folder right inside it, in the order of [`Tree::child_dirs`]. A file with names in two of them
    /// is counted in both.
    pub children: Vec<u64>,
}

/// A folder and those below it.
struct Below {
    /// Each folder's record, and the place in this list of the folder it is in. A folder comes after that one.
    folders: Vec<(u32, u32)>,
    /// The place of each.
    places: HashMap<u32, u32, BuildHasherDefault<RecordHasher>>,
    /// A bit for each record that is one of them: most names of a volume are passed over by it.
    bits: Vec<u64>,
}

impl Below {
    /// The place of the folder with record `n`, if it is one of them.
    fn place(&self, n: u32) -> Option<u32> {
        let has = self
            .bits
            .get(n as usize / 64)
            .is_some_and(|word| word & (1 << (n % 64)) != 0);
        if has { self.places.get(&n).copied() } else { None }
    }

    /// Adds each folder's sum to that of the folder it is in, up to the first.
    fn add_up(&self, sums: &mut [u64]) {
        for place in (1..self.folders.len()).rev() {
            let up = self.folders[place].1 as usize;
            sums[up] = sums[up].saturating_add(sums[place]);
        }
    }
}

/// A name of a file that has several.
struct Named {
    rec: u32,
    link: u32,
    /// The place of the folder that the name is in ([`Below`]).
    place: u32,
    taken: u64,
}

/// The sizes a disk usage map is made with.
pub(super) enum Sizing<'a> {
    /// The files' own, and the totals that the index keeps of them.
    Length,
    /// What files take up.
    OnDisk(OnDisk<'a>),
}

/// What the files and folders below a mapped folder take up.
pub(super) struct OnDisk<'a> {
    disk: &'a Disk,
    below: Below,
    /// The total of each folder, by place.
    totals: Vec<u64>,
    /// The names of files that are counted at another name.
    again: HashSet<u32, BuildHasherDefault<RecordHasher>>,
}

impl Sizing<'_> {
    /// The size of the folder with record `n`.
    pub(super) fn folder(&self, tree: &Tree, n: u32) -> u64 {
        match self {
            Sizing::Length => tree.recs[n as usize].size(),
            Sizing::OnDisk(sizes) => sizes.below.place(n).map_or(0, |place| sizes.totals[place as usize]),
        }
    }

    /// The size of the file that the name `id`, `link`, is of.
    pub(super) fn file(&self, tree: &Tree, id: u32, link: &Link) -> u64 {
        match self {
            Sizing::Length => tree.recs[link.rec as usize].size(),
            Sizing::OnDisk(sizes) if sizes.again.contains(&id) => 0,
            Sizing::OnDisk(sizes) => tree.taken(sizes.disk, link.rec),
        }
    }
}

impl Tree {
    /// Starts to keep what files take up on this volume, whose clusters and file records are so long. What the index
    /// holds already is read as [`Tree::disk_to_read`] asks for it.
    pub fn keep_disk(&mut self, cluster: u32, record_size: u32) {
        self.disk = Some(Disk::new(cluster, record_size));
    }

    /// Whether what files take up is kept ([`Tree::keep_disk`]), all read or not.
    #[must_use]
    pub fn keeps_disk(&self) -> bool {
        self.disk.is_some()
    }

    /// The next files, `most` at most, whose space on the volume has to be read. None when it isn't kept, or none are left.
    #[must_use]
    pub fn disk_to_read(&self, most: usize) -> Option<ToRead> {
        let disk = self.disk.as_ref()?;
        let from = disk.next?;
        let mut files = Vec::with_capacity(most);
        for (n, rec) in self.recs.iter().enumerate().skip(from as usize) {
            if files.len() == most {
                let next = Some(num::index_u32(n));
                return Some(ToRead { files, next });
            }
            if disk.is_open(rec) {
                files.push(num::index_u32(n));
            }
        }
        Some(ToRead { files, next: None })
    }

    /// Takes in what the files of `taken` take up, each with its record, which leaves those from `next` on to be read
    /// ([`ToRead::after`]).
    pub fn disk_read(&mut self, next: Option<u32>, taken: &[(u32, u64)]) {
        self.disk_seen(taken);
        if let Some(disk) = &mut self.disk {
            disk.next = next;
        }
    }

    /// Takes in what the files of `taken` take up now, each with its record.
    pub fn disk_seen(&mut self, taken: &[(u32, u64)]) {
        let Some(disk) = &mut self.disk else { return };
        for &(n, taken) in taken {
            if let Some(rec) = self.recs.get(n as usize).filter(|rec| rec.used() && !rec.dir()) {
                disk.put(n, rec.size(), Some(taken));
            }
        }
    }

    /// What is kept, once everything was read.
    fn whole_disk(&self) -> Option<&Disk> {
        self.disk.as_ref().filter(|disk| disk.next.is_none())
    }

    /// What the file with record `n` takes up.
    fn taken(&self, disk: &Disk, n: u32) -> u64 {
        let kept = disk.others.get(&n).copied();
        kept.unwrap_or_else(|| disk.usual(self.recs[n as usize].size()))
    }

    /// The folder `dir` and those below it.
    fn below(&self, dir: u32) -> Below {
        let mut below = Below {
            folders: vec![(dir, NONE)],
            places: HashMap::default(),
            bits: vec![0; self.recs.len().div_ceil(64)],
        };
        below.places.insert(dir, 0);
        below.bits[dir as usize / 64] |= 1 << (dir % 64);
        let mut at = 0;
        while let Some(&(folder, _)) = below.folders.get(at) {
            for &id in self.kids.of(folder) {
                let rec = self.links[id as usize].rec;
                // A folder met again is a cycle, which only corruption makes.
                if let Entry::Vacant(new) = below.places.entry(rec) {
                    new.insert(num::index_u32(below.folders.len()));
                    below.folders.push((rec, num::index_u32(at)));
                    below.bits[rec as usize / 64] |= 1 << (rec % 64);
                }
            }
            at += 1;
        }
        below
    }

    /// What the files right inside each of `below`'s folders take up, by place, without those that have several names,
    /// which come by themselves.
    fn taken_inside(&self, disk: &Disk, below: &Below) -> (Vec<u64>, Vec<Named>) {
        let sums: Vec<AtomicU64> = below.folders.iter().map(|_| AtomicU64::new(0)).collect();
        let named: Vec<Vec<Named>> = self
            .links
            .par_chunks(CHUNK)
            .enumerate()
            .map(|(chunk, links)| {
                let mut named = Vec::new();
                for (i, link) in links.iter().enumerate() {
                    if link.flags & LINK_USED == 0 || link.rec < FIRST_USER_RECORD {
                        continue;
                    }
                    let Some(place) = below.place(link.parent) else {
                        continue;
                    };
                    let rec = &self.recs[link.rec as usize];
                    let taken = if rec.dir() { 0 } else { self.taken(disk, link.rec) };
                    if taken == 0 {
                        continue;
                    }
                    let id = num::index_u32(chunk * CHUNK + i);
                    if rec.first_link == id && self.next_name(id) == NONE {
                        sums[place as usize].fetch_add(taken, Ordering::Relaxed);
                    } else {
                        named.push(Named {
                            rec: link.rec,
                            link: id,
                            place,
                            taken,
                        });
                    }
                }
                named
            })
            .collect();
        let sums = sums.into_iter().map(AtomicU64::into_inner).collect();
        (sums, named.into_iter().flatten().collect())
    }

    /// What folder `dir` takes up and each folder right inside it. None while that isn't known ([`Tree::keep_disk`]).
    #[must_use]
    pub fn on_disk(&self, dir: u32) -> Option<Taken> {
        let disk = self.whole_disk()?;
        let below = self.below(dir);
        let (mut sums, mut named) = self.taken_inside(disk, &below);
        below.add_up(&mut sums);
        // Which of the folders right inside `dir` each is below, by place: 0 for `dir` itself.
        let mut child = vec![0u32; below.folders.len()];
        for (place, &(_, up)) in below.folders.iter().enumerate().skip(1) {
            child[place] = if up == 0 {
                num::index_u32(place)
            } else {
                child[up as usize]
            };
        }
        named.sort_unstable_by_key(|name| (name.rec, child[name.place as usize]));
        named.dedup_by_key(|name| (name.rec, child[name.place as usize]));
        let mut last = NONE;
        for name in named {
            if name.rec != last {
                sums[0] = sums[0].saturating_add(name.taken);
                last = name.rec;
            }
            let child = child[name.place as usize] as usize;
            if child != 0 {
                sums[child] = sums[child].saturating_add(name.taken);
            }
        }
        let of = |&id: &u32| {
            let place = below.place(self.links[id as usize].rec);
            place.map_or(0, |place| sums[place as usize])
        };
        Some(Taken {
            total: sums[0],
            children: self.kids.of(dir).iter().map(of).collect(),
        })
    }

    /// [`Tree::usage`] by what files and folders take up. A file with several names below `dir` is at one of them, so
    /// that what a folder shows adds up. None while that isn't known ([`Tree::keep_disk`]).
    #[must_use]
    pub fn usage_on_disk(&self, dir: u32, depth: u32, max: usize) -> Option<(Vec<UsageItem>, bool)> {
        let disk = self.whole_disk()?;
        let below = self.below(dir);
        let (mut totals, mut named) = self.taken_inside(disk, &below);
        named.sort_unstable_by_key(|name| (name.rec, name.link));
        let mut again = HashSet::default();
        let mut last = NONE;
        for name in named {
            if name.rec == last {
                again.insert(name.link);
            } else {
                let sum = &mut totals[name.place as usize];
                *sum = sum.saturating_add(name.taken);
                last = name.rec;
            }
        }
        below.add_up(&mut totals);
        let sizes = OnDisk {
            disk,
            below,
            totals,
            again,
        };
        Some(self.usage_by(&Sizing::OnDisk(sizes), dir, depth, max))
    }
}
