//! Tags for files and folders: the dots a row shows, and the "Edit tags…" dialog.
//!
//! - [`COLOR_TAGS`], [`tag_color`]: the color tags, and a tag's color.
//! - [`tag_dots`]: an element for the file list to put in a row.
//! - [`Tags::recent`]: the tags used lately (see the note on [`Tags`]).
//! - [`set_tags`]: tags the items, words a failure, tells [`TagsChanged`].
//! - [`open`] and [`TagsDialog`]: "Edit tags…".
//!
//! Where core is called: [`Backend`] has the calls (`tags_read`, `tags_set`, and for marks `marks_read`, `marks_set`)
//! so tests inject a fake.
//!
//! **How it is wired.** The menus emit `MenuEvent::EditTags { paths }`: call
//! `dialogs::tags::open(window, cx, paths)`. Whoever draws tag dots in the file list reads the tags itself
//! (`glint_core::tags::tags_read`, a batch of the rows on screen) and subscribes to the [`TagsChanged`] event of
//! [`hub`] to read the changed paths again.

use crate::explorer::{self, Tab, UndoAction, UndoId};
use crate::kit::prelude::*;
use crate::{core_bridge, t, theme};
use glint_model::format::plural;
use glint_model::marks::{Change, Home, Marks, Outcome};
use glint_model::paths::base_name;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// The color tags, in the order the dialog offers them, with their colors (Tailwind's 500s). These are the colors of
/// the tags themselves, the same in both themes, so they aren't tokens.
pub const COLOR_TAGS: [(&str, u32); 7] = [
    ("Red", 0x00ef_4444),
    ("Orange", 0x00f9_7316),
    ("Yellow", 0x00ea_b308),
    ("Green", 0x0022_c55e),
    ("Blue", 0x003b_82f6),
    ("Purple", 0x00a8_55f7),
    ("Gray", 0x009c_a3af),
];

/// The colors other tags get, picked by a hash of the name.
const OTHER_COLORS: [u32; 8] = [
    0x000e_a5e9,
    0x0014_b8a6,
    0x00ec_4899,
    0x0084_cc16,
    0x00f5_9e0b,
    0x0063_66f1,
    0x0010_b981,
    0x00e1_1d48,
];

/// The most dots a row shows.
const MOST_DOTS: usize = 5;
/// The most tags the dialog offers as chips.
const MOST_OFFERED: usize = 16;

