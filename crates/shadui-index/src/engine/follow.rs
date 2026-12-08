//! Building a drive's index, from its snapshot or by reading the disk, and keeping it current from the change
//! journal: the replay, the snapshots saved now and then, and what a failure restarts.

use super::marks::{encode_marks, load_marks, load_tags, remove_stale_tags, write_marks};
use super::watch::{Idle, Watch};
use super::{Engine, RETRY_AFTER_PANIC, Slot, UNREADABLE_EVERY, local_day, ms, now_ms};
use crate::growth::Growth;
use crate::history::{self, Paths};
use crate::proto::VolumeStatus;
use crate::snapshot::{self, Meta};
use crate::tree::{self, Marked, ROOT, Rec, Tree};
use crate::usn;
use crate::volume::{Journal, JournalError, Volume};
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// How often a journal is checked where it can't be waited on (its watcher couldn't start, or failed).
const POLL: Duration = Duration::from_millis(250);

/// After the journal says it has something new, and between small batches of a trickle of changes, the index
/// lets them gather this long before it reads them: a burst is a few batches, not thousands.
const SETTLE: Duration = Duration::from_millis(5);

/// A batch of fewer records than this is a trickle: the next waits for `SETTLE`.
const SMALL_BATCH: usize = 64;

/// The longest an idle drive sleeps, so a day's change, a replaced journal and the like are noticed even if
/// the journal itself says nothing.
const IDLE_CHECK: Duration = Duration::from_mins(5);

/// After a scan, changes younger than this are read again: the disk's copy of the MFT can lag.
const SCAN_REPLAY: Duration = Duration::from_secs(120);

const SAVE_EVERY: Duration = Duration::from_mins(30);

const RECOUNT_EVERY: Duration = Duration::from_hours(1);

/// Maximum time hourly recount/compaction defers while interactive requests are active.
const MAX_RECOUNT_DEFER: Duration = Duration::from_mins(5);

const RETRY_AFTER: Duration = Duration::from_secs(30);

/// A failed step of `Engine::follow` that did not stop it: what to try next.
fn retry(what: &str, e: &io::Error) -> Restart {
    Restart::Retry(format!("{what}: {e}"))
}

/// Where the journal replay starts, and where the index came from.
struct Start {
    cursor: i64,
    /// Only changes since this time (a Windows FILETIME) are reread: the index was just read from the disk.
    since: Option<i64>,
    source: &'static str,
}

/// What `Engine::keep_current` carries from one round to the next.
struct Upkeep {
    /// The journal position the index is current to.
    cursor: i64,
    /// Changes since the last snapshot.
    dirty: bool,
    /// Changes since the folder totals were last counted.
    recount_needed: bool,
    saved_at: Instant,
    counted_at: Instant,
    today: i64,
}

impl Upkeep {
    /// How long until the snapshot or the recount is due, whichever comes first.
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
        due
    }
}

pub(super) enum Restart {
    /// The journal can't bring the index up to date any more: read the MFT again now.
    Rescan(String),
    /// Something failed (the drive went away, a read error…): try again in a while.
    Retry(String),
    /// A panic, which can leave the index damaged: drop it, and try again after a longer wait.
    Panicked,
}

impl Engine {
    pub(super) fn worker(&self, slot: &Slot) {
        self.keep_following(slot, RETRY_AFTER_PANIC, |rescan| self.follow(slot, rescan));
    }

