//! Helpers for the headless window tests, compiled for this crate's tests and, with `test-support`, for the tests
//! of the crates above it.
//!
//! Language and reading direction are process-wide (see `i18n`), and the test runner runs tests on several
//! threads, so every test that renders a view or flips the direction holds [`lock`] for its whole body. A test
//! that needs another language speaks it on its own thread only (`glint_model::i18n::speaking`).

use crate::kit::prelude::{Context, ElementId, InputState, IntoElement, Role, Styled as _, div};
use crate::theme::{self, Looks};
use crate::{actions, i18n};
use glint_model::store::{Backdrop, Settings};
use gpui_kit::base::Root;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{
    App, Bounds, Entity, Pixels, Point, Render, TestAppContext, VisualTestContext, Window, WindowBounds, WindowOptions,
    px, size,
};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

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

/// The kit's part of the app's start, minus what needs the real PC: the default looks without Mica, left to right
/// whatever Windows speaks, no accent watcher. After this a test can open windows.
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

/// An empty view that fills the window, to host dialogs and other layers.
pub struct Host;

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}

/// Renders a frame, then says whether an element with this accessible name is on it.
pub fn has(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label(label).is_some()
    })
}

/// Renders a frame, then says whether an element with this id is on it.
pub fn has_id(cx: &mut VisualTestContext, id: impl Into<ElementId>) -> bool {
    let id = id.into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
}

/// Renders a frame, then gives the role of the element with this accessible name.
pub fn role_of(cx: &mut VisualTestContext, label: &str) -> Option<Role> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label(label).and_then(|element| element.role())
    })
}

/// Focuses a box and types into it, as a person does (programmatic changes to a box say nothing).
pub fn type_into(cx: &mut VisualTestContext, input: &Entity<InputState>, text: &str) {
    let input = input.clone();
    let text = text.to_string();
    cx.update(|window, cx| {
        input.update(cx, |input, cx| input.focus(window, cx));
        window.press("ctrl-a", cx);
        window.input(&text, cx);
    });
    cx.run_until_parked();
}

/// Renders a frame, clicks the element with this id, then lets the app settle.
pub fn click(cx: &mut VisualTestContext, id: impl Into<ElementId>) {
    let id = id.into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    cx.run_until_parked();
}

/// Renders a frame, presses the key, then lets the app settle.
pub fn press(cx: &mut VisualTestContext, key: &str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.press(key, cx);
    });
    cx.run_until_parked();
}

/// Renders a frame, then gives the element with this accessible name, if any.
pub fn element(cx: &mut VisualTestContext, label: &str) -> Option<gpui_kit::test::ElementSnapshot> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label(label)
    })
}

/// Renders three frames, letting the app settle after each.
pub fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(TestWindowExt::render_frame);
        cx.run_until_parked();
    }
}

/// Renders a frame, then gives the bounds of the element with this id (it must be there).
pub fn bounds_of(cx: &mut VisualTestContext, id: &'static str) -> Bounds<Pixels> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds()
    })
}

/// Lets the app settle (sleeping between rounds, for work on other threads) until `done`, or panics.
///
/// # Panics
///
/// When `done` is still false after 400 rounds of 5 ms, with `what` in the message.
pub fn settle(cx: &mut VisualTestContext, what: &str, mut done: impl FnMut(&mut VisualTestContext) -> bool) {
    for _ in 0..400 {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("{what} never happened");
}

/// Lets what is under way finish, and the notifications that were taken down leave.
pub fn settle_notifications(cx: &mut VisualTestContext) {
    for _ in 0..40 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(2));
    }
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
}

/// Renders a frame, then clicks the element with this accessible name by its own id.
///
/// # Panics
///
/// When the element has no id of its own.
pub fn click_label(cx: &mut VisualTestContext, label: &str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let id = window
            .find_by_label(label)
            .path()
            .last()
            .cloned()
            .expect("a button with an id");
        window.click(id, cx);
    });
}