/// A tag's color: a color tag's own, any other's from its name.
pub fn tag_color(tag: &str) -> Hsla {
    let lower = tag.to_lowercase();
    if let Some((_, hex)) = COLOR_TAGS.iter().find(|(name, _)| name.to_lowercase() == lower) {
        return gpui_kit::rgb(*hex).into();
    }
    // JS: `hash = (hash * 31 + ch.charCodeAt(0)) | 0` over the code points. charCodeAt(0) is the first UTF-16
    // unit (the high surrogate for a character outside the BMP), and `| 0` wraps at 32 bits.
    let mut hash: i32 = 0;
    for ch in lower.chars() {
        let mut units = [0u16; 2];
        let unit = ch.encode_utf16(&mut units)[0];
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    let ix = usize::try_from(i64::from(hash).unsigned_abs() % OTHER_COLORS.len() as u64).unwrap_or(0);
    gpui_kit::rgb(OTHER_COLORS[ix]).into()
}

/// What stands between two tags as they are typed: a comma, as any keyboard types it. A Chinese keyboard's is `，`
/// (and `、` lists things), an Arabic one's `،`; someone typing in their own language shouldn't have to switch to
/// English for it.
pub fn is_comma(ch: char) -> bool {
    matches!(ch, ',' | '，' | '、' | '،')
}

/// The tags in `text` as typed: commas between them ([`is_comma`]), spaces trimmed, empty ones dropped.
pub fn parse_typed(text: &str) -> Vec<String> {
    text.split(is_comma)
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}

/// Whether `tags` has `tag`, in any case.
fn has_tag(tags: &[String], tag: &str) -> bool {
    let lower = tag.to_lowercase();
    tags.iter().any(|t| t.to_lowercase() == lower)
}

/// `tags` with `tag` added, or taken off if it is there (the chips' toggle).
pub fn toggled(tags: &[String], tag: &str) -> Vec<String> {
    if has_tag(tags, tag) {
        let lower = tag.to_lowercase();
        tags.iter().filter(|t| t.to_lowercase() != lower).cloned().collect()
    } else {
        let mut out = tags.to_vec();
        out.push(tag.to_string());
        out
    }
}

/// The tags every one of `lists` has (the first list's, in its order and spelling): what "Edit tags…" starts from.
pub fn shared_tags(lists: &[Vec<String>]) -> Vec<String> {
    let Some((first, rest)) = lists.split_first() else {
        return Vec::new();
    };
    first
        .iter()
        .filter(|tag| rest.iter().all(|list| has_tag(list, tag)))
        .cloned()
        .collect()
}

/// The tags the dialog offers: those used lately that are not a label's name (colors are labels now, 5.6: the
/// labels have their own place in the dialog), `MOST_OFFERED` at most.
pub fn offered(recent: &[String], labels: &[glint_model::marks::Label]) -> Vec<String> {
    recent
        .iter()
        .filter(|t| glint_model::marks::label_of(labels, t).is_none())
        .take(MOST_OFFERED)
        .cloned()
        .collect()
}

// ---- The dots a row shows -----------------------------------------------------------------------------

/// A row's tags as small colored dots: up to five, named for a screen reader and in a tooltip. `None` for no tags. `id`
/// must be unique among the elements of the window (a row's index, say).
pub fn tag_dots(id: impl Into<ElementId>, tags: &[String], cx: &App) -> Option<impl IntoElement> {
    if tags.is_empty() {
        return None;
    }
    let t = theme::tokens(cx);
    let text: SharedString = t!("Tags: {tags}", tags = tags.join(", "));
    let tip = text.clone();
    Some(
        row()
            .id(id)
            .role(Role::Group)
            .aria_label(text)
            .test_support()
            .flex_none()
            .gap(space(0.5))
            .tooltip(move |window, cx| crate::kit::tooltip(tip.clone(), window, cx))
            .children(tags.iter().take(MOST_DOTS).map(|tag| {
                div()
                    .size(space(2.))
                    .rounded_full()
                    .bg(tag_color(tag))
                    .border_1()
                    .border_color(t.background)
            })),
    )
}

// ---- Core, behind a trait ---------------------------------------------------------------------------------

/// A boxed core call.
pub type Fut<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

/// The calls into glint-core's tags.rs and marks. The app uses [`CoreBackend`]; tests a fake.
pub trait Backend: Send + Sync {
    /// Each path's tags, in order (`tags_read`).
    fn read(&self, paths: Vec<String>) -> Fut<Vec<Vec<String>>>;
    /// Adds `add` and takes `remove` off every path; the paths that couldn't be tagged, each with why (`tags_set`).
    fn set(&self, paths: Vec<String>, add: Vec<String>, remove: Vec<String>) -> Fut<Vec<(String, String)>>;
    /// Each path's marks, in order (`marks_read`). A backend that only knows tags answers each path's tags as
    /// marks.
    fn read_marks(&self, paths: Vec<String>) -> Fut<Vec<Marks>> {
        let call = self.read(paths);
        Box::pin(async move {
            let lists = call.await?;
            Ok(lists
                .into_iter()
                .map(|tags| Marks {
                    tags,
                    ..Marks::default()
                })
                .collect())
        })
    }
    /// Changes every path's marks: each one's before and after (`marks_set`). A backend that only knows tags
    /// does a tags change through `set` and answers outcomes with nothing before and nothing after, so there is
    /// nothing to undo; any other change it does not do.
    fn set_marks(&self, paths: Vec<String>, change: Change) -> Fut<Vec<Outcome>> {
        let Change::Tags { add, remove } = change else {
            return Box::pin(async { Ok(Vec::new()) });
        };
        let call = self.set(paths.clone(), add, remove);
        Box::pin(async move {
            let failed = call.await?;
            Ok(paths
                .into_iter()
                .map(|path| {
                    let after = match failed.iter().find(|(bad, _)| *bad == path) {
                        Some((_, why)) => Err(why.clone()),
                        None => Ok((Marks::default(), Home::Stream)),
                    };
                    Outcome {
                        path,
                        before: Marks::default(),
                        after,
                    }
                })
                .collect())
        })
    }
    /// The marked items right inside `folder`, from the index's memory (`marks::marks_in`): None where it can't
    /// say (not covered, no service, a service older than marks), and so for a backend that has no index.
    fn marks_in(&self, folder: String) -> Fut<Option<Vec<glint_core::marks::MarkedIn>>> {
        let _ = folder;
        Box::pin(async { Ok(None) })
    }
}

/// glint-core's tags.
pub struct CoreBackend;

impl Backend for CoreBackend {
    fn read(&self, paths: Vec<String>) -> Fut<Vec<Vec<String>>> {
        Box::pin(async { glint_core::tags::tags_read(paths).await.map_err(|e| e.to_string()) })
    }

    fn set(&self, paths: Vec<String>, add: Vec<String>, remove: Vec<String>) -> Fut<Vec<(String, String)>> {
        Box::pin(async {
            glint_core::tags::tags_set(paths, add, remove)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn read_marks(&self, paths: Vec<String>) -> Fut<Vec<Marks>> {
        Box::pin(async { glint_core::marks::marks_read(paths).await.map_err(|e| e.to_string()) })
    }

    fn set_marks(&self, paths: Vec<String>, change: Change) -> Fut<Vec<Outcome>> {
        Box::pin(async {
            glint_core::marks::marks_set(paths, change)
                .await
                .map_err(|e| e.to_string())
        })
    }

    fn marks_in(&self, folder: String) -> Fut<Option<Vec<glint_core::marks::MarkedIn>>> {
        Box::pin(async { glint_core::marks::marks_in(folder).await.map_err(|e| e.to_string()) })
    }
}

// ---- What the app shares: recent tags and "tags changed" ---------------------------------------------------

/// Said by [`hub`] after marks (tags, a label, a comment) were changed on `paths` (or tried): whoever shows marks
/// reads them again. Said every time, whatever got written still shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagsChanged {
    /// The paths `set_tags` or `set_marks` was asked to change.
    pub paths: Vec<String>,
}

/// The tags shared by the dialog, the menus and the file list: the call into core, the tags used lately and the
/// event that says tags changed.
///
/// The recent tags are kept in the saved state (`AppState.recent_tags`), so they outlive the session.
pub struct Tags {
    backend: Arc<dyn Backend>,
    recent: Vec<String>,
}

impl EventEmitter<TagsChanged> for Tags {}

impl Tags {
    /// A model calling `backend`, with no recent tags.
    #[cfg(test)]
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        Self::with_recent(backend, Vec::new())
    }

    /// A model calling `backend`, starting from the recent tags kept last time (at most `KEPT_RECENT_TAGS`).
    pub fn with_recent(backend: Arc<dyn Backend>, mut recent: Vec<String>) -> Self {
        recent.truncate(crate::persistence::KEPT_RECENT_TAGS);
        Self { backend, recent }
    }

    /// The calls into core's tags, for whoever reads tags for the rows (`components::row_facts`).
    pub fn backend(&self) -> Arc<dyn Backend> {
        self.backend.clone()
    }

    /// The tags used lately, most recent first.
    pub fn recent(&self) -> &[String] {
        &self.recent
    }

    /// Puts `added` at the front of the recent tags (each once, any case), keeping `KEPT_RECENT_TAGS`.
    fn remember(&mut self, added: &[String]) {
        let mut recent: Vec<String> = Vec::new();
        for tag in added.iter().chain(self.recent.iter()) {
            if !has_tag(&recent, tag) {
                recent.push(tag.clone());
            }
        }
        recent.truncate(crate::persistence::KEPT_RECENT_TAGS);
        self.recent = recent;
    }
}

struct SharedTags(Entity<Tags>);

impl Global for SharedTags {}

/// Makes the shared model with `backend` (the app passes [`CoreBackend`]; tests a fake). [`hub`] makes one on
/// core's tags if this was never called.
pub fn init_with(cx: &mut App, backend: Arc<dyn Backend>) {
    let recent = crate::persistence::recent_tags(cx);
    let tags = cx.new(|_| Tags::with_recent(backend, recent));
    cx.set_global(SharedTags(tags));
}

/// The shared model.
pub fn hub(cx: &mut App) -> Entity<Tags> {
    if let Some(shared) = cx.try_global::<SharedTags>() {
        return shared.0.clone();
    }
    init_with(cx, Arc::new(CoreBackend));
    cx.global::<SharedTags>().0.clone()
}

/// Adds `add` to and takes `remove` off the tags of `paths`: [`set_marks`] with a tags change, so a backend that knows
/// marks gives it an Undo step too.
pub fn set_tags(window: &mut Window, cx: &mut App, paths: Vec<String>, add: Vec<String>, remove: Vec<String>) {
    set_marks(window, cx, paths, Change::Tags { add, remove });
}

/// The notification that offers Undo for a change of marks, keyed by its step.
struct MarksToast;

/// How long the Undo offer stays: 8 s.
const UNDO_FOR: std::time::Duration = std::time::Duration::from_secs(8);

/// What a change of marks is called in "Undid the {label}" and in the notice that offers Undo, for `n` items.
fn change_words(change: &Change, n: usize) -> (String, SharedString) {
    let what = plural(n, "item");
    match change {
        Change::Label(_) => (
            t!("label of {what}", what = what.clone()).to_string(),
            t!("Changed the label of {what}", what = what),
        ),
        Change::Tags { .. } => (
            t!("tags of {what}", what = what.clone()).to_string(),
            t!("Changed the tags of {what}", what = what),
        ),
        Change::Comment(_) => (
            t!("comment of {what}", what = what.clone()).to_string(),
            t!("Changed the comment of {what}", what = what),
        ),
        Change::Put(_) | Change::Paste(_) | Change::Clear => (
            t!("marks of {what}", what = what.clone()).to_string(),
            t!("Changed the marks of {what}", what = what),
        ),
    }
}

/// Says what changed, with an Undo button that takes the step back as Ctrl+Z would.
fn offer_undo(said: SharedString, step: UndoId, window: &mut Window, cx: &mut App) {
    let key = glint_model::num::usize_from_u64(step.0);
    let note = Notification::success(said)
        .id1::<MarksToast>(key)
        .action(move |_, _, _| {
            Button::new("marks-undo-toast")
                .label(t!("Undo"))
                .on_click(move |_, window, cx| {
                    window.remove_notification1::<MarksToast>(key, cx);
                    if let Some(explorer) = explorer::try_explorer(cx) {
                        explorer.update(cx, |explorer, cx| explorer.undo(Some(step), cx).detach());
                    }
                })
        });
    window.push_notification(note, cx);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(UNDO_FOR).await;
        let _ = handle.update(cx, |_, window, cx| window.remove_notification1::<MarksToast>(key, cx));
    })
    .detach();
}

