//! What is looked for and how: the kinds of look, their options and requests, the sources, and the grouped results.

use super::{DAY, Item};
use crate::core_bridge::CallError;
use crate::kit::prelude::*;
use crate::{i18n, t};
use async_channel::Sender;
use glint_core::cleanup::{Mode, Progress, Report, ScanOptions};
use glint_core::host::async_runtime::{JoinError, spawn_blocking};
use glint_model::entries::{FileEntry, RawEntry, with_details};
use glint_model::file_types::kind_of;
use glint_model::format::{format_count, format_duration, format_size, plural};
use glint_model::paths::{base_name, parent_path, path_key};
use glint_win::volumes::NoDiskDialogs;
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::hash::Hash;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A question to the PC, answered later.
pub(super) type Fut<T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send>>;

/// Which of the paths given are gone now. Only a task that panicked or was stopped gives no answer.
pub(super) type Missing = Arc<dyn Fn(Vec<String>) -> Fut<Vec<String>, JoinError> + Send + Sync>;

/// What a scan found (glint-core's `Report`, which isn't `Clone`).
#[derive(Clone, Debug, Default)]
pub struct Scan {
    /// Biggest first (empty folders by path); at most 5,000.
    pub items: Vec<Item>,
    /// Bytes the items take up.
    pub total: u64,
    /// Who found them: "index", "fd + pdu", "index + fd"…
    pub engine: String,
    /// Milliseconds the looking took.
    pub elapsed: f64,
    /// How many more were found than are listed.
    pub more: usize,
    /// Temporary files left out because a program has them open.
    pub held: usize,
}

impl From<Report> for Scan {
    fn from(report: Report) -> Self {
        Scan {
            items: report.items,
            total: report.total,
            engine: report.engine,
            elapsed: report.elapsed,
            more: report.more,
            held: report.held,
        }
    }
}

/// The size from which the header's badge is red rather than amber: 100 GB, as much as a whole drive's worth of
/// junk would be on most PCs.
pub(super) const HUGE: u64 = 100 * 1024 * 1024 * 1024;

/// How loud the header's badge is, by what was found: the badge's words are the kind's (`Kind::badge`), only
/// their color changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BadgeTier {
    /// Nothing to free: nothing was found, or nothing the found items take up (empty folders take up no bytes).
    Neutral,
    /// Something worth a look.
    Amber,
    /// A very large amount: [`HUGE`] or more.
    Red,
}

impl BadgeTier {
    /// The tier of what `scan` found.
    #[must_use]
    pub(super) fn of(scan: &Scan) -> BadgeTier {
        if scan.items.is_empty() || scan.total == 0 {
            BadgeTier::Neutral
        } else if scan.total >= HUGE {
            BadgeTier::Red
        } else {
            BadgeTier::Amber
        }
    }
}

/// Where a running scan sends how far it has got: an unbounded channel, so neither the engine's threads
/// nor the UI thread ever waits on it. The model reads it in a GPUI task.
pub(crate) type ProgressSink = Sender<Progress>;

/// What a scan is asked: what to look for, and how many items to list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    /// What to look for.
    pub mode: Mode,
    /// The most items the answer lists (glint-core's `ScanOptions::limit`): `usize::MAX` lists everything.
    pub limit: usize,
}

impl Request {
    /// A request for `kind` with `options`, listing at most `limit` items.
    pub(super) fn of(kind: Kind, options: Options, limit: usize) -> Request {
        Request {
            mode: request_for(kind, options),
            limit,
        }
    }
}

/// What a source's scan is: what `request` finds below a root for a lane, reporting its progress as it goes.
pub(crate) type ScanFn = dyn Fn(String, Request, String, ProgressSink) -> Fut<Scan, CallError> + Send + Sync;

/// Where the answers come from: glint-core in the app, a fake in tests.
#[derive(Clone)]
pub struct Source {
    /// What `request` finds below `root` for `lane` (a newer scan there ends this one with `Err(CallError::Cancelled)`),
    /// saying how far it has got on `progress` as it goes.
    pub scan: Arc<ScanFn>,
    /// Stops the scan running in a lane. Never waits.
    pub cancel: Arc<dyn Fn(String) + Send + Sync>,
    /// Which of these paths are gone now.
    pub missing: Missing,
}

/// The paths kept out of every look, shared between the dialog (which adds and removes them) and the source it looks
/// through (which hands them to the engine). Compared without case.
#[derive(Clone, Default)]
pub struct Ignored(Arc<Mutex<Vec<String>>>);

impl Ignored {
    /// Keeping `paths` out.
    pub fn new(paths: Vec<String>) -> Self {
        Ignored(Arc::new(Mutex::new(paths)))
    }

    /// The paths kept out, in the order they were added.
    pub fn paths(&self) -> Vec<String> {
        self.lock().clone()
    }

    /// Keeps `path` out too: whether it wasn't there already.
    pub fn add(&self, path: &str) -> bool {
        let mut paths = self.lock();
        if paths.iter().any(|kept| same_path(kept, path)) {
            return false;
        }
        paths.push(path.to_string());
        true
    }

    /// Keeps `path` no longer: whether it was there.
    pub fn remove(&self, path: &str) -> bool {
        let mut paths = self.lock();
        let before = paths.len();
        paths.retain(|kept| !same_path(kept, path));
        paths.len() != before
    }

    /// Takes out of `items` what is kept, or below what is kept: whether anything went.
    pub fn filter(&self, items: &mut Vec<Item>) -> bool {
        // Readied once for every comparison: lowercase, without a trailing `\`.
        let keys: Vec<String> = self
            .lock()
            .iter()
            .map(|kept| kept.trim_end_matches(['\\', '/']).to_lowercase())
            .collect();
        if keys.is_empty() {
            return false;
        }
        let before = items.len();
        items.retain(|item| {
            let path = item.path.to_lowercase();
            !keys.iter().any(|kept| {
                path == *kept
                    || path
                        .strip_prefix(kept.as_str())
                        .is_some_and(|rest| rest.starts_with('\\') || rest.starts_with('/'))
            })
        });
        items.len() != before
    }

