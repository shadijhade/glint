//! The second press of a double click, which is meant for what was there at the first one.

use crate::kit::prelude::*;
use gpui_kit::DispatchPhase;
use std::cell::Cell;
use std::rc::Rc;

/// Whether anything was pressed since what is under the pointer changed. Until then a second press is the end of a
/// double click on what was there before.
#[derive(Clone, Default)]
pub struct Presses(Rc<Cell<bool>>);

impl Presses {
    /// Something else is under the pointer from now on.
    pub(super) fn begin_anew(&self) {
        self.0.set(false);
    }

    /// `within`, where such a press does nothing.
    pub(super) fn on<E: InteractiveElement>(&self, within: E) -> E {
        let presses = self.clone();
        within.capture_any_mouse_down(move |event, _, cx| presses.hear(event, cx))
    }

    /// Has such a press do nothing in all of the window. It is the first thing that is drawn there, to hear of it first.
    #[must_use]
    pub fn in_window(&self) -> impl IntoElement + use<> {
        let presses = self.clone();
        let hears = move |_: Bounds<Pixels>, (): (), window: &mut Window, _: &mut App| {
            window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    presses.hear(event, cx);
                }
            });
        };
        canvas(|_, _, _| (), hears).absolute().size_0()
    }

    fn hear(&self, event: &MouseDownEvent, cx: &mut App) {
        if event.click_count < 2 {
            self.0.set(true);
        } else if !self.0.get() {
            cx.stop_propagation();
        }
    }
}
