//! Selection in the active tab.
//!
//! The `rows` arguments are the rows the list shows (`Tab::rows`, after sorting, filtering and grouping), so
//! a Shift-click selects what is between two clicks on screen. A view passes `tab.rows.clone()` (cheap).

use super::history::restored_selection;
use super::model::Explorer;
use super::rows::{RowFileMarks, Rows, marks_reader};
use super::tab::{PathSet, Selection};
use super::types::{ExplorerEvent, TabId};
use glint_model::entries::{FileEntry, has_marks_filter, has_prop_filter, matcher_marks};
use gpui_kit::Context;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// Those of `rows` that fit `query` at `now` (ms since the epoch), told without reading a file: nothing fits a query about
/// what files say of themselves, nor one about marks while there are none in `marks`.
#[must_use]
pub fn matching<'a>(rows: &'a Rows, marks: Option<&RowFileMarks>, query: &str, now: i64) -> Vec<&'a FileEntry> {
    if has_prop_filter(query) || (marks.is_none() && has_marks_filter(query)) {
        return Vec::new();
    }
    let of = marks.map(|marks| marks_reader(&marks.marks));
    let Some(fits) = matcher_marks(query, None, of.as_deref(), now) else {
        return Vec::new();
    };
    rows.iter().filter(|row| fits(row)).collect()
}

