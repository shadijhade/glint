//! What was typed in a preview and isn't in its file: it is saved, let go of or gone on with, as the person says.
//!
//! A preview goes with the selection, with the pane and with Quick Look, and none of these waits for an answer. So what was
//! typed there is kept here (`Left`) until there is one. A question closed without one lets go of nothing: the next preview
//! of the file has the text again, and Glint asks before it closes ([`ask_before`]).

use super::TextPreview;
use super::edit::run;
use crate::components::preview::{pane, quick_look};
use crate::dialogs::{self, Choice, Question};
use crate::explorer;
use crate::kit::prelude::*;
use crate::{core_bridge, i18n, t};
use glint_core::text_edit::{self, Edited, NotSaved, Saving};
use glint_model::entries::FileEntry;
use glint_win::session_end;
use gpui_kit::{EntityId, Task};
use std::rc::Rc;
use std::sync::Arc;

/// What goes on once nothing is unsaved.
pub type Then = Rc<dyn Fn(&mut Window, &mut App)>;

/// What was typed in a preview that is gone.
pub(super) struct Left {
    /// The preview's.
    pub(super) id: EntityId,
    pub(super) entry: FileEntry,
    pub(super) file: Edited,
    /// What is in the file.
    pub(super) saved: Arc<str>,
    pub(super) text: SharedString,
    pub(super) encoding: Option<&'static str>,
    /// It is being saved.
    pub(super) saving: bool,
    /// The window that the preview was in.
    pub(super) window: AnyWindowHandle,
}

#[derive(Default)]
struct Texts {
    /// Where questions are asked about what is left: other windows close.
    main: Option<AnyWindowHandle>,
    shown: Vec<WeakEntity<TextPreview>>,
    left: Vec<Left>,
}

impl Global for Texts {}

/// Glint's main window is `window`.
pub fn ask_in(window: AnyWindowHandle, cx: &mut App) {
    cx.default_global::<Texts>().main = Some(window);
    cx.observe_global::<Texts>(hold_shutdown).detach();
}

/// Why Windows waits with a shutdown, as it was last told.
#[derive(Default)]
pub(super) struct Held(pub(super) Option<SharedString>);

impl Global for Held {}

/// Has Windows ask before it shuts down or signs out while something is unsaved, and say what: a session that ends asks
/// nobody in Glint.
pub(super) fn hold_shutdown(cx: &mut App) {
    let names = Vec::from_iter(unsaved(cx).into_iter().map(|(_, name)| name));
    let reason = (!names.is_empty()).then(|| {
        t!(
            "Changed in the preview and not saved: {names}",
            names = i18n::list(&names)
        )
    });
    if cx.default_global::<Held>().0 == reason {
        return;
    }
    let Some(main) = cx.try_global::<Texts>().and_then(|texts| texts.main) else {
        return;
    };
    let held = main.update(cx, |_, window, _| {
        core_bridge::hwnd_of(window).map_or(Ok(()), |window| session_end::hold(window, reason.as_deref()))
    });
    // A window that is gone holds nothing up.
    let Ok(held) = held else { return };
    if let Err(error) = held {
        glint_core::crash::note(format_args!("Windows doesn't wait for what isn't saved: {error}"));
    }
    cx.set_global(Held(reason));
}

/// `preview` is there from now on. Answers what was typed in one of the same file before it, for it to go on with.
pub(super) fn begin(entry: &FileEntry, preview: WeakEntity<TextPreview>, cx: &mut App) -> Option<Left> {
    let texts = cx.default_global::<Texts>();
    texts.shown.retain(|shown| shown.upgrade().is_some());
    texts.shown.push(preview);
    let of_file = |left: &Left| left.entry.path == entry.path && !left.saving;
    let place = texts.left.iter().position(of_file)?;
    Some(texts.left.remove(place))
}

/// The previews that are there.
fn shown(cx: &App) -> Vec<Entity<TextPreview>> {
    let texts = cx.try_global::<Texts>();
    let shown = texts.iter().flat_map(|texts| &texts.shown);
    shown.filter_map(WeakEntity::upgrade).collect()
}

/// The preview with this id, while it is there.
fn preview(id: EntityId, cx: &App) -> Option<Entity<TextPreview>> {
    shown(cx).into_iter().find(|preview| preview.entity_id() == id)
}

/// What is left of the preview with this id.
fn left_of(id: EntityId, cx: &mut App) -> Option<&mut Left> {
    let left = &mut cx.default_global::<Texts>().left;
    left.iter_mut().find(|left| left.id == id)
}

/// Lets go of what is left of that preview, and answers it.
fn take(id: EntityId, cx: &mut App) -> Option<Left> {
    let left = &mut cx.default_global::<Texts>().left;
    let place = left.iter().position(|left| left.id == id)?;
    Some(left.remove(place))
}

