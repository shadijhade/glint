//! Helpers for the headless window tests, compiled for this crate's tests and, with `test-support`, for the tests
//! of the crates above it.
//!
//! Language and reading direction are process-wide (see `i18n`), and the test runner runs tests on several
//! threads, so every test that renders a view or flips the direction holds [`lock`] for its whole body. A test
//! that needs another language speaks it on its own thread only (`glint_model::i18n::speaking`).

use crate::theme::{self, Looks};
use crate::{actions, i18n};
use glint_model::store::{Backdrop, Settings};
use gpui_kit::base::Root;
use gpui_kit::{
    App, Bounds, Entity, Point, Render, TestAppContext, VisualTestContext, Window, WindowBounds, WindowOptions, px,
    size,
};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Process-wide, as the language and the direction it guards are. The crates above take their tests' lock from
/// here, so a test process has one.
static LOCK: Mutex<()> = Mutex::new(());

/// Serialises tests that read or change the language. Survives a failed test (poisoning is ignored), so one
/// failure doesn't turn every later test red.
pub fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sets the interface direction without an app: Arabic when `rtl`, else English.
pub fn set_rtl(rtl: bool) {
    i18n::set_mirror(rtl);
}

/// The kit's part of the start-up, minus what needs the real PC: the default looks without Mica, English's
/// direction whatever Windows speaks, and no accent watcher. After this a test can open windows.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    theme::set_looks(
        cx,
        Looks {
            backdrop: Backdrop::Solid,
            ..Looks::from(&Settings::default())
        },
    );
    i18n::set_mirror(false);
    theme::apply(cx);
    actions::init(cx);
}

/// Opens a window the way the app does (`gpui_kit::open_window`, so the dialog and notification layers are
/// there) at a fixed 1000 x 700, and gives a context to drive it. `build` makes the content view.
///
/// # Panics
///
/// When the window doesn't open.
pub fn open_window<V: Render>(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> (VisualTestContext, Entity<V>) {
    // Core's work runs on its own runtime's threads and wakes the foreground tasks that wait for it. The test
    // scheduler would call that nondeterministic and panic; parking is the opt-in for tests that do real work.
    cx.executor().allow_parking();
    let (handle, view) = cx.update(|cx| {
        cx.set_reduce_motion(true);
        let bounds = Bounds {
            origin: Point::default(),
            size: size(px(1000.), px(700.)),
        };
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, build).expect("the test window opens")
    });
    debug_assert!(handle.downcast::<Root>().is_some());
    let visual = VisualTestContext::from_window(handle, cx);
    visual.run_until_parked();
    (visual, view)
}
