//! Tags for files and folders: the signs a row shows, and the "Edit tags…" dialog.
//!
//! - [`COLOR_TAGS`], [`tag_color`], [`label_color`]: the color tags, and a tag's color or a label's.
//! - [`tag_dots`]: a row's tags as dots or ribbons, for the list and the grid.
//! - [`Tags::recent`]: the tags used lately (see the note on [`Tags`]).
//! - [`set_tags`], [`set_marks`], [`change_marks`]: change the tags or marks of items, word a failure, tell
//!   [`TagsChanged`].
//! - [`suggest`]: the tags suggested while one is typed.
//! - [`open`] and `dialog::TagsDialog`: "Edit tags…".
//!
//! Core is called through [`Backend`] (`tags_read`, `tags_set`, and for marks `marks_read`, `marks_set`), so tests
//! give a fake.

use crate::components::mark_sign::{has_ribbons, mark_sign};
use crate::explorer::tags::{Backend, Tags, TagsChanged, has_tag, hub};
use crate::explorer::{self, UndoAction, UndoId, UndoWhat};
use crate::kit::prelude::*;
use crate::notices::UndoToast;
use crate::{core_bridge, notices, t, theme};
use glint_core::host::async_runtime::JoinError;
use glint_model::format::plural;
use glint_model::marks::{Change, Label, Marks, NotMarked, Outcome, shown_label};
use glint_model::paths::base_name;
use std::rc::Rc;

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
pub(crate) const MOST_OFFERED: usize = 16;

