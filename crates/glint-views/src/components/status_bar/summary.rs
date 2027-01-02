//! What the status bar says about the active tab, worked out from the explorer's state: the counts, the selection, how
//! the listing came and how long it took, the search run, and the folder's breakdown by kind.
//!
//! The view calls `Summary::of` when the explorer changes, not on every frame, and draws what it holds. Nothing
//! here touches GPUI, so the text and the numbers are tested on their own.

use super::sentence::Worth;
use crate::components::file_grid::thumbnail::ThumbRun;
use crate::explorer::{Engine, FindEngine, Rows, Selection, SizeRun, Tab, TabId};
use crate::i18n::{self, Separator};
use crate::t;
use glint_model::english;
use glint_model::entries::{FileEntry, is_link, is_recycled};
use glint_model::file_types::{TYPE_GROUPS, TypeGroup, group_filter, type_group};
use glint_model::format::{format_count, plural};
use glint_model::store::StatusCounts;

/// A size as the status bar says it: in its reading order inside an Arabic line too ([`crate::kit::ltr_unit`]).
pub(super) fn format_size(bytes: u64) -> String {
    crate::kit::ltr_unit(glint_model::format::format_size(bytes)).to_string()
}

/// A time as the status bar says it: in its reading order inside an Arabic line too ([`crate::kit::ltr_unit`]).
fn format_duration(ms: f64) -> String {
    crate::kit::ltr_unit(glint_model::format::format_duration(ms)).to_string()
}

/// [`format_duration`] of a [`Duration`].
fn format_took(took: Duration) -> String {
    format_duration(took.as_secs_f64() * 1000.0)
}
use gpui_kit::SharedString;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// The folders' color on the breakdown. Folders aren't a kind of file, so they get their own group, with a hue and
/// saturation of their own.
pub(crate) const FOLDERS: TypeGroup = TypeGroup {
    name: english!("Folders"),
    hue: 38,
    sat: 82,
};

/// How many entries the breakdown looks at: enough to say what a folder is made of, with no wait on a huge one.
pub(crate) const SAMPLE: usize = 4000;

/// One kind's share of the folder: what the breakdown's bar and chips show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub group: TypeGroup,
    /// Items of this kind in the sample.
    pub count: usize,
    /// Bytes of the files of this kind (a folder counts the size "Folder sizes" measured for it, else nothing).
    pub bytes: u64,
    /// The search box text that shows only this kind; empty when there is none (other files).
    pub query: String,
}

/// The breakdown of a folder's first [`SAMPLE`] entries, most common kind first. Ties keep the order the kinds first
/// appeared in (the sort is stable).
#[cfg(test)]
pub(crate) fn spectrum(entries: &[FileEntry]) -> Vec<Category> {
    spectrum_sized(entries, None)
}

/// `spectrum`, with the folder sizes measured for the folder: a folder weighs what was measured for it, or nothing. One in
/// the Recycle Bin comes with its size.
pub(crate) fn spectrum_sized(entries: &[FileEntry], sizes: Option<&SizeRun>) -> Vec<Category> {
    spectrum_sized_filtered(entries, sizes, false)
}

/// [`spectrum_sized`], optionally skipping hidden entries inline without cloning the listing.
pub(crate) fn spectrum_sized_filtered(
    entries: &[FileEntry],
    sizes: Option<&SizeRun>,
    skip_hidden: bool,
) -> Vec<Category> {
    let mut out: Vec<Category> = Vec::new();
    for entry in entries
        .iter()
        .filter(|e| !skip_hidden || !glint_model::entries::is_hidden(e))
        .take(SAMPLE)
    {
        let group = if entry.dir { FOLDERS } else { *type_group(entry) };
        let bytes = if entry.dir && !is_recycled(entry) {
            sizes.and_then(|run| run.size_of(&entry.name)).unwrap_or(0)
        } else {
            entry.size
        };
        if let Some(category) = out.iter_mut().find(|c| c.group.name == group.name) {
            category.count += 1;
            category.bytes = category.bytes.saturating_add(bytes);
        } else {
            let query = if entry.dir {
                "folder:".to_string()
            } else if group != TYPE_GROUPS.other {
                group_filter(&group)
            } else {
                String::new()
            };
            out.push(Category {
                group,
                count: 1,
                bytes,
                query,
            });
        }
    }
    out.sort_by_key(|category| std::cmp::Reverse(category.count));
    out
}

/// A search run, as the bar words it (`FindRun`, the parts the bar shows).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FindInfo {
    /// Who answers; None until known.
    pub engine: Option<FindEngine>,
    pub fuzzy: bool,
    pub running: bool,
    pub found: usize,
    /// How long the search took, once it has ended.
    pub elapsed: Duration,
    pub limited: bool,
}

/// An archive's list of entries, as the bar words it (`archive` in the listing).
#[derive(Clone, Debug, PartialEq)]
pub struct ArchiveInfo {
    /// The archive's file name ("backup.zip").
    pub name: String,
    pub format: &'static str,
    pub cached: bool,
    pub entries: usize,
    pub read_ms: f64,
}

/// How a measuring of the folder's sizes went, once it is done (`sizes && !sizes.running`): who measured, how much
/// there was in the folder, and how long it took.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sized {
    /// "index" or "pdu", or an archive's format: never translated.
    pub engine: String,
    pub total: u64,
    pub elapsed: f64,
}

impl Sized {
    /// `{engine} sized {size} in {time}`, as the bar says it (`sized`).
    pub fn words(&self) -> SharedString {
        t!(
            "{engine} sized {size} in {time}",
            engine = self.engine.clone(),
            size = format_size(self.total),
            time = format_duration(self.elapsed)
        )
    }
}

/// What the folder lets the bar do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rights {
    /// Windows keeps the folder closed and nothing could be listed: the bar says "No access".
    pub no_access: bool,
    /// The items can be looked into, renamed and zipped from the bar: not an archive's, a remote's, a phone's, a closed
    /// folder's, the Recycle Bin's, Recent's or the Gallery's.
    pub writable: bool,
}