    fn lock(&self) -> MutexGuard<'_, Vec<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Whether two paths name the same thing: without case, and without a trailing `\`.
fn same_path(a: &str, b: &str) -> bool {
    a.trim_end_matches(['\\', '/'])
        .eq_ignore_ascii_case(b.trim_end_matches(['\\', '/']))
}

/// glint-core, as a [`Source`]: every look leaves out what is [`Ignored`].
pub(super) fn core_source(ignored: Ignored) -> Source {
    Source {
        scan: Arc::new(move |root, request, lane, progress| {
            let options = ScanOptions {
                keep: ignored.paths(),
                limit: request.limit,
                ..ScanOptions::default()
            };
            // The engine reports from its own threads on a standard channel; the dialog reads on
            // GPUI's. A short-lived thread forwards between them, and ends when either side lets go
            // (the scan is over, or the dialog closed). If it can't start, there is no progress and
            // the scan still answers.
            let (sender, updates) = std::sync::mpsc::channel();
            glint_core::spawn_named("cleanup-progress", move || {
                while let Ok(update) = updates.recv() {
                    if progress.try_send(update).is_err() {
                        break;
                    }
                }
            })
            .ok();
            Box::pin(async move {
                glint_core::cleanup::cleanup_scan_with_progress(root, request.mode, options, lane, sender)
                    .await
                    .map(Scan::from)
                    .map_err(CallError::new)
            })
        }),
        cancel: Arc::new(|lane| glint_core::cleanup::cancel_cleanup(&lane)),
        // Reading a drive that went away can take long (a share that dropped waits for Windows' timeout): it runs
        // on a thread that may block, never the runtime's.
        missing: Arc::new(|paths| Box::pin(spawn_blocking(move || gone_paths(paths)))),
    }
}

/// Which of `paths` are gone now: those whose root answers and that are then really not there. A root that doesn't
/// answer (a drive taken out, a share that dropped) says nothing about the paths on it, so they are kept.
fn gone_paths(paths: Vec<String>) -> Vec<String> {
    // No "There is no disk in the drive" dialog for a drive that went away (as when drives are listed).
    let _no_dialogs = NoDiskDialogs::on_this_thread();
    // Each root is read once: a hundred paths on one drive cost one look at it.
    let mut roots: HashMap<PathBuf, bool> = HashMap::new();
    let mut gone = Vec::new();
    for path in paths {
        let root = root_of(&path);
        let answers = *roots
            .entry(root.to_path_buf())
            .or_insert_with(|| std::fs::metadata(root).is_ok());
        if !answers {
            continue;
        }
        // Only a path that is really not there is gone: a permission, or a link into a share that dropped, can't be
        // told apart from one that is there, so it stays.
        if std::fs::symlink_metadata(&path).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound) {
            gone.push(path);
        }
    }
    gone
}

/// The shortest ancestor of `path`: its drive ("C:\") or share ("\\server\share").
fn root_of(path: &str) -> &Path {
    let mut root = Path::new(path);
    while let Some(parent) = root.parent() {
        root = parent;
    }
    root
}

/// What Clean up can look for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Build output and package caches beside their projects.
    Junk,
    /// Folders with nothing in them.
    Empty,
    /// What programs leave behind: .tmp files, Office's owner files, Thumbs.db.
    Temporary,
    /// The biggest files.
    Big,
}

impl Kind {
    /// Every kind, in the list's order.
    pub const ALL: [Kind; 4] = [Kind::Junk, Kind::Empty, Kind::Temporary, Kind::Big];

    /// Its name in Settings ("Junk", "Big"…).
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Kind::Junk => "Junk",
            Kind::Empty => "Empty",
            Kind::Temporary => "Temporary",
            Kind::Big => "Big",
        }
    }

    /// The kind Settings' saved name is, `Junk` for one it doesn't know or none (compared without case).
    #[must_use]
    pub fn from_saved(name: Option<&str>) -> Kind {
        name.and_then(|name| {
            Kind::ALL
                .into_iter()
                .find(|kind| kind.name().eq_ignore_ascii_case(name))
        })
        .unwrap_or(Kind::Junk)
    }

    /// The list's section (`SECTIONS`): "Free up space".
    #[must_use]
    pub fn section_list() -> Vec<(SharedString, Vec<Kind>)> {
        vec![(t!("Free up space"), Kind::ALL.to_vec())]
    }

    /// The list's word for it.
    #[must_use]
    pub fn label(self) -> SharedString {
        match self {
            Kind::Junk => t!("Developer junk"),
            Kind::Empty => t!("Empty folders"),
            Kind::Temporary => t!("Temporary files"),
            Kind::Big => t!("Big files"),
        }
    }

    /// Its icon.
    #[must_use]
    pub fn icon(self) -> IconName {
        match self {
            Kind::Junk => IconName::Package,
            Kind::Empty => IconName::FolderX,
            Kind::Temporary => IconName::Hourglass,
            Kind::Big => IconName::FileBox,
        }
    }

    /// Above the results: what it looks for.
    #[must_use]
    pub fn about(self) -> SharedString {
        match self {
            Kind::Junk => t!(
                "Build output and package caches that a project's own tools make again, each beside its project's file."
            ),
            Kind::Empty => {
                t!("Folders with nothing in them, down through their subfolders. Hidden folders aren't looked in.")
            }
            Kind::Temporary => t!(
                "What programs leave behind: .tmp files, Office's ~$ owner files, Thumbs.db, .DS_Store. What a program still has open is left out."
            ),
            Kind::Big => t!(
                "The biggest files, outside hidden folders and AppData (where programs keep theirs). Recycle only what you know."
            ),
        }
    }

    /// How many of what it finds: "3 files", "1 empty folder" (counted with `plural`, which is where the extractor
    /// finds the nouns).
    #[must_use]
    pub fn count(self, n: usize) -> String {
        plural(
            n,
            match self {
                Kind::Junk => "folder",
                Kind::Empty => "empty folder",
                Kind::Temporary | Kind::Big => "file",
            },
        )
    }

    /// The date's tooltip.
    #[must_use]
    pub fn dated(self) -> SharedString {
        match self {
            Kind::Junk => t!("When its project last changed, leaving out its build output and caches"),
            _ => t!("Last changed"),
        }
    }

    /// It finds folders (with no size to show, for empty ones).
    #[must_use]
    pub fn folders(self) -> bool {
        matches!(self, Kind::Junk | Kind::Empty)
    }

    /// The quick ways to choose that it offers (`helpers`).
    #[must_use]
    pub fn helpers(self) -> &'static [Helper] {
        match self {
            Kind::Junk => &[Helper::All, Helper::ProjectsUntouched30],
            Kind::Empty => &[Helper::All],
            Kind::Temporary => &[Helper::All, Helper::OlderThanWeek],
            Kind::Big => &[Helper::All, Helper::UnchangedForAYear],
        }
    }

    /// In the header, for what was found (`badge`).
    #[must_use]
    pub fn badge(self, scan: &Scan) -> SharedString {
        match self {
            Kind::Junk => t!("{size} of developer junk", size = format_size(scan.total)),
            Kind::Empty => plural(scan.items.len(), "empty folder").into(),
            Kind::Temporary => t!("{size} left behind", size = format_size(scan.total)),
            Kind::Big => t!("{size} in big files", size = format_size(scan.total)),
        }
    }

    /// What the empty result says.
    #[must_use]
    pub fn nothing_found(self, options: Options) -> SharedString {
        match self {
            Kind::Junk => t!("No developer junk here"),
            Kind::Empty => t!("No empty folders here"),
            Kind::Temporary => t!("Nothing left behind here"),
            Kind::Big => t!("No files of {size} or more here", size = format_size(options.at_least)),
        }
    }
}

