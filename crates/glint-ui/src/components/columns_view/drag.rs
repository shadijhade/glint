//! Pressing, dragging and dropping on a side column.

use super::{
    Answer, App, Bounds, ColumnsView, Context, DRAG_AFTER, DragMoveEvent, DropEffect, DropOver, Explorer,
    ExternalPaths, MouseButton, MouseMoveEvent, Notification, Path, PathBuf, Pixels, Point, Press, Under, Which,
    Window, WindowExt, autoscroll, drop_path, droppable, drops, explorer, in_archive_path, into_text, is_archive_file,
    is_archived, is_bin, is_folder_path, is_recycled, saturating_usize, space, start_drag, t,
};

impl ColumnsView {
    /// The middle button went down on a side column, on row `index` or its empty part: the column scrolls with it,
    /// and a click on a folder or an archive opens it in a new tab, as in the list.
    pub(super) fn middle_down(
        &mut self,
        which: Which,
        index: Option<usize>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let side = self.side(which);
        let opens = index
            .and_then(|index| side.entry(index))
            .filter(|entry| (entry.dir || is_archive_file(entry)) && !is_recycled(entry))
            // What a middle press opens becomes a tab's folder, which is text.
            .map(|entry| into_text(entry.path.clone()));
        let handle = side.scroll.0.borrow().base_handle.clone();
        autoscroll::press(self, at, opens, handle, window, cx);
    }

    /// The left button went down on a row: it may be the start of a drag out of the window.
    pub(super) fn row_pressed(&mut self, which: Which, index: usize, at: Point<Pixels>) {
        self.press = Some(Press { which, index, at });
        self.tracking.set(true);
    }

    /// The pointer moved while a press is tracked: far enough, and the pressed item is dragged out of the window
    /// (into File Explorer, the desktop, a mail). What is in an archive or in the Recycle Bin isn't: the list
    /// extracts the first, and Restore is for the second.
    pub(super) fn pointer_moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = &self.press else {
            self.tracking.set(false);
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.pointer_released();
            return;
        }
        let (dx, dy) = (
            f32::from(event.position.x - press.at.x),
            f32::from(event.position.y - press.at.y),
        );
        if dx.hypot(dy) < DRAG_AFTER {
            return;
        }
        let (which, index) = (press.which, press.index);
        self.pointer_released();
        let Some(entry) = self.side(which).entry(index) else {
            return;
        };
        if is_archived(entry) || is_recycled(entry) {
            return;
        }
        let ended = start_drag(cx, vec![entry.path.clone()], false);
        cx.spawn_in(window, async move |this, cx| {
            let result = ended.await;
            this.update_in(cx, |this, window, cx| match result {
                // Moved away: what the columns list is out of date.
                Ok(effect) if effect == "move" || effect == "none" => {
                    for which in [Which::Parent, Which::Next] {
                        let path = this.side(which).path.clone();
                        this.load(which, path, cx);
                    }
                }
                Ok(_) => {}
                Err(reason) => {
                    window.push_notification(
                        Notification::error(reason.to_string()).title(t!("Couldn't drag these items")),
                        cx,
                    );
                }
            })
            .ok();
        })
        .detach();
    }

    /// No press is under way any more (the button went up, anywhere).
    pub(super) fn pointer_released(&mut self) {
        self.press = None;
        self.tracking.set(false);
    }

    /// Where a drop of `dragged` at `at` would go in the column whose list is at `list` (window pixels): a folder
    /// row under the pointer takes it, else the folder the column lists. With the folder it goes into. None where
    /// nothing can be dropped (what the list refuses: a read-only place, where the files already are).
    pub(super) fn drop_target(
        &self,
        which: Which,
        at: Point<Pixels>,
        list: Bounds<Pixels>,
        dragged: &[PathBuf],
        window: &Window,
    ) -> Option<(DropOver, PathBuf)> {
        let side = self.side(which);
        let height = f32::from(space(7.).to_pixels(window.rem_size()));
        let scrolled = -f32::from(side.scroll.0.borrow().base_handle.offset().y);
        let line = (f32::from(at.y - list.origin.y) + scrolled) / height;
        let row = (line >= 0.).then_some(saturating_usize(line));
        let over_folder = row.and_then(|row| {
            side.entry(row)
                .and_then(drop_path)
                .map(|path| (row, path.to_path_buf()))
        });
        let (place, dest) = if let Some((row, path)) = over_folder {
            (DropOver::Row(which, row), path)
        } else {
            let folder = side.path.as_deref().filter(|path| is_folder_path(path))?;
            (DropOver::Column(which), PathBuf::from(folder))
        };
        // Paths inside an archive are text.
        if dest.to_str().is_some_and(in_archive_path) {
            return None;
        }
        // Where they all are already, or into one of them: nothing to do there.
        if !is_bin(&dest) && !dragged.iter().any(|path| droppable(path, &dest)) {
            return None;
        }
        Some((place, dest))
    }

    /// What a folder is called on the dragged picture, with the words for copying and moving into it.
    pub(super) fn drop_words(dest: &Path, cx: &App) -> Under {
        // The name is only shown.
        drops::into_folder(explorer(cx).read(cx).tab_name(&into_text(dest)), is_bin(dest))
    }

    /// Files are dragged over the window (every listener hears every move): when the pointer is over this column's
    /// list, says what a drop there would do, and lights the place.
    pub(super) fn files_over(
        &mut self,
        which: Which,
        event: &DragMoveEvent<ExternalPaths>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.side_mut(which).list_at = event.bounds;
        let found = if event.bounds.contains(&event.event.position) {
            self.drop_target(which, event.event.position, event.bounds, drops::dragged(event), window)
        } else {
            None
        };
        if let Some((_, dest)) = &found {
            drops::answer(cx, Answer::Accept(Self::drop_words(dest, cx)));
        }
        let place = found.map(|(place, _)| place);
        // Only this column's own light is put out: the other column answers for itself.
        let mine = matches!(&self.drop_over, Some(DropOver::Column(w) | DropOver::Row(w, _)) if *w == which);
        if (place.is_some() || mine) && self.drop_over != place {
            self.drop_over = place;
            cx.notify();
        }
    }

    /// Files were dropped on a column: copied into the folder under the pointer, or moved with Shift (as the drag's
    /// picture said); on the Recycle Bin, recycled.
    pub(super) fn files_dropped(
        &mut self,
        which: Which,
        dropped: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drop_over = None;
        cx.notify();
        let moves = match drops::effect(cx) {
            DropEffect::None => return,
            DropEffect::Move => true,
            DropEffect::Copy | DropEffect::Link => false,
        };
        let paths = dropped.paths();
        let list = self.side(which).list_at;
        let Some((_, dest)) = self.drop_target(which, window.mouse_position(), list, paths, window) else {
            return;
        };
        let paths = paths.to_vec();
        let pane = self.pane;
        explorer(cx).update(cx, |explorer, cx| {
            explorer.focus_pane(pane, cx);
            Explorer::drop_files(paths, &dest, moves, cx).detach();
        });
    }
}