/// What the bar shows about the active tab. Built by `Summary::of`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    /// The tab the bar follows (the active one).
    pub tab: Option<TabId>,
    /// This PC, with no search: the bar says how many drives there are.
    pub this_pc: bool,
    /// The plugin whose page the tab shows, with no search: there is nothing to count. By its id, which the bar says as the
    /// plugin is called.
    pub page_of: Option<SharedString>,
    /// How many drives this PC has (`drives` in the explorer).
    pub drives: usize,
    /// The tab has a listing (a folder, an archive, the index's view of a closed folder, a place).
    pub has_listing: bool,
    /// The rows the list shows.
    pub shown: usize,
    /// None is there yet, and some may come: there is no count to give ([`Tab::is_counted`]).
    pub uncounted: bool,
    /// Items the "Show hidden items" setting left out.
    pub hidden: usize,
    /// How the items are counted, as Settings say.
    pub counts: StatusCounts,
    /// What the whole folder weighs with all that is below it, once every part of it is known ([`weight_of`]). None too while
    /// the search box narrows it.
    pub weight: Option<u64>,
    /// Rows selected. Their paths are read when a button needs them ([`Tab::selected_paths`]): with everything in a big
    /// folder selected, copying them for every change was felt.
    pub selected: usize,
    /// Selected rows that are files, and their bytes. In the Recycle Bin the folders are among them.
    pub selected_files: usize,
    pub selected_bytes: u64,
    /// What the folder lets the bar do.
    pub rights: Rights,
    /// Entries in the folder's listing (not only the rows shown): the popover's header counts them.
    pub listing_entries: usize,
    /// How long the listing took, and who answered.
    pub read_ms: Option<f64>,
    pub engine: Option<Engine>,
    /// Milliseconds from the click to the list on screen.
    pub shown_in: f64,
    pub archive: Option<ArchiveInfo>,
    pub find: Option<FindInfo>,
    /// The search box's text (`filter`).
    pub filter: String,
    /// The folder's breakdown by kind (empty without a listing).
    pub spectrum: Vec<Category>,
    /// The folder's sizes, measured and done; `None` while they are being measured or when they never were.
    pub sized: Option<Sized>,
    /// The tab's lane in the thumbnail service (`tab3`): the bar reads that tab's burst of thumbnails by it.
    pub lane: String,
    /// The scope the grid times its thumbnails under (`dir:C:\a:grid`) while the tab shows the grid; empty in
    /// the other views, where the bar says nothing about thumbnails.
    pub thumbs_scope: String,
}

impl Summary {
    /// The summary of `tab` (`None` when there is no tab), with this PC's `drives`.
    #[cfg(test)]
    pub fn of(tab: Option<&Tab>, drives: usize) -> Summary {
        Summary::of_sized(tab, drives, None)
    }

    /// [`Summary::of`] with the folder sizes measured for the tab's folder (`Explorer::size_run`).
    #[cfg(test)]
    pub fn of_sized(tab: Option<&Tab>, drives: usize, sizes: Option<&SizeRun>) -> Summary {
        Summary::of_counted(tab, drives, sizes, &mut SelectedCount::default())
    }

    /// `Summary::of_sized`, the selection counted by `counted` (kept by the bar from one change to the next).
    pub fn of_counted(
        tab: Option<&Tab>,
        drives: usize,
        sizes: Option<&SizeRun>,
        counted: &mut SelectedCount,
    ) -> Summary {
        let Some(tab) = tab else {
            return Summary {
                drives,
                this_pc: true,
                ..Summary::default()
            };
        };
        let find = tab.find.as_ref().map(|find| FindInfo {
            engine: find.engine,
            // Names a letter or two off; files found by what is in them were found as typed.
            fuzzy: find.caveats.fuzzy && find.entries.len() > find.inside.only.len(),
            running: find.running,
            found: find.entries.len(),
            elapsed: find.elapsed,
            limited: find.caveats.limited || find.inside.limited,
        });
        let (selected, selected_files, selected_bytes) = counted.of(tab);
        let mut summary = Summary {
            tab: Some(tab.id),
            this_pc: tab.is_this_pc() && find.is_none(),
            page_of: tab.plugin_place().map(|place| place.plugin().into()),
            drives,
            has_listing: tab.listing.is_some(),
            shown: tab.rows.len(),
            uncounted: !tab.is_counted(),
            hidden: tab.rows.hidden,
            counts: StatusCounts::Words,
            weight: weight_of(tab, sizes).filter(|_| tab.filter.trim().is_empty()),
            selected,
            selected_files,
            selected_bytes,
            rights: Rights {
                no_access: tab.is_closed() && tab.listing.is_none() && find.is_none(),
                writable: tab.archive().is_none()
                    && !tab.is_closed()
                    && !tab.is_recycle_bin()
                    && tab.location.plugin_place().is_none()
                    && !tab.location.is_on_device()
                    && !tab.location.is_recent()
                    && !tab.location.is_gallery(),
            },
            listing_entries: tab.entries().len(),
            read_ms: None,
            engine: None,
            shown_in: tab.shown_in,
            archive: None,
            find,
            filter: tab.filter.clone(),
            spectrum: Vec::new(),
            sized: sizes.and_then(SizeRun::sized).map(|line| Sized {
                engine: line.engine.to_string(),
                total: line.total,
                elapsed: line.elapsed,
            }),
            lane: tab.id.to_string(),
            thumbs_scope: if tab.view.is_tiles() {
                format!("{}:grid", tab.view_key())
            } else {
                String::new()
            },
        };
        if let Some(listing) = &tab.listing {
            summary.read_ms = Some(listing.elapsed);
            summary.engine = Some(listing.engine());
            summary.archive = listing.archive.as_ref().map(|archive| ArchiveInfo {
                name: archive.path.base_name().into_owned(),
                format: archive.format,
                cached: archive.cached,
                entries: archive.entries as usize,
                read_ms: archive.read_ms,
            });
            summary.spectrum = spectrum_of(&listing.entries, sizes);
        }
        summary
    }
}

/// How many rows are selected, how many of them are files, and their bytes. A path that isn't a row isn't counted. A
/// folder in the Recycle Bin counts as a file does, as it comes with its size.
fn selected_of(tab: &Tab) -> (usize, usize, u64) {
    let chosen = tab.rows.chosen(&tab.selection);
    let (files, bytes) = chosen
        .iter()
        .filter(|e| !e.dir || is_recycled(e))
        .fold((0, 0u64), |(files, bytes), e| (files + 1, bytes.saturating_add(e.size)));
    (chosen.len(), files, bytes)
}

/// The selection's counts last worked out, with the rows and the selection they are of (held, so the same lists
/// can't come back at another's address). The bar is told of every change of the explorer, and most of them (a
/// thumbnail, a size, a hover) leave both as they were.
#[derive(Default)]
pub struct SelectedCount(Option<(Rows, Selection, (usize, usize, u64))>);

impl SelectedCount {
    fn of(&mut self, tab: &Tab) -> (usize, usize, u64) {
        if let Some((rows, selection, counted)) = &self.0
            && rows.same_lists(&tab.rows)
            && selection.same_paths(&tab.selection)
        {
            return *counted;
        }
        let counted = selected_of(tab);
        self.0 = Some((tab.rows.clone(), tab.selection.clone(), counted));
        counted
    }
}

/// How many listings' make-ups are kept: the status bar's and both panes' heads'.
const SPECTRA_KEPT: usize = 6;

type SizedBy = Option<(std::sync::Weak<HashMap<String, u64>>, u64)>;
/// Make-ups kept: keyed by `Weak` so old listings are freed off the UI thread by `let_go` rather than pinned here.
type Spectra = Vec<(std::sync::Weak<[FileEntry]>, bool, SizedBy, Vec<Category>)>;
/// The weights kept, by listing and folder sizes as the make-ups are.
type Weights = Vec<(std::sync::Weak<[FileEntry]>, SizedBy, Option<u64>)>;

/// Whether the sizes that something `kept` was worked out with are still the folder's `sizes`.
fn is_sized_by(kept: &SizedBy, sizes: Option<&SizeRun>) -> bool {
    match (kept, sizes) {
        (Some((map, version)), Some(run)) => {
            map.strong_count() > 0 && std::sync::Weak::as_ptr(map) == Arc::as_ptr(&run.sizes) && *version == run.version
        }
        (None, None) => true,
        _ => false,
    }
}

