//! Marks on files and folders (docs/marks.md): a label, tags and a comment, kept in the first of
//! three homes that works: the file's own streams ([`streams`]), `.glint-marks` beside it ([`beside`]),
//! or the ledger on this PC ([`ledger`]). What they hold and the filter are glint-model's ([`glint_model::marks`]).
//!
//! - Reading and writing: [`marks_read`], [`marks_set`], [`marks_put`], [`read`].
//! - Following an item Glint copies or moves: [`carry`].
//! - Every label and tag in use: [`marks_all`].
//! - Out and in: [`export::marks_export_with`], [`import_plan`], [`import_apply`].

pub mod apply;
pub mod beside;
pub mod caps;
pub mod carry;
pub mod export;
pub(crate) mod going;
pub mod import;
pub mod ledger;
pub mod searched;
pub mod settle;
pub mod streams;
pub mod wake;
pub mod xy_find;

pub use apply::{Followed, LastImport, import_take_back, last_import};
pub use export::Format;
pub use glint_model::marks::{Change, Home, Marks, Outcome, Wanted};
pub use import::{
    At, ImportOptions, ImportPlan, ImportReport, LabelPlan, Planned, Progress, import_apply, import_plan,
};
pub use searched::Searched;

use crate::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::marks::{COMMENT_CAP, Label, Line, NotMarked, TAGS_CAP, Why, default_labels, settled, tidy};
use ledger::Ledger;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock};

/// The labels of this PC, handed over by the interface (Settings → Labels); None until it does.
static LABELS: RwLock<Option<Vec<Label>>> = RwLock::new(None);

/// Tells core the PC's labels, so a write settles a 0.16 color tag into the label it is shown as.
pub fn set_labels(labels: Vec<Label>) {
    *LABELS.write().unwrap_or_else(PoisonError::into_inner) = Some(labels);
}

/// The PC's labels: the seven of `default_labels()` until the interface says. A list
/// the person emptied stays empty: no color tag becomes a label then.
pub fn labels() -> Vec<Label> {
    LABELS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .unwrap_or_else(default_labels)
}

/// Every label and tag in use with how many items carry it, most used first, and how many items have a
/// comment: the index's for the drives it covers, with the ledger's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Each label in use, with the number of items that carry it.
    pub labels: Vec<(String, u64)>,
    /// Each tag in use, with the number of items that carry it.
    pub tags: Vec<(String, u64)>,
    /// The number of items that have a comment.
    pub comments: u64,
}

/// A batch bigger than this is read on every core.
const PARALLEL_OVER: usize = 512;

/// What the homes ask about the world, so a test can say a drive has no streams and use a ledger of its own.
struct World<'a> {
    /// Whether the volume of a path keeps named streams.
    streams: &'a (dyn Fn(&Path) -> bool + Sync),
    ledger: &'a Mutex<Ledger>,
    /// For the shared ledger: true while it holds nothing, so reading never locks it then.
    empty: Option<&'static AtomicBool>,
    /// Unix seconds.
    now: i64,
}

impl World<'_> {
    fn ledger(&self) -> MutexGuard<'_, Ledger> {
        self.ledger.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn ledger_empty(&self) -> bool {
        self.empty.is_some_and(|f| f.load(Ordering::Relaxed))
    }
}

/// The world as it is: this PC's volumes, ledger and clock.
fn real<R>(f: impl FnOnce(&World<'_>) -> R) -> R {
    real_with(&caps::has_streams, f)
}

/// [`real`], with `streams` telling whether the volume of a path keeps named streams.
fn real_with<R>(streams: &(dyn Fn(&Path) -> bool + Sync), f: impl FnOnce(&World<'_>) -> R) -> R {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0);
    f(&World {
        streams,
        ledger: ledger::shared(),
        empty: Some(ledger::shared_empty()),
        now,
    })
}

/// How the items whose marks are carried got where they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    /// Copied, so each original stays and keeps its marks.
    Copy,
    /// Moved or renamed, so each original is gone and its marks go with it.
    Move,
}

/// A folder's `.glint-marks` as a batch read it: None when there is none, or why it couldn't be read.
type Sidecar = Result<Option<beside::IndexedBeside>, Arc<std::io::Error>>;

/// The sidecars read in one batch, by folder in lower case: each is looked for once, and `OnceLock` coalesces
/// concurrent Rayon threads so a folder's `.glint-marks` is only opened and parsed once.
type Sidecars = Mutex<HashMap<OsString, Arc<OnceLock<Sidecar>>>>;

fn sidecar(cache: &Sidecars, folder: &Path) -> Arc<OnceLock<Sidecar>> {
    let key = crate::fsx::lowercase(folder.as_os_str());
    let cell = {
        let mut guard = cache.lock().unwrap_or_else(PoisonError::into_inner);
        guard.entry(key).or_insert_with(|| Arc::new(OnceLock::new())).clone()
    };
    cell.get_or_init(|| beside::read_indexed(folder).map_err(Arc::new));
    cell
}

/// The line that a folder's `.glint-marks`, as `side` read it, holds for the item named `name`.
fn line_in<'a>(side: &'a OnceLock<Sidecar>, name: &str) -> Option<&'a Line> {
    side.get()?.as_ref().ok()?.as_ref()?.line(name)
}

/// The folder an item is in and its name; None for a drive's root, a relative name or anything with no name.
fn split(path: &str) -> Option<(PathBuf, String)> {
    let p = Path::new(path.trim_end_matches(['\\', '/']));
    let name = p.file_name()?.to_str()?.to_owned();
    let folder = p.parent()?;
    (!folder.as_os_str().is_empty()).then(|| (folder.to_path_buf(), name))
}

/// The path on the disk a text stands for: itself, unless a name in it has U+FFFD where the disk may hold a lone
/// surrogate. Then the one real path it matches, and none when it matches several or none.
fn real_path(text: &str) -> Option<PathBuf> {
    if !text.contains(char::REPLACEMENT_CHARACTER) {
        return Some(PathBuf::from(text));
    }
    match crate::fsx::real_paths(Path::new(text)).as_slice() {
        [one] => Some(one.clone()),
        _ => None,
    }
}

/// An item's marks as [`find`] reads them.
struct Found {
    /// The marks of the first home that has any.
    marks: Marks,
    /// That home; None when no home has any.
    home: Option<Home>,
    /// Why the `.glint-marks` that may hold the item's marks couldn't be read. The homes after it were read, so
    /// `marks` may not be the item's.
    unread: Option<Arc<std::io::Error>>,
}

impl Found {
    /// The item's marks.
    ///
    /// # Errors
    ///
    /// `NotMarked::Beside` when they aren't known: the `.glint-marks` that may hold them can't be read.
    fn known(self) -> Result<Marks, NotMarked> {
        match self.unread {
            Some(error) => Err(beside_failed(&error)),
            None => Ok(self.marks),
        }
    }
}

/// An item's marks and the home that gave them: the first with anything. A `.glint-marks` that can't be read is
/// passed over and named in [`Found::unread`].
fn find(path: &str, w: &World<'_>, sidecars: &Sidecars) -> Found {
    if let Some(marks) = real_path(path).as_deref().and_then(streams::read) {
        return Found {
            marks: tidy(&marks),
            home: Some(Home::Stream),
            unread: None,
        };
    }
    find_apart(path, w, sidecars)
}

/// [`find`] in the homes after the item's own streams: its folder's `.glint-marks`, then the ledger.
fn find_apart(path: &str, w: &World<'_>, sidecars: &Sidecars) -> Found {
    let unread = if let Some((folder, name)) = split(path) {
        let side = sidecar(sidecars, &folder);
        if let Some(line) = line_in(&side, &name).filter(|l| !l.marks.is_empty()) {
            return Found {
                marks: tidy(&line.marks),
                home: Some(Home::Beside),
                unread: None,
            };
        }
        side.get().and_then(|read| read.as_ref().err()).cloned()
    } else {
        None
    };
    if !w.ledger_empty()
        && let Some(line) = w.ledger().get(path).filter(|l| !l.marks.is_empty())
    {
        return Found {
            marks: tidy(&line.marks),
            home: Some(Home::Ledger),
            unread,
        };
    }
    Found {
        marks: Marks::default(),
        home: None,
        unread,
    }
}