/// What a failed change says: a title and the first reason, or nothing when nothing failed. `tags`: it was a change
/// of tags, which has its own words.
fn failure_words(tags: bool, result: &Result<Vec<Outcome>, String>) -> Option<(SharedString, String)> {
    let outcomes = match result {
        Ok(outcomes) => outcomes,
        Err(reason) => {
            let title = if tags {
                t!("Couldn't change the tags")
            } else {
                t!("Couldn't change the marks")
            };
            return Some((title, reason.clone()));
        }
    };
    let failed: Vec<(&str, &str)> = outcomes
        .iter()
        .filter_map(|o| o.after.as_ref().err().map(|why| (o.path.as_str(), why.as_str())))
        .collect();
    let (first_path, why) = *failed.first()?;
    let title = match (tags, failed.len() == 1) {
        (true, true) => t!("Couldn't tag “{name}”", name = base_name(first_path)),
        (true, false) => t!("Couldn't tag {n}", n = plural(failed.len(), "item")),
        (false, true) => t!("Couldn't mark “{name}”", name = base_name(first_path)),
        (false, false) => t!("Couldn't mark {n}", n = plural(failed.len(), "item")),
    };
    Some((title, why.to_string()))
}

/// Changes the marks of `paths`, on core's runtime. What changed is remembered as one Undo
/// step, with a notice that offers it; what couldn't be changed is said in one notification; the tags added are
/// remembered as recent; and [`TagsChanged`] is emitted every time (it means any mark, and whatever got written
/// still shows).
pub fn set_marks(window: &mut Window, cx: &mut App, paths: Vec<String>, change: Change) {
    let tags = hub(cx);
    let backend = tags.read(cx).backend.clone();
    let call = backend.set_marks(paths.clone(), change.clone());
    window
        .spawn(cx, async move |cx| {
            let result = core_bridge::run(call).await.and_then(|inner| inner);
            cx.update(|window, cx| {
                let tags_change = matches!(change, Change::Tags { .. });
                let outcomes = match &result {
                    Ok(outcomes) => outcomes.as_slice(),
                    Err(_) => &[],
                };
                // Undo: what changed goes back as it was, in one step.
                let items: Vec<(String, Marks)> = outcomes
                    .iter()
                    .filter_map(|o| match &o.after {
                        Ok((marks, _)) if *marks != o.before => Some((o.path.clone(), o.before.clone())),
                        _ => None,
                    })
                    .collect();
                if !items.is_empty() {
                    let (label, said) = change_words(&change, items.len());
                    let step = explorer::try_explorer(cx)
                        .map(|e| e.update(cx, |e, cx| e.remember_undo(label, UndoAction::Marks(items), cx)));
                    if let Some(step) = step {
                        offer_undo(said, step, window, cx);
                    }
                }
                let added = match (&change, &result) {
                    (Change::Tags { add, .. }, Ok(_)) if !add.is_empty() => add.clone(),
                    _ => Vec::new(),
                };
                tags.update(cx, |tags, cx| {
                    if !added.is_empty() {
                        tags.remember(&added);
                    }
                    cx.emit(TagsChanged { paths });
                });
                if !added.is_empty() {
                    let recent = tags.read(cx).recent().to_vec();
                    crate::persistence::set_recent_tags(cx, recent);
                }
                // A failure is words.
                if let Some((title, why)) = failure_words(tags_change, &result) {
                    window.push_notification(Notification::error(why).title(title), cx);
                }
            })
            .ok();
        })
        .detach();
}

