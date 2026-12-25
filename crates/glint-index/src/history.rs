//! Answers where a file went. It records renames, moves, deletions, and moves into and out of the Recycle Bin,
//! as the change journal reports them, for 30 days.
//!
//! The journal names each file as it was then and its folder by file reference. A path is assembled from the
//! folders the journal itself names, as they stood at each record, and from the index for the rest. Activity
//! that programs generate on their own files is left out. That covers scratch files created and removed within
//! minutes, a delete that a save immediately undoes, and Windows' folder, `ProgramData`, `AppData`, caches and
//! tool folders. Past the first 50 deletes of a burst in one folder, the rest are only counted, so a build or
//! cleanup doesn't push a month of history out.

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_sign_loss)
)]

use crate::le;
use crate::proto::unix_ms;
use crate::query::contains_folded;
use crate::snapshot::{Checksum, LoadError, Pair};
use crate::tree::{NONE, ROOT, Rec, Tree, make_ref, split_ref};
use crate::usn::{
    REASON_CLOSE, REASON_FILE_CREATE, REASON_FILE_DELETE, REASON_RENAME_NEW_NAME, REASON_RENAME_OLD_NAME, UsnRecord,
};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

/// How many events are kept at most.
pub const MAX_EVENTS: usize = 100_000;
/// How many bytes of events (paths, mostly) are kept at most.
pub const MAX_BYTES: usize = 16 << 20;
/// How long events are kept, in milliseconds.
pub const KEEP_MS: i64 = 30 * 86_400_000;
/// A file created and then deleted or renamed within this time is a program's scratch file.
const SCRATCH_MS: i64 = 10 * 60_000;
/// A delete followed within this time by a new file of the same name in the same place was a save.
const SAVE_MS: i64 = 5_000;
/// Deletes in one folder this close together form a burst. Past `BURST` of them, or `BIN_BURST` in the Recycle
/// Bin where emptying matters most, they are only counted.
const BURST_GAP_MS: i64 = 30_000;
const BURST: u32 = 50;
const BIN_BURST: u32 = 1_000;
/// How far back a folder's delete looks for what was in it.
const FOLD_MS: i64 = 10 * 60_000;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_TEMPORARY: u32 = 0x100;
const MAX_DEPTH: usize = 4096;
/// NTFS's `$Extend` folder, which the index leaves out. A file deleted while still open is first moved into its
/// `$Deleted` folder and removed when the last handle closes.
const EXTEND: u64 = 11;

/// What happened to a file or folder.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// Renamed within the same folder.
    Renamed,
    /// Moved to another folder.
    Moved,
    /// Deleted for good (not to the Recycle Bin).
    Deleted,
    /// Put in the Recycle Bin.
    Recycled,
    /// Taken back out of it.
    Restored,
    /// Deleted from it (emptied).
    Emptied,
}

const KINDS: [Kind; 6] = [
    Kind::Renamed,
    Kind::Moved,
    Kind::Deleted,
    Kind::Recycled,
    Kind::Restored,
    Kind::Emptied,
];

/// One change to a file or folder, or a burst of deletes counted together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// When, Unix ms.
    pub time: i64,
    /// What happened.
    pub kind: Kind,
    /// Whether it is a folder.
    pub dir: bool,
    /// Where it was; for something in the Recycle Bin, its place there.
    pub path: String,
    /// Where it went (renamed, moved, recycled, restored).
    pub to: Option<String>,
    /// For something in the Recycle Bin: where it was before.
    pub was: Option<String>,
    /// Its file reference, to find where it is now: 0 for a burst's count, and on ReFS for an event from before the
    /// drive was last read again (see [`History::forget_files`]).
    pub file: u64,
    /// For a folder deleted with its contents, the number of items that went with it. For a burst, the number
    /// of further deletions in the folder `path`.
    pub items: u32,
    /// Whether this event stands for many deletes in the folder `path`, counted in `items`.
    pub burst: bool,
}

impl Event {
    fn bytes(&self) -> usize {
        64 + self.path.len() + self.to.as_ref().map_or(0, String::len) + self.was.as_ref().map_or(0, String::len)
    }
}

/// Folders' paths as they stood when each journal record was written.
pub struct Paths<'a> {
    tree: &'a Tree,
    letter: char,
    /// The folders the records name: the folder each is in and its name, by file reference.
    dirs: HashMap<u64, (u64, String)>,
    /// Cached resolved folder paths, cleared whenever a directory changes.
    resolved: std::cell::RefCell<HashMap<u64, Option<String>>>,
}