/// A quick way to choose: everything, or what has been left alone a while (`Helper`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Helper {
    /// Everything listed.
    All,
    /// Only junk of projects nothing has changed in for 30 days.
    ProjectsUntouched30,
    /// Only what has not changed in a week.
    OlderThanWeek,
    /// Only files that have not changed in a year.
    UnchangedForAYear,
}

impl Helper {
    /// The button's word: each chooses, replacing what was chosen.
    pub fn label(self) -> SharedString {
        match self {
            Helper::All => t!("Select all"),
            Helper::ProjectsUntouched30 => t!("Select untouched for 30 days"),
            Helper::OlderThanWeek => t!("Select older than a week"),
            Helper::UnchangedForAYear => t!("Select unchanged for a year"),
        }
    }

    /// Its tooltip.
    pub fn title(self) -> SharedString {
        match self {
            Helper::All => t!("Choose everything listed"),
            Helper::ProjectsUntouched30 => {
                t!("Only junk of projects nothing has changed in for 30 days (their build output and caches aside)")
            }
            Helper::OlderThanWeek => t!("Only what hasn't changed in a week"),
            Helper::UnchangedForAYear => t!("Only files that haven't changed in a year"),
        }
    }

    /// The indices of the items it chooses, `now` being Unix milliseconds (`pick`).
    pub fn pick(self, items: &[Item], now: i64) -> Vec<usize> {
        match self {
            Helper::All => (0..items.len()).collect(),
            Helper::ProjectsUntouched30 => unchanged_for(items, now, 30),
            Helper::OlderThanWeek => unchanged_for(items, now, 7),
            Helper::UnchangedForAYear => unchanged_for(items, now, 365),
        }
    }
}

/// Items that have a date and haven't changed in `days`.
fn unchanged_for(items: &[Item], now: i64, days: i64) -> Vec<usize> {
    items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.date > 0 && item.date < now - days * DAY)
        .map(|(ix, _)| ix)
        .collect()
}

/// Big files' sizes to pick from: 100 MB to 10 GB (`SIZES`).
pub(super) const SIZES: [u64; 5] = [
    100 * 1024 * 1024,
    500 * 1024 * 1024,
    1024 * 1024 * 1024,
    4096 * 1024 * 1024,
    10240 * 1024 * 1024,
];

/// The titles of the "At least" box, in [`SIZES`] order.
pub(super) fn size_titles() -> Vec<SharedString> {
    SIZES.iter().map(|&size| format_size(size).into()).collect()
}

/// Where `size` is in the "At least" box (none for a size the box doesn't offer).
pub(super) fn size_at(size: u64) -> Option<IndexPath> {
    SIZES.iter().position(|&s| s == size).map(IndexPath::new)
}

/// The choices that shape a scan (`Options`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Big files: the smallest size listed.
    pub at_least: u64,
}

impl Default for Options {
    fn default() -> Self {
        Options { at_least: SIZES[2] }
    }
}

impl Options {
    /// Options starting at `at_least` (Settings' Big files size), or the dialog's own when none is set.
    #[must_use]
    pub fn with_big_at_least(at_least: Option<u64>) -> Self {
        Options {
            at_least: at_least.unwrap_or(SIZES[2]),
        }
    }
}

/// What to ask glint-core for `kind` with these options.
pub(super) fn request_for(kind: Kind, options: Options) -> Mode {
    match kind {
        Kind::Junk => Mode::Junk,
        Kind::Empty => Mode::Empty,
        Kind::Temporary => Mode::Temporary,
        Kind::Big => Mode::Big {
            at_least: options.at_least,
        },
    }
}

/// "index + fd + pdu" as "the index, fd and pdu".
pub(super) fn engine_text(engine: &str) -> String {
    let parts: Vec<SharedString> = engine
        .split(" + ")
        .map(|part| match part {
            "index" => t!("the index"),
            other => SharedString::from(other.to_owned()),
        })
        .collect();
    i18n::list(&parts)
}

/// A path from the folder scanned (`web\node_modules`), so the project's name isn't what gets cut
/// off.
pub(super) fn in_root(root: &str, path: &str) -> String {
    let base = root.trim_end_matches(['\\', '/']);
    let inside = path
        .get(..base.len())
        .zip(path.get(base.len()..))
        .filter(|(prefix, _)| prefix.to_lowercase() == base.to_lowercase())
        .and_then(|(_, rest)| rest.strip_prefix('\\'));
    inside.unwrap_or(path).to_string()
}

/// The summary line under the results (`summary`), for the kind's own report.
pub(super) fn summary(kind: Kind, scan: &Scan) -> String {
    let mut parts = vec![kind.count(scan.items.len() + scan.more)];
    if !kind.folders() || kind == Kind::Junk {
        parts.push(format_size(scan.total));
    }
    parts.push(
        t!(
            "found by {engine} in {time}",
            engine = engine_text(&scan.engine),
            time = format_duration(scan.elapsed)
        )
        .to_string(),
    );
    if scan.more > 0 {
        let listed = format_count(scan.items.len());
        parts.push(if kind == Kind::Empty {
            t!("the first {n} listed", n = listed).to_string()
        } else {
            t!("the {n} biggest listed", n = listed).to_string()
        });
    }
    if scan.held > 0 {
        parts.push(t!("{files} in use left out", files = plural(scan.held, "file")).to_string());
    }
    i18n::join(&parts, i18n::Separator::Dot)
}

