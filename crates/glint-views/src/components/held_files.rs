//! Files held over a view of files. Near its top or bottom they scroll it, faster toward the edge, so that a drag gets
//! to a folder that isn't on screen.
//!
//! The view keeps a [`HeldFiles`] and says at each move where they are ([`scroll`]). After each step the files are held
//! over other rows, so the view hears of them once more ([`drops::again`]): it lights and names the folder that is under
//! them now, and says again where they are, which is what the next step comes of. So the scrolling ends by itself where
//! the content does, and once the files are over something else, dropped or gone.

use crate::components::autoscroll;
use crate::drops;
use crate::frames::{Frames, each_frame};
use crate::kit::prelude::*;
use std::time::Duration;

/// How far from the top or bottom, in rem, held files scroll a view. A quarter of its height at most.
const EDGE: f32 = 2.5;
/// How fast a view scrolls under files at its very edge, in rem a second.
const FASTEST: f32 = 100.;

/// What a view does with the files held over it.
#[derive(Default)]
pub(crate) struct HeldFiles {
    scroll: Option<Scrolling>,
}

/// The step that the view scrolls by at the next frame.
struct Scrolling {
    handle: ScrollHandle,
    /// Pixels a second, up below zero.
    speed: f32,
    frames: Frames,
}

/// A view that files are held over.
pub(crate) trait HoldsFiles: Sized + 'static {
    /// What it does with them.
    fn held(&mut self) -> &mut HeldFiles;
}

/// How fast a view `height` high scrolls under files held `y` below its top, all in rem (up below zero).
fn edge_speed(y: f32, height: f32) -> f32 {
    if height <= 0. {
        return 0.;
    }
    let edge = EDGE.min(height / 4.);
    let into = |gap: f32| ((edge - gap) / edge).clamp(0., 1.);
    (into(height - y).powi(2) - into(y).powi(2)) * FASTEST
}

/// Files are held at `at` (window pixels) over the view, whose lines are in `area` and scrolled by `handle`. True while
/// that scrolls it.
pub(crate) fn scroll<V: HoldsFiles>(
    view: &mut V,
    at: Point<Pixels>,
    area: Bounds<Pixels>,
    handle: ScrollHandle,
    window: &Window,
    cx: &Context<V>,
) -> bool {
    let rem = window.rem_size();
    let speed = edge_speed((at.y - area.origin.y) / rem, area.size.height / rem) * f32::from(rem);
    let going = view.held().scroll.take();
    if autoscroll::scrolled(&handle, speed).is_none() {
        return false;
    }
    let frames = going.map_or_else(|| each_frame(step::<V>, window, cx), |going| going.frames);
    view.held().scroll = Some(Scrolling { handle, speed, frames });
    true
}

/// One step of the scrolling, by the time since it was said that there is one.
fn step<V: HoldsFiles>(view: &mut V, since: Duration, window: &mut Window, cx: &mut Context<V>) {
    let Some(going) = view.held().scroll.take().filter(|_| cx.has_active_drag()) else {
        return;
    };
    if autoscroll::scroll_by(&going.handle, going.speed * since.as_secs_f32()) {
        cx.notify();
    }
    // The views hear of files outside of any update.
    window.defer(cx, drops::again);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_files_scroll_near_the_edges_only_and_faster_toward_them() {
        let speeds = |ys: [f32; 4]| ys.map(|y| edge_speed(y, 30.));
        assert_eq!(speeds([EDGE, 10., 20., 30. - EDGE]), [0.; 4]);
        let [slow, faster, fastest, beyond] = speeds([28., 29., 30., 40.]);
        assert!(
            0. < slow && slow < faster && faster < fastest,
            "{slow} {faster} {fastest}"
        );
        assert_eq!([fastest, beyond], [FASTEST; 2]);
        // As fast up as down.
        assert_eq!(
            speeds([2., 1., 0., -10.]),
            [slow, faster, fastest, beyond].map(|speed| -speed)
        );
        // A low view has room between its edges too.
        assert_eq!(edge_speed(2., 4.), 0.);
        assert_eq!(edge_speed(0., 0.), 0.);
    }
}
