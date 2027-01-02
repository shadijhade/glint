//! What the pointer does on the list besides clicking: a press on an item that turns into dragging the selection out of
//! the window, a press on the empty part or beside a name that turns into a rectangle selecting the rows it crosses, and
//! the middle button's scrolling (`crate::components::autoscroll`).
//!
//! A canvas under the list registers window-level mouse listeners while a press or a marquee is under way
//! ([`FileList::tracking`] says so), so the drag follows the pointer wherever it goes in the window, and the button
//! going up anywhere ends it.

use super::{DragFromArchive, FileList, FileListEvent, NameClick, Press, ROW_HEIGHT};
use crate::components::autoscroll::{self, Autoscroll, Autoscrolls};
use crate::explorer::{Rows, Selection};
use crate::frames::{Frames, each_frame};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::platform::dragdrop::{self, DragEnd, DragError, Offer};
use glint_model::entries::{FileEntry, is_archived, is_recycled};
use glint_model::grid::{Point as ContentPoint, marquee_lines};
use glint_model::num::saturating_usize;
use glint_model::paths::into_text;
use std::cell::Cell;
use std::collections::HashSet;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A press that moves this far (pixels, in a straight line) with the button down is a drag.
pub(crate) const DRAG_AFTER: f32 = 6.;
/// A marquee shows only once the pointer has moved this far on either axis (`< 4` on both: nothing yet).
const MARQUEE_AFTER: f32 = 4.;
/// How many rows a second the list and the grid scroll while a marquee is held at their edge.
pub(crate) const EDGE_ROWS: f32 = 16.;

/// The lines a marquee covers.
#[derive(Clone, Copy, PartialEq)]
enum Covered {
    /// Not worked out yet.
    Unread,
    /// No line.
    Nothing,
    /// The first and last line.
    Lines(usize, usize),
}

impl From<Option<(usize, usize)>> for Covered {
    fn from(lines: Option<(usize, usize)>) -> Self {
        lines.map_or(Self::Nothing, |(first, last)| Self::Lines(first, last))
    }
}

/// A rectangle being dragged over the list.
pub(super) struct Marquee {
    /// Where the button went down, in the list's content pixels (the scrolled part included).
    start: ContentPoint,
    /// Where the pointer is now, in window pixels.
    pointer: Point<Pixels>,
    /// What was selected before the button went down with Ctrl or Shift held: it stays selected.
    base: Vec<PathBuf>,
    /// The pointer has moved far enough for the rectangle to show.
    drawn: bool,
    /// What the rectangle covered last: a move that changes neither of its lines changes nothing.
    last: Covered,
    /// The frames that the list scrolls with while the pointer is held beyond its top or bottom.
    scroller: Keep<Frames>,
}

/// The window-level mouse listeners a canvas under the list registers each frame: they do nothing unless a
/// press or a marquee is being tracked, or a second click on a name waits to rename.
#[derive(Clone)]
pub(super) struct Tracker {
    this: WeakEntity<FileList>,
    tracking: Rc<Cell<bool>>,
    name_click: Entity<NameClick>,
}

impl Tracker {
    /// Registers the listeners for this frame (call it while painting). `area` is the list's hitbox.
    pub(super) fn track(&self, area: HitboxId, window: &mut Window) {
        let (this, tracking) = (self.this.clone(), self.tracking.clone());
        NameClick::hear_presses(&self.name_click, window);
        // Ctrl+wheel and a pinch zoom: taken before the list scrolls with the wheel (the capture phase comes first),
        // unless the pointer is over something drawn in front of the list, such as Quick Look, which takes them. A
        // pinch is tested as the wheel is: hover would say no while the keyboard was used last.
        window.on_mouse_event({
            let this = this.clone();
            move |event: &ScrollEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.modifiers.control && area.should_handle_scroll(window) {
                    let delta = crate::stage::Notches::of_wheel(&event.delta);
                    this.update(cx, |this, cx| this.zoom_by(delta, event.position, window, cx))
                        .ok();
                    cx.stop_propagation();
                }
            }
        });
        window.on_mouse_event({
            let this = this.clone();
            move |event: &PinchEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && area.should_handle_scroll(window) {
                    let delta = crate::stage::Notches::of_pinch(event.delta);
                    this.update(cx, |this, cx| this.zoom_by(delta, event.position, window, cx))
                        .ok();
                    cx.stop_propagation();
                }
            }
        });
        window.on_mouse_event({
            let (this, tracking) = (this.clone(), tracking.clone());
            move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && tracking.get() {
                    this.update(cx, |this, cx| this.pointer_moved(event, window, cx)).ok();
                }
            }
        });
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && tracking.get() && event.button == MouseButton::Left {
                this.update(cx, |this, cx| this.pointer_released(window, cx)).ok();
            }
        });
    }
}