/// A file entry for an item, to ask what kind of file it is.
pub(super) fn entry_of(kind: Kind, item: &Item) -> FileEntry {
    with_details(
        RawEntry {
            name: base_name(&item.path).into(),
            path: Some(item.path.clone().into()),
            dir: kind.folders(),
            size: item.size,
            modified: item.date,
            attrs: 0,
            ..Default::default()
        },
        "",
    )
}

/// How the results are ordered (`Sort`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum SortKey {
    /// Biggest first.
    #[default]
    Size,
    /// Newest first.
    Date,
    /// A to Z.
    Path,
}

impl SortKey {
    /// Every key, in the sort box's order.
    pub(super) const ALL: [SortKey; 3] = [SortKey::Size, SortKey::Date, SortKey::Path];

    /// Its name in the sort box.
    pub(super) fn label(self) -> SharedString {
        match self {
            SortKey::Size => t!("Size"),
            SortKey::Date => t!("Date"),
            SortKey::Path => t!("Path"),
        }
    }

    /// Whether it reads best biggest, newest or last first when it is picked.
    pub(super) fn descending_first(self) -> bool {
        match self {
            SortKey::Size | SortKey::Date => true,
            SortKey::Path => false,
        }
    }

    /// The key a sort box's title names, if it is one of them.
    pub(super) fn from_title(title: &str) -> Option<SortKey> {
        SortKey::ALL.into_iter().find(|key| key.label().as_ref() == title)
    }
}

/// The order the results are in: by what, and which way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sort {
    pub key: SortKey,
    /// Biggest, newest or last first (the other way round for a path).
    pub desc: bool,
}

impl Default for Sort {
    fn default() -> Self {
        Sort {
            key: SortKey::Size,
            desc: SortKey::Size.descending_first(),
        }
    }
}

impl Sort {
    /// This order after picking `key`: a new key starts the way it reads best, the one already picked keeps its
    /// direction.
    pub(super) fn with_key(self, key: SortKey) -> Sort {
        if key == self.key {
            self
        } else {
            Sort {
                key,
                desc: key.descending_first(),
            }
        }
    }

    /// The order turned round.
    pub(super) fn toggled(self) -> Sort {
        Sort {
            desc: !self.desc,
            ..self
        }
    }

    /// `a` before `b` by the key, the other way round when descending.
    fn items(self, a: Option<&Item>, b: Option<&Item>) -> Ordering {
        let (Some(a), Some(b)) = (a, b) else {
            return Ordering::Equal;
        };
        let order = match self.key {
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Date => a.date.cmp(&b.date),
            SortKey::Path => compare_paths(&a.path, &b.path),
        };
        if self.desc { order.reverse() } else { order }
    }

    /// `a`'s heading before `b`'s: by their size, their first row's date or its path (the rows are in this order
    /// already, so the first is the one the key reads first).
    fn groups(self, a: &Group, b: &Group, items: &[Item]) -> Ordering {
        let first = |group: &Group| group.items.first().and_then(|&ix| items.get(ix));
        let order = match self.key {
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Date => first(a).map(|item| item.date).cmp(&first(b).map(|item| item.date)),
            SortKey::Path => match (first(a), first(b)) {
                (Some(a), Some(b)) => compare_paths(&a.path, &b.path),
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Less,
                (Some(_), None) => Ordering::Greater,
            },
        };
        if self.desc { order.reverse() } else { order }
    }
}

/// Two paths in the order a person reads them: without case, letter by letter.
fn compare_paths(a: &str, b: &str) -> Ordering {
    a.chars()
        .flat_map(char::to_lowercase)
        .cmp(b.chars().flat_map(char::to_lowercase))
}

/// The sort box's titles, in [`SortKey::ALL`] order.
pub(super) fn sort_titles() -> Vec<SharedString> {
    SortKey::ALL.into_iter().map(SortKey::label).collect()
}

/// Where `key` is in the sort box.
pub(super) fn sort_at(key: SortKey) -> Option<IndexPath> {
    SortKey::ALL.iter().position(|&k| k == key).map(IndexPath::new)
}

/// How the results are grouped: by what each thing is (its ecosystem), or by the project it belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum Grouping {
    /// A heading per ecosystem ("Rust builds", "Node packages"); the other kinds by what they are.
    #[default]
    Ecosystem,
    /// A heading per project folder, with the ecosystems inside it (developer junk only).
    Project,
}

impl Grouping {
    /// Every grouping, in the box's order.
    pub(super) const ALL: [Grouping; 2] = [Grouping::Ecosystem, Grouping::Project];

    /// Its name in the grouping box.
    pub(super) fn label(self) -> SharedString {
        match self {
            Grouping::Ecosystem => t!("Ecosystem"),
            Grouping::Project => t!("Project"),
        }
    }

    /// The grouping a box's title names, if it is one of them.
    pub(super) fn from_title(title: &str) -> Option<Grouping> {
        Grouping::ALL
            .into_iter()
            .find(|grouping| grouping.label().as_ref() == title)
    }
}

/// The grouping box's titles, in [`Grouping::ALL`] order.
pub(super) fn grouping_titles() -> Vec<SharedString> {
    Grouping::ALL.into_iter().map(Grouping::label).collect()
}

/// Where `grouping` is in the grouping box.
pub(super) fn grouping_at(grouping: Grouping) -> Option<IndexPath> {
    Grouping::ALL.iter().position(|&g| g == grouping).map(IndexPath::new)
}

/// A heading and what is under it.
#[derive(Clone, Debug)]
pub struct Group {
    /// What the group is, to keep it folded across sorts and searches: its kind and its ecosystem label or
    /// project path (English, so a language change is still the same group).
    pub key: SharedString,
    /// "Rust builds", "Pictures", or a project folder's name.
    pub title: SharedString,
    /// Under the title: the ecosystems inside a project (none for the other groupings).
    pub subtitle: Option<SharedString>,
    /// Indices into the scan's items.
    pub items: Vec<usize>,
    /// What they take up.
    pub size: u64,
}

/// A group's key: the kind and what the group is within it, so the same label in another kind is another group.
fn fold_key(kind: Kind, key: &str) -> SharedString {
    SharedString::from(format!("{}:{key}", kind.name()))
}

