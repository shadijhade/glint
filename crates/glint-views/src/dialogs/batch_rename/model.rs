//! The sources of the work, the model entity that previews and applies a batch, and the notice after it.

use super::engine::{
    Item, Lines, MarkText, Media, Rules, Simulation, mark_text, names_from, simulate, simulation_of, wants_details,
    wants_marks,
};
use crate::explorer::{BatchPair, UndoAction, UndoId, UndoWhat, try_explorer};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::notices::{OFFER_FOR, UndoToast};
use crate::{core_bridge, t};
use glint_core::batch_rename::{BatchRenameResult, RenamePair};
use glint_model::chardiff::{self, CharDiff};
use glint_model::entries::FileEntry;
use glint_model::format::{format_duration, now_ms, plural};
use glint_model::marks::Marks;
use glint_model::num::usize_from_u64;
use glint_model::paths::{base_name, parent_path};
use gpui_kit::Task;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

/// A boxed future, as core's functions are called.
pub(super) type Fut<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// Why a batch wasn't renamed, or the files' details or marks weren't read.
#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error(transparent)]
    Rename(#[from] glint_core::batch_rename::Error),
    /// The task that runs the call panicked or was cancelled.
    #[error(transparent)]
    Task(#[from] glint_core::host::async_runtime::JoinError),
}

/// Runs `call` on core's runtime, so the window's thread doesn't wait.
///
/// # Errors
///
/// When the call fails, or the task that runs it panics or is cancelled.
pub(super) async fn run<T: Send + 'static>(call: Fut<Result<T, SourceError>>) -> Result<T, SourceError> {
    core_bridge::call(call).await
}

/// Renames the pairs, all or none.
pub(super) type RenameFn = dyn Fn(Vec<RenamePair>) -> Fut<Result<BatchRenameResult, SourceError>> + Send + Sync;
/// Reads the details of the files at these paths.
pub(super) type DetailsFn = dyn Fn(Vec<String>) -> Fut<Result<Vec<Option<Media>>, SourceError>> + Send + Sync;

/// Where renaming and the files' details come from: glint-core in the app, a fake in tests.
#[derive(Clone)]
pub struct Source {
    /// Renames every pair, or none (core's two-phase renamer). Its answer holds the pairs that undo it.
    pub rename: Arc<RenameFn>,
    /// The details of these files, in order (`None` for a file that says nothing).
    pub details: Arc<DetailsFn>,
}

/// glint-core's `batch_rename` and `media_details_many`, as a `Source`.
#[must_use]
pub fn core_source() -> Source {
    Source {
        rename: Arc::new(|pairs| Box::pin(async { Ok(glint_core::batch_rename::batch_rename(pairs).await?) })),
        details: Arc::new(|paths| {
            Box::pin(async move {
                let found =
                    glint_core::media::media_details_many(paths.into_iter().map(PathBuf::from).collect()).await?;
                Ok(found.into_iter().map(|d| d.map(Media::from)).collect())
            })
        }),
    }
}

/// What a finished batch left: enough to take it back.
#[derive(Clone, Debug)]
pub(super) struct Applied {
    pub renamed: usize,
    pub elapsed_ms: f64,
    /// The pairs that put every name back.
    pub undo_ops: Vec<RenamePair>,
    /// The folders the items were in, to read again.
    pub folders: Vec<String>,
    /// The explorer's Undo step that takes it back (Ctrl+Z), once [`renamed`] has kept it.
    pub step: Option<UndoId>,
}

impl Applied {
    pub(super) fn of(done: BatchRenameResult, asked: &[RenamePair]) -> Self {
        let mut seen = HashSet::new();
        let folders = asked
            .iter()
            .map(|pair| parent_path(&pair.from))
            .filter(|folder| seen.insert(folder.to_lowercase()))
            .collect();
        Self {
            renamed: done.renamed,
            elapsed_ms: done.elapsed_ms,
            undo_ops: done.undo_ops,
            folders,
            step: None,
        }
    }

    /// "3 items".
    pub(super) fn what(&self) -> String {
        plural(self.renamed, "item")
    }