/// The future of a drag that ends when the shell's drag loop does.
pub(crate) type Dragging = Pin<Box<dyn Future<Output = Result<DragEnd, DragError>>>>;

/// Starts dragging `paths` out of the window, offering what `offer` says. `platform::dragdrop` posts the modal loop
/// to the window's message pump itself.
#[cfg(not(any(test, feature = "test-support")))]
pub(crate) fn start_drag(cx: &App, paths: Vec<PathBuf>, offer: Offer) -> Dragging {
    Box::pin(dragdrop::start_drag_out(cx, crate::core_bridge::MAIN, paths, offer))
}

thread_local! {
    /// Tests only: the drags that were started, each with what it offered, in place of the shell's drag loop.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) static STARTED: std::cell::RefCell<Vec<(Vec<PathBuf>, Offer)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) fn start_drag(_: &App, paths: Vec<PathBuf>, offer: Offer) -> Dragging {
    STARTED.with(|started| started.borrow_mut().push((paths, offer)));
    Box::pin(async { Ok(DragEnd::Dropped(dragdrop::DropEffect::Copy)) })
}

impl FileList {
    /// The zoom, by the wheel (with Ctrl) or a pinch: `delta` in the wheel's measure (above zero toward the
    /// eye), the pointer at `at`. It changes how the folder is laid out, never which folder it is: a notch in is
    /// the grid at its smallest tiles ([`FileListEvent::ZoomIn`]), with the item under the pointer where it was.
    /// The list is as far out as the zoom goes, and columns have one size: there the pane's stage gives a
    /// little, once a spin ([`FileListEvent::Limit`]), as it does at once for whoever keeps the view. Nothing while a
    /// name is being typed.
    pub(super) fn zoom_by(&mut self, delta: f32, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        let turn = self.wheel.turn(delta, Instant::now());
        if turn.steps == 0 {
            return;
        }
        let inward = turn.steps > 0;
        let Some(tab) = self.explorer.read(cx).pane_tab(self.pane) else {
            return;
        };
        if tab.renaming.is_some() {
            return;
        }
        let leaves = !crate::state::settings(cx).grid.zoom_keeps_view;
        if inward && leaves && tab.view == crate::explorer::ViewMode::List {
            let anchor = self.anchor_at(Some(at), window);
            cx.emit(FileListEvent::ZoomIn { anchor });
        } else if self.wheel.first_bump() {
            cx.emit(FileListEvent::Limit { inward });
        }
    }

    /// The list's scroll, in pixels from the top.
    pub(super) fn scroll_top(&self) -> f32 {
        -f32::from(self.scroll.0.borrow().base_handle.offset().y)
    }

    /// The first of `rows` that is in view, and how many fit in it.
    pub(super) fn in_view(&self, rows: &Rows, window: &Window) -> (usize, usize) {
        let line = f32::from(ROW_HEIGHT.to_pixels(window.rem_size()));
        let top = saturating_usize(self.scroll_top() / line);
        let page = saturating_usize(f32::from(self.area.get().size.height) / line).max(1);
        // A group's title has no row, nor has a line that matched a search.
        let first = (top..top + page).find_map(|at| layout_rows::row_of_line(rows, at));
        (first.unwrap_or(0), page)
    }

