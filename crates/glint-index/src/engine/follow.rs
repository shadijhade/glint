//! Builds a drive's index from its snapshot or by reading the disk, and keeps it current from the change
//! journal. Covers the replay, periodic snapshots, and restarts after a failure.

use super::disk::Unsettled;
use super::marks::{encode_marks, put_marks, remove_stale_tags, write_marks};
use super::watch::{Idle, Watch};
use super::{Engine, RETRY_AFTER_PANIC, Slot, UNREADABLE_EVERY, local_day, ms, now_ms};
use crate::filetime;
use crate::growth::Growth;
use crate::history::{self, Paths};
use crate::proto::{VolumeSource, VolumeState, VolumeStatus};
use crate::snapshot::{self, Meta};
use crate::tree::{self, ROOT, Rec, Tree};
use crate::usn;
use crate::volume::{Journal, JournalError, Volume};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How often a journal is polled when it can't be waited on, because its watcher failed or couldn't start.
const POLL: Duration = Duration::from_millis(250);

/// How long changes gather before they are read, after the journal reports news and between small batches.
/// A burst then arrives as a few batches, not thousands.
const SETTLE: Duration = Duration::from_millis(5);

/// Batches smaller than this wait `SETTLE` for the next one.
const SMALL_BATCH: usize = 64;

/// How many bytes of journal one batch reads at most, so a backlog is applied in pieces of bounded memory.
const BATCH_BYTES: usize = 4 << 20;

/// How many records one batch touches at most: each keeps its state until the batch is applied.
const BATCH_RECORDS: usize = 1 << 14;

/// The longest an idle drive sleeps, so a day change or a replaced journal is noticed even when the journal
/// itself reports nothing.
const IDLE_CHECK: Duration = Duration::from_mins(5);

/// Changes this recent are read again after a scan, because the MFT on disk can lag behind the journal.
const SCAN_REPLAY: Duration = Duration::from_secs(120);

const SAVE_EVERY: Duration = Duration::from_mins(30);

const RECOUNT_EVERY: Duration = Duration::from_hours(1);

/// How long the hourly recount and compaction can be deferred while requests are active.
const MAX_RECOUNT_DEFER: Duration = Duration::from_mins(5);

const RETRY_AFTER: Duration = Duration::from_secs(30);

/// A failed step of `Engine::follow` that did not stop it.
pub(super) fn retry(what: &str, e: &io::Error) -> Restart {
    Restart::Retry(format!("{what}: {e}"))
}

/// Why a snapshot that `meta` describes can't be used on the drive with serial number `serial` and `journal`, and
/// whether its growth record still can. None when the snapshot can be used.
pub(super) fn set_aside(meta: &Meta, serial: u64, journal: &Journal) -> Option<(&'static str, bool)> {
    if meta.volume_serial != serial {
        return Some(("the snapshot is of another drive", false));
    }
    // Read again, the disk gives back each name an older service saved with U+FFFD.
    if meta.lossy_names {
        return Some(("the snapshot is from before names were kept as they are", true));
    }
    if meta.journal_id != journal.id || meta.next_usn < journal.first_usn || meta.next_usn > journal.next_usn {
        return Some(("the journal no longer reaches back to the snapshot", true));
    }
    None
}

/// Where the journal replay starts, and where the index came from.
struct Start {
    cursor: i64,
    /// Only changes since this FILETIME are reread, because the index was just read from the disk.
    since: Option<i64>,
    source: VolumeSource,
}

/// State `Engine::keep_current` carries between rounds.
struct Upkeep {
    /// The journal position the index is current to.
    cursor: i64,
    /// The position before a skipped page: a save must not pass it, so a restart reads again what the
    /// skip left out.
    skipped: Option<i64>,
    /// Changes since the last snapshot.
    dirty: bool,
    /// Changes since the folder totals were last counted.
    recount_needed: bool,
    saved_at: Instant,
    counted_at: Instant,
    today: i64,
    /// When reading what the files take up began, while that goes on (disk.rs).
    disk_began: Option<Instant>,
    /// The files whose space on the drive is to be looked at again (disk.rs).
    unsettled: Unsettled,
}

impl Upkeep {
    /// Where the snapshot may be saved.
    fn save_at(&self) -> i64 {
        save_at(self.cursor, self.skipped)
    }

    /// Time until the snapshot or the recount is due, whichever is first.
    fn next_due(&self) -> Duration {
        let mut due = IDLE_CHECK;
        if self.recount_needed {
            let remaining = RECOUNT_EVERY.saturating_sub(self.counted_at.elapsed());
            due = due.min(if remaining.is_zero() {
                Duration::from_secs(2)
            } else {
                remaining
            });
        }
        if self.dirty {
            due = due.min(SAVE_EVERY.saturating_sub(self.saved_at.elapsed()));
        }
        if let Some(look) = self.unsettled.next_due(Instant::now()) {
            due = due.min(look);
        }
        due
    }
}

/// What reading one journal page did.
#[derive(Default)]
struct Applied {
    /// How many journal records the page held.
    records: usize,
    /// The cursor before a page the read couldn't move past, which was skipped to the journal's end.
    skipped: Option<i64>,
    /// The files that changed and may take up more or less soon ([`tree::settles_later`]).
    unsettled: Vec<u32>,
}

/// Where a save may go: the cursor, or before a skipped page, so a restart reads again what the skip left
/// out.
fn save_at(cursor: i64, skipped: Option<i64>) -> i64 {
    skipped.unwrap_or(cursor)
}

/// A journal's pages as `Engine::apply` reads them, so a test can give them.
trait Pages {
    /// The journal's id.
    fn id(&self) -> u64;
    /// Reads records from `start` into `buf`, returning how many bytes they fill.
    ///
    /// # Errors
    ///
    /// `Lost` when the records at `start` are gone, and `Io` for any other error from reading them.
    fn read(&self, start: i64, buf: &mut [u8]) -> Result<usize, JournalError>;
    /// The journal's position now.
    ///
    /// # Errors
    ///
    /// Any error from asking the volume for its journal.
    fn now(&self) -> io::Result<Option<Journal>>;
}

/// The volume's journal, `id`.
struct VolumePages<'a> {
    volume: &'a Volume,
    id: u64,
}

/// What one batch of journal pages reads from, and into.
struct Taking<'a> {
    /// The journal position it starts at, moved past the pages once the tree has them.
    cursor: &'a mut i64,
    /// Changes before this FILETIME are left out, right after a scan.
    since: Option<i64>,
    /// The buffer a page is read into.
    page: &'a mut [u8],
}

/// What reading a batch of journal pages gathered, before their states are read.
struct Gathered {
    /// How many journal records the pages held.
    records: usize,
    /// How many couldn't be read from the journal, and were skipped.
    lost: usize,
    /// Each touched record once, in the order first named.
    touched: Vec<u32>,
    /// Where the cursor goes, unless a page didn't move on.
    next: i64,
    /// The start of the page that didn't move on, if there was one: the cursor stays there.
    stuck: Option<i64>,
    /// Why reading stopped early: what was read before it is still applied.
    failure: Option<Restart>,
}

impl Pages for VolumePages<'_> {
    fn id(&self) -> u64 {
        self.id
    }

    fn read(&self, start: i64, buf: &mut [u8]) -> Result<usize, JournalError> {
        self.volume.read_journal(start, self.id, buf)
    }

    fn now(&self) -> io::Result<Option<Journal>> {
        self.volume.journal()
    }
}

#[derive(Debug)]
pub(super) enum Restart {
    /// The journal can't bring the index up to date. Read the MFT again now.
    Rescan(String),
    /// Something failed, such as the drive going away or a read error. Try again later.
    Retry(String),
    /// A panic, which can leave the index damaged. Drop it and try again after a longer wait.
    Panicked,
}

impl Engine {
    pub(super) fn worker(&self, slot: &Slot) {
        self.keep_following(slot, RETRY_AFTER_PANIC, |rescan| {
            self.with_volume(slot, |volume| self.follow(slot, volume, rescan))
        });
    }

