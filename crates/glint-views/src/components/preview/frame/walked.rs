//! A preview of a file in an archive, which the archive's own preview went to ([`Walk`]): the bar over the file leads
//! back to the list and, in the pane, to the files beside it. In Quick Look the box's own keys and buttons do that.
//!
//! The whole of it takes the keyboard where nothing in it does, so that the arrows go on through the files after a
//! press anywhere on one.

use super::{EntryEvent, EntryView, Place, Position};
use crate::components::preview::choose::Body;
use crate::components::preview::look::{self, Step};
use crate::components::preview::toolbar::tool_button;
use crate::components::preview::walk::{self, Walk};
use crate::explorer::{self, Explorer};
use crate::i18n;
use crate::kit::prelude::*;
use crate::{t, theme};
use std::path::PathBuf;

/// The way that led to a file.
pub(super) struct Walked {
    walk: Entity<Walk>,
    /// The files beside it may be others: the folder was listed again.
    _changes: Subscription,
}

impl EntryView {
    /// The file is one that `walk` came to.
    pub(in crate::components::preview) fn go_by(&mut self, walk: Entity<Walk>, cx: &mut Context<Self>) {
        self.walked = Some(Walked {
            _changes: cx.observe(&walk, |_, _, cx| cx.notify()),
            walk,
        });
    }

    /// The archive is gone through: the preview of a file in it `is_behind` this one, or no longer. The list is there
    /// for the way back, whatever view is chosen for the file.
    pub(in crate::components::preview) fn set_behind(
        &mut self,
        is_behind: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.deciding.is_behind = is_behind;
        if is_behind {
            self.deciding.for_found = Some(Body::Archive);
            self.rebuild(window, cx);
        }
    }

    /// Whether the file is one in an archive, that its preview went to.
    #[must_use]
    pub fn is_inside(&self) -> bool {
        self.walked.is_some()
    }

    /// Where the item is among those that Quick Look goes through: its owner's list, or the files beside it in its
    /// archive.
    #[must_use]
    pub fn position(&self, cx: &App) -> Option<Position> {
        match &self.walked {
            Some(walked) => walked.walk.read(cx).position_of(&self.entry.path),
            None => self.position,
        }
    }