/// What `of` makes of each path's [`find`], in order: a folder's `.glint-marks` is read once.
fn read_each<T: Send>(paths: &[String], w: &World<'_>, of: impl Fn(Found) -> T + Sync) -> Vec<T> {
    let sidecars = Sidecars::default();
    if paths.len() > PARALLEL_OVER {
        use rayon::prelude::*;
        paths.par_iter().map(|p| of(find(p, w, &sidecars))).collect()
    } else {
        paths.iter().map(|p| of(find(p, w, &sidecars))).collect()
    }
}

/// Each path's marks, to show: a `.glint-marks` that can't be read is passed over. What a change starts from is
/// read with [`read_known`].
fn read_all(paths: &[String], w: &World<'_>) -> Vec<Marks> {
    read_each(paths, w, |found| found.marks)
}

/// Each path's marks, or why they aren't known: the `.glint-marks` that may hold them can't be read.
fn read_known(paths: &[String], w: &World<'_>) -> Vec<Result<Marks, NotMarked>> {
    read_each(paths, w, Found::known)
}

/// Where an item's marks would go: its streams when its volume has them, else beside it, else the ledger.
fn home_in(path: &str, streams: &dyn Fn(&Path) -> bool) -> Home {
    if std::fs::symlink_metadata(path).is_ok() && streams(Path::new(path)) {
        Home::Stream
    } else if split(path).is_some_and(|(folder, _)| folder.is_dir()) {
        Home::Beside
    } else {
        Home::Ledger
    }
}

/// Where `path`'s marks would be kept (PLAN 5.4).
#[must_use]
pub fn home_of(path: &str) -> Home {
    home_in(path, &caps::has_streams)
}

/// One folder's sidecar changes in a batch: (name, marks) and the outcomes waiting for it.
struct Group {
    folder: PathBuf,
    changes: Vec<(String, Marks)>,
    /// The outcomes whose marks go in the sidecar, each with whether the sidecar holds a line for its item now.
    waiting: Vec<(usize, bool)>,
    /// The outcomes of items that aren't there, kept in the ledger once the sidecar's line for each is out.
    gone: Vec<usize>,
}

/// A batch's writes as they are gathered: each folder's sidecar changes, made in one go, and the ledger's part.
#[derive(Default)]
struct Batch {
    /// The sidecars read for the batch.
    sidecars: Sidecars,
    groups: Vec<Group>,
    /// Each group's place in `groups`, by its folder in lower case.
    by_folder: HashMap<OsString, usize>,
    /// The paths whose lines go from the ledger.
    ledger_take: Vec<String>,
    /// The outcomes whose marks go in the ledger.
    ledger_put: Vec<usize>,
}

impl Batch {
    /// The group of `folder`'s sidecar changes, made the first time it is asked for.
    fn group(&mut self, folder: &Path) -> &mut Group {
        let key = crate::fsx::lowercase(folder.as_os_str());
        let groups = &mut self.groups;
        let at = *self.by_folder.entry(key).or_insert_with(|| {
            groups.push(Group {
                folder: folder.to_path_buf(),
                changes: Vec::new(),
                waiting: Vec::new(),
                gone: Vec::new(),
            });
            groups.len() - 1
        });
        &mut self.groups[at]
    }

    /// Writes `after`, what `change` makes of the marks of `path` (the batch's `i`th item), into the item's streams,
    /// or gathers it for the item's sidecar or the ledger, and says where the item's marks are kept. `found` is what
    /// [`find`] read of the item.
    ///
    /// When the `.glint-marks` that may hold the item's marks can't be read, they aren't known. Then only whole marks
    /// that the item's own streams take are kept, since the streams are read first. Any other change would start from
    /// marks that may not be the item's, or be hidden behind the line that file holds for the item.
    ///
    /// # Errors
    ///
    /// `NotMarked::Drive` for a drive's root, `Share` for a whole share, `Beside` when the item's marks aren't known,
    /// `TooManyTags` or `LongComment` past a cap, or why the item's streams refused the write where no later home may
    /// keep it.
    fn place(
        &mut self,
        i: usize,
        path: &str,
        found: &Found,
        change: &Change,
        after: Marks,
        w: &World<'_>,
    ) -> Result<(Marks, Home), NotMarked> {
        let Some((folder, name)) = split(path) else {
            return Err(NotMarked::root(Path::new(path)));
        };
        let real = real_path(path);
        if let Some(error) = &found.unread
            && !(matches!(change, Change::Put(_))
                && !after.is_empty()
                && real.as_deref().is_some_and(|p| (w.streams)(p)))
        {
            return Err(beside_failed(error));
        }
        if after.tags.iter().map(|t| t.len() + 1).sum::<usize>() > TAGS_CAP {
            return Err(NotMarked::TooManyTags);
        }
        if after.comment.as_ref().is_some_and(|c| c.len() > COMMENT_CAP) {
            return Err(NotMarked::LongComment);
        }
        if after == found.marks && found.unread.is_none() {
            let home = found.home.unwrap_or_else(|| home_in(path, w.streams));
            return Ok((after, home));
        }
        if let Some(real) = real.as_deref().filter(|p| (w.streams)(p)) {
            match streams::write(real, &after) {
                Ok(()) => {
                    // The stream has it now: no line beside it or on this PC may say otherwise.
                    if line_in(&sidecar(&self.sidecars, &folder), &name).is_some() {
                        self.group(&folder).changes.push((name, Marks::default()));
                    }
                    self.ledger_take.push(path.to_owned());
                    return Ok((after, Home::Stream));
                }
                // A later home would be hidden behind the marks the streams hold, or behind the line of a
                // `.glint-marks` that can't be read.
                Err(e) if found.unread.is_some() || streams::read(real).is_some() => {
                    return Err(e);
                }
                Err(_) => {}
            }
        }
        // Streams that hold marks were written or refused above, so a home found is beside or the ledger.
        let held = found.home == Some(Home::Beside);
        if std::fs::symlink_metadata(path).is_err() {
            // The item isn't there, so nothing is written beside it. A line the sidecar holds for it would hide the
            // ledger's, so that line is taken out first.
            if held {
                let g = self.group(&folder);
                g.changes.push((name, Marks::default()));
                g.gone.push(i);
            } else {
                self.ledger_put.push(i);
            }
            return Ok((after, Home::Ledger));
        }
        let g = self.group(&folder);
        g.changes.push((name, after.clone()));
        g.waiting.push((i, held));
        Ok((after, Home::Beside))
    }

    /// Makes the gathered writes: the sidecars', then the ledger's.
    fn finish(mut self, out: &mut [Outcome], w: &World<'_>) {
        let groups = std::mem::take(&mut self.groups);
        write_beside(groups, out, &mut self.ledger_take, &mut self.ledger_put, w);
        save_ledger(out, &self.ledger_take, &self.ledger_put, w);
    }
}

/// Why a change to an item is refused when its folder's `.glint-marks` gave `error`.
fn beside_failed(error: &std::io::Error) -> NotMarked {
    NotMarked::Beside {
        kind: error.kind(),
        message: error.to_string(),
    }
}

/// Why a change that `refused` kept out of the sidecar can't be kept in the ledger, where the sidecar's line for the
/// item would hide it. None when the folder isn't one, so no sidecar is there to hide it.
fn hidden_by(refused: &beside::Error) -> Option<NotMarked> {
    match refused {
        beside::Error::NotAFolder => None,
        beside::Error::TooBig => Some(NotMarked::BesideTooBig),
        beside::Error::Unreadable(e) | beside::Error::Io(e) => Some(beside_failed(e)),
        beside::Error::Task(e) => Some(NotMarked::Beside {
            kind: std::io::ErrorKind::Other,
            message: e.to_string(),
        }),
    }
}

/// The worker of `marks_set` and `marks_put`: one outcome a path, in order.
fn work(items: Vec<(String, Change)>, w: &World<'_>) -> Vec<Outcome> {
    work_with(items, w, &labels())
}

