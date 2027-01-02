//! A press on a row or on the empty part and what it opens or selects, and resting the pointer on a row.

use super::{FileList, FileListEvent};
use crate::components::preview::{self, Found, FoundAt};
use crate::explorer::{Explorer, OpenHow, Selection};
use crate::kit::prelude::*;
use crate::{actions, state};
use glint_model::entries::{FileEntry, is_archive_file, is_recycled};
use glint_model::location::Location;
use glint_model::paths::{in_archive_path, into_text};
use std::path::Path;
use std::time::{Duration, Instant};

impl FileList {
    /// This list takes the keyboard, and its pane becomes the one the keys and the toolbar act on.
    pub(super) fn take_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        let pane = self.pane;
        self.explorer.update(cx, |explorer, cx| explorer.focus_pane(pane, cx));
    }

    /// Selects the item `path` as well, or takes it out of the selection, as Ctrl and a click on its row do.
    pub(super) fn pick(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.take_focus(window, cx);
        self.explorer
            .update(cx, |explorer, cx| explorer.toggle_selected(path, cx));
    }

    /// The pointer came to the folder `path`, or left it. Its row says what the folder holds (read ahead) only while the
    /// pointer is on it, so the row is drawn again when there is something to say, and not otherwise: moving over the
    /// plain rows draws nothing.
    pub(super) fn hover_folder_row(&mut self, path: &Path, hovered: bool, cx: &mut Context<Self>) {
        let on = self.hovered_folder.as_deref() == Some(path);
        if hovered == on {
            return;
        }
        if hovered {
            self.hovered_folder = Some(path.to_path_buf());
        } else {
            self.hovered_folder = None;
        }
        if self.peeks.has(path) {
            cx.notify();
        }
    }

    /// The pointer came to row `i`, or left it: resting there finds out what isn't known about its item, so its
    /// menu opens knowing it. Leaving before the wait is over asks nothing.
    pub(super) fn rest_on_row(&mut self, i: usize, hovered: bool, cx: &mut Context<Self>) {
        self.resting = None;
        if !hovered {
            return;
        }
        let entry = self
            .explorer
            .read(cx)
            .pane_tab(self.pane)
            .and_then(|tab| tab.rows.get(i).cloned());
        if let Some(entry) = entry {
            self.resting = crate::aware::rest_on(entry, cx);
        }
    }

    /// A press on a line under a file's row (a line of it that matched the search): the file's row is pressed, and
    /// the file's preview shows what was found in it (`spot`). Pressed twice, the line opens in the editor Settings
    /// names, at that line, and a document as its row does. The "more matching lines" line (`expands`: the file) lists
    /// the rest of them under the row instead.
    pub(super) fn hit_down(
        &mut self,
        row: usize,
        event: &MouseDownEvent,
        spot: Option<&Found>,
        expands: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let after_expanding = self
            .expanded_at
            .is_some_and(|at| at.elapsed() < Duration::from_millis(600));
        if let (MouseButton::Left, false, Some(Found { path, at })) = (event.button, after_expanding, spot)
            && let FoundAt::Line { line, .. } = *at
            && !in_archive_path(path)
            && window.clicks_on(path.clone(), event.click_count) == 2
        {
            cx.stop_propagation();
            self.take_focus(window, cx);
            self.open_at_line(path, line, cx);
            return;
        }
        self.row_down(row, event, window, cx);
        if event.button != MouseButton::Left {
            return;
        }
        // Ctrl may have taken the file out of the selection: nothing is to show its line then.
        let is_selected = self.explorer.read(cx).pane_tab(self.pane).is_some_and(|tab| {
            let pressed = tab.rows.get(row);
            pressed.is_some_and(|entry| tab.selection.contains(&entry.path))
        });
        if let (Some(found), true) = (spot, is_selected) {
            preview::spot(cx, found.clone());
        }
        if let Some(path) = expands {
            self.expanded_at = Some(Instant::now());
            let tab = self.explorer.read(cx).pane_tab(self.pane).map(|tab| tab.id);
            if let Some(tab) = tab {
                self.explorer
                    .update(cx, |explorer, cx| explorer.expand_hits(tab, path, cx));
            }
        }
    }

    /// Opens `path` in the editor Settings names, at `line` (from 1); with none named, in the file's own app.
    fn open_at_line(&mut self, path: &str, line: u64, cx: &mut Context<Self>) {
        let how = match state::editor(cx) {
            Some(editor) => OpenHow::EditorAt { editor, line },
            None => OpenHow::Default,
        };
        self.explorer.update(cx, |explorer, cx| {
            explorer.open_on_disk(Path::new(path), &how, cx).detach();
        });
    }

    /// The left button pressed on row `i` itself: [`Self::row_down`]. Beside its icon and name (`on_name` says so) a drag
    /// from there draws the rectangle that one from the empty part does, unless the item was selected already. A pen and a
    /// finger move the item from anywhere on its row.
    pub(super) fn row_pressed(
        &mut self,
        i: usize,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let on_name = std::mem::take(&mut self.on_name);
        let before = self.explorer.read(cx).pane_tab(self.pane).and_then(|tab| {
            let item = tab.rows.get(i)?;
            (!tab.selection.contains(&item.path)).then(|| tab.selection.clone())
        });
        self.row_down(i, event, window, cx);
        if let (Some(press), Some(before), false, false) = (&mut self.press, before, on_name, (self.by_hand)()) {
            let additive = event.modifiers.control || event.modifiers.platform || event.modifiers.shift;
            press.sweeps = Some(if additive { before } else { Selection::default() });
        }
    }

    /// A button pressed on row `i`: Ctrl toggles, Shift selects from the anchor, a plain press selects only it (but
    /// keeps a selection of several until release, so it can be dragged), a double-click opens, the right button
    /// selects it if it isn't and asks for its menu, the middle button opens a folder in a new tab.
    pub(super) fn row_down(&mut self, i: usize, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.take_focus(window, cx);
        let Some((rows, selection)) = self
            .explorer
            .read(cx)
            .pane_tab(self.pane)
            .map(|tab| (tab.rows.clone(), tab.selection.clone()))
        else {
            return;
        };
        let Some(entry) = rows.get(i).cloned() else { return };
        let additive = event.modifiers.control || event.modifiers.platform;
        match event.button {
            MouseButton::Middle => {
                let opens = ((entry.dir || is_archive_file(&entry)) && !is_recycled(&entry)).then_some(entry.path);
                self.middle_down(opens, event.position, window, cx);
            }
            MouseButton::Right => {
                if !selection.contains(&entry.path) {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.select_only(Some(entry.path.as_path()), cx));
                }
                cx.emit(FileListEvent::ContextMenu {
                    target: Some(entry.path),
                    at: Some(event.position),
                    shift: event.modifiers.shift,
                });
            }
            MouseButton::Left => {
                // The first click of what may be a double-click reads a folder ahead.
                if entry.dir {
                    self.explorer
                        .update(cx, |explorer, cx| explorer.prefetch_folder(&entry.path, cx));
                }
                let keep =
                    !event.modifiers.shift && !additive && selection.contains(&entry.path) && selection.len() > 1;
                self.explorer.update(cx, |explorer, cx| {
                    if event.modifiers.shift {
                        explorer.select_range(&rows, i, additive, cx);
                    } else if additive {
                        explorer.toggle_selected(&entry.path, cx);
                    } else if keep {
                        // The pressed item takes the focus and the anchor while the selection stays, so all of it can
                        // be dragged; it narrows on release.
                        explorer.set_focus(Some(entry.path.as_path()), Some(entry.path.as_path()), cx);
                    } else {
                        explorer.select_only(Some(entry.path.as_path()), cx);
                    }
                });
                if window.clicks_on(into_text(&entry.path), event.click_count) == 2 {
                    self.press = None;
                    self.tracking.set(true);
                    open_pressed(&self.explorer, &entry, event.modifiers, window, cx);
                    return;
                }
                let opens = if (self.by_hand)() {
                    None
                } else {
                    opens_once_held(entry.clone(), event.modifiers, window, cx, |list, entry, window, cx| {
                        list.press = None;
                        open_pressed(&list.explorer, entry, Modifiers::default(), window, cx);
                    })
                };
                self.begin_press(keep.then_some(entry.path), event.position, opens);
            }
            MouseButton::Navigate(_) => {}
        }
    }

    /// A press on the empty part of the list: without Ctrl or Shift it clears the selection, and dragging from here
    /// draws a rectangle that selects the rows it crosses (added to what was selected with Ctrl or Shift), the list
    /// scrolling while the pointer is held near its top or bottom.
    pub(super) fn background_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.take_focus(window, cx);
        match event.button {
            MouseButton::Left if goes_up(&self.explorer, event, window, cx) => {}
            MouseButton::Left => {
                let additive = event.modifiers.control || event.modifiers.platform || event.modifiers.shift;
                if !additive {
                    self.explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
                }
                self.begin_marquee(event.position, additive, cx);
            }
            MouseButton::Right => {
                self.explorer.update(cx, |explorer, cx| explorer.select_only(None, cx));
                cx.emit(FileListEvent::ContextMenu {
                    target: None,
                    at: Some(event.position),
                    shift: event.modifiers.shift,
                });
            }
            MouseButton::Middle => self.middle_down(None, event.position, window, cx),
            MouseButton::Navigate(_) => {}
        }
    }

    /// The button is let go, and nothing was dragged: a press kept on one item of a selection narrows to it, and a second
    /// one on a name renames.
    pub(super) fn release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(press) = self.press.take() else { return };
        if let Some(path) = press.narrow_to {
            self.explorer
                .update(cx, |explorer, cx| explorer.select_only(Some(path.as_path()), cx));
        }
        self.name_click.update(cx, |click, cx| click.release(window, cx));
    }
}

