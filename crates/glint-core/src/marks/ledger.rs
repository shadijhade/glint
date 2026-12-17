//! The last home: the ledger on this PC, `marks.jsonl` in Glint's data folder, for items whose
//! streams and folder can't be written, and an import's items that weren't there. Held in memory by path in
//! lower case, written at the end of the call that changed it (a call is a moment).

#![deny(clippy::indexing_slicing)]

use super::Transfer;
use crate::said;
use glint_model::cut::Cut;
use glint_model::english;
use glint_model::marks::lines::LEDGER_MAX_BYTES;
use glint_model::marks::{LedgerRead, Line, Marks, Why, read_ledger, write_ledger};
use glint_model::paths::path_key;
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

/// What the file looked like when it was read or written last: its modified time and size.
type Stamp = (SystemTime, u64);

fn stamp_of(path: &Path) -> Option<Stamp> {
    stamp(&std::fs::metadata(path).ok()?)
}

fn stamp(m: &std::fs::Metadata) -> Option<Stamp> {
    Some((m.modified().ok()?, m.len()))
}

/// How long a ledger that was there is looked for again when it isn't, before it counts as gone. Another process
/// swaps its new ledger in with a rename (`crate::write_whole`), and while it does, the name can point at no file
/// for a moment. Read then, the ledger would hold no line, and a save before the next read would write the file
/// without the other process's lines.
const SWAP_GAP: Duration = Duration::from_millis(200);

/// The longest a save waits for another Glint to finish its own save: it holds the lock for one read and one
/// write of the ledger, well under this on any disk.
const LOCK_WAIT: Duration = Duration::from_secs(5);

/// Held while a ledger is read and written: an exclusive open of `marks.jsonl.lock` beside it, so no other Glint
/// can be mid-swap, or write between this one's read and its write. Windows lets go of it when the process ends,
/// so a holder that died leaves no stale lock.
struct Locked {
    /// Kept open while it is held: closing it lets go of the lock.
    _file: std::fs::File,
}