    /// Calls `follow` until the service stops, again after each failure. The argument tells `follow` whether to
    /// read the drive instead of loading its snapshot.
    pub(super) fn keep_following(
        &self,
        slot: &Slot,
        after_panic: Duration,
        mut follow: impl FnMut(bool) -> Result<(), Restart>,
    ) {
        let mut rescan = false;
        let mut last_rescan: Option<Instant> = None;
        let mut panicked = false;
        while !self.stop.is_set() {
            let followed = self
                .log
                .catch(&format!("indexing {}:", slot.letter), || follow(rescan))
                .unwrap_or(Err(Restart::Panicked));
            let (why, wait) = match followed {
                Ok(()) => return,
                Err(Restart::Rescan(why)) => {
                    self.log.line(&format!("{}: {why}; reading the MFT again", slot.letter));
                    slot.ready.store(false, Ordering::SeqCst);
                    // A journal that keeps failing must not cause back-to-back full reads of the disk.
                    if last_rescan.is_some_and(|at| at.elapsed() < Duration::from_secs(60))
                        && self.stop.sleep(RETRY_AFTER)
                    {
                        return;
                    }
                    (rescan, last_rescan) = (true, Some(Instant::now()));
                    continue;
                }
                Err(Restart::Retry(why)) => (why, RETRY_AFTER),
                Err(Restart::Panicked) => {
                    // Try the snapshot first, because reading the drive again loses the growth record.
                    (rescan, panicked) = (panicked, true);
                    ("the index panicked (see service.log)".to_string(), after_panic)
                }
            };
            self.log
                .line(&format!("{}: {why}; trying again in {}s", slot.letter, wait.as_secs()));
            slot.ready.store(false, Ordering::SeqCst);
            {
                // The growth record is saved state that a retry can still use, so it outlives the failed index.
                let mut tree = slot.tree.write().unwrap_or_else(PoisonError::into_inner);
                let growth = std::mem::take(&mut tree.growth);
                *tree = Tree::default();
                tree.growth = growth;
            }
            {
                let mut status = slot.status.lock().unwrap_or_else(PoisonError::into_inner);
                status.state = VolumeState::Error;
                status.error = Some(why);
            }
            if self.stop.sleep(wait) {
                return;
            }
        }
    }

    /// Builds the drive's index and keeps it current until it [`must_end`](Self::must_end).
    ///
    /// # Errors
    ///
    /// `Retry` when the change journal or the disk can't be read; `Rescan` when the journal no longer reaches back far
    /// enough to bring the index up to date.
    fn follow(&self, slot: &Slot, volume: &Volume, rescan: bool) -> Result<(), Restart> {
        let journal = self.open_journal(volume, slot.letter)?;
        let path = self.snapshot_path(volume, slot.letter);
        self.load_history(slot, &path.with_extension("hist"));
        let started = Instant::now();
        let Some(Start {
            mut cursor,
            since,
            source,
        }) = self.build_index(slot, volume, &journal, &path, rescan, started)?
        else {
            return Ok(());
        };

        let mut page = vec![0u8; 1 << 20];
        // The index is current to the snapshot's cursor, or, after a disk read, to the journal's end.
        let stands_at = if source == VolumeSource::Snapshot {
            cursor
        } else {
            journal.next_usn
        };
        self.catch_up_history(volume, slot, &journal, stands_at, &mut page)?;
        let Some(replayed) = self.replay_journal(slot, volume, &journal, &mut cursor, since, &mut page)? else {
            return Ok(());
        };
        self.mark_ready(slot, source, ms(started));

        let marked = Self::mark_day(slot);
        if source == VolumeSource::Scan {
            // A skipped page leaves the index ahead of what was read, so the snapshot keeps the
            // cursor before it and a restart reads the skipped changes again.
            self.save_after_scan(slot, volume, &journal, &path, cursor, &replayed);
        }
        // A snapshot that needed journal catch-up is saved again soon.
        let mut unsettled = Unsettled::default();
        unsettled.changed(&replayed.unsettled, Instant::now());
        let upkeep = Upkeep {
            cursor,
            skipped: replayed.skipped,
            dirty: source == VolumeSource::Snapshot && (replayed.records > 0 || marked),
            recount_needed: source == VolumeSource::Snapshot && replayed.records > 0,
            saved_at: Instant::now(),
            counted_at: Instant::now(),
            today: local_day(now_ms()),
            disk_began: None,
            unsettled,
        };
        self.keep_current(slot, volume, &journal, &path, upkeep, &mut page)
    }

    /// The drive's change journal, created if it was off.
    ///
    /// # Errors
    ///
    /// `Retry` when the journal can't be read or turned on, or is still missing after it was turned on.
    fn open_journal(&self, volume: &Volume, letter: char) -> Result<Journal, Restart> {
        let read = || volume.journal().map_err(|e| retry("can't read the change journal", &e));
        if let Some(journal) = read()? {
            return Ok(journal);
        }
        volume
            .create_journal()
            .map_err(|e| retry("can't turn the change journal on", &e))?;
        self.log.line(&format!("{letter}: turned the change journal on"));
        read()?.ok_or_else(|| Restart::Retry("no change journal".into()))
    }

    /// The drive's snapshot path, moving an older snapshot named by serial alone there.
    fn snapshot_path(&self, volume: &Volume, letter: char) -> PathBuf {
        // The name has serial and letter, because a cloned disk next to its original has the same serial and journal.
        let path = self.data.join(format!("{:016X}-{letter}.idx", volume.serial));
        let legacy = self.data.join(format!("{:016X}.idx", volume.serial));
        if !path.exists()
            && legacy.exists()
            && let Err(e) = fs::rename(&legacy, &path)
        {
            self.log.line(&format!(
                "{letter}: couldn't move the old snapshot to {}: {e}",
                path.display()
            ));
        }
        path
    }

    /// Reads the saved history once. It is kept across new reads of the disk.
    fn load_history(&self, slot: &Slot, history_path: &Path) {
        if slot.history_loaded.swap(true, Ordering::SeqCst) {
            return;
        }
        match history::load(history_path) {
            Ok(saved) => *slot.history.lock().unwrap_or_else(PoisonError::into_inner) = saved,
            Err(e) if history_path.exists() => self.log.line(&format!("{}: history unusable ({e})", slot.letter)),
            Err(_) => {}
        }
    }