/// Writes each folder's sidecar changes in one go. Those whose marks the sidecar now holds are taken out of the
/// ledger (`ledger_take`), and the items that aren't there go in it (`ledger_put`). The outcomes waiting for a sidecar
/// that can't be written go to the ledger instead, unless the sidecar holds a line for the item or can't be read to
/// tell. The ledger is read after the sidecar, so that line would hide them, and they are refused.
fn write_beside(
    groups: Vec<Group>,
    out: &mut [Outcome],
    ledger_take: &mut Vec<String>,
    ledger_put: &mut Vec<usize>,
    w: &World<'_>,
) {
    for g in groups {
        let refused = match beside::change(&g.folder, &g.changes, w.now) {
            Ok(()) => {
                ledger_take.extend(g.waiting.iter().map(|&(i, _)| out[i].path.clone()));
                ledger_put.extend(g.gone);
                continue;
            }
            Err(e) => e,
        };
        let why = hidden_by(&refused);
        let unknown = matches!(refused, beside::Error::Unreadable(_));
        let hidden = g.waiting.into_iter().map(|(i, held)| (i, held || unknown));
        for (i, hidden) in hidden.chain(g.gone.into_iter().map(|i| (i, true))) {
            match &why {
                Some(why) if hidden => out[i].after = Err(why.clone()),
                _ => {
                    if let Ok((_, home)) = &mut out[i].after {
                        *home = Home::Ledger;
                    }
                    ledger_put.push(i);
                }
            }
        }
    }
}

/// Applies the ledger's part of a batch: takes `ledger_take`'s paths out and puts the marks of
/// `ledger_put`'s outcomes in, one save.
fn save_ledger(out: &mut [Outcome], ledger_take: &[String], ledger_put: &[usize], w: &World<'_>) {
    if !ledger_put.is_empty() || (!ledger_take.is_empty() && !w.ledger_empty()) {
        let mut ledger = w.ledger();
        for path in ledger_take {
            ledger.take(path);
        }
        for &i in ledger_put {
            if let Ok((marks, _)) = &out[i].after {
                ledger.put(&out[i].path, marks, Why::Shut, w.now);
            }
        }
        // A take that couldn't be written is no loss: the home before it wins when read.
        if let Err(e) = ledger.save() {
            for &i in ledger_put {
                out[i].after = Err(NotMarked::Ledger {
                    kind: e.kind(),
                    message: e.to_string(),
                });
            }
        }
    }
}

/// `work` with the labels given. What is written is `settled`: a file tagged Red in 0.16 gets the
/// label Red and loses the tag. A change that is about the *label* (`Label`, `Paste`) starts from the marks as
/// they are shown, so taking the label off a file whose "label" is a color tag takes that tag off and does not
/// make it the label again; the others start from what the file has (taking a tag off takes that color tag off).
fn work_with(items: Vec<(String, Change)>, w: &World<'_>, labels: &[Label]) -> Vec<Outcome> {
    let mut batch = Batch::default();
    let mut out: Vec<Outcome> = Vec::with_capacity(items.len());
    for (path, change) in items {
        let found = find(&path, w, &batch.sidecars);
        let base = match change {
            Change::Label(_) | Change::Paste(_) => settled(labels, &found.marks),
            _ => found.marks.clone(),
        };
        let after = settled(labels, &change.apply(&base));
        let result = batch.place(out.len(), &path, &found, &change, after, w);
        out.push(Outcome {
            path,
            before: found.marks,
            after: result,
        });
    }
    batch.finish(&mut out, w);
    out
}

/// Each path's marks, for the rows on screen (one per path, in order).
///
/// # Errors
///
/// When the task panics or is stopped.
pub async fn marks_read(paths: Vec<String>) -> Result<Vec<Marks>, JoinError> {
    spawn_blocking(move || real(|w| read_all(&paths, w))).await
}

/// Changes each path's marks, in its home: what each had before, and after with where it is now, or why not.
///
/// # Errors
///
/// When the task panics or is stopped.
pub async fn marks_set(paths: Vec<String>, change: Change) -> Result<Vec<Outcome>, JoinError> {
    spawn_blocking(move || real(|w| work(paths.into_iter().map(|p| (p, change.clone())).collect(), w))).await
}

/// Gives each path exactly these marks (undo, paste, an import's batch).
///
/// # Errors
///
/// When the task panics or is stopped.
pub async fn marks_put(items: Vec<(String, Marks)>) -> Result<Vec<Outcome>, JoinError> {
    spawn_blocking(move || real(|w| work(items.into_iter().map(|(p, m)| (p, Change::Put(m))).collect(), w))).await
}

/// Each path's marks, synchronously (the archive writer): `marks_read`'s twin.
/// A folder's `.glint-marks` is read once a call.
#[must_use]
pub fn read_many(paths: &[String]) -> Vec<Marks> {
    real(|w| read_all(paths, w))
}

/// Changes each path's marks, synchronously: `marks_set`'s and `marks_put`'s twin, one change a path.
/// A folder's `.glint-marks` is written once a call.
#[must_use]
pub fn set_many(items: Vec<(String, Change)>) -> Vec<Outcome> {
    real(|w| work(items, w))
}

/// An item's marks: its streams', else its line beside it, else the ledger's. None known is no marks.
#[must_use]
pub fn read(path: &str) -> Marks {
    real(|w| find(path, w, &Sidecars::default()).marks)
}

/// The index's counts with the ledger's lines added: labels and tags alike in any case are one, shown as first
/// met, most used first and then by name. A tag counts the items labelled its name too, as `tag:` finds them: the
/// index's count of a tag has its own, and an item the index has labelled a tag that only the ledger has is in the
/// index's count of the label (it has no such tag, or the index would have it too).
fn merge(index: &Counts, lines: impl Iterator<Item = Line>) -> Counts {
    fn add(into: &mut Vec<(String, u64)>, seen: &mut HashMap<String, usize>, name: &str, n: u64) {
        if let Some(&i) = seen.get(&name.to_lowercase()) {
            into[i].1 += n;
        } else {
            seen.insert(name.to_lowercase(), into.len());
            into.push((name.to_string(), n));
        }
    }
    let (mut labels, mut tags, mut comments) = (Vec::new(), Vec::new(), index.comments);
    let (mut seen_labels, mut seen_tags) = (HashMap::new(), HashMap::new());
    for (name, n) in &index.labels {
        add(&mut labels, &mut seen_labels, name, *n);
    }
    for (name, n) in &index.tags {
        add(&mut tags, &mut seen_tags, name, *n);
    }
    let lines: Vec<Marks> = lines.map(|line| tidy(&line.marks)).collect();
    for marks in &lines {
        if let Some(l) = &marks.label {
            add(&mut labels, &mut seen_labels, l, 1);
        }
        for t in &marks.tags {
            add(&mut tags, &mut seen_tags, t, 1);
        }
        comments += u64::from(marks.comment.is_some());
    }
    let index_tags: HashSet<String> = index.tags.iter().map(|(name, _)| name.to_lowercase()).collect();
    for (name, n) in &index.labels {
        let name = name.to_lowercase();
        if let Some(&i) = seen_tags.get(&name).filter(|_| !index_tags.contains(&name)) {
            tags[i].1 += n;
        }
    }
    for marks in &lines {
        let Some(label) = marks.label.as_deref().map(str::to_lowercase) else {
            continue;
        };
        if let Some(&i) = seen_tags.get(&label)
            && !marks.tags.iter().any(|t| t.to_lowercase() == label)
        {
            tags[i].1 += 1;
        }
    }
    for v in [&mut labels, &mut tags] {
        v.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
                .then_with(|| a.0.cmp(&b.0))
        });
    }
    Counts { labels, tags, comments }
}

/// One marked item right inside a folder, as the index has it. Never a comment's text: the service sends none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MarkedIn {
    /// The item's name inside the folder.
    pub name: String,
    /// The item's label, when it has one.
    pub label: Option<String>,
    /// The item's tags.
    pub tags: Vec<String>,
    /// It has a comment.
    pub comment: bool,
}