/// A tag's color: a color tag's own, any other's from its name.
#[must_use]
pub fn tag_color(tag: &str) -> Hsla {
    let lower = tag.to_lowercase();
    if let Some((_, hex)) = COLOR_TAGS.iter().find(|(name, _)| name.to_lowercase() == lower) {
        return rgb(*hex).into();
    }
    // hash × 31 + each character's first UTF-16 unit (the high surrogate for one outside the Basic Multilingual
    // Plane), wrapping at 32 bits: the hash earlier versions colored tags by, so a tag keeps its color.
    let mut hash: i32 = 0;
    for ch in lower.chars() {
        let mut units = [0u16; 2];
        let unit = ch.encode_utf16(&mut units)[0];
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    let ix = usize::try_from(i64::from(hash).unsigned_abs() % OTHER_COLORS.len() as u64).unwrap_or(0);
    rgb(OTHER_COLORS[ix]).into()
}

/// The color of the label that `marks` are shown with: its own, or for one this PC lacks the color its name has as a
/// tag. None without a label.
#[must_use]
pub fn label_color(labels: &[Label], marks: &Marks) -> Option<Hsla> {
    let (name, place) = shown_label(labels, marks);
    match place.and_then(|place| labels.get(place)) {
        Some(own) => Some(theme::label_tone(own.color)),
        None => name.map(tag_color),
    }
}

/// What stands between two tags as they are typed: a comma, as any keyboard types it. A Chinese keyboard's is `，`
/// (and `、` lists things), an Arabic one's `،`; someone typing in their own language shouldn't have to switch to
/// English for it.
#[must_use]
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

/// `tags` with `tag` added, or taken off if it is there (the chips' toggle).
#[must_use]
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
#[must_use]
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
#[must_use]
pub fn offered(recent: &[String], labels: &[Label]) -> Vec<String> {
    recent
        .iter()
        .filter(|t| glint_model::marks::label_of(labels, t).is_none())
        .take(MOST_OFFERED)
        .cloned()
        .collect()
}

/// The sign of `tag` in a row: a dot, with a line of the `ground` around it to be seen on a row in any color, or a ribbon.
pub(crate) fn tag_sign(tag: &str, ground: Hsla, cx: &App) -> Div {
    let sign = mark_sign(tag_color(tag), space(2.), cx);
    if has_ribbons(cx) {
        sign
    } else {
        sign.border_1().border_color(ground)
    }
}

/// A row's tags as small signs in their colors: up to five, named for a screen reader and in a tooltip. `None` for no tags. `id`
/// must be unique among the elements of the window (a row's index, say). The views read the tags they give it through
/// `row_facts`, and again on [`TagsChanged`].
pub fn tag_dots(id: impl Into<ElementId>, tags: &[String], cx: &App) -> Option<impl IntoElement> {
    if tags.is_empty() {
        return None;
    }
    let t = theme::tokens(cx);
    let text = t!("Tags: {tags}", tags = crate::i18n::list(tags));
    let tip = text.clone();
    Some(
        row()
            .id(id)
            .role(Role::Group)
            .aria_label(text)
            .test_support()
            .flex_none()
            .gap(space(0.5))
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .children(tags.iter().take(MOST_DOTS).map(|tag| tag_sign(tag, t.background, cx))),
    )
}

/// The most tags that a tile says the names of. One line more counts the others.
const MOST_NAMES: usize = 3;

/// The same tags as [`tag_dots`], each its sign and its name on a line of its own, no wider than `widest`: for a tile that has
/// room for it ([issue 220](https://github.com/shadijhade/glint/issues/220)).
pub fn tag_names(id: impl Into<ElementId>, tags: &[String], widest: Pixels, cx: &App) -> Option<impl IntoElement> {
    if tags.is_empty() {
        return None;
    }
    let t = theme::tokens(cx);
    let text = t!("Tags: {tags}", tags = crate::i18n::list(tags));
    let tip = text.clone();
    // The last line there is room for is that of the last tag, or of all that have none.
    let named = if tags.len() > MOST_NAMES {
        MOST_NAMES - 1
    } else {
        tags.len()
    };
    let line = || {
        row_start()
            .max_w(widest)
            .items_center()
            .gap(space(1.))
            .px(space(1.5))
            .py(space(0.5))
            .rounded(theme::size::RADIUS_PILL)
            .bg(t.background)
            .shadow(theme::elevation::raised(cx))
    };
    let name = |tag: &String| {
        line()
            .child(tag_sign(tag, t.background, cx).flex_none())
            .child(div().min_w_0().truncate().child(isolate(tag.clone())))
    };
    let others = tags.len() - named;
    let others = (others > 0).then(|| line().child(t!("+{n}", n = others)));
    Some(
        col()
            .id(id)
            .role(Role::Group)
            .aria_label(text)
            .test_support()
            .flex_none()
            .items_start()
            .gap(space(0.5))
            .text_size(theme::size::XXS)
            .line_height(rems(1.))
            .text_color(t.foreground)
            .tooltip(move |window, cx| tooltip(tip.clone(), window, cx))
            .children(tags.iter().take(named).map(name))
            .children(others),
    )
}

/// Adds `add` to and takes `remove` off the tags of `paths`: [`set_marks`] with a tags change, so a backend that knows
/// marks gives it an Undo step too.
pub fn set_tags(window: &mut Window, cx: &mut App, paths: Vec<String>, add: Vec<String>, remove: Vec<String>) {
    set_marks(window, cx, paths, Change::Tags { add, remove });
}

/// Has a screen reader say something.
pub type Say = Rc<dyn Fn(SharedString, &mut App)>;

/// What tells that marks were changed. Ctrl+Z takes the change back either way.
#[derive(Clone)]
pub enum Told {
    /// A notice, which offers Undo.
    ByNotice,
    /// The marks themselves, which are on show where they were changed. This gets what the notice would say, for a
    /// screen reader.
    InPlace(Say),
}

/// Where it stands: over the head of the folder, away from the last files, the preview and its marks. Those are what
/// someone who goes on marking looks at.
const MARKS_OFFER_AT: Anchor = Anchor::TopCenter;

/// How long it stays: 4 s, half of what other offers have, because the marks themselves show what was done.
const MARKS_OFFER_FOR: std::time::Duration = std::time::Duration::from_secs(4);

/// A change of marks to `n` items as an Undo step, and the notice that offers to undo it.
fn change_words(change: &Change, n: usize) -> (UndoWhat, SharedString) {
    let what = match change {
        Change::Label(_) => UndoWhat::Label(n),
        Change::Tags { .. } => UndoWhat::Tags(n),
        Change::Comment(_) => UndoWhat::Comment(n),
        Change::Put(_) | Change::Paste(_) | Change::Clear => UndoWhat::Marks(n),
    };
    let said = notices::undo::done(&what);
    (what, said)
}

/// Says what changed, with an Undo button that takes the step back as Ctrl+Z would. There is one such notice: file after
/// file is marked in a row, so a newer one takes the older one's place instead of piling up ([#49]). Ctrl+Z takes the older
/// ones back.
///
/// [#49]: https://github.com/shadijhade/glint/issues/49
fn offer_undo(said: SharedString, step: UndoId, window: &mut Window, cx: &mut App) {
    let note = Notification::success(said)
        .id::<UndoToast>()
        .action(move |_, _, _| {
            Button::new("marks-undo-toast")
                .label(t!("Undo"))
                .on_click(move |_, window, cx| {
                    window.remove_notification::<UndoToast>(cx);
                    if let Some(explorer) = explorer::try_explorer(cx) {
                        explorer.update(cx, |explorer, cx| explorer.undo(Some(step), cx).detach());
                    }
                })
        })
        .placement(MARKS_OFFER_AT)
        .hide_after(MARKS_OFFER_FOR);
    window.push_notification(note, cx);
}

/// What a failed change says: a title and the first reason, or nothing when nothing failed. `tags`: it was a change
/// of tags, which has its own words.
fn failure_words(tags: bool, result: &Result<Vec<Outcome>, JoinError>) -> Option<(SharedString, String)> {
    let outcomes = match result {
        Ok(outcomes) => outcomes,
        Err(reason) => {
            let title = if tags {
                t!("Couldn't change the tags")
            } else {
                t!("Couldn't change the marks")
            };
            return Some((title, reason.to_string()));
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
    change_marks(window, cx, paths, change, Told::ByNotice, |_, _, _| {});
}

/// [`set_marks`], with what tells of it. It also tells `done` whether every item took the change, before anyone reads the
/// marks again for it.
pub fn change_marks(
    window: &mut Window,
    cx: &mut App,
    paths: Vec<String>,
    change: Change,
    told: Told,
    done: impl FnOnce(bool, &mut Window, &mut App) + 'static,
) {
    let tags = hub(cx);
    let backend = tags.read(cx).backend();
    let call = backend.set_marks(paths.clone(), change.clone());
    window
        .spawn(cx, async move |cx| {
            let result = core_bridge::call(call).await;
            cx.update(|window, cx| {
                let failure = failure_words(matches!(change, Change::Tags { .. }), &result);
                done(failure.is_none(), window, cx);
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
                    let (what, said) = change_words(&change, items.len());
                    let step = explorer::try_explorer(cx)
                        .map(|e| e.update(cx, |e, cx| e.remember_undo(what, UndoAction::Marks(items), cx)));
                    match (told, step) {
                        (Told::InPlace(say), _) => say(said, cx),
                        (Told::ByNotice, Some(step)) => offer_undo(said, step, window, cx),
                        (Told::ByNotice, None) => {}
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
                if let Some((title, why)) = failure {
                    window.push_notification(Notification::error(why).title(title), cx);
                }
            })
            .ok();
        })
        .detach();
}

mod dialog;
pub mod suggest;
pub use dialog::open;

#[cfg(test)]
mod tests;