    /// What the success notification says: "Renamed 3 items in 1.2 ms".
    pub(super) fn message(&self) -> SharedString {
        t!(
            "Renamed {what} in {time}",
            what = self.what(),
            time = format_duration(self.elapsed_ms)
        )
    }

    /// What it is as an Undo step.
    pub(super) fn undo_what(&self) -> UndoWhat {
        UndoWhat::BatchRename(self.renamed)
    }
}

/// The last batch, while Undo can still take it back: the dialog's "Undo last batch". It has its `step` set; the button
/// is only drawn while the explorer still holds that step (Ctrl+Z may have used it).
#[derive(Default)]
pub(super) struct LastBatch(pub Option<Applied>);

impl Global for LastBatch {}

/// Where the files' details stand.
#[derive(Clone)]
enum Details {
    /// Not needed yet: no token in the pattern asks for one.
    Idle,
    /// Being read.
    Reading,
    /// Read (or failed, which leaves the map empty), by path.
    Ready(Arc<HashMap<String, Option<Media>>>),
}

/// Where the items' marks stand (for `{label}` and `{tags}`).
#[derive(Clone)]
enum MarksRead {
    /// Not needed yet: no token in the pattern asks for one.
    Idle,
    /// Being read.
    Reading,
    /// Read: each item's label and tags as text, by path.
    Ready(Arc<MarkText>),
    /// Not read, and why: the two tokens are empty text, and the dialog says so under the preview.
    Failed(Arc<SourceError>),
}

/// Whether the batch renamer builds names from explicit Find/Replace + Pattern rules, infers a rule automatically from
/// user-edited examples (`flashfill`), or takes the names as they are typed or pasted, one on each line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RenameMode {
    #[default]
    Rules,
    ByExample,
    AsText,
}

/// The character diffs of the rows shown in By example, each kept for as long as the row's two names stay as they are:
/// scrolling, typing in the other box or re-inferring the same rule asks for them again and finds them here.
#[derive(Default)]
pub(super) struct DiffCache {
    /// By a hash of the pair; the pair itself is kept to check a hit.
    pub(super) diffs: HashMap<u64, (String, String, Arc<CharDiff>)>,
    /// How many diffs were worked out (for the tests).
    pub(super) computed: usize,
}

impl DiffCache {
    /// More than a long list's worth of rows seen: start over rather than grow.
    pub(super) const CAP: usize = 4096;

    fn key(old: &str, new: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        old.hash(&mut hasher);
        new.hash(&mut hasher);
        hasher.finish()
    }

    /// What `old` becomes as `new`, worked out the first time and kept.
    pub(super) fn get(&mut self, old: &str, new: &str) -> Arc<CharDiff> {
        let key = Self::key(old, new);
        if let Some((o, n, diff)) = self.diffs.get(&key)
            && o == old
            && n == new
        {
            return diff.clone();
        }
        if self.diffs.len() >= Self::CAP {
            self.diffs.clear();
        }
        self.computed += 1;
        let diff = Arc::new(chardiff::diff(old, new));
        self.diffs.insert(key, (old.to_string(), new.to_string(), diff.clone()));
        diff
    }
}

/// Up to this many items, the preview is worked out before the next frame.
const AT_ONCE: usize = 1_000;

/// What the preview is worked out from.
struct Inputs {
    items: Arc<[Item]>,
    existing: Arc<HashSet<String>>,
    mode: RenameMode,
    rules: Rules,
    examples: HashMap<usize, String>,
    text: SharedString,
    media: Option<Arc<HashMap<String, Option<Media>>>>,
    marks: Option<Arc<MarkText>>,
    now: i64,
}

/// A preview, and what else is known of it: the fields of [`BatchRename`] with these names.
struct Worked {
    simulation: Simulation,
    lines: Option<Lines>,
    synthesized: Option<glint_model::flashfill::SynthesizedRule>,
    doubt: Arc<[bool]>,
}