    /// Puts the drive's index in the slot, from its snapshot or by reading the disk. `None` if stopped
    /// while reading.
    ///
    /// # Errors
    ///
    /// `Retry` when the disk can't be read.
    fn build_index(
        &self,
        slot: &Slot,
        volume: &Volume,
        journal: &Journal,
        path: &Path,
        rescan: bool,
        started: Instant,
    ) -> Result<Option<Start>, Restart> {
        // The growth record carries over a new read of the disk as far as it can, from the last index
        // or from a snapshot the journal no longer reaches.
        let (saved, mut growth) = if rescan {
            (None, Growth::default())
        } else {
            self.load(slot.letter, path, volume, journal)
        };
        if let Some((tree, meta)) = saved {
            Self::put_snapshot(slot, tree, &meta, volume.is_refs());
            return Ok(Some(Start {
                cursor: meta.next_usn,
                since: None,
                source: VolumeSource::Snapshot,
            }));
        }
        *slot.status.lock().unwrap_or_else(PoisonError::into_inner) = VolumeStatus {
            volume: format!("{}:", slot.letter),
            state: VolumeState::Scanning,
            ..Default::default()
        };
        let since = filetime::from_unix_ms(now_ms() - i64::try_from(SCAN_REPLAY.as_millis()).unwrap_or(i64::MAX));
        let progress = |done: u64, total: u64| {
            let mut status = slot.status.lock().unwrap_or_else(PoisonError::into_inner);
            (status.progress, status.progress_total) = (done, total);
            drop(status);
            !self.must_end(slot)
        };
        let what = if volume.is_refs() { "the folders" } else { "the MFT" };
        let mut tree = match volume.scan(&progress) {
            Ok(tree) => tree,
            Err(_) if self.must_end(slot) => return Ok(None),
            Err(e) => return Err(retry(&format!("can't read {what}"), &e)),
        };
        if tree.left_out > 0 {
            self.log.line(&format!(
                "{}: {} items couldn't be read, so the index doesn't hold them",
                slot.letter, tree.left_out
            ));
        }
        if rescan {
            // Only now that the disk was read does the old index give up its growth record, so a failed
            // read keeps it for the retry.
            growth = std::mem::take(&mut slot.tree.write().unwrap_or_else(PoisonError::into_inner).growth);
        }
        self.log
            .line(&format!("{}: read {what} in {:.0} ms", slot.letter, ms(started)));
        // On ReFS the file references are the index's own numbers, and this read gave them out anew.
        if volume.is_refs() {
            slot.history
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .forget_files();
        }
        // Records may hold other folders than the old marks say, so comparison restarts from here.
        if growth.tracking() {
            growth.restart(now_ms(), tree.rec(ROOT).map_or(0, Rec::size));
        }
        tree.growth = std::mem::take(&mut growth);
        *slot.tree.write().unwrap_or_else(PoisonError::into_inner) = tree;
        // The whole journal is replayed, but only recent changes are reread.
        Ok(Some(Start {
            cursor: journal.first_usn,
            since: Some(since),
            source: VolumeSource::Scan,
        }))
    }

    /// Puts the index loaded from a snapshot, which `meta` describes, in the slot. On ReFS (`refs`) the history's file
    /// references are numbers of the index's own, so it keeps them only if they go with that snapshot's
    /// (`History::keep_files_with`). A restart after a failure loads the last save again, and the numbers given out
    /// since are given out anew as the journal is read again.
    pub(super) fn put_snapshot(slot: &Slot, tree: Tree, meta: &Meta, refs: bool) {
        if refs {
            slot.history
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .keep_files_with(meta.into());
        }
        *slot.tree.write().unwrap_or_else(PoisonError::into_inner) = tree;
    }

    /// Applies the journal up to its end. Returns what it read, or `None` if stopped.
    ///
    /// # Errors
    ///
    /// `Rescan` when the journal no longer reaches back far enough, and `Retry` when it can't be read.
    fn replay_journal(
        &self,
        slot: &Slot,
        volume: &Volume,
        journal: &Journal,
        cursor: &mut i64,
        since: Option<i64>,
        page: &mut [u8],
    ) -> Result<Option<Applied>, Restart> {
        let mut replayed = Applied::default();
        loop {
            let read = match self.apply(volume, slot, cursor, journal.id, since, page) {
                // A busy drive's journal can drop its oldest records during the read. What is left suffices
                // if it still reaches back to the journal's position when the read began, because every
                // change the read could have missed comes after that.
                Err(Restart::Rescan(why)) if since.is_some() => match volume.journal() {
                    Ok(Some(now))
                        if now.id == journal.id && now.first_usn > *cursor && now.first_usn <= journal.next_usn =>
                    {
                        *cursor = now.first_usn;
                        continue;
                    }
                    _ => return Err(Restart::Rescan(why)),
                },
                read => read?,
            };
            if read.records == 0 {
                return Ok(Some(replayed));
            }
            replayed.records += read.records;
            replayed.skipped = replayed.skipped.or(read.skipped);
            replayed.unsettled.extend(read.unsettled);
            if self.must_end(slot) {
                return Ok(None);
            }
        }
    }

    /// Marks the drive ready and logs what the index holds.
    fn mark_ready(&self, slot: &Slot, source: VolumeSource, build_ms: f64) {
        {
            let mut status = slot.status.lock().unwrap_or_else(PoisonError::into_inner);
            status.state = VolumeState::Ready;
            status.source = source;
            status.build_ms = build_ms;
            status.error = None;
            status.progress = status.progress_total;
        }
        slot.ready.store(true, Ordering::SeqCst);
        // Reading the drive, replaying the journal and catching up the history freed far more than they kept.
        self.trim_later();
        let stats = slot.tree.read().unwrap_or_else(PoisonError::into_inner).stats();
        self.log.line(&format!(
            "{}: ready from {source} in {build_ms:.0} ms: {} files, {} folders, {} MB in memory",
            slot.letter,
            stats.files,
            stats.folders,
            stats.memory >> 20
        ));
    }

    /// The metadata saved with a snapshot of the index at `cursor`.
    fn meta(volume: &Volume, journal: &Journal, cursor: i64) -> Meta {
        Meta {
            volume_serial: volume.serial,
            journal_id: journal.id,
            next_usn: cursor,
            saved_at: now_ms(),
            lossy_names: false,
        }
    }

    /// Saves the snapshot after the replay that follows a scan, at the position a restart may read again: the
    /// cursor, or before a skipped page.
    fn save_after_scan(
        &self,
        slot: &Slot,
        volume: &Volume,
        journal: &Journal,
        path: &Path,
        cursor: i64,
        replayed: &Applied,
    ) {
        self.save(
            slot,
            volume,
            path,
            Self::meta(volume, journal, save_at(cursor, replayed.skipped)),
        );
    }

    /// Applies the journal as it grows, saves the snapshot periodically, and recounts folder totals,
    /// until it [`must_end`](Self::must_end).
    ///
    /// # Errors
    ///
    /// `Rescan` when the journal no longer reaches back far enough, and `Retry` when it can't be read.
    fn keep_current(
        &self,
        slot: &Slot,
        volume: &Volume,
        journal: &Journal,
        path: &Path,
        mut up: Upkeep,
        page: &mut [u8],
    ) -> Result<(), Restart> {
        // A thread waits in the journal for news. If it can't start, the loop polls instead.
        let mut watch = volume
            .waiter()
            .ok()
            .and_then(|w| Watch::start(Box::new(w), self.stop.shared(), slot.letter));
        loop {
            if self.must_end(slot) {
                // Windows waits for a drive to be let go, and the journal has what the snapshot lacks.
                if up.dirty && !slot.leaving.asked() {
                    self.save(slot, volume, path, Self::meta(volume, journal, up.save_at()));
                }
                return Ok(());
            }
            let read = self.apply(volume, slot, &mut up.cursor, journal.id, None, page)?;
            if read.records > 0 {
                up.dirty = true;
                up.recount_needed = true;
                up.unsettled.changed(&read.unsettled, Instant::now());
                if read.records < SMALL_BATCH {
                    self.stop.sleep(SETTLE);
                }
                continue;
            }
            if local_day(now_ms()) != up.today {
                up.dirty |= Self::mark_day(slot);
                up.today = local_day(now_ms());
            }
            if up.dirty && up.saved_at.elapsed() > SAVE_EVERY {
                self.save(slot, volume, path, Self::meta(volume, journal, up.save_at()));
                (up.dirty, up.saved_at) = (false, Instant::now());
            }
            if up.recount_needed && up.counted_at.elapsed() > RECOUNT_EVERY {
                self.recount_if_idle(slot, &mut up);
            }
            if self.read_disk(slot, volume, &mut up.disk_began) {
                continue;
            }
            Self::look_again(slot, volume, &mut up.unsettled);
            let Some(watching) = watch.as_mut() else {
                self.stop.sleep(POLL);
                continue;
            };
            // Sleep until the journal has news or another task is due.
            match watching.wait(up.cursor, journal.id, up.next_due().max(Duration::from_secs(1))) {
                Idle::Changed => {
                    self.stop.sleep(SETTLE);
                }
                Idle::Failed => watch = None,
                Idle::Asked | Idle::Stopped | Idle::TimedOut => {}
            }
        }
    }