    /// A window position in the list's content pixels: from its left edge, from its top with the scrolled part
    /// included.
    fn content_point(&self, at: Point<Pixels>) -> ContentPoint {
        let area = self.area.get();
        ContentPoint {
            x: f32::from(at.x - area.origin.x),
            y: f32::from(at.y - area.origin.y) + self.scroll_top(),
        }
    }

    /// What the canvas under the list needs to register the window-level mouse listeners each frame.
    pub(super) fn tracker(&self) -> Tracker {
        Tracker {
            this: self.this.clone(),
            tracking: self.tracking.clone(),
            name_click: self.name_click.clone(),
        }
    }

    /// Nothing is pressed any more: the window listeners can rest.
    fn stop_tracking_if_idle(&self) {
        if self.press.is_none() && self.marquee.is_none() {
            self.tracking.set(false);
        }
    }

    /// A press on an item may turn into a drag: remembered with where it began (`press.current`).
    /// What opens the item when the button stays down on it goes with the press.
    pub(super) fn begin_press(&mut self, narrow_to: Option<PathBuf>, at: Point<Pixels>, opens: Option<Task<()>>) {
        self.press = Some(Press {
            narrow_to,
            at,
            sweeps: None,
            _opens: opens,
        });
        self.tracking.set(true);
    }

