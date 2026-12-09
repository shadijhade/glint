//! The list's keyboard: the arrows and pages, Enter, Escape, select all, and the menu key.

use super::pointer::layout_rows;
use super::{FileList, FileListEvent, OPEN_MANY_ASKS_ABOVE, ROW_HEIGHT};
use crate::explorer::{NavOptions, Rows, ViewMode};
use crate::kit::prelude::*;
use glint_model::entries::{FileEntry, is_archive_file, is_recycled};
use glint_model::grid::grid_move;
use glint_model::num::{nearest_f32, saturating_usize};
use glint_model::paths::into_text;
use std::time::Instant;

impl FileList {
    /// The pane's rows and where the keyboard is in them.
    fn rows_and_focus(&self, cx: &App) -> Option<(Rows, Option<usize>)> {
        let tab = self.explorer.read(cx).pane_tab(self.pane)?;
        let at = tab.selection.focus().and_then(|path| tab.rows.position_of(path));
        Some((tab.rows.clone(), at))
    }

    /// Rows that fit on screen, less one: how far `PageUp` and `PageDown` go.
    fn page(&self, window: &Window) -> usize {
        let viewport = self
            .scroll
            .0
            .borrow()
            .last_item_size
            .map_or_else(|| rems(25.).to_pixels(window.rem_size()), |size| size.item.height);
        let row = ROW_HEIGHT.to_pixels(window.rem_size());
        saturating_usize((f32::from(viewport) / f32::from(row)).floor())
            .saturating_sub(1)
            .max(1)
    }

    /// Escape: the filter goes, and a search's results with it; failing that, the selection; failing that, nothing.
    fn on_escape(&mut self, cx: &mut Context<Self>) {
        let (tab, searching, filtering, selected) = {
            let Some(tab) = self.explorer.read(cx).pane_tab(self.pane) else {
                return;
            };
            (
                tab.id,
                tab.find.is_some(),
                !tab.filter.is_empty(),
                !tab.selection.is_empty(),
            )
        };
        if searching || filtering {
            // The filter goes, and a search's results with it.
            self.explorer.update(cx, |explorer, cx| explorer.clear_find_in(tab, cx));
        } else if selected {
            self.explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
        } else {
            return;
        }
        cx.stop_propagation();
    }

    /// The keys that move through the list and choose in it. Everything with a binding in `FileList`'s
    /// context (Enter, Ctrl+A, F2…) is an action instead; Alt keys belong to the workspace.
    pub(super) fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The rename box has its keys.
        if self.rename.is_some() {
            return;
        }
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        if modifiers.alt {
            return;
        }
        let ctrl = modifiers.control || modifiers.platform;
        let key = keystroke.key.as_str();
        // The menu key (Shift+F10 is an action of its own).
        if key == "menu" {
            self.keyboard_menu(window, cx);
            cx.stop_propagation();
            return;
        }
        let Some((rows, at)) = self.rows_and_focus(cx) else {
            return;
        };