// ---- The dialog's model -----------------------------------------------------------------------------------

/// Where reading the items' tags stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Reading them.
    Loading,
    /// Read: `shared` holds what every item has.
    Ready,
    /// Couldn't read them, with why. Saving still adds tags; it just can't take any off.
    Failed(SharedString),
}

/// Every tag in use, each with how many items have it (core's `marks_all`).
pub type Known = Vec<(String, u64)>;

/// Where the known tags come from: a boxed async fn, so tests inject one.
pub type Source = Box<dyn Fn() -> Fut<Known> + Send + Sync>;

actions!(tags_dialog, [TakeSuggestion]);

/// Marks that the dialog's keys are bound in this app.
struct SuggestKeysBound;

impl Global for SuggestKeysBound {}

/// Binds Tab in the dialog's box to taking a suggestion, once per app (the box's own, deeper binding is outranked).
fn bind_suggest_keys(cx: &mut App) {
    if cx.has_global::<SuggestKeysBound>() {
        return;
    }
    cx.set_global(SuggestKeysBound);
    cx.bind_keys([KeyBinding::new("tab", TakeSuggestion, Some("TagsDialog > Input"))]);
}

/// The most tags suggested under the box.
const MOST_SUGGESTED: usize = 8;
/// The most rows of the tab whose marks say which tags are used in this folder.
const MOST_ROWS_LOOKED_AT: usize = 2000;