impl std::fmt::Debug for Paths<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Paths")
            .field("letter", &self.letter)
            .finish_non_exhaustive()
    }
}

impl<'a> Paths<'a> {
    /// Starts with no folders named, resolving against `tree` on drive `letter`.
    #[must_use]
    pub fn new(tree: &'a Tree, letter: char) -> Self {
        Paths {
            tree,
            letter,
            dirs: HashMap::new(),
            resolved: std::cell::RefCell::new(HashMap::new()),
        }
    }

    /// How the folders `records` name stood before them: each one's first record says (a rename's
    /// first half names it as it was). The index, being newer, may not know them that way.
    pub fn learn(&mut self, records: &[UsnRecord]) {
        for r in records.iter().filter(|r| r.attrs & FILE_ATTRIBUTE_DIRECTORY != 0) {
            self.dirs.entry(r.file).or_insert_with(|| (r.parent, r.name.clone()));
        }
        self.resolved.get_mut().clear();
    }

    /// A folder's record moves it on to where it is after it; a rename's first half leaves it as
    /// it was.
    fn after(&mut self, r: &UsnRecord) {
        let first_half = r.reason & REASON_RENAME_OLD_NAME != 0 && r.reason & REASON_RENAME_NEW_NAME == 0;
        if r.attrs & FILE_ATTRIBUTE_DIRECTORY != 0 && !first_half {
            self.dirs.insert(r.file, (r.parent, r.name.clone()));
            self.resolved.get_mut().clear();
        }
    }

    /// Resolves `folder` through the cache and passes its path slice to `f` without cloning it.
    fn with_folder<R>(&self, folder: u64, f: impl FnOnce(&str) -> R) -> Option<R> {
        {
            let cache = self.resolved.borrow();
            if let Some(entry) = cache.get(&folder) {
                return entry.as_deref().map(f);
            }
        }
        let computed = self.resolve_folder(folder);
        let result = computed.as_deref().map(f);
        let mut cache = self.resolved.borrow_mut();
        if cache.len() >= 4096 {
            cache.clear();
        }
        cache.insert(folder, computed);
        result
    }

    fn resolve_folder(&self, folder: u64) -> Option<String> {
        // History answers hold text, so an unpaired surrogate in a name shows as U+FFFD.
        let mut names: Vec<Cow<'_, str>> = Vec::new();
        let mut at = folder;
        loop {
            let (number, seq) = split_ref(at);
            if number == u64::from(ROOT) {
                break;
            }
            if number == EXTEND {
                names.push("$Extend".into());
                break;
            }
            if names.len() >= MAX_DEPTH {
                return None;
            }
            if let Some((up, name)) = self.dirs.get(&at) {
                names.push(name.as_str().into());
                at = *up;
                continue;
            }
            // The index's, if the record still holds that folder.
            let rec = self
                .tree
                .rec(u32::try_from(number).ok()?)
                .filter(|r| r.used() && r.dir() && (seq == 0 || r.seq() == seq))?;
            if rec.first_link == NONE {
                return None;
            }
            names.push(self.tree.name(rec.first_link));
            let up = self.tree.link(rec.first_link)?.parent;
            at = make_ref(up, self.tree.rec(up).map_or(0, Rec::seq));
        }
        let mut path = format!("{}:", self.letter);
        for name in names.iter().rev() {
            path.push('\\');
            path.push_str(name);
        }
        if names.is_empty() {
            path.push('\\');
        }
        Some(path)
    }
}

fn join(folder: &str, name: &str) -> String {
    if folder.ends_with('\\') {
        format!("{folder}{name}")
    } else {
        format!("{folder}\\{name}")
    }
}

/// The folder a path is in (`C:\` for what's right in the root).
#[must_use]
pub fn parent_of(path: &str) -> &str {
    match path.rsplit_once('\\') {
        // The root keeps its separator.
        Some((folder, name)) if folder.len() <= 2 => path.strip_suffix(name).unwrap_or(path),
        Some((folder, _)) => folder,
        None => path,
    }
}

fn name_of(path: &str) -> &str {
    path.rsplit('\\').next().unwrap_or(path)
}

