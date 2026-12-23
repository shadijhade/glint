//! Moving something along with the frames of its window, such as a list that scrolls while the pointer is held at its
//! edge.

use gpui_kit::{Context, WeakEntity, Window};
use std::rc::{Rc, Weak};
use std::time::{Duration, Instant};

/// The most a frame counts for, so that nothing jumps after a moment without any.
const LONGEST: Duration = Duration::from_millis(50);

/// What a view does at a frame. The duration is the time since the frame before, which what moves goes by: the speed is
/// then the same on every screen.
pub type Step<V> = fn(&mut V, Duration, &mut Window, &mut Context<V>);

/// A view that takes a step at each frame ([`each_frame`]) until this is dropped.
pub struct Frames {
    _kept: Rc<()>,
}

/// Has the view take `step` at each frame of `window` while what this gives is kept. A timer would not keep step with
/// the screen: on Windows one comes every 15 to 16 ms, however short it is.
#[must_use = "the steps end when this is dropped"]
pub fn each_frame<V: 'static>(step: Step<V>, window: &Window, cx: &Context<V>) -> Frames {
    let kept = Rc::new(());
    let now = cx.background_executor().now();
    follow(Rc::downgrade(&kept), cx.weak_entity(), step, now, window);
    Frames { _kept: kept }
}

fn follow<V: 'static>(kept: Weak<()>, view: WeakEntity<V>, step: Step<V>, before: Instant, window: &Window) {
    window.on_next_frame(move |window, cx| {
        if kept.strong_count() == 0 {
            return;
        }
        let now = cx.background_executor().now();
        let since = now.saturating_duration_since(before).min(LONGEST);
        if view.update(cx, |view, cx| step(view, since, window, cx)).is_ok() {
            follow(kept, view, step, now, window);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use gpui_kit::{AppContext as _, Empty, IntoElement, Render, TestAppContext};

    struct Moving {
        gone: Duration,
        frames: Option<Frames>,
    }

    impl Render for Moving {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            Empty
        }
    }

    #[gpui_kit::test]
    fn what_moves_goes_as_far_in_many_frames_as_in_few_and_stops_when_let_go(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut visual, view) = testing::open_window(cx, |window, cx| {
            cx.new(|cx| Moving {
                gone: Duration::ZERO,
                frames: Some(each_frame(
                    |this: &mut Moving, since, _, _| this.gone += since,
                    window,
                    cx,
                )),
            })
        });
        let gone = |visual: &gpui_kit::VisualTestContext| view.read_with(visual, |view, _| view.gone);
        for (frames, each) in [(5, 32), (40, 4)] {
            let before = gone(&visual);
            for _ in 0..frames {
                testing::frame_after(&mut visual, Duration::from_millis(each));
            }
            assert_eq!(gone(&visual), before + Duration::from_millis(160));
        }
        // A frame that comes late doesn't make it jump.
        let before = gone(&visual);
        testing::frame_after(&mut visual, Duration::from_secs(3));
        assert_eq!(gone(&visual), before + LONGEST);
        // Let go, it stops, and asks for no more frames.
        view.update(&mut visual, |view, _| view.frames = None);
        testing::frame_after(&mut visual, Duration::from_millis(16));
        assert_eq!(gone(&visual), before + LONGEST);
        assert_eq!(visual.update(Window::simulate_next_frame), 0);
    }
}