impl Locked {
    /// The lock beside `path`, waited for up to [`LOCK_WAIT`].
    ///
    /// # Errors
    ///
    /// When the lock file can't be made or opened, or stays taken.
    fn take(path: &Path) -> Result<Locked, std::io::Error> {
        let start = Instant::now();
        loop {
            if let Some(locked) = Locked::take_now(path)? {
                return Ok(locked);
            }
            if start.elapsed() >= LOCK_WAIT {
                return Err(std::io::Error::from(std::io::ErrorKind::WouldBlock));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The lock, or None while another Glint holds it.
    ///
    /// # Errors
    ///
    /// When the lock file can't be made or opened.
    fn take_now(path: &Path) -> Result<Option<Locked>, std::io::Error> {
        use std::os::windows::fs::OpenOptionsExt as _;
        let lock = lock_path(path);
        if let Some(folder) = lock.parent() {
            std::fs::create_dir_all(folder)?;
        }
        // No share: another open of it, in this process or another, is refused while it is held.
        match std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(&lock)
        {
            Ok(file) => Ok(Some(Locked { _file: file })),
            Err(error) if held(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// `path`'s lock file: its name with `.lock` after it.
fn lock_path(path: &Path) -> PathBuf {
    let mut lock = path.as_os_str().to_owned();
    lock.push(".lock");
    PathBuf::from(lock)
}

/// Whether `error` is Windows refusing an open of a file that another holds without sharing.
fn held(error: &std::io::Error) -> bool {
    use windows::Win32::Foundation::{ERROR_LOCK_VIOLATION, ERROR_SHARING_VIOLATION};
    let held = [ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION];
    error
        .raw_os_error()
        .is_some_and(|code| held.iter().any(|held| held.0.cast_signed() == code))
}

/// Why the ledger couldn't be saved.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Its file would hold more than is read of it, or already does (a version without the cap wrote it). Writing
    /// would lose lines, so the changes since it was read are dropped.
    #[error("{}", said(english!("The file they're kept in would be bigger than Glint reads."), &[]))]
    TooBig,
    /// Its file is there but couldn't be read when last looked at, so writing it would lose the lines it holds.
    #[error("{}", said(english!("The file they're kept in couldn't be read: {error}"), &[("error", &.error.to_string())]))]
    Unread {
        /// Why the read failed.
        error: Arc<std::io::Error>,
    },
    /// Its file couldn't be written, or removed once it held no line.
    #[error(transparent)]
    Write(#[from] std::io::Error),
}

impl Error {
    /// The kind of I/O error it is: `FileTooLarge` for [`Error::TooBig`].
    #[must_use]
    pub fn kind(&self) -> std::io::ErrorKind {
        match self {
            Error::TooBig => std::io::ErrorKind::FileTooLarge,
            Error::Unread { error } => error.kind(),
            Error::Write(e) => e.kind(),
        }
    }
}

/// What a read of the file gave.
struct FileRead {
    /// The stamp of the file the lines come from; None: it wasn't there.
    stamp: Option<Stamp>,
    lines: Vec<Line>,
    /// It holds more than was read.
    cut: bool,
}

/// What an open of the file that failed does, while another process may be swapping the file in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenFailure {
    /// Look again in a moment.
    Again,
    /// The file was not there for the whole wait: it reads as none.
    Gone,
    /// The error stands.
    Error,
}

/// What an open that failed with `kind` after `waited` of looking does, with the file `was_there` at the last read.
/// Another process swaps its ledger in with a rename (`crate::write_whole`); while it does, the name can point at
/// no file, and Windows can refuse the open ("Access is denied"). Both are looked at again for up to [`SWAP_GAP`]:
/// a file that is there may hold lines this process never read, so a refusal that lasts is kept as an error rather
/// than read as none.
fn open_failure(kind: std::io::ErrorKind, was_there: bool, waited: Duration) -> OpenFailure {
    let patience = if was_there { SWAP_GAP } else { Duration::ZERO };
    match kind {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied if waited < patience => OpenFailure::Again,
        std::io::ErrorKind::NotFound => OpenFailure::Gone,
        _ => OpenFailure::Error,
    }
}

#[cfg(test)]
thread_local! {
    /// Run on each retry of a read in the test that swaps a ledger in, so the rename lands at a known moment.
    static ON_RETRY: std::cell::RefCell<Option<Box<dyn FnMut()>>> = const { std::cell::RefCell::new(None) };
}

/// The file's lines, from at most `max` bytes of it (`read_ledger`: a line cut short is left out), the stamp of the
/// file they come from, and whether it holds more. A file that isn't there holds none, after up to [`SWAP_GAP`] of
/// looking again when it `was_there` at the last read.
///
/// # Errors
///
/// Why a file that is there couldn't be opened or read.
fn read_file(path: &Path, was_there: bool, max: usize) -> std::io::Result<FileRead> {
    let start = Instant::now();
    let f = loop {
        match std::fs::File::open(path) {
            Ok(f) => break f,
            Err(e) => match open_failure(e.kind(), was_there, start.elapsed()) {
                OpenFailure::Again => {
                    #[cfg(test)]
                    if let Some(mut hook) = ON_RETRY.with(|hook| hook.borrow_mut().take()) {
                        hook();
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                OpenFailure::Gone => {
                    return Ok(FileRead {
                        stamp: None,
                        lines: Vec::new(),
                        cut: false,
                    });
                }
                OpenFailure::Error => return Err(e),
            },
        }
    };
    // The open file's, not the path's: a write that lands after the open gives the path another stamp, so the next
    // check reads again.
    let stamp = f.metadata().ok().as_ref().and_then(stamp);
    let mut bytes = Vec::new();
    f.take((max as u64).saturating_add(1)).read_to_end(&mut bytes)?;
    let (lines, cut) = match read_ledger(&bytes, max) {
        LedgerRead::Whole(lines) => (lines, false),
        LedgerRead::Cut { lines, .. } => (lines, true),
    };
    Ok(FileRead { stamp, lines, cut })
}

/// True while the shared ledger holds no line: readers then don't lock it at all.
static SHARED_EMPTY: AtomicBool = AtomicBool::new(false);
/// How many lines of the shared ledger wait for their item (`Why::Away`): a listing reads it to know whether any
/// folder it lists could wake marks.
static SHARED_AWAY: AtomicUsize = AtomicUsize::new(0);
/// The ledger [`shared`] gives. Process-wide, as this PC has one ledger file, which every listing and write reads
/// through.
static SHARED: OnceLock<Mutex<Ledger>> = OnceLock::new();

/// A test's pause inside a save, after it read and before it writes: what to do while it holds the lock.
#[cfg(test)]
struct Hold(Box<dyn FnOnce() + Send>);

#[cfg(test)]
impl std::fmt::Debug for Hold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Hold")
    }
}

/// The marks kept on this PC, by path.
#[derive(Debug)]
pub struct Ledger {
    /// Where it is kept; None: in memory only.
    path: Option<PathBuf>,
    /// By the path without its end separator, in lower case.
    lines: HashMap<String, Line>,
    changed: bool,
    /// Told whether the lines are none (the shared one only).
    flag: Option<&'static AtomicBool>,
    /// How many lines are `Why::Away`, kept right by `open`, `put` and `take`.
    away: usize,
    /// How many of those each folder holds, by [`parent_key`]: what a listing asks without a scan.
    away_dirs: HashMap<String, usize>,
    /// Told that count (the shared one only).
    pub(super) away_flag: Option<&'static AtomicUsize>,
    /// The file as it was when read or written last; None: it wasn't there.
    stamp: Option<Stamp>,
    /// The lines this process changed since its last save, by key: laid over what the file holds whenever it is read
    /// again, so another process's lines are kept and ours win.
    touched: HashMap<String, Touched>,
    /// How many times the file was read (the tests' seam for "didn't read it again").
    reads: usize,
    /// The most of the file that is read, and so the most it is written to hold (`LEDGER_MAX_BYTES`).
    max: usize,
    /// The file holds more than is read of it: writing it would lose what wasn't read.
    cut: bool,
    /// Why the file couldn't be read when last looked at. It may hold any line then, so no save writes it until a
    /// read succeeds.
    unread: Option<Arc<std::io::Error>>,
    /// Lines set aside while their marks go to their items ([`set_aside`](Ledger::set_aside)), by key: no read sees
    /// them, but each save still writes them, so one made meanwhile can't lose a line whose item then isn't marked.
    aside: HashMap<String, Aside>,
    /// A test's pause inside a save, after it read and before it writes.
    #[cfg(test)]
    hold: Option<Hold>,
}

/// A line set aside by a wake, and whether the wake is done with it.
#[derive(Debug)]
struct Aside {
    /// The line, as it was in the file.
    line: Line,
    /// Its marks went to the item, so the next save takes it out of the file while the file still holds it.
    drop: bool,
}

/// A line this process changed since its last save.
#[derive(Debug)]
struct Touched {
    /// What the file held for it when last read; None: no line. A save that fails puts it back.
    was: Option<Line>,
    /// What this process gave it; None: it took the line out.
    now: Option<Line>,
}

fn is_away(line: &Line) -> bool {
    line.why == Some(Why::Away)
}

/// The folder an item's path is in, in lower case and without an end separator.
fn parent_key(path: &str) -> String {
    let t = path.trim_end_matches(['\\', '/']);
    t.rsplit_once(['\\', '/'])
        .map(|(folder, _)| folder.trim_end_matches(['\\', '/']).to_lowercase())
        .unwrap_or_default()
}

impl Ledger {
    /// Reads the file (at most `LEDGER_MAX_BYTES`, `read_ledger`). No file: empty. A file that can't be read gives an
    /// empty ledger whose saves are refused until a read succeeds.
    #[must_use]
    pub fn open(path: Option<PathBuf>) -> Ledger {
        Ledger::open_capped(path, LEDGER_MAX_BYTES)
    }

    /// [`open`](Ledger::open), reading at most `max` bytes of the file and writing it to hold at most as many.
    pub(super) fn open_capped(path: Option<PathBuf>, max: usize) -> Ledger {
        let mut ledger = Ledger {
            path,
            lines: HashMap::new(),
            changed: false,
            flag: None,
            away: 0,
            away_dirs: HashMap::new(),
            away_flag: None,
            stamp: None,
            touched: HashMap::new(),
            reads: 0,
            max,
            cut: false,
            unread: None,
            aside: HashMap::new(),
            #[cfg(test)]
            hold: None,
        };
        ledger.reload();
        ledger
    }

    /// Reads the file and lays what this process changed since its last read over it. A file that can't be read
    /// leaves the lines as they are, and refuses saves until it reads.
    fn reload(&mut self) {
        let Some(path) = self.path.clone() else { return };
        self.reads += 1;
        let read = match read_file(&path, self.stamp.is_some(), self.max) {
            Ok(read) => read,
            Err(error) => {
                self.unread = Some(Arc::new(error));
                return;
            }
        };
        self.unread = None;
        self.stamp = read.stamp;
        self.cut = read.cut;
        self.lines = read.lines.into_iter().map(|l| (path_key(&l.name), l)).collect();
        for (k, touched) in &mut self.touched {
            touched.was = self.lines.get(k).cloned();
            match &touched.now {
                Some(l) => {
                    self.lines.insert(k.clone(), l.clone());
                }
                None => {
                    self.lines.remove(k);
                }
            }
        }
        // The file holds the lines set aside, as each save writes them, and they stay out of sight. A line another
        // write gave the item meanwhile is the file's now, and the aside line is let go, so it can't go back over
        // the newer one. A drop takes its line out for good, and only while the file still holds it.
        let mut gone = Vec::new();
        for (k, aside) in &self.aside {
            match self.lines.get(k) {
                Some(now) if now == &aside.line => {
                    self.lines.remove(k);
                    if aside.drop {
                        gone.push(k.clone());
                    }
                }
                Some(_) => gone.push(k.clone()),
                None if aside.drop => gone.push(k.clone()),
                None => {}
            }
        }
        for k in gone {
            self.aside.remove(&k);
        }
        self.recount();
    }

    /// Counts the waiting lines again, in all and by folder, and tells the flags.
    fn recount(&mut self) {
        self.away = 0;
        self.away_dirs.clear();
        let waiting: Vec<String> = self
            .lines
            .values()
            .filter(|l| is_away(l))
            .map(|l| l.name.clone())
            .collect();
        for name in waiting {
            self.tally(&name, true);
        }
        self.sync();
    }

    /// Reads the file again if another process changed it since, or if the last read failed (a `metadata` call,
    /// nothing more when neither). The shared ledger's own timer calls it once a second (`shared`); `save` calls it
    /// before it writes. Never on the thread that lists a folder.
    pub fn refresh(&mut self) -> bool {
        let changed = self
            .path
            .as_deref()
            .is_some_and(|p| self.unread.is_some() || stamp_of(p) != self.stamp);
        if changed {
            self.reload();
        }
        changed
    }

    /// One waiting line more (`up`) or less for `path`'s folder.
    fn tally(&mut self, path: &str, up: bool) {
        let dir = parent_key(path);
        if up {
            self.away += 1;
            *self.away_dirs.entry(dir).or_default() += 1;
        } else if let Some(n) = self.away_dirs.get_mut(&dir) {
            self.away = self.away.saturating_sub(1);
            *n -= 1;
            if *n == 0 {
                self.away_dirs.remove(&dir);
            }
        }
    }

    /// Whether a line waits for an item right inside `folder`, in any case: no scan of the lines.
    #[must_use]
    pub fn waits_in(&self, folder: &str) -> bool {
        self.away > 0
            && self
                .away_dirs
                .contains_key(&folder.trim_end_matches(['\\', '/']).to_lowercase())
    }

    fn sync(&self) {
        if let Some(flag) = self.flag {
            flag.store(self.lines.is_empty(), Ordering::Relaxed);
        }
        if let Some(flag) = self.away_flag {
            flag.store(self.away, Ordering::Relaxed);
        }
    }

    /// How many lines wait for their item (`Why::Away`).
    #[must_use]
    pub fn away(&self) -> usize {
        self.away
    }

    /// The waiting lines whose item is right inside `folder`, in any case.
    #[must_use]
    pub fn away_in(&self, folder: &str) -> Vec<Line> {
        if !self.waits_in(folder) {
            return Vec::new();
        }
        let want = folder.trim_end_matches(['\\', '/']).to_lowercase();
        self.lines
            .values()
            .filter(|l| is_away(l) && parent_key(&l.name) == want)
            .cloned()
            .collect()
    }

    /// The line for `path`, in any case.
    #[must_use]
    pub fn get(&self, path: &str) -> Option<&Line> {
        self.lines.get(&path_key(path))
    }

    /// Gives `path` these marks (`at` in Unix seconds); empty marks take its line away.
    pub fn put(&mut self, path: &str, marks: &Marks, why: Why, at: i64) {
        let k = path_key(path);
        if marks.is_empty() {
            self.take(path);
            return;
        }
        let rest = self.lines.get(&k).map(|l| l.rest.clone()).unwrap_or_default();
        let line = Line {
            name: path.to_string(),
            marks: marks.clone(),
            at,
            why: Some(why),
            rest,
        };
        self.set(line);
    }

    /// Keeps `line` as it is (its `rest` too) under its own name, if that isn't what is held already.
    fn set(&mut self, line: Line) {
        let k = path_key(&line.name);
        if self.lines.get(&k) != Some(&line) {
            let (was, now) = (self.lines.get(&k).is_some_and(is_away), is_away(&line));
            if was != now {
                self.tally(&line.name, now);
            }
            let lines = &self.lines;
            self.touched
                .entry(k.clone())
                .or_insert_with(|| Touched {
                    was: lines.get(&k).cloned(),
                    now: None,
                })
                .now = Some(line.clone());
            self.lines.insert(k, line);
            self.changed = true;
            self.sync();
        }
    }

    /// Every line under the folder `from` (any depth, by key prefix, so `C:\\a\\b` never reaches `C:\\a\\bc`) goes to
    /// the same place under `to`, moved or copied as `transfer` says. Each keeps its marks, `why`, `at` and `rest`.
    /// Gives how many lines went. The caller saves once.
    pub fn carry_under(&mut self, from: &str, to: &str, transfer: Transfer) -> usize {
        let prefix = path_key(from);
        let to = to.trim_end_matches(['\\', '/']);
        if prefix.is_empty() || prefix == path_key(to) {
            return 0;
        }
        let under: Vec<Line> = self
            .lines
            .iter()
            .filter(|(k, _)| {
                k.strip_prefix(prefix.as_str())
                    .is_some_and(|r| r.starts_with(['\\', '/']))
            })
            .map(|(_, l)| l.clone())
            .collect();
        let count = under.len();
        for line in under {
            // The name's own case below the folder is kept: skip as many chars as the prefix has bytes in lower case.
            let mut seen = 0;
            let below = line
                .name
                .char_indices()
                .find(|&(_, c)| {
                    let done = seen >= prefix.len();
                    seen += c.to_lowercase().map(char::len_utf8).sum::<usize>();
                    done
                })
                .map_or("", |(i, _)| line.name.cut(i..));
            let name = format!("{to}{below}");
            if transfer == Transfer::Move {
                self.take(&line.name);
            }
            self.set(Line { name, ..line });
        }
        count
    }

    /// Takes `path`'s line out, and gives it back.
    pub fn take(&mut self, path: &str) -> Option<Line> {
        let k = path_key(path);
        let line = self.lines.remove(&k);
        if let Some(l) = &line {
            if is_away(l) {
                self.tally(path, false);
            }
            self.touched
                .entry(k)
                .or_insert_with(|| Touched {
                    was: Some(l.clone()),
                    now: None,
                })
                .now = None;
            self.changed = true;
            self.sync();
        }
        line
    }

    /// Takes `path`'s line out of sight, as [`take`](Ledger::take) does, but keeps writing it at each save until
    /// [`drop_aside`](Ledger::drop_aside) drops it or [`restore_aside`](Ledger::restore_aside) puts it back. A save
    /// made meanwhile, by a write its marks go to, then can't lose the line, nor can the process ending before either.
    pub(super) fn set_aside(&mut self, path: &str) -> Option<Line> {
        let k = path_key(path);
        let line = self.lines.remove(&k)?;
        if is_away(&line) {
            self.tally(path, false);
        }
        self.aside.insert(
            k,
            Aside {
                line: line.clone(),
                drop: false,
            },
        );
        self.sync();
        Some(line)
    }

    /// Drops the line set aside for `path` for good. The next save writes the file without it, unless the file holds
    /// another line for it by then, which stays.
    pub(super) fn drop_aside(&mut self, path: &str) {
        let k = path_key(path);
        if let Some(aside) = self.aside.get_mut(&k) {
            aside.drop = true;
            self.changed = true;
        }
    }

    /// Puts the line set aside for `path` back where reads see it, as the file still holds it, unless `path` was given
    /// a line of its own since.
    pub(super) fn restore_aside(&mut self, path: &str) {
        let k = path_key(path);
        let Some(aside) = self.aside.remove(&k) else {
            return;
        };
        let line = aside.line;
        if !self.lines.contains_key(&k) {
            if is_away(&line) {
                self.tally(path, true);
            }
            self.lines.insert(k, line);
            self.sync();
        }
    }

    /// The lines in the ledger, in no set order.
    pub fn lines(&self) -> impl Iterator<Item = &Line> {
        self.lines.values()
    }

    /// Whether the ledger holds no lines.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Writes it if it changed (`write_ledger`, `crate::write_whole`); with no lines the file is removed. If
    /// another process wrote the file since it was read, its lines are read first and this one's changes go over
    /// them (the file is written whole, so a line it holds that we never touched stays).
    ///
    /// # Errors
    ///
    /// [`Error::TooBig`] when the file would hold more than is read of it, or already does. [`Error::Unread`] when the
    /// file is there but can't be read. [`Error::Write`] when the file can't be written, or removed once it has no
    /// line. Any way the changes since the last save are dropped, so what is held is what the file held when last
    /// read: a change said to have failed is never shown as made, nor written by a later save.
    pub fn save(&mut self) -> Result<(), Error> {
        if !self.changed {
            return Ok(());
        }
        // Another Glint reads and writes the file under the lock too: neither can be mid-swap, or write between the
        // other's read and write.
        let _locked = match self.path.clone() {
            Some(path) => match Locked::take(&path) {
                Ok(locked) => Some(locked),
                Err(error) => {
                    self.forget_changes();
                    return Err(error.into());
                }
            },
            None => None,
        };
        self.refresh();
        #[cfg(test)]
        if let Some(Hold(hold)) = self.hold.take() {
            hold();
        }
        if let Some(path) = self.path.clone()
            && let Err(error) = self.write(&path)
        {
            self.forget_changes();
            return Err(error);
        }
        self.changed = false;
        self.touched.clear();
        self.stamp = self.path.as_deref().and_then(stamp_of);
        Ok(())
    }

    /// Writes the lines held to `path` whole, or removes it when there are none.
    ///
    /// # Errors
    ///
    /// [`save`](Ledger::save)'s, before anything is forgotten.
    fn write(&self, path: &Path) -> Result<(), Error> {
        if let Some(error) = &self.unread {
            return Err(Error::Unread {
                error: Arc::clone(error),
            });
        }
        let aside = self
            .aside
            .iter()
            .filter(|(k, aside)| !aside.drop && !self.lines.contains_key(k.as_str()));
        let lines: Vec<Line> = self
            .lines
            .values()
            .chain(aside.map(|(_, aside)| &aside.line))
            .cloned()
            .collect();
        let text = write_ledger(&lines);
        // A file that can't be read back whole would lose its last lines at the next read and save.
        if self.cut || text.len() > self.max {
            return Err(Error::TooBig);
        }
        if text.is_empty() {
            match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            }
        } else {
            if let Some(folder) = path.parent() {
                std::fs::create_dir_all(folder)?;
            }
            crate::write_whole(path, text.as_bytes())?;
        }
        Ok(())
    }

    /// Drops what this process changed since its last save: each line it changed is put back as the file held it
    /// when last read, so what is held is what the file holds even when the file can't be read now.
    fn forget_changes(&mut self) {
        for (k, touched) in std::mem::take(&mut self.touched) {
            match touched.was {
                Some(line) => {
                    self.lines.insert(k, line);
                }
                None => {
                    self.lines.remove(&k);
                }
            }
        }
        // A drop is a change too, so a save that failed leaves the line held, as the file holds it.
        for aside in self.aside.values_mut() {
            aside.drop = false;
        }
        self.changed = false;
        self.recount();
    }

    /// [`save`](Ledger::save) for callers that carry on without the marks being written: the failure is logged.
    pub fn save_or_note(&mut self) {
        if let Err(error) = self.save() {
            crate::crash::note(format_args!("couldn't save the marks ledger: {error}"));
        }
    }
}

/// The one ledger of this PC: `marks.jsonl` in `crate::tools::data_dir()`, read the first time it is asked.
pub fn shared() -> &'static Mutex<Ledger> {
    SHARED.get_or_init(|| {
        let mut ledger = Ledger::open(crate::tools::data_dir().map(|d| d.join("marks.jsonl")));
        ledger.flag = Some(&SHARED_EMPTY);
        ledger.away_flag = Some(&SHARED_AWAY);
        ledger.sync();
        // Its own timer: the file is looked at once a second (a `metadata` call), off every thread that lists, and
        // never waits on the lock: a busy second is skipped.
        crate::spawn_or_note("marks-ledger", || refresh_forever());
        Mutex::new(ledger)
    })
}

/// Looks at the shared ledger's file once a second, for as long as the program runs.
fn refresh_forever() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(1));
        if let Some(Ok(mut l)) = SHARED.get().map(|m| m.try_lock()) {
            l.refresh();
        }
    }
}

/// The shared ledger, only if something has opened it already (a listing must not read its file).
pub(super) fn shared_if_open() -> Option<&'static Mutex<Ledger>> {
    SHARED.get()
}