fn in_bin(path: &str) -> bool {
    path.split('\\')
        .nth(1)
        .is_some_and(|top| top.eq_ignore_ascii_case("$Recycle.Bin"))
}

/// Where NTFS moves what's deleted while it's still open, until the last handle closes.
fn set_aside(path: &str) -> bool {
    let mut parts = path.split('\\').skip(1);
    parts.next().is_some_and(|p| p.eq_ignore_ascii_case("$Extend"))
        && parts.next().is_some_and(|p| p.eq_ignore_ascii_case("$Deleted"))
}

/// The Recycle Bin's own files right in a user's bin: the `$I…` record beside each item, and its
/// desktop.ini.
fn bin_record(path: &str) -> bool {
    if path.bytes().filter(|&b| b == b'\\').count() != 3 {
        return false;
    }
    let name = name_of(path);
    (name.len() >= 2 && name.as_bytes()[..2].eq_ignore_ascii_case(b"$i")) || name.eq_ignore_ascii_case("desktop.ini")
}

/// Top folders programs keep for themselves.
const ROOT_NOISE: &[&str] = &[
    "windows",
    "programdata",
    "$extend",
    "system volume information",
    "$winreagent",
    "$windows.~bt",
    "$windows.~ws",
    "config.msi",
    "recovery",
];
/// Folders anywhere that hold programs' and tools' own files.
const NOISE: &[&str] = &[
    "temp",
    "tmp",
    "cache",
    "caches",
    "cache2",
    "code cache",
    "gpucache",
    "shadercache",
    "inetcache",
    "crashpad",
    "crashdumps",
    ".cache",
    ".git",
    ".svn",
    ".hg",
    "node_modules",
    "__pycache__",
    ".pytest_cache",
    ".mypy_cache",
    ".ruff_cache",
    ".venv",
    ".gradle",
    ".next",
    ".nuxt",
    ".svelte-kit",
    ".turbo",
    ".parcel-cache",
    ".terraform",
    ".vs",
    ".idea",
];

/// Whether `path` is in a folder that programs keep for themselves: Windows', `ProgramData`, a user's
/// `AppData`, NTFS's own, and cache, temporary and tool folders. Only these locations count, so a user's own
/// folder named Temp is still reported.
fn noise(path: &str) -> bool {
    let Some((dir_part, _)) = path.rsplit_once('\\') else {
        return false;
    };
    let mut in_users = false;
    for (i, part) in dir_part.split('\\').enumerate().skip(1) {
        if i == 1 {
            if ROOT_NOISE.iter().any(|n| part.eq_ignore_ascii_case(n)) {
                return true;
            }
            in_users = part.eq_ignore_ascii_case("users");
        } else if i == 3 && in_users && part.eq_ignore_ascii_case("appdata") {
            return true;
        }
        if NOISE.iter().any(|n| part.eq_ignore_ascii_case(n)) {
            return true;
        }
    }
    false
}

/// Names programs give scratch files, such as Office's `~$…` and `~WRL….tmp`, `.tmp`, an unfinished download
/// and an editor's swap file.
fn scratch_name(name: &str) -> bool {
    const EXTS: &[&str] = &[
        ".tmp",
        ".temp",
        ".crdownload",
        ".part",
        ".partial",
        ".download",
        ".swp",
        ".swx",
    ];
    let b = name.as_bytes();
    name.starts_with('~')
        || name.starts_with(".~")
        || name.starts_with(".#")
        || name.ends_with('~')
        || EXTS
            .iter()
            .any(|ext| b.len() >= ext.len() && b[b.len() - ext.len()..].eq_ignore_ascii_case(ext.as_bytes()))
}

/// The events of one volume, oldest first, and the journal position they are current to.
#[derive(Default)]
pub struct History {
    /// Oldest first.
    events: VecDeque<Event>,
    bytes: usize,
    /// Renames waiting for their second record, with where the file was and when.
    renaming: HashMap<u64, (String, i64)>,
    /// What was made lately: when, by file reference, and in order (to forget it).
    made: HashMap<u64, i64>,
    made_order: VecDeque<(i64, u64)>,
    /// Bursts of deletes going on, by folder (lowercase): when the last delete was, how many there
    /// were, and when the burst's count was put in (once it's past the first ones).
    bursts: HashMap<String, (i64, u32, Option<i64>)>,
    /// The journal it's current to: its id, and the next record's USN.
    pub journal: u64,
    /// The USN of the next journal record to read.
    pub next_usn: i64,
    /// The snapshot the file it was read from was saved beside, until the index is loaded (see
    /// [`History::keep_files_with`]). None for a file in the form that didn't say, and for a history not read from one.
    saved_with: Option<Pair>,
}