/// A heading glint-core gave a group, in the interface's language: the engine writes its labels in English, and
/// the ones Glint knows are translated here. One it doesn't know is shown as core wrote it.
fn core_group_title(label: &str) -> SharedString {
    match label {
        "Node.js packages and builds" => t!("Node.js packages and builds"),
        "Rust builds" => t!("Rust builds"),
        "Maven and sbt builds" => t!("Maven and sbt builds"),
        "Gradle builds" => t!("Gradle builds"),
        "Android native builds" => t!("Android native builds"),
        "Unity caches" => t!("Unity caches"),
        ".NET builds" => t!(".NET builds"),
        "Python virtual environments" => t!("Python virtual environments"),
        "Python and Jupyter caches" => t!("Python and Jupyter caches"),
        "Python coverage reports" => t!("Python coverage reports"),
        "Python packages" => t!("Python packages"),
        "CocoaPods packages" => t!("CocoaPods packages"),
        "Composer packages" => t!("Composer packages"),
        "Ruby gems" => t!("Ruby gems"),
        "Cabal builds" => t!("Cabal builds"),
        "MSVC builds" => t!("MSVC builds"),
        "Unreal Engine caches" => t!("Unreal Engine caches"),
        "CMake builds" => t!("CMake builds"),
        "Terraform providers" => t!("Terraform providers"),
        "Dart and Flutter builds" => t!("Dart and Flutter builds"),
        "Swift builds" => t!("Swift builds"),
        "Elixir builds" => t!("Elixir builds"),
        "Haskell Stack builds" => t!("Haskell Stack builds"),
        "Zig caches and builds" => t!("Zig caches and builds"),
        "Godot caches" => t!("Godot caches"),
        "Elm packages" => t!("Elm packages"),
        "Temporary files" => t!("Temporary files"),
        "Office owner files" => t!("Office owner files"),
        "LibreOffice lock files" => t!("LibreOffice lock files"),
        "Thumbnail caches" => t!("Thumbnail caches"),
        "macOS folder settings" => t!("macOS folder settings"),
        "macOS resource forks" => t!("macOS resource forks"),
        other => SharedString::from(other.to_owned()),
    }
}

/// Grouped by what it is (big files by type), biggest group first (empty folders in one).
pub(super) fn groups_of(kind: Kind, items: &[Item]) -> Vec<Group> {
    groups_of_with(kind, items, Grouping::Ecosystem)
}

/// Grouped as `grouping` says: by ecosystem, or by project for developer junk (the other kinds group the same
/// either way). Biggest group first.
pub(super) fn groups_of_with(kind: Kind, items: &[Item], grouping: Grouping) -> Vec<Group> {
    if grouping == Grouping::Project && kind == Kind::Junk {
        project_groups(items)
    } else {
        ecosystem_groups(kind, items)
    }
}

/// Grouped by what it is (big files by type), biggest group first (empty folders in one).
fn ecosystem_groups(kind: Kind, items: &[Item]) -> Vec<Group> {
    // Groups in the order they first appear. A group's heading is core's own word for it (`kind`), or one of ours
    // (translated).
    let mut order: Vec<(String, Option<&'static str>, Vec<usize>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for (ix, item) in items.iter().enumerate() {
        let (key, ours): (String, Option<&'static str>) = if !item.kind.is_empty() {
            (item.kind.clone(), None)
        } else if kind.folders() {
            let empty = glint_model::english!("Empty folders");
            (empty.to_string(), Some(empty))
        } else {
            let name = kind_of(&entry_of(kind, item)).group.name;
            (name.to_string(), Some(name))
        };
        let slot = *at.entry(key.clone()).or_insert_with(|| {
            order.push((key, ours, Vec::new()));
            order.len() - 1
        });
        if let Some((_, _, members)) = order.get_mut(slot) {
            members.push(ix);
        }
    }
    let mut groups: Vec<Group> = order
        .into_iter()
        .map(|(key, ours, members)| {
            let title = match ours {
                Some(ours) => i18n::translate(ours),
                None => core_group_title(&key),
            };
            let size = members
                .iter()
                .filter_map(|&ix| items.get(ix))
                .map(|item| item.size)
                .sum();
            Group {
                key: fold_key(kind, &key),
                title,
                subtitle: None,
                items: members,
                size,
            }
        })
        .collect();
    groups.sort_by_key(|group| std::cmp::Reverse(group.size));
    groups
}

/// Junk grouped by the project it belongs to: the folder that holds it, since a build or a cache sits beside
/// the file that says what its project is (`target` beside `Cargo.toml`, `node_modules` beside
/// `package.json`). A project's heading names its folder and lists the ecosystems found in it.
fn project_groups(items: &[Item]) -> Vec<Group> {
    // In the order they first appear, by path without case; the first spelling is the one shown.
    let mut order: Vec<(String, String, Vec<usize>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for (ix, item) in items.iter().enumerate() {
        let project = parent_path(&item.path);
        let key = path_key(&project);
        let slot = *at.entry(key.clone()).or_insert_with(|| {
            order.push((key, project, Vec::new()));
            order.len() - 1
        });
        if let Some((_, _, members)) = order.get_mut(slot) {
            members.push(ix);
        }
    }
    let mut groups: Vec<Group> = order
        .into_iter()
        .map(|(key, project, members)| {
            let name = base_name(&project);
            let title: SharedString = if name.is_empty() {
                SharedString::from(project.clone())
            } else {
                SharedString::from(name.to_owned())
            };
            let size = members
                .iter()
                .filter_map(|&ix| items.get(ix))
                .map(|item| item.size)
                .sum();
            Group {
                key: fold_key(Kind::Junk, &format!("project:{key}")),
                title,
                subtitle: ecosystems_of(items, &members),
                items: members,
                size,
            }
        })
        .collect();
    groups.sort_by_key(|group| std::cmp::Reverse(group.size));
    groups
}

/// The ecosystems inside a project as one phrase ("Rust builds, Node packages and builds"), biggest first:
/// one for each distinct label glint-core gave its items. None when it gave none.
fn ecosystems_of(items: &[Item], members: &[usize]) -> Option<SharedString> {
    let mut sizes: HashMap<&str, u64> = HashMap::new();
    for item in members.iter().filter_map(|&ix| items.get(ix)) {
        if !item.kind.is_empty() {
            *sizes.entry(item.kind.as_str()).or_default() += item.size;
        }
    }
    let mut kinds: Vec<(&str, u64)> = sizes.into_iter().collect();
    kinds.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let labels: Vec<SharedString> = kinds.iter().map(|&(kind, _)| core_group_title(kind)).collect();
    (!labels.is_empty()).then(|| i18n::list(&labels).into())
}

/// A line of the results: a group's heading, or one of its items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    Group(usize),
    Row { group: usize, item: usize },
}