fn sized_by(sizes: Option<&SizeRun>) -> SizedBy {
    sizes.map(|run| (Arc::downgrade(&run.sizes), run.version))
}

/// What the folder that `tab` shows weighs, with all that is below it. `None` while the size of a folder in it isn't known,
/// and where the list is no folder: a sum of only some of it would look like all of it.
pub(crate) fn weight_of(tab: &Tab, sizes: Option<&SizeRun>) -> Option<u64> {
    if !(tab.location.is_folder_path() || tab.is_recycle_bin()) || tab.is_closed() {
        return None;
    }
    let entries = &tab.listing.as_ref()?.entries;
    let sizes = sizes.filter(|run| !run.running);
    WEIGHTS.with(|kept| {
        let mut kept = kept.borrow_mut();
        kept.retain(|(listing, ..)| listing.strong_count() > 0);
        let of_these =
            |listing: &std::sync::Weak<[FileEntry]>| std::ptr::addr_eq(listing.as_ptr(), Arc::as_ptr(entries));
        if let Some((.., weight)) = kept
            .iter()
            .find(|(listing, by, _)| of_these(listing) && is_sized_by(by, sizes))
        {
            return *weight;
        }
        let weight = weighed(entries, sizes);
        kept.insert(0, (Arc::downgrade(entries), sized_by(sizes), weight));
        kept.truncate(SPECTRA_KEPT);
        weight
    })
}

/// The size of all `entries` together, or `None` when one of the folders has none in `sizes`. What a link leads to is
/// elsewhere, and no part of it.
fn weighed(entries: &[FileEntry], sizes: Option<&SizeRun>) -> Option<u64> {
    let mut sum = 0u64;
    for entry in entries {
        let bytes = if !entry.dir || is_recycled(entry) {
            entry.size
        } else if is_link(entry) {
            0
        } else {
            sizes?.size_of(&entry.name)?
        };
        sum = sum.saturating_add(bytes);
    }
    Some(sum)
}

thread_local! {
    /// The weights worked out last, newest first: a cache, as `SPECTRA` is.
    static WEIGHTS: RefCell<Weights> = const { RefCell::new(Vec::new()) };

    /// The make-ups worked out last, newest first. A cache, not state: the bar and both panes' heads ask from the
    /// UI thread, and a miss only costs the work again.
    static SPECTRA: RefCell<Spectra> = const { RefCell::new(Vec::new()) };
}

/// [`spectrum_sized`] of a listing, worked out once for it and its folder sizes: the bar and each pane's head ask
/// on every change of the explorer (an arrow key), and the listing is nearly always the one asked about before.
pub(crate) fn spectrum_of(entries: &Arc<[FileEntry]>, sizes: Option<&SizeRun>) -> Vec<Category> {
    spectrum_of_shown(entries, sizes, false)
}

/// [`spectrum_of`], optionally skipping hidden entries inline without cloning the listing.
pub(crate) fn spectrum_of_shown(
    entries: &Arc<[FileEntry]>,
    sizes: Option<&SizeRun>,
    skip_hidden: bool,
) -> Vec<Category> {
    let entries_ptr = Arc::as_ptr(entries);
    SPECTRA.with(|kept| {
        let mut kept = kept.borrow_mut();
        kept.retain(|(listing, _, _, _)| listing.strong_count() > 0);
        if let Some(at) = kept.iter().position(|(listing, hidden, by, _)| {
            *hidden == skip_hidden
                && std::ptr::addr_eq(std::sync::Weak::as_ptr(listing), entries_ptr)
                && is_sized_by(by, sizes)
        }) {
            let hit = kept.remove(at);
            let spectrum = hit.3.clone();
            kept.insert(0, hit);
            return spectrum;
        }
        let spectrum = spectrum_sized_filtered(entries, sizes, skip_hidden);
        kept.insert(
            0,
            (Arc::downgrade(entries), skip_hidden, sized_by(sizes), spectrum.clone()),
        );
        kept.truncate(SPECTRA_KEPT);
        spectrum
    })
}

/// "1 item" or "12 items", counted in the user's grouping: through `plural`, so a language with more forms for a count
/// says each as it should ("17 عنصرًا").
pub(crate) fn items(n: usize) -> SharedString {
    plural(n, "item").into()
}

/// "1 drive" or "3 drives" (the This PC line).
pub(crate) fn drives(n: usize) -> SharedString {
    plural(n, "drive").into()
}

/// "1 selected item" or "2 selected items", in the forms the language has for a count.
pub(crate) fn selected(n: usize) -> SharedString {
    plural(n, "selected item").into()
}

/// The counts on the left: items, hidden, selected, and the selection's size, set apart as the language sets apart
/// facts on one line.
pub(crate) fn counts(s: &Summary) -> SharedString {
    let mut parts = count_parts(s);
    if s.selected_files > 0 {
        parts.push(format_size(s.selected_bytes));
    }
    i18n::join(&parts, Separator::Dot).into()
}

/// What [`counts`] says before the selection's size: the items (or "No access", or nothing while there is no count of
/// them), how many are hidden, what the whole folder weighs, and how many are selected.
pub(crate) fn count_parts(s: &Summary) -> Vec<String> {
    count_facts(s).into_iter().map(|(said, _)| said).collect()
}

/// [`count_parts`], and how much each of them matters.
pub(super) fn count_facts(s: &Summary) -> Vec<(String, Worth)> {
    if s.counts == StatusCounts::Numbers && !s.uncounted && !is_closed(s) {
        return vec![(in_numbers(s), Worth::Full)];
    }
    count_words(s)
}

/// "12 / 56 / 1": how many are selected, how many there are, and how many are hidden. All three are always there, or nobody
/// could tell which one is missing.
fn in_numbers(s: &Summary) -> String {
    [s.selected, s.shown, s.hidden].map(format_count).join(" / ")
}

/// Whether Windows keeps the folder closed, and there is nothing to count.
fn is_closed(s: &Summary) -> bool {
    s.rights.no_access && !s.has_listing && s.find.is_none()
}

/// [`count_facts`] in words, whatever Settings say.
pub(super) fn count_words(s: &Summary) -> Vec<(String, Worth)> {
    let mut facts = Vec::new();
    if is_closed(s) {
        facts.push((t!("No access").to_string(), Worth::Full));
    } else if !s.uncounted {
        facts.push((items(s.shown).to_string(), Worth::Full));
    }
    if s.hidden > 0 {
        facts.push((plural(s.hidden, "hidden item"), Worth::Full));
    }
    if let Some(weight) = s.weight.filter(|&weight| weight > 0 && s.find.is_none()) {
        // For translators: how large everything in the folder is together, in the status bar beside the size of what is
        // selected: "25 items · 3.2 GB in all · 1 selected item · 14 MB".
        let said = t!("{size} in all", size = format_size(weight));
        facts.push((said.to_string(), Worth::Folder));
    }
    if s.selected > 0 {
        facts.push((selected(s.selected).to_string(), Worth::Full));
    }
    facts
}