impl Inputs {
    fn work(&self) -> Worked {
        let of = |simulation, lines| Worked {
            simulation,
            lines,
            synthesized: None,
            doubt: Arc::from([]),
        };
        match self.mode {
            RenameMode::Rules => {
                let (media, marks) = (self.media.as_deref(), self.marks.as_deref());
                let simulation = simulate(&self.items, &self.existing, &self.rules, media, marks, self.now);
                of(simulation, None)
            }
            RenameMode::ByExample => self.by_example(),
            RenameMode::AsText => {
                let (names, lines) = names_from(&self.text, &self.items);
                of(simulation_of(&self.items, names, &self.existing), Some(lines))
            }
        }
    }

    fn by_example(&self) -> Worked {
        let mut active: Vec<glint_model::flashfill::Example> = self
            .examples
            .iter()
            .filter_map(|(&idx, to)| {
                let item = self.items.get(idx)?;
                Some(glint_model::flashfill::Example {
                    index: idx,
                    from: item.name.clone(),
                    to: to.clone(),
                })
            })
            .collect();
        active.sort_by_key(|ex| ex.index);
        let has_change = active.iter().any(|ex| ex.to != ex.from && !ex.to.is_empty());

        let found = if has_change {
            let all_inputs: Vec<String> = self.items.iter().map(|i| i.name.clone()).collect();
            glint_model::flashfill::synthesize_with_doubt(&active, &all_inputs)
        } else {
            None
        };
        let (rule, doubt) = found.unzip();

        let names = self.items.iter().enumerate().map(|(idx, item)| {
            if let Some(rule) = &rule {
                rule.apply(&item.name, idx)
            } else if has_change {
                self.examples.get(&idx).cloned().unwrap_or_else(|| item.name.clone())
            } else {
                item.name.clone()
            }
        });
        Worked {
            simulation: simulation_of(&self.items, names.collect(), &self.existing),
            lines: None,
            synthesized: rule,
            doubt: doubt.unwrap_or_default().into(),
        }
    }
}

/// The dialog's data: the items, the rules, and the preview they make.
pub struct BatchRename {
    items: Arc<[Item]>,
    existing: Arc<HashSet<String>>,
    mode: RenameMode,
    rules: Rules,
    pub(super) examples: HashMap<usize, String>,
    synthesized: Option<glint_model::flashfill::SynthesizedRule>,
    /// By example: the rows (by position) that the examples leave open, because another reading that fits them as
    /// well would name them differently.
    doubt: Arc<[bool]>,
    /// As text: what the box holds, and how its lines go with the items (`None` in the other modes).
    text: SharedString,
    lines: Option<Lines>,
    details: Details,
    marks: MarksRead,
    simulation: Arc<Simulation>,
    /// What `{now}` stands for: when the model was made, so the names Rename makes are the ones the preview showed.
    now: i64,
    pub(super) source: Source,
    running: bool,
    /// The preview is being worked out in the background: `simulation` is still the one before.
    working: bool,
    /// `simulation` is still of another mode, or lacks the details that were just read: nothing is said of it.
    late: bool,
    work: Keep<Task<()>>,
    details_task: Keep<Task<()>>,
    marks_task: Keep<Task<()>>,
}

impl BatchRename {
    /// A model over `items`; `existing` holds the lower-cased names in their folder that aren't among them.
    #[must_use]
    pub fn new(items: Vec<Item>, existing: HashSet<String>, source: Source) -> Self {
        let items: Arc<[Item]> = items.into();
        let existing = Arc::new(existing);
        let rules = Rules::default();
        let now = now_ms();
        let simulation = Arc::new(simulate(&items, &existing, &rules, None, None, now));
        Self {
            items,
            existing,
            mode: RenameMode::Rules,
            rules,
            examples: HashMap::new(),
            synthesized: None,
            doubt: Arc::from([]),
            text: SharedString::default(),
            lines: None,
            details: Details::Idle,
            marks: MarksRead::Idle,
            simulation,
            now,
            source,
            running: false,
            working: false,
            late: false,
            work: Keep::default(),
            details_task: Keep::default(),
            marks_task: Keep::default(),
        }
    }

