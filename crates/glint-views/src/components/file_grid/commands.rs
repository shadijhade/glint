//! What the keyboard does on the grid: a key no binding took, Enter, Ctrl+Enter and the menu key.

use super::{Context, FileGrid, FileGridEvent, KeyDownEvent, Metrics, Path, Rows, Selection, Window, i18n, point, px};
use crate::components::cursor::cursor_move;
use crate::components::group_titles;
use crate::components::type_ahead;
use crate::theme;
use glint_model::num::nearest_f32;

impl FileGrid {
    /// A key that no binding took: the keys the grid and the list share.
    pub(super) fn key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        // The rename box has its keys: the arrows and letters typed there move no tile.
        if self.is_renaming() {
            return;
        }
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let ctrl = modifiers.control || modifiers.platform;
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };

        // The arrows, the pages, Home and End.
        if !modifiers.alt
            && let Some(step) = cursor_move(&keystroke.key, i18n::is_rtl())
        {
            // Another item may have come or gone since they were laid out.
            let tiling = self.metrics.as_ref().map(|metrics| metrics.tiling.counting(rows.len()));
            let at = Self::focus_index(&rows, &selection);
            let view = f32::from(self.body.get().size.height);
            let along = self.photos.along(selection.focus());
            if let Some((to, along)) = tiling.and_then(|tiling| tiling.step(step, at, view, along)) {
                cx.stop_propagation();
                let Some(path) = rows.get(to).map(|entry| entry.path.clone()) else {
                    return;
                };
                self.photos.goes_along(&path, along);
                // Arrows select; with Shift they extend from the anchor; with Ctrl they only move the cursor.
                if modifiers.shift {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_range(&rows, to, ctrl, cx));
                } else if rows.folded_at(to).is_some() {
                    // The title of a folded group: nothing is selected, or with Ctrl what was.
                    self.explorer
                        .update(cx, |explorer, cx| explorer.focus_folded(to, ctrl, cx));
                } else if ctrl {
                    // Only the cursor moves; the view follows it when it is drawn.
                    self.explorer
                        .update(cx, |explorer, cx| explorer.set_focus(Some(path.as_path()), None, cx));
                } else {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_only(Some(path.as_path()), cx));
                }
            }
            return;
        }

        match (keystroke.key.as_str(), ctrl, modifiers.alt) {
            // Ctrl+Space: the focused item in or out of the selection, or all of a folded group.
            ("space", true, false) => {
                let at = Self::focus_index(&rows, &selection);
                if let Some(folded) = at.filter(|&at| rows.folded_at(at).is_some()) {
                    cx.stop_propagation();
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_group(&rows, folded, true, cx));
                    return;
                }
                if let Some(focus) = selection.focus().map(Path::to_path_buf) {
                    cx.stop_propagation();
                    self.explorer
                        .update(cx, |explorer, cx| explorer.toggle_selected(&focus, cx));
                }
            }
            // Escape turns down what Do the rest offers, else clears the filter, else the selection, which is the answer
            // in a program's dialog and stays there.
            ("escape", false, false) => {
                let shown = self.explorer.read(cx).pane_tab(self.pane).map(|tab| tab.id);
                let searching = self
                    .explorer
                    .read(cx)
                    .pane_tab(self.pane)
                    .filter(|tab| tab.find.is_some() || !tab.filter.is_empty())
                    .map(|tab| tab.id);
                let explorer = self.explorer.clone();
                if shown.is_some_and(|tab| explorer.update(cx, |explorer, cx| explorer.drop_rest(tab, cx))) {
                    cx.stop_propagation();
                } else if let Some(tab) = searching {
                    cx.stop_propagation();
                    // The filter goes, and a search's results end with it.
                    self.explorer.update(cx, |explorer, cx| explorer.clear_find_in(tab, cx));
                } else if !selection.is_empty() && self.explorer.read(cx).choosing().is_none() {
                    cx.stop_propagation();
                    self.explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
                }
            }
            // It runs no command now, so it is only a part of the name being typed.
            ("space", false, false) => self.space(cx),
            // The key goes on to Windows, which puts an accent and its letter together.
            _ if !ctrl && !modifiers.alt => {
                if let Some(letter) = type_ahead::letter(event) {
                    self.type_on(&letter, &rows, &selection, cx);
                }
            }
            _ => {}
        }
    }

    /// Type-ahead: jump to the next name with what was typed; one letter repeated cycles.
    fn type_on(&mut self, typed: &str, rows: &Rows, selection: &Selection, cx: &mut Context<Self>) {
        let at = Self::focus_index(rows, selection);
        let found = self.type_ahead.update(cx, |ahead, cx| ahead.typed(typed, at, rows, cx));
        if let Some(path) = found.and_then(|found| rows.get(found)).map(|entry| entry.path.clone()) {
            self.explorer
                .update(cx, |explorer, cx| explorer.select_only(Some(&path), cx));
        }
    }

    /// Space: a part of the name being typed, or else what it runs, which is the window's Quick Look at first. On the title
    /// of a folded group with nothing selected it unfolds that.
    pub(super) fn space(&mut self, cx: &mut Context<Self>) {
        match self.snapshot(cx) {
            Some((rows, selection)) if self.type_ahead.read(cx).takes_space(&rows, cx) => {
                self.type_on(" ", &rows, &selection, cx);
            }
            _ if group_titles::space_unfolds(&self.explorer, cx) => {}
            _ => cx.propagate(),
        }
    }

    /// Enter: opens what is selected, or the folded group whose title the keyboard is on.
    pub(super) fn open_selected(&mut self, cx: &mut Context<Self>) {
        self.explorer.update(cx, |explorer, cx| {
            if !explorer.open_folded(cx) {
                explorer.open_selection(self.pane, cx);
            }
        });
    }

    /// Ctrl+Enter: each selected folder (and archive) in a new tab.
    pub(super) fn open_selected_in_tabs(&mut self, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.open_selection_in_tabs(self.pane, cx));
    }

    /// Shift+F10 or the menu key: the menu of what is selected, at the focused tile's bottom-start corner (the
    /// bottom left in English, the bottom right in Arabic), kept inside the body. With no tile focused, at the first one
    /// selected; with nothing selected, the folder's.
    pub(super) fn keyboard_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let first = || rows.iter().position(|entry| selection.contains(&entry.path));
        let Some(at) = Self::focus_index(&rows, &selection).or_else(first) else {
            // The folder's own menu, near the top of the tiles.
            let (body, rem) = (self.body.get(), theme::rem_size(cx));
            let start = if i18n::is_rtl() {
                body.right() - rem * 1.5
            } else {
                body.left() + rem * 1.5
            };
            let position = point(start, body.top() + rem * 0.5);
            cx.emit(FileGridEvent::BackgroundContextMenu { position, shift: false });
            return;
        };
        let body = self.body.get();
        // On the title of a folded group it is the group's, under that.
        if let Some(header) = rows.folded_at(at) {
            let title = self.metrics.as_ref().and_then(|metrics| metrics.tiling.band(at));
            let Some((begins, height)) = title else { return };
            let rem = theme::rem_size(cx);
            let start = if i18n::is_rtl() {
                body.right() - rem * 1.5
            } else {
                body.left() + rem * 1.5
            };
            let under = body.top() + px(nearest_f32(begins) + height - self.scroll_top());
            let at = point(start, under.clamp(body.top(), body.bottom()));
            group_titles::open_menu(self, header, at, window, cx);
            return;
        }
        let tile = |metrics: &Metrics| metrics.tile_in(at, body, self.scroll_top());
        let (Some(entry), Some(tile)) = (rows.get(at), self.metrics.as_ref().and_then(tile)) else {
            return;
        };
        let start = if i18n::is_rtl() { tile.right() } else { tile.left() };
        cx.emit(FileGridEvent::ContextMenu {
            path: entry.path.clone(),
            position: point(start, tile.bottom().clamp(body.top(), body.bottom())),
            shift: false,
        });
    }
}