/// The app's source: every tag in use on this PC, from the index and the ledger.
pub fn core_source() -> Source {
    Box::new(|| {
        Box::pin(async {
            let counts = glint_core::marks::marks_all().await.map_err(|e| e.to_string())?;
            Ok(counts.tags)
        })
    })
}

/// The tags used by the rows of the tab the keyboard is in (lower case), from what `RowFacts` holds: nothing is read.
fn tags_here(cx: &App) -> std::collections::HashSet<String> {
    let rows = explorer::try_explorer(cx).zip(crate::components::row_facts::try_shared(cx));
    let Some((explorer, facts)) = rows else {
        return std::collections::HashSet::default();
    };
    let explorer = explorer.read(cx);
    let paths = explorer
        .active_tab()
        .map(Tab::entries)
        .unwrap_or_default()
        .iter()
        .take(MOST_ROWS_LOOKED_AT)
        .map(|entry| entry.path.as_str());
    facts
        .read(cx)
        .marks_among(paths)
        .values()
        .flat_map(|marks| marks.tags.iter().map(|tag| tag.to_lowercase()))
        .collect()
}

/// The text before the tag being typed (its tags), and the tag being typed: what follows the last comma.
fn split_typing(text: &str) -> (Vec<String>, &str) {
    match text.rsplit_once(is_comma) {
        Some((done, typing)) => (parse_typed(done), typing.trim()),
        None => (Vec::new(), text.trim()),
    }
}

/// The tags to suggest for the tag being typed in `text`: those that start with it, then those that contain it
/// (any case); within each, those `here` (lower case) first, then the most used first. Tags in `have` (what the items
/// have) and tags already typed are left out; at most [`MOST_SUGGESTED`]. Nothing typed, nothing suggested.
pub fn suggestions(
    text: &str,
    known: &[(String, u64)],
    here: &std::collections::HashSet<String>,
    have: &[String],
) -> Vec<String> {
    let (done, typing) = split_typing(text);
    let needle = typing.to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, bool, std::cmp::Reverse<u64>, &String)> = known
        .iter()
        .filter_map(|(tag, count)| {
            let lower = tag.to_lowercase();
            let tier = if lower.starts_with(&needle) {
                0
            } else if lower.contains(&needle) {
                1
            } else {
                return None;
            };
            if has_tag(have, tag) || has_tag(&done, tag) {
                return None;
            }
            Some((tier, !here.contains(&lower), std::cmp::Reverse(*count), tag))
        })
        .collect();
    // Stable: tags that tie (the recent ones, all with no count) keep their order.
    hits.sort_by_key(|a| (a.0, a.1, a.2));
    hits.into_iter().take(MOST_SUGGESTED).map(|hit| hit.3.clone()).collect()
}