    /// Recounts folder totals and compacts the tree if needed. Skipped while requests are being served,
    /// unless the recount has already waited [`MAX_RECOUNT_DEFER`].
    fn recount_if_idle(&self, slot: &Slot, up: &mut Upkeep) {
        let busy = self.active_requests.load(Ordering::Relaxed) > 0;
        if busy && up.counted_at.elapsed() <= RECOUNT_EVERY + MAX_RECOUNT_DEFER {
            return;
        }
        let needs_compact = {
            let mut tree = slot.tree.write().unwrap_or_else(PoisonError::into_inner);
            tree.recompute_totals();
            tree.needs_compact()
        };
        if needs_compact && !self.stop.is_set() {
            if self.active_requests.load(Ordering::Relaxed) > 0 {
                let _ = self.stop.sleep(Duration::from_millis(50));
            }
            if !self.stop.is_set() {
                slot.tree
                    .write()
                    .unwrap_or_else(PoisonError::into_inner)
                    .maybe_compact();
            }
        }
        up.recount_needed = false;
        up.counted_at = Instant::now();
        // A compaction frees the arena it replaced and the table it was made with.
        self.trim_later();
    }

    /// The last snapshot, if the journal still reaches back to its cursor and its names are as they are on the disk.
    /// Otherwise only its growth record.
    fn load(&self, letter: char, path: &Path, volume: &Volume, journal: &Journal) -> (Option<(Tree, Meta)>, Growth) {
        let started = Instant::now();
        let (tree, meta) = match snapshot::load(path) {
            Ok(loaded) => loaded,
            Err(e) => {
                if path.exists() {
                    self.log.line(&format!("{letter}: snapshot unusable ({e})"));
                }
                return (None, Growth::default());
            }
        };
        if let Some((why, growth_kept)) = set_aside(&meta, volume.serial, journal) {
            self.log.line(&format!("{letter}: {why}"));
            return (None, if growth_kept { tree.growth } else { Growth::default() });
        }
        // A ReFS snapshot needs the record numbers assigned to its file ids.
        if let Err(e) = volume.load_ids(&path.with_extension("ids"), &meta) {
            self.log
                .line(&format!("{letter}: the snapshot's record numbers can't be used ({e})"));
            return (None, tree.growth);
        }
        let mut tree = tree;
        // Marks saved with another snapshot are those of the files that had the record numbers then, and a marks
        // file that can't be read would lose marks. The drive is read again instead, with every mark on it.
        if let Err(e) = put_marks(&mut tree, path, &meta) {
            self.log
                .line(&format!("{letter}: the marks beside the snapshot can't be used ({e})"));
            return (None, tree.growth);
        }
        self.log
            .line(&format!("{letter}: loaded the snapshot in {:.0} ms", ms(started)));
        (Some((tree, meta)), Growth::default())
    }

    /// Takes today's growth mark unless one exists. True if it took one.
    fn mark_day(slot: &Slot) -> bool {
        let now = now_ms();
        let mut tree = slot.tree.write().unwrap_or_else(PoisonError::into_inner);
        if tree.growth.last().is_some_and(|m| local_day(m.at) == local_day(now)) {
            return false;
        }
        let total = tree.rec(ROOT).map_or(0, Rec::size);
        tree.growth.mark(now, total);
        true
    }

