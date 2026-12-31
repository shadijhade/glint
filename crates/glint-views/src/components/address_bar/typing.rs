//! Typing a path: the box's start, its edits, the folder it lists, the suggestions ranked and their keys.

use super::completion::{self, Ask, Look, Suggestion};
use super::{AddressBar, AddressBarEvent, RANK_IN_BACKGROUND};
use crate::aware::{self, Aware};
use crate::explorer::{Explorer, NavOptions};
use crate::kit::prelude::*;
use crate::state;
use glint_model::location::{Location, Place};
use std::rc::Rc;

impl AddressBar {
    /// The path as the box starts out: the places by name, a folder by its whole path (the box holds text) and a plugin's
    /// page by the text that leads to it.
    fn typed_path(location: &Location) -> String {
        match location {
            Location::Place(Place::ThisPc) => "This PC".to_string(),
            Location::Place(Place::RecycleBin) => "Recycle Bin".to_string(),
            Location::Place(Place::Recent) => "Recent".to_string(),
            Location::Place(Place::Gallery) => "Gallery".to_string(),
            Location::Place(Place::Plugin(_)) | Location::Disk(_) | Location::Device(_) | Location::Archive { .. } => {
                location.text().into_owned()
            }
        }
    }

    /// Shows the box with the path in it, all selected, and the keyboard in it.
    pub(super) fn begin_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = true;
        let text = Self::typed_path(&self.seen.location);
        self.edit.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.select_all(window, cx);
            input.focus(window, cx);
        });
        self.close_flyout(false, window, cx);
        self.active = None;
        if let Some(aware) = aware::try_shared(cx) {
            aware.update(cx, Aware::look_at_clipboard);
        }
        self.refresh_typed(cx);
        cx.notify();
    }

    /// The explorer says the box is done (a folder opened, another tab came up).
    pub(super) fn end_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = false;
        self.suggestions.clear();
        self.active = None;
        self.cache.clear();
        self.listed = None;
        self.listing = None;
        self.ranking = None;
        // The box going away must not take the keyboard with it: the window's keys work from the focused
        // element up, so it stays inside the bar until the window moves it on.
        if self.edit.read(cx).focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }

    /// Gives up typing (Escape, a click elsewhere, or a path that opened): the explorer shows the crumbs again.
    pub(super) fn close_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editing {
            return;
        }
        self.explorer
            .update(cx, |explorer, cx| explorer.set_editing_address(false, cx));
        let mut seen = (*self.seen).clone();
        seen.editing = false;
        self.seen = Rc::new(seen);
        self.end_editing(window, cx);
    }

    pub(super) fn on_edit_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => {
                self.active = None;
                self.refresh_typed(cx);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                if let Some(item) = self.active.and_then(|i| self.suggestions.get(i)).cloned() {
                    self.choose(&item, window, cx);
                } else {
                    self.go_to_typed(window, cx);
                }
            }
            InputEvent::Blur => {
                if self.editing {
                    self.close_editing(window, cx);
                }
            }
            InputEvent::Focus => {}
        }
    }

    /// Opens what the box says, also while a suggestion is highlighted: the pointer lights those that it passes on its way
    /// to the arrow beside the box.
    pub(super) fn go_to_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.edit.read(cx).value().to_string();
        self.go(&text, window, cx);
    }

    /// Opens what was typed; the box closes when a folder opened.
    pub(super) fn go(&mut self, typed: &str, window: &mut Window, cx: &mut Context<Self>) {
        let opening = self.explorer.update(cx, |explorer, cx| explorer.go_to(typed, cx));
        Self::close_once_open(opening, window, cx);
    }

    /// Opens the copied path; the box closes when a folder opened.
    pub(super) fn go_to_copied(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let opening = self.explorer.update(cx, |_, cx| Explorer::go_to_copied(cx));
        Self::close_once_open(opening, window, cx);
    }

    /// Opens a suggestion: its folder, archive or place, or the folder of its file with the file selected; the box
    /// closes when it opened.
    pub(super) fn choose(&mut self, item: &Suggestion, window: &mut Window, cx: &mut Context<Self>) {
        if item.look == Look::Copied {
            self.go(&item.location.text(), window, cx);
            return;
        }
        let options = match &item.file {
            Some(file) => NavOptions::default().selecting(file.clone()),
            None => NavOptions::default(),
        };
        let location = item.location.clone();
        let opening = self
            .explorer
            .update(cx, |explorer, cx| explorer.navigate_task(location, options, cx));
        Self::close_once_open(opening, window, cx);
    }

    /// When `opening` says the place opened, the box closes and the keyboard goes from the bar to the files. A folder can
    /// take long to open: a keyboard that has gone elsewhere meanwhile stays there.
    pub(super) fn close_once_open(opening: Task<bool>, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            if opening.await {
                this.update_in(cx, |this, window, cx| {
                    this.close_editing(window, cx);
                    if this.focus.is_focused(window) {
                        cx.emit(AddressBarEvent::FocusFiles { first: false });
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// The typed text changed: which folder to list, and what to offer.
    fn refresh_typed(&mut self, cx: &mut Context<Self>) {
        let text = self.edit.read(cx).value();
        self.typed = completion::split_typed(&text);
        let dir = self.typed.parent_dir.clone();
        if completion::lists_folder(&dir) {
            let key = completion::cache_key(&dir);
            if self.listed.as_ref().is_some_and(|(k, _)| *k == key) {
                // Already have it.
            } else if let Some(entries) = self.cache.get(&key) {
                self.listed = Some((key, entries.clone()));
                self.listing = None;
            } else {
                self.listed = None;
                if self.listing.as_ref().is_none_or(|(k, _)| *k != key) {
                    self.list_folder(&dir, key, cx);
                }
            }
        } else {
            self.listed = None;
            self.listing = None;
        }
        self.rank(cx);
    }

    /// Reads the typed folder without waiting for it.
    fn list_folder(&mut self, dir: &str, key: String, cx: &mut Context<Self>) {
        // The folder typed so far, read as it is written.
        let reading = self.source.list(&Location::parse(dir));
        let asked = key.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = reading.await;
            this.update(cx, |this, cx| {
                if this.listing.as_ref().is_some_and(|(k, _)| *k == asked) {
                    this.listing = None;
                }
                if let Ok(listed) = result {
                    this.cache.insert(asked.clone(), listed.entries.clone());
                    if completion::cache_key(&this.typed.parent_dir) == asked {
                        this.listed = Some((asked, listed.entries));
                        this.rank(cx);
                        cx.notify();
                    }
                }
            })
            .ok();
        });
        self.listing = Some((key, task));
    }

    /// Works out the suggestions for the typed text: at once for a small folder, on a background thread for a
    /// big one (ranking a hundred thousand names mustn't hold up a key press).
    fn rank(&mut self, cx: &mut Context<Self>) {
        self.rank_seq += 1;
        let seq = self.rank_seq;
        let show_hidden = state::settings(cx).show_hidden;
        let entries = self.listed.as_ref().map(|(_, e)| e.clone());
        let big = entries.as_ref().is_some_and(|e| e.len() > RANK_IN_BACKGROUND);
        if !big {
            self.ranking = None;
            let found = completion::suggest(&Ask {
                typed: &self.typed,
                entries: entries.as_deref(),
                drives: &self.seen.drives,
                known: &self.seen.known,
                show_hidden,
            });
            self.offer(found, cx);
            return;
        }
        let (typed, drives, known) = (self.typed.clone(), self.seen.drives.clone(), self.seen.known.clone());
        self.ranking = Some(cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move {
                    completion::suggest(&Ask {
                        typed: &typed,
                        entries: entries.as_deref(),
                        drives: &drives,
                        known: &known,
                        show_hidden,
                    })
                })
                .await;
            this.update(cx, |this, cx| {
                if this.rank_seq == seq {
                    this.offer(found, cx);
                    this.ranking = None;
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Lists `found`, the copied path above it. The highlight stays on its suggestion if that is still there.
    fn offer(&mut self, found: Vec<Suggestion>, cx: &App) {
        let highlighted = self.active.and_then(|i| self.suggestions.get(i)).cloned();
        self.suggestions = self.copied(cx).into_iter().chain(found).collect();
        self.active = highlighted.and_then(|item| self.suggestions.iter().position(|other| *other == item));
    }

    /// The copied path, offered until something is typed: then it isn't what is looked for.
    fn copied(&self, cx: &App) -> Option<Suggestion> {
        if *self.edit.read(cx).value() != Self::typed_path(&self.seen.location) {
            return None;
        }
        let aware = aware::try_shared(cx)?;
        aware.read(cx).copied_path(&self.seen.location).map(Suggestion::copied)
    }

    /// The clipboard may have been read: while the box is open, the copied path comes or goes.
    pub(super) fn copied_changed(&mut self, cx: &mut Context<Self>) {
        let offered = self.suggestions.first().filter(|item| item.look == Look::Copied);
        if self.editing && offered != self.copied(cx).as_ref() {
            self.rank(cx);
            cx.notify();
        }
    }

    /// Down: the next suggestion, round to the first.
    pub(super) fn suggestion_down(&mut self, cx: &mut Context<Self>) {
        let n = self.suggestions.len();
        if n == 0 {
            cx.propagate();
            return;
        }
        self.active = Some(self.active.map_or(0, |i| (i + 1) % n));
        cx.notify();
    }

    /// Up: the previous one, round to the last.
    pub(super) fn suggestion_up(&mut self, cx: &mut Context<Self>) {
        let n = self.suggestions.len();
        if n == 0 {
            cx.propagate();
            return;
        }
        self.active = Some(match self.active {
            Some(i) if i > 0 => i - 1,
            _ => n - 1,
        });
        cx.notify();
    }

    /// Tab: the highlighted suggestion (or the first that completes what the box says) goes into the box, a folder with
    /// a separator after it.
    pub(super) fn complete_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let first = self.suggestions.iter().find(|item| item.look != Look::Copied);
        let Some(item) = self.active.map_or(first, |i| self.suggestions.get(i)).cloned() else {
            cx.propagate();
            return;
        };
        let text = self.edit.read(cx).value();
        let next = completion::complete_with(&text, &item);
        self.edit.update(cx, |input, cx| {
            input.set_value(next, window, cx);
            input.focus(window, cx);
        });
        self.active = None;
        self.refresh_typed(cx);
        cx.notify();
    }
}