// The counts, not the events: a volume's history holds thousands.
impl std::fmt::Debug for History {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("History")
            .field("events", &self.events.len())
            .field("bytes", &self.bytes)
            .field("journal", &self.journal)
            .field("next_usn", &self.next_usn)
            .finish_non_exhaustive()
    }
}

impl History {
    /// Takes in journal records in order. `paths` holds the folders as they stood before the first record.
    pub fn feed(&mut self, records: &[UsnRecord], paths: &mut Paths) {
        for r in records {
            self.take(r, paths);
            paths.after(r);
        }
    }

    fn take(&mut self, r: &UsnRecord, paths: &Paths) {
        let time = unix_ms(r.time);
        self.forget(time);
        let dir = r.attrs & FILE_ATTRIBUTE_DIRECTORY != 0;
        let path = || paths.with_folder(r.parent, |folder| join(folder, &r.name));
        if r.reason & REASON_FILE_CREATE != 0 && !self.made.contains_key(&r.file) {
            self.made.insert(r.file, time);
            self.made_order.push_back((time, r.file));
            if let Some(path) = path() {
                self.saved_over(&path, time);
            }
        }
        // A rename is two records, the old name first and then the new one. The reason stays on the file's
        // next records until it is closed.
        let (old, new) = (
            r.reason & REASON_RENAME_OLD_NAME != 0,
            r.reason & REASON_RENAME_NEW_NAME != 0,
        );
        if old && !new {
            if let Some(path) = path() {
                self.renaming.insert(r.file, (path, time));
            }
        } else if new
            && let Some((from, _)) = self.renaming.remove(&r.file)
            && let Some(to) = path()
        {
            if set_aside(&to) {
                // Deleted while open. NTFS moves it aside first, and the later delete there is NTFS's own.
                let name = name_of(&from).to_string();
                self.deleted(r.file, &name, r.attrs, from, time, dir);
            } else {
                self.saved_over(&to, time);
                self.moved(r, from, to, time, dir);
            }
        }
        if r.reason & REASON_FILE_DELETE != 0
            && r.reason & REASON_CLOSE != 0
            && let Some(path) = path()
        {
            self.deleted(r.file, &r.name, r.attrs, path, time, dir);
        }
    }

    /// Forgets what's past: what was made over `SCRATCH_MS` ago, renames that never got a second
    /// half, and bursts that ended.
    fn forget(&mut self, now: i64) {
        while let Some(&(at, file)) = self.made_order.front() {
            if now - at < SCRATCH_MS {
                break;
            }
            self.made_order.pop_front();
            if self.made.get(&file) == Some(&at) {
                self.made.remove(&file);
            }
        }
        if self.renaming.len() > 1024 {
            self.renaming.retain(|_, (_, at)| now - *at < 60_000);
        }
        if self.bursts.len() > 1024 {
            self.bursts.retain(|_, (at, _, _)| now - *at <= BURST_GAP_MS);
        }
    }

    /// Forgets the file references it holds, once a ReFS drive was read again. There they are numbers of the index's
    /// own, which that read gave out anew, so each may lead to another file now. The events stay, but no longer say
    /// where their files are now, and no record from after is taken for the second half of a rename from before,
    /// for a file recycled before, or for one made lately.
    pub fn forget_files(&mut self) {
        for event in &mut self.events {
            event.file = 0;
        }
        self.renaming.clear();
        self.made.clear();
        self.made_order.clear();
        self.saved_with = None;
    }

    /// Keeps the file references only when a ReFS drive's index was just loaded from the snapshot `loaded` describes,
    /// the history was read from the file saved beside that snapshot, and no index was loaded since. There the
    /// references are numbers of the index's own, saved with the snapshot. Any other snapshot's numbers, and the ones
    /// given out after the save and given out again as the journal is read anew, may lead to other files now, so the
    /// references are forgotten ([`History::forget_files`]).
    pub fn keep_files_with(&mut self, loaded: Pair) {
        if self.saved_with.take() != Some(loaded) {
            self.forget_files();
        }
    }