/// How long the left button has to be down on an item to open it.
const HELD_FOR: Duration = Duration::from_secs(1);

/// What `opens` the item `entry`, on which the left button went down with the keys `held`, once it has been down for
/// [`HELD_FOR`]: for whoever has a mouse or a hand that a double-click doesn't work with
/// ([issue 222](https://github.com/shadijhade/glint/issues/222)). The press keeps it, so it ends with that, when the button is
/// let go or the item is dragged. None unless Settings say so.
pub(crate) fn opens_once_held<V: 'static>(
    entry: FileEntry,
    held: Modifiers,
    window: &Window,
    cx: &Context<V>,
    opens: fn(&mut V, &FileEntry, &mut Window, &mut Context<V>),
) -> Option<Task<()>> {
    if held.modified() || !state::settings(cx).list.hold_opens {
        return None;
    }
    Some(cx.spawn_in(window, async move |view, cx| {
        cx.background_executor().timer(HELD_FOR).await;
        view.update_in(cx, |view, window, cx| opens(view, &entry, window, cx))
            .ok();
    }))
}

/// Opens `entry`, which was pressed twice with the keys `held`, as File Explorer does: with Ctrl a folder in a new tab,
/// and with Alt the item's properties.
pub(crate) fn open_pressed(
    explorer: &Entity<Explorer>,
    entry: &FileEntry,
    held: Modifiers,
    window: &mut Window,
    cx: &mut App,
) {
    let in_new_tab = (held.control || held.platform) && (entry.dir || is_archive_file(entry)) && !is_recycled(entry);
    explorer.update(cx, |explorer, cx| {
        if held.alt || in_new_tab {
            // With Ctrl, the two presses took it into the selection and out again.
            explorer.select_only(Some(entry.path.as_path()), cx);
        }
        if held.alt {
            window.dispatch_action(Box::new(actions::Properties), cx);
        } else if in_new_tab {
            explorer.open_in_new_tab(Location::from_path(entry.path.clone()), cx);
        } else {
            explorer.open_entry(entry, cx).detach();
        }
    });
}

/// Goes up a folder, as Alt+Up does, when `event` is the second press of a double-click on the empty part beside the
/// files and Settings say so. `true` when it was that. The buttons that an empty folder shows aren't the empty part.
pub(crate) fn goes_up(explorer: &Entity<Explorer>, event: &MouseDownEvent, window: &mut Window, cx: &mut App) -> bool {
    if window.default_prevented() || event.modifiers.modified() || !state::settings(cx).list.double_click_up {
        return false;
    }
    // Four quick clicks are two double-clicks, and go up twice.
    let again = window.clicks_on("empty-part", event.click_count).is_multiple_of(2);
    if again {
        explorer.update(cx, |explorer, cx| explorer.go_up(cx).detach());
    }
    again
}