    /// The pointer moved while a press or a marquee is tracked.
    pub(super) fn pointer_moved(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            // The button went up where this window didn't hear it (outside it, or while a menu had the mouse).
            self.press = None;
            self.marquee = None;
            self.stop_tracking_if_idle();
            cx.notify();
            return;
        }
        if let Some(marquee) = self.marquee.as_mut() {
            marquee.pointer = event.position;
            self.update_marquee(window, cx);
            return;
        }
        let Some(press) = &self.press else {
            self.stop_tracking_if_idle();
            return;
        };
        let (dx, dy) = (
            f32::from(event.position.x - press.at.x),
            f32::from(event.position.y - press.at.y),
        );
        if dx.hypot(dy) >= DRAG_AFTER {
            let Some(press) = self.press.take() else { return };
            if let Some(kept) = press.sweeps {
                self.marquee_from(press.at, &kept);
                if let Some(marquee) = self.marquee.as_mut() {
                    marquee.pointer = event.position;
                }
                self.update_marquee(window, cx);
                return;
            }
            self.stop_tracking_if_idle();
            self.drag_out(window, cx);
        }
    }

    /// The left button went up: a marquee ends, a press kept on one item of a selection narrows to it.
    pub(super) fn pointer_released(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.marquee.is_some() {
            self.commit_marquee(window, cx);
            self.marquee = None;
            cx.notify();
        }
        self.release(window, cx);
        self.stop_tracking_if_idle();
    }

    /// The middle button went down at `at`, on a row of `opens` (the folder or archive its click opens in a new tab)
    /// or of nothing to open, or on the empty part: the list scrolls with it.
    pub(super) fn middle_down(
        &mut self,
        opens: Option<PathBuf>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let handle = self.scroll.0.borrow().base_handle.clone();
        autoscroll::press(self, at, opens, handle, window, cx);
    }

    /// The selection is dragged out of the window, into File Explorer, the desktop, a mail (or the other pane).
    /// Items in an archive are extracted first, which is the archive part's: the list only says so. Items in
    /// the Recycle Bin can't be dragged (they would land named as Windows keeps them there: Restore instead).
    fn drag_out(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, rows, selection)) = self
            .explorer
            .read(cx)
            .pane_tab(self.pane)
            .map(|tab| (tab.id, tab.rows.clone(), tab.selection.clone()))
        else {
            return;
        };
        let chosen: Vec<&FileEntry> = rows.iter().filter(|entry| selection.contains(&entry.path)).collect();
        if chosen.is_empty() || chosen.iter().any(|entry| is_recycled(entry)) {
            return;
        }
        if chosen.iter().any(|entry| is_archived(entry)) {
            // Paths inside an archive are text.
            let paths = chosen.iter().map(|entry| into_text(&entry.path)).collect();
            cx.emit(DragFromArchive { paths });
            return;
        }
        let paths: Vec<PathBuf> = chosen.iter().map(|entry| entry.path.clone()).collect();
        self.dragging = Arc::new(paths.iter().cloned().collect::<HashSet<_>>());
        cx.notify();
        let ended = start_drag(cx, paths, Offer::Any);
        cx.spawn_in(window, async move |this, cx| {
            let ended = ended.await;
            this.update_in(cx, |this, window, cx| {
                this.dragging = Arc::new(HashSet::new());
                dragdrop::finish_drag(ended, window, cx, |cx| {
                    this.explorer
                        .update(cx, |explorer, cx| explorer.reload(Some(id), cx).detach());
                });
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// A press on the empty part starts a marquee. Nothing shows until the pointer has moved; what was selected stays
    /// selected where it is `additive`.
    pub(super) fn begin_marquee(&mut self, at: Point<Pixels>, additive: bool, cx: &App) {
        let kept = match (additive, self.explorer.read(cx).pane_tab(self.pane)) {
            (true, Some(tab)) => tab.selection.clone(),
            _ => Selection::default(),
        };
        self.marquee_from(at, &kept);
    }

    /// A marquee starts at `at`, and `kept` stays selected with what it covers.
    fn marquee_from(&mut self, at: Point<Pixels>, kept: &Selection) {
        self.marquee = Some(Marquee {
            start: self.content_point(at),
            pointer: at,
            base: kept.iter().map(Path::to_path_buf).collect(),
            drawn: false,
            last: Covered::Unread,
            scroller: Keep::default(),
        });
        self.tracking.set(true);
    }

    /// The pointer or the scroll changed: the rectangle follows, and the rows it covers are selected.
    fn update_marquee(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pointer) = self.marquee.as_ref().map(|marquee| marquee.pointer) else {
            return;
        };
        let end = self.content_point(pointer);
        let newly_drawn = {
            let Some(marquee) = self.marquee.as_mut() else { return };
            if !marquee.drawn
                && (end.x - marquee.start.x).abs() < MARQUEE_AFTER
                && (end.y - marquee.start.y).abs() < MARQUEE_AFTER
            {
                return;
            }
            !std::mem::replace(&mut marquee.drawn, true)
        };
        if newly_drawn {
            // Held beyond the top or bottom, the list scrolls, and what comes into view is covered too.
            let scroller = each_frame(FileList::scroll_at_edge, window, cx);
            if let Some(marquee) = self.marquee.as_mut() {
                marquee.scroller.hold(scroller);
            }
        }
        cx.notify();
        self.commit_marquee(window, cx);
    }

    /// One step of the list scrolling under a held marquee, towards the edge the pointer is at or beyond.
    pub(super) fn scroll_at_edge(&mut self, since: Duration, window: &mut Window, cx: &mut Context<Self>) {
        let Some(marquee) = self.marquee.as_ref().filter(|marquee| marquee.drawn) else {
            return;
        };
        let area = self.area.get();
        let edge = space(6.).to_pixels(window.rem_size());
        let step = if marquee.pointer.y < area.origin.y + edge {
            -1.
        } else if marquee.pointer.y > area.bottom() - edge {
            1.
        } else {
            0.
        };
        if step != 0. {
            let row = f32::from(ROW_HEIGHT.to_pixels(window.rem_size()));
            let handle = self.scroll.0.borrow().base_handle.clone();
            let most = f32::from(handle.max_offset().y).max(0.);
            let top = (self.scroll_top() + step * row * EDGE_ROWS * since.as_secs_f32()).clamp(0., most);
            handle.set_offset(point(px(0.), px(-top)));
            self.update_marquee(window, cx);
        }
    }

    /// Selects what the rectangle covers now, if that differs from last time: the rows it crosses, added to what was
    /// selected with Ctrl or Shift; the first of them is the anchor, the last has the focus.
    fn commit_marquee(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(marquee) = self.marquee.as_ref().filter(|marquee| marquee.drawn) else {
            return;
        };
        let end = self.content_point(marquee.pointer);
        let start = marquee.start;
        let Some(rows) = self.explorer.read(cx).pane_tab(self.pane).map(|tab| tab.rows.clone()) else {
            return;
        };
        let height = f32::from(ROW_HEIGHT.to_pixels(window.rem_size()));
        // Asked as two numbers first: the pointer moves many times within the same rows, and a rectangle over a big
        // folder would list every row it covers each time.
        let covered = marquee_lines(start, end, layout_rows::line_count(&rows), height);
        let Some(marquee) = self.marquee.as_mut() else { return };
        if marquee.last == Covered::from(covered) {
            return;
        }
        marquee.last = covered.into();
        // Grouped, the list's lines are headers and rows: what is covered is the run of rows among them. The header of a
        // folded group is all of its rows.
        let run = covered.and_then(|(first, last)| {
            let ends = |line| layout_rows::rows_of_line(&rows, line);
            let (from, _) = (first..=last).find_map(ends)?;
            let (_, to) = (first..=last).rev().find_map(ends)?;
            Some((from, to))
        });
        let base = &marquee.base;
        self.explorer.update(cx, |explorer, cx| {
            if let Some((first, last)) = run.filter(|_| base.is_empty()) {
                explorer.select_rows(&rows, first, last, cx);
                return;
            }
            let path_at = |i| rows.get(i).map(|entry: &FileEntry| entry.path.as_path());
            let hits = run
                .into_iter()
                .flat_map(|(first, last)| first..=last)
                .filter_map(path_at);
            let (anchor, focus) = run.map_or((None, None), |(first, last)| (path_at(first), path_at(last)));
            explorer.set_selection(base.iter().map(PathBuf::as_path).chain(hits), anchor, focus, cx);
        });
    }

    /// The rectangle, as a box in the list's own pixels (its top is the list's scroll-less top), or None.
    pub(super) fn marquee_bounds(&self) -> Option<Bounds<Pixels>> {
        let marquee = self.marquee.as_ref().filter(|marquee| marquee.drawn)?;
        let end = self.content_point(marquee.pointer);
        let top = self.scroll_top();
        let (left, right) = (marquee.start.x.min(end.x), marquee.start.x.max(end.x));
        let (above, below) = (marquee.start.y.min(end.y) - top, marquee.start.y.max(end.y) - top);
        Some(Bounds::new(
            point(px(left), px(above)),
            size(px(right - left), px(below - above)),
        ))
    }
}

/// Lines and rows of the list's rows: a grouped list has header lines between the rows.
pub(super) mod layout_rows {
    use super::Rows;
    use crate::explorer::Line;

    /// How many lines the list has: its rows, and a header for each group.
    pub(crate) fn line_count(rows: &Rows) -> usize {
        rows.groups().map_or(rows.len(), |groups| groups.lines.len())
    }

    /// The row on line `line`, or None on a group's header (and past the end).
    pub(crate) fn row_of_line(rows: &Rows, line: usize) -> Option<usize> {
        match rows.groups() {
            Some(groups) => groups.lines.get(line).copied().and_then(|at| usize::try_from(at).ok()),
            None => (line < rows.len()).then_some(line),
        }
    }

    /// The first and the last row that line `line` stands for: the row on it, or on a folded group's header all of that.
    pub(crate) fn rows_of_line(rows: &Rows, line: usize) -> Option<(usize, usize)> {
        match rows.line(line) {
            Line::Header(_, header) if header.folded => {
                Some((header.first, (header.first + header.count).checked_sub(1)?))
            }
            _ => row_of_line(rows, line).map(|row| (row, row)),
        }
    }

    /// The line a row is on: for one of a folded group, its header's.
    pub(crate) fn line_of_row(rows: &Rows, row: usize) -> usize {
        match rows.groups() {
            Some(groups) => groups
                .line_of
                .get(row)
                .map_or(row, |&line| usize::try_from(line).unwrap_or(0)),
            None => row,
        }
    }
}

impl Autoscrolls for FileList {
    fn autoscroll(&mut self) -> &mut Option<Autoscroll> {
        &mut self.autoscroll
    }
}
