//! The list's keyboard: the arrows and pages, Enter, Escape, select all, and the menu key.

use super::pointer::layout_rows;
use super::{FileList, FileListEvent, ROW_HEIGHT};
use crate::components::cursor::cursor_move;
use crate::components::group_titles;
use crate::components::type_ahead;
use crate::explorer::{NavOptions, Rows, ViewMode};
use crate::kit::prelude::*;
use glint_model::grid::grid_move;
use glint_model::location::Location;
use glint_model::num::{nearest_f32, saturating_usize};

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

    /// Escape: the names Do the rest offers go; failing that, the filter, and a search's results with it; failing that,
    /// the selection; failing that, nothing. In a window that answers a program's dialog the selection stays: it is the
    /// answer, and Escape cancels the dialog.
    fn on_escape(&mut self, cx: &mut Context<Self>) {
        let (tab, searching, filtering, selected) = {
            let Some(tab) = self.explorer.read(cx).pane_tab(self.pane) else {
                return;
            };
            (
                tab.id,
                tab.find.is_some(),
                !tab.filter.is_empty(),
                !tab.selection.is_empty() && self.explorer.read(cx).choosing().is_none(),
            )
        };
        // What Do the rest offers goes before anything else: it came last.
        if self.explorer.update(cx, |explorer, cx| explorer.drop_rest(tab, cx)) {
            cx.stop_propagation();
            return;
        }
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
        let Some((rows, at)) = self.rows_and_focus(cx) else {
            return;
        };

        // Arrows, Home, End, PageUp, PageDown: with Shift they extend from the anchor; with Ctrl they only
        // move the cursor; alone they select the row they land on.
        // A folded group is one place among them: its title.
        let step = cursor_move(key, crate::i18n::is_rtl());
        let from = at.map(|at| rows.stop_of(at));
        if let Some(to) = step.and_then(|step| grid_move(step, from, rows.stops(), 1, self.page(window))) {
            self.go(&rows, rows.row_at_stop(to), modifiers.shift, ctrl, cx);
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
                    let folder = Location::from_path(entry.path.clone());
                    self.explorer
                        .update(cx, |explorer, cx| explorer.navigate(folder, NavOptions::default(), cx));
                }
                cx.stop_propagation();
                return;
            }
            if let Some(at) = at.filter(|_| rows.is_grouped())
                && self.fold_at(&rows, at, (key == "left") != crate::i18n::is_rtl(), cx)
            {
                cx.stop_propagation();
                return;
            }
        }
        // The columns that don't fit: Left and Right go to the next, with Ctrl past the groups' folding.
        if matches!(key, "left" | "right")
            && !modifiers.shift
            && self.step_across((key == "right") != crate::i18n::is_rtl(), window, cx)
        {
            cx.stop_propagation();
            return;
        }
        if ctrl {
            // Ctrl+Space adds the focused item to the selection, or takes it out: all of a folded group.
            if key == "space"
                && let Some(folded) = at.filter(|&at| rows.folded_at(at).is_some())
            {
                self.explorer
                    .update(cx, |explorer, cx| explorer.select_group(&rows, folded, true, cx));
                cx.stop_propagation();
            } else if key == "space"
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
        // It runs no command now, so it is only that.
        if key == "space" {
            self.space(cx);
            return;
        }
        // A printable key goes on to Windows, which puts an accent and its letter together.
        if let Some(letter) = type_ahead::letter(event) {
            self.type_on(&letter, at, &rows, cx);
        }
    }

    /// Left folds the group of the row `at`, and Right unfolds it, as in a tree. In Arabic it is the other way round. False
    /// where the group is so already.
    fn fold_at(&mut self, rows: &Rows, at: usize, folds: bool, cx: &mut Context<Self>) -> bool {
        let Some(header) = rows.header_of(at).filter(|header| header.folded != folds) else {
            return false;
        };
        self.explorer.update(cx, |explorer, cx| {
            if folds {
                explorer.fold_group(explorer.pane_tab_id(self.pane), &header.key, true, cx);
            } else {
                explorer.open_folded(cx);
            }
        });
        true
    }

    /// Type-ahead: `typed` jumps to the next name with what was typed.
    fn type_on(&mut self, typed: &str, at: Option<usize>, rows: &Rows, cx: &mut Context<Self>) {
        let jump = self.typeahead.update(cx, |ahead, cx| ahead.typed(typed, at, rows, cx));
        if let Some(path) = jump.and_then(|i| rows.get(i)).map(|entry| entry.path.clone()) {
            self.explorer
                .update(cx, |explorer, cx| explorer.select_only(Some(&path), cx));
        }
    }

    /// Space: a part of the name being typed, or else what it runs, which is the window's Quick Look at first. On the title
    /// of a folded group with nothing selected it unfolds that.
    pub(super) fn space(&mut self, cx: &mut Context<Self>) {
        match self.rows_and_focus(cx) {
            Some((rows, at)) if self.typeahead.read(cx).takes_space(&rows, cx) => self.type_on(" ", at, &rows, cx),
            _ if group_titles::space_unfolds(&self.explorer, cx) => {}
            _ => cx.propagate(),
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
            } else if rows.folded_at(to).is_some() {
                // The title of a folded group: nothing is selected, or with Ctrl what was.
                explorer.focus_folded(to, ctrl, cx);
            } else if ctrl {
                // Ctrl+arrows move the cursor without selecting.
                explorer.set_focus(Some(&path), None, cx);
            } else {
                explorer.select_only(Some(&path), cx);
            }
        });
    }

    /// Enter: opens what is selected, or the folded group whose title the keyboard is on.
    pub(super) fn open_selected(&mut self, cx: &mut Context<Self>) {
        self.explorer.update(cx, |explorer, cx| {
            if explorer.open_folded(cx) {
                return;
            }
            // Enter closes the preview that Space opened.
            explorer.set_quick_look(false, cx);
            explorer.open_selection(self.pane, cx);
        });
    }

    /// Ctrl+Enter: each selected folder (and archive) in a new tab.
    pub(super) fn open_in_tabs(&mut self, cx: &mut Context<Self>) {
        self.explorer
            .update(cx, |explorer, cx| explorer.open_selection_in_tabs(self.pane, cx));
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
    pub(super) fn keyboard_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
        // On the title of a folded group it is the group's.
        let focused = self.rows_and_focus(cx);
        let folded = focused.and_then(|(rows, on)| rows.folded_at(on?).cloned());
        if let (Some(header), Some(at)) = (folded, at) {
            group_titles::open_menu(self, &header, at, window, cx);
            return;
        }
        cx.emit(FileListEvent::ContextMenu {
            target,
            at,
            shift: false,
        });
    }
}
