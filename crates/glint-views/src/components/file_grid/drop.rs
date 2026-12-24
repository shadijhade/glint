//! Files dragged over the grid and dropped on it: the tile or folder under them, and what the drop does.

use super::{DropOver, FileGrid, FileGridEvent};
use crate::components::file_list::{drop_path, lego};
use crate::components::held_files::{self, HeldFiles, HoldsFiles};
use crate::explorer::{Explorer, droppable, is_bin};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, Under};
use crate::{drops, i18n};
use glint_model::entries::FileEntry;
use glint_model::location::Location;
use glint_model::num::{nearest_f32, saturating_usize};
use std::path::{Path, PathBuf};

impl lego::Host for FileGrid {
    fn hover(&mut self) -> &mut Option<lego::Hover> {
        &mut self.lego_hover
    }

    fn armed(&mut self, path: PathBuf, recipe: glint_model::file_lego::LegoAction) {
        self.drop_over = Some(DropOver::Lego { path, recipe });
    }
}

impl HoldsFiles for FileGrid {
    fn held(&mut self) -> &mut HeldFiles {
        &mut self.held
    }
}

impl FileGrid {
    /// The tile under a window position, if the pointer is over one (not between them, not in the gutter).
    pub(super) fn tile_at(&self, at: Point<Pixels>, count: usize) -> Option<usize> {
        let metrics = self.metrics?;
        let body = self.body.get();
        if !body.contains(&at) || metrics.col_w <= 0.0 || metrics.row_height <= 0.0 {
            return None;
        }
        let point = self.content_point(at);
        let x = if i18n::is_rtl() {
            metrics.content_w - point.x
        } else {
            point.x
        };
        let col = ((x - metrics.pad) / metrics.col_w).floor();
        let row = (point.y / metrics.row_height).floor();
        if !(col >= 0.0 && row >= 0.0 && col < nearest_f32(metrics.cols)) {
            return None;
        }
        // Both are whole and non-negative, and the column is below the column count: the conversions are exact (a row
        // far beyond the rows is cut off by the count below).
        let index = saturating_usize(row)
            .checked_mul(metrics.cols)?
            .checked_add(saturating_usize(col))?;
        (index < count).then_some(index)
    }

    /// The item whose tile files dragged to `at` are over. None where a folder has just opened under them.
    fn entry_at<'a>(&self, at: Point<Pixels>, cx: &'a App) -> Option<&'a FileEntry> {
        let rows = &self.explorer.read(cx).pane_tab(self.pane)?.rows;
        let tile = self.tile_at(at, rows.len())?;
        rows.get(tile).filter(|_| !drops::opened_here(self.pane, cx))
    }

    /// What a drop of `dragged` at `at` would go into: the folder tile under the pointer, else the folder shown. `None`
    /// where nothing can be dropped, or where it would do nothing.
    pub(super) fn drop_under(&self, at: Point<Pixels>, dragged: &[PathBuf], cx: &App) -> Option<(PathBuf, DropOver)> {
        let explorer = self.explorer.read(cx);
        let tab = explorer.pane_tab(self.pane)?;
        let over = self.entry_at(at, cx).and_then(drop_path);
        let (dest, over) = match over {
            Some(path) => (path.to_path_buf(), DropOver::Tile(path.to_path_buf())),
            // Nothing can be dropped into an archive (it is read-only), into a folder Windows keeps closed, or
            // into This PC, a search's results, the Gallery or Recent, which are no folder.
            None if !tab.location.is_page()
                && tab.find.is_none()
                && tab.archive().is_none()
                && !tab.is_closed()
                && !tab.location.is_gallery()
                && !tab.location.is_recent() =>
            {
                (tab.location.to_path_buf(), DropOver::Pane)
            }
            None => return None,
        };
        // Where they all are already, or into one of them: nothing to do there.
        let nothing = !dragged.is_empty() && !is_bin(&dest) && !dragged.iter().any(|path| droppable(path, &dest));
        (!nothing).then_some((dest, over))
    }

    /// The words on the drag's picture for a drop into `dest`.
    pub(super) fn drop_words(&self, dest: &Path, cx: &App) -> Under {
        // The fixed names ("This PC", "Recycle Bin"...) are translated; a folder's name is as it is.
        drops::into_folder(self.explorer.read(cx).tab_name(&Location::from_path(dest)), dest)
    }

    /// Files dragged over the grid moved (every grid hears every move): answer what a drop at the pointer would
    /// do, and light the place it would go.
    pub(super) fn files_over(&mut self, event: &DragMoveEvent<ExternalPaths>, window: &Window, cx: &mut Context<Self>) {
        if !drops::are_over(event, cx) {
            self.lego_hover = None;
            held_files::gone(self, cx);
            if self.drop_over.take().is_some() {
                cx.notify();
            }
            return;
        }
        let (at, dragged) = (event.event.position, drops::dragged(event));
        let handle = self.scroll.0.borrow().base_handle.clone();
        let scrolls =
            !drops::opened_here(self.pane, cx) && held_files::scroll(self, at, self.body.get(), handle, window, cx);

        // File Lego first: a file's tile may take what is dragged, once the pointer has dwelt on it. Not one that goes
        // by under the pointer.
        let hovered_file = self.entry_at(at, cx).filter(|e| !e.dir && !scrolls).cloned();
        let active_lego = lego::under(self, hovered_file, dragged, cx);

        if let Some((path, name, recipe)) = active_lego {
            lego::accept(name, &recipe, cx);
            let over = Some(DropOver::Lego { path, recipe });
            if self.drop_over != over {
                self.drop_over = over;
                cx.notify();
            }
            return;
        }

        let target = self.drop_under(at, dragged, cx);
        if let Some((dest, _)) = &target {
            drops::answer(cx, Answer::Accept(self.drop_words(dest, cx)));
        }
        let over = target.map(|(_, over)| over);
        let folder = match &over {
            Some(DropOver::Tile(folder)) if !scrolls => Some(folder.as_path()),
            _ => None,
        };
        held_files::wait(self, dragged, folder, self.pane, window, cx);
        if self.drop_over != over {
            self.drop_over = over;
            cx.notify();
        }
    }

    /// Files were dropped at `at`: executes a ready File Lego recipe if hovering a matching file
    /// tile, or copies, moves or links them into the folder under the pointer.
    pub(super) fn files_dropped(&mut self, drop: &ExternalPaths, at: Point<Pixels>, cx: &mut Context<Self>) {
        let lego = match self.drop_over.take() {
            Some(DropOver::Lego { path, .. }) => Some(path),
            _ => None,
        };
        self.lego_hover = None;
        held_files::gone(self, cx);
        cx.notify();
        let paths = drop.paths();
        if let Some(lego_path) = lego
            && let Some(entry) = self.entry_at(at, cx).cloned()
            && entry.path.as_os_str().eq_ignore_ascii_case(&lego_path)
            && let Some(fresh) = lego::recipe(paths, &entry, cx)
        {
            let done = match self.explorer.read(cx).pane_tab(self.pane) {
                Some(tab) => lego::dropped(fresh, &tab.rows),
                None => fresh,
            };
            cx.emit(FileGridEvent::FileLego(done));
            return;
        }
        let Some((dest, _)) = self.drop_under(at, paths, cx) else {
            return;
        };
        let Some(action) = drops::action(paths, &dest, cx) else {
            return;
        };
        let paths = paths.to_vec();
        self.explorer
            .update(cx, |_, cx| Explorer::drop_files(paths, &dest, action, cx).detach());
    }
}