/// What a finished scan holds, ready to draw.
#[derive(Debug)]
pub struct Ready {
    /// The whole answer (the scan's items, which a projection shares rather than copies).
    pub scan: Rc<Scan>,
    /// What the answer is of: its grouping and its lines are for it.
    pub kind: Kind,
    pub groups: Vec<Group>,
    /// Headings and rows, flattened for a virtualized list.
    pub lines: Vec<Line>,
}

impl Ready {
    pub(super) fn new(kind: Kind, scan: Scan) -> Self {
        let groups = groups_of(kind, &scan.items);
        let mut lines = Vec::with_capacity(scan.items.len() + groups.len());
        for (g, group) in groups.iter().enumerate() {
            lines.push(Line::Group(g));
            lines.extend(group.items.iter().map(|&item| Line::Row { group: g, item }));
        }
        Ready {
            scan: Rc::new(scan),
            kind,
            groups,
            lines,
        }
    }

    /// The same answer narrowed to the paths that hold `query` (without case), grouped as `grouping` says, put in
    /// `sort`'s order, and with the rows of the groups in `folded` left out (their headings stay). Groups are made
    /// again from what is left, so a heading counts only the rows shown, and one with none goes.
    pub(super) fn projected(
        &self,
        query: &str,
        sort: Sort,
        grouping: Grouping,
        folded: &HashSet<SharedString>,
    ) -> Ready {
        let needle = query.to_lowercase();
        let items = &self.scan.items;
        // The answer was grouped once when it came; only a project grouping is made again (it is junk's own).
        let base = if grouping == Grouping::Project && self.kind == Kind::Junk {
            std::borrow::Cow::Owned(project_groups(items))
        } else {
            std::borrow::Cow::Borrowed(self.groups.as_slice())
        };
        let mut groups: Vec<Group> = base
            .iter()
            .filter_map(|group| {
                let mut members: Vec<usize> = group
                    .items
                    .iter()
                    .copied()
                    .filter(|&ix| {
                        items
                            .get(ix)
                            .is_some_and(|item| needle.is_empty() || item.path.to_lowercase().contains(&needle))
                    })
                    .collect();
                if members.is_empty() {
                    return None;
                }
                members.sort_by(|&a, &b| sort.items(items.get(a), items.get(b)));
                let size = members
                    .iter()
                    .filter_map(|&ix| items.get(ix))
                    .map(|item| item.size)
                    .sum();
                Some(Group {
                    key: group.key.clone(),
                    title: group.title.clone(),
                    // What the search left: a project lists only the ecosystems of its rows shown.
                    subtitle: if grouping == Grouping::Project && self.kind == Kind::Junk {
                        ecosystems_of(items, &members)
                    } else {
                        group.subtitle.clone()
                    },
                    items: members,
                    size,
                })
            })
            .collect();
        groups.sort_by(|a, b| sort.groups(a, b, items));
        let mut lines = Vec::with_capacity(groups.iter().map(|group| group.items.len() + 1).sum());
        for (g, group) in groups.iter().enumerate() {
            lines.push(Line::Group(g));
            if folded.contains(&group.key) {
                continue;
            }
            lines.extend(group.items.iter().map(|&item| Line::Row { group: g, item }));
        }
        Ready {
            scan: self.scan.clone(),
            kind: self.kind,
            groups,
            lines,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Grouping, Ignored, Item, Kind, Line, Ready, Scan, Sort, SortKey, core_group_title, core_source, groups_of_with,
        summary,
    };
    use crate::testing;
    use glint_core::host::async_runtime::block_on;
    use glint_model::i18n::{Language, speaking};
    use glint_model::paths::into_text;
    use std::collections::HashSet;

    fn item(path: &str) -> Item {
        Item {
            path: path.into(),
            ..Item::default()
        }
    }

    fn found(path: &str, size: u64, date: i64, kind: &str) -> Item {
        Item {
            path: path.into(),
            size,
            date,
            kind: kind.into(),
        }
    }

    /// The rows shown, in order.
    fn paths(ready: &Ready) -> Vec<String> {
        ready
            .lines
            .iter()
            .filter_map(|line| match *line {
                Line::Row { item, .. } => ready.scan.items.get(item).map(|item| item.path.clone()),
                Line::Group(_) => None,
            })
            .collect()
    }

    /// The headings shown, in order.
    fn titles(ready: &Ready) -> Vec<String> {
        ready.groups.iter().map(|group| group.title.to_string()).collect()
    }

    /// Two groups of two rows, one where each key puts a different group first each way.
    fn sorting_scan() -> Scan {
        Scan {
            items: vec![
                found("C:\\a\\node_modules", 500, 20, "Node packages"),
                found("C:\\m\\node_modules", 50, 40, "Node packages"),
                found("C:\\b\\target", 100, 10, "Rust builds"),
                found("C:\\y\\target", 300, 30, "Rust builds"),
            ],
            ..Scan::default()
        }
    }

    fn shown(key: SortKey, desc: bool) -> Ready {
        Ready::new(Kind::Junk, sorting_scan()).projected("", Sort { key, desc }, Grouping::Ecosystem, &HashSet::new())
    }

    /// Each key orders the headings and the rows under them, both ways.
    #[test]
    fn every_sort_orders_groups_and_their_rows_both_ways() {
        let ready = shown(SortKey::Size, true);
        assert_eq!(titles(&ready), ["Node packages", "Rust builds"]);
        assert_eq!(
            paths(&ready),
            [
                "C:\\a\\node_modules",
                "C:\\m\\node_modules",
                "C:\\y\\target",
                "C:\\b\\target"
            ]
        );
        let ready = shown(SortKey::Size, false);
        assert_eq!(titles(&ready), ["Rust builds", "Node packages"]);
        assert_eq!(
            paths(&ready),
            [
                "C:\\b\\target",
                "C:\\y\\target",
                "C:\\m\\node_modules",
                "C:\\a\\node_modules"
            ]
        );

        let ready = shown(SortKey::Date, true);
        assert_eq!(titles(&ready), ["Node packages", "Rust builds"]);
        assert_eq!(
            paths(&ready),
            [
                "C:\\m\\node_modules",
                "C:\\a\\node_modules",
                "C:\\y\\target",
                "C:\\b\\target"
            ]
        );
        let ready = shown(SortKey::Date, false);
        assert_eq!(titles(&ready), ["Rust builds", "Node packages"]);
        assert_eq!(
            paths(&ready),
            [
                "C:\\b\\target",
                "C:\\y\\target",
                "C:\\a\\node_modules",
                "C:\\m\\node_modules"
            ]
        );

        let ready = shown(SortKey::Path, false);
        assert_eq!(titles(&ready), ["Node packages", "Rust builds"]);
        assert_eq!(
            paths(&ready),
            [
                "C:\\a\\node_modules",
                "C:\\m\\node_modules",
                "C:\\b\\target",
                "C:\\y\\target"
            ]
        );
        let ready = shown(SortKey::Path, true);
        assert_eq!(titles(&ready), ["Rust builds", "Node packages"]);
        assert_eq!(
            paths(&ready),
            [
                "C:\\y\\target",
                "C:\\b\\target",
                "C:\\m\\node_modules",
                "C:\\a\\node_modules"
            ]
        );
    }

    /// Picking the key already picked keeps its direction; another starts the way it reads best; the toggle turns it.
    #[test]
    fn the_sort_keeps_its_direction_for_the_same_key_and_toggles() {
        let sort = Sort::default();
        assert_eq!((sort.key, sort.desc), (SortKey::Size, true), "biggest first");
        let turned = sort.toggled();
        assert_eq!((turned.key, turned.desc), (SortKey::Size, false));
        assert!(!turned.with_key(SortKey::Size).desc, "the same key keeps it");
        let by_path = turned.with_key(SortKey::Path);
        assert_eq!(
            (by_path.key, by_path.desc),
            (SortKey::Path, false),
            "a path reads A to Z"
        );
        let by_date = by_path.with_key(SortKey::Date);
        assert_eq!((by_date.key, by_date.desc), (SortKey::Date, true), "the newest first");
        for key in SortKey::ALL {
            assert_eq!(SortKey::from_title(&key.label()), Some(key));
        }
        assert_eq!(SortKey::from_title("Nonsense"), None);
    }

    /// The search keeps only the rows whose path holds the text, without case; a heading counts what is left and
    /// goes when nothing is, and the answer's items are shared, not copied.
    #[test]
    fn the_search_narrows_rows_and_recounts_groups() {
        let ready = Ready::new(Kind::Junk, sorting_scan());
        let all = ready.projected("", Sort::default(), Grouping::Ecosystem, &HashSet::new());
        assert_eq!(all.lines.len(), ready.lines.len());
        assert!(std::rc::Rc::ptr_eq(&all.scan, &ready.scan), "the items are shared");

        let targets = ready.projected("tArGeT", Sort::default(), Grouping::Ecosystem, &HashSet::new());
        assert_eq!(titles(&targets), ["Rust builds"]);
        assert_eq!(targets.groups[0].items.len(), 2);
        assert_eq!(targets.groups[0].size, 400);
        assert_eq!(paths(&targets), ["C:\\y\\target", "C:\\b\\target"]);

        let nodes = ready.projected("node_modules", Sort::default(), Grouping::Ecosystem, &HashSet::new());
        assert_eq!(titles(&nodes), ["Node packages"]);
        assert_eq!(nodes.groups[0].items.len(), 2);

        let none = ready.projected("no such thing", Sort::default(), Grouping::Ecosystem, &HashSet::new());
        assert!(none.lines.is_empty() && none.groups.is_empty());
    }

    /// Junk groups by the project folder that holds it (its parent), without case, and a project's heading lists
    /// the ecosystems inside it, biggest first.
    #[test]
    fn projects_group_junk_by_the_folder_that_holds_it() {
        let _guard = testing::lock();
        let items = vec![
            found("C:\\Repos\\app\\target", 2 * 1024 * 1024 * 1024, 0, "Rust builds"),
            found("C:\\Repos\\app\\node_modules", 300 * 1024 * 1024, 0, "Node packages"),
            found("C:\\Repos\\app2\\node_modules", 100 * 1024 * 1024, 0, "Node packages"),
            // Windows paths are without case: another spelling is the same project.
            found(
                "c:\\repos\\APP\\.venv",
                5 * 1024 * 1024,
                0,
                "Python virtual environments",
            ),
        ];
        let groups = groups_of_with(Kind::Junk, &items, Grouping::Project);
        let titles: Vec<String> = groups.iter().map(|group| group.title.to_string()).collect();
        assert_eq!(titles, ["app", "app2"], "biggest project first");
        assert_eq!(groups[0].items, [0, 1, 3]);
        assert_eq!(
            groups[0].subtitle.as_deref(),
            Some("Rust builds, Node packages and Python virtual environments")
        );
        assert_eq!(groups[1].subtitle.as_deref(), Some("Node packages"));
        // A nested build belongs to the project right above it.
        let nested = vec![found("C:\\p\\packages\\web\\node_modules", 1, 0, "Node packages")];
        assert_eq!(groups_of_with(Kind::Junk, &nested, Grouping::Project)[0].title, "web");
    }

    /// A project's ecosystems are the ones its rows shown are of: a search that hides one takes it out of the
    /// heading's words, as it takes the row out of the list.
    #[test]
    fn a_projects_ecosystems_are_the_ones_the_search_leaves() {
        let _guard = testing::lock();
        let scan = Scan {
            items: vec![
                found("C:\\Repos\\app\\target", 2 * 1024 * 1024 * 1024, 0, "Rust builds"),
                found("C:\\Repos\\app\\node_modules", 300 * 1024 * 1024, 0, "Node packages"),
            ],
            ..Scan::default()
        };
        let ready = Ready::new(Kind::Junk, scan);
        let all = ready.projected("", Sort::default(), Grouping::Project, &HashSet::new());
        assert_eq!(all.groups[0].subtitle.as_deref(), Some("Rust builds and Node packages"));
        let narrowed = ready.projected("target", Sort::default(), Grouping::Project, &HashSet::new());
        assert_eq!(narrowed.groups[0].subtitle.as_deref(), Some("Rust builds"));
        assert_eq!(narrowed.groups[0].items.len(), 1);
    }

    /// The other kinds group as they did whatever the grouping says: only developer junk has projects.
    #[test]
    fn other_kinds_group_as_they_did_whatever_the_grouping_says() {
        let _guard = testing::lock();
        let big = vec![found("C:\\v\\movie.mp4", 9, 0, ""), found("C:\\v\\song.mp3", 5, 0, "")];
        let titles =
            |groups: Vec<super::Group>| -> Vec<String> { groups.iter().map(|group| group.title.to_string()).collect() };
        let ecosystems = titles(groups_of_with(Kind::Big, &big, Grouping::Ecosystem));
        assert_eq!(titles(groups_of_with(Kind::Big, &big, Grouping::Project)), ecosystems);
        let empties = vec![found("C:\\a\\x", 0, 0, ""), found("C:\\a\\y", 0, 0, "")];
        assert_eq!(groups_of_with(Kind::Empty, &empties, Grouping::Project).len(), 1);
    }

    /// A folded group keeps its rows out of the lines through a sort and a search, and its heading stays with its
    /// count and size; unfolding brings them back where they were.
    #[test]
    fn a_fold_survives_sorting_and_searching() {
        let _guard = testing::lock();
        let ready = Ready::new(Kind::Junk, sorting_scan());
        let first = ready
            .projected("", Sort::default(), Grouping::Ecosystem, &HashSet::new())
            .groups[0]
            .key
            .clone();
        let folded: HashSet<_> = [first.clone()].into_iter().collect();
        for (sort, query) in [
            (Sort::default(), ""),
            (
                Sort {
                    key: SortKey::Path,
                    desc: false,
                },
                "",
            ),
            (Sort::default(), "node"),
        ] {
            let shown = ready.projected(query, sort, Grouping::Ecosystem, &folded);
            let at = shown
                .groups
                .iter()
                .position(|group| group.key == first)
                .expect("the folded group is still listed");
            let group = &shown.groups[at];
            assert!(
                !shown.lines.contains(&Line::Row {
                    group: at,
                    item: group.items[0],
                }),
                "a folded group's rows are not lines"
            );
            let heading = shown.lines.iter().filter(|line| matches!(line, Line::Group(_))).count();
            assert_eq!(heading, shown.groups.len(), "every heading stays");
        }
        let open = ready.projected("", Sort::default(), Grouping::Ecosystem, &HashSet::new());
        assert!(
            open.lines.iter().any(|line| matches!(line, Line::Row { .. })),
            "unfolded, rows are back"
        );
    }

    /// Every label glint-core sends that Glint has words for is translated; one it doesn't know is shown as sent.
    #[test]
    fn core_group_labels_glint_knows_are_translated() {
        let known = [
            "MSVC builds",
            "Python coverage reports",
            "Python packages",
            "CocoaPods packages",
            "Composer packages",
            "Ruby gems",
            "Cabal builds",
        ];
        speaking(Language::Pseudo, || {
            for label in known {
                assert!(core_group_title(label).starts_with('['), "{label} is not translated");
            }
            assert_eq!(core_group_title("Some new tool's cache"), "Some new tool's cache");
        });
    }

    /// What is ignored goes with everything below it, compared without case and without a trailing `\`; a folder
    /// whose name merely starts the same stays.
    #[test]
    fn what_is_ignored_is_left_out_with_what_is_below_it() {
        let ignored = Ignored::new(vec!["C:\\Repos\\app\\".into()]);
        let mut items = vec![
            item("C:\\Repos\\app\\target"),
            item("C:\\Repos\\app2"),
            item("D:\\other"),
        ];
        assert!(ignored.filter(&mut items));
        let paths: Vec<&str> = items.iter().map(|item| item.path.as_str()).collect();
        assert_eq!(paths, ["C:\\Repos\\app2", "D:\\other"]);
        // Without case, anywhere in the item's path's case.
        let mut items = vec![item("c:\\repos\\APP\\node_modules")];
        assert!(ignored.filter(&mut items));
        assert!(items.is_empty());
        // Nothing ignored: nothing goes.
        let mut items = vec![item("C:\\x")];
        assert!(!Ignored::default().filter(&mut items));
        assert_eq!(items.len(), 1);
    }

    /// The summary's parts are set apart by the separator the language words, not by one written in the code, so the
    /// pseudo-language marks each joint.
    #[test]
    fn the_summarys_parts_are_set_apart_by_the_languages_separator() {
        let scan = Scan {
            engine: "fd".into(),
            elapsed: 12.0,
            ..Scan::default()
        };
        let said = speaking(Language::Pseudo, || summary(Kind::Empty, &scan));
        assert!(said.starts_with("[[") && said.ends_with(" ·]"), "{said}");
    }

    /// A path on a root that doesn't answer (a drive taken out, a share that dropped) is not gone: nothing can be
    /// said about it, so it is kept. Every failed look used to count as gone.
    #[test]
    fn a_path_on_a_root_that_does_not_answer_is_not_gone() {
        let _no_dialogs = glint_win::volumes::NoDiskDialogs::on_this_thread();
        let letter = ('A'..='Z')
            .find(|letter| std::fs::metadata(format!("{letter}:\\")).is_err())
            .expect("a drive letter that doesn't answer");
        let path = format!("{letter}:\\nowhere\\target");
        let missing = core_source(Ignored::default()).missing;
        let gone = block_on(missing(vec![path.clone()]));
        assert_eq!(gone.ok(), Some(Vec::new()), "{path} is on a drive that doesn't answer");
    }

    /// On a root that answers, a path that is really not there is gone, and one that is there is kept: a check that
    /// never said anything was gone would leave recycled rows in the list for ever.
    #[test]
    fn a_path_that_is_really_not_there_is_gone() {
        let scratch = testing::Scratch::new("cleanup-missing");
        let there = into_text(scratch.join("there.txt"));
        std::fs::write(&there, b"x").expect("the test's file is written");
        let not_there = into_text(scratch.join("not-there.txt"));
        let missing = core_source(Ignored::default()).missing;
        let gone = block_on(missing(vec![there, not_there.clone()]));
        assert_eq!(gone.ok(), Some(vec![not_there]));
    }
}