impl Explorer {
    /// Replaces a tab's selection with `selection`, which the person chose, and tells everyone. What was selected can come
    /// back when two or more items of it are dropped ([`Explorer::reselect`]).
    pub(super) fn apply_selection(&mut self, id: TabId, selection: Selection, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.keep_if_lost(&selection);
        }
        self.put_selection(id, selection, cx);
    }

    /// [`Explorer::apply_selection`] for a change that is one step of many (the marquee's), or drops one item at most.
    pub(super) fn put_selection(&mut self, id: TabId, selection: Selection, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(&id) {
            tab.chosen = Some(Instant::now());
        }
        self.replace_selection(id, selection, cx);
    }

    /// [`Explorer::put_selection`] for a change that isn't the person's: some of what was selected is gone.
    pub(super) fn replace_selection(&mut self, id: TabId, selection: Selection, cx: &mut Context<Self>) {
        // The selection already there (the second press of a double-click, a key at the end of the list): nothing
        // changed, so nothing is told and nothing is drawn again. Only small selections are compared.
        let same = self.tabs.get(&id).is_some_and(|tab| {
            let now = &tab.selection;
            now.anchor == selection.anchor
                && now.focus == selection.focus
                && now.len() == selection.len()
                && (Arc::ptr_eq(&now.paths, &selection.paths)
                    || (selection.len() <= 64 && selection.iter().all(|path| now.contains(path))))
        });
        if same {
            return;
        }
        if !self.update_tab(id, |t| t.selection = selection) {
            return;
        }
        cx.emit(ExplorerEvent::SelectionChanged(id));
        cx.emit(ExplorerEvent::TabChanged(id));
        cx.notify();
    }

    /// Selects just this item (or nothing), and puts the focus and the anchor on it. The group it is in unfolds.
    pub fn select_only(&mut self, path: Option<&Path>, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        self.apply_selection(id, path.map(Selection::only).unwrap_or_default(), cx);
        if let Some(path) = path {
            self.unfold_to(id, vec![path.to_path_buf()], cx);
        }
    }

    /// Selects again what was selected before a click or a key dropped two or more items of it, as far as they are still
    /// there. Done once more, it goes back to what was selected just before.
    pub fn reselect(&mut self, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        let Some(lost) = &tab.lost else {
            return;
        };
        if !lost.is_empty() && tab.rows.chosen(lost).is_empty() {
            // None of it is among the rows any more: what is selected stays.
            return;
        }
        let again = restored_selection(lost, tab.listed());
        tab.lost = Some(tab.selection.clone());
        self.put_selection(id, again, cx);
    }

    /// Selects the files that changed since the folder was last open, the first of them focused. They have been pointed at
    /// then ([`Tab::changed_since`](super::tab::Tab::changed_since)).
    pub fn select_changed(&mut self, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        let Some(changed) = tab.changed.take() else {
            return;
        };
        // What is gone since, or filtered out, isn't in the rows.
        let rows = changed.files.iter().filter_map(|path| tab.rows.position_of(path));
        let first = rows
            .min()
            .and_then(|first| tab.rows.get(first))
            .map(|entry| entry.path.clone());
        if first.is_some() {
            let there = |path: &&PathBuf| tab.rows.position_of(path).is_some();
            let paths: PathSet = changed.files.iter().filter(there).map(PathBuf::as_path).collect();
            let selection = Selection {
                paths: Arc::new(paths),
                anchor: first.clone(),
                focus: first,
            };
            let changed = selection.to_vec();
            self.apply_selection(id, selection, cx);
            self.unfold_to(id, changed, cx);
        }
        cx.notify();
    }

    /// Selects the item that changed last, however the rows are sorted. Again, while that one is still what is selected,
    /// the item that changed before it.
    pub fn select_newest(&mut self, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        let last = tab.newest.as_deref();
        let last = last.filter(|path| tab.selection.len() == 1 && tab.selection.contains(path));
        let Some(next) = tab.rows.newest(last).map(|entry| entry.path.clone()) else {
            return;
        };
        let selection = Selection::only(&next);
        tab.newest = Some(next.clone());
        self.apply_selection(id, selection, cx);
        self.unfold_to(id, vec![next], cx);
    }

    /// Ctrl-click: adds the item to the selection, or takes it out; the focus and the anchor go to
    /// it.
    pub fn toggle_selected(&mut self, path: &Path, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let mut paths = PathSet::clone(&tab.selection.paths);
        if !paths.remove(path) {
            paths.insert(path);
        }
        let selection = Selection {
            paths: Arc::new(paths),
            anchor: Some(path.to_path_buf()),
            focus: Some(path.to_path_buf()),
        };
        self.put_selection(id, selection, cx);
    }

    /// Shift-selection from the anchor to row `to`; with `add` (Ctrl+Shift) it extends the selection instead
    /// of replacing it. A folded group at either end is taken whole. Does nothing if there is no such row.
    pub fn select_range(&mut self, rows: &Rows, to: usize, add: bool, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let Some(target) = rows.get(to) else {
            return;
        };
        let was = &tab.selection;
        // The anchor is an end of the run the press before made, or else it is looked for in the rows.
        let at = was
            .anchor()
            .and_then(|anchor| was.paths.run_end(rows, anchor).or_else(|| rows.position_of(anchor)));
        let from = at.unwrap_or(to);
        let Some(origin) = rows.get(from) else {
            return;
        };
        let (first, last) = rows.with_folded(from.min(to), from.max(to));
        let paths = if add {
            let mut paths = PathSet::clone(&was.paths);
            for i in first..=last {
                if let Some(row) = rows.get(i) {
                    paths.insert(&row.path);
                }
            }
            paths
        } else {
            // A held Shift+Down moves an end of the run the press before made: only the rows at that end change.
            was.paths.run_to(rows, first, last)
        };
        let selection = Selection {
            paths: Arc::new(paths),
            anchor: Some(origin.path.clone()),
            focus: Some(target.path.clone()),
        };
        self.apply_selection(id, selection, cx);
    }

    /// Selects the rows from `first` to `last` and nothing else, with the anchor on the first and the focus on the last:
    /// what [`Explorer::set_selection`] does with their paths, for the marquee over a list, which covers one run of rows.
    /// Only the rows that come or go are added or taken away, however many it covers. A folded group at either end is taken
    /// whole.
    pub fn select_rows(&mut self, rows: &Rows, first: usize, last: usize, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let (first, last) = rows.with_folded(first, last);
        let (Some(tab), Some(anchor), Some(focus)) = (self.tabs.get(&id), rows.get(first), rows.get(last)) else {
            return;
        };
        let was = &tab.selection;
        if was.paths.run_in(rows) == Some((first, last))
            && was.anchor() == Some(&anchor.path)
            && was.focus() == Some(&focus.path)
        {
            return;
        }
        let selection = Selection {
            paths: Arc::new(was.paths.run_to(rows, first, last)),
            anchor: Some(anchor.path.clone()),
            focus: Some(focus.path.clone()),
        };
        self.put_selection(id, selection, cx);
    }

    /// Ctrl+A: every row. The focus and anchor stay where they were.
    pub fn select_all(&mut self, rows: &Rows, cx: &mut Context<Self>) {
        self.select_paths(cx, |_| match rows.len().checked_sub(1) {
            Some(last) => PathSet::of_rows(rows, 0, last),
            None => PathSet::default(),
        });
    }

    /// The group that row `at` is in. With `add` (Ctrl) it joins what is selected, or leaves it when all of it was
    /// selected already.
    pub fn select_group(&mut self, rows: &Rows, at: usize, add: bool, cx: &mut Context<Self>) {
        let Some((first, last)) = rows.group_of(at) else {
            return;
        };
        let group = PathSet::of_rows(rows, first, last);
        self.select_paths(cx, |was| {
            if !add {
                group
            } else if group.iter().all(|path| was.contains(path)) {
                was.iter().filter(|path| !group.contains(path)).collect()
            } else {
                was.iter().chain(group.iter()).collect()
            }
        });
    }

    /// [`Explorer::select_group`] of the focused item, or of the first item with no focus.
    pub fn select_focused_group(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab() else {
            return;
        };
        let rows = tab.rows.clone();
        let focused = tab.selection.focus().and_then(|focus| rows.position_of(focus));
        self.select_group(&rows, focused.unwrap_or(0), false, cx);
    }

    /// Selects the rows that fit `query` at `now` ([`matching`]), beside what is selected already with `add`. The focus and
    /// the anchor go to the first of them. This is done at once however many rows there are, as Select all is: the next
    /// key (Delete, say) has to find these selected.
    pub fn select_matching(&mut self, query: &str, now: i64, add: bool, cx: &mut Context<Self>) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let found = matching(&tab.rows, tab.row_marks(), query, now);
        let Some(first) = found.first().map(|row| row.path.clone()) else {
            return;
        };
        let mut paths = if add {
            PathSet::clone(&tab.selection.paths)
        } else {
            PathSet::default()
        };
        let matched: Vec<PathBuf> = found.iter().map(|row| row.path.clone()).collect();
        for path in &matched {
            paths.insert(path);
        }
        let selection = Selection {
            paths: Arc::new(paths),
            anchor: Some(first.clone()),
            focus: Some(first),
        };
        self.apply_selection(id, selection, cx);
        self.unfold_to(id, matched, cx);
    }

    /// What isn't selected, and only that, of `rows` (File Explorer's Invert selection).
    pub fn invert_selection(&mut self, rows: &Rows, cx: &mut Context<Self>) {
        self.select_paths(cx, |was| {
            let left = rows.iter().filter(|row| !was.contains(&row.path));
            left.map(|row| row.path.as_path()).collect()
        });
    }

    /// Selects what `of` makes of what is selected now. The focus and the anchor stay where they were.
    fn select_paths(&mut self, cx: &mut Context<Self>, of: impl FnOnce(&PathSet) -> PathSet) {
        let id = self.active_tab_id();
        let Some(tab) = self.tabs.get(&id) else {
            return;
        };
        let selection = Selection {
            paths: Arc::new(of(&tab.selection.paths)),
            anchor: tab.selection.anchor.clone(),
            focus: tab.selection.focus.clone(),
        };
        self.apply_selection(id, selection, cx);
    }
}