/// What the bar says about a search that is running or finished, set apart as the language sets apart facts on one
/// line. How long it took is said only if it is `timed`.
pub(crate) fn search_text(find: &FindInfo, timed: bool) -> SharedString {
    let engine: SharedString = find.engine.map(|engine| engine.to_string().into()).unwrap_or_default();
    let found = format_count(find.found);
    let parts: Vec<SharedString> = if find.running {
        vec![engine, t!("searching… {found} found", found = found)]
    } else {
        [
            Some(engine),
            find.fuzzy.then(|| t!("fuzzy")),
            Some(if timed {
                t!(
                    "{found} found in {time}",
                    found = found,
                    time = format_took(find.elapsed)
                )
            } else {
                t!("{found} found", found = found)
            }),
            find.limited.then(|| t!("stopped at the limit")),
        ]
        .into_iter()
        .flatten()
        .collect()
    };
    i18n::join(&parts, Separator::Dot).into()
}

/// One stretch of the time the folder took to show, for the popover's "How long it took".
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stage {
    pub label: SharedString,
    pub detail: SharedString,
    pub ms: f64,
}

/// The stages of showing the folder: reading it, getting it on screen, and measuring its folders. The bar adds the
/// thumbnails' ([`thumbs_stage`]) after these.
pub(crate) fn stages(s: &Summary) -> Vec<Stage> {
    let mut out = Vec::new();
    if let (Some(ms), Some(engine)) = (s.read_ms, s.engine) {
        let detail = match engine {
            Engine::Archive(format) => SharedString::from(format),
            Engine::Index => t!("from the index"),
            _ => t!("from the drive"),
        };
        out.push(Stage {
            label: t!("Folder read"),
            detail,
            ms,
        });
    }
    if s.shown_in > 0.0 {
        out.push(Stage {
            label: t!("On screen"),
            detail: items(s.shown),
            ms: s.shown_in,
        });
    }
    if let Some(sized) = &s.sized {
        out.push(Stage {
            label: t!("Folder sizes ({engine})", engine = sized.engine.clone()),
            detail: format_size(sized.total).into(),
            ms: sized.elapsed,
        });
    }
    out
}

/// The thumbnails of the items on screen, as the status bar reads them from the file grid's burst for the tab
/// (`ThumbRun`). A plain copy: the run keeps its own id, and the words and the stage are worked out from these.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Thumbs {
    /// Thumbnails that came.
    pub found: usize,
    /// Some are still on their way.
    pub pending: bool,
    /// From the burst's first request to its last answer, ms.
    pub elapsed_ms: f64,
    /// Where they came from: Windows' thumbnail cache, made from their files, or core's memory.
    pub cache: usize,
    pub made: usize,
    /// Milliseconds the shell spent making the ones it made.
    pub made_ms: f64,
    pub memory: usize,
}

impl Thumbs {
    /// The status bar's view of a burst.
    pub(crate) fn of(run: &ThumbRun) -> Thumbs {
        Thumbs {
            found: run.found,
            pending: run.pending > 0,
            elapsed_ms: run.elapsed_ms,
            cache: run.cache,
            made: run.made,
            made_ms: run.made_ms,
            memory: run.memory,
        }
    }
}

/// "12 thumbnails in 3.2 ms", or "12 thumbnails…" while more are on their way.
pub(crate) fn thumbs_line(th: &Thumbs) -> SharedString {
    let thumbnails = plural(th.found, "thumbnail");
    if th.pending {
        t!("{thumbnails}…", thumbnails = thumbnails)
    } else {
        t!(
            "{thumbnails} in {time}",
            thumbnails = thumbnails,
            time = format_duration(th.elapsed_ms)
        )
    }
}

/// The thumbnails' hover text: how long the burst took, how fast, and from where.
pub(crate) fn thumbs_title(th: &Thumbs) -> SharedString {
    let elapsed = format_duration(th.elapsed_ms);
    // The rate to the nearest whole, halves up; no rate when no time has passed.
    let rate = if th.elapsed_ms > 0.0 {
        (glint_model::num::nearest_f64(th.found) / (th.elapsed_ms / 1000.0) + 0.5).floor()
    } else {
        0.0
    };
    let mut from: Vec<String> = Vec::new();
    if th.cache > 0 {
        from.push(t!("{count} from Windows' thumbnail cache", count = format_count(th.cache)).to_string());
    }
    if th.made > 0 {
        let each = format_duration(th.made_ms / glint_model::num::nearest_f64(th.made));
        from.push(
            t!(
                "{count} made from their files ({each} each)",
                count = format_count(th.made),
                each = each
            )
            .to_string(),
        );
    }
    if th.memory > 0 {
        from.push(t!("{count} from memory", count = format_count(th.memory)).to_string());
    }
    let from = i18n::list(&from);
    // The rate is part of the sentence, so each language words and places it with the rest.
    if rate >= 1.0 {
        t!(
            "Thumbnails of the items on screen, {time} from the first request to the last ({rate} a second): {from}.",
            time = elapsed,
            rate = format_count(glint_model::num::saturating_usize(rate)),
            from = from
        )
    } else {
        t!(
            "Thumbnails of the items on screen, {time} from the first request to the last: {from}.",
            time = elapsed,
            from = from
        )
    }
}

/// The thumbnails' stage in "How long it took": its time, and how many came from the cache. None while some are still
/// on their way.
pub(crate) fn thumbs_stage(th: &Thumbs) -> Option<Stage> {
    if th.pending {
        return None;
    }
    Some(Stage {
        label: t!("Thumbnails ({count})", count = format_count(th.found)),
        detail: t!("{count} cached", count = format_count(th.cache)),
        ms: th.elapsed_ms,
    })
}

/// The bar's right side for a folder: the text, and what it says when hovered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Work {
    /// Nothing to say: no listing yet, or This PC (which says how many drives there are instead).
    Nothing,
    /// A search, running or finished.
    Search { running: bool, text: SharedString },
    /// A folder inside an archive: read from the archive's own list, which is read-only.
    Archive {
        lead: SharedString,
        shown: SharedString,
        title: SharedString,
    },
    /// A folder Windows keeps closed: listed from instant search's index.
    Index {
        lead: SharedString,
        shown: SharedString,
        title: SharedString,
    },
    /// A folder read from its drive (or a remote connection, or a place such as the Recycle Bin).
    Disk {
        lead: SharedString,
        shown: SharedString,
        /// "index sized 1.2 GB in 3 ms" once the folder sizes are measured (the bar shows it from the xl width).
        sized: Option<SharedString>,
        title: SharedString,
    },
}