    /// The keyboard's place on a file in an archive as a whole.
    pub(super) fn walks_keys<'a>(&self, cx: &'a App) -> Option<&'a FocusHandle> {
        let walked = self.walked.as_ref()?;
        Some(&walked.walk.read(cx).keys(self.place).main)
    }

    /// Whether the keyboard is on a file in an archive as a whole, and on nothing in its preview.
    #[must_use]
    pub fn is_on_file(&self, window: &Window, cx: &App) -> bool {
        self.walks_keys(cx).is_some_and(|keys| keys.is_focused(window))
    }

    /// A password was given, maybe right here: the box that it was typed in goes, and the file keeps the keyboard.
    pub(super) fn keep_keyboard(&self, window: &mut Window, cx: &mut App) {
        let keys = self.walks_keys(cx).filter(|keys| keys.contains_focused(window, cx));
        if let Some(keys) = keys.cloned() {
            window.focus(&keys, cx);
        }
    }

    /// The archive on the disk that the file is in.
    pub(super) fn outer(&self, cx: &App) -> Option<PathBuf> {
        let walked = self.walked.as_ref()?;
        Some(walked.walk.read(cx).outer().to_path_buf())
    }

    /// Goes back to the list that led to the file. Returns whether one did.
    pub(super) fn go_back(&self, window: &mut Window, cx: &mut App) -> bool {
        let walk = self.walked.as_ref().map(|walked| &walked.walk);
        walk.is_some_and(|walk| walk::back(walk, self.place, window, cx))
    }

    /// The bar over the file.
    pub(super) fn walk_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let walk = &self.walked.as_ref()?.walk;
        let ring = self.walks_keys(cx).and_then(|keys| focus_ring(keys, window, cx));
        let position = self.position(cx).filter(|_| self.place == Place::Pane);
        Some(
            walk::bar(walk, self.place, cx)
                .relative()
                .children(position.map(|position| self.beside(position, cx)))
                .children(ring)
                .test_support(),
        )
    }

    /// Where the file is among those that are gone through, and the buttons to the ones beside it.
    fn beside(&self, position: Position, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let prefix = self.place.prefix();
        // Up and down: an arrow to the side is the way back to the list.
        let button = |step: Step, id: &str, glyph, name: SharedString| {
            tool_button(format!("{prefix}-walk-{id}"), glyph, name.clone(), name).on_click(cx.listener(
                move |this, press: &ClickEvent, window, cx| this.press(step, press.is_keyboard(), window, cx),
            ))
        };
        let previous = button(Step::Previous, "previous", IconName::ChevronUp, t!("Previous item"));
        let next = button(Step::Next, "next", IconName::ChevronDown, t!("Next item"));
        let walked = self.walked.as_ref().map(|walked| walked.walk.read(cx).keys(self.place));
        let (previous, next) = match walked {
            Some(keys) => (previous.track_focus(&keys.previous), next.track_focus(&keys.next)),
            None => (previous, next),
        };
        row_start()
            .flex_none()
            .gap(space(0.5))
            .child(
                div()
                    .id(format!("{prefix}-walk-position"))
                    .role(Role::Status)
                    .aria_label(position.text())
                    .test_support()
                    .text_color(theme::tokens(cx).muted_foreground)
                    .pe(1.)
                    .child(position.text()),
            )
            .child(previous.disabled(position.is_first()))
            .child(next.disabled(position.is_last()))
    }

    /// One of the bar's buttons was pressed, `by_key` or not: another file is shown. It has the keyboard after the
    /// mouse, and after a button that leads nowhere any more.
    fn press(&mut self, step: Step, by_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(walked) = &self.walked else {
            return;
        };
        walked.walk.update(cx, |walk, cx| walk.step(step, cx));
        let walk = walked.walk.read(cx);
        let position = walk.file().and_then(|file| walk.position_of(&file.path));
        let leads_on = position.is_some_and(|position| match step {
            Step::Previous | Step::First => !position.is_first(),
            Step::Next | Step::Last => !position.is_last(),
        });
        if !by_key || !leads_on {
            let main = walk.keys(self.place).main.clone();
            window.focus(&main, cx);
        }
    }

    /// The keys of a file in an archive in the pane: the arrows, Home and End go through the files, Enter opens the one
    /// on screen, and the key for Quick Look shows it there. Returns whether it was one.
    pub(super) fn walks_by(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // One pressed on a button is the button's, and in Quick Look they are the box's.
        if self.place == Place::QuickLook || !self.is_on_file(window, cx) {
            return false;
        }
        let keystroke = &event.keystroke;
        let (before, after) = if i18n::is_rtl() {
            ("right", "left")
        } else {
            ("left", "right")
        };
        let step = match keystroke.key.as_str() {
            // One press is one copy, and opens it once, however long the key is held.
            _ if look::copies(keystroke) => {
                if !event.is_held && !self.copy_selected(window, cx) {
                    let path = self.entry.path.clone();
                    explorer::explorer(cx).update(cx, |_, cx| Explorer::copy_out(vec![path], cx));
                }
                None
            }
            _ if look::closes(keystroke) => {
                if !event.is_held {
                    cx.emit(EntryEvent::ToggleMaximize);
                }
                None
            }
            _ if keystroke.modifiers.modified() => return false,
            "enter" => {
                if !event.is_held {
                    self.open(cx);
                }
                None
            }
            "up" => Some(Step::Previous),
            "down" => Some(Step::Next),
            "home" => Some(Step::First),
            "end" => Some(Step::Last),
            key if key == before => Some(Step::Previous),
            key if key == after => Some(Step::Next),
            _ => return false,
        };
        if let (Some(step), Some(walked)) = (step, &self.walked) {
            walked.walk.update(cx, |walk, cx| walk.step(step, cx));
        }
        true
    }
}