    fn save(&self, slot: &Slot, volume: &Volume, path: &Path, meta: Meta) {
        struct ClearSaving<'a>(&'a AtomicBool);
        impl Drop for ClearSaving<'_> {
            fn drop(&mut self) {
                self.0.store(false, Ordering::Release);
            }
        }
        let started = Instant::now();
        // Numbers made since the last batch of changes, as when the journal was read for history, and that the index
        // doesn't hold are given back first, so the file doesn't keep them.
        volume.settle_ids(&[], &slot.tree.read().unwrap_or_else(PoisonError::into_inner));
        if let Err(e) = volume.save_ids(&path.with_extension("ids"), &meta) {
            self.log
                .line(&format!("{}: couldn't save the record numbers: {e}", slot.letter));
        }
        slot.saving.store(true, Ordering::Release);
        let saving = ClearSaving(&slot.saving);
        // Serialize marks and snapshot bytes under the tree's read lock, then flush and rename without it,
        // so journal writes and searches queued behind don't wait on disk I/O.
        let (marks_bytes, written) = {
            let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
            let marks = encode_marks(&tree.marks, &tree.far, (&meta).into());
            let written = snapshot::write(path, &tree, &meta);
            (marks, written)
        };
        drop(saving);
        self.put_in_place(slot.letter, path, written, &marks_bytes, started);
        let hist_bytes = {
            let history = slot.history.lock().unwrap_or_else(PoisonError::into_inner);
            history::encode(&history, (&meta).into())
        };
        if let Err(e) = history::write_encoded(&path.with_extension("hist"), &hist_bytes) {
            self.log
                .line(&format!("{}: couldn't save the history: {e}", slot.letter));
        }
    }

    /// Puts the snapshot `written` at `path` only once the marks that go with it, `marks`, are saved beside it. A
    /// snapshot beside older marks, or none, would lose marks or put them on the files that took their record numbers
    /// since. When either can't be saved, the snapshot and the marks from before stay. `started` is when the save
    /// began, for the log.
    pub(super) fn put_in_place(
        &self,
        letter: char,
        path: &Path,
        written: io::Result<snapshot::Written>,
        marks: &[u8],
        started: Instant,
    ) {
        let written = match written {
            Ok(written) => written,
            Err(e) => {
                self.log.line(&format!("{letter}: couldn't save the snapshot: {e}"));
                return;
            }
        };
        let marks_path = path.with_extension("marks");
        if let Err(e) = write_marks(&marks_path, marks) {
            self.log.line(&format!(
                "{letter}: couldn't save the marks, so the snapshot wasn't saved either: {e}"
            ));
            return;
        }
        if let Err(e) = remove_stale_tags(&marks_path) {
            self.log
                .line(&format!("{letter}: couldn't remove the old tags file: {e}"));
        }
        match written.finish() {
            Ok(()) => self
                .log
                .line(&format!("{letter}: saved the snapshot in {:.0} ms", ms(started))),
            Err(e) => self.log.line(&format!("{letter}: couldn't save the snapshot: {e}")),
        }
    }

    /// Brings the history of renames, moves and deletions up to `to`, the index's position, when it is behind.
    /// It can be behind because none was kept, an older service kept none, or it was saved less often.
    /// The journal records from its cursor (the last 256 MB at most) are read twice. The first pass learns
    /// how the folders stood, and the second records what happened. The position moves with each page the
    /// history takes, so a failed read goes on from there instead of feeding the same records again.
    ///
    /// # Errors
    ///
    /// `Retry` when the journal can't be read.
    fn catch_up_history(
        &self,
        volume: &Volume,
        slot: &Slot,
        journal: &Journal,
        to: i64,
        page: &mut [u8],
    ) -> Result<(), Restart> {
        self.catch_up_history_reading(
            |cursor, page| volume.read_journal(cursor, journal.id, page),
            slot,
            journal,
            to,
            page,
        )
    }

    /// [`catch_up_history`](Self::catch_up_history) with the journal's reads given, so a test can fail one.
    ///
    /// # Errors
    ///
    /// `Retry` when the journal can't be read.
    fn catch_up_history_reading(
        &self,
        read: impl Fn(i64, &mut [u8]) -> Result<usize, JournalError>,
        slot: &Slot,
        journal: &Journal,
        to: i64,
        page: &mut [u8],
    ) -> Result<(), Restart> {
        let mut history = slot.history.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = if history.journal == journal.id {
            history.next_usn
        } else {
            0
        };
        // Reads start at a record, either where history ends or where the journal starts. A journal far
        // larger than the Windows default of 32 MB is read for its last 256 MB only.
        let from = kept.max(journal.first_usn);
        let oldest = to - (256 << 20);
        if from < to {
            let started = Instant::now();
            let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
            let mut paths = Paths::new(&tree, slot.letter);
            let mut read_count = 0;
            for learning in [true, false] {
                let mut cursor = from;
                while cursor < to {
                    if self.must_end(slot) {
                        // Leave the history at what it took, so the next start goes on from there.
                        return Ok(());
                    }
                    let len = match read(cursor, page) {
                        Ok(len) => len,
                        Err(e) => {
                            let why = match e {
                                JournalError::Lost => "the change journal no longer goes back far enough".to_string(),
                                JournalError::Io(e) => format!("can't read the change journal: {e}"),
                            };
                            self.log.line(&format!("{}: the history is behind: {why}", slot.letter));
                            return Err(Restart::Retry(why));
                        }
                    };
                    let Some((next, records, lost)) = usn::parse_page_counted(&page[..len]) else {
                        self.log.line(&format!(
                            "{}: the change journal gave the history a page it can't read",
                            slot.letter
                        ));
                        return Err(Restart::Retry("a change journal page the history can't read".into()));
                    };
                    if lost > 0 {
                        self.log.line(&format!(
                            "{}: {lost} change journal records couldn't be read, so the history lost them",
                            slot.letter
                        ));
                    }
                    let end = records.partition_point(|r| r.usn < to);
                    let start = records[..end].partition_point(|r| r.usn < oldest);
                    if learning {
                        paths.learn(&records[start..end]);
                    } else {
                        if history.journal != journal.id {
                            // Another journal's positions say nothing about this one.
                            history.journal = journal.id;
                            history.next_usn = 0;
                        }
                        history.feed(&records[start..end], &mut paths);
                        read_count += end - start;
                        // What the history took is kept, so a failed read after this doesn't feed it again.
                        history.next_usn = history.next_usn.max(next.min(to));
                    }
                    if end < records.len() || records.is_empty() {
                        break;
                    }
                    if next <= cursor {
                        // The page doesn't move on, so reading it again can't help and the rest is skipped.
                        self.log.line(&format!(
                            "{}: the change journal doesn't move on, so the history skips the rest",
                            slot.letter
                        ));
                        break;
                    }
                    cursor = next;
                }
            }
            self.log.line(&format!(
                "{}: read {read_count} journal records for history in {:.0} ms: {} events kept",
                slot.letter,
                ms(started),
                history.len()
            ));
        }
        history.journal = journal.id;
        history.next_usn = history.next_usn.max(to);
        Ok(())
    }

    /// Reads the next journal pages and updates every record they touched. Returns what it read, whose
    /// record count is 0 once caught up.
    ///
    /// # Errors
    ///
    /// `Rescan` when the journal no longer reaches back to `cursor` or a page can't be read past outside
    /// the replay after a scan, and `Retry` when it can't be read.
    fn apply(
        &self,
        volume: &Volume,
        slot: &Slot,
        cursor: &mut i64,
        journal: u64,
        since: Option<i64>,
        page: &mut [u8],
    ) -> Result<Applied, Restart> {
        let pages = VolumePages { volume, id: journal };
        let mut taking = Taking { cursor, since, page };
        self.apply_reading(&pages, |number| volume.record_state(number), volume, slot, &mut taking)
    }

    /// [`apply`](Self::apply) with the journal's pages and each record's state given, so a test can give them.
    ///
    /// Reads pages as one batch, up to [`BATCH_BYTES`] and [`BATCH_RECORDS`]: the history is fed page by page
    /// in order, each touched record's state is read once, and the states go into the tree under one write
    /// lock. A page that fails to read ends the batch, which is applied before the failure returns, since
    /// the history has taken it already.
    ///
    /// # Errors
    ///
    /// The same as [`apply`](Self::apply).
    fn apply_reading(
        &self,
        pages: &impl Pages,
        state: impl Fn(u32) -> io::Result<Option<tree::RecordState>>,
        volume: &Volume,
        slot: &Slot,
        taking: &mut Taking<'_>,
    ) -> Result<Applied, Restart> {
        let taken = self.take_pages(pages, slot, taking);
        // The pages' cursor moves past a record that can't be read, so the loss is said here or nowhere.
        if taken.lost > 0 && slot.unreadable_due(UNREADABLE_EVERY) {
            self.log.line(&format!(
                "{}: {} change journal records couldn't be read and were skipped",
                slot.letter, taken.lost
            ));
        }
        // Read each record's current state before taking the lock, so searches don't wait on the disk.
        // A record that can't be read now is left unchanged.
        let mut unreadable = None;
        let states = tree::parents_first(
            taken
                .touched
                .into_iter()
                .filter_map(|n| match state(n) {
                    Ok(state) => Some((n, state)),
                    Err(e) => {
                        unreadable.get_or_insert((n, e));
                        None
                    }
                })
                .collect(),
        );
        if let Some((number, e)) = unreadable
            && slot.unreadable_due(UNREADABLE_EVERY)
        {
            self.log.line(&format!(
                "{}: can't read {}, left as it was: {e} (others aren't logged for an hour)",
                slot.letter,
                volume.record_label(number)
            ));
        }
        let is_unsettled =
            |state: &&(u32, Option<tree::RecordState>)| state.1.as_ref().is_some_and(tree::settles_later);
        let unsettled = states.iter().filter(is_unsettled).map(|&(n, _)| n).collect();
        if !states.is_empty() {
            let mut tree = slot.tree.write().unwrap_or_else(PoisonError::into_inner);
            for (number, state) in &states {
                match state {
                    Some(state) => tree.set_record(*number, state),
                    None => tree.remove_record(*number),
                }
            }
            slot.status.lock().unwrap_or_else(PoisonError::into_inner).updated = now_ms();
        }
        // On ReFS, the numbers of the files that went, or that the index never took in, go to the next new ones.
        volume.settle_ids(&states, &slot.tree.read().unwrap_or_else(PoisonError::into_inner));
        if let Some(failure) = taken.failure {
            return Err(failure);
        }
        if let Some(before) = taken.stuck {
            let end = after_stuck(before, taking.since.is_some(), pages.id(), &pages.now())?;
            self.log.line(&format!(
                "{}: the change journal doesn't move on, so its rest was skipped",
                slot.letter
            ));
            *taking.cursor = end;
            return Ok(Applied {
                records: taken.records,
                skipped: Some(before),
                unsettled,
            });
        }
        *taking.cursor = taken.next.max(*taking.cursor);
        Ok(Applied {
            records: taken.records,
            skipped: None,
            unsettled,
        })
    }

    /// Reads journal pages from `taking`'s position, up to [`BATCH_BYTES`] and [`BATCH_RECORDS`], feeding the
    /// history page by page in order while folders still have their old names.
    fn take_pages(&self, pages: &impl Pages, slot: &Slot, taking: &mut Taking<'_>) -> Gathered {
        let mut at = *taking.cursor;
        let mut next = at;
        let mut records = 0;
        let mut bytes = 0;
        let mut lost = 0;
        let mut touched: Vec<u32> = Vec::new();
        let mut seen = HashSet::new();
        let mut stuck = None;
        let mut failure = None;
        {
            let mut history = slot.history.lock().unwrap_or_else(PoisonError::into_inner);
            let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
            let mut paths = Paths::new(&tree, slot.letter);
            loop {
                let len = match pages.read(at, taking.page) {
                    Ok(len) => len,
                    Err(e) => {
                        failure = Some(match e {
                            JournalError::Lost => {
                                Restart::Rescan("the change journal no longer goes back far enough".into())
                            }
                            JournalError::Io(e) => Restart::Retry(format!("can't read the change journal: {e}")),
                        });
                        break;
                    }
                };
                let Some((page_next, page_records, page_lost)) = usn::parse_page_counted(&taking.page[..len]) else {
                    break;
                };
                lost += page_lost;
                if page_records.is_empty() {
                    next = page_next.max(at);
                    break;
                }
                if history.journal == pages.id() {
                    let fresh = page_records.partition_point(|r| r.usn < history.next_usn);
                    if fresh < page_records.len() {
                        paths.learn(&page_records[fresh..]);
                        history.feed(&page_records[fresh..], &mut paths);
                    }
                    history.next_usn = history.next_usn.max(page_next);
                }
                // One state a record for the whole batch: a record on several pages is read once.
                for number in usn::touched(&page_records, taking.since) {
                    if seen.insert(number) {
                        touched.push(number);
                    }
                }
                records += page_records.len();
                bytes += len;
                if page_next <= at {
                    stuck = Some(at);
                    break;
                }
                at = page_next;
                next = at;
                if bytes >= BATCH_BYTES || touched.len() >= BATCH_RECORDS || self.stop.is_set() {
                    break;
                }
            }
        }
        Gathered {
            records,
            lost,
            touched,
            next,
            stuck,
            failure,
        }
    }
}

