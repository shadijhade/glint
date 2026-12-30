//! Files dropped onto the list from File Explorer, the desktop, another pane or tab, or the list itself.
//!
//! A folder row takes the files into that folder; the empty area, the header and any other row take them into
//! the folder shown. The list answers each pointer move with what a drop there would do, so Windows shows
//! its cursor and the words on the dragged picture ("Copy to Reports", "Move to Reports"), and lights the
//! place under the pointer. The drop itself is the explorer's `drop_files`.
//!
//! Refused: an archive that takes no files (a zip and a 7z do), a folder Windows keeps closed, the Recycle Bin's items (but
//! the Recycle Bin itself takes files, to recycle them), and where the files already are or into themselves. Recent and
//! the Gallery are refused at the pointer too: they are searches, not folders.

use super::cells::drop_path;
use super::lego;
use super::{FileList, FileListEvent};
use crate::components::dragged_mark::{Held, Onto, TakesMarks};
use crate::components::held_files::{self, HeldFiles, HoldsFiles};
use crate::drops;
use crate::explorer::Explorer;
use crate::kit::prelude::*;
use crate::platform::dragdrop::Answer;
use glint_model::entries::FileEntry;
use glint_model::file_lego::LegoAction;
use glint_model::location::Location;
use std::path::{Path, PathBuf};

/// Where on the list a drop would land.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum DropAt {
    /// A folder row.
    Row(PathBuf),
    /// A file row ready for a contextual File Lego recipe.
    Lego { path: PathBuf, recipe: LegoAction },
    /// The folder shown: the empty area, the header, a row that is not a folder.
    Folder,
}

impl lego::Host for FileList {
    fn hover(&mut self) -> &mut Option<lego::Hover> {
        &mut self.lego_hover
    }

    fn armed(&mut self, path: PathBuf, recipe: LegoAction) {
        self.drop_at = Some(DropAt::Lego { path, recipe });
    }
}

impl HoldsFiles for FileList {
    fn held(&mut self) -> &mut HeldFiles {
        &mut self.held
    }
}

impl TakesMarks for FileList {
    type List = ();

    fn onto(&mut self) -> &mut Option<((), Onto)> {
        &mut self.onto
    }

    fn item_at<'a>(&'a self, (): (), at: Point<Pixels>, window: &Window, cx: &'a App) -> Option<Held<'a>> {
        let tab = self.explorer.read(cx).pane_tab(self.pane)?;
        let entry = tab.rows.get(self.row_at(&tab.rows, at, window)?)?;
        Some(Held { entry, tab: Some(tab) })
    }

    fn scrolled_by(&self, (): ()) -> (Bounds<Pixels>, ScrollHandle) {
        (self.area.get(), self.scroll.0.borrow().base_handle.clone())
    }
}

