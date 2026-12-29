//! How many of its tabs a list in the sidebar shows before it scrolls: all of them while the places under the tabs leave
//! room for them, and a few where they don't ([#119](https://github.com/shadijhade/glint/issues/119)).

use super::{BETWEEN, HEADER_HEIGHT, TAB_HEIGHT, TabStrip};
use crate::components::sidebar::Sidebar;
use crate::kit::prelude::*;
use glint_model::num::{nearest_f32, saturating_usize};
use std::cell::Cell;
use std::rc::Rc;

/// How many tabs a list shows however little room there is.
const LEAST_SHOWN: usize = 8;
/// How far off a height can be that is made up of others, each in whole pixels of the screen.
const ROUNDED_OFF: Pixels = px(1.);

/// The room that the lists have, and how many of their tabs they show in it.
pub(super) struct Room {
    /// How tall the strip was laid out last.
    tall: Rc<Cell<Pixels>>,
    /// How tall it can be with nothing under it cut off, and how tall the window was then. None until both were laid out.
    most: Option<(Pixels, Pixels)>,
    /// How many tabs each list has, and how many of them it shows at most.
    tabs: Vec<usize>,
    shown: usize,
    /// How many rows the lists are drawn with past their first few, a part of one on the way.
    past: Cell<f32>,
    /// The places were pressed, and the pointer hasn't left them since. What a press unfolds or folds there stays under the
    /// pointer: the tabs give up the room for it, or take what it leaves, once the pointer is gone.
    held: Rc<Cell<bool>>,
    /// Whether the pointer was over the window when it was drawn last.
    over_window: bool,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            tall: Rc::default(),
            most: None,
            tabs: Vec::new(),
            shown: LEAST_SHOWN,
            past: Cell::default(),
            held: Rc::default(),
            over_window: false,
        }
    }
}

impl Room {
    /// Has lists of so many `tabs`. Says whether each shows fewer of them than it did.
    pub(super) fn is_for(&mut self, tabs: Vec<usize>, window: &Window) -> bool {
        self.tabs = tabs;
        self.past.set(0.);
        let now = self.fits(window);
        now < std::mem::replace(&mut self.shown, now)
    }

    /// How many tabs each list shows at most.
    pub(super) fn shown(&self) -> usize {
        self.shown
    }

    /// Notes that a list is drawn with so many `rows`.
    pub(super) fn draws(&self, rows: f32) {
        let past = (rows - nearest_f32(LEAST_SHOWN)).max(0.);
        self.past.set(self.past.get() + past);
    }

    /// Whether the pointer is over the window now. The sidebar is at the window's edge: a pointer that goes out there has left
    /// the places, and doesn't move over anything else.
    fn heed_window(&mut self, over: bool) {
        if std::mem::replace(&mut self.over_window, over) && !over {
            self.held.set(false);
        }
    }

    /// Told how much room is `left` under the places, now that all is laid out. Says whether the lists show another number of
    /// tabs in it.
    fn has_left(&mut self, left: Pixels, window: &Window) -> bool {
        let high = window.viewport_size().height;
        let is_known = self.most.is_some_and(|(_, then)| then == high);
        if !(is_known && self.held.get()) {
            self.most = Some((self.tall.get() + left, high));
        }
        self.fits(window) != self.shown
    }

    /// How many tabs each list can show at most in the window as it is now.
    fn fits(&self, window: &Window) -> usize {
        let Some((most, high)) = self.most else {
            return LEAST_SHOWN;
        };
        let rem = window.rem_size();
        let room = most + window.viewport_size().height - high;
        let lists = nearest_f32(self.tabs.len());
        let heads = HEADER_HEIGHT.to_pixels(rem) * lists + BETWEEN.to_pixels(rem) * (lists - 1.);
        let rows = |room: Pixels| {
            // The height of one more stays free: a right-click there opens the sidebar's menu, and a folder is pinned there.
            let rows = ((room - heads) / TAB_HEIGHT.to_pixels(rem)).floor() - 1.;
            most_shown(&self.tabs, saturating_usize(rows))
        };
        // One that is there already isn't taken back for a part of a pixel, to come again in the next frame.
        self.shown.clamp(rows(room - ROUNDED_OFF), rows(room + ROUNDED_OFF))
    }