impl Work {
    /// The work line for `s`. `lead` is the part a narrow bar leaves out (it says how long reading took).
    pub(crate) fn of(s: &Summary) -> Work {
        if let Some(find) = &s.find {
            return Work::Search {
                running: find.running,
                text: search_text(find, true),
            };
        }
        if s.this_pc {
            return Work::Nothing;
        }
        let (Some(read_ms), Some(engine)) = (s.read_ms, s.engine) else {
            return Work::Nothing;
        };
        let read = format_duration(read_ms);
        let shown_in = format_duration(s.shown_in);
        let shown = t!("shown in {time}", time = shown_in);
        match engine {
            Engine::Archive(_) => {
                let archive = s.archive.clone().unwrap_or(ArchiveInfo {
                    name: String::new(),
                    format: "",
                    cached: false,
                    entries: 0,
                    read_ms: 0.0,
                });
                let lead = if archive.cached {
                    t!("{format} · read in {time} ·", format = archive.format, time = read)
                } else {
                    t!(
                        "{format} · {items} read in {time} ·",
                        format = archive.format,
                        items = plural(archive.entries, "item"),
                        time = read
                    )
                };
                let title = if archive.cached {
                    t!(
                        "Glint already had the list of what's in {name} ({items}) in memory, and listed this folder from it in {read}; it was on screen {shown} after the click.",
                        name = archive.name,
                        items = plural(archive.entries, "item"),
                        read = read,
                        shown = shown_in
                    )
                } else {
                    t!(
                        "Glint read the list of what's in {name} ({items}) in {archive_read}, without extracting anything; this folder was on screen {shown} after the click.",
                        name = archive.name,
                        items = plural(archive.entries, "item"),
                        archive_read = format_duration(archive.read_ms),
                        shown = shown_in
                    )
                };
                Work::Archive { lead, shown, title }
            }
            Engine::Index => Work::Index {
                lead: t!("index · listed in {time} ·", time = read.clone()),
                shown,
                title: t!(
                    "Windows keeps this folder closed to your account, so Glint listed what instant search's index has in it, in {time}; it was on screen {shown} after the click. Nothing in it can be opened or changed here.",
                    time = read,
                    shown = shown_in
                ),
            },
            _ => {
                let sized = s.sized.as_ref().map(Sized::words);
                // A narrow bar keeps the time to screen and says the rest on hover, the sizes too.
                let and_sized = sized
                    .as_ref()
                    .map(|sized| t!(" The {sized}.", sized = sized.clone()).to_string())
                    .unwrap_or_default();
                Work::Disk {
                    lead: t!("read in {time} ·", time = read.clone()),
                    shown,
                    sized,
                    title: t!(
                        "Glint read this folder in {time}; it was on screen {shown} after the click.{sized} Click for what's in it.",
                        time = read,
                        shown = shown_in,
                        sized = and_sized
                    ),
                }
            }
        }
    }
}

/// The breakdown segment's hover text: its name, count and size ("Images: 2 (3.0 KB)"), or what a click does where it
/// has no size ("Folders: 3 (click to filter)").
pub(crate) fn segment_title(category: &Category) -> SharedString {
    let name = t!(category.group.name);
    let count = format_count(category.count);
    if category.bytes > 0 {
        t!(
            "{name}: {count} ({size})",
            name = name,
            count = count,
            size = format_size(category.bytes)
        )
    } else if category.query.is_empty() {
        t!("{name}: {count}", name = name, count = count)
    } else {
        t!("{name}: {count} (click to filter)", name = name, count = count)
    }
}

/// What clicking each kind's chip does, as a whole sentence, since a translated name can't be lowercased to fit into
/// another sentence.
static FILTER_TITLES: [(&TypeGroup, &str); 12] = [
    (&FOLDERS, english!("Click to filter to folders")),
    (&TYPE_GROUPS.images, english!("Click to filter to images")),
    (&TYPE_GROUPS.video, english!("Click to filter to videos")),
    (&TYPE_GROUPS.audio, english!("Click to filter to audio")),
    (&TYPE_GROUPS.archives, english!("Click to filter to archives")),
    (&TYPE_GROUPS.documents, english!("Click to filter to documents")),
    (&TYPE_GROUPS.code, english!("Click to filter to code and text")),
    (&TYPE_GROUPS.programs, english!("Click to filter to programs")),
    (&TYPE_GROUPS.system, english!("Click to filter to system files")),
    (&TYPE_GROUPS.disks, english!("Click to filter to disk images")),
    (&TYPE_GROUPS.data, english!("Click to filter to databases")),
    (&TYPE_GROUPS.fonts, english!("Click to filter to fonts")),
];

/// A chip's hover text: what clicking it does, or just its name when it can't filter.
pub(crate) fn chip_title(category: &Category) -> SharedString {
    let filter = FILTER_TITLES.iter().find(|(group, _)| **group == category.group);
    match filter {
        Some(&(_, sentence)) if !category.query.is_empty() => t!(sentence),
        _ => t!(category.group.name),
    }
}