/// `text` with the tag being typed replaced by `tag` and a comma.
fn with_chosen(text: &str, tag: &str) -> String {
    let (mut done, _) = split_typing(text);
    done.push(tag.to_string());
    format!("{}, ", done.join(", "))
}

/// The tags of the items being edited, read from the files.
pub struct TagsEdit {
    paths: Vec<String>,
    shared: Vec<String>,
    /// Every tag any of the items has.
    have: Vec<String>,
    state: State,
    /// The tags in use and their counts, once the source answered something; until then (or when it fails or
    /// has nothing) the recent tags stand in.
    known: Option<Known>,
    /// The tags the rows of this folder use (lower case).
    here: std::collections::HashSet<String>,
}

impl TagsEdit {
    /// Reads the tags of `paths` through `backend`, on core's runtime. It suggests the recent tags.
    #[cfg(test)]
    pub fn new(paths: Vec<String>, backend: &dyn Backend, cx: &mut Context<Self>) -> Self {
        Self::start(paths, backend, None, std::collections::HashSet::default(), cx)
    }

    /// [`new`], asking `source` once for the tags in use; `here` are the ones this folder uses (lower case).
    pub fn with_source(
        paths: Vec<String>,
        backend: &dyn Backend,
        source: Source,
        here: std::collections::HashSet<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::start(paths, backend, Some(source), here, cx)
    }

    fn start(
        paths: Vec<String>,
        backend: &dyn Backend,
        source: Option<Source>,
        here: std::collections::HashSet<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let read = backend.read(paths.clone());
        cx.spawn(async move |this, cx| {
            let result = core_bridge::run(read).await.and_then(|inner| inner);
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(lists) => {
                        this.shared = shared_tags(&lists);
                        for tag in lists.iter().flatten() {
                            if !has_tag(&this.have, tag) {
                                this.have.push(tag.clone());
                            }
                        }
                        this.state = State::Ready;
                    }
                    Err(reason) => this.state = State::Failed(reason.into()),
                }
                cx.notify();
            });
        })
        .detach();
        if let Some(source) = source {
            let ask = source();
            cx.spawn(async move |this, cx| {
                let known = core_bridge::run(ask).await.and_then(|inner| inner);
                let _ = this.update(cx, |this, cx| {
                    this.known = known.ok().filter(|known| !known.is_empty());
                    cx.notify();
                });
            })
            .detach();
        }
        Self {
            paths,
            shared: Vec::new(),
            have: Vec::new(),
            state: State::Loading,
            known: None,
            here,
        }
    }

    /// The items being edited.
    pub fn paths(&self) -> &[String] {
        &self.paths
    }

    /// The tags every item has (empty until read).
    pub fn shared(&self) -> &[String] {
        &self.shared
    }

    /// Where reading stands.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// The tags to suggest for what is typed in the box: from what is in memory, nothing is asked. `recent` stand
    /// in while the tags in use are not known.
    pub fn suggest(&self, text: &str, recent: &[String]) -> Vec<String> {
        if let Some(known) = &self.known {
            suggestions(text, known, &self.here, &self.have)
        } else {
            let known: Known = recent.iter().map(|tag| (tag.clone(), 0)).collect();
            suggestions(text, &known, &self.here, &self.have)
        }
    }
}

// ---- The dialog -------------------------------------------------------------------------------------------

/// "Edit tags…": the tags the items share, as text to change (commas between them), with the color tags and
/// the ones used lately a click away. What is taken off comes off every item; what is added goes on all.
pub struct TagsDialog {
    model: Entity<TagsEdit>,
    tags: Entity<Tags>,
    input: Entity<InputState>,
    /// The box was filled from the files once; after that the person's typing is theirs.
    filled: bool,
    /// The suggestion the arrows are on, if they moved at all.
    picked: Option<usize>,
    _subscriptions: Vec<Subscription>,
}