        // Arrows, Home, End, PageUp, PageDown: with Shift they extend from the anchor; with Ctrl they only
        // move the cursor; alone they select the row they land on.
        let dom_key = match key {
            "up" => "ArrowUp",
            "down" => "ArrowDown",
            "left" => "ArrowLeft",
            "right" => "ArrowRight",
            "pageup" => "PageUp",
            "pagedown" => "PageDown",
            "home" => "Home",
            "end" => "End",
            _ => "",
        };
        if let Some(to) = grid_move(
            dom_key,
            at.map_or(-1, |i| i64::try_from(i).unwrap_or(i64::MAX)),
            rows.len(),
            1,
            self.page(window),
        ) {
            self.go(&rows, to, modifiers.shift, ctrl, cx);
            cx.stop_propagation();
            return;
        }
        // The columns view: Left goes to the folder above (this one selected there), Right into the focused
        // folder. The keys are the arrows themselves, whichever way the interface reads.
        if matches!(key, "left" | "right") && !ctrl && !modifiers.shift {
            let in_columns = self
                .explorer
                .read(cx)
                .pane_tab(self.pane)
                .is_some_and(|tab| tab.view == ViewMode::Columns);
            if in_columns {
                if key == "left" {
                    self.explorer.update(cx, |explorer, cx| explorer.go_up(cx).detach());
                } else if let Some(entry) = at.and_then(|i| rows.get(i)).filter(|entry| entry.dir) {
                    // A tab's folder is text.
                    let path = into_text(entry.path.clone());
                    self.explorer
                        .update(cx, |explorer, cx| explorer.navigate(path, NavOptions::default(), cx));
                }
                cx.stop_propagation();
                return;
            }
        }
        if ctrl {
            // Ctrl+Space adds the focused item to the selection, or takes it out.
            if key == "space"
                && let Some(path) = at.and_then(|i| rows.get(i)).map(|entry| entry.path.clone())
            {
                self.explorer
                    .update(cx, |explorer, cx| explorer.toggle_selected(&path, cx));
                cx.stop_propagation();
            }
            return;
        }
        if key == "escape" {
            self.on_escape(cx);
            return;
        }
        // Type-ahead: a printable key (not Space, which previews) jumps to the next name starting with what
        // was typed.
        let typed = keystroke
            .key_char
            .as_deref()
            .filter(|text| text.chars().count() == 1 && key != "space")
            .map(str::to_lowercase);
        if let Some(letter) = typed {
            let jump = self.typeahead.press(&letter, Instant::now(), at, rows.len(), |i| {
                rows.get(i).map(|e| e.lower.as_str())
            });
            if let Some(path) = jump.and_then(|i| rows.get(i)).map(|entry| entry.path.clone()) {
                self.explorer
                    .update(cx, |explorer, cx| explorer.select_only(Some(&path), cx));
            }
            cx.stop_propagation();
        }
    }

    /// The cursor goes to row `to` (`go`).
    fn go(&mut self, rows: &Rows, to: usize, shift: bool, ctrl: bool, cx: &mut Context<Self>) {
        let Some(path) = rows.get(to).map(|entry| entry.path.clone()) else {
            return;
        };
        self.explorer.update(cx, |explorer, cx| {
            if shift {
                explorer.select_range(rows, to, ctrl, cx);
            } else if ctrl {
                // Ctrl+arrows move the cursor without selecting.
                explorer.set_focus(Some(&path), None, cx);
            } else {
                explorer.select_only(Some(&path), cx);
            }
        });
    }

    /// Enter: opens what is selected. Several files open one by one; more than ten ask first.
    pub(super) fn open_selected(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.explorer.read(cx).pane_tab(self.pane) else {
            return;
        };
        let chosen: Vec<FileEntry> = tab.rows.chosen(&tab.selection).into_iter().cloned().collect();
        // Enter closes the preview that Space opened.
        let many = chosen.len() > 1;
        let files: Vec<FileEntry> = chosen.iter().filter(|e| !e.dir).cloned().collect();
        self.explorer.update(cx, |explorer, _| explorer.quick_look = false);
        if chosen.is_empty() {
            return;
        }
        if !many || files.is_empty() {
            let first = chosen[0].clone();
            self.explorer
                .update(cx, |explorer, cx| explorer.open_entry(&first, cx).detach());
        } else if files.len() > OPEN_MANY_ASKS_ABOVE {
            cx.emit(FileListEvent::ConfirmOpenMany {
                paths: files.into_iter().map(|e| e.path).collect(),
            });
        } else {
            self.explorer.update(cx, |explorer, cx| {
                for file in &files {
                    explorer.open_entry(file, cx).detach();
                }
            });
        }
    }

    /// Ctrl+Enter: each selected folder (and archive) in a new tab.
    pub(super) fn open_in_tabs(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.explorer.read(cx).pane_tab(self.pane) else {
            return;
        };
        let paths: Vec<String> = tab
            .rows
            .chosen(&tab.selection)
            .into_iter()
            .filter(|e| (e.dir || is_archive_file(e)) && !is_recycled(e))
            // A tab's folder is text.
            .map(|e| into_text(e.path.clone()))
            .collect();
        self.explorer.update(cx, |explorer, cx| {
            for path in &paths {
                explorer.open_in_new_tab(path, cx);
            }
        });
    }

    /// Ctrl+A.
    pub(super) fn select_all(&mut self, cx: &mut Context<Self>) {
        let Some(rows) = self.explorer.read(cx).pane_tab(self.pane).map(|tab| tab.rows.clone()) else {
            return;
        };
        self.explorer.update(cx, |explorer, cx| explorer.select_all(&rows, cx));
    }

    /// The menu key and Shift+F10: the menu of what is selected, at the focused item, else the folder's. The workspace
    /// puts it up where `at` says: the focused row's bottom-start corner, inset a little (1.5 rem, `left + 24`), else
    /// near the list's top (`top + 8`).
    pub(super) fn keyboard_menu(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some((target, line)) = self.explorer.read(cx).pane_tab(self.pane).map(|tab| {
            let focused = tab
                .selection
                .focus()
                .and_then(|focus| tab.rows.position_of(focus))
                .and_then(|at| tab.rows.get(at).map(|entry| (entry.path.clone(), at)));
            match focused {
                Some((path, at)) => (Some(path), Some(layout_rows::line_of_row(&tab.rows, at))),
                None => (None, None),
            }
        }) else {
            return;
        };
        let area = self.area.get();
        let at = (area.size.width > px(0.)).then(|| {
            let inset = space(6.).to_pixels(window.rem_size());
            let x = if crate::i18n::is_rtl() {
                area.right() - inset
            } else {
                area.origin.x + inset
            };
            let y = match line {
                Some(line) => {
                    let row = ROW_HEIGHT.to_pixels(window.rem_size());
                    // The bottom of the row, kept inside the list.
                    let bottom = area.origin.y + row * (nearest_f32(line) + 1.) - px(self.scroll_top());
                    bottom.clamp(area.origin.y, area.bottom())
                }
                None => area.origin.y + space(2.).to_pixels(window.rem_size()),
            };
            point(x, y)
        });
        cx.emit(FileListEvent::ContextMenu {
            target,
            at,
            shift: false,
        });
    }
}
