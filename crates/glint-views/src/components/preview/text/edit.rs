//! Changing the text where it is shown, for whoever has it so (`settings.texts.edited`).
//!
//! **Edit** reads all of the file, which has to be a small one: its preview may show the start alone, and nobody can save a
//! part. Ctrl+S saves. glint-core's `text_edit` does both, and says why where it can't. What is typed and not saved is asked
//! about when the preview goes (`unsaved.rs`).

use super::unsaved::{self, Left};
use super::{Start, TextPreview};
use crate::components::menus::kinds::on_disk;
use crate::components::preview::foot::{foot, word};
use crate::components::preview::text::start::Extent;
use crate::kit::prelude::*;
use crate::kit::{EditorState, RopeExt as _};
use crate::platform::file_dialog;
use crate::{shortcuts, state, t, theme};
use glint_core::fsx::TextPreview as TextRead;
use glint_core::host::async_runtime::JoinError;
use glint_core::text_edit::{self, Edited, NotEdited, Saving};
use glint_model::format::plural;
use gpui_kit::EntityId;
use std::future::Future;
use std::sync::Arc;

/// Runs what glint-core does for the text, which begins at once.
#[cfg(not(test))]
pub(super) fn run<T: Send + 'static, E: From<JoinError> + Send + 'static>(
    work: impl Future<Output = Result<T, E>> + Send + 'static,
) -> impl Future<Output = Result<T, E>> + 'static {
    crate::core_bridge::call(work)
}

/// The same in a test, which waits for it.
#[cfg(test)]
pub(super) fn run<T: Send + 'static, E: From<JoinError> + Send + 'static>(
    work: impl Future<Output = Result<T, E>> + Send + 'static,
) -> impl Future<Output = Result<T, E>> + 'static {
    std::future::ready(glint_core::host::async_runtime::block_on(work))
}

/// Where saving a text that is changed is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Something is typed, or nothing yet.
    Typing,
    Saving,
    /// It was saved, which is said until it is changed again.
    Saved,
}

/// A text that is being changed.
pub(super) struct Editing {
    pub(super) file: Edited,
    /// What is in the file.
    pub(super) saved: Arc<str>,
    /// The text isn't that any more.
    pub(super) changed: bool,
    pub(super) step: Step,
    /// Nothing more is to be changed once it is saved.
    ends: bool,
    /// What was looked for is to be looked for again: the text was changed since.
    pub(super) search_is_old: bool,
    _typed: Subscription,
}

impl TextPreview {
    /// Whether the text can be changed here, as far as is known before anybody asks for that. Not in the window that answers
    /// a program's Open or Save: it goes with the answer, and nobody would be asked about what isn't saved.
    fn can_edit(&self, cx: &App) -> bool {
        state::settings(cx).texts.edited && on_disk(&self.entry) && !file_dialog::is_one(cx)
    }

    /// Whether something typed here isn't in the file.
    pub(super) fn is_unsaved(&self) -> bool {
        self.editing
            .as_ref()
            .is_some_and(|editing| editing.changed || editing.step == Step::Saving)
    }

    /// The text that is shown.
    pub(super) fn text_shown(&self, cx: &App) -> SharedString {
        match &self.editing {
            Some(_) => self.editor.read(cx).value(),
            None => self.start.lines.clone(),
        }
    }