/// How many lines of the shared ledger wait for their item, answered without its lock.
pub(super) fn shared_away() -> &'static AtomicUsize {
    &SHARED_AWAY
}

/// Whether the shared ledger holds nothing, answered without its lock.
pub(super) fn shared_empty() -> &'static AtomicBool {
    shared();
    &SHARED_EMPTY
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("glint-ledger-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn red() -> Marks {
        Marks {
            label: Some("Red".into()),
            tags: vec!["a".into()],
            comment: None,
        }
    }

    #[test]
    fn the_ledger_puts_gets_in_any_case_takes_and_reads_back_what_it_saved() {
        let d = dir("roundtrip");
        let file = d.join("marks.jsonl");
        let mut l = Ledger::open(Some(file.clone()));
        assert!(l.is_empty());
        l.put("C:\\Docs\\A.txt", &red(), Why::Shut, 7);
        l.put("C:\\Docs\\b.txt", &red(), Why::Away, 8);
        assert_eq!(l.get("c:\\docs\\a.TXT\\").map(|x| x.marks.clone()), Some(red()));
        assert_eq!(l.take("C:\\DOCS\\b.txt").map(|x| x.at), Some(8));
        assert!(l.get("C:\\docs\\b.txt").is_none());
        l.save().unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("{\"glint-ledger\":1}\n"));
        let again = Ledger::open(Some(file));
        let lines: Vec<&Line> = again.lines().collect();
        assert_eq!(lines.len(), 1);
        assert_eq!(
            (lines[0].name.as_str(), lines[0].at, lines[0].why),
            ("C:\\Docs\\A.txt", 7, Some(Why::Shut))
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_emptied_ledger_removes_its_file_and_empty_marks_take_a_line_away() {
        let d = dir("empty");
        let file = d.join("marks.jsonl");
        let mut l = Ledger::open(Some(file.clone()));
        l.put("C:\\a", &red(), Why::Shut, 1);
        l.save().unwrap();
        assert!(file.exists());
        l.put("C:\\a", &Marks::default(), Why::Shut, 2);
        assert!(l.is_empty());
        l.save().unwrap();
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_file_of_rubbish_opens_empty_and_a_ledger_with_no_path_saves_without_error() {
        let d = dir("rubbish");
        let file = d.join("marks.jsonl");
        std::fs::write(&file, b"\xff\xfe not json\n{{{{\n").unwrap();
        assert!(Ledger::open(Some(file)).is_empty());
        let mut l = Ledger::open(None);
        l.put("C:\\a", &red(), Why::Shut, 1);
        assert!(l.save().is_ok());
        assert!(!l.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    fn put_and_save(file: &Path, who: &mut Ledger, name: &str) {
        who.put(name, &red(), Why::Shut, 1);
        who.save().unwrap();
        let _ = file;
    }

    fn names(l: &Ledger) -> Vec<String> {
        let mut v: Vec<String> = l.lines().map(|x| x.name.clone()).collect();
        v.sort();
        v
    }

    /// While another process swaps its ledger in, a read can find no file or be refused ("Access is denied"). Both
    /// are looked at again for the same wait, so a save made then keeps the pending changes. A refusal that lasts
    /// is still an error: the file may hold lines this process never read.
    #[test]
    fn an_open_refused_while_another_process_swaps_the_ledger_in_is_looked_at_again() {
        use std::io::ErrorKind;
        let quick = Duration::from_millis(1);
        let done = SWAP_GAP;
        // The name points at no file for a moment: looked at again, then counted gone.
        assert_eq!(open_failure(ErrorKind::NotFound, true, quick), OpenFailure::Again);
        assert_eq!(open_failure(ErrorKind::NotFound, true, done), OpenFailure::Gone);
        assert_eq!(
            open_failure(ErrorKind::NotFound, false, Duration::ZERO),
            OpenFailure::Gone
        );
        // Windows can refuse the open in that moment: looked at again the same way, then the refusal stands.
        assert_eq!(
            open_failure(ErrorKind::PermissionDenied, true, quick),
            OpenFailure::Again
        );
        assert_eq!(
            open_failure(ErrorKind::PermissionDenied, true, done),
            OpenFailure::Error
        );
        assert_eq!(
            open_failure(ErrorKind::PermissionDenied, false, Duration::ZERO),
            OpenFailure::Error
        );
        // Any other error is not waited on.
        assert_eq!(
            open_failure(ErrorKind::InvalidData, true, Duration::ZERO),
            OpenFailure::Error
        );
    }

    #[test]
    fn two_ledgers_on_one_file_keep_each_others_lines_and_read_them_after_a_refresh() {
        let d = dir("two");
        let file = d.join("marks.jsonl");
        let (mut a, mut b) = (Ledger::open(Some(file.clone())), Ledger::open(Some(file.clone())));
        put_and_save(&file, &mut a, "C:\\one");
        put_and_save(&file, &mut b, "C:\\two");
        assert_eq!(names(&Ledger::open(Some(file.clone()))), ["C:\\one", "C:\\two"]);
        assert_eq!(names(&a), ["C:\\one"]);
        assert!(a.refresh());
        assert_eq!(names(&a), ["C:\\one", "C:\\two"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_ledger_another_process_swaps_in_is_read_whole_not_as_none() {
        let d = dir("swap");
        let file = d.join("marks.jsonl");
        let mut writer = Ledger::open(Some(file.clone()));
        put_and_save(&file, &mut writer, "C:\\one");
        let mut reader = Ledger::open(Some(file.clone()));
        assert_eq!(names(&reader), ["C:\\one"]);
        // The other process's swap: for a moment the name points at no file, then at its new ledger, renamed in
        // whole.
        put_and_save(&file, &mut writer, "C:\\two");
        let new = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();
        let staged = d.join("marks.jsonl.new");
        std::fs::write(&staged, new).unwrap();
        // The rename lands as the read looks again, not on a sleep's luck.
        ON_RETRY.with(|hook| {
            *hook.borrow_mut() = Some(Box::new(move || {
                std::fs::rename(&staged, &file).unwrap();
            }));
        });
        assert!(reader.refresh());
        assert_eq!(names(&reader), ["C:\\one", "C:\\two"]);
        assert!(!reader.refresh(), "its stamp is the swapped-in file's");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A save reads and writes under the lock, so another Glint's save cannot slip between them: it waits, reads
    /// what the other wrote, and keeps both.
    #[test]
    fn a_save_holds_the_lock_and_keeps_the_lines_another_glint_wrote() {
        use std::sync::mpsc;
        let d = dir("save-lock");
        let file = d.join("marks.jsonl");
        let mut seed = Ledger::open(Some(file.clone()));
        put_and_save(&file, &mut seed, "C:\\other");

        // Another Glint is in the middle of its save: it holds the lock and has read the file.
        let mut writer = Ledger::open(Some(file.clone()));
        writer.put("C:\\their", &red(), Why::Shut, 2);
        let (held, in_the_save) = mpsc::channel();
        let (let_go, go) = mpsc::channel();
        writer.hold = Some(Hold(Box::new(move || {
            held.send(()).unwrap();
            go.recv().unwrap();
        })));
        let writing = std::thread::spawn(move || writer.save());

        in_the_save.recv().unwrap();
        assert!(
            Locked::take_now(&file).unwrap().is_none(),
            "the save holds the lock until it wrote"
        );
        // A second Glint saves meanwhile: it waits, and then keeps both lines.
        let mut reader = Ledger::open(Some(file.clone()));
        reader.put("C:\\mine", &red(), Why::Shut, 3);
        let saving = std::thread::spawn(move || reader.save());
        let_go.send(()).unwrap();
        writing.join().unwrap().unwrap();
        saving.join().unwrap().unwrap();
        assert_eq!(names(&Ledger::open(Some(file))), ["C:\\mine", "C:\\other", "C:\\their"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_line_one_took_stays_taken_when_the_other_saves_and_the_last_to_save_wins_a_shared_line() {
        let home = dir("taken");
        let file = home.join("marks.jsonl");
        let mut seed = Ledger::open(Some(file.clone()));
        put_and_save(&file, &mut seed, "C:\\x");
        let (mut one, mut other) = (Ledger::open(Some(file.clone())), Ledger::open(Some(file.clone())));
        one.take("C:\\x");
        one.save().unwrap();
        other.save().unwrap(); // touched nothing: writes nothing
        put_and_save(&file, &mut other, "C:\\y");
        assert_eq!(names(&Ledger::open(Some(file.clone()))), ["C:\\y"]);
        assert_eq!(names(&other), ["C:\\y"]);
        // The same line changed by both: the last to save wins, and the other lines stay.
        let (mut blue, mut green) = (Ledger::open(Some(file.clone())), Ledger::open(Some(file.clone())));
        blue.put(
            "C:\\y",
            &Marks {
                label: Some("Blue".into()),
                ..Marks::default()
            },
            Why::Shut,
            2,
        );
        green.put(
            "C:\\y",
            &Marks {
                label: Some("Green".into()),
                ..Marks::default()
            },
            Why::Shut,
            3,
        );
        green.put("C:\\z", &red(), Why::Shut, 3);
        blue.save().unwrap();
        green.save().unwrap();
        let end = Ledger::open(Some(file));
        assert_eq!(
            end.get("C:\\y").and_then(|x| x.marks.label.clone()).as_deref(),
            Some("Green")
        );
        assert_eq!(names(&end), ["C:\\y", "C:\\z"]);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_file_that_did_not_change_is_not_read_again_and_one_cut_short_keeps_its_whole_lines() {
        let d = dir("reads");
        let file = d.join("marks.jsonl");
        let mut a = Ledger::open(Some(file.clone()));
        put_and_save(&file, &mut a, "C:\\one");
        put_and_save(&file, &mut a, "C:\\two");
        let before = a.reads;
        assert!(!a.refresh() && !a.refresh());
        assert_eq!(a.reads, before, "the file did not change since it was written");
        // Another process cuts the file short in the middle of its last line.
        let text = std::fs::read_to_string(&file).unwrap();
        std::fs::write(&file, text.cut(..text.len() - 12)).unwrap();
        assert!(a.refresh());
        assert_eq!(a.reads, before + 1);
        assert_eq!(a.lines().count(), 1);
        let _ = Ledger::open(Some(file));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file written past what is read of it would lose its last lines at the next read and save.
    #[test]
    fn a_change_that_would_fill_the_file_past_what_is_read_is_refused_and_forgotten() {
        let d = dir("full");
        let file = d.join("marks.jsonl");
        let mut l = Ledger::open_capped(Some(file.clone()), 300);
        put_and_save(&file, &mut l, "C:\\one");
        let before = std::fs::read(&file).unwrap();
        let long = format!("C:\\{}", "x".repeat(300));
        l.put(&long, &red(), Why::Shut, 2);
        l.take("C:\\one");
        assert!(matches!(l.save(), Err(Error::TooBig)));
        assert_eq!(std::fs::read(&file).unwrap(), before, "the file is as it was");
        assert_eq!(names(&l), ["C:\\one"], "what is held is what the file holds");
        put_and_save(&file, &mut l, "C:\\two");
        assert_eq!(names(&Ledger::open_capped(Some(file), 300)), ["C:\\one", "C:\\two"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A save that fails drops the changes it would have written, as one refused as too big does: what is held is
    /// what the file holds, even when the file can't be read again. They stayed, shown as if saved, and went out with
    /// the next save that worked.
    #[test]
    fn a_save_that_fails_forgets_its_changes_and_the_next_save_leaves_them_out() {
        let d = dir("fails");
        let file = d.join("marks.jsonl");
        let mut l = Ledger::open(Some(file.clone()));
        put_and_save(&file, &mut l, "C:\\one");
        let before = std::fs::read(&file).unwrap();
        l.put("C:\\docs\\two", &red(), Why::Away, 2);
        l.take("C:\\one");
        assert_eq!(l.away(), 1);
        // A folder where the file is: it can be neither written nor read.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(matches!(l.save(), Err(Error::Unread { .. })));
        assert_eq!(names(&l), ["C:\\one"], "what is held is what the file held");
        assert!(l.get("C:\\docs\\two").is_none());
        assert_eq!(l.away(), 0);
        assert!(!l.waits_in("C:\\docs"));
        // The file is back as it was: the next save writes its own change and not the one that failed.
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(&file, &before).unwrap();
        put_and_save(&file, &mut l, "C:\\three");
        assert_eq!(names(&Ledger::open(Some(file))), ["C:\\one", "C:\\three"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A ledger file that is there but can't be read may hold any line, so a save is refused until a read succeeds.
    /// The save wrote this process's lines alone over the file, and every line it held was lost.
    #[test]
    fn a_file_that_cannot_be_read_is_never_written_over_and_a_save_after_it_reads_keeps_its_lines() {
        let d = dir("unread");
        let file = d.join("marks.jsonl");
        let mut first = Ledger::open(Some(file.clone()));
        put_and_save(&file, &mut first, "C:\\kept");
        let before = std::fs::read(&file).unwrap();
        // Everyone (S-1-1-0) may replace the file but not read it.
        crate::testing::icacls(&file, &["/deny", "*S-1-1-0:(RD)"]);
        let mut l = Ledger::open(Some(file.clone()));
        l.put("C:\\new", &red(), Why::Shut, 2);
        let refused = l.save();
        crate::testing::icacls(&file, &["/remove:d", "*S-1-1-0"]);
        assert!(
            matches!(&refused, Err(Error::Unread { error }) if error.kind() == std::io::ErrorKind::PermissionDenied),
            "{refused:?}"
        );
        assert_eq!(std::fs::read(&file).unwrap(), before, "the file is as it was");
        assert!(l.get("C:\\new").is_none(), "a refused change is not shown as made");
        put_and_save(&file, &mut l, "C:\\new");
        assert_eq!(names(&Ledger::open(Some(file))), ["C:\\kept", "C:\\new"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A version without the cap could write more than is read: what wasn't read is never written over.
    #[test]
    fn a_file_bigger_than_is_read_is_never_written_over() {
        let d = dir("big");
        let file = d.join("marks.jsonl");
        let mut whole = Ledger::open(Some(file.clone()));
        for n in 0..8 {
            whole.put(&format!("C:\\item{n}"), &red(), Why::Shut, 1);
        }
        whole.save().unwrap();
        let before = std::fs::read(&file).unwrap();
        assert!(before.len() > 300);
        let mut cut = Ledger::open_capped(Some(file.clone()), 300);
        let read = cut.lines().count();
        assert!(read > 0 && read < 8, "{read} lines read");
        cut.take("C:\\item0");
        assert!(matches!(cut.save(), Err(Error::TooBig)));
        assert_eq!(std::fs::read(&file).unwrap(), before, "every line is still in the file");
        assert_eq!(cut.lines().count(), read);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_count_of_waiting_lines_is_right_after_put_take_open_and_a_shut_line_is_not_one() {
        let d = dir("away");
        let file = d.join("marks.jsonl");
        let mut l = Ledger::open(Some(file.clone()));
        assert_eq!(l.away(), 0);
        l.put("C:\\Docs\\a.txt", &red(), Why::Away, 1);
        l.put("C:\\Docs\\b.txt", &red(), Why::Shut, 1);
        l.put("C:\\Other\\c.txt", &red(), Why::Away, 1);
        assert_eq!(l.away(), 2);
        // The same item put again as shut is no longer waiting; as away again, once.
        l.put("C:\\Docs\\a.txt", &red(), Why::Shut, 2);
        assert_eq!(l.away(), 1);
        l.put("C:\\DOCS\\A.txt", &red(), Why::Away, 3);
        l.put("c:\\docs\\a.txt", &red(), Why::Away, 3);
        assert_eq!(l.away(), 2);
        l.take("C:\\Other\\c.txt");
        l.take("C:\\Other\\c.txt");
        assert_eq!(l.away(), 1);
        let names: Vec<String> = l.away_in("c:\\docs\\").into_iter().map(|x| x.name).collect();
        assert_eq!(names, ["c:\\docs\\a.txt"]);
        assert!(l.away_in("C:\\Other").is_empty() && l.away_in("C:\\Docs\\sub").is_empty());
        assert!(l.waits_in("C:\\DOCS\\") && !l.waits_in("C:\\Other") && !l.waits_in("C:\\"));
        l.save().unwrap();
        assert_eq!(Ledger::open(Some(file)).away(), 1);
        let mut shared = Ledger::open(None);
        let count: &'static AtomicUsize = Box::leak(Box::new(AtomicUsize::new(9)));
        shared.away_flag = Some(count);
        shared.put("C:\\a", &red(), Why::Away, 1);
        assert_eq!(count.load(Ordering::Relaxed), 1);
        shared.take("C:\\a");
        assert_eq!(count.load(Ordering::Relaxed), 0);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A line set aside by a wake stays in the file while it is out of sight, but another process may give the item
    /// a newer line meanwhile. A reload must keep that one, or dropping the aside line deletes it at the next save.
    #[test]
    fn a_line_written_while_another_is_set_aside_is_kept_when_it_is_dropped() {
        let d = dir("aside-drop");
        let file = d.join("marks.jsonl");
        let mut seed = Ledger::open(Some(file.clone()));
        put_and_save(&file, &mut seed, "C:\\x");
        let mut l = Ledger::open(Some(file.clone()));
        assert_eq!(l.set_aside("C:\\x").map(|x| x.name), Some("C:\\x".to_string()));
        // Another process gives the item new marks and saves.
        let mut other = Ledger::open(Some(file.clone()));
        other.put(
            "C:\\x",
            &Marks {
                label: Some("Blue".into()),
                ..Marks::default()
            },
            Why::Shut,
            2,
        );
        other.save().unwrap();
        // A refresh sees the change, and the aside line must not hide the newer one.
        assert!(l.refresh());
        l.drop_aside("C:\\x");
        l.save().unwrap();
        let end = Ledger::open(Some(file));
        assert_eq!(
            end.get("C:\\x").and_then(|x| x.marks.label.clone()),
            Some("Blue".to_string()),
            "the newer line was dropped"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The drop takes out only the line it set aside, with no refresh in between. Another process's newer line
    /// stays.
    #[test]
    fn a_line_written_while_another_is_set_aside_is_kept_when_it_is_dropped_without_a_refresh() {
        let d = dir("aside-drop-noread");
        let file = d.join("marks.jsonl");
        let mut seed = Ledger::open(Some(file.clone()));
        put_and_save(&file, &mut seed, "C:\\x");
        let mut l = Ledger::open(Some(file.clone()));
        l.set_aside("C:\\x").unwrap();
        let mut other = Ledger::open(Some(file.clone()));
        other.put(
            "C:\\x",
            &Marks {
                label: Some("Blue".into()),
                ..Marks::default()
            },
            Why::Shut,
            2,
        );
        other.save().unwrap();
        l.drop_aside("C:\\x");
        l.save().unwrap();
        let end = Ledger::open(Some(file));
        assert_eq!(
            end.get("C:\\x").and_then(|x| x.marks.label.clone()),
            Some("Blue".to_string()),
            "the newer line was dropped"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A save that fails forgets the drop with its other changes. The line is held again and written by the next
    /// save, as `save()`'s contract says a failed change is never written later.
    #[test]
    fn a_dropped_aside_line_that_couldnt_be_saved_is_kept_for_the_next_save() {
        let d = dir("aside-fail");
        let file = d.join("marks.jsonl");
        let mut l = Ledger::open(Some(file.clone()));
        put_and_save(&file, &mut l, "C:\\x");
        l.set_aside("C:\\x").unwrap();
        l.drop_aside("C:\\x");
        // A folder where the file is: it can be neither written nor read.
        std::fs::remove_file(&file).unwrap();
        std::fs::create_dir(&file).unwrap();
        assert!(l.save().is_err());
        std::fs::remove_dir(&file).unwrap();
        put_and_save(&file, &mut l, "C:\\y");
        let end = Ledger::open(Some(file));
        assert!(end.get("C:\\x").is_some(), "the dropped line is kept");
        assert!(end.get("C:\\y").is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The same, but the wake puts the aside line back. It must not go over the newer one at the next save.
    #[test]
    fn a_line_written_while_another_is_set_aside_is_kept_when_the_old_one_is_restored() {
        let d = dir("aside-restore");
        let file = d.join("marks.jsonl");
        let mut seed = Ledger::open(Some(file.clone()));
        put_and_save(&file, &mut seed, "C:\\x");
        let mut l = Ledger::open(Some(file.clone()));
        l.set_aside("C:\\x").unwrap();
        let mut other = Ledger::open(Some(file.clone()));
        other.put(
            "C:\\x",
            &Marks {
                label: Some("Blue".into()),
                ..Marks::default()
            },
            Why::Shut,
            2,
        );
        other.save().unwrap();
        assert!(l.refresh());
        l.restore_aside("C:\\x");
        // Another item's change saves the ledger, and the restored line must not go over the newer one.
        l.put("C:\\other", &red(), Why::Shut, 3);
        l.save().unwrap();
        let end = Ledger::open(Some(file));
        assert_eq!(
            end.get("C:\\x").and_then(|x| x.marks.label.clone()),
            Some("Blue".to_string()),
            "the old line came back over the newer one"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Why the marks kept on this PC couldn't be saved is said in the interface's language, as a sentence after
    /// "Couldn't keep the marks on this PC:".
    #[test]
    fn why_the_ledger_was_not_saved_is_said_in_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let unread = Error::Unread {
            error: Arc::new(std::io::ErrorKind::PermissionDenied.into()),
        };
        for error in [Error::TooBig, unread] {
            let said = speaking(Language::Pseudo, || error.to_string());
            assert!(said.starts_with('[') && said.ends_with(']'), "{said}");
        }
    }
}