/// A preview went with something in it that isn't saved.
pub(super) fn left(left: Left, cx: &mut App) {
    let (id, saving) = (left.id, left.saving);
    cx.default_global::<Texts>().left.push(left);
    // One that is being saved is asked about only when that fails.
    if !saving {
        ask(id, None, Saving::default(), cx);
    }
}

/// Saves what was typed in the preview with this id, whether it is there or gone. Answers whether it was; when it wasn't,
/// the person is asked what to do.
pub(super) fn save(id: EntityId, how: Saving, cx: &mut App) -> Task<bool> {
    let begun = match preview(id, cx) {
        Some(preview) => preview.update(cx, TextPreview::begin_to_save),
        None => left_of(id, cx).filter(|left| !left.saving).map(|left| {
            left.saving = true;
            (left.file.clone(), left.text.clone())
        }),
    };
    let Some((file, text)) = begun else {
        return Task::ready(false);
    };
    let saving = run(text_edit::save(file, text.to_string(), how));
    cx.spawn(async move |cx| {
        let saved = saving.await;
        cx.update(|cx| has_saved(id, saved, &text, how, cx))
    })
}

/// Saving `text` ended as `saved` says.
fn has_saved(id: EntityId, saved: Result<Edited, NotSaved>, text: &SharedString, how: Saving, cx: &mut App) -> bool {
    let (saved, error) = match saved {
        Ok(file) => (Some((file, Arc::from(text.as_ref()))), None),
        Err(error) => (None, Some(error)),
    };
    let is_saved = saved.is_some();
    if let Some(preview) = preview(id, cx) {
        let window = preview.read(cx).window;
        let told = window.update(cx, |_, window, cx| {
            preview.update(cx, |preview, cx| preview.has_saved(saved, how, window, cx));
        });
        if told.is_err() {
            glint_core::crash::note(format_args!("the window of a text went while it was being saved"));
        }
    } else if let Some(left) = left_of(id, cx) {
        left.saving = false;
        if let Some((file, saved)) = saved {
            (left.file, left.saved) = (file, saved);
            if left.text == *text {
                take(id, cx);
            } else {
                ask(id, None, Saving::default(), cx);
            }
        }
    }
    if let Some(error) = error {
        ask(id, Some(&error), how, cx);
    }
    is_saved
}

/// Asks what to do with what was typed in the preview with this id. It wasn't saved because of `error`, when that was tried
/// already, as `how` says.
pub(super) fn ask(id: EntityId, error: Option<&NotSaved>, how: Saving, cx: &mut App) {
    let there = preview(id, cx).map(|preview| {
        let preview = preview.read(cx);
        (preview.entry.name.clone(), preview.window, preview.is_ending())
    });
    let main = cx.try_global::<Texts>().and_then(|texts| texts.main);
    let asked =
        there.or_else(|| left_of(id, cx).map(|left| (left.entry.name.clone(), main.unwrap_or(left.window), true)));
    let Some((name, window, leaves)) = asked else { return };
    let reason = error.map(|error| SharedString::from(error.to_string()));
    let (title, message, saves, how) = match (error, reason) {
        (Some(error), Some(reason)) if error.is_overcome() => (
            t!("Save {name} anyway?", name = name),
            reason,
            t!("Save anyway"),
            Saving {
                over_others: true,
                ..how
            },
        ),
        (Some(NotSaved::NoSuchLetter { .. }), Some(reason)) => (
            t!("Save {name} as UTF-8?", name = name),
            reason,
            t!("Save as UTF-8"),
            Saving { as_utf8: true, ..how },
        ),
        (_, Some(reason)) => (t!("Couldn't save {name}", name = name), reason, t!("Try again"), how),
        (_, None) => (
            t!("Save the changes to {name}?", name = name),
            t!("You changed its text in the preview."),
            t!("Save"),
            how,
        ),
    };
    // What another app wrote can't be got back.
    let question = match error {
        Some(NotSaved::Changed) => Question::Danger,
        _ => Question::Plain,
    };
    // From within a view or one that goes, the window can't be asked in.
    cx.defer(move |cx| {
        window
            .update(cx, |_, window, cx| {
                let mut others = vec![Choice::new("unsaved-keep", t!("Keep editing"), move |window, cx| {
                    go_on(id, window, cx);
                })];
                if leaves {
                    let discard = |id| move |window: &mut Window, cx: &mut App| let_go(id, window, cx);
                    others.push(Choice::new("unsaved-discard", t!("Don't save"), discard(id)));
                }
                let main = Choice::new("unsaved-save", saves, move |_, cx| save(id, how, cx).detach());
                dialogs::choose(window, cx, title, message, others, main, question);
            })
            .ok();
    });
}

