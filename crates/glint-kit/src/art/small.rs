//! A window in small: a picture of one, in which everything is laid out, drawn and written for a window of its own
//! size, and made as small as it is seen. What is drawn in it asks for its room and its scale as it always does, and so
//! the light, the scene, the pattern and what is stuck on a window are in the picture as they are in the window.

use super::SCALE;
use gpui_kit::{Bounds, Pixels, Size, Window};
use std::cell::Cell;

thread_local! {
    /// What time it is in the picture that is being drawn. `None` while none is.
    static CLOCK: Cell<Option<Clock>> = const { Cell::new(None) };
}

/// What time it is in the weather of a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Clock {
    /// For how long the weather has moved, in seconds.
    pub passed: f32,
    /// Whether it goes on.
    pub runs: bool,
}

/// Where a window in small is, and how small.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Small {
    /// Its place in the window it is a picture in.
    pub place: Bounds<Pixels>,
    /// How many times as large as itself it is drawn.
    pub times: f32,
    /// What time it is in its weather.
    pub clock: Clock,
}

impl Small {
    /// How large the window is that this is a picture of.
    #[must_use]
    pub fn room(&self) -> Size<Pixels> {
        self.place.size.map(|side| side / self.times)
    }

    /// Runs `f`, which lays out, prepaints or paints what is in it: its corner is at zero, and its sides are
    /// [`Self::room`]'s.
    pub fn draw<R>(&self, window: &mut Window, f: impl FnOnce(&mut Window) -> R) -> R {
        window.with_window_in_small(self.place, self.times, |window| {
            let clock = CLOCK.replace(Some(self.clock));
            let scale = SCALE.replace(window.scale_factor());
            let drawn = f(window);
            SCALE.set(scale);
            CLOCK.set(clock);
            drawn
        })
    }
}

/// What time it is in the picture that is being drawn. `None` in a window itself.
pub(super) fn clock() -> Option<Clock> {
    CLOCK.get()
}

/// Runs `draw` as what is in a window in small is drawn.
#[cfg(test)]
pub(super) fn drawn<R>(draw: impl FnOnce() -> R) -> R {
    let before = CLOCK.replace(Some(Clock::default()));
    let drawn = draw();
    CLOCK.set(before);
    drawn
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::prelude::*;
    use gpui_kit::{Context, TestAppContext, canvas, div, point, px, size};
    use std::rc::Rc;

    /// What is seen of a window in small: its viewport, its scale, how much of it is seen, and the scale pictures are
    /// made at.
    type Seen = (Size<Pixels>, f32, Bounds<Pixels>, f32);

    struct Shows(Rc<Cell<Option<Seen>>>);

    impl Render for Shows {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let seen = self.0.clone();
            let picture = canvas(
                |_, _, _| (),
                move |place, (), window, _| {
                    let small = Small {
                        place,
                        times: 0.5,
                        clock: Clock::default(),
                    };
                    let before = (window.viewport_size(), window.scale_factor(), SCALE.get());
                    let inside = small.draw(window, |window| {
                        assert_eq!(clock(), Some(Clock::default()));
                        let mask = window.content_mask().bounds;
                        (window.viewport_size(), window.scale_factor(), mask, SCALE.get())
                    });
                    seen.set(Some(inside));
                    assert_eq!((window.viewport_size(), window.scale_factor(), SCALE.get()), before);
                    assert_eq!(clock(), None);
                },
            );
            // The picture is 200 by 100 and begins 30 before what holds it, which cuts it off there.
            let held = div().absolute().left(px(-30.)).top(px(10.)).w(px(200.)).h(px(100.));
            div()
                .size_full()
                .overflow_hidden()
                .child(held.child(picture.size_full()))
        }
    }

    #[gpui_kit::test]
    fn what_is_drawn_in_small_has_a_window_of_its_own(cx: &mut TestAppContext) {
        let _guard = crate::testing::lock();
        cx.update(crate::testing::init);
        let seen = Rc::new(Cell::new(None));
        let (_, window) = cx.add_window_view({
            let seen = seen.clone();
            |_, _| Shows(seen)
        });
        window.run_until_parked();
        let scale = window.update(|window, _| window.scale_factor());
        let (room, own, mask, made_at) = seen.get().expect("it was drawn");
        assert_eq!(room, size(px(400.), px(200.)));
        assert!((own - scale / 2.).abs() < 1e-6 && (made_at - own).abs() < 1e-6);
        assert_eq!(mask, Bounds::new(point(px(60.), px(0.)), size(px(340.), px(200.))));
    }
}
