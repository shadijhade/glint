//! What the keyboard does on the grid: a key no binding took, Enter, Ctrl+Enter and the menu key.

use super::{
    Context, FileEntry, FileGrid, FileGridEvent, Instant, KeyDownEvent, OPEN_AT_MOST, Path, Window, grid_move, i18n,
    is_archive_file, is_recycled, nearest_f32, point, px, saturating_usize,
};
use crate::components::cursor::cursor_move;
use glint_model::location::Location;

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
            let layout = self.layout_now();
            let at = Self::focus_index(&rows, &selection);
            let rows_on_screen = (f32::from(self.body.get().size.height) / layout.row_height.max(1.0)).floor();
            // One row of tiles less than the screen holds (at least one).
            let page = saturating_usize(rows_on_screen).saturating_sub(1).max(1);
            if let Some(to) = grid_move(step, at, rows.len(), layout.cols, page) {
                cx.stop_propagation();
                let Some(path) = rows.get(to).map(|entry| entry.path.clone()) else {
                    return;
                };
                // Arrows select; with Shift they extend from the anchor; with Ctrl they only move the cursor.
                if modifiers.shift {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_range(&rows, to, ctrl, cx));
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
            // Ctrl+Space: the focused item in or out of the selection.
            ("space", true, false) => {
                if let Some(focus) = selection.focus().map(Path::to_path_buf) {
                    cx.stop_propagation();
                    self.explorer
                        .update(cx, |explorer, cx| explorer.toggle_selected(&focus, cx));
                }
            }
            // Escape clears the filter, else the selection.
            ("escape", false, false) => {
                let searching = self
                    .explorer
                    .read(cx)
                    .pane_tab(self.pane)
                    .filter(|tab| tab.find.is_some() || !tab.filter.is_empty())
                    .map(|tab| tab.id);
                if let Some(tab) = searching {
                    cx.stop_propagation();
                    // The filter goes, and a search's results end with it.
                    self.explorer.update(cx, |explorer, cx| explorer.clear_find_in(tab, cx));
                } else if !selection.is_empty() {
                    cx.stop_propagation();
                    self.explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
                }
            }
            // Type-ahead: jump to the next name starting with what was typed; one letter repeated cycles.
            _ if !ctrl && !modifiers.alt => {
                let typed = keystroke
                    .key_char
                    .as_deref()
                    .filter(|text| text.chars().count() == 1 && *text != " ");
                if let Some(typed) = typed {
                    let at = Self::focus_index(&rows, &selection);
                    if let Some(found) = self.type_ahead.find(typed, Instant::now(), at, &rows) {
                        cx.stop_propagation();
                        if let Some(path) = rows.get(found).map(|entry| entry.path.clone()) {
                            self.explorer
                                .update(cx, |explorer, cx| explorer.select_only(Some(&path), cx));
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Enter: open what is selected. One item opens as a click would; several open the files among them (or the first
    /// folder, if there are none), and many ask first.
    pub(super) fn open_selected(&mut self, cx: &mut Context<Self>) {
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let chosen: Vec<FileEntry> = if selection.len() == 1 {
            selection
                .iter()
                .next()
                .and_then(|path| rows.position_of(path))
                .and_then(|i| rows.get(i).cloned())
                .into_iter()
                .collect()
        } else {
            rows.iter()
                .filter(|entry| selection.contains(&entry.path))
                .cloned()
                .collect()
        };
        if chosen.len() == 1 {
            self.open(&chosen[0], cx);
            return;
        }
        let files: Vec<&FileEntry> = chosen.iter().filter(|entry| !entry.dir).collect();
        if files.is_empty() {
            if let Some(first) = chosen.first() {
                self.open(first, cx);
            }
            return;
        }
        if files.len() > OPEN_AT_MOST {
            cx.emit(FileGridEvent::OpenMany {
                paths: files.iter().map(|entry| entry.path.clone()).collect(),
            });
            return;
        }
        for entry in files {
            self.open(entry, cx);
        }
    }

    fn open(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.open_entry(entry, cx).detach());
    }

    /// Ctrl+Enter: each selected folder (and archive) in a new tab.
    pub(super) fn open_selected_in_tabs(&mut self, cx: &mut Context<Self>) {
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let folders: Vec<Location> = rows
            .iter()
            .filter(|entry| selection.contains(&entry.path))
            .filter(|entry| (entry.dir || is_archive_file(entry)) && !is_recycled(entry))
            .map(|entry| Location::from_path(entry.path.clone()))
            .collect();
        self.explorer.update(cx, |explorer, cx| {
            for folder in folders {
                explorer.open_in_new_tab(folder, cx);
            }
        });
    }

    /// Shift+F10 or the menu key: the menu of what is selected, at the focused tile's bottom-start corner (the
    /// bottom left in English, the bottom right in Arabic), kept inside the body.
    pub(super) fn keyboard_menu(&mut self, cx: &mut Context<Self>) {
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let Some(at) = Self::focus_index(&rows, &selection) else {
            return;
        };
        let (Some(entry), Some(metrics)) = (rows.get(at), self.metrics) else {
            return;
        };
        let cols = metrics.cols.max(1);
        let (row, col) = (at / cols, at % cols);
        let body = self.body.get();
        // The tile's start edge, from the body's start edge (its left, or its right in Arabic).
        let along = metrics.pad + nearest_f32(col) * metrics.col_w + metrics.inset;
        let x = if i18n::is_rtl() {
            f32::from(body.origin.x) + metrics.content_w - along
        } else {
            f32::from(body.origin.x) + along
        };
        let (top, bottom) = (f32::from(body.origin.y), f32::from(body.origin.y + body.size.height));
        let y =
            (top + nearest_f32(row + 1) * metrics.row_height - metrics.inset - self.scroll_top()).clamp(top, bottom);
        cx.emit(FileGridEvent::ContextMenu {
            path: entry.path.clone(),
            position: point(px(x), px(y)),
            shift: false,
        });
    }
}