    /// The model with `{now}` standing for `now` (Unix milliseconds) instead of when it was made: the moment a menu
    /// showed the names at, or a test's.
    #[must_use]
    pub fn at(mut self, now: i64) -> Self {
        self.now = now;
        self.take(self.inputs().work());
        self
    }

    /// The items being renamed, shared, so that a frame holds them without a copy.
    #[must_use]
    pub fn items(&self) -> &Arc<[Item]> {
        &self.items
    }

    /// Current rename mode (`Rules`, `ByExample` or `AsText`).
    #[must_use]
    pub fn mode(&self) -> RenameMode {
        self.mode
    }

    /// The rules as set.
    #[must_use]
    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// The active synthesized FlashFill rule when in `ByExample` mode.
    #[must_use]
    pub fn synthesized(&self) -> Option<&glint_model::flashfill::SynthesizedRule> {
        self.synthesized.as_ref()
    }

    /// By example: which rows the examples leave open (see `flashfill::synthesize_with_doubt`). Empty without a rule.
    #[must_use]
    pub fn doubt(&self) -> &Arc<[bool]> {
        &self.doubt
    }

    /// As text: how the lines go with the items.
    pub(super) fn lines(&self) -> Option<Lines> {
        self.lines
    }

    /// The preview.
    #[must_use]
    pub fn simulation(&self) -> &Arc<Simulation> {
        &self.simulation
    }

    /// The files' details are being read and the pattern needs them (`reading`).
    #[must_use]
    pub fn reading(&self) -> bool {
        self.mode == RenameMode::Rules
            && ((wants_details(&self.rules.pattern) && !matches!(self.details, Details::Ready(_)))
                || (wants_marks(&self.rules.pattern) && matches!(self.marks, MarksRead::Idle | MarksRead::Reading)))
    }

    /// Why the items' labels and tags couldn't be read, while the pattern asks for them: the names leave them out.
    #[must_use]
    pub fn marks_failure(&self) -> Option<&SourceError> {
        match &self.marks {
            MarksRead::Failed(error) if self.mode == RenameMode::Rules && wants_marks(&self.rules.pattern) => {
                Some(error)
            }
            _ => None,
        }
    }

    /// Renaming is under way.
    #[must_use]
    pub fn running(&self) -> bool {
        self.running
    }

    /// The preview doesn't show the last change yet: it is being worked out.
    pub(super) fn working(&self) -> bool {
        self.working
    }

    /// The preview is of another mode still, or lacks the details that were just read.
    pub(super) fn late(&self) -> bool {
        self.late
    }

    /// Whether Rename may be pressed: something changes, nothing is wrong, nothing is under way.
    #[must_use]
    pub fn can_apply(&self) -> bool {
        !self.running
            && !self.reading()
            && self.lines.is_none_or(|lines| lines.fit(self.items.len()))
            && self.simulation.regex_error.is_none()
            && self.simulation.conflict_count == 0
            && self.simulation.changed_count > 0
    }

    /// Switches between explicit pattern rules, FlashFill example mode and the names as text.
    pub fn set_mode(&mut self, mode: RenameMode, cx: &mut Context<Self>) {
        if self.mode == mode {
            return;
        }
        self.mode = mode;
        self.late = true;
        self.resimulate(cx);
        cx.notify();
    }

    /// Updates or clears the typed example for row `index` and re-synthesizes the batch preview.
    pub fn set_example(&mut self, index: usize, to: String, cx: &mut Context<Self>) {
        if index >= self.items.len() {
            return;
        }
        // The name as it stands says nothing: the box starts with it, and putting it back takes the example away.
        if to.is_empty() || self.items.get(index).is_some_and(|item| item.name == to) {
            self.examples.remove(&index);
        } else {
            self.examples.insert(index, to);
        }
        if self.mode == RenameMode::ByExample {
            self.resimulate(cx);
        }
        cx.notify();
    }

