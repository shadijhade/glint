//! What is looked for and how: the kinds of look, their options and requests, the sources, and the grouped results.

use super::{DAY, Item};
use crate::core_bridge::CallError;
use crate::kit::prelude::*;
use crate::{i18n, t};
use async_channel::Sender;
use glint_core::cleanup::{Mode, Progress, Report, ScanOptions};
use glint_core::host::async_runtime::JoinError;
use glint_model::entries::{FileEntry, RawEntry, with_details};
use glint_model::file_types::kind_of;
use glint_model::format::{format_count, format_duration, format_size, plural};
use glint_model::paths::base_name;
use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::pin::Pin;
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

/// Where a running scan sends how far it has got: an unbounded channel, so neither the engine's threads
/// nor the UI thread ever waits on it. The model reads it in a GPUI task.
pub(crate) type ProgressSink = Sender<Progress>;

/// What a source's scan is: what `mode` finds below a root for a lane, reporting its progress as it goes.
pub(crate) type ScanFn = dyn Fn(String, Mode, String, ProgressSink) -> Fut<Scan, CallError> + Send + Sync;

/// Where the answers come from: glint-core in the app, a fake in tests.
#[derive(Clone)]
pub struct Source {
    /// What `mode` finds below `root` for `lane` (a newer scan there ends this one with `Err(CallError::Cancelled)`),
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
        scan: Arc::new(move |root, mode, lane, progress| {
            let options = ScanOptions {
                keep: ignored.paths(),
                untouched_for: None,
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
                glint_core::cleanup::cleanup_scan_with_progress(root, mode, options, lane, sender)
                    .await
                    .map(Scan::from)
                    .map_err(CallError::new)
            })
        }),
        cancel: Arc::new(|lane| glint_core::cleanup::cancel_cleanup(&lane)),
        missing: Arc::new(|paths| {
            Box::pin(async move {
                let mut gone = Vec::new();
                for path in paths {
                    if glint_core::fsx::resolve_path(path.clone()).await.is_err() {
                        gone.push(path);
                    }
                }
                Ok(gone)
            })
        }),
    }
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

/// A heading and what is under it.
#[derive(Clone, Debug)]
pub struct Group {
    /// "Rust builds" or "Pictures".
    pub title: SharedString,
    /// Indices into the scan's items.
    pub items: Vec<usize>,
    /// What they take up.
    pub size: u64,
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
                title,
                items: members,
                size,
            }
        })
        .collect();
    groups.sort_by_key(|group| std::cmp::Reverse(group.size));
    groups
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
    pub scan: Scan,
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
        Ready { scan, groups, lines }
    }
}

#[cfg(test)]
mod tests {
    use super::{Ignored, Item, Kind, Scan, summary};
    use glint_model::i18n::{Language, speaking};

    fn item(path: &str) -> Item {
        Item {
            path: path.into(),
            ..Item::default()
        }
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
}