/// Lets go of what was typed.
fn let_go(id: EntityId, window: &mut Window, cx: &mut App) {
    match preview(id, cx) {
        Some(preview) => preview.update(cx, |preview, cx| preview.end(window, cx)),
        None => drop(take(id, cx)),
    }
}

/// Goes on with what was typed: in the preview it is in, or in one of its file.
fn go_on(id: EntityId, window: &mut Window, cx: &mut App) {
    if let Some(preview) = preview(id, cx) {
        return preview.update(cx, |preview, cx| preview.stay(window, cx));
    }
    let Some(path) = left_of(id, cx).map(|left| left.entry.path.clone()) else {
        return;
    };
    // The pane shows the file already when Quick Look went, which was over it.
    let of_file = |preview: &Entity<TextPreview>| {
        let preview = preview.read(cx);
        preview.entry.path == path && preview.editing.is_none()
    };
    if let Some(preview) = shown(cx).into_iter().find(of_file) {
        if let Some(left) = take(id, cx) {
            preview.update(cx, |preview, cx| {
                preview.take_up(left, window, cx);
                preview.stay(window, cx);
            });
        }
        return;
    }
    let Some(explorer) = explorer::try_explorer(cx) else {
        return;
    };
    let found = explorer.update(cx, |explorer, cx| explorer.reveal_in_app(&path, cx));
    window
        .spawn(cx, async move |cx| {
            if found.await {
                cx.update(|window, cx| {
                    if !pane::should_show(cx) {
                        quick_look::open(window, cx);
                    }
                })
                .ok();
            }
        })
        .detach();
}

/// The previews that something was typed in that isn't saved, there or gone, with the files' names.
fn unsaved(cx: &App) -> Vec<(EntityId, String)> {
    let shown = shown(cx).into_iter().filter_map(|preview| {
        let id = preview.entity_id();
        let preview = preview.read(cx);
        preview.is_unsaved().then(|| (id, preview.entry.name.clone()))
    });
    let texts = cx.try_global::<Texts>();
    let left = texts.iter().flat_map(|texts| &texts.left);
    shown
        .chain(left.map(|left| (left.id, left.entry.name.clone())))
        .collect()
}

/// Whether something was typed in a preview that isn't saved.
#[must_use]
pub fn is_any(cx: &App) -> bool {
    !unsaved(cx).is_empty()
}

/// `typed` was typed in a preview of the file at `path` that is gone and isn't saved, for the tests of what asks about it.
///
/// # Panics
///
/// When the file can't be read.
#[cfg(any(test, feature = "test-support"))]
pub fn typed_in(path: &str, typed: &str, window: AnyWindowHandle, cx: &mut App) {
    let entry = crate::testing::entry_of(path);
    let opened = text_edit::open(entry.path.clone(), None);
    let (saved, file) = glint_core::host::async_runtime::block_on(opened).expect("a text that can be edited");
    let left = Left {
        id: cx.new(|_| ()).entity_id(),
        entry,
        file,
        saved: saved.into(),
        text: typed.to_owned().into(),
        encoding: None,
        saving: false,
        window,
    };
    cx.default_global::<Texts>().left.push(left);
}

/// Does `then`, which ends Glint or puts its window away, once nothing is unsaved: at once, or as the person says.
pub fn ask_before(window: &mut Window, cx: &mut App, then: Then) {
    let texts = unsaved(cx);
    if texts.is_empty() {
        return then(window, cx);
    }
    let (ids, names): (Vec<_>, Vec<_>) = texts.into_iter().unzip();
    let (ids, names) = (Rc::<[EntityId]>::from(ids), i18n::list(&names));
    let discard = {
        let (ids, then) = (ids.clone(), then.clone());
        move |window: &mut Window, cx: &mut App| {
            for id in ids.iter() {
                let_go(*id, window, cx);
            }
            then(window, cx);
        }
    };
    let save_all = move |window: &mut Window, cx: &mut App| {
        let saving: Vec<_> = ids.iter().map(|id| save(*id, Saving::default(), cx)).collect();
        let then = then.clone();
        window
            .spawn(cx, async move |cx| {
                let mut all = true;
                for saved in saving {
                    all &= saved.await;
                }
                // One that wasn't is asked about.
                if all {
                    cx.update(|window, cx| then(window, cx)).ok();
                }
            })
            .detach();
    };
    dialogs::choose(
        window,
        cx,
        t!("Save your changes first?"),
        t!("Changed in the preview and not saved: {names}", names = names),
        vec![
            Choice::leave("unsaved-cancel", t!("Cancel")),
            Choice::new("unsaved-discard-all", t!("Don't save"), discard),
        ],
        Choice::new("unsaved-save-all", t!("Save"), save_all),
        Question::Plain,
    );
}
