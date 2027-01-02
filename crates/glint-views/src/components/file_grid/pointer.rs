//! What the pointer does on the grid: a press on a tile and what it turns into, the rectangle that selects, and
//! zooming.

use super::{
    Arc, ContentPoint, Context, DRAG_AFTER, FileEntry, FileGrid, FileGridEvent, Instant, MARQUEE_AFTER, MARQUEE_EDGE,
    Marquee, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Path, PathBuf, PinchEvent, Pixels, Point,
    Press, ScrollEvent, Window, is_archive_file, is_archived, is_recycled, scrub,
};
use crate::components::file_list::pointer::EDGE_ROWS;
use crate::components::file_list::{goes_up, open_pressed, opens_once_held};
use crate::frames::each_frame;
use glint_model::paths::into_text;
use gpui_kit::Modifiers;
use std::time::Duration;

impl FileGrid {
    /// Selects the item `path` as well, or takes it out of the selection, as Ctrl and a click on its tile do.
    pub(super) fn pick(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.activate_pane(cx);
        self.explorer
            .update(cx, |explorer, cx| explorer.toggle_selected(path, cx));
    }

    /// A press on tile `index`, and the double-click that opens.
    pub(super) fn tile_down(
        &mut self,
        index: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dragging = None;
        window.focus(&self.focus, cx);
        self.activate_pane(cx);
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let Some(entry) = rows.get(index).cloned() else {
            return;
        };
        let additive = event.modifiers.control || event.modifiers.platform;
        match event.button {
            // The middle button scrolls; its click opens the folder (or archive) in a new tab.
            MouseButton::Middle => {
                let opens = ((entry.dir || is_archive_file(&entry)) && !is_recycled(&entry)).then_some(entry.path);
                self.middle_down(opens, event.position, window, cx);
            }
            // Right-click keeps a selection the item is in, else selects it alone.
            MouseButton::Right => {
                if !selection.contains(&entry.path) {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_only(Some(entry.path.as_path()), cx));
                }
            }
            MouseButton::Left => {
                let keep =
                    !event.modifiers.shift && !additive && selection.contains(&entry.path) && selection.len() > 1;
                self.explorer.update(cx, |explorer, cx| {
                    // The first click of what may be a double-click reads the folder ahead.
                    if entry.dir {
                        explorer.prefetch_folder(&entry.path, cx);
                    }
                    if event.modifiers.shift {
                        explorer.select_range(&rows, index, additive, cx);
                    } else if additive {
                        explorer.toggle_selected(&entry.path, cx);
                    } else if keep {
                        // The others stay selected until release (so all of them can be dragged); the focus and the
                        // anchor move to this one at once.
                        explorer.set_focus(Some(entry.path.as_path()), Some(entry.path.as_path()), cx);
                    } else {
                        explorer.select_only(Some(entry.path.as_path()), cx);
                    }
                });
                let opens_twice = window.clicks_on(into_text(&entry.path), event.click_count) == 2;
                let opens = if opens_twice || glint_win::input::by_pen_or_finger() {
                    None
                } else {
                    opens_once_held(entry.clone(), event.modifiers, window, cx, |grid, entry, window, cx| {
                        grid.press = None;
                        grid.sync_busy();
                        open_pressed(&grid.explorer, entry, Modifiers::default(), window, cx);
                    })
                };
                self.press = Some(Press {
                    at: event.position,
                    narrow_to: keep.then(|| entry.path.clone()),
                    _opens: opens,
                });
                self.sync_busy();
                if opens_twice {
                    open_pressed(&self.explorer, &entry, event.modifiers, window, cx);
                }
            }
            MouseButton::Navigate(_) => {}
        }
    }

    /// The button went up on tile `index`: a right-click asks for the menu.
    pub(super) fn tile_context_menu(&mut self, index: usize, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some((rows, _)) = self.snapshot(cx) else {
            return;
        };
        if let Some(entry) = rows.get(index) {
            cx.emit(FileGridEvent::ContextMenu {
                path: entry.path.clone(),
                position: event.position,
                shift: event.modifiers.shift,
            });
        }
    }

    /// Resting on any tile finds out what isn't known about its item (`aware::rest_on`). Hovering a folder tile reads
    /// it ahead; leaving it lets go. A video tile gets its scrub overlay while the pointer is on it, and only then.
    pub(super) fn tile_hover(&mut self, index: usize, hovered: bool, window: &Window, cx: &mut Context<Self>) {
        let Some((rows, _)) = self.snapshot(cx) else {
            return;
        };
        let Some(entry) = rows.get(index) else {
            return;
        };
        // Resting on a tile finds out what isn't known about its item, so its menu opens knowing it;
        // leaving before the wait is over asks nothing.
        self.resting = if hovered {
            crate::aware::rest_on(entry.clone(), cx)
        } else {
            None
        };
        let path = entry.path.clone();
        if scrub::scrubbable(entry) {
            if hovered {
                let tiling = self.metrics.as_ref().map(|metrics| &metrics.tiling);
                let thumb = tiling.map_or(self.thumb, |tiling| tiling.square(index, self.thumb));
                self.scrub.enter(entry, thumb, window.scale_factor(), cx);
                cx.notify();
            } else if self.scrub.leave(&path) {
                cx.notify();
            }
            return;
        }
        // The other files only rest (above): there is nothing to read ahead.
        if !entry.dir {
            return;
        }
        self.explorer.update(cx, |explorer, cx| {
            if hovered {
                explorer.hover_folder(&path, cx);
            } else {
                explorer.leave_folder();
            }
        });
    }

    /// A press on the empty part: without Ctrl or Shift it clears the selection, and dragging draws a marquee that
    /// selects what it covers, added to what was selected with Ctrl or Shift.
    pub(super) fn background_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging = None;
        window.focus(&self.focus, cx);
        self.activate_pane(cx);
        if event.button == MouseButton::Middle {
            self.middle_down(None, event.position, window, cx);
        }
        if event.button != MouseButton::Left || goes_up(&self.explorer, event, window, cx) {
            return;
        }
        let base = if event.modifiers.control || event.modifiers.shift {
            self.snapshot(cx)
                .map(|(_, selection)| selection.iter().map(Path::to_path_buf).collect())
                .unwrap_or_default()
        } else {
            self.explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
            Vec::new()
        };
        self.marquee = Some(Marquee {
            start: self.content_point(event.position),
            pointer: event.position,
            base,
            shown: false,
            last: None,
        });
        // Held near the top or bottom, the body scrolls, and what comes into view is covered too.
        self.marquee_scroll = Some(each_frame(FileGrid::scroll_at_edge, window, cx));
        self.sync_busy();
    }

    /// A window position as a point in the content: x from the body's left edge, y from the content's top.
    pub(super) fn content_point(&self, at: Point<Pixels>) -> ContentPoint {
        let body = self.body.get();
        ContentPoint {
            x: f32::from(at.x - body.origin.x),
            y: f32::from(at.y - body.origin.y) + self.scroll_top(),
        }
    }

    /// The pointer moved with a marquee under way.
    fn marquee_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.stop_pointer();
            cx.notify();
            return;
        }
        let here = self.content_point(event.position);
        let Some(marquee) = &mut self.marquee else {
            return;
        };
        marquee.pointer = event.position;
        // Small movements are a click on the empty part, not a marquee.
        let moved =
            (here.x - marquee.start.x).abs() >= MARQUEE_AFTER || (here.y - marquee.start.y).abs() >= MARQUEE_AFTER;
        if moved {
            marquee.shown = true;
        }
        if marquee.shown {
            self.marquee_apply(cx);
            cx.notify();
        }
    }

    /// Selects what the marquee covers now: the tiles under its rectangle, with what was selected at the start when
    /// Ctrl or Shift was held. The first tile it covers is the anchor, the last the focus.
    fn marquee_apply(&mut self, cx: &mut Context<Self>) {
        let (Some(metrics), Some((rows, _))) = (&self.metrics, self.snapshot(cx)) else {
            return;
        };
        let Some(marquee) = &self.marquee else {
            return;
        };
        let (a, b) = (marquee.start, self.content_point(marquee.pointer));
        let mut hits = metrics.tiling.hits(metrics.along(a), metrics.along(b));
        hits.retain(|tile| *tile < rows.len());
        let (first, last) = (hits.first().copied(), hits.last().copied());
        let summary = (hits.len(), first, last);
        if marquee.last == Some(summary) {
            return;
        }
        let mut chosen = marquee.base.clone();
        chosen.extend(hits.iter().filter_map(|&i| rows.get(i)).map(|entry| entry.path.clone()));
        let path_of = |i: Option<usize>| i.and_then(|i| rows.get(i)).map(|entry| entry.path.clone());
        let (anchor, focus) = (path_of(first), path_of(last));
        if let Some(marquee) = &mut self.marquee {
            marquee.last = Some(summary);
        }
        self.explorer.update(cx, |explorer, cx| {
            explorer.set_selection(chosen, anchor.as_deref(), focus.as_deref(), cx);
        });
    }

    /// One step of the grid scrolling under a marquee that is held near the top or bottom.
    fn scroll_at_edge(&mut self, since: Duration, _: &mut Window, cx: &mut Context<Self>) {
        let (Some(metrics), Some(marquee)) = (&self.metrics, &self.marquee) else {
            return;
        };
        if !marquee.shown {
            return;
        }
        let body = self.body.get();
        let (top, bottom) = (f32::from(body.origin.y), f32::from(body.origin.y + body.size.height));
        let y = f32::from(marquee.pointer.y);
        let edge = metrics.room.rem * MARQUEE_EDGE;
        let step = if y < top + edge {
            -1.0
        } else if y > bottom - edge {
            1.0
        } else {
            return;
        };
        let most = (metrics.tiling.height() - f32::from(body.size.height)).max(0.0);
        let by = step * metrics.tiling.row_height() * EDGE_ROWS * since.as_secs_f32();
        let to = (self.scroll_top() + by).clamp(0.0, most);
        if (to - self.scroll_top()).abs() > f32::EPSILON {
            self.set_scroll_top(to);
            self.marquee_apply(cx);
            cx.notify();
        }
    }

    /// The pointer moved with a press, a marquee or a drag out under way: far enough, and a press is a drag.
    pub(super) fn pointer_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.marquee.is_some() {
            self.marquee_moved(event, cx);
            return;
        }
        // The drag out is over once the pointer moves with the button up (nothing moves while Windows has it).
        if self.press.is_none() && self.dragging.is_some() {
            if event.pressed_button.is_none() {
                self.end_drag(cx);
            }
            return;
        }
        let Some(press) = &self.press else {
            self.sync_busy();
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.press = None;
            self.sync_busy();
            return;
        }
        let (dx, dy) = (
            f32::from(event.position.x - press.at.x),
            f32::from(event.position.y - press.at.y),
        );
        if dx.hypot(dy) < DRAG_AFTER {
            return;
        }
        self.press = None;
        self.sync_busy();
        let Some((rows, selection)) = self.snapshot(cx) else {
            return;
        };
        let chosen: Vec<&FileEntry> = rows.iter().filter(|entry| selection.contains(&entry.path)).collect();
        // Out of the Recycle Bin, an item would land named as Windows keeps it there: Restore it instead.
        if chosen.is_empty() || chosen.iter().any(|entry| is_recycled(entry)) {
            return;
        }
        let paths: Vec<PathBuf> = chosen.iter().map(|entry| entry.path.clone()).collect();
        let from_archive = chosen.iter().any(|entry| is_archived(entry));
        // The dragged items show dim (`dragging`) until the drag is over; out of an archive they are extracted
        // first, so those wait for their copies and aren't dimmed.
        if !from_archive {
            self.dragging = Some(Arc::new(chosen.iter().map(|entry| entry.path.clone()).collect()));
            self.sync_busy();
            cx.notify();
        }
        cx.emit(FileGridEvent::DragStart { paths, from_archive });
    }

    /// A button went up anywhere: a press on a multi-selection that wasn't a drag narrows to its item, a second one on a
    /// name renames, and a marquee ends.
    pub(super) fn pointer_released(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        if self.marquee.as_ref().is_some_and(|marquee| marquee.shown) {
            self.marquee_apply(cx);
        }
        let press = self.press.take();
        let had_marquee = self.marquee.is_some();
        self.marquee = None;
        self.marquee_scroll = None;
        self.sync_busy();
        if had_marquee {
            cx.notify();
        }
        let Some(press) = press else { return };
        if let Some(path) = press.narrow_to {
            self.explorer
                .update(cx, |explorer, cx| explorer.select_only(Some(path.as_path()), cx));
        }
        self.name_click.update(cx, |click, cx| click.release(window, cx));
    }

    /// Ctrl+wheel over the grid: bigger tiles (wheel up, away from you, as in Explorer) or smaller ones, and out
    /// to the list past the smallest, unless Settings keep the view ([`Self::zoom_by`]).
    pub(super) fn ctrl_wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        self.zoom_by(crate::stage::Notches::of_wheel(&event.delta), event.position, cx);
    }

    /// A touchpad's pinch over the grid: the fingers apart for bigger tiles, as the wheel.
    pub(super) fn pinched(&mut self, event: &PinchEvent, cx: &mut Context<Self>) {
        self.zoom_by(crate::stage::Notches::of_pinch(event.delta), event.position, cx);
    }

    /// This pane's tiles `steps` sizes bigger (smaller below zero), or medium again for 0. The other pane's stay.
    pub(super) fn zoom_tiles(&mut self, steps: i64, cx: &mut Context<Self>) {
        let pane = self.pane;
        self.explorer.update(cx, |explorer, cx| {
            let tab = explorer.pane_tab_id(pane);
            explorer.zoom_grid(steps, Some(tab), cx);
        });
    }

    /// The zoom, by the wheel or a pinch: `delta` in the wheel's measure (above zero for bigger), the pointer at
    /// `at`. It changes how the folder is laid out, never which folder it is: tiles go a size bigger or smaller
    /// a notch, and a notch out past the smallest is the list ([`FileGridEvent::ZoomOut`]), with the item under
    /// the pointer where it was. At the biggest the pane's stage gives a little, once a spin
    /// ([`FileGridEvent::Limit`]), and at the smallest too for whoever keeps the view.
    fn zoom_by(&mut self, delta: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        // Tiles move to other rows as they zoom, which would make the rename box anew.
        if self.is_renaming() {
            return;
        }
        let turn = self.wheel.turn(delta, Instant::now());
        if turn.steps == 0 {
            return;
        }
        let explorer = self.explorer.read(cx);
        let tab = Some(explorer.pane_tab_id(self.pane));
        let inward = turn.steps > 0;
        if explorer.zoomed_size(turn.steps, tab, cx) != explorer.tile_size(tab, cx) {
            self.zoom_tiles(turn.steps, cx);
        } else if !inward && !crate::state::settings(cx).grid.zoom_keeps_view {
            let anchor = self.anchor_at(Some(at));
            cx.emit(FileGridEvent::ZoomOut { anchor });
        } else if self.wheel.first_bump() {
            cx.emit(FileGridEvent::Limit { inward });
        }
    }
}