    fn made_lately(&self, file: u64, now: i64) -> bool {
        self.made.get(&file).is_some_and(|&at| now - at < SCRATCH_MS)
    }

    /// Something new took the place of what was deleted just before: that was a save, not a delete.
    fn saved_over(&mut self, path: &str, now: i64) {
        if self.events.back().is_none_or(|e| now - e.time > SAVE_MS) {
            return;
        }
        let ascii = path.is_ascii();
        let mut lower_buf: Option<String> = None;
        for at in (0..self.events.len()).rev() {
            let e = &self.events[at];
            if now - e.time > SAVE_MS {
                return;
            }
            if e.kind == Kind::Deleted && !e.burst {
                let same = if ascii && e.path.is_ascii() {
                    e.path.eq_ignore_ascii_case(path)
                } else {
                    let lower = lower_buf.get_or_insert_with(|| path.to_lowercase());
                    e.path.to_lowercase() == *lower
                };
                if same {
                    if let Some(gone) = self.events.remove(at) {
                        self.bytes -= gone.bytes();
                    }
                    return;
                }
            }
        }
    }

    fn moved(&mut self, r: &UsnRecord, from: String, to: String, time: i64, dir: bool) {
        if from == to {
            return;
        }
        let (pf, pt) = (parent_of(&from), parent_of(&to));
        let same_folder = if pf.is_ascii() && pt.is_ascii() {
            pf.eq_ignore_ascii_case(pt)
        } else {
            pf.to_lowercase() == pt.to_lowercase()
        };
        let kind = match (in_bin(&from), in_bin(&to)) {
            (false, true) => Kind::Recycled,
            (true, false) => Kind::Restored,
            (true, true) => return,
            (false, false) if same_folder => Kind::Renamed,
            (false, false) => Kind::Moved,
        };
        let scratch = |p: &str| noise(p) || scratch_name(name_of(p));
        let skip = match kind {
            Kind::Renamed | Kind::Moved => scratch(&from) || scratch(&to) || r.attrs & FILE_ATTRIBUTE_TEMPORARY != 0,
            Kind::Recycled => noise(&from),
            _ => noise(&to),
        };
        // What was just made getting its name (a new folder named) isn't news either.
        if skip || (kind == Kind::Renamed && self.made_lately(r.file, time)) {
            return;
        }
        let was = if kind == Kind::Restored {
            self.recycled_from(r.file)
        } else {
            None
        };
        self.push(Event {
            time,
            kind,
            dir,
            path: from,
            to: Some(to),
            was,
            file: r.file,
            items: 0,
            burst: false,
        });
    }

    /// Record `file`, named `name` with `attrs`, was deleted from `path`.
    fn deleted(&mut self, file: u64, name: &str, attrs: u32, path: String, time: i64, dir: bool) {
        let bin = in_bin(&path);
        if self.made_lately(file, time) || (bin && bin_record(&path)) {
            return;
        }
        if !bin && (noise(&path) || scratch_name(name) || attrs & FILE_ATTRIBUTE_TEMPORARY != 0) {
            return;
        }
        let was = if bin { self.recycled_from(file) } else { None };
        let kind = if bin { Kind::Emptied } else { Kind::Deleted };
        let items = if dir { self.fold(&path, time) } else { 0 };
        // A burst of deletes in one folder: past its first ones, they're counted.
        let folder = parent_of(&path).to_string();
        let (last, count, counted) = self
            .bursts
            .get(&folder.to_lowercase())
            .copied()
            .unwrap_or((time, 0, None));
        let (count, counted) = if time - last > BURST_GAP_MS {
            (1, None)
        } else {
            (count + 1, counted)
        };
        let counted = if count > if bin { BIN_BURST } else { BURST } {
            if let Some(at) = counted {
                if let Some(e) = self
                    .events
                    .iter_mut()
                    .rev()
                    .find(|e| e.burst && e.time == at && e.path == folder)
                {
                    e.items += 1 + items;
                }
                Some(at)
            } else {
                self.push(Event {
                    time,
                    kind,
                    dir: true,
                    path: folder.clone(),
                    to: None,
                    was: None,
                    file: 0,
                    items: 1 + items,
                    burst: true,
                });
                Some(time)
            }
        } else {
            self.push(Event {
                time,
                kind,
                dir,
                path,
                to: None,
                was,
                file,
                items,
                burst: false,
            });
            counted
        };
        self.bursts.insert(folder.to_lowercase(), (time, count, counted));
    }

