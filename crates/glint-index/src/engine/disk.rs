//! Reading what the files of a drive take up on it, once an app has asked for that. The thread that follows the drive's
//! journal does it, a little at a time and only between changes: nothing else changes the index meanwhile, and a change
//! still shows at once.

use super::stop::disk_bit;
use super::{Engine, Slot, ms};
use crate::proto::SizesOnDisk;
use crate::tree::Tree;
use crate::volume::Volume;
use std::collections::HashMap;
use std::sync::PoisonError;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// How long one turn reads, before the thread looks for changes again.
const TURN: Duration = Duration::from_millis(50);

/// How many files one turn takes from the index to read.
const LOT: usize = 1 << 12;

/// How long after its last change a file is looked at again that may still take up more or less, as
/// [`settles_later`](crate::tree::settles_later) says. Windows writes most changes to the drive within seconds, and when
/// there are many, later.
const LOOKS: [Duration; 3] = [Duration::from_secs(3), Duration::from_secs(15), Duration::from_secs(60)];

/// How many files wait to be looked at again. What is more stays at what it took up when it changed.
const WAITING: usize = 1 << 17;

/// The files that changed and may still take up more or less, as [`settles_later`](crate::tree::settles_later) says. They
/// are kept before an app asks what the drive's files take up as well, which is then read of files that changed a moment
/// ago too.
#[derive(Debug, Default)]
pub(super) struct Unsettled {
    /// When each changed last, and how often it was looked at since.
    files: HashMap<u32, (Instant, usize)>,
}

impl Unsettled {
    /// The files with these records changed `at` that time.
    pub(super) fn changed(&mut self, records: &[u32], at: Instant) {
        for &n in records {
            if self.files.len() < WAITING || self.files.contains_key(&n) {
                self.files.insert(n, (at, 0));
            }
        }
    }

    /// How long after `now` the next of them is to be looked at. None when there are none.
    pub(super) fn next_due(&self, now: Instant) -> Option<Duration> {
        let due = |&(changed, looks): &(Instant, usize)| (changed + LOOKS[looks]).saturating_duration_since(now);
        self.files.values().map(due).min()
    }

    /// Those to look at `now`, `most` at most. Each comes again until it was looked at as often as `LOOKS` has it.
    pub(super) fn due(&mut self, now: Instant, most: usize) -> Vec<u32> {
        let due: Vec<u32> = self
            .files
            .iter()
            .filter(|(_, (changed, looks))| *changed + LOOKS[*looks] <= now)
            .map(|(&n, _)| n)
            .take(most)
            .collect();
        for n in &due {
            if let Some((_, looks)) = self.files.get_mut(n) {
                *looks += 1;
                if *looks == LOOKS.len() {
                    self.files.remove(n);
                }
            }
        }
        if self.files.is_empty() {
            self.files = HashMap::new();
        }
        due
    }
}

impl Engine {
    /// Has what the drive's files take up read, unless an app has asked for that before.
    pub(super) fn want_disk(&self, slot: &Slot) {
        if !slot.disk_wanted.swap(true, Ordering::Relaxed) {
            self.stop.poke(disk_bit(slot.letter));
        }
    }

    /// What folder `dir` of the drive's `tree` takes up, for an app that asks.
    pub(super) fn sizes_on_disk(&self, slot: &Slot, tree: &Tree, dir: u32) -> SizesOnDisk {
        if let Some(taken) = tree.on_disk(dir) {
            return SizesOnDisk::Known {
                total: taken.total,
                sizes: taken.children,
            };
        }
        self.want_disk(slot);
        SizesOnDisk::Reading
    }

    /// Reads some more of what the drive's files take up, when an app has asked for it. True while there is more to read.
    /// `began` keeps when the first of it was read.
    pub(super) fn read_disk(&self, slot: &Slot, volume: &Volume, began: &mut Option<Instant>) -> bool {
        if !slot.disk_wanted.load(Ordering::Relaxed) {
            return false;
        }
        // A file that can't be read, such as one that is gone already, stays at what such a file usually takes up.
        let read = |n| volume.record_state(n).ok().flatten()?.on_disk;
        let more = slot.read_disk(|| volume.units(), read, TURN);
        if more {
            began.get_or_insert_with(Instant::now);
        } else if let Some(began) = began.take() {
            self.log.line(&format!(
                "{}: read what its files take up in {:.0} ms",
                slot.letter,
                ms(began)
            ));
        }
        more
    }

    /// Looks again at the files of `unsettled` whose time has come, once an app has asked what the drive's files take up.
    pub(super) fn look_again(slot: &Slot, volume: &Volume, unsettled: &mut Unsettled) {
        let read = |n| volume.record_state(n).ok().flatten()?.on_disk;
        slot.look_again(read, unsettled, Instant::now());
    }
}

impl Slot {
    /// Takes in what the files of `unsettled` take up `now` whose time has come, which `read` says by their records.
    pub(super) fn look_again(&self, read: impl Fn(u32) -> Option<u64>, unsettled: &mut Unsettled, now: Instant) {
        let due = unsettled.due(now, LOT);
        if due.is_empty() || !self.tree.read().unwrap_or_else(PoisonError::into_inner).keeps_disk() {
            return;
        }
        let taken: Vec<(u32, u64)> = due.into_iter().filter_map(|n| Some((n, read(n)?))).collect();
        let mut tree = self.tree.write().unwrap_or_else(PoisonError::into_inner);
        tree.disk_seen(&taken);
    }

    /// Reads what some more files take up, for as long as `turn` or until none are left. True while there are more. `units`
    /// has the volume's cluster and file record, and `read` what the file of a record takes up.
    pub(super) fn read_disk(
        &self,
        units: impl FnOnce() -> (u32, u32),
        read: impl Fn(u32) -> Option<u64>,
        turn: Duration,
    ) -> bool {
        let started = Instant::now();
        let keeps = self.tree.read().unwrap_or_else(PoisonError::into_inner).keeps_disk();
        if !keeps {
            let (cluster, record) = units();
            let mut tree = self.tree.write().unwrap_or_else(PoisonError::into_inner);
            tree.keep_disk(cluster, record);
        }
        let asked = self
            .tree
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .disk_to_read(LOT);
        let Some(asked) = asked else {
            return false;
        };
        let mut taken = Vec::new();
        let mut done = 0;
        for &n in &asked.files {
            if done > 0 && started.elapsed() >= turn {
                break;
            }
            taken.extend(read(n).map(|size| (n, size)));
            done += 1;
        }
        let next = asked.after(done);
        let mut tree = self.tree.write().unwrap_or_else(PoisonError::into_inner);
        tree.disk_read(next, &taken);
        next.is_some()
    }
}