    /// Reads the file to be changed, or read again while it is, and says why where it can't be.
    fn open_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let encoding = self.encoding.map(str::to_owned);
        let opened = run(text_edit::open(self.entry.path.clone(), encoding));
        self.opening.hold(cx.spawn_in(window, async move |this, cx| {
            let opened = match opened.await {
                Ok((text, file)) => {
                    let ready = async move {
                        let read = TextRead {
                            text,
                            truncated: false,
                            binary: false,
                            encoding: None,
                            guessed: false,
                        };
                        (Start::of(read, Extent::MOST), file)
                    };
                    match cx.background_executor().spawn(ready).await {
                        // What isn't shown would be gone from the file once it is saved.
                        (start, _) if start.is_part() => Err(NotEdited::TooLarge),
                        whole => Ok(whole),
                    }
                }
                Err(error) => Err(error),
            };
            this.update_in(cx, |this, window, cx| this.opened(opened, window, cx))
                .ok();
        }));
    }

    fn opened(&mut self, opened: Result<(Start, Edited), NotEdited>, window: &mut Window, cx: &mut Context<Self>) {
        // It was typed in, or is being saved, since it was read again.
        if self.is_unsaved() {
            return;
        }
        let (start, file) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                let notice = Notification::error(error.to_string()).title(t!("This file can't be edited here"));
                window.push_notification(notice, cx);
                if self.editing.is_some() {
                    self.end(window, cx);
                }
                return;
            }
        };
        let text = start.lines.clone();
        self.start = Start {
            // Of the text it was read into, and not of that text here.
            ends: self.start.ends,
            read_as: self.start.read_as.take(),
            ..start
        };
        self.edit(file, text.as_ref().into(), &text, window, cx);
        self.editor.update(cx, |editor, cx| editor.focus(window, cx));
    }

    /// Goes on with what was typed in another preview of the file, which wasn't saved.
    pub(super) fn take_up(&mut self, left: Left, window: &mut Window, cx: &mut Context<Self>) {
        self.encoding = left.encoding;
        self.edit(left.file, left.saved, &left.text, window, cx);
        self.typed(cx);
    }

    /// Has `text` be changed, in a file that holds `saved`.
    fn edit(&mut self, file: Edited, saved: Arc<str>, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        // What is being read would take its place.
        self.reading = None;
        let editor = self.editor.clone();
        editor.update(cx, |editor, cx| {
            editor.change_value(text, window, cx);
            editor.set_readonly(false, cx);
        });
        let heard = |this: &mut Self, _, event: &InputEvent, cx: &mut Context<Self>| {
            if matches!(event, InputEvent::Change) {
                this.typed(cx);
            }
        };
        self.editing = Some(Editing {
            file,
            saved,
            changed: false,
            step: Step::Typing,
            ends: false,
            search_is_old: self.search.is_some(),
            _typed: cx.subscribe(&editor, heard),
        });
        cx.notify();
    }

    /// The text was changed.
    fn typed(&mut self, cx: &mut Context<Self>) {
        let Some(editing) = &mut self.editing else { return };
        editing.changed = differs(self.editor.read(cx), &editing.saved);
        if editing.changed && editing.step == Step::Saved {
            editing.step = Step::Typing;
        }
        // Where the matches were is no place to go to any more.
        editing.search_is_old = self.search.is_some();
        self.marks.clear(cx);
        self.mark.clear(cx);
        cx.notify();
    }

    /// Saves the text, if there is something to save.
    pub(super) fn save(&mut self, cx: &mut Context<Self>) {
        if self
            .editing
            .as_ref()
            .is_some_and(|editing| editing.changed && editing.step != Step::Saving)
        {
            // It asks this view, which can't answer from within.
            let id = cx.entity_id();
            cx.defer(move |cx| unsaved::save(id, Saving::default(), cx).detach());
        }
    }

    /// What is saved next: the file, and the text to be in it.
    pub(super) fn begin_to_save(&mut self, cx: &mut Context<Self>) -> Option<(Edited, SharedString)> {
        let editing = self.editing.as_mut().filter(|editing| editing.step != Step::Saving)?;
        editing.step = Step::Saving;
        cx.notify();
        Some((editing.file.clone(), self.editor.read(cx).value()))
    }

    /// `text` is in the file now, or it wasn't saved.
    pub(super) fn has_saved(
        &mut self,
        saved: Option<(Edited, Arc<str>)>,
        how: Saving,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editing) = &mut self.editing else { return };
        editing.step = Step::Typing;
        cx.notify();
        let Some((file, text)) = saved else { return };
        editing.file = file;
        editing.saved = text;
        editing.changed = differs(self.editor.read(cx), &editing.saved);
        if !editing.changed {
            editing.step = Step::Saved;
        }
        let ends = editing.ends && !editing.changed;
        if how.as_utf8 {
            self.encoding = None;
            self.start.read_as = None;
        }
        if ends {
            self.end(window, cx);
        }
    }

    /// Whether the text is to be left once it is saved.
    pub(super) fn is_ending(&self) -> bool {
        self.editing.as_ref().is_some_and(|editing| editing.ends)
    }

    /// It goes on being changed.
    pub(super) fn stay(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(editing) = &mut self.editing {
            editing.ends = false;
            self.editor.update(cx, |editor, cx| editor.focus(window, cx));
        }
    }

    /// The button that ends the changing: what isn't saved is asked about first.
    fn stop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let is_unsaved = self.is_unsaved();
        let Some(editing) = &mut self.editing else { return };
        if !is_unsaved {
            return self.end(window, cx);
        }
        editing.ends = true;
        // One that is being saved ends by itself.
        if editing.step != Step::Saving {
            let id = cx.entity_id();
            cx.defer(move |cx| unsaved::ask(id, None, Saving::default(), cx));
        }
    }

    /// The text is only shown again, as the file has it.
    pub(super) fn end(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.take().is_none() {
            return;
        }
        self.editor.update(cx, |editor, cx| editor.set_readonly(true, cx));
        self.renew_shown(window, cx);
        cx.notify();
    }

    /// The preview, which had this `id`, goes: what isn't saved is asked about.
    pub(super) fn leave(&mut self, id: EntityId, cx: &mut App) {
        if !self.is_unsaved() {
            return;
        }
        let Some(editing) = self.editing.take() else { return };
        unsaved::left(
            Left {
                id,
                entry: self.entry.clone(),
                file: editing.file,
                saved: editing.saved,
                text: self.editor.read(cx).value(),
                encoding: self.encoding,
                saving: editing.step == Step::Saving,
                window: self.window,
            },
            cx,
        );
    }

    /// The file was written while its text is changed here. What somebody typed stays, and saving asks then.
    pub(super) fn follow_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.as_ref().filter(|_| !self.is_unsaved()) else {
            return;
        };
        let file = editing.file.clone();
        let same = run(async move { text_edit::is_unchanged(file).await });
        self.opening.hold(cx.spawn_in(window, async move |this, cx| {
            if same.await.unwrap_or(true) {
                return;
            }
            this.update_in(cx, |this, window, cx| {
                if !this.is_unsaved() {
                    this.open_text(window, cx);
                }
            })
            .ok();
        }));
    }

    /// The keys of a text that is changed. Escape goes to the button that ends it: Tab is typed in the text, and with the
    /// keyboard alone nobody would come out of it.
    pub(super) fn on_key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let pressed = shortcuts::pressed(&event.keystroke, cx);
        let saves = pressed.is_some_and(|keys| keys.ctrl && !keys.alt && !keys.shift && keys.key == "s");
        if saves && self.editing.is_some() {
            cx.stop_propagation();
            if !event.is_held {
                self.save(cx);
            }
        }
    }

    /// Escape in the text.
    pub(super) fn on_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let in_text = self.editor.read(cx).focus_handle(cx).is_focused(window);
        if self.editing.is_some() && in_text {
            window.focus(&self.stop_button, cx);
        } else {
            cx.propagate();
        }
    }

    /// The buttons that change it, beside those of every text.
    pub(super) fn edit_buttons(&self, cx: &mut Context<Self>) -> Vec<Button> {
        let button = |id: &'static str, glyph, name: SharedString| {
            Button::new(id)
                .ghost()
                .compact()
                .icon(glyph)
                .accessibility_label(name.clone())
                .tooltip(name)
        };
        let Some(editing) = &self.editing else {
            if !self.can_edit(cx) {
                return Vec::new();
            }
            let edit = button("text-edit", IconName::Pencil, t!("Edit"));
            return vec![edit.on_click(cx.listener(|this, _, window, cx| this.open_text(window, cx)))];
        };
        let save = button("text-save", IconName::Save, t!("Save"))
            .tooltip(t!("Save ({keys})", keys = "Ctrl+S"))
            .disabled(!editing.changed || editing.step == Step::Saving)
            .when(editing.changed, ButtonVariants::primary)
            .on_click(cx.listener(|this, _, _, cx| this.save(cx)));
        let stop = button("text-stop", IconName::X, t!("Stop editing"))
            .track_focus(&self.stop_button)
            .on_click(cx.listener(|this, _, window, cx| this.stop(window, cx)));
        vec![save, stop]
    }

    /// The line under a text that is changed: how long it is, whether it is saved, and what it is taken for.
    pub(super) fn edit_status(&self, editing: &Editing, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let lines = plural(self.editor.read(cx).text().lines_len(), "line");
        let saved = match editing.step {
            Step::Saving => Some(t!("Saving…")),
            _ if editing.changed => Some(t!("Not saved yet")),
            Step::Saved => Some(t!("Saved")),
            Step::Typing => None,
        };
        let row = row_start()
            .flex_wrap()
            .items_center()
            .child(word("text-lines", Role::Label, lines.clone(), lines.into()))
            .children(saved.map(|saved| word("text-saved", Role::Status, saved.clone(), saved)));
        foot("text-status", theme::tokens(cx))
            .child(row)
            .child(self.taken_for(cx))
    }
}

/// Whether the text in `editor` isn't `saved`. Most of what is typed makes it longer or shorter, which is told at once.
fn differs(editor: &EditorState, saved: &str) -> bool {
    let text = editor.text();
    text.len() != saved.len() || *text != *saved
}
