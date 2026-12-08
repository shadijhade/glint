//! Files dropped onto the list from File Explorer, the desktop, another pane or tab, or the list itself.
//!
//! A folder row takes the files into that folder; the empty area, the header and any other row take them into
//! the folder shown. The list answers each pointer move with what a drop there would do, so Windows shows
//! its cursor and the words on the dragged picture ("Copy to Reports", "Move to Reports"), and lights the
//! place under the pointer. The drop itself is the explorer's `drop_files`.
//!
//! Refused: an archive (read-only), a folder Windows keeps closed, the Recycle Bin's items (but the Recycle Bin itself
//! takes files, to recycle them), and where the files already are or into themselves. Recent and the Gallery are
//! refused at the pointer too: they are searches, not folders.

use super::cells::drop_path;
use super::lego;
use super::pointer::layout_rows;
use super::{FileList, FileListEvent, ROW_HEIGHT};
use crate::drops;
use crate::explorer::Explorer;
use crate::kit::prelude::*;
use crate::platform::dragdrop::{Answer, DropEffect};
use glint_model::file_lego::{LegoRecipe, classify_drop};
use glint_model::num::saturating_usize;
use glint_model::paths::{THIS_PC, droppable, into_text, is_gallery, is_recent, is_recycle_bin};
use std::path::PathBuf;

/// Where on the list a drop would land.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum DropAt {
    /// A folder row.
    Row(PathBuf),
    /// A file row ready for a contextual File Lego recipe.
    Lego { path: PathBuf, recipe: LegoRecipe },
    /// The folder shown: the empty area, the header, a row that is not a folder.
    Folder,
}

impl lego::Host for FileList {
    fn hover(&mut self) -> &mut Option<lego::Hover> {
        &mut self.lego_hover
    }

    fn armed(&mut self, path: PathBuf, recipe: LegoRecipe) {
        self.drop_at = Some(DropAt::Lego { path, recipe });
    }
}

impl FileList {
    fn entry_at(&self, at: Point<Pixels>, window: &Window, cx: &App) -> Option<glint_model::entries::FileEntry> {
        let tab = self.explorer.read(cx).pane_tab(self.pane)?;
        let area = self.area.get();
        if !area.contains(&at) {
            return None;
        }
        let height = f32::from(ROW_HEIGHT.to_pixels(window.rem_size()));
        let line = (f32::from(at.y - area.origin.y) + self.scroll_top()) / height;
        let row = if line >= 0. {
            layout_rows::row_of_line(&tab.rows, saturating_usize(line))
        } else {
            None
        };
        row.and_then(|i| tab.rows.get(i)).cloned()
    }

    /// Where a drop of `dragged` at `at` (window pixels) would go: the place on the list, and the folder
    /// (path) it goes into. None where nothing can be dropped.
    pub(super) fn drop_dest(
        &self,
        at: Point<Pixels>,
        dragged: &[String],
        window: &Window,
        cx: &App,
    ) -> Option<(DropAt, String)> {
        let tab = self.explorer.read(cx).pane_tab(self.pane)?;
        let area = self.area.get();
        // A folder row under the pointer takes them; any other row (a file, a folder nothing can be dropped
        // into) is the folder shown.
        let folder_row = area
            .contains(&at)
            .then(|| {
                let height = f32::from(ROW_HEIGHT.to_pixels(window.rem_size()));
                let line = (f32::from(at.y - area.origin.y) + self.scroll_top()) / height;
                // A negative line is above the first row (the scroll's overshoot).
                let row = if line >= 0. {
                    layout_rows::row_of_line(&tab.rows, saturating_usize(line))
                } else {
                    None
                };
                row.and_then(|i| tab.rows.get(i)).and_then(drop_path)
            })
            .flatten();
        let (place, dest) = if let Some(folder) = folder_row {
            // The files dropped are sent to a folder named by text.
            (DropAt::Row(folder.to_path_buf()), into_text(folder))
        } else {
            // The folder shown: not This PC, a search, an archive (read-only), a folder Windows keeps closed.
            let plain = tab.path != THIS_PC
                && tab.find.is_none()
                && tab.archive().is_none()
                && tab.no_access().is_none()
                && !is_gallery(&tab.path)
                && !is_recent(&tab.path);
            if !plain {
                return None;
            }
            (DropAt::Folder, tab.path.clone())
        };
        // Where they all are already, or into one of them: nothing to do there.
        if !is_recycle_bin(&dest) && droppable(dragged, &dest).is_empty() {
            return None;
        }
        Some((place, dest))
    }

    /// What a folder is called on the dragged picture: a drive's name, a known folder's, else its own, in the
    /// interface language.
    fn drop_name(&self, path: &str, cx: &App) -> String {
        self.explorer.read(cx).tab_name(path)
    }

    /// Files are dragged over the list (every pointer move, for every list: only the one under the pointer
    /// answers). Tells Windows what a drop here would do and remembers where, to light it.
    pub(super) fn answer_drag(
        &mut self,
        event: &DragMoveEvent<ExternalPaths>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !event.bounds.contains(&event.event.position) {
            self.lego_hover = None;
            if self.drop_at.take().is_some() {
                cx.notify();
            }
            return;
        }

        let dragged = drops::paths(event.drag(cx));
        let hovered_file = self.entry_at(event.event.position, window, cx).filter(|e| !e.dir);

        let active_lego = lego::under(self, hovered_file, &dragged, cx);

        if let Some((path, name, recipe)) = active_lego {
            lego::accept(name, &recipe, cx);
            let place = Some(DropAt::Lego { path, recipe });
            if self.drop_at != place {
                self.drop_at = place;
                cx.notify();
            }
            return;
        }

        let found = self.drop_dest(event.event.position, &dragged, window, cx);
        if let Some((_, dest)) = &found {
            drops::answer(
                cx,
                Answer::Accept(drops::into_folder(self.drop_name(dest, cx), is_recycle_bin(dest))),
            );
        }
        let place = found.map(|(place, _)| place);
        if self.drop_at != place {
            self.drop_at = place;
            cx.notify();
        }
    }

    /// Files were dropped on the list: executes a ready File Lego recipe if hovering a matching
    /// file row, or copies/moves into the folder under the pointer.
    pub(super) fn take_drop(&mut self, dropped: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        let lego = match self.drop_at.take() {
            Some(DropAt::Lego { path, recipe }) => Some((path, recipe)),
            _ => None,
        };
        self.lego_hover = None;
        cx.notify();
        if drops::effect(cx) == DropEffect::None {
            return;
        }
        let paths = drops::paths(dropped);
        let at = window.mouse_position();
        if let Some((lego_path, _)) = lego
            && let Some(entry) = self.entry_at(at, window, cx)
            && entry.path.as_os_str().eq_ignore_ascii_case(&lego_path)
            // File Lego names files by text.
            && let Some(fresh) = classify_drop(&paths, &into_text(entry.path), entry.dir)
        {
            cx.emit(FileListEvent::FileLego(fresh));
            return;
        }
        let move_ = match drops::effect(cx) {
            DropEffect::None => return,
            DropEffect::Move => true,
            DropEffect::Copy | DropEffect::Link => false,
        };
        let Some((_, dest)) = self.drop_dest(at, &paths, window, cx) else {
            return;
        };
        self.explorer
            .update(cx, |_, cx| Explorer::drop_files(paths, &dest, move_, cx).detach());
    }
}
