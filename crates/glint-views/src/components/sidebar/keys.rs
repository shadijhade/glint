//! The sidebar's keyboard: the arrows between rows and along a line, Home and End, and opening and closing the
//! tree's folders.

use super::Sidebar;
use super::rows::Row;
use crate::components::cursor::asks_for_menu;
use crate::components::menus;
use crate::kit::prelude::*;
use crate::{actions, shortcuts};
use std::path::PathBuf;

/// The files' action that `key` has on the sidebar's rows too, as in File Explorer. Enter, Space and Delete are the rows'
/// own, whatever they do in the files.
fn from_the_files(key: &Keystroke) -> Option<Box<dyn Action>> {
    if matches!(key.key.as_str(), "enter" | "space" | "delete") && !key.modifiers.modified() {
        return None;
    }
    shortcuts::in_files(key).filter(|action| {
        let action = action.as_any();
        action.is::<actions::BackOrUp>()
            || action.is::<actions::Paste>()
            || action.is::<actions::Undo>()
            || action.is::<actions::Redo>()
            || action.is::<actions::Properties>()
    })
}

impl Sidebar {
    /// The sidebar's keys for its places and the tree's folders: Up and Down move between rows, the key toward the end
    /// of the line opens a folder (or goes into it) and the key toward the start closes it (or goes up to its parent).
    /// In the mirrored (Arabic) interface those two swap, as in any mirrored tree. The arrows also reach saved
    /// searches, the add button and the This PC title, Home and End jump, Enter and Space do what a click does, and go to a
    /// folder of the tree, which a click only opens in the tree. Ctrl+Enter opens a place in a new tab, Shift+Enter
    /// starts a pinned program once more, and Delete takes a saved search out. With Alt+Shift, Up and Down put a section or a pinned place elsewhere. Escape ends editing the
    /// sidebar. Backspace, Paste, Undo and Redo act on the folder shown, and Properties are of the row's own folder where it
    /// has one. What is done to the row the keyboard is on is not done from a button beside the rows, which has Enter and
    /// Space for itself: Up, Down, Home and End lead from it back to the rows.
    pub(super) fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = event.keystroke.modifiers;
        let on_rows = self.focus.is_focused(window);
        if m == Modifiers::alt() | Modifiers::shift() {
            let down = match event.keystroke.key.as_str() {
                "down" => true,
                "up" => false,
                _ => return,
            };
            if on_rows && self.move_row(down, window, cx) {
                cx.stop_propagation();
            }
            return;
        }
        if m == Modifiers::control() && event.keystroke.key == "enter" && on_rows {
            if let Some(ix) = self.cursor {
                self.open_in_new_tab(ix, window, cx);
            }
            cx.stop_propagation();
            return;
        }
        // Not in the binding table: a text box in the sidebar has its own use for these keys.
        if let Some(action) = from_the_files(&event.keystroke).filter(|_| on_rows) {
            let is_properties = action.as_any().is::<actions::Properties>();
            match self.at_keyboard().filter(|_| is_properties) {
                Some(path) => menus::show_properties(vec![path], window, cx),
                None => window.dispatch_action(action, cx),
            }
            cx.stop_propagation();
            return;
        }
        if m.control || m.alt || m.platform || m.function {
            return;
        }
        // An open menu has these keys for itself.
        let has_menu = self.row_menu.is_some() || self.workspace_menu.is_some();
        if !on_rows && !has_menu && matches!(event.keystroke.key.as_str(), "up" | "down" | "home" | "end") {
            window.focus(&self.focus, cx);
        }
        let rtl = crate::i18n::is_rtl();
        let handled = match event.keystroke.key.as_str() {
            _ if on_rows && asks_for_menu(&event.keystroke) => self.keyboard_menu(window, cx),
            "down" => self.step(1, cx),
            "up" => self.step(-1, cx),
            "home" => self.jump(false, cx),
            "end" => self.jump(true, cx),
            // Along a line of tiles, dots or chips; else into and out of the tree.
            "right" | "left" if on_rows => {
                if (event.keystroke.key == "left") == rtl {
                    self.along(1, cx) || self.expand(cx)
                } else {
                    self.along(-1, cx) || self.collapse(cx)
                }
            }
            "enter" | "space" if on_rows => match self.cursor {
                Some(ix) => {
                    if m.shift && matches!(self.rows.get(ix), Some(Row::Place(place)) if place.is_file()) {
                        self.click_with_shift(ix, window, cx);
                    } else {
                        self.activate(ix, cx);
                    }
                    true
                }
                None => false,
            },
            "escape" if self.editing => {
                self.set_editing(false, cx);
                true
            }
            "delete" if on_rows => match self.cursor {
                Some(ix) if matches!(self.rows.get(ix), Some(Row::Search(_))) => {
                    self.remove_search(ix, window, cx);
                    true
                }
                _ => false,
            },
            _ => false,
        };
        if handled {
            cx.stop_propagation();
        }
    }

    /// The folder, drive or file of the row that the keyboard is on. A click on a folder of the tree only unfolds it, so it
    /// need not be the folder shown. None on a row without one that has properties: a tag, This PC, a server on its own.
    pub(super) fn at_keyboard(&self) -> Option<PathBuf> {
        let at = match self.rows.get(self.cursor?)? {
            Row::Place(place) => &place.location,
            Row::Folder(folder) => &folder.location,
            _ => return None,
        };
        (at.is_folder_path() && at.keeper().is_none()).then(|| at.to_path_buf())
    }

    /// The rows the keyboard can land on, line by line (lines with none left out).
    fn stops(&self) -> Vec<Vec<usize>> {
        self.lines
            .iter()
            .map(|line| {
                let mut cells = line.rows();
                cells.retain(|&ix| self.rows.get(ix).is_some_and(Row::focusable));
                cells
            })
            .filter(|cells| !cells.is_empty())
            .collect()
    }

    /// Where the keyboard is among [`Sidebar::stops`]: the line, and the place in it.
    fn stop_at(&self, stops: &[Vec<usize>]) -> Option<(usize, usize)> {
        let cursor = self.cursor?;
        stops
            .iter()
            .enumerate()
            .find_map(|(line, cells)| cells.iter().position(|&ix| ix == cursor).map(|cell| (line, cell)))
    }

    /// Moves the keyboard `delta` lines away: to the tile in the same half of a line of tiles, else to the line's
    /// first row. Where every row has a line to itself that is the next row, as it always was.
    fn step(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let stops = self.stops();
        let Some(last) = stops.len().checked_sub(1) else {
            return false;
        };
        let tile = |ix: usize| matches!(self.rows.get(ix), Some(Row::Place(p)) if p.tile);
        let to = match self.stop_at(&stops) {
            None if delta > 0 => stops[0][0],
            None => stops[last][0],
            Some((line, cell)) => {
                let next = line.saturating_add_signed(delta).min(last);
                let cells = &stops[next];
                if next == line {
                    stops[line][cell]
                } else if tile(stops[line][cell]) && tile(cells[0]) {
                    cells[cell.min(cells.len() - 1)]
                } else {
                    cells[0]
                }
            }
        };
        self.set_cursor(Some(to), cx);
        true
    }

    /// Moves the keyboard along its line (`delta` 1 is toward the end), where the line has another row that way
    /// to land on. False where it has none: Left and Right then mean what they mean on a line of one (Left on the
    /// tags' title folds them).
    fn along(&mut self, delta: isize, cx: &mut Context<Self>) -> bool {
        let stops = self.stops();
        let Some((line, cell)) = self.stop_at(&stops) else {
            return false;
        };
        let cells = &stops[line];
        let to = cell.saturating_add_signed(delta).min(cells.len() - 1);
        if to == cell {
            return false;
        }
        self.set_cursor(Some(cells[to]), cx);
        true
    }

    /// Moves the keyboard to the first or last focusable row.
    fn jump(&mut self, last: bool, cx: &mut Context<Self>) -> bool {
        let mut stops = (0..self.rows.len()).filter(|&i| self.rows[i].focusable());
        let to = if last { stops.next_back() } else { stops.next() };
        self.set_cursor(to, cx);
        to.is_some()
    }

    pub(super) fn set_cursor(&mut self, to: Option<usize>, cx: &mut Context<Self>) {
        self.cursor = to;
        if let Some(ix) = to {
            self.list.scroll_to_reveal_item(self.line_of(ix));
        }
        cx.notify();
    }

    /// Opens the folder the keyboard is on, or goes into it when it is open (Right in English).
    fn expand(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(ix) = self.cursor else {
            return false;
        };
        let Some(row) = self.rows.get(ix) else {
            return false;
        };
        // A folded section's title: its section opens.
        if let Row::Heading { section, folded, .. } = row {
            let (section, folded) = (*section, *folded);
            if folded == Some(true) {
                self.toggle_fold(section, cx);
            }
            return folded.is_some();
        }
        let Some(folder) = row.tree_path().cloned() else {
            return false;
        };
        if row.is_leaf() {
            return false;
        }
        if !row.is_open() {
            self.toggle_folder(&folder, Some(true), cx);
        } else if matches!(self.rows.get(ix + 1), Some(Row::Folder(f)) if f.parent.same(&folder)) {
            self.set_cursor(Some(ix + 1), cx);
        }
        true
    }

    /// Closes the folder the keyboard is on, or goes up to the folder it is in (Left in English).
    fn collapse(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(ix) = self.cursor else {
            return false;
        };
        let Some(row) = self.rows.get(ix) else {
            return false;
        };
        // An open section's title: its section folds.
        if let Row::Heading { section, folded, .. } = row {
            let (section, folded) = (*section, *folded);
            if folded == Some(false) {
                self.toggle_fold(section, cx);
            }
            return folded.is_some();
        }
        let Some(folder) = row.tree_path().cloned() else {
            return false;
        };
        if row.is_open() {
            self.toggle_folder(&folder, Some(false), cx);
        } else if let Row::Folder(f) = row {
            let parent = f.parent.clone();
            let up = self
                .rows
                .iter()
                .position(|r| r.tree_path().is_some_and(|p| p.same(&parent)));
            if up.is_some() {
                self.set_cursor(up, cx);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use gpui_kit::TestAppContext;

    #[gpui_kit::test]
    fn the_rows_have_some_of_the_files_keys_and_their_own_go_first(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let runs = |keys| {
            let keystroke = Keystroke::parse(keys).expect("a keystroke");
            from_the_files(&keystroke).map(|action| action.name())
        };
        assert_eq!(runs("backspace"), Some("glint::BackOrUp"));
        assert_eq!(runs("ctrl-v"), Some("glint::Paste"));
        assert_eq!(runs("ctrl-shift-z"), Some("glint::Redo"));
        assert_eq!(runs("alt-enter"), Some("glint::Properties"));
        assert_eq!(runs("ctrl-c"), None);
        cx.update(|cx| testing::choose_keys(cx, r#"{"BackOrUp":["F9"],"Delete":[],"Undo":["Delete","Ctrl+Z"]}"#));
        assert_eq!(runs("backspace"), None);
        assert_eq!(runs("f9"), Some("glint::BackOrUp"));
        assert_eq!(runs("ctrl-z"), Some("glint::Undo"));
        // It takes a pin off, whatever it does in the files.
        assert_eq!(runs("delete"), None);
    }
}