/// Where the journal read goes after a page that doesn't move past `cursor`, or why it can't go on.
/// Right after a scan the index was just read from the disk, so the damaged page is skipped once, up
/// to the journal's end, rather than cause another scan; the caller must not save a cursor past the
/// page it skipped. Otherwise the drive is read again.
///
/// # Errors
///
/// `Rescan` when the drive wasn't just scanned, and `Retry` when the journal's end can't be read or
/// doesn't move past `cursor`.
fn after_stuck(cursor: i64, scanned: bool, id: u64, now: &io::Result<Option<Journal>>) -> Result<i64, Restart> {
    let why = "the change journal page doesn't move on";
    if !scanned {
        return Err(Restart::Rescan(why.into()));
    }
    match now {
        Ok(Some(now)) if now.id == id && now.next_usn > cursor => Ok(now.next_usn),
        _ => Err(Restart::Retry(why.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page holding one record at `usn`, continuing at `next`.
    fn page_of(next: i64, usn: i64) -> Vec<u8> {
        let mut page = next.to_le_bytes().to_vec();
        page.extend(usn::tests::record(
            usn,
            0xc8 | (1 << 48),
            0x1e | (1 << 48),
            usn::REASON_FILE_CREATE,
            "a.txt",
        ));
        page
    }

    #[test]
    fn a_failed_read_leaves_the_history_behind_and_asks_for_a_retry() {
        let engine = Engine::with_tree('T', Tree::default());
        let slot = engine.slots.read().unwrap()[0].clone();
        let journal = Journal {
            id: 7,
            first_usn: 0,
            next_usn: 2000,
        };
        let page = page_of(1000, 100);
        let mut buf = vec![0u8; 1 << 20];
        let result = engine.catch_up_history_reading(
            |cursor, buf| {
                if cursor == 0 {
                    buf[..page.len()].copy_from_slice(&page);
                    Ok(page.len())
                } else {
                    Err(JournalError::Io(io::Error::other("the disk went away")))
                }
            },
            &slot,
            &journal,
            2000,
            &mut buf,
        );
        assert!(result.is_err(), "a failed read is not caught up");
        assert_eq!(
            slot.history.lock().unwrap().next_usn,
            0,
            "the history stays at the last position it read"
        );
    }

    /// A read that fails after the history took the earlier pages must not let a retry feed them again.
    #[test]
    fn a_failed_read_does_not_feed_the_same_records_twice() {
        let engine = Engine::with_tree('T', Tree::default());
        let slot = engine.slots.read().unwrap()[0].clone();
        slot.tree.write().unwrap().set_record(
            20,
            &tree::RecordState {
                seq: 1,
                dir: true,
                names: vec![(tree::make_ref(ROOT, 5), "Users".into())],
                ..Default::default()
            },
        );
        {
            let mut history = slot.history.lock().unwrap();
            history.journal = 7;
            history.next_usn = 0;
        }
        let journal = Journal {
            id: 7,
            first_usn: 0,
            next_usn: 2000,
        };
        let page = |next: i64, usn: i64, file: u64| {
            let mut page = next.to_le_bytes().to_vec();
            page.extend(usn::tests::record(
                usn,
                file,
                tree::make_ref(20, 1),
                usn::REASON_FILE_DELETE | usn::REASON_CLOSE,
                "gone.txt",
            ));
            page
        };
        let mut buf = vec![0u8; 1 << 20];
        let calls = std::cell::Cell::new(0);
        let result = engine.catch_up_history_reading(
            |cursor, buf| {
                calls.set(calls.get() + 1);
                if calls.get() == 4 {
                    return Err(JournalError::Io(io::Error::other("the disk went away")));
                }
                let page = if cursor == 0 {
                    page(1000, 100, tree::make_ref(50, 1))
                } else {
                    page(2000, 101, tree::make_ref(51, 1))
                };
                buf[..page.len()].copy_from_slice(&page);
                Ok(page.len())
            },
            &slot,
            &journal,
            2000,
            &mut buf,
        );
        assert!(result.is_err());
        // The retry starts where the fed pages ended.
        let retried = engine.catch_up_history_reading(
            |cursor, buf| {
                let page = if cursor == 0 {
                    page(1000, 100, tree::make_ref(50, 1))
                } else {
                    page(2000, 101, tree::make_ref(51, 1))
                };
                buf[..page.len()].copy_from_slice(&page);
                Ok(page.len())
            },
            &slot,
            &journal,
            2000,
            &mut buf,
        );
        assert!(retried.is_ok());
        let history = slot.history.lock().unwrap();
        assert_eq!(history.len(), 2, "one event each, not a repeat of the first");
    }

    /// A page that doesn't move on is read once per pass, and the gap is skipped.
    #[test]
    fn a_page_whose_next_usn_does_not_advance_ends_the_history_read() {
        let engine = Engine::with_tree('T', Tree::default());
        let slot = engine.slots.read().unwrap()[0].clone();
        let journal = Journal {
            id: 7,
            first_usn: 0,
            next_usn: 2000,
        };
        let mut buf = vec![0u8; 1 << 20];
        let reads = std::cell::Cell::new(0u32);
        let result = engine.catch_up_history_reading(
            |_cursor, buf| {
                reads.set(reads.get() + 1);
                if reads.get() > 8 {
                    return Err(JournalError::Io(io::Error::other("gave up")));
                }
                // A page with a record, saying to continue from where it started.
                let page = page_of(0, 100);
                buf[..page.len()].copy_from_slice(&page);
                Ok(page.len())
            },
            &slot,
            &journal,
            2000,
            &mut buf,
        );
        assert!(result.is_ok());
        assert_eq!(
            reads.get(),
            2,
            "each pass reads once: a page that doesn't move on ends it"
        );
        assert_eq!(
            slot.history.lock().unwrap().next_usn,
            2000,
            "the rest of the gap is skipped"
        );
    }

    /// A service that is stopping ends the history read at once and keeps its position.
    #[test]
    fn a_stopping_service_ends_the_history_read() {
        let engine = Engine::with_tree('T', Tree::default());
        let slot = engine.slots.read().unwrap()[0].clone();
        let journal = Journal {
            id: 7,
            first_usn: 0,
            next_usn: 2000,
        };
        let mut buf = vec![0u8; 1 << 20];
        engine.stop.set();
        let reads = std::cell::Cell::new(0u32);
        let result = engine.catch_up_history_reading(
            |_cursor, buf| {
                reads.set(reads.get() + 1);
                if reads.get() > 8 {
                    return Err(JournalError::Io(io::Error::other("gave up")));
                }
                let page = page_of(1000, 100);
                buf[..page.len()].copy_from_slice(&page);
                Ok(page.len())
            },
            &slot,
            &journal,
            2000,
            &mut buf,
        );
        assert!(result.is_ok());
        assert_eq!(reads.get(), 0, "nothing is read once the service is stopping");
        assert_eq!(
            slot.history.lock().unwrap().next_usn,
            0,
            "the next start goes on from there"
        );
    }

    /// A history from another journal starts over, as the old journal's positions say nothing here.
    #[test]
    fn a_history_from_another_journal_starts_from_the_new_one() {
        let engine = Engine::with_tree('T', Tree::default());
        let slot = engine.slots.read().unwrap()[0].clone();
        {
            let mut history = slot.history.lock().unwrap();
            history.journal = 3;
            history.next_usn = 5000;
        }
        let journal = Journal {
            id: 7,
            first_usn: 0,
            next_usn: 2000,
        };
        let mut buf = vec![0u8; 1 << 20];
        let calls = std::cell::Cell::new(0);
        let result = engine.catch_up_history_reading(
            |cursor, buf| {
                calls.set(calls.get() + 1);
                if calls.get() == 4 {
                    return Err(JournalError::Io(io::Error::other("the disk went away")));
                }
                let page = if cursor == 0 {
                    page_of(1000, 100)
                } else {
                    page_of(2000, 101)
                };
                buf[..page.len()].copy_from_slice(&page);
                Ok(page.len())
            },
            &slot,
            &journal,
            2000,
            &mut buf,
        );
        assert!(result.is_err());
        let history = slot.history.lock().unwrap();
        assert_eq!(history.journal, 7, "the new journal's");
        assert_eq!(history.next_usn, 1000, "the old journal's position is not kept");
    }

    #[test]
    fn a_page_that_doesnt_move_on_is_scanned_again_or_skipped_once_after_a_scan() {
        let end = |next_usn: i64, id: u64| {
            Ok(Some(Journal {
                id,
                first_usn: 0,
                next_usn,
            }))
        };
        // Not right after a scan: the drive is read again.
        assert!(matches!(
            after_stuck(100, false, 7, &end(3000, 7)),
            Err(Restart::Rescan(_))
        ));
        // Right after a scan: the damaged page is skipped, up to the journal's end.
        assert_eq!(after_stuck(100, true, 7, &end(3000, 7)).unwrap(), 3000);
        // The journal can't say where its end is, names another journal, or is not past the cursor.
        for now in [
            Err(io::Error::other("the drive went away")),
            Ok(None),
            end(3000, 8),
            end(100, 7),
            end(50, 7),
        ] {
            assert!(matches!(after_stuck(100, true, 7, &now), Err(Restart::Retry(_))));
        }
    }

    /// A journal of `pages`, then one empty page that ends at `end`.
    struct ListedPages<'a> {
        pages: &'a [Vec<u8>],
        end: i64,
        read: std::cell::Cell<usize>,
    }

    impl Pages for ListedPages<'_> {
        fn id(&self) -> u64 {
            7
        }

        fn read(&self, _start: i64, buf: &mut [u8]) -> Result<usize, JournalError> {
            let at = self.read.get();
            self.read.set(at + 1);
            let Some(page) = self.pages.get(at) else {
                buf[..8].copy_from_slice(&self.end.to_le_bytes());
                return Ok(8);
            };
            buf[..page.len()].copy_from_slice(page);
            Ok(page.len())
        }

        fn now(&self) -> io::Result<Option<Journal>> {
            Ok(Some(Journal {
                id: 7,
                first_usn: 0,
                next_usn: self.end,
            }))
        }
    }

    /// A page holding one record, continuing at `next`.
    fn page_with(next: i64, usn: i64, file: u64, parent: u64, reason: u32, name: &str) -> Vec<u8> {
        let mut page = next.to_le_bytes().to_vec();
        page.extend(usn::tests::record(usn, file, parent, reason, name));
        page
    }

    /// A file for a test volume, in a folder of the test's own.
    fn test_disk(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glint-index-follow-{name}-{}", std::process::id()));
        crate::remove_test_files(&dir);
        fs::create_dir_all(&dir).unwrap();
        let disk = dir.join("disk");
        fs::write(&disk, [0u8; 4096]).unwrap();
        disk
    }

    #[test]
    fn two_pages_naming_one_record_read_it_once() {
        let disk = test_disk("batch");
        let volume = Volume::for_test(&disk);
        let engine = Engine::with_tree('T', Tree::default());
        let slot = engine.slots.read().unwrap()[0].clone();
        slot.history.lock().unwrap().journal = 7;
        let root = tree::make_ref(ROOT, tree::ROOT_SEQ);
        let pages = [
            page_with(1000, 100, tree::make_ref(42, 1), root, usn::REASON_CLOSE, "a.txt"),
            page_with(2000, 1000, tree::make_ref(42, 1), root, usn::REASON_CLOSE, "a.txt"),
        ];
        let reads = std::cell::Cell::new(0);
        let mut cursor = 0;
        let mut buf = vec![0u8; 1 << 20];
        let taken = engine
            .apply_reading(
                &ListedPages {
                    pages: &pages,
                    end: 2000,
                    read: std::cell::Cell::new(0),
                },
                |number| {
                    assert_eq!(number, 42);
                    reads.set(reads.get() + 1);
                    Ok(Some(tree::RecordState {
                        seq: 1,
                        size: 10,
                        names: vec![(root, "a.txt".into())],
                        ..tree::RecordState::default()
                    }))
                },
                &volume,
                &slot,
                &mut Taking {
                    cursor: &mut cursor,
                    since: None,
                    page: &mut buf,
                },
            )
            .expect("the pages are read");
        assert_eq!(reads.get(), 1, "the record both pages name is read once");
        assert_eq!(taken.records, 2);
        assert_eq!(cursor, 2000, "the cursor is the second page's next");
        assert_eq!(slot.history.lock().unwrap().next_usn, 2000);
        let tree = slot.tree.read().unwrap();
        assert_eq!(tree.links_of(42).count(), 1);
        assert!(tree.rec(42).is_some_and(Rec::used));
        drop(tree);
        drop(volume);
        crate::remove_test_files(disk.parent().unwrap());
    }

    #[test]
    fn a_rename_on_one_page_names_what_the_next_page_sees() {
        let disk = test_disk("batch-rename");
        let volume = Volume::for_test(&disk);
        let engine = Engine::with_tree('T', Tree::default());
        let slot = engine.slots.read().unwrap()[0].clone();
        slot.history.lock().unwrap().journal = 7;
        let root = tree::make_ref(ROOT, tree::ROOT_SEQ);
        let folder = tree::make_ref(20, 1);
        slot.tree.write().unwrap().set_record(
            20,
            &tree::RecordState {
                seq: 1,
                dir: true,
                names: vec![(root, "before".into())],
                ..tree::RecordState::default()
            },
        );
        let pages = [
            {
                let mut page = 1000i64.to_le_bytes().to_vec();
                page.extend(usn::tests::record(
                    100,
                    folder,
                    root,
                    usn::REASON_RENAME_OLD_NAME,
                    "before",
                ));
                page.extend(usn::tests::record(
                    110,
                    folder,
                    root,
                    usn::REASON_RENAME_NEW_NAME,
                    "after",
                ));
                page
            },
            page_with(
                2000,
                1000,
                tree::make_ref(42, 1),
                folder,
                usn::REASON_FILE_DELETE | usn::REASON_CLOSE,
                "a.txt",
            ),
        ];
        let mut cursor = 0;
        let mut buf = vec![0u8; 1 << 20];
        engine
            .apply_reading(
                &ListedPages {
                    pages: &pages,
                    end: 2000,
                    read: std::cell::Cell::new(0),
                },
                |number| match number {
                    20 => Ok(Some(tree::RecordState {
                        seq: 1,
                        dir: true,
                        names: vec![(root, "after".into())],
                        ..tree::RecordState::default()
                    })),
                    _ => Ok(None),
                },
                &volume,
                &slot,
                &mut Taking {
                    cursor: &mut cursor,
                    since: None,
                    page: &mut buf,
                },
            )
            .expect("the pages are read");
        // The folder is renamed on page 1 and the file is deleted in it on page 2: the history has the
        // folder as page 1 left it, as reading page by page did (a fresh Paths a page would say T:\before).
        let history = slot.history.lock().unwrap();
        let (events, _) = history.find("a.txt", i64::MIN, 10);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].path, r"T:\after\a.txt");
        drop(history);
        drop(volume);
        crate::remove_test_files(disk.parent().unwrap());
    }

    /// A backlog of 400 pages, each naming 100 records out of 500, as a pause leaves it: the same records
    /// come up page after page. Prints the record reads and the time to apply it all, median of 5. Run with
    /// --ignored --nocapture, in release.
    #[test]
    #[ignore = "a timing measurement, not a check"]
    fn a_backlog_of_pages_naming_one_record_reads_it_once() {
        const PAGES: usize = 400;
        const PER_PAGE: usize = 100;
        const DISTINCT: u32 = 500;
        let disk = test_disk("backlog");
        let volume = Volume::for_test(&disk);
        let root = tree::make_ref(ROOT, tree::ROOT_SEQ);
        let mut pages = Vec::new();
        let mut at = 0u32;
        for page in 0..PAGES {
            let mut bytes = (1000 * i64::try_from(page + 1).unwrap()).to_le_bytes().to_vec();
            for _ in 0..PER_PAGE {
                bytes.extend(usn::tests::record(
                    i64::from(at),
                    tree::make_ref(at % DISTINCT + 100, 1),
                    root,
                    usn::REASON_CLOSE,
                    "a.txt",
                ));
                at += 1;
            }
            pages.push(bytes);
        }
        let end = 1000 * i64::try_from(PAGES).unwrap();
        let mut times = Vec::new();
        let mut read_counts = Vec::new();
        for _ in 0..5 {
            let engine = Engine::with_tree('T', Tree::default());
            let slot = engine.slots.read().unwrap()[0].clone();
            slot.history.lock().unwrap().journal = 7;
            let reads = std::cell::Cell::new(0);
            let state = |number: u32| {
                reads.set(reads.get() + 1);
                Ok(Some(tree::RecordState {
                    seq: 1,
                    size: u64::from(number),
                    names: vec![(root, format!("file-{number}.txt").into())],
                    ..tree::RecordState::default()
                }))
            };
            let listed = ListedPages {
                pages: &pages,
                end,
                read: std::cell::Cell::new(0),
            };
            let mut cursor = 0;
            let mut buf = vec![0u8; 1 << 20];
            let started = Instant::now();
            loop {
                let taken = engine
                    .apply_reading(
                        &listed,
                        state,
                        &volume,
                        &slot,
                        &mut Taking {
                            cursor: &mut cursor,
                            since: None,
                            page: &mut buf,
                        },
                    )
                    .expect("the pages are read");
                if taken.records == 0 {
                    break;
                }
            }
            times.push(started.elapsed().as_secs_f64() * 1000.0);
            read_counts.push(reads.get());
        }
        times.sort_by(f64::total_cmp);
        assert!(read_counts.iter().all(|&n| n == read_counts[0]));
        println!(
            "{PAGES} pages of {PER_PAGE} records, {DISTINCT} named: {} state reads; median {:.2} ms, spread {:.2}..{:.2} ms",
            read_counts[0], times[2], times[0], times[4]
        );
        drop(volume);
        crate::remove_test_files(disk.parent().unwrap());
    }

    /// A journal of one page: it holds `page` and says it goes on at `next_usn`.
    struct OnePage<'a> {
        page: &'a [u8],
        next_usn: i64,
    }

    impl Pages for OnePage<'_> {
        fn id(&self) -> u64 {
            7
        }

        fn read(&self, start: i64, buf: &mut [u8]) -> Result<usize, JournalError> {
            assert_eq!(start, 100, "the replay reads the page once");
            buf[..self.page.len()].copy_from_slice(self.page);
            Ok(self.page.len())
        }

        fn now(&self) -> io::Result<Option<Journal>> {
            Ok(Some(Journal {
                id: 7,
                first_usn: 0,
                next_usn: self.next_usn,
            }))
        }
    }

    /// Sparse and compressed files may take up more or less later without another record in the journal.
    #[test]
    fn a_batch_says_which_of_its_files_settle_later() {
        let disk = test_disk("settle");
        let volume = Volume::for_test(&disk);
        let engine = Engine::with_tree('T', Tree::default());
        let slot = engine.slots.read().unwrap()[0].clone();
        slot.history.lock().unwrap().journal = 7;
        let root = tree::make_ref(ROOT, tree::ROOT_SEQ);
        let files = [(41, 0x820), (42, 0x20), (43, 0x220), (44, 0x810), (45, 0x820)];
        let pages = files.map(|(n, _)| {
            let usn = i64::from(n) * 100;
            page_with(
                usn + 100,
                usn,
                tree::make_ref(n, 1),
                root,
                usn::REASON_CLOSE,
                &format!("{n}"),
            )
        });
        let mut cursor = 0;
        let mut buf = vec![0u8; 1 << 20];
        let applied = engine
            .apply_reading(
                &ListedPages {
                    pages: &pages,
                    end: 4600,
                    read: std::cell::Cell::new(0),
                },
                |number| {
                    let attrs = files.iter().find(|file| file.0 == number).unwrap().1;
                    let state = tree::RecordState {
                        seq: 1,
                        dir: attrs & 0x10 != 0,
                        attrs,
                        names: vec![(root, format!("{number}").into())],
                        ..tree::RecordState::default()
                    };
                    // The last one is gone by now.
                    Ok((number != 45).then_some(state))
                },
                &volume,
                &slot,
                &mut Taking {
                    cursor: &mut cursor,
                    since: None,
                    page: &mut buf,
                },
            )
            .unwrap();
        let mut unsettled = applied.unsettled;
        unsettled.sort_unstable();
        assert_eq!(unsettled, [41, 43], "not the plain file, nor the compressed folder");
        crate::remove_test_files(disk.parent().unwrap());
    }

    /// A page that doesn't move on is skipped to the journal's end, but the snapshot saved after it keeps
    /// the page's own position, so the next start reads again what the skip left out.
    #[test]
    fn a_skipped_page_is_not_saved_past() {
        let dir = std::env::temp_dir().join(format!("glint-index-follow-skip-{}", std::process::id()));
        crate::remove_test_files(&dir);
        fs::create_dir_all(&dir).unwrap();
        let disk = dir.join("disk");
        fs::write(&disk, [0u8; 4096]).unwrap();
        let engine = Engine::with_tree('T', Tree::default());
        let slot = engine.slots.read().unwrap()[0].clone();
        let volume = Volume::for_test(&disk);
        let journal = Journal {
            id: 7,
            first_usn: 0,
            next_usn: 3000,
        };
        let mut cursor = 100;
        // A page that says to go on from before where it started, holding a record older than `since`,
        // so the index doesn't reread it (its file number can't be one).
        let mut page = 50i64.to_le_bytes().to_vec();
        page.extend(usn::tests::record(100, u64::from(u32::MAX), 0, 0, "x.txt"));
        let pages = OnePage {
            page: &page,
            next_usn: journal.next_usn,
        };
        let mut buf = vec![0u8; 1 << 20];
        let applied = engine
            .apply_reading(
                &pages,
                |_| Ok(None),
                &volume,
                &slot,
                &mut Taking {
                    cursor: &mut cursor,
                    since: Some(1),
                    page: &mut buf,
                },
            )
            .unwrap();
        assert_eq!(applied.records, 1);
        assert_eq!(cursor, 3000, "the read goes on from the journal's end");

        // The save `follow` makes after the replay, with the position it chooses.
        let path = dir.join("T.idx");
        engine.save_after_scan(&slot, &volume, &journal, &path, cursor, &applied);
        let serial = volume.serial;
        drop(volume);
        let (_, meta) = snapshot::load(&path).unwrap();
        assert_eq!(meta.next_usn, 100, "a restart reads again what the skip left out");
        assert!(
            set_aside(&meta, serial, &journal).is_none(),
            "the snapshot is still the journal's"
        );
        crate::remove_test_files(&dir);
    }
}