/// Whether the search box already shows `category` (so clicking it clears the filter).
pub(crate) fn chip_active(category: &Category, filter: &str) -> bool {
    !category.query.is_empty() && filter.trim() == category.query
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::explorer::fake::{file, folder, hidden};
    use crate::explorer::{Listed, RowSpec, Selection, build_rows};
    use crate::testing;
    use glint_model::entries::attr;
    use glint_model::location::{Location, Place};
    use std::path::Path;
    use std::sync::Arc;

    fn tab_with(entries: Vec<FileEntry>) -> Tab {
        let mut tab = Tab::blank(TabId(7), Location::parse("C:\\a"), None);
        let entries: Arc<[FileEntry]> = Arc::from(entries);
        tab.rows = build_rows(&entries, &RowSpec::default(), 0);
        tab.listing = Some(Listed {
            path: Location::from_path("C:\\a"),
            entries,
            elapsed: 1.5,
            archive: None,
            from_index: false,
        });
        tab
    }

    fn select(tab: &mut Tab, paths: &[&str]) {
        tab.selection = Selection::of(paths.iter().map(Path::new));
    }

    #[test]
    fn the_breakdown_puts_the_most_common_kind_first_and_names_its_filter() {
        let _guard = testing::lock();
        let entries = vec![
            folder("C:\\a", "sub"),
            file("C:\\a", "a.txt", 100, 1),
            file("C:\\a", "b.txt", 200, 1),
            file("C:\\a", "c.txt", 300, 1),
            file("C:\\a", "pic.png", 50, 1),
        ];
        let parts = spectrum(&entries);
        assert_eq!(parts[0].count, 3, "three text files lead");
        assert_eq!(parts[0].bytes, 600);
        assert_eq!(parts[0].query, group_filter(&parts[0].group));
        let folders = parts.iter().find(|c| c.group == FOLDERS).expect("folders are a kind");
        assert_eq!(folders.query, "folder:");
        assert_eq!(folders.bytes, 0, "a folder nobody measured weighs nothing here");
        let images = parts.iter().find(|c| c.group == TYPE_GROUPS.images).expect("pictures");
        assert_eq!(images.count, 1);
        assert!(images.query.starts_with("ext:"));
    }

    #[test]
    fn other_files_have_no_filter_and_ties_keep_their_first_order() {
        let entries = vec![file("C:\\a", "mystery.qqq", 1, 1), file("C:\\a", "pic.png", 1, 1)];
        let parts = spectrum(&entries);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0].group, TYPE_GROUPS.other);
        assert!(parts[0].query.is_empty(), "other files can't be filtered to");
        assert_eq!(parts[1].group, TYPE_GROUPS.images, "a tie keeps the first kind first");
    }

    #[test]
    fn the_breakdown_looks_at_no_more_than_the_sample() {
        let entries: Vec<FileEntry> = (0..SAMPLE + 10)
            .map(|i| file("C:\\a", &format!("f{i}.png"), 1, 1))
            .collect();
        assert_eq!(spectrum(&entries)[0].count, SAMPLE);
    }

    #[test]
    fn a_kinds_bytes_saturate_at_u64_max() {
        let entries = vec![file("C:\\a", "a.png", u64::MAX, 1), file("C:\\a", "b.png", u64::MAX, 1)];
        let parts = spectrum(&entries);
        assert_eq!(parts[0].count, 2);
        assert_eq!(parts[0].bytes, u64::MAX);
    }

    #[test]
    fn counts_say_items_hidden_selected_and_the_size_of_selected_files() {
        let _guard = testing::lock();
        let mut tab = tab_with(vec![
            folder("C:\\a", "sub"),
            file("C:\\a", "file10.txt", 100, 10),
            file("C:\\a", "notes.md", 200, 20),
            hidden("C:\\a", ".secret"),
        ]);
        let s = Summary::of(Some(&tab), 0);
        assert_eq!(s.shown, 3);
        assert_eq!(s.hidden, 1);
        assert_eq!(counts(&s), "3 items · 1 hidden item");

        select(&mut tab, &["C:\\a\\notes.md"]);
        let s = Summary::of(Some(&tab), 0);
        assert_eq!(s.selected, 1);
        assert_eq!(counts(&s), "3 items · 1 hidden item · 1 selected item · 200 B");
        assert_eq!(tab.selected_paths(), [Path::new("C:\\a\\notes.md")]);

        select(&mut tab, &["C:\\a\\sub", "C:\\a\\file10.txt", "C:\\a\\nope.txt"]);
        let s = Summary::of(Some(&tab), 0);
        assert_eq!(s.selected, 2, "a path that isn't a row isn't counted");
        assert_eq!(s.selected_files, 1, "folders don't add bytes");
        assert_eq!(s.selected_bytes, 100);
        assert_eq!(counts(&s), "3 items · 1 hidden item · 2 selected items · 100 B");
    }

    /// Issue #187: a sum of only some of a folder would look like all of it.
    #[test]
    fn the_whole_folders_size_is_said_only_once_every_part_of_it_is_known() {
        let _guard = testing::lock();
        let mut link = folder("C:\\a", "way");
        link.attrs |= attr::LINK;
        let mut tab = tab_with(vec![
            folder("C:\\a", "one"),
            folder("C:\\a", "two"),
            link,
            file("C:\\a", "a.txt", 100, 1),
        ]);
        let run = |sizes: &[(&str, u64)], version| {
            let sizes = sizes.iter().map(|(name, bytes)| ((*name).to_owned(), *bytes));
            SizeRun::measured(sizes.collect(), version)
        };
        assert_eq!(weight_of(&tab, None), None);
        assert_eq!(
            weight_of(&tab, Some(&run(&[("one", 1000)], 1))),
            None,
            "one isn't measured"
        );
        let mut both = run(&[("one", 1000), ("two", 2000)], 2);
        assert_eq!(
            weight_of(&tab, Some(&both)),
            Some(3100),
            "what the link leads to is elsewhere"
        );
        both.running = true;
        assert_eq!(weight_of(&tab, Some(&both)), None, "still being measured");
        both.running = false;
        let summary = Summary::of_sized(Some(&tab), 0, Some(&both));
        assert_eq!(counts(&summary), "4 items · 3.0 KB in all");
        tab.filter = "a.txt".into();
        assert_eq!(
            Summary::of_sized(Some(&tab), 0, Some(&both)).weight,
            None,
            "the box shows only some of it"
        );
        // Files alone need no measuring.
        assert_eq!(
            weight_of(&tab_with(vec![file("C:\\a", "a.txt", 100, 1)]), None),
            Some(100)
        );
        let empty = Summary::of(Some(&tab_with(Vec::new())), 0);
        assert!(!counts(&empty).contains("in all"), "nothing in it, nothing to weigh");
    }

    #[test]
    fn a_selected_folder_in_the_recycle_bin_adds_its_size() {
        let _guard = testing::lock();
        let mut gone = folder("C:\\a", "sub");
        (gone.size, gone.attrs) = (2000, gone.attrs | attr::RECYCLED);
        let mut tab = tab_with(vec![gone, file("C:\\a", "a.txt", 100, 1)]);
        select(&mut tab, &["C:\\a\\sub", "C:\\a\\a.txt"]);
        let s = Summary::of(Some(&tab), 0);
        assert_eq!((s.selected, s.selected_files, s.selected_bytes), (2, 2, 2100));
        let kinds = spectrum(tab.entries());
        assert_eq!(kinds.iter().map(|kind| kind.bytes).sum::<u64>(), 2100);
    }

    #[test]
    fn kept_counts_follow_a_new_selection_and_new_rows() {
        let _guard = testing::lock();
        let mut tab = tab_with(vec![file("C:\\a", "a.txt", 100, 1), file("C:\\a", "b.txt", 200, 2)]);
        let mut counted = SelectedCount::default();
        select(&mut tab, &["C:\\a\\a.txt"]);
        let s = Summary::of_counted(Some(&tab), 0, None, &mut counted);
        assert_eq!((s.selected, s.selected_bytes), (1, 100));
        // The same rows and selection again: the kept counts.
        let s = Summary::of_counted(Some(&tab), 0, None, &mut counted);
        assert_eq!((s.selected, s.selected_bytes), (1, 100));
        select(&mut tab, &["C:\\a\\a.txt", "C:\\a\\b.txt"]);
        let s = Summary::of_counted(Some(&tab), 0, None, &mut counted);
        assert_eq!((s.selected, s.selected_bytes), (2, 300));
        // New rows with the same selection: counted again (b.txt has grown).
        let entries: Arc<[FileEntry]> = vec![file("C:\\a", "a.txt", 100, 1), file("C:\\a", "b.txt", 900, 3)].into();
        tab.rows = Rows::identity(entries);
        let s = Summary::of_counted(Some(&tab), 0, None, &mut counted);
        assert_eq!((s.selected, s.selected_bytes), (2, 1000));
    }

    #[test]
    fn a_kept_make_up_is_the_one_worked_out_and_new_sizes_change_it() {
        let _guard = testing::lock();
        let entries: Arc<[FileEntry]> = vec![folder("C:\\a", "sub"), file("C:\\a", "x.txt", 10, 1)].into();
        assert_eq!(spectrum_of(&entries, None), spectrum_sized(&entries, None));
        assert_eq!(
            spectrum_of(&entries, None),
            spectrum_sized(&entries, None),
            "asked again"
        );
        let run = SizeRun::measured(HashMap::from([("sub".to_string(), 500)]), 1);
        let sized = spectrum_of(&entries, Some(&run));
        assert_eq!(sized, spectrum_sized(&entries, Some(&run)));
        assert!(sized.iter().any(|c| c.bytes == 500), "the folder's size counts");
        let run = SizeRun::measured(HashMap::from([("sub".to_string(), 700)]), 2);
        assert!(spectrum_of(&entries, Some(&run)).iter().any(|c| c.bytes == 700));
    }

    #[test]
    fn one_item_is_singular_and_no_access_replaces_the_count() {
        let _guard = testing::lock();
        assert_eq!(items(1), "1 item");
        assert_eq!(items(12), "12 items");
        assert_eq!(drives(1), "1 drive");
        assert_eq!(drives(3), "3 drives");
        let mut tab = Tab::blank(TabId(2), Location::parse("C:\\closed"), None);
        tab.load = crate::explorer::LoadState::NoAccess(crate::explorer::NoAccess::default());
        let s = Summary::of(Some(&tab), 0);
        assert!(s.rights.no_access);
        assert_eq!(counts(&s), "No access");
    }

    #[test]
    fn this_pc_and_no_tab_say_so_and_have_no_work_line() {
        let _guard = testing::lock();
        let tab = Tab::blank(TabId(1), Location::Place(Place::ThisPc), None);
        let s = Summary::of(Some(&tab), 2);
        assert!(s.this_pc);
        assert_eq!(Work::of(&s), Work::Nothing);
        assert!(Summary::of(None, 4).this_pc);
    }

    #[test]
    fn a_disk_folder_says_how_it_was_read_and_shown() {
        let _guard = testing::lock();
        let tab = tab_with(vec![file("C:\\a", "a.txt", 1, 1)]);
        let s = Summary::of(Some(&tab), 0);
        assert_eq!(s.read_ms, Some(1.5));
        assert_eq!(stages(&s)[0].label, "Folder read");
        assert_eq!(stages(&s)[0].detail, "from the drive");
        match Work::of(&s) {
            Work::Disk { lead, shown, title, .. } => {
                assert_eq!(lead, "read in 1.5 ms ·");
                assert_eq!(shown, "shown in 0.0 ms");
                assert!(title.starts_with("Glint read this folder in 1.5 ms;"), "{title}");
            }
            other => panic!("expected a disk line, got {other:?}"),
        }
    }

    #[test]
    fn measured_folders_weigh_what_was_measured_in_the_breakdown() {
        let _guard = testing::lock();
        let tab = tab_with(vec![folder("C:\\a", "sub"), file("C:\\a", "a.txt", 100, 1)]);
        let mut s = Summary::of(Some(&tab), 0);
        assert_eq!(s.sized, None, "never measured");
        let sized = Sized {
            engine: "index".into(),
            total: 1_288_490_188,
            elapsed: 3.0,
        };
        s.sized = Some(sized.clone());
        assert_eq!(sized.words(), "index sized 1.2 GB in 3.0 ms");
        let labels: Vec<_> = stages(&s)
            .iter()
            .map(|stage| (stage.label.to_string(), stage.detail.to_string()))
            .collect();
        assert_eq!(
            labels.last(),
            Some(&("Folder sizes (index)".to_string(), "1.2 GB".to_string())),
            "{labels:?}"
        );
        match Work::of(&s) {
            Work::Disk { sized, title, .. } => {
                assert_eq!(sized.as_deref(), Some("index sized 1.2 GB in 3.0 ms"));
                assert!(
                    title.contains("after the click. The index sized 1.2 GB in 3.0 ms. Click for what's in it."),
                    "{title}"
                );
            }
            other => panic!("expected a disk line, got {other:?}"),
        }
        // Not measured: no stage, no words, and the hover text as it was.
        s.sized = None;
        assert_eq!(stages(&s).len(), 1);
        match Work::of(&s) {
            Work::Disk { sized: None, title, .. } => {
                assert!(title.ends_with("after the click. Click for what's in it."), "{title}");
            }
            other => panic!("expected a disk line, got {other:?}"),
        }
    }

    #[test]
    fn an_index_listing_and_an_archive_name_their_source() {
        let _guard = testing::lock();
        let mut tab = tab_with(vec![file("C:\\a", "a.txt", 1, 1)]);
        if let Some(listing) = tab.listing.as_mut() {
            listing.from_index = true;
        }
        let s = Summary::of(Some(&tab), 0);
        assert_eq!(stages(&s)[0].detail, "from the index");
        assert!(matches!(Work::of(&s), Work::Index { ref lead, .. } if lead == "index · listed in 1.5 ms ·"));

        if let Some(listing) = tab.listing.as_mut() {
            listing.from_index = false;
            listing.archive = Some(glint_model::entries::InArchive {
                path: Location::from_path("C:\\bag.zip"),
                outer: "C:\\bag.zip".into(),
                format: "zip",
                entries: 12,
                cached: false,
                read_ms: 3.0,
            });
        }
        let s = Summary::of(Some(&tab), 0);
        assert_eq!(stages(&s)[0].detail, "zip");
        match Work::of(&s) {
            Work::Archive { lead, title, .. } => {
                assert_eq!(lead, "zip · 12 items read in 1.5 ms ·");
                assert!(title.contains("bag.zip"), "{title}");
                assert!(title.contains("in 3.0 ms, without extracting"), "{title}");
            }
            other => panic!("expected an archive line, got {other:?}"),
        }
    }

    #[test]
    fn search_text_says_what_is_running_and_what_it_found() {
        let _guard = testing::lock();
        let running = FindInfo {
            engine: Some(FindEngine::Index),
            running: true,
            found: 12,
            ..Default::default()
        };
        assert_eq!(search_text(&running, true), "index · searching… 12 found");
        assert_eq!(search_text(&running, false), "index · searching… 12 found");
        let done = FindInfo {
            engine: Some(FindEngine::IndexAndFd),
            fuzzy: true,
            found: 15,
            elapsed: Duration::from_millis(1234),
            limited: true,
            ..Default::default()
        };
        assert_eq!(
            search_text(&done, true),
            "index + fd · fuzzy · 15 found in 1.23 s · stopped at the limit"
        );
        assert_eq!(
            search_text(&done, false),
            "index + fd · fuzzy · 15 found · stopped at the limit"
        );
        let bare = FindInfo {
            found: 0,
            elapsed: Duration::from_millis(4),
            ..Default::default()
        };
        assert_eq!(search_text(&bare, true), "0 found in 4.0 ms");
    }

    #[test]
    fn a_searchs_facts_are_set_apart_by_the_languages_separator() {
        use glint_model::i18n::{Language, speaking};
        let running = FindInfo {
            engine: Some(FindEngine::Index),
            running: true,
            found: 12,
            ..Default::default()
        };
        let done = FindInfo {
            engine: Some(FindEngine::IndexAndFd),
            fuzzy: true,
            found: 15,
            elapsed: Duration::from_millis(1234),
            limited: true,
            ..Default::default()
        };
        // The pseudo-language words the catalog's "{line} · {part}" as "[{line} · {part} ·]".
        let dotted = |parts: Vec<SharedString>| {
            parts
                .into_iter()
                .map(String::from)
                .reduce(|line, part| format!("[{line} · {part} ·]"))
                .unwrap_or_default()
        };
        speaking(Language::Pseudo, || {
            assert_eq!(
                search_text(&running, true),
                dotted(vec!["index".into(), t!("searching… {found} found", found = 12)])
            );
            let found = t!("{found} found in {time}", found = 15, time = format_took(done.elapsed));
            assert_eq!(
                search_text(&done, true),
                dotted(vec![
                    "index + fd".into(),
                    t!("fuzzy"),
                    found,
                    t!("stopped at the limit")
                ])
            );
        });
    }

    #[test]
    fn a_searchs_facts_are_read_from_the_right_in_arabic_after_the_engines_name() {
        use glint_model::i18n::{Language, speaking};
        let running = FindInfo {
            engine: Some(FindEngine::Index),
            running: true,
            found: 48,
            ..Default::default()
        };
        let done = FindInfo {
            running: false,
            elapsed: Duration::from_millis(3),
            ..running.clone()
        };
        for find in [running, done] {
            let said = speaking(Language::Ar, || search_text(&find, true));
            assert!(said.starts_with("\u{200F}index\u{200F} · "), "{said:?}");
        }
    }

    #[test]
    fn how_segment_and_chip_titles_read() {
        let _guard = testing::lock();
        let folders = Category {
            group: FOLDERS,
            count: 3,
            bytes: 0,
            query: "folder:".into(),
        };
        assert_eq!(segment_title(&folders), "Folders: 3 (click to filter)");
        assert_eq!(chip_title(&folders), "Click to filter to folders");
        let other = Category {
            group: TYPE_GROUPS.other,
            count: 2,
            bytes: 2048,
            query: String::new(),
        };
        assert_eq!(segment_title(&other), "Other files: 2 (2.0 KB)");
        // Empty files of no kind: there is no size to say, and no click to promise.
        let empty = Category {
            bytes: 0,
            ..other.clone()
        };
        assert_eq!(segment_title(&empty), "Other files: 2");
        assert_eq!(chip_title(&other), "Other files");
        assert!(chip_active(&folders, " folder: "));
        assert!(!chip_active(&other, ""));
    }

    #[test]
    fn a_chip_title_is_a_whole_sentence_of_the_catalogs() {
        use glint_model::i18n::{Language, speaking};
        let _guard = testing::lock();
        let images = Category {
            group: TYPE_GROUPS.images,
            count: 2,
            bytes: 10,
            query: group_filter(&TYPE_GROUPS.images),
        };
        assert_eq!(chip_title(&images), "Click to filter to images");
        // The pseudo-language brackets each catalog text, so a name put into a sentence shows as nested brackets, or in
        // English.
        let pseudo = speaking(Language::Pseudo, || chip_title(&images));
        assert_eq!(pseudo.matches('[').count(), 1, "{pseudo}");
        assert!(!pseudo.contains("images"), "{pseudo}");
    }

    fn burst(found: usize, pending: bool, elapsed_ms: f64) -> Thumbs {
        Thumbs {
            found,
            pending,
            elapsed_ms,
            cache: 0,
            made: 0,
            made_ms: 0.0,
            memory: 0,
        }
    }

    #[test]
    fn thumbnail_words_count_the_burst_and_say_while_it_is_still_coming() {
        let _guard = testing::lock();
        assert_eq!(thumbs_line(&burst(12, false, 3.2)), "12 thumbnails in 3.2 ms");
        assert_eq!(thumbs_line(&burst(1, false, 3.2)), "1 thumbnail in 3.2 ms");
        assert_eq!(thumbs_line(&burst(5, true, 3.2)), "5 thumbnails…");
        assert_eq!(thumbs_line(&burst(1, true, 3.2)), "1 thumbnail…");
    }

    #[test]
    fn the_thumbnails_title_gives_the_rate_and_where_they_came_from() {
        use glint_model::i18n::{Language, speaking};
        let _guard = testing::lock();
        // 12 in 3 s is four a second; two made from their files took 40 ms, so 20 ms each.
        let done = Thumbs {
            found: 12,
            pending: false,
            elapsed_ms: 3000.0,
            cache: 10,
            made: 2,
            made_ms: 40.0,
            memory: 0,
        };
        let title = thumbs_title(&done);
        assert!(
            title.starts_with("Thumbnails of the items on screen, 3.00 s from the first request"),
            "{title}"
        );
        assert!(title.contains("(4 a second)"), "{title}");
        assert!(title.contains("10 from Windows' thumbnail cache"), "{title}");
        assert!(title.contains("2 made from their files (20"), "{title}");
        assert!(
            !title.contains("from memory"),
            "no memory origin, nothing said: {title}"
        );
        // Without any time passed there is no rate to say.
        let instant = Thumbs {
            elapsed_ms: 0.0,
            ..done
        };
        assert!(!thumbs_title(&instant).contains("a second"));
        // Each is one sentence for the translators, with no space or part glued on in the code.
        let (with_rate, without) = speaking(Language::Pseudo, || {
            let from = i18n::list(&[
                t!("{count} from Windows' thumbnail cache", count = 10).to_string(),
                t!(
                    "{count} made from their files ({each} each)",
                    count = 2,
                    each = format_duration(20.0)
                )
                .to_string(),
            ]);
            (
                t!(
                    "Thumbnails of the items on screen, {time} from the first request to the last ({rate} a second): {from}.",
                    time = format_duration(3000.0),
                    rate = 4,
                    from = &from
                ),
                t!(
                    "Thumbnails of the items on screen, {time} from the first request to the last: {from}.",
                    time = format_duration(0.0),
                    from = &from
                ),
            )
        });
        assert_eq!(speaking(Language::Pseudo, || thumbs_title(&done)), with_rate);
        assert_eq!(speaking(Language::Pseudo, || thumbs_title(&instant)), without);
    }

    #[test]
    fn the_thumbnails_stage_waits_until_they_are_all_in() {
        let _guard = testing::lock();
        let mut done = burst(12, false, 3.2);
        done.cache = 10;
        let stage = thumbs_stage(&done).expect("done thumbnails have a stage");
        assert_eq!(stage.label, "Thumbnails (12)");
        assert_eq!(stage.detail, "10 cached");
        assert_eq!(stage.ms, 3.2);
        assert!(thumbs_stage(&burst(12, true, 3.2)).is_none());
        // A count is said in the user's digit grouping.
        done.cache = 1204;
        let stage = thumbs_stage(&done).expect("done thumbnails have a stage");
        assert_eq!(stage.detail, "1,204 cached");
    }

    /// Each count is said in the forms the interface's language has for it, such as Arabic's for two.
    #[test]
    fn counts_take_the_forms_of_the_interfaces_language() {
        use glint_model::i18n::{Language, speaking};
        let _guard = testing::lock();
        let mut tab = tab_with(vec![
            file("C:\\a", "a.txt", 100, 1),
            file("C:\\a", "b.txt", 200, 1),
            hidden("C:\\a", ".one"),
            hidden("C:\\a", ".two"),
        ]);
        select(&mut tab, &["C:\\a\\a.txt", "C:\\a\\b.txt"]);
        let s = Summary::of(Some(&tab), 0);
        let (said, thumbs, two_hidden, two_selected, two_thumbnails) = speaking(Language::Ar, || {
            (
                counts(&s).to_string(),
                thumbs_line(&burst(2, false, 3.2)).to_string(),
                plural(2, "hidden item"),
                plural(2, "selected item"),
                plural(2, "thumbnail"),
            )
        });
        assert!(said.contains(&two_hidden) && said.contains(&two_selected), "{said}");
        assert!(thumbs.contains(&two_thumbnails), "{thumbs}");
    }
}
