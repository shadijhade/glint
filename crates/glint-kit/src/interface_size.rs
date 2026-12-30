//! How large the interface is drawn (Settings → Appearance → Interface size), on top of the scale of the display a
//! window is on.
//!
//! A window's scale factor has it in it, so what GPUI lays out, draws and hears follows without asking. Code that turns
//! the screen's pixels into a window's own, or the other way, asks [`scale_at`] rather than the window's DPI alone.
//! There is one size for the process, as all its windows follow the same settings.

use glint_model::num::nearest_f32;
use glint_model::store::InterfaceSize;
use gpui_kit::{App, Window};
use std::sync::atomic::{AtomicU16, Ordering};

/// The size in percent. An atomic because core asks for a window's scale from threads of its own.
static PERCENT: AtomicU16 = AtomicU16::new(100);

/// How many times as large as its display's scale asks for a window is drawn.
#[must_use]
pub fn times() -> f32 {
    InterfaceSize::from(PERCENT.load(Ordering::Relaxed)).times()
}

/// How many of the screen's pixels one of a window's own takes, for a window at `dpi` (96 is 100%, and so is 0, which
/// Windows answers for a window that has gone).
#[must_use]
pub fn scale_at(dpi: u32) -> f32 {
    let dpi = if dpi == 0 { 96 } else { dpi };
    nearest_f32(dpi) / 96. * times()
}

/// Draws the windows at `size` from now on.
pub fn set(cx: &mut App, size: InterfaceSize) {
    if PERCENT.swap(size.percent(), Ordering::Relaxed) == size.percent() {
        return;
    }
    // Once this update ends: the window whose Settings ask for it is in it.
    cx.defer(|cx| {
        for window in cx.windows() {
            // One that closed meanwhile has nothing left to draw.
            window.update(cx, |_, window, cx| apply(window, cx)).ok();
        }
    });
}

/// Draws `window` at the size now, for a window being made: GPUI makes it at its display's scale.
pub fn apply(window: &mut Window, cx: &mut App) {
    window.set_content_zoom(times(), cx);
    // And cut as the theme cuts windows, which is as much a matter of every window that is made.
    crate::theme::shape_window(window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, Host};
    use gpui_kit::{AppContext as _, Pixels, Size, TestAppContext, VisualTestContext};

    /// The scale `cx`'s window is drawn at, and what it has room for.
    fn seen(cx: &mut VisualTestContext) -> (f32, Size<Pixels>) {
        cx.update(|window, _| (window.scale_factor(), window.viewport_size()))
    }

    #[gpui_kit::test]
    fn each_window_is_drawn_at_the_size_set_and_keeps_its_size_on_the_screen(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        let (mut open, _) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
        let (scale, room) = seen(&mut open);
        // Asked from inside the window's own update, as Settings does.
        open.update(|_, cx| set(cx, InterfaceSize::from(200)));
        open.run_until_parked();
        assert_eq!(seen(&mut open), (scale * 2., room.map(|side| side / 2.)));
        let (mut later, _) = testing::open_window(cx, |_, cx| cx.new(|_| Host));
        assert_eq!(seen(&mut later).0, scale * 2., "a window made since");
        later.update(|_, cx| set(cx, InterfaceSize::default()));
        later.run_until_parked();
        assert_eq!(seen(&mut open), (scale, room));
        assert_eq!(seen(&mut later).0, scale);
    }

    #[gpui_kit::test]
    fn a_windows_scale_is_its_displays_times_the_size(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        assert_eq!([96, 144, 0].map(scale_at), [1., 1.5, 1.]);
        cx.update(|cx| set(cx, InterfaceSize::from(150)));
        assert_eq!([96, 192, 0].map(scale_at), [1.5, 3., 1.5]);
        cx.update(|cx| set(cx, InterfaceSize::default()));
    }
}