/// The marked items right inside `folder`, from the index's memory (the head's chips, a sort from the index):
/// None where instant search doesn't cover the folder, isn't running, is older than marks, or is still reading
/// some item's marks. The index knows the files' own streams; marks beside the files or in the ledger are added.
///
/// # Errors
///
/// When the task panics or is stopped.
pub async fn marks_in(folder: String) -> Result<Option<Vec<MarkedIn>>, JoinError> {
    spawn_blocking(move || {
        glint_index::client::marks_in(&folder).ok().map(|items| {
            let mut items = items
                .into_iter()
                .map(|c| MarkedIn {
                    name: c.name,
                    label: Some(c.label).filter(|l| !l.is_empty()),
                    tags: c.tags,
                    comment: c.comment,
                })
                .collect();
            real(|w| kept_elsewhere(&folder, &mut items, w));
            items
        })
    })
    .await
}

/// Adds to the index's `items` of `folder` the items it doesn't list whose marks are beside them or in the ledger,
/// in `find`'s order: a file's own streams (the index's) first, then its line beside it, then the ledger's.
fn kept_elsewhere(folder: &str, items: &mut Vec<MarkedIn>, w: &World<'_>) {
    let mut listed: HashSet<String> = items.iter().map(|i| i.name.to_lowercase()).collect();
    let mut add = |name: &str, marks: &Marks| {
        let m = tidy(marks);
        if !m.is_empty() && listed.insert(name.to_lowercase()) {
            items.push(MarkedIn {
                name: name.to_string(),
                label: m.label,
                tags: m.tags,
                comment: m.comment.is_some(),
            });
        }
    };
    for line in beside::read(Path::new(folder)).map(|b| b.lines).unwrap_or_default() {
        add(&line.name, &line.marks);
    }
    if !w.ledger_empty() {
        let bare = |p: &str| p.trim_end_matches(['\\', '/']).to_lowercase();
        let here = bare(folder);
        for line in w.ledger().lines() {
            if let Some((_, name)) = split(&line.name).filter(|(p, _)| p.to_str().is_some_and(|p| bare(p) == here)) {
                add(&name, &line.marks);
            }
        }
    }
}

/// How many items of `folder` have their marks beside them though the drive keeps streams.
///
/// # Errors
///
/// When the task panics or is stopped.
pub async fn marks_beside(folder: String) -> Result<u64, JoinError> {
    spawn_blocking(move || beside::waiting_in(Path::new(&folder))).await
}

/// Moves the marks beside the files of `folder` into the files; how many moved.
///
/// # Errors
///
/// When the `.glint-marks` can't be written once the marks have moved, or the task fails.
pub async fn marks_move_in(folder: String) -> Result<u64, beside::Error> {
    spawn_blocking(move || beside::move_in(Path::new(&folder))).await?
}

/// Every label and tag in use, and how many items have a comment: of what the search `searched` finds, from instant
/// search and the ledger alike, or of every item without one.
///
/// # Errors
///
/// When the task panics or is stopped.
pub async fn marks_all(searched: Option<Searched>) -> Result<Counts, JoinError> {
    spawn_blocking(move || {
        let (hidden, exclude) = searched
            .as_ref()
            .map_or((true, &[][..]), |s| (s.hidden, &s.exclude[..]));
        let index = glint_index::client::marks(hidden, exclude)
            .map(|c| Counts {
                labels: c.labels,
                tags: c.tags,
                comments: c.comments,
            })
            .unwrap_or_default();
        let lines: Vec<Line> = if ledger::shared_empty().load(Ordering::Relaxed) {
            Vec::new()
        } else {
            ledger::shared()
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .lines()
                .cloned()
                .collect()
        };
        merge(&index, found_lines(lines, searched.as_ref()).into_iter())
    })
    .await
}

/// The ledger's lines the search `searched` finds (as it adds them to what the index and fd find), or every one.
fn found_lines(mut lines: Vec<Line>, searched: Option<&Searched>) -> Vec<Line> {
    if let Some(searched) = searched {
        let mut reach = searched::LedgerReach::of(searched);
        lines.retain(|line| reach.finds(&line.name));
    }
    lines
}

/// What the test modules of the marks files share.
#[cfg(test)]
mod testing {
    use super::{Ledger, Marks, World};
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    pub(super) fn world<'a>(ledger: &'a Mutex<Ledger>, streams: &'a (dyn Fn(&Path) -> bool + Sync)) -> World<'a> {
        World {
            streams,
            ledger,
            empty: None,
            now: 1_000,
        }
    }

    pub(super) fn marked(name: &str) -> Marks {
        Marks {
            label: Some(name.into()),
            ..Marks::default()
        }
    }

    pub(super) fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!(
            "{}/../../tests/fixtures/marks/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap_or_default()
    }

    pub(super) fn put(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let p = name.split('/').fold(dir.to_path_buf(), |p, part| p.join(part));
        let _ = std::fs::create_dir_all(p.parent().unwrap_or(dir));
        std::fs::write(&p, bytes).unwrap();
        p
    }
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::testing::{marked, world};
    use super::*;
    use std::fmt::Write as _;
    use std::sync::atomic::AtomicUsize;

    fn none(_: &Path) -> bool {
        false
    }

    /// A folder of the test's own, empty.
    fn folder() -> PathBuf {
        // Process-wide, as tests run at once on threads of this process.
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "glint-marks-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::create_dir_all(&d);
        d
    }

    fn ledger_in(dir: &Path) -> Mutex<Ledger> {
        Mutex::new(Ledger::open(Some(dir.join("marks.jsonl"))))
    }

    fn file(dir: &Path, name: &str) -> String {
        let p = dir.join(name);
        std::fs::write(&p, b"hello").unwrap();
        p.to_string_lossy().into_owned()
    }

    fn label(name: &str) -> Change {
        Change::Label(Some(name.into()))
    }

    fn set(paths: &[&String], change: &Change, w: &World<'_>) -> Vec<Outcome> {
        work(paths.iter().map(|p| ((*p).clone(), change.clone())).collect(), w)
    }

    fn raw(dir: &Path, name: &str, marks: Marks, w: &World<'_>) -> String {
        let a = file(dir, name);
        work_with(vec![(a.clone(), Change::Put(marks))], w, &[]);
        a
    }

    fn tagged(tags: &[&str]) -> Marks {
        Marks {
            tags: tags.iter().map(ToString::to_string).collect(),
            ..Marks::default()
        }
    }

    fn add(tag: &str) -> Change {
        Change::Tags {
            add: vec![tag.into()],
            remove: Vec::new(),
        }
    }

    #[test]
    fn the_pcs_labels_are_the_seven_until_some_are_set() {
        // Not through the shared list: another test may be reading it.
        assert_eq!(labels().len(), default_labels().len());
        assert_eq!(labels()[0].name, "Red");
    }