    /// Calls `follow` until the service stops, and again each time it fails. `follow` is told whether to read the
    /// drive again instead of loading its snapshot.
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
                    // A journal that keeps failing mustn't turn into back-to-back full reads of the disk.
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
                    // The snapshot is tried first, because reading the drive again loses the record of what grew.
                    (rescan, panicked) = (panicked, true);
                    ("the index panicked (see service.log)".to_string(), after_panic)
                }
            };
            self.log
                .line(&format!("{}: {why}; trying again in {}s", slot.letter, wait.as_secs()));
            slot.ready.store(false, Ordering::SeqCst);
            *slot.tree.write().unwrap_or_else(PoisonError::into_inner) = Tree::default();
            {
                let mut status = slot.status.lock().unwrap_or_else(PoisonError::into_inner);
                status.state = "error".into();
                status.error = Some(why);
            }
            if self.stop.sleep(wait) {
                return;
            }
        }
    }

    /// Builds the drive's index and keeps it current until stopped.
    ///
    /// # Errors
    ///
    /// `Retry` when the drive, its change journal or the disk can't be read; `Rescan` when the journal no longer
    /// reaches back far enough to bring the index up to date.
    fn follow(&self, slot: &Slot, rescan: bool) -> Result<(), Restart> {
        let volume = Volume::open(slot.letter).map_err(|e| retry("can't open the drive", &e))?;
        let journal = self.open_journal(&volume, slot.letter)?;
        let path = self.snapshot_path(&volume, slot.letter);
        self.load_history(slot, &path.with_extension("hist"));
        let started = Instant::now();
        let Some(Start {
            mut cursor,
            since,
            source,
        }) = self.build_index(slot, &volume, &journal, &path, rescan, started)?
        else {
            return Ok(());
        };

        let mut page = vec![0u8; 1 << 20];
        // The index stands where the snapshot left off, or (read from the disk) where the journal was.
        let stands_at = if source == "snapshot" { cursor } else { journal.next_usn };
        self.catch_up_history(&volume, slot, &journal, stands_at, &mut page);
        let Some(replayed) = self.replay_journal(slot, &volume, &journal, &mut cursor, since, &mut page)? else {
            return Ok(());
        };
        self.mark_ready(slot, source, ms(started));

        let marked = Self::mark_day(slot);
        if source == "scan" {
            self.save(slot, &volume, &path, Self::meta(&volume, &journal, cursor));
        }
        // A snapshot the journal had to catch up gets saved again at the next chance.
        let upkeep = Upkeep {
            cursor,
            dirty: source == "snapshot" && (replayed > 0 || marked),
            recount_needed: source == "snapshot" && replayed > 0,
            saved_at: Instant::now(),
            counted_at: Instant::now(),
            today: local_day(now_ms()),
        };
        self.keep_current(slot, &volume, &journal, &path, upkeep, &mut page)
    }

    /// The drive's change journal, turned on if it was off.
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

    /// Where the drive's snapshot lives, moving an older one (named by serial alone) there.
    fn snapshot_path(&self, volume: &Volume, letter: char) -> PathBuf {
        // By serial and letter: a cloned disk next to its original has the same serial (and journal).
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

    /// What was renamed, moved and deleted: read once, then kept across new reads of the disk.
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

    /// Puts the drive's index in the slot, from its snapshot or by reading the disk. `None` when
    /// stopped while reading.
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
        // What grew carries over a new read of the disk (as far as it can): from the index read last,
        // or the snapshot the journal no longer reaches.
        let (saved, mut growth) = if rescan {
            (
                None,
                std::mem::take(&mut slot.tree.write().unwrap_or_else(PoisonError::into_inner).growth),
            )
        } else {
            self.load(slot.letter, path, volume, journal)
        };
        if let Some((tree, meta)) = saved {
            *slot.tree.write().unwrap_or_else(PoisonError::into_inner) = tree;
            return Ok(Some(Start {
                cursor: meta.next_usn,
                since: None,
                source: "snapshot",
            }));
        }
        *slot.status.lock().unwrap_or_else(PoisonError::into_inner) = VolumeStatus {
            volume: format!("{}:", slot.letter),
            state: "scanning".into(),
            ..Default::default()
        };
        let since =
            (now_ms() - i64::try_from(SCAN_REPLAY.as_millis()).unwrap_or(i64::MAX)) * 10_000 + 116_444_736_000_000_000;
        let progress = |done: u64, total: u64| {
            let mut status = slot.status.lock().unwrap_or_else(PoisonError::into_inner);
            (status.progress, status.progress_total) = (done, total);
            !self.stop.is_set()
        };
        let what = if volume.is_refs() { "the folders" } else { "the MFT" };
        let mut tree = match volume.scan(&progress) {
            Ok(tree) => tree,
            Err(_) if self.stop.is_set() => return Ok(None),
            Err(e) => return Err(retry(&format!("can't read {what}"), &e)),
        };
        self.log
            .line(&format!("{}: read {what} in {:.0} ms", slot.letter, ms(started)));
        // Records may hold other folders now than the notes say: folders compare from now on.
        if growth.tracking() {
            growth.restart(now_ms(), tree.rec(ROOT).map_or(0, Rec::size));
        }
        tree.growth = std::mem::take(&mut growth);
        *slot.tree.write().unwrap_or_else(PoisonError::into_inner) = tree;
        // The whole journal is replayed, but only recent changes are reread.
        Ok(Some(Start {
            cursor: journal.first_usn,
            since: Some(since),
            source: "scan",
        }))
    }

    /// Applies the journal up to its end. Returns how many records it read, or `None` when stopped.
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
    ) -> Result<Option<usize>, Restart> {
        let mut replayed = 0;
        loop {
            let read = match self.apply(volume, slot, cursor, journal.id, since, page) {
                // A busy drive's journal can drop its oldest records while the drive is read. What's
                // left is enough if it still reaches back to where the journal was when the read
                // began: every change the read could have missed comes after that.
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
            if read == 0 {
                return Ok(Some(replayed));
            }
            replayed += read;
            if self.stop.is_set() {
                return Ok(None);
            }
        }
    }

    /// Marks the drive ready and logs what the index holds.
    fn mark_ready(&self, slot: &Slot, source: &str, build_ms: f64) {
        {
            let mut status = slot.status.lock().unwrap_or_else(PoisonError::into_inner);
            status.state = "ready".into();
            status.source = source.into();
            status.build_ms = build_ms;
            status.error = None;
            status.progress = status.progress_total;
        }
        slot.ready.store(true, Ordering::SeqCst);
        let stats = slot.tree.read().unwrap_or_else(PoisonError::into_inner).stats();
        self.log.line(&format!(
            "{}: ready from {source} in {build_ms:.0} ms: {} files, {} folders, {} MB in memory",
            slot.letter,
            stats.files,
            stats.folders,
            stats.memory >> 20
        ));
    }

    /// What a snapshot of the index at `cursor` records about it.
    fn meta(volume: &Volume, journal: &Journal, cursor: i64) -> Meta {
        Meta {
            volume_serial: volume.serial,
            journal_id: journal.id,
            next_usn: cursor,
            saved_at: now_ms(),
        }
    }

    /// Applies the journal as it grows, saves the snapshot now and then, and recounts folder totals,
    /// until stopped.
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
        // A thread that waits in the journal for what's new: none (polling instead) if it can't start.
        let mut watch = volume
            .waiter()
            .ok()
            .and_then(|w| Watch::start(Box::new(w), self.stop.shared(), slot.letter));
        loop {
            if self.stop.is_set() {
                if up.dirty {
                    self.save(slot, volume, path, Self::meta(volume, journal, up.cursor));
                }
                return Ok(());
            }
            let read = self.apply(volume, slot, &mut up.cursor, journal.id, None, page)?;
            if read > 0 {
                up.dirty = true;
                up.recount_needed = true;
                if read < SMALL_BATCH {
                    self.stop.sleep(SETTLE);
                }
                continue;
            }
            if local_day(now_ms()) != up.today {
                up.dirty |= Self::mark_day(slot);
                up.today = local_day(now_ms());
            }
            if up.dirty && up.saved_at.elapsed() > SAVE_EVERY {
                self.save(slot, volume, path, Self::meta(volume, journal, up.cursor));
                (up.dirty, up.saved_at) = (false, Instant::now());
            }
            if up.recount_needed && up.counted_at.elapsed() > RECOUNT_EVERY {
                self.recount_if_idle(slot, &mut up);
            }
            let Some(watching) = watch.as_mut() else {
                self.stop.sleep(POLL);
                continue;
            };
            // Asleep until the journal has something, or until something else is due.
            match watching.wait(up.cursor, journal.id, up.next_due().max(Duration::from_secs(1))) {
                Idle::Changed => {
                    self.stop.sleep(SETTLE);
                }
                Idle::Failed => watch = None,
                Idle::Stopped | Idle::TimedOut => {}
            }
        }
    }

    /// Recounts the folder totals (and compacts the tree if it needs it), unless requests are being
    /// served and the recount has not waited too long already.
    fn recount_if_idle(&self, slot: &Slot, up: &mut Upkeep) {
        let busy = self.active_requests.load(Ordering::Acquire) > 0;
        if busy && up.counted_at.elapsed() <= RECOUNT_EVERY + MAX_RECOUNT_DEFER {
            return;
        }
        let needs_compact = {
            let mut tree = slot.tree.write().unwrap_or_else(PoisonError::into_inner);
            tree.recompute_totals();
            tree.needs_compact()
        };
        if needs_compact && !self.stop.is_set() {
            if self.active_requests.load(Ordering::Acquire) > 0 {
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
    }

    /// The last snapshot, if the journal still reaches back to where it left off; otherwise what grew,
    /// as it says (a snapshot of this drive's).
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
        if meta.volume_serial != volume.serial {
            self.log.line(&format!("{letter}: the snapshot is of another drive"));
            return (None, Growth::default());
        }
        if meta.journal_id != journal.id || meta.next_usn < journal.first_usn || meta.next_usn > journal.next_usn {
            self.log
                .line(&format!("{letter}: the journal no longer reaches back to the snapshot"));
            return (None, tree.growth);
        }
        // A ReFS snapshot goes with the record numbers its file ids were given.
        if !volume.load_ids(&path.with_extension("ids")) {
            self.log
                .line(&format!("{letter}: the snapshot's record numbers are missing"));
            return (None, tree.growth);
        }
        let mut tree = tree;
        // Marks are kept beside the snapshot (a snapshot from before them has none: they come back
        // as their files change, or at the next read of the disk). 0.16 kept only tags, in `.tags`.
        let marks = path.with_extension("marks");
        (tree.marks, tree.far) = if marks.exists() {
            load_marks(&marks)
        } else {
            let old = load_tags(&path.with_extension("tags"));
            let marks = old
                .into_iter()
                .map(|(n, tags)| {
                    (
                        n,
                        Marked {
                            tags,
                            ..Default::default()
                        },
                    )
                })
                .collect();
            (marks, HashSet::new())
        };
        self.log
            .line(&format!("{letter}: loaded the snapshot in {:.0} ms", ms(started)));
        (Some((tree, meta)), Growth::default())
    }

    /// Takes the day's mark for what grew, unless one was taken today already. True if it did.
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
        if let Err(e) = volume.save_ids(&path.with_extension("ids")) {
            self.log
                .line(&format!("{}: couldn't save the record numbers: {e}", slot.letter));
        }
        slot.saving.store(true, Ordering::Release);
        let saving = ClearSaving(&slot.saving);
        // Serialize marks and snapshot bytes under the tree's read lock, then flush/rename off-lock so journal
        // writes and searches queued behind them don't wait on disk I/O.
        let (marks_bytes, written) = {
            let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
            let marks = encode_marks(&tree.marks, &tree.far);
            let written = snapshot::write(path, &tree, &meta);
            (marks, written)
        };
        drop(saving);
        let marks_path = path.with_extension("marks");
        match write_marks(&marks_path, &marks_bytes) {
            Ok(()) => {
                if let Err(e) = remove_stale_tags(&marks_path) {
                    self.log
                        .line(&format!("{}: couldn't remove the old tags file: {e}", slot.letter));
                }
            }
            Err(e) => self.log.line(&format!("{}: couldn't save the marks: {e}", slot.letter)),
        }
        let saved = written.and_then(snapshot::Written::finish);
        match saved {
            Ok(()) => self
                .log
                .line(&format!("{}: saved the snapshot in {:.0} ms", slot.letter, ms(started))),
            Err(e) => self
                .log
                .line(&format!("{}: couldn't save the snapshot: {e}", slot.letter)),
        }
        let hist_bytes = {
            let history = slot.history.lock().unwrap_or_else(PoisonError::into_inner);
            history::encode(&history)
        };
        if let Err(e) = history::write_encoded(&path.with_extension("hist"), &hist_bytes) {
            self.log
                .line(&format!("{}: couldn't save the history: {e}", slot.letter));
        }
    }

    /// Brings what was renamed, moved and deleted up to where the index stands (`to`), when it's
    /// behind: none kept yet (or by a service from before it), or kept less often than the index.
    /// The journal's records from where it left off (its last 256 MB at most) are read twice: first
    /// for how the folders stood before them, then for what happened.
    fn catch_up_history(&self, volume: &Volume, slot: &Slot, journal: &Journal, to: i64, page: &mut [u8]) {
        let mut history = slot.history.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = if history.journal == journal.id {
            history.next_usn
        } else {
            0
        };
        // Reads start at a record (where history or the journal starts); a journal made far bigger
        // than Windows' 32 MB is told for its last 256 MB.
        let from = kept.max(journal.first_usn);
        let oldest = to - (256 << 20);
        if from < to {
            let started = Instant::now();
            let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
            let mut paths = Paths::new(&tree, slot.letter);
            let mut read = 0;
            for learning in [true, false] {
                let mut cursor = from;
                while cursor < to {
                    let Ok(len) = volume.read_journal(cursor, journal.id, page) else {
                        break;
                    };
                    let Some((next, records)) = usn::parse_page(&page[..len]) else {
                        break;
                    };
                    let end = records.partition_point(|r| r.usn < to);
                    let start = records[..end].partition_point(|r| r.usn < oldest);
                    if learning {
                        paths.learn(&records[start..end]);
                    } else {
                        history.feed(&records[start..end], &mut paths);
                        read += end - start;
                    }
                    if end < records.len() || records.is_empty() {
                        break;
                    }
                    cursor = next;
                }
            }
            self.log.line(&format!(
                "{}: read {read} journal records for history in {:.0} ms: {} events kept",
                slot.letter,
                ms(started),
                history.len()
            ));
        }
        history.journal = journal.id;
        history.next_usn = history.next_usn.max(to);
    }

    /// Reads the next page of the journal and brings every record it touched up to date. Returns
    /// how many journal records it read: 0 once caught up.
    ///
    /// # Errors
    ///
    /// `Rescan` when the journal no longer reaches back to `cursor`, and `Retry` when it can't be read.
    fn apply(
        &self,
        volume: &Volume,
        slot: &Slot,
        cursor: &mut i64,
        journal: u64,
        since: Option<i64>,
        page: &mut [u8],
    ) -> Result<usize, Restart> {
        let len = volume.read_journal(*cursor, journal, page).map_err(|e| match e {
            JournalError::Lost => Restart::Rescan("the change journal no longer goes back far enough".into()),
            JournalError::Io(e) => Restart::Retry(format!("can't read the change journal: {e}")),
        })?;
        let Some((next, records)) = usn::parse_page(&page[..len]) else {
            return Ok(0);
        };
        if records.is_empty() {
            *cursor = next.max(*cursor);
            return Ok(0);
        }
        // What was renamed, moved or deleted is told before the index takes the changes in, while it
        // still names folders as they were.
        {
            let mut history = slot.history.lock().unwrap_or_else(PoisonError::into_inner);
            if history.journal == journal {
                let fresh = records.partition_point(|r| r.usn < history.next_usn);
                if fresh < records.len() {
                    let tree = slot.tree.read().unwrap_or_else(PoisonError::into_inner);
                    let mut paths = Paths::new(&tree, slot.letter);
                    paths.learn(&records[fresh..]);
                    history.feed(&records[fresh..], &mut paths);
                }
                history.next_usn = history.next_usn.max(next);
            }
        }
        // Read what each record holds now before taking the lock, so searches don't wait on the disk.
        // A record that can't be read right now is left as it is.
        let mut unreadable = None;
        let states = tree::parents_first(
            usn::touched(&records, since)
                .into_iter()
                .filter_map(|n| match volume.record_state(n) {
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
        *cursor = next;
        Ok(records.len())
    }
}