impl FileList {
    /// The item whose row files dragged to `at` are over. None where a folder has just opened under them.
    fn entry_at<'a>(&self, at: Point<Pixels>, window: &Window, cx: &'a App) -> Option<&'a FileEntry> {
        let tab = self.explorer.read(cx).pane_tab(self.pane)?;
        let row = self.row_at(&tab.rows, at, window)?;
        tab.rows.get(row).filter(|_| !drops::opened_here(self.pane, cx))
    }

    /// Where a drop of `dragged` at `at` (window pixels) would go: the place on the list, and the folder
    /// (path) it goes into. None where nothing can be dropped.
    pub(super) fn drop_dest(
        &self,
        at: Point<Pixels>,
        dragged: &[PathBuf],
        window: &Window,
        cx: &App,
    ) -> Option<(DropAt, PathBuf)> {
        let explorer = self.explorer.read(cx);
        let tab = explorer.pane_tab(self.pane)?;
        // A folder row under the pointer takes them; any other row (a file, a folder nothing can be dropped
        // into) is the folder shown.
        let folder_row = self
            .entry_at(at, window, cx)
            .and_then(|entry| drop_path(entry, explorer));
        let (place, dest) = if let Some(folder) = folder_row {
            (DropAt::Row(folder.to_path_buf()), folder.to_path_buf())
        } else {
            // The folder shown: not This PC, a search, an archive that takes no files, a folder Windows keeps closed.
            let dest = tab.location.to_path_buf();
            let takes = !tab.location.is_page()
                && tab.find.is_none()
                && tab.no_access().is_none()
                && !tab.location.is_gallery()
                && !tab.location.is_recent()
                && explorer.takes_files(&dest);
            if !takes {
                return None;
            }
            (DropAt::Folder, dest)
        };
        // Where they all are already, or into one of them: nothing to do there.
        explorer.takes_drop(dragged, &dest).then_some((place, dest))
    }

    /// What a folder is called on the dragged picture: a drive's name, a known folder's, else its own, in the
    /// interface language.
    fn drop_name(&self, path: &Path, cx: &App) -> String {
        self.explorer.read(cx).tab_name(&Location::from_path(path))
    }

    /// Files are dragged over the list (every pointer move, for every list: only the one under the pointer
    /// answers). Tells Windows what a drop here would do and remembers where, to light it.
    pub(super) fn answer_drag(
        &mut self,
        event: &DragMoveEvent<ExternalPaths>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !drops::are_over(event) {
            self.lego_hover = None;
            held_files::gone(self, cx);
            if self.drop_at.take().is_some() {
                cx.notify();
            }
            return;
        }

        let (at, dragged) = (event.event.position, drops::dragged(event));
        let handle = self.scroll.0.borrow().base_handle.clone();
        let scrolls =
            !drops::opened_here(self.pane, cx) && held_files::scroll(self, at, self.area.get(), handle, window, cx);
        // The files that go by under the pointer aren't what it rests on.
        let hovered_file = self.entry_at(at, window, cx).filter(|e| !e.dir && !scrolls).cloned();

        let active_lego = lego::under(self, hovered_file, dragged, cx);

        if let Some((path, name, recipe)) = active_lego {
            lego::accept(name, &recipe, cx);
            let place = Some(DropAt::Lego { path, recipe });
            if self.drop_at != place {
                self.drop_at = place;
                cx.notify();
            }
            return;
        }

        let found = self.drop_dest(at, dragged, window, cx);
        if let Some((_, dest)) = &found {
            let under = drops::into_folder(self.drop_name(dest, cx), dest, cx);
            drops::answer(cx, Answer::Accept(under));
        }
        let place = found.map(|(place, _)| place);
        let folder = match &place {
            Some(DropAt::Row(folder)) if !scrolls => Some(folder.as_path()),
            _ => None,
        };
        held_files::wait(self, dragged, folder, self.pane, window, cx);
        if self.drop_at != place {
            self.drop_at = place;
            cx.notify();
        }
    }

    /// Files were dropped on the list: executes a ready File Lego recipe if hovering a matching
    /// file row, or copies, moves or links them into the folder under the pointer, or adds them to the archive shown.
    pub(super) fn take_drop(&mut self, dropped: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let lego = match self.drop_at.take() {
            Some(DropAt::Lego { path, recipe }) => Some((path, recipe)),
            _ => None,
        };
        self.lego_hover = None;
        held_files::gone(self, cx);
        cx.notify();
        let paths = dropped.paths();
        let at = window.mouse_position();
        if let Some((lego_path, _)) = lego
            && let Some(entry) = self.entry_at(at, window, cx).cloned()
            && entry.path.as_os_str().eq_ignore_ascii_case(&lego_path)
            && let Some(fresh) = lego::recipe(paths, &entry, cx)
        {
            let done = match self.explorer.read(cx).pane_tab(self.pane) {
                Some(tab) => lego::dropped(fresh, &tab.rows),
                None => fresh,
            };
            if let Some(left) = lego::added(done, &self.explorer, cx) {
                cx.emit(FileListEvent::FileLego(left));
            }
            return;
        }
        let Some((_, dest)) = self.drop_dest(at, paths, window, cx) else {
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