impl TagsDialog {
    /// A dialog for the items `model` reads.
    pub fn new(model: Entity<TagsEdit>, tags: Entity<Tags>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_suggest_keys(cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Work, Taxes 2026, Red")));
        let on_input = cx.subscribe_in(&input, window, |this, _, event: &InputEvent, window, cx| match event {
            // Enter on a suggestion the arrows chose takes it; otherwise it saves.
            InputEvent::PressEnter { .. } => match this.picked_tag(cx) {
                Some(tag) => this.choose(&tag, window, cx),
                None => this.save(window, cx),
            },
            InputEvent::Change => {
                this.picked = None;
                cx.notify();
            }
            _ => {}
        });
        let on_model = cx.observe_in(&model, window, |this, _, window, cx| {
            this.fill(window, cx);
            cx.notify();
        });
        let on_tags = cx.observe(&tags, |_, _, cx| cx.notify());
        let mut this = Self {
            model,
            tags,
            input,
            filled: false,
            picked: None,
            _subscriptions: vec![on_input, on_model, on_tags],
        };
        this.fill(window, cx);
        this
    }

    /// Puts the shared tags in the box once they are read, unless the person has typed already.
    fn fill(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.filled || *self.model.read(cx).state() == State::Loading {
            return;
        }
        self.filled = true;
        let shared = self.model.read(cx).shared().join(", ");
        if !shared.is_empty() && self.input.read(cx).value().is_empty() {
            self.input.update(cx, |input, cx| input.set_value(shared, window, cx));
        }
    }

    /// The box's focus handle, so [`open`] can start typing at once.
    pub fn input(&self) -> &Entity<InputState> {
        &self.input
    }

    fn typed(&self, cx: &App) -> Vec<String> {
        parse_typed(&self.input.read(cx).value())
    }

    /// Saves: what is typed is added to every item, what the items shared and is no longer typed comes off.
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        if *model.state() == State::Loading {
            return;
        }
        let typed = self.typed(cx);
        let removed: Vec<String> = model
            .shared()
            .iter()
            .filter(|tag| !has_tag(&typed, tag))
            .cloned()
            .collect();
        let paths = model.paths().to_vec();
        window.close_dialog(cx);
        set_tags(window, cx, paths, typed, removed);
    }

    /// What is suggested for the tag being typed (worked out from what is in memory).
    fn suggestions(&self, cx: &App) -> Vec<String> {
        let text = self.input.read(cx).value();
        self.model.read(cx).suggest(&text, self.tags.read(cx).recent())
    }

    /// The suggestion the arrows are on.
    fn picked_tag(&self, cx: &App) -> Option<String> {
        self.suggestions(cx).get(self.picked?).cloned()
    }

    /// Puts `tag` in the box in place of the tag being typed, with a comma, and keeps the focus there.
    fn choose(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = with_chosen(&self.input.read(cx).value(), tag);
        self.picked = None;
        self.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.focus(window, cx);
        });
        cx.notify();
    }

    /// Tab takes a suggestion (the one the arrows are on, else the first); with none, Tab is the box's own.
    fn take(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.suggestions(cx);
        match list.get(self.picked.unwrap_or(0).min(list.len().saturating_sub(1))) {
            Some(tag) => self.choose(tag, window, cx),
            None => cx.propagate(),
        }
    }

    /// The arrows walk the suggestions.
    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        let suggested = self.suggestions(cx);
        let last = suggested.len().saturating_sub(1);
        let key = event.keystroke.key.as_str();
        match key {
            "down" | "up" if !suggested.is_empty() => {
                self.picked = Some(match (key, self.picked) {
                    ("down", Some(ix)) => (ix + 1).min(last),
                    ("down", None) => 0,
                    (_, Some(ix)) => ix.saturating_sub(1),
                    (_, None) => last,
                });
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn toggle(&mut self, tag: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = toggled(&self.typed(cx), tag).join(", ");
        self.input.update(cx, |input, cx| input.set_value(text, window, cx));
    }
}

impl TagsDialog {
    /// The tags the arrows and Tab pick from.
    fn suggestion_row(
        suggested: Vec<String>,
        picked: Option<usize>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        row_start()
            .id("tags-suggestions")
            .role(Role::Group)
            .aria_label(t!("Suggested tags"))
            .test_support()
            .flex_wrap()
            .gap(space(1.))
            .children(suggested.into_iter().enumerate().map(|(ix, tag)| {
                let label = SharedString::from(tag.clone());
                Button::new(("tags-suggestion", ix))
                    .ghost()
                    .compact()
                    .role(Role::Button)
                    .toggled(picked == Some(ix))
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(move |this, _, window, cx| this.choose(&tag, window, cx)))
                    .child(
                        align_row(1.5)
                            .text_size(theme::size::XS)
                            .child(div().size(space(2.)).rounded_full().bg(tag_color(&label)))
                            .child(isolate(label)),
                    )
            }))
    }

    /// The tags used lately, each a toggle for adding or taking off that tag.
    fn chip_row(
        chips: Vec<String>,
        typed: &[String],
        t: &theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        row_start()
            .id("tags-chips")
            .role(Role::Group)
            .aria_label(t!("Tags to add or take off"))
            .test_support()
            .flex_wrap()
            .gap(space(1.5))
            .children(chips.into_iter().enumerate().map(|(ix, tag)| {
                let on = has_tag(typed, &tag);
                let label = SharedString::from(tag.clone());
                Button::new(("tags-chip", ix))
                    .custom(
                        ButtonCustomVariant::new(cx)
                            .color(if on {
                                t.primary.opacity(0.1)
                            } else {
                                t.background.opacity(0.)
                            })
                            .foreground(t.foreground)
                            .hover(t.accent)
                            .active(t.accent),
                    )
                    .compact()
                    .rounded_full()
                    .border_1()
                    .border_color(if on { t.primary } else { t.border })
                    .role(Role::Button)
                    .toggled(on)
                    .accessibility_label(label.clone())
                    .on_click(cx.listener(move |this, _, window, cx| this.toggle(&tag, window, cx)))
                    .child(
                        align_row(1.5)
                            .text_size(theme::size::XS)
                            .child(div().size(space(2.)).rounded_full().bg(tag_color(&label)))
                            .child(isolate(label)),
                    )
            }))
    }

    /// Cancel and Save.
    fn buttons(loading: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        row_start()
            .justify_end()
            .gap(space(2.))
            .child(
                Button::new("tags-cancel")
                    .ghost()
                    .label(t!("Cancel"))
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("tags-save")
                    .primary()
                    .label(t!("Save"))
                    .disabled(loading)
                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
            )
    }
}