    /// Takes the deletes of what was in folder `path` (just before it went) out of the history: the
    /// folder's own event counts them.
    fn fold(&mut self, path: &str, now: i64) -> u32 {
        let inside = format!("{}\\", path.to_lowercase());
        let mut kept = Vec::new();
        let mut items = 0;
        while self.events.back().is_some_and(|e| now - e.time <= FOLD_MS) {
            let Some(e) = self.events.pop_back() else { break };
            // A burst's count is of what was in its folder: the one deleted, or one inside it.
            let at = if e.burst {
                format!("{}\\", e.path.to_lowercase())
            } else {
                e.path.to_lowercase()
            };
            if matches!(e.kind, Kind::Deleted | Kind::Emptied) && at.starts_with(&inside) {
                self.bytes -= e.bytes();
                items += if e.burst { e.items } else { 1 + e.items };
            } else {
                kept.push(e);
            }
        }
        self.events.extend(kept.into_iter().rev());
        items
    }

    /// Where the file put in the Recycle Bin as `file` came from.
    fn recycled_from(&self, file: u64) -> Option<String> {
        self.events
            .iter()
            .rev()
            .find(|e| e.kind == Kind::Recycled && e.file == file)
            .map(|e| e.path.clone())
    }

    fn push(&mut self, event: Event) {
        let newest = event.time;
        self.bytes += event.bytes();
        self.events.push_back(event);
        while self.events.len() > MAX_EVENTS
            || self.bytes > MAX_BYTES
            || self.events.front().is_some_and(|e| newest - e.time > KEEP_MS)
        {
            let Some(gone) = self.events.pop_front() else { break };
            self.bytes -= gone.bytes();
        }
    }

    /// The newest first: what happened since `since` (Unix ms) with `query` in its paths (any case),
    /// at most `max` of it; and whether more matched.
    #[must_use]
    pub fn find(&self, query: &str, since: i64, max: usize) -> (Vec<&Event>, bool) {
        let query = glint_query::fold(query.trim());
        let matches = |e: &&Event| {
            e.time >= since
                && (query.is_empty()
                    || [Some(&e.path), e.to.as_ref(), e.was.as_ref()]
                        .into_iter()
                        .flatten()
                        .any(|p| contains_folded(p, &query)))
        };
        let mut found: Vec<&Event> = self.events.iter().rev().filter(matches).take(max + 1).collect();
        let limited = found.len() > max;
        found.truncate(max);
        (found, limited)
    }

    /// When the oldest event kept happened.
    #[must_use]
    pub fn oldest(&self) -> Option<i64> {
        self.events.front().map(|e| e.time)
    }

    /// How many events are kept.
    #[must_use]
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// Whether no event is kept.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

const MAGIC: &[u8; 8] = b"SHUIHIS\0";
/// The form written before a history named the snapshot it was saved beside. It is still read.
const UNPAIRED: u32 = 1;
/// The form written now, which names the snapshot it was saved beside.
const PAIRED: u32 = 2;

/// Serializes `history`, saved beside the snapshot `with` describes, into bytes that can be written to disk without
/// holding the history lock. Layout (little-endian): magic, form, a spare u32, the journal id and next USN, the
/// snapshot (its next USN and when it was saved), the count, then each event (time, kind, folder, burst, items, file
/// reference, then its path, where it went and where it was, each a u32 length, `u32::MAX` for none, and UTF-8), and a
/// checksum of everything before it.
#[must_use]
pub fn encode(history: &History, with: Pair) -> Vec<u8> {
    let mut out = Vec::with_capacity(56 + history.bytes);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&PAIRED.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&history.journal.to_le_bytes());
    out.extend_from_slice(&history.next_usn.to_le_bytes());
    out.extend_from_slice(&with.next_usn.to_le_bytes());
    out.extend_from_slice(&with.saved_at.to_le_bytes());
    out.extend_from_slice(&(history.events.len() as u64).to_le_bytes());
    for e in &history.events {
        out.extend_from_slice(&e.time.to_le_bytes());
        out.extend_from_slice(&[
            KINDS
                .iter()
                .position(|k| *k == e.kind)
                .and_then(|at| u8::try_from(at).ok())
                .unwrap_or(0),
            u8::from(e.dir),
            u8::from(e.burst),
            0,
        ]);
        out.extend_from_slice(&e.items.to_le_bytes());
        out.extend_from_slice(&e.file.to_le_bytes());
        for text in [Some(&e.path), e.to.as_ref(), e.was.as_ref()] {
            // A text whose length doesn't fit is left out. No path is that long.
            match text.and_then(|text| Some((u32::try_from(text.len()).ok()?, text))) {
                Some((len, text)) => {
                    out.extend_from_slice(&len.to_le_bytes());
                    out.extend_from_slice(text.as_bytes());
                }
                None => out.extend_from_slice(&u32::MAX.to_le_bytes()),
            }
        }
    }
    let mut sum = Checksum::default();
    sum.update(&out);
    out.extend_from_slice(&sum.finish().to_le_bytes());
    out
}

