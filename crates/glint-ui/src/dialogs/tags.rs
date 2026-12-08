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
//! The menus emit `MenuEvent::EditTags { paths }`: call
//! `dialogs::tags::open(window, cx, paths)`. Whoever draws tag dots in the file list reads the tags itself
//! (`glint_core::tags::tags_read`, a batch of the rows on screen) and subscribes to the [`TagsChanged`] event of
//! [`hub`] to read the changed paths again.

use crate::explorer::{self, UndoAction, UndoId};
use crate::kit::prelude::*;
use crate::{core_bridge, t, theme};
use glint_model::format::plural;
use glint_model::marks::{Change, Home, Marks, NotMarked, Outcome};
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
pub fn has_tag(tags: &[String], tag: &str) -> bool {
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

/// A row's tags as small colored dots: up to five, named for a screen reader and in a tooltip. `None` for no tags. `id`
/// must be unique among the elements of the window (a row's index, say).
pub fn tag_dots(id: impl Into<ElementId>, tags: &[String], cx: &App) -> Option<impl IntoElement> {
    if tags.is_empty() {
        return None;
    }
    let t = theme::tokens(cx);
    let text = t!("Tags: {tags}", tags = tags.join(", "));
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

/// A boxed core call.
pub type Fut<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

/// The calls into glint-core's tags.rs and marks. The app uses [`CoreBackend`]; tests a fake.
pub trait Backend: Send + Sync {
    /// Each path's tags, in order (`tags_read`).
    fn read(&self, paths: Vec<String>) -> Fut<Vec<Vec<String>>>;
    /// Adds `add` and takes `remove` off every path; the paths that couldn't be tagged, each with why (`tags_set`).
    fn set(&self, paths: Vec<String>, add: Vec<String>, remove: Vec<String>) -> Fut<Vec<(String, NotMarked)>>;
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

    fn set(&self, paths: Vec<String>, add: Vec<String>, remove: Vec<String>) -> Fut<Vec<(String, NotMarked)>> {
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
    pub fn remember(&mut self, added: &[String]) {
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
    let failed: Vec<(&str, &NotMarked)> = outcomes
        .iter()
        .filter_map(|o| o.after.as_ref().err().map(|why| (o.path.as_str(), why)))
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
    let backend = tags.read(cx).backend();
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

mod dialog;
pub use dialog::open;

#[cfg(test)]
mod tests;