    /// As text: the box holds `text`.
    pub fn set_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.text = text.into();
        if self.mode == RenameMode::AsText {
            self.resimulate(cx);
        }
        cx.notify();
    }

    /// Clears all typed examples and restores the preview to original names.
    pub fn reset_examples(&mut self, cx: &mut Context<Self>) {
        self.examples.clear();
        self.synthesized = None;
        self.doubt = Arc::from([]);
        if self.mode == RenameMode::ByExample {
            self.resimulate(cx);
        }
        cx.notify();
    }

    /// Works out the preview again. Of many items that takes a while (thousands, a good part of a second for the biggest
    /// folders), so it is done on a background thread then, and the preview before stays until it is there.
    fn resimulate(&mut self, cx: &mut Context<Self>) {
        let inputs = self.inputs();
        if self.items.len() <= AT_ONCE {
            self.take(inputs.work());
            return;
        }
        self.working = true;
        let work = cx.background_spawn(async move { inputs.work() });
        // One more change before it is done drops it, and starts anew.
        self.work.hold(cx.spawn(async move |this, cx| {
            let worked = work.await;
            this.update(cx, |this, cx| {
                this.working = false;
                this.take(worked);
                cx.notify();
            })
            .ok();
        }));
    }

    /// What the preview is worked out from, as it is now.
    fn inputs(&self) -> Inputs {
        Inputs {
            items: self.items.clone(),
            existing: self.existing.clone(),
            mode: self.mode,
            rules: self.rules.clone(),
            examples: self.examples.clone(),
            text: self.text.clone(),
            media: match &self.details {
                Details::Ready(found) => Some(found.clone()),
                _ => None,
            },
            marks: match &self.marks {
                MarksRead::Ready(found) => Some(found.clone()),
                _ => None,
            },
            now: self.now,
        }
    }

    fn take(&mut self, worked: Worked) {
        self.simulation = worked.simulation.into();
        self.lines = worked.lines;
        self.synthesized = worked.synthesized;
        self.doubt = worked.doubt;
        self.late = false;
    }

    /// Changes the rules and works out the preview again; reads the files' details the first time the
    /// pattern asks for one.
    pub fn update_rules(&mut self, change: impl FnOnce(&mut Rules), cx: &mut Context<Self>) {
        let before = self.rules.clone();
        change(&mut self.rules);
        if self.rules == before {
            return;
        }
        self.resimulate(cx);
        if wants_details(&self.rules.pattern) && matches!(self.details, Details::Idle) {
            self.read_details(cx);
        }
        if wants_marks(&self.rules.pattern) && matches!(self.marks, MarksRead::Idle) {
            self.read_marks(cx);
        }
        cx.notify();
    }

    /// "Reset": every rule back to its start. The regex and match case switches stay, as they did.
    pub fn reset_rules(&mut self, cx: &mut Context<Self>) {
        let (use_regex, case_sensitive) = (self.rules.use_regex, self.rules.case_sensitive);
        self.update_rules(
            |rules| {
                *rules = Rules {
                    use_regex,
                    case_sensitive,
                    ..Rules::default()
                }
            },
            cx,
        );
    }

    /// Reads the items' details on core's runtime, once. A failure leaves the map empty, so the preview
    /// falls back to the items' dates and empty text.
    fn read_details(&mut self, cx: &mut Context<Self>) {
        self.details = Details::Reading;
        let paths: Vec<String> = self.items.iter().map(|i| i.path.clone()).collect();
        let reading = (self.source.details)(paths.clone());
        self.details_task.hold(cx.spawn(async move |this, cx| {
            let map = media_map(reading, paths).await;
            this.update(cx, |this, cx| {
                this.details = Details::Ready(Arc::new(map));
                this.late = true;
                this.resimulate(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Reads the items' marks through the tags hub's backend on core's runtime, once, and works out each
    /// item's label and tags as text with the labels as they are when the marks land. A failure is kept for the
    /// dialog to say, and the two tokens are empty text.
    fn read_marks(&mut self, cx: &mut Context<Self>) {
        self.marks = MarksRead::Reading;
        let paths: Vec<String> = self.items.iter().map(|i| i.path.clone()).collect();
        let reading = marks_of(paths.clone(), cx);
        self.marks_task.hold(cx.spawn(async move |this, cx| {
            let found = reading.await;
            this.update(cx, |this, cx| {
                this.marks = match found {
                    Ok(found) => MarksRead::Ready(Arc::new(mark_map(paths, found, cx))),
                    Err(error) => MarksRead::Failed(Arc::new(error)),
                };
                this.late = true;
                this.resimulate(cx);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Starts renaming: the pairs to ask core for, or `None` when Rename isn't allowed now.
    pub(super) fn begin(&mut self, cx: &mut Context<Self>) -> Option<Vec<RenamePair>> {
        if self.working || !self.can_apply() {
            return None;
        }
        self.running = true;
        cx.notify();
        Some(self.simulation.pairs())
    }

    pub(super) fn end(&mut self, cx: &mut Context<Self>) {
        self.running = false;
        cx.notify();
    }
}

/// The details `reading` brings for `paths` (in their order), by path: `None` for a file that says nothing. A failed
/// read leaves the map empty, so names fall back to the items' dates and empty text.
pub(super) async fn media_map(
    reading: Fut<Result<Vec<Option<Media>>, SourceError>>,
    paths: Vec<String>,
) -> HashMap<String, Option<Media>> {
    let found = run(reading).await.unwrap_or_else(|error| {
        glint_core::crash::note(format_args!(
            "couldn't read the details of the files to rename: {error}"
        ));
        Vec::new()
    });
    paths
        .into_iter()
        .enumerate()
        .map(|(i, path)| (path, found.get(i).cloned().flatten()))
        .collect()
}

/// Reads the marks of `paths` through the tags hub's backend on core's runtime, in their order.
///
/// # Errors
///
/// When the read's task panics or is cancelled.
pub(super) fn marks_of(
    paths: Vec<String>,
    cx: &mut App,
) -> impl Future<Output = Result<Vec<Marks>, SourceError>> + use<> {
    let reading = crate::explorer::tags::hub(cx).read(cx).backend().read_marks(paths);
    async move { Ok(core_bridge::call(reading).await?) }
}

/// What `{label}` and `{tags}` stand for in each of `paths`, by path, from the marks [`marks_of`] found and the labels
/// of Settings as they are now.
pub(super) fn mark_map(paths: Vec<String>, found: Vec<Marks>, cx: &App) -> MarkText {
    let labels = crate::state::try_settings(cx).map_or_else(glint_model::marks::default_labels, |s| s.labels.clone());
    paths
        .into_iter()
        .zip(found)
        .map(|(path, marks)| (path, mark_text(&labels, &marks)))
        .collect()
}

/// The items and the folder's other names for `paths`, from the folder on screen: the entries of the
/// tab if it lists them (or the search's results), else items known by their path alone. The other names
/// are those of the listing outside the selection; a search's results have none (the items may be in
/// different folders, and core still refuses a name that is taken), and neither have items the folder
/// lists none of: they are another folder's (a side column's, the disk usage map's).
///
/// One pass over the listing, matching its lower-cased names against the selection's first, so a folder of
/// 100,000 entries costs no more than reading it (the entries are shared, not copied).
pub fn gather(paths: &[String], cx: &App) -> (Vec<Item>, HashSet<String>) {
    let shown = try_explorer(cx).and_then(|explorer| {
        explorer
            .read(cx)
            .active_tab()
            .map(|tab| (tab.find.as_ref().map(|find| find.entries.clone()), tab.shared_entries()))
    });
    let Some((found, folder)) = shown else {
        return (paths.iter().map(|p| Item::from_path(p)).collect(), HashSet::new());
    };
    let searching = found.is_some();
    let lowered: Vec<String> = paths.iter().map(|p| p.to_lowercase()).collect();
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    for (ix, path) in paths.iter().enumerate() {
        by_name.entry(base_name(path).to_lowercase()).or_default().push(ix);
    }
    let mut items: Vec<Option<Item>> = vec![None; paths.len()];
    // Whether `entry` is one of the selection (filling in its item the first time it's seen).
    let mut pick = |entry: &FileEntry| -> bool {
        let Some(candidates) = by_name.get(entry.lower.as_str()) else {
            return false;
        };
        // The selection is named by text, so an entry whose path isn't Unicode isn't one of it.
        let Some(path) = entry.path.to_str().map(str::to_lowercase) else {
            return false;
        };
        let mut hit = false;
        for &ix in candidates {
            if lowered.get(ix).is_some_and(|l| *l == path) {
                hit = true;
                if let Some(slot) = items.get_mut(ix).filter(|slot| slot.is_none()) {
                    *slot = Some(Item::from_entry(entry));
                }
            }
        }
        hit
    };
    for entry in found.iter().flat_map(|found| found.iter()) {
        pick(entry);
    }
    let mut existing = HashSet::new();
    for entry in folder.iter().flat_map(|folder| folder.iter()) {
        if !pick(entry) && !searching {
            existing.insert(entry.lower.clone());
        }
    }
    if items.iter().all(Option::is_none) {
        existing.clear();
    }
    let items = items
        .into_iter()
        .zip(paths)
        .map(|(item, path)| item.unwrap_or_else(|| Item::from_path(path)))
        .collect();
    (items, existing)
}

/// Reads the folders of a batch again, so the list shows the new names.
fn reload_folders(folders: &[String], cx: &mut App) {
    if let Some(explorer) = try_explorer(cx) {
        explorer.update(cx, |explorer, cx| {
            for folder in folders {
                explorer.reload_folder(folder, cx);
            }
        });
    }
}

/// Keeps how to take the batch back, so Ctrl+Z does: the explorer's step holds the pairs that put every name back, and
/// runs them through core's all-or-nothing renamer. `None` when the batch changed nothing (no way back) or there is no
/// explorer.
pub(super) fn remember(applied: &Applied, cx: &mut App) -> Option<UndoId> {
    if applied.undo_ops.is_empty() {
        return None;
    }
    let explorer = try_explorer(cx)?;
    let pairs = applied
        .undo_ops
        .iter()
        .map(|pair| BatchPair {
            from: pair.from.clone(),
            to: pair.to.clone(),
        })
        .collect();
    let what = applied.undo_what();
    Some(explorer.update(cx, |explorer, cx| {
        explorer.remember_undo(what, UndoAction::RenameBatch(pairs), cx)
    }))
}

/// Says a batch was done (`Renamed 3 items in 1.2 ms`) with an Undo button, keeps it for Ctrl+Z and for "Undo
/// last batch", and reads the folders again. All three undo the same step, an `UndoAction::RenameBatch` of
/// `undo_ops`' pairs, which the explorer runs through core's all-or-nothing renamer.
pub(super) fn renamed(mut applied: Applied, window: &mut Window, cx: &mut App) {
    reload_folders(&applied.folders, cx);
    applied.step = remember(&applied, cx);
    cx.set_global(LastBatch(applied.step.map(|_| applied.clone())));
    let mut note = Notification::success(applied.message());
    if let Some(step) = applied.step {
        let key = usize_from_u64(step.0);
        note = note
            .id1::<UndoToast>(key)
            .action(move |_, _, _| {
                Button::new("batch-rename-undo")
                    .label(t!("Undo"))
                    .on_click(move |_, window, cx| {
                        window.remove_notification1::<UndoToast>(key, cx);
                        undo_batch(step, cx);
                    })
            })
            .hide_after(OFFER_FOR);
    }
    window.push_notification(note, cx);
}

/// Puts the names of a batch back, as Ctrl+Z would: the explorer runs the step, says how it went and reads the folders
/// again. If it fails, the explorer's own notice offers to try again.
pub(super) fn undo_batch(step: UndoId, cx: &mut App) {
    cx.set_global(LastBatch(None));
    if let Some(explorer) = try_explorer(cx) {
        explorer.update(cx, |explorer, cx| explorer.undo(Some(step), cx).detach());
    }
}