    #[test]
    fn a_file_tagged_red_in_016_is_written_with_the_label_red_and_loses_the_tag() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &caps::has_streams);
        let a = raw(&dir, "a.txt", tagged(&["Red", "work"]), &w);
        let modified = std::fs::metadata(&a).unwrap().modified().unwrap();
        let out = work_with(vec![(a.clone(), add("x"))], &w, &default_labels());
        let want = Marks {
            label: Some("Red".into()),
            tags: vec!["work".into(), "x".into()],
            comment: None,
        };
        assert_eq!(out[0].before, tagged(&["Red", "work"]));
        assert_eq!(out[0].after.as_ref().map(|(m, _)| m), Ok(&want));
        assert_eq!(read_all(std::slice::from_ref(&a), &w), vec![want]);
        assert_eq!(std::fs::metadata(&a).unwrap().modified().unwrap(), modified);
        if caps::has_streams(Path::new(&a)) {
            // What a 0.16 copy reads: one tag a line, and no color.
            let tags = std::fs::read_to_string(format!("{a}:glint.tags")).unwrap();
            assert_eq!(tags.lines().collect::<Vec<_>>(), ["work", "x"]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_renamed_label_is_what_a_file_with_the_old_color_tag_is_written_with() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let mut labels = default_labels();
        labels[0].name = "Important".into();
        labels[0].was = vec!["Red".into()];
        let a = raw(&dir, "a.txt", tagged(&["red", "work"]), &w);
        work_with(vec![(a.clone(), add("x"))], &w, &labels);
        assert_eq!(read_all(&[a], &w)[0].label.as_deref(), Some("Important"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_tag_that_is_a_label_is_taken_off_as_a_tag_and_the_label_off_never_brings_it_back() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let labels = default_labels();
        // Label(None) on a file whose "label" is a color tag: the color goes, the other tags stay. Written:
        // no label, tags `work`. (It does not become the label again: that is what the person took off.)
        let a_txt = raw(&dir, "a.txt", tagged(&["Red", "work"]), &w);
        let out = work_with(vec![(a_txt.clone(), Change::Label(None))], &w, &labels);
        assert_eq!(out[0].after.as_ref().map(|(m, _)| m), Ok(&tagged(&["work"])));
        // The path of marking.rs's take_label_off: the tag is taken off by name.
        let b_txt = raw(&dir, "b.txt", tagged(&["Red", "work"]), &w);
        let remove = Change::Tags {
            add: Vec::new(),
            remove: vec!["Red".into()],
        };
        let out = work_with(vec![(b_txt.clone(), remove)], &w, &labels);
        assert_eq!(out[0].after.as_ref().map(|(m, _)| m), Ok(&tagged(&["work"])));
        assert_eq!(
            read_all(&[a_txt, b_txt], &w),
            vec![tagged(&["work"]), tagged(&["work"])]
        );
        // A tag `Red` added to a file with no label is the label Red; a new label replaces the old color.
        let c_txt = file(&dir, "c.txt");
        let out = work_with(vec![(c_txt, add("Red"))], &w, &labels);
        assert_eq!(out[0].after.as_ref().map(|(m, _)| m), Ok(&marked("Red")));
        let d_txt = raw(&dir, "d.txt", tagged(&["Red"]), &w);
        let out = work_with(vec![(d_txt, Change::Label(Some("Blue".into())))], &w, &labels);
        assert_eq!(out[0].after.as_ref().map(|(m, _)| m), Ok(&marked("Blue")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_with_a_label_keeps_it_and_its_color_tag_stays_a_tag() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let a = raw(
            &dir,
            "a.txt",
            Marks {
                label: Some("Blue".into()),
                tags: vec!["Red".into()],
                comment: None,
            },
            &w,
        );
        work_with(vec![(a.clone(), add("x"))], &w, &default_labels());
        let read = read_all(&[a], &w);
        assert_eq!(
            (read[0].label.as_deref(), read[0].tags.clone()),
            (Some("Blue"), vec!["Red".to_string(), "x".to_string()])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_label_this_pc_lacks_stays_as_the_file_says_it() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let a = raw(&dir, "a.txt", marked("Pending"), &w);
        work_with(vec![(a.clone(), add("x"))], &w, &default_labels());
        assert_eq!(read_all(&[a], &w)[0].label.as_deref(), Some("Pending"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_indexs_answer_gains_what_is_kept_beside_the_files_and_in_the_ledger_and_a_files_own_wins() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let (beside, both) = (file(&dir, "beside.txt"), file(&dir, "both.txt"));
        set(&[&beside, &both], &label("Blue"), &w);
        let gone = dir.join("gone.txt").to_string_lossy().into_owned();
        work(vec![(gone, Change::Comment(Some("kept on this PC".into())))], &w);
        // The index lists both.txt, whose own stream says Red, and nothing else.
        let red = MarkedIn {
            name: "BOTH.txt".into(),
            label: Some("Red".into()),
            ..MarkedIn::default()
        };
        let mut items = vec![red.clone()];
        kept_elsewhere(&format!("{}\\", dir.display()), &mut items, &w);
        items.sort_by(|a, b| a.name.cmp(&b.name));
        let blue = MarkedIn {
            name: "beside.txt".into(),
            label: Some("Blue".into()),
            ..MarkedIn::default()
        };
        assert_eq!(
            items,
            [
                red,
                blue,
                MarkedIn {
                    name: "gone.txt".into(),
                    comment: true,
                    ..MarkedIn::default()
                }
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn sidecar_text(dir: &Path) -> String {
        std::fs::read_to_string(dir.join(".glint-marks")).unwrap_or_default()
    }

    #[test]
    fn a_label_on_a_file_where_streams_work_goes_in_its_stream_and_leaves_its_dates() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        let l = ledger_in(&dir);
        let w = world(&l, &caps::has_streams);
        let path = file(&dir, "a.txt");
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let out = set(&[&path], &label("Red"), &w);
        assert_eq!(out[0].before, Marks::default());
        assert_eq!(out[0].after, Ok((marked("Red"), Home::Stream)));
        assert_eq!(streams::read(Path::new(&path)), Some(marked("Red")));
        assert_eq!(read_all(std::slice::from_ref(&path), &w), vec![marked("Red")]);
        assert!(!dir.join(".glint-marks").exists());
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), modified);
        assert_eq!(std::fs::read(&path).unwrap(), b"hello");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The text of a name with a lone surrogate stands for the file: its marks are read from and written to its
    /// own streams, not kept in the ledger as they were when the text named nothing.
    #[test]
    fn a_surrogate_name_keeps_its_marks_in_its_own_streams() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        let l = ledger_in(&dir);
        let w = world(&l, &caps::has_streams);
        let (file, _) = crate::testing::surrogate_names(&dir);
        let real = dir.join(&file);
        let text = glint_model::paths::into_text(&real);
        let out = work(vec![(text, Change::Put(marked("Red")))], &w);
        assert_eq!(out[0].after, Ok((marked("Red"), Home::Stream)));
        assert_eq!(streams::read(&real), Some(marked("Red")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn with_no_streams_the_label_goes_in_a_hidden_sidecar_of_one_line() {
        use std::os::windows::fs::MetadataExt;
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let path = file(&dir, "a.txt");
        let out = set(&[&path], &label("Red"), &w);
        assert_eq!(out[0].after, Ok((marked("Red"), Home::Beside)));
        let text = sidecar_text(&dir);
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("{\"glint-marks\":1}"));
        let line: serde_json::Value = serde_json::from_str(lines.next().unwrap_or("")).unwrap();
        let mut keys: Vec<&String> = line.as_object().unwrap().keys().collect();
        keys.sort();
        assert_eq!(keys, ["at", "label", "name"]);
        assert_eq!(
            (line["name"].as_str(), line["label"].as_str(), line["at"].as_i64()),
            (Some("a.txt"), Some("Red"), Some(1_000))
        );
        assert_eq!(lines.next(), None);
        assert_ne!(
            std::fs::metadata(dir.join(".glint-marks")).unwrap().file_attributes() & 2,
            0,
            "hidden"
        );
        assert_eq!(read_all(std::slice::from_ref(&path), &w), vec![marked("Red")]);
        assert!(streams::read(Path::new(&path)).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn three_items_of_a_folder_come_back_in_order_and_five_paths_read_in_order() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let (c_txt, a_txt, b_txt, d_txt) = (
            file(&dir, "c.txt"),
            file(&dir, "a.txt"),
            file(&dir, "b.txt"),
            file(&dir, "d.txt"),
        );
        let gone = dir.join("e.txt").to_string_lossy().into_owned();
        let out = set(&[&c_txt, &a_txt, &b_txt], &label("Red"), &w);
        assert_eq!(
            out.iter().map(|o| o.path.as_str()).collect::<Vec<_>>(),
            [&c_txt, &a_txt, &b_txt]
        );
        assert!(out.iter().all(|o| o.after == Ok((marked("Red"), Home::Beside))));
        let names: Vec<String> = sidecar_text(&dir)
            .lines()
            .skip(1)
            .map(|l| {
                serde_json::from_str::<serde_json::Value>(l).unwrap()["name"]
                    .as_str()
                    .unwrap_or("")
                    .to_string()
            })
            .collect();
        assert_eq!(names, ["a.txt", "b.txt", "c.txt"]);
        let back = read_all(&[a_txt, d_txt, gone, c_txt, b_txt], &w);
        let red = marked("Red");
        assert_eq!(
            back,
            vec![red.clone(), Marks::default(), Marks::default(), red.clone(), red]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn taking_the_marks_off_the_last_marked_item_removes_the_sidecar() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let a = file(&dir, "a.txt");
        set(&[&a], &label("Red"), &w);
        assert!(dir.join(".glint-marks").exists());
        let out = set(&[&a], &Change::Clear, &w);
        assert_eq!(out[0].before, marked("Red"));
        assert!(!dir.join(".glint-marks").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_whose_file_was_deleted_is_gone_after_the_next_write() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let (removed, kept) = (file(&dir, "a.txt"), file(&dir, "b.txt"));
        set(&[&removed, &kept], &label("Red"), &w);
        std::fs::remove_file(&removed).unwrap();
        assert!(sidecar_text(&dir).contains("a.txt"));
        set(&[&kept], &label("Blue"), &w);
        let text = sidecar_text(&dir);
        assert!(!text.contains("a.txt") && text.contains("b.txt"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sidecar_from_a_later_version_keeps_its_version_and_unknown_keys() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let fixture = format!(
            "{}/../../tests/fixtures/marks/later-version.glint-marks",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::copy(fixture, dir.join(".glint-marks")).unwrap();
        let (a, b) = (file(&dir, "a.txt"), file(&dir, "b.txt"));
        let out = set(&[&b], &label("Blue"), &w);
        assert_eq!(out[0].after.as_ref().map(|(_, h)| *h), Ok(Home::Beside));
        let text = sidecar_text(&dir);
        assert_eq!(text.lines().next(), Some("{\"glint-marks\":2}"));
        let a_line = text.lines().find(|l| l.contains("a.txt")).unwrap_or("");
        assert!(
            a_line.contains("\"rating\":4") && a_line.contains("\"color\":\"#ff8800\""),
            "{a_line}"
        );
        assert_eq!(read_all(&[a, b], &w)[1].label.as_deref(), Some("Blue"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_folder_that_cannot_hold_a_sidecar_sends_the_marks_to_the_ledger() {
        let dir = folder();
        std::fs::create_dir(dir.join(".glint-marks")).unwrap();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let a = file(&dir, "a.txt");
        let out = set(&[&a], &label("Red"), &w);
        assert_eq!(out[0].after, Ok((marked("Red"), Home::Ledger)));
        let text = std::fs::read_to_string(dir.join("marks.jsonl")).unwrap();
        assert!(text.starts_with("{\"glint-ledger\":1}\n"), "{text}");
        let line: serde_json::Value = serde_json::from_str(text.lines().nth(1).unwrap_or("")).unwrap();
        assert_eq!(
            (line["path"].as_str(), line["why"].as_str()),
            (Some(a.as_str()), Some("shut"))
        );
        assert_eq!(read_all(&[a], &w), vec![marked("Red")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What it holds isn't known, and a change kept in the ledger would be hidden behind its line for the item once it
    /// can be read again, so the change is refused.
    #[test]
    fn a_sidecar_that_cannot_be_read_keeps_its_lines_and_a_change_beside_it_is_refused() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let (a, b) = (file(&dir, "a.txt"), file(&dir, "b.txt"));
        set(&[&a], &label("Red"), &w);
        set(&[&b], &label("Blue"), &w);
        let sidecar = dir.join(".glint-marks");
        let was = std::fs::read(&sidecar).unwrap();
        // Everyone (S-1-1-0) may delete it but not read it, as on a share where another account wrote it.
        crate::testing::icacls(&sidecar, &["/deny", "*S-1-1-0:(RD)"]);
        let out = set(&[&b], &label("Green"), &w);
        let unreadable = read_all(&[a.clone(), b.clone()], &w);
        crate::testing::icacls(&sidecar, &["/remove:d", "*S-1-1-0"]);
        assert!(
            matches!(
                &out[0].after,
                Err(NotMarked::Beside {
                    kind: std::io::ErrorKind::PermissionDenied,
                    ..
                })
            ),
            "{:?}",
            out[0].after
        );
        assert_eq!(unreadable, [Marks::default(), Marks::default()]);
        assert_eq!(read_all(&[a, b.clone()], &w), [marked("Red"), marked("Blue")]);
        assert!(l.lock().unwrap().get(&b).is_none());
        assert_eq!(std::fs::read(&sidecar).unwrap(), was);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Marks that may be on a line of a `.glint-marks` that can't be read aren't known. A change that starts from
    /// them is refused, and so is one that line would hide: a clear, and whole marks kept beside the item or in the
    /// ledger. A clear, and putting no marks, were taken for changes with nothing to do and said they were made.
    #[test]
    fn a_change_behind_a_sidecar_that_cannot_be_read_is_refused_a_clear_among_them() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let a = file(&dir, "a.txt");
        set(&[&a], &label("Red"), &w);
        let sidecar = dir.join(".glint-marks");
        let was = std::fs::read(&sidecar).unwrap();
        let gone = dir.join("gone.txt").to_string_lossy().into_owned();
        let changes = [
            (a.clone(), Change::Clear),
            (a.clone(), Change::Put(Marks::default())),
            (a.clone(), Change::Label(None)),
            (a.clone(), Change::Put(marked("Blue"))),
            (gone.clone(), Change::Put(marked("Blue"))),
        ];
        // Everyone (S-1-1-0) may delete it but not read it, as on a share where another account wrote it.
        crate::testing::icacls(&sidecar, &["/deny", "*S-1-1-0:(RD)"]);
        let out: Vec<Outcome> = changes.into_iter().flat_map(|change| work(vec![change], &w)).collect();
        crate::testing::icacls(&sidecar, &["/remove:d", "*S-1-1-0"]);
        for o in &out {
            assert!(
                matches!(
                    &o.after,
                    Err(NotMarked::Beside {
                        kind: std::io::ErrorKind::PermissionDenied,
                        ..
                    })
                ),
                "{}: {:?}",
                o.path,
                o.after
            );
        }
        assert_eq!(read_all(&[a, gone], &w), [marked("Red"), Marks::default()]);
        assert!(l.lock().unwrap().is_empty());
        assert_eq!(std::fs::read(&sidecar).unwrap(), was);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Where the drive keeps streams, whole marks go in the item's own streams, which are read before its folder's
    /// `.glint-marks`, even when that file can't be read. A change that starts from the item's marks is refused, as
    /// they may be on a line there, and so is a clear, which that line would show through. A label was written to
    /// the streams, hiding the line's tag for good, and a clear said it was made.
    #[test]
    fn behind_a_sidecar_that_cannot_be_read_only_whole_marks_go_in_the_streams() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        let ledger = ledger_in(&dir);
        let (labelled, cleared, put) = (file(&dir, "a.txt"), file(&dir, "b.txt"), file(&dir, "c.txt"));
        let red = Marks {
            label: Some("Red".into()),
            tags: vec!["x".into()],
            comment: None,
        };
        let beside: Vec<(String, Change)> = [&labelled, &cleared, &put]
            .into_iter()
            .map(|p| (p.clone(), Change::Put(red.clone())))
            .collect();
        work(beside, &world(&ledger, &none));
        let w = world(&ledger, &caps::has_streams);
        let sidecar = dir.join(".glint-marks");
        crate::testing::icacls(&sidecar, &["/deny", "*S-1-1-0:(RD)"]);
        let label_out = set(&[&labelled], &label("Blue"), &w);
        let clear_out = set(&[&cleared], &Change::Clear, &w);
        let put_out = work(vec![(put.clone(), Change::Put(marked("Blue")))], &w);
        crate::testing::icacls(&sidecar, &["/remove:d", "*S-1-1-0"]);
        for refused in [&label_out[0].after, &clear_out[0].after] {
            assert!(matches!(refused, Err(NotMarked::Beside { .. })), "{refused:?}");
        }
        assert_eq!(put_out[0].after, Ok((marked("Blue"), Home::Stream)));
        assert_eq!(
            read_all(&[labelled, cleared, put], &w),
            [red.clone(), red, marked("Blue")]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The ledger is read after the sidecar, so a change the sidecar can't take is kept there only for an item the
    /// sidecar holds no line for. A change to one it holds a line for is refused, a clear among them.
    #[test]
    fn a_change_a_read_only_sidecar_holds_a_line_for_is_refused_and_another_goes_to_the_ledger() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let (a, b, green) = (file(&dir, "a.txt"), file(&dir, "b.txt"), file(&dir, "c.txt"));
        set(&[&a], &label("Red"), &w);
        // A line that stays, so taking a's out rewrites the file rather than deleting it.
        set(&[&green], &label("Green"), &w);
        let sidecar = dir.join(".glint-marks");
        let writable = std::fs::metadata(&sidecar).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&sidecar, read_only).unwrap();
        let out = set(&[&a, &b], &label("Blue"), &w);
        let cleared = set(&[&a], &Change::Label(None), &w);
        let seen = read_all(&[a.clone(), b, green], &w);
        std::fs::set_permissions(&sidecar, writable).unwrap();
        for refused in [&out[0].after, &cleared[0].after] {
            assert!(matches!(refused, Err(NotMarked::Beside { .. })), "{refused:?}");
        }
        assert_eq!(out[1].after, Ok((marked("Blue"), Home::Ledger)));
        assert_eq!(seen, [marked("Red"), marked("Blue"), marked("Green")]);
        assert!(l.lock().unwrap().get(&a).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_a_sidecar_past_its_caps_holds_a_line_for_is_refused_and_another_goes_to_the_ledger() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let (a, b) = (file(&dir, "a.txt"), file(&dir, "b.txt"));
        // The item's line is read, and the lines after the cap aren't.
        let mut text = String::from("{\"glint-marks\":1}\n{\"name\":\"a.txt\",\"label\":\"Red\",\"at\":5}\n");
        for n in 0..glint_model::marks::lines::BESIDE_MAX_LINES {
            writeln!(text, "{{\"name\":\"gone {n}.txt\",\"label\":\"Red\"}}").unwrap();
        }
        std::fs::write(dir.join(".glint-marks"), &text).unwrap();
        let out = set(&[&a, &b], &label("Blue"), &w);
        assert_eq!(out[0].after, Err(NotMarked::BesideTooBig));
        assert_eq!(out[1].after, Ok((marked("Blue"), Home::Ledger)));
        assert_eq!(read_all(&[a.clone(), b], &w), [marked("Red"), marked("Blue")]);
        assert!(l.lock().unwrap().get(&a).is_none());
        assert_eq!(std::fs::read_to_string(dir.join(".glint-marks")).unwrap(), text);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A change to an item that isn't there is kept in the ledger, and the line beside it, which would hide it until
    /// the next write of the sidecar, goes first.
    #[test]
    fn a_change_to_an_item_that_is_gone_takes_its_line_beside_out_and_shows() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let (a, b) = (file(&dir, "a.txt"), file(&dir, "b.txt"));
        set(&[&a, &b], &label("Red"), &w);
        std::fs::remove_file(&a).unwrap();
        let out = set(&[&a], &label("Blue"), &w);
        assert_eq!(out[0].after, Ok((marked("Blue"), Home::Ledger)));
        assert_eq!(read_all(&[a.clone(), b.clone()], &w), [marked("Blue"), marked("Red")]);
        file(&dir, "a.txt");
        assert_eq!(read_all(&[a], &w), [marked("Blue")]);
        assert!(!sidecar_text(&dir).contains("a.txt"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_items_marks_wait_on_this_pc_and_make_no_file_where_streams_work() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        let l = ledger_in(&dir);
        let w = world(&l, &caps::has_streams);
        let gone = dir.join("gone.txt").to_string_lossy().into_owned();
        let out = set(&[&gone], &label("Red"), &w);
        assert_eq!(out[0].after, Ok((marked("Red"), Home::Ledger)));
        assert!(!Path::new(&gone).exists());
        assert_eq!(read_all(std::slice::from_ref(&gone), &w), vec![marked("Red")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_mark_is_in_one_place_and_the_stream_wins_over_a_line_that_says_otherwise() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        let l = ledger_in(&dir);
        let a = file(&dir, "a.txt");
        set(&[&a], &label("Beside"), &world(&l, &none));
        l.lock().unwrap().put(&a, &marked("Ledger"), Why::Shut, 1);
        assert!(sidecar_text(&dir).contains("Beside"));
        let w = world(&l, &caps::has_streams);
        let out = set(&[&a], &label("Stream"), &w);
        assert_eq!(out[0].after, Ok((marked("Stream"), Home::Stream)));
        assert!(!dir.join(".glint-marks").exists());
        assert!(l.lock().unwrap().get(&a).is_none());
        // A line written by hand beside a file whose streams have marks says nothing.
        beside::change(&dir, &[("a.txt".into(), marked("Other"))], 5).unwrap();
        assert_eq!(read_all(&[a], &w), vec![marked("Stream")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn marks_in_streams_that_cannot_be_written_are_an_error_and_nothing_goes_beside() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        let l = ledger_in(&dir);
        let w = world(&l, &caps::has_streams);
        let a = file(&dir, "a.txt");
        set(&[&a], &label("Red"), &w);
        let writable = std::fs::metadata(&a).unwrap().permissions();
        let mut read_only = writable.clone();
        read_only.set_readonly(true);
        std::fs::set_permissions(&a, read_only).unwrap();
        let out = set(&[&a], &label("Blue"), &w);
        std::fs::set_permissions(&a, writable).unwrap();
        assert!(out[0].after.is_err(), "{:?}", out[0].after);
        assert!(!dir.join(".glint-marks").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tags_set_and_tags_read_work_as_they_did_through_the_homes() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        let a = file(&dir, "a.txt");
        let failed = crate::host::async_runtime::block_on(crate::tags::tags_set(
            vec![a.clone()],
            vec!["Work".into(), "Red".into()],
            vec![],
        ))
        .unwrap();
        assert_eq!(failed, Vec::<(String, NotMarked)>::new());
        // A color tag is a label from 0.17: it leaves `glint.tags` for `glint.label`.
        assert_eq!(crate::tags::read(Path::new(&a)), ["Work"]);
        assert_eq!(read(&a).label.as_deref(), Some("Red"));
        crate::host::async_runtime::block_on(crate::tags::tags_set(vec![a.clone()], vec![], vec!["work".into()]))
            .unwrap();
        assert_eq!(crate::tags::read(Path::new(&a)), Vec::<String>::new());
        let b = file(&dir, "b.txt");
        std::fs::write(format!("{b}:glint.tags"), "Hand\nMade\n").unwrap();
        let read = crate::host::async_runtime::block_on(crate::tags::tags_read(vec![a, b])).unwrap();
        assert_eq!(
            read,
            vec![Vec::<String>::new(), vec!["Hand".to_string(), "Made".to_string()]]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_comment_over_the_cap_is_refused_with_words_and_kept_nowhere() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let a = file(&dir, "a.txt");
        let out = set(&[&a], &Change::Comment(Some("x".repeat(COMMENT_CAP + 1))), &w);
        assert!(out[0].after == Err(NotMarked::LongComment), "{:?}", out[0].after);
        assert_eq!(read_all(&[a], &w), vec![Marks::default()]);
        assert!(!dir.join(".glint-marks").exists() && l.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_drive_or_a_share_itself_cannot_be_marked() {
        let dir = folder();
        let l = ledger_in(&dir);
        let [drive, share] = ["C:\\", "\\\\nas\\photos"].map(String::from);
        let out = set(&[&drive, &share], &label("Red"), &world(&l, &none));
        assert_eq!(out[0].after, Err(NotMarked::Drive));
        assert_eq!(out[1].after, Err(NotMarked::Share));
        assert!(read("C:\\").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn put_gives_exactly_the_marks_named_and_putting_the_before_back_is_undo() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let a = file(&dir, "a.txt");
        let first = Marks {
            label: Some("Old".into()),
            tags: vec!["t".into()],
            comment: Some("c".into()),
        };
        work(vec![(a.clone(), Change::Put(first.clone()))], &w);
        let new = Marks {
            label: Some("a\nb".into()),
            tags: vec![],
            comment: None,
        };
        let out = work(vec![(a.clone(), Change::Put(new))], &w);
        assert_eq!(out[0].before, first);
        assert_eq!(out[0].after, Ok((marked("a b"), Home::Beside)));
        assert_eq!(read_all(std::slice::from_ref(&a), &w), vec![marked("a b")]);
        work(vec![(a.clone(), Change::Put(out[0].before.clone()))], &w);
        assert_eq!(read_all(&[a], &w), vec![first]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_change_that_changes_nothing_writes_nothing() {
        let dir = folder();
        if !caps::has_streams(&dir) {
            return;
        }
        let l = ledger_in(&dir);
        let w = world(&l, &caps::has_streams);
        let a = file(&dir, "a.txt");
        set(&[&a], &label("Red"), &w);
        let stream = format!("{a}:glint.label");
        let bytes = std::fs::read(&stream).unwrap();
        let out = set(&[&a], &label("Red"), &w);
        assert_eq!(std::fs::read(&stream).unwrap(), bytes);
        assert_eq!(out[0].after, Ok((marked("Red"), Home::Stream)));
        assert_eq!(out[0].before, marked("Red"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn six_hundred_paths_mostly_missing_answer_six_hundred_in_order() {
        let dir = folder();
        let l = ledger_in(&dir);
        let w = world(&l, &none);
        let a = file(&dir, "a.txt");
        set(&[&a], &label("Red"), &w);
        let mut paths: Vec<String> = (0..599)
            .map(|i| dir.join(format!("missing-{i}.txt")).to_string_lossy().into_owned())
            .collect();
        paths.push(a);
        let read = read_all(&paths, &w);
        assert_eq!(read.len(), 600);
        assert!(read[..599].iter().all(Marks::is_empty));
        assert_eq!(read[599], marked("Red"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn homes_are_told_by_the_volume_and_folder() {
        let dir = folder();
        let a = file(&dir, "a.txt");
        if caps::has_streams(Path::new(&a)) {
            assert_eq!(home_of(&a), Home::Stream);
        }
        assert_eq!(home_of(&dir.join("nope").join("x.txt").to_string_lossy()), Home::Ledger);
        assert_eq!(home_in(&a, &none), Home::Beside);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn counts_join_the_ledger_in_any_case_most_used_first() {
        let line = |label: &str, tags: &[&str], comment: bool| Line {
            name: "x".into(),
            marks: Marks {
                label: Some(label.into()),
                tags: tags.iter().map(ToString::to_string).collect(),
                comment: comment.then(|| "c".to_string()),
            },
            ..Line::default()
        };
        let lines = vec![
            line("Red", &["Work", "b"], true),
            line("red", &["work"], false),
            line("Blue", &["B", "a"], true),
        ];
        let counts = merge(&Counts::default(), lines.into_iter());
        assert_eq!(counts.labels, [("Red".to_string(), 2), ("Blue".to_string(), 1)]);
        assert_eq!(
            counts.tags,
            [("b".to_string(), 2), ("Work".to_string(), 2), ("a".to_string(), 1)]
        );
        assert_eq!(counts.comments, 2);
        let index = Counts {
            labels: vec![("blue".into(), 5)],
            tags: vec![],
            comments: 3,
        };
        let joined = merge(&index, [line("Blue", &[], false)].into_iter());
        assert_eq!((joined.labels, joined.comments), (vec![("blue".to_string(), 6)], 3));
    }

    /// `tag:x` finds an item labelled x too, so its count does: the ledger's labels add to a tag the index or the
    /// ledger has, and the index's items labelled a tag only the ledger has add to it. A label no item has as a tag
    /// is no tag.
    #[test]
    fn a_tag_counts_the_items_labelled_its_name() {
        let line = |label: &str, tags: &[&str]| Line {
            name: "x".into(),
            marks: Marks {
                label: (!label.is_empty()).then(|| label.into()),
                tags: tags.iter().map(ToString::to_string).collect(),
                comment: None,
            },
            ..Line::default()
        };
        let index = Counts {
            labels: vec![("Work".into(), 4), ("Home".into(), 2), ("Blue".into(), 1)],
            // The index's count of work already has its items labelled Work.
            tags: vec![("work".into(), 5)],
            comments: 0,
        };
        let lines = [
            line("work", &[]),
            line("Work", &["work"]),
            line("", &["home"]),
            line("home", &[]),
            line("Red", &[]),
        ];
        let counts = merge(&index, lines.into_iter());
        assert_eq!(
            counts.tags,
            [("work".to_string(), 7), ("home".to_string(), 4)],
            "work: 5 in the index, 2 lines; home: 1 tagged and 1 labelled line, 2 labelled in the index"
        );
    }

    /// The ledger's lines are counted by the rules a search adds them by: under a searched drive, and not hidden or
    /// excluded unless the search shows them.
    #[test]
    fn the_ledgers_lines_are_counted_as_a_search_finds_them() {
        let line = |name: &str| Line {
            name: name.into(),
            marks: Marks {
                tags: vec!["work".into()],
                ..Marks::default()
            },
            ..Line::default()
        };
        let lines = vec![
            line(r"Z:\Data\x.zip\a.txt"),
            line(r"Z:\Data\.cache\x.zip\b.txt"),
            line(r"Z:\Data\node_modules\x.zip\c.txt"),
            line(r"\\server\share\d.txt"),
        ];
        let tags = |searched: Option<Searched>| {
            merge(
                &Counts::default(),
                found_lines(lines.clone(), searched.as_ref()).into_iter(),
            )
            .tags
        };
        let searched = |hidden: bool, exclude: &[&str]| {
            Some(Searched {
                roots: vec![r"Z:\".to_string()],
                hidden,
                exclude: exclude.iter().map(ToString::to_string).collect(),
            })
        };
        let work = |n: u64| vec![("work".to_string(), n)];
        assert_eq!(tags(None), work(4));
        assert_eq!(tags(searched(true, &[])), work(3));
        assert_eq!(tags(searched(false, &[])), work(2));
        assert_eq!(tags(searched(false, &["node_modules"])), work(1));
        assert_eq!(tags(searched(true, &["data"])), Vec::new());
    }

    /// What reading marks from the files costs: the marks of 200 rows none marked,
    /// beside what 0.16 read for them (its tags stream alone: one open, which fails), and every mark of a folder of
    /// 10,000, none marked and all three each. Run in release:
    /// `cargo test --release -p glint-core marks::tests::measure_reads -- --ignored --nocapture`. The files are made
    /// in the temporary folder: `TMP=<folder>` measures another drive (a drive's filters cost a lot here, so the two
    /// reads are timed in turns, in the same folder, and the comparison is what counts).
    #[test]
    #[ignore = "a measurement; prints"]
    fn measure_reads_for_rows_and_a_whole_folder() {
        fn median(mut v: Vec<f64>) -> f64 {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        }
        let marks_now = |paths: &[String]| drop(read_many(paths));
        let tags_016 = |paths: &[String]| paths.iter().for_each(|p| drop(crate::tags::read(Path::new(p))));
        let once = |f: &dyn Fn(&[String]), paths: &[String]| {
            let t = std::time::Instant::now();
            f(paths);
            t.elapsed().as_secs_f64() * 1000.0
        };
        let time = |paths: &[String]| {
            marks_now(paths);
            median((0..11).map(|_| once(&marks_now, paths)).collect())
        };
        let dir = folder();
        let paths: Vec<String> = (0..10_000).map(|i| file(&dir, &format!("f{i:05}.txt"))).collect();
        let rows = &paths[..200];
        marks_now(rows);
        tags_016(rows);
        let (mut now, mut then) = (Vec::new(), Vec::new());
        for _ in 0..11 {
            now.push(once(&marks_now, rows));
            then.push(once(&tags_016, rows));
        }
        let (now, then) = (median(now), median(then));
        println!(
            "200 rows, none marked: {now:.2} ms; 0.16's tags alone {then:.2} ms; {:+.2} ms",
            now - then
        );
        println!("10,000, none marked: {:.1} ms", time(&paths));
        let all = Marks {
            label: Some("Red".into()),
            tags: vec!["work".into(), "netplan".into()],
            comment: Some("mode 4\nLACP".into()),
        };
        for p in &paths {
            streams::write(Path::new(p), &all).unwrap();
        }
        println!("10,000, all three marks each: {:.1} ms", time(&paths));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
