//! How many of its tabs a list in the sidebar shows before it scrolls: all of them while the places under the tabs
//! leave room for them, and a few where they don't ([#119](https://github.com/shadijhade/glint/issues/119)). In a low
//! window it shows fewer still, and some of the places are in sight too.

use super::{BETWEEN, HEADER_HEIGHT, TAB_HEIGHT, TabStrip};
use crate::components::sidebar::Sidebar;
use crate::kit::prelude::*;
use glint_model::num::{nearest_f32, saturating_usize};
use std::cell::Cell;
use std::rc::Rc;

/// How many tabs a list shows though some of the places are cut off for them.
const LEAST_SHOWN: usize = 8;
/// How many rows of the places stay in sight: in a low window a list shows fewer than its eight tabs for them. Where the
/// tabs and the places have room for less than twice as many, each has half of it.
const PLACES_KEPT: f32 = 3.;
/// How far off a height can be that is made up of others, each in whole pixels of the screen.
const ROUNDED_OFF: Pixels = px(1.);

/// How much there was room for when all was laid out last.
#[derive(Clone, Copy)]
struct Measured {
    /// How tall the strip can be with nothing under it cut off.
    whole: Pixels,
    /// How tall the strip and the list of places under it are together.
    shared: Pixels,
    /// How tall the window was.
    window: Pixels,
}

/// The room that the lists have, and how many of their tabs they show in it.
pub(super) struct Room {
    /// How tall the strip was laid out last.
    tall: Rc<Cell<Pixels>>,
    /// None until the strip and the places were laid out.
    measured: Option<Measured>,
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
            measured: None,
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

    /// Told how much room is `left` under the places, and how tall their list is, now that all is laid out. Says
    /// whether the lists show another number of tabs in it.
    fn has_left(&mut self, left: Pixels, list: Pixels, window: &Window) -> bool {
        let (tall, high) = (self.tall.get(), window.viewport_size().height);
        let is_known = self.measured.is_some_and(|then| then.window == high);
        if !(is_known && self.held.get()) {
            self.measured = Some(Measured {
                whole: tall + left,
                shared: tall + list,
                window: high,
            });
        }
        self.fits(window) != self.shown
    }

    /// How many tabs each list can show at most in the window as it is now.
    fn fits(&self, window: &Window) -> usize {
        let Some(then) = self.measured else {
            return LEAST_SHOWN;
        };
        let rem = window.rem_size();
        let grown = window.viewport_size().height - then.window;
        let heads = self.heads(rem);
        let rows = |room: Pixels| (room + grown - heads) / TAB_HEIGHT.to_pixels(rem);
        let shown = |off: Pixels| {
            // The height of one more stays free: a right-click there opens the sidebar's menu, and a folder is pinned there.
            let whole = rows(then.whole + off).floor() - 1.;
            let shared = rows(then.shared + off);
            let kept = (shared - PLACES_KEPT.min(shared / 2.)).floor();
            most_shown(&self.tabs, saturating_usize(whole), saturating_usize(kept))
        };
        // One that is there already isn't taken back for a part of a pixel, to come again in the next frame.
        self.shown.clamp(shown(-ROUNDED_OFF), shown(ROUNDED_OFF))
    }

    /// How tall the lists' heads are, with what is between two lists.
    fn heads(&self, rem: Pixels) -> Pixels {
        let lists = nearest_f32(self.tabs.len());
        HEADER_HEIGHT.to_pixels(rem) * lists + BETWEEN.to_pixels(rem) * (lists - 1.).max(0.)
    }

    /// Notes how tall the strip is that this is laid over.
    pub(super) fn measured(&self) -> impl IntoElement + use<> {
        let tall = self.tall.clone();
        canvas(move |bounds, _, _| tall.set(bounds.size.height), |_, (), _, _| {})
            .absolute()
            .inset_0()
    }
}

/// How many tabs each of the lists shows at most, which have so many `tabs`, where there is room for so many rows in
/// all: for `whole` with nothing under them cut off, and for `kept` with some of it in sight. A list with fewer leaves
/// its room to the other.
fn most_shown(tabs: &[usize], whole: usize, kept: usize) -> usize {
    let shown = |most: usize| tabs.iter().map(|&count| count.min(most)).sum::<usize>();
    let longest = tabs.iter().copied().max().unwrap_or(0).max(LEAST_SHOWN);
    (1..=longest)
        .rfind(|&most| shown(most) <= if most > LEAST_SHOWN { whole } else { whole.max(kept) })
        .unwrap_or(1)
}

impl TabStrip {
    /// Laid over the `places` that are under the strip `tabs`, in their box: tells it how much room they leave, once both are
    /// laid out.
    #[must_use]
    pub fn grows_over(tabs: &Entity<Self>, places: &Entity<Sidebar>) -> impl IntoElement + use<> {
        let (places, id) = (places.clone(), tabs.entity_id());
        let tabs = tabs.clone();
        canvas(
            move |bounds, window, cx| {
                // A strip that is too tall goes on past the end of what holds it and the places, and their list, which
                // has no height then, starts further down still: that much is lacking.
                let end = bounds.bottom().min(window.content_mask().bounds.bottom());
                let places = places.read(cx);
                let list = places.list_bounds();
                let high = list.size.height.min(end - list.top());
                let left = places.room_left().map(|left| left - (list.size.height - high));
                tabs.update(cx, |strip, _| {
                    // GPUI draws the window again when the pointer comes and when it goes.
                    strip.room.heed_window(window.is_window_hovered());
                    if left.is_some_and(|left| strip.room.has_left(left, high, window)) {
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

    /// How much taller the strip is than the least it can be, with one tab in each list.
    #[must_use]
    pub fn over_least(&self, window: &Window) -> Pixels {
        let rem = window.rem_size();
        let least = self.room.heads(rem) + TAB_HEIGHT.to_pixels(rem) * nearest_f32(self.room.tabs.len());
        (self.room.tall.get() - least).max(px(0.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_shows_all_its_tabs_where_there_is_room_and_eight_where_there_isnt() {
        // The places are cut off, but there is room enough for some of them.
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
            assert_eq!(most_shown(&tabs, rows, 16), most, "{tabs:?} in {rows}");
        }
    }

    #[test]
    fn a_list_shows_fewer_than_eight_tabs_where_the_places_would_be_out_of_sight() {
        for (tabs, whole, kept, most) in [
            (vec![20], 0, 8, 8),
            (vec![20], 0, 7, 7),
            (vec![20], 0, 1, 1),
            // Never none.
            (vec![20], 0, 0, 1),
            // Two share what there is, and one that has only a few leaves the rest to the other.
            (vec![20, 20], 0, 15, 7),
            (vec![20, 20], 0, 9, 4),
            (vec![20, 3], 0, 9, 6),
            (vec![6, 8], 0, 9, 4),
            (vec![6, 8], 0, 14, 8),
            // Few places have all the room that they need with less.
            (vec![20], 6, 4, 6),
            (vec![20], 9, 7, 9),
        ] {
            assert_eq!(most_shown(&tabs, whole, kept), most, "{tabs:?} in {whole} or {kept}");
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