    /// Notes how tall the strip is that this is laid over.
    pub(super) fn measured(&self) -> impl IntoElement + use<> {
        let tall = self.tall.clone();
        canvas(move |bounds, _, _| tall.set(bounds.size.height), |_, (), _, _| {})
            .absolute()
            .inset_0()
    }
}

/// How many tabs each of the lists shows at most, which have so many `tabs`, where there is room for `rows` in all. A list
/// with fewer leaves its room to the other.
fn most_shown(tabs: &[usize], rows: usize) -> usize {
    let shown = |most: usize| tabs.iter().map(|&count| count.min(most)).sum::<usize>();
    let longest = tabs.iter().copied().max().unwrap_or(0).max(LEAST_SHOWN);
    (LEAST_SHOWN..longest)
        .find(|&most| shown(most + 1) > rows)
        .unwrap_or(longest)
}

impl TabStrip {
    /// Laid over the `places` that are under the strip `tabs`, in their box: tells it how much room they leave, once both are
    /// laid out.
    #[must_use]
    pub fn grows_over(tabs: &Entity<Self>, places: &Entity<Sidebar>) -> impl IntoElement + use<> {
        let (places, id) = (places.clone(), tabs.entity_id());
        let tabs = tabs.clone();
        canvas(
            move |_, window, cx| {
                let left = places.read(cx).room_left();
                tabs.update(cx, |strip, _| {
                    // GPUI draws the window again when the pointer comes and when it goes.
                    strip.room.heed_window(window.is_window_hovered());
                    if left.is_some_and(|left| strip.room.has_left(left, window)) {
                        // Not `cx.notify` here: GPUI drops a redraw asked for during a draw. After this frame, it counts.
                        window.on_next_frame(move |_, cx| cx.notify(id));
                    }
                    strip.room.held.clone()
                })
            },
            move |bounds, held, window, _| {
                let (pressed, dropped) = (held.clone(), held.clone());
                window.on_mouse_event(move |event: &MouseDownEvent, _, _, _| {
                    if bounds.contains(&event.position) {
                        pressed.set(true);
                    }
                });
                // A folder that is pinned there by a drag, too.
                window.on_mouse_event(move |event: &MouseUpEvent, _, _, _| {
                    if bounds.contains(&event.position) {
                        dropped.set(true);
                    }
                });
                window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                    if !bounds.contains(&event.position) && held.replace(false) {
                        cx.notify(id);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// How much taller the strip is than it is made where there is no room for more. What is under it shares out the room it
    /// would have then, and so isn't made smaller by each tab that the strip has room for.
    #[must_use]
    pub fn taken(&self, window: &Window) -> Pixels {
        TAB_HEIGHT.to_pixels(window.rem_size()) * self.room.past.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_shows_all_its_tabs_where_there_is_room_and_eight_where_there_isnt() {
        for (tabs, rows, most) in [
            // Few tabs, whatever the room.
            (vec![3], 0, 8),
            (vec![3], 40, 8),
            // More than eight: as many as there is room for.
            (vec![20], 5, 8),
            (vec![20], 13, 13),
            (vec![20], 20, 20),
            (vec![20], 40, 20),
            // Two lists show as many each, and the short one leaves its room to the other.
            (vec![20, 20], 25, 12),
            (vec![20, 3], 25, 20),
            (vec![20, 3], 20, 17),
            (vec![20, 20], 10, 8),
            (vec![], 40, 8),
        ] {
            assert_eq!(most_shown(&tabs, rows), most, "{tabs:?} in {rows}");
        }
    }

    #[test]
    fn a_pointer_that_goes_out_of_the_window_has_left_the_places() {
        let mut room = Room::default();
        room.heed_window(true);
        room.held.set(true);
        room.heed_window(true);
        assert!(room.held.get());
        room.heed_window(false);
        assert!(!room.held.get());
    }
}
