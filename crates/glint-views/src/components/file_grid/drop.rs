//! Files dragged over the grid and dropped on it: the tile or folder under them, and what the drop does.

use super::{DropOver, FileGrid, FileGridEvent};
use crate::components::dragged_mark::{Held, Onto, TakesMarks};
use crate::components::file_list::{drop_path, lego};
use crate::components::held_files::{self, HeldFiles, HoldsFiles};
use crate::drops;
use crate::explorer::Explorer;
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, Under};
use glint_model::entries::FileEntry;
use glint_model::location::Location;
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

impl TakesMarks for FileGrid {
    type List = ();

    fn onto(&mut self) -> &mut Option<((), Onto)> {
        &mut self.onto
    }

    fn item_at<'a>(&'a self, (): (), at: Point<Pixels>, _: &Window, cx: &'a App) -> Option<Held<'a>> {
        let tab = self.explorer.read(cx).pane_tab(self.pane)?;
        let entry = tab.rows.get(self.tile_at(at, tab.rows.len())?)?;
        Some(Held { entry, tab: Some(tab) })
    }

    fn scrolled_by(&self, (): ()) -> (Bounds<Pixels>, ScrollHandle) {
        (self.body.get(), self.scroll.0.borrow().base_handle.clone())
    }
}

impl FileGrid {
    /// The tile under a window position, if the pointer is over one (not between them, not in the gutter).
    pub(super) fn tile_at(&self, at: Point<Pixels>, count: usize) -> Option<usize> {
        let metrics = self.metrics.as_ref().filter(|_| self.body.get().contains(&at))?;
        let tile = metrics.tiling.at(metrics.along(self.content_point(at)))?;
        (tile < count).then_some(tile)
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
        let over = self.entry_at(at, cx).and_then(|entry| drop_path(entry, explorer));
        let (dest, over) = if let Some(path) = over {
            (path.to_path_buf(), DropOver::Tile(path.to_path_buf()))
        } else {
            // Nothing can be dropped into an archive that takes no files, into a folder Windows keeps closed, or
            // into This PC, a search's results, the Gallery or Recent, which are no folder.
            let dest = tab.location.to_path_buf();
            let takes = !tab.location.is_page()
                && tab.find.is_none()
                && !tab.is_closed()
                && !tab.location.is_gallery()
                && !tab.location.is_recent()
                && explorer.takes_files(&dest);
            if !takes {
                return None;
            }
            (dest, DropOver::Pane)
        };
        // Where they all are already, or into one of them: nothing to do there.
        (dragged.is_empty() || explorer.takes_drop(dragged, &dest)).then_some((dest, over))
    }

    /// The words on the drag's picture for a drop into `dest`.
    pub(super) fn drop_words(&self, dest: &Path, cx: &App) -> Under {
        // The fixed names ("This PC", "Recycle Bin"...) are translated; a folder's name is as it is.
        drops::into_folder(self.explorer.read(cx).tab_name(&Location::from_path(dest)), dest, cx)
    }

    /// Files dragged over the grid moved (every grid hears every move): answer what a drop at the pointer would
    /// do, and light the place it would go.
    pub(super) fn files_over(&mut self, event: &DragMoveEvent<ExternalPaths>, window: &Window, cx: &mut Context<Self>) {
        if !drops::are_over(event) {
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
    /// tile, or copies, moves or links them into the folder under the pointer, or adds them to the archive shown.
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
            if let Some(left) = lego::added(done, &self.explorer, cx) {
                cx.emit(FileGridEvent::FileLego(left));
            }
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