impl Render for TagsDialog {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let typed = self.typed(cx);
        let state = self.model.read(cx).state().clone();
        let chips = offered(self.tags.read(cx).recent(), &crate::state::settings(cx).labels);
        let suggested = self.suggestions(cx);
        let picked = self.picked;
        super::main_action(cx, state != State::Loading, TagsDialog::save);

        col()
            .id("tags-dialog")
            .key_context("TagsDialog")
            .on_action(cx.listener(|this, _: &TakeSuggestion, window, cx| this.take(window, cx)))
            .role(Role::Group)
            .aria_label(t!("Tags"))
            .test_support()
            .gap(space(3.))
            .text_size(theme::size::SM)
            // The dialog layer is outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .pt(space(1.))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.on_key(event, cx)))
            .child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(t!(
                        "Kept in the files themselves: they go where the files go, on NTFS and ReFS drives."
                    )),
            )
            .child(Input::new(&self.input).aria_label(t!("Tags, with commas between them")))
            .when_some(
                match &state {
                    State::Failed(reason) => Some(reason.clone()),
                    _ => None,
                },
                |this, reason| {
                    let line = t!("Couldn't read the tags: {reason}", reason = reason);
                    this.child(
                        div()
                            .id("tags-error")
                            .role(Role::Alert)
                            .aria_label(line.clone())
                            .test_support()
                            .text_size(theme::size::XS)
                            .text_color(t.destructive)
                            .child(line),
                    )
                },
            )
            .when(!suggested.is_empty(), |this| {
                this.child(Self::suggestion_row(suggested, picked, cx))
            })
            // No tag used lately, no row: an empty one would be a gap between the box and the buttons.
            .when(!chips.is_empty(), |this| {
                this.child(Self::chip_row(chips, &typed, &t, cx))
            })
            .child(Self::buttons(state == State::Loading, cx))
    }
}

/// The dialog's title: `Tags of “name”` for one item, `Tags of 3 items` for more.
pub fn title(paths: &[String]) -> SharedString {
    match paths {
        [one] => t!("Tags of “{name}”", name = isolate(base_name(one).to_string())),
        _ => t!("Tags of {n} items", n = glint_model::format::format_count(paths.len())),
    }
}

/// Opens "Edit tags…" for `paths` in `window`. Nothing opens for no paths.
pub fn open(window: &mut Window, cx: &mut App, paths: Vec<String>) {
    if paths.is_empty() {
        return;
    }
    let tags = hub(cx);
    let backend = tags.read(cx).backend.clone();
    let shown = title(&paths);
    let first = paths.first().cloned().unwrap_or_default();
    let here = tags_here(cx);
    let model = cx.new(|cx| TagsEdit::with_source(paths, &*backend, core_source(), here, cx));
    let view = cx.new(|cx| TagsDialog::new(model, tags, window, cx));
    let input = view.read(cx).input().clone();
    super::show_out_of(window, cx, shown, px(448.), view, first);
    input.update(cx, |input, cx| input.focus(window, cx));
}

// ---- Tests -------------------------------------------------------------------------------------------------

#[cfg(test)]
mod tests;