/// Writes already-encoded history bytes atomically, through a temporary file, a sync and a rename.
///
/// # Errors
///
/// Any error from creating the temporary file, writing and syncing it, or renaming it to `path`.
pub fn write_encoded(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = path.with_extension("hist.tmp");
    let mut file = fs::File::create(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temp, path)
}

/// Reads the history saved at `path`.
///
/// # Errors
///
/// `Io` when the file can't be read, and the error `decode` gives when it isn't a history.
pub fn load(path: &Path) -> Result<History, LoadError> {
    decode(&fs::read(path)?)
}

/// Reads a history that `encode` made, or one in the form before.
///
/// # Errors
///
/// `Format` when `bytes` aren't a history of a form this version reads, `Checksum` when its checksum doesn't match,
/// and `Damaged` when its events don't read.
pub(crate) fn decode(bytes: &[u8]) -> Result<History, LoadError> {
    let bad = || LoadError::Damaged("its events don't read");
    if bytes.len() < 40 || &bytes[..8] != MAGIC {
        return Err(LoadError::Format);
    }
    let paired = match le::u32_at(bytes, 8) {
        Some(UNPAIRED) => false,
        Some(PAIRED) => true,
        _ => return Err(LoadError::Format),
    };
    let end = bytes.len() - 8;
    let mut sum = Checksum::default();
    sum.update(&bytes[..end]);
    if sum.finish().to_le_bytes() != bytes[end..] {
        return Err(LoadError::Checksum);
    }
    let mut at = 16;
    let mut take = |len: usize| -> Result<&[u8], LoadError> {
        let part = bytes[..end].get(at..at + len).ok_or_else(bad)?;
        at += len;
        Ok(part)
    };
    let u32_of = |b: &[u8]| le::u32_at(b, 0).ok_or_else(bad);
    let u64_of = |b: &[u8]| le::u64_at(b, 0).ok_or_else(bad);
    let mut history = History {
        journal: u64_of(take(8)?)?,
        next_usn: u64_of(take(8)?)?.cast_signed(),
        ..Default::default()
    };
    if paired {
        history.saved_with = Some(Pair {
            next_usn: u64_of(take(8)?)?.cast_signed(),
            saved_at: u64_of(take(8)?)?.cast_signed(),
        });
    }
    let count = u64_of(take(8)?)?;
    if count > MAX_EVENTS as u64 {
        return Err(bad());
    }
    for _ in 0..count {
        let time = u64_of(take(8)?)?.cast_signed();
        let flags = take(4)?.to_vec();
        let items = u32_of(take(4)?)?;
        let file = u64_of(take(8)?)?;
        let mut texts = Vec::with_capacity(3);
        for _ in 0..3 {
            let len = u32_of(take(4)?)?;
            texts.push(if len == u32::MAX {
                None
            } else {
                Some(String::from_utf8(take(len as usize)?.to_vec()).map_err(|_| bad())?)
            });
        }
        let kind = *KINDS.get(usize::from(flags[0])).ok_or_else(bad)?;
        let path = texts[0].take().ok_or_else(bad)?;
        let event = Event {
            time,
            kind,
            dir: flags[1] != 0,
            path,
            to: texts[1].take(),
            was: texts[2].take(),
            file,
            items,
            burst: flags[2] != 0,
        };
        history.bytes += event.bytes();
        history.events.push_back(event);
    }
    if at != end {
        return Err(bad());
    }
    Ok(history)
}

#[cfg(test)]
mod tests;
