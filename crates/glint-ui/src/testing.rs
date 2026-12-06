//! Helpers for the headless window tests (compiled for tests only).
//!
//! Language and reading direction are process-wide (see `i18n`), and the test runner runs tests on several
//! threads, so every test that renders a view or flips the direction holds [`lock`] for its whole body. A test
//! that needs another language speaks it on its own thread only (`glint_model::i18n::speaking`).

use crate::kit::prelude::{Context, ElementId, InputState, IntoElement, Role, Styled as _, div};
use crate::{actions, core_bridge, i18n, state, theme};
use glint_model::store::Backdrop;
use gpui_kit::base::Root;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Point, Render, TestAppContext, VisualTestContext, Window, WindowBounds,
    WindowOptions, px, size,
};
use std::sync::{Mutex, MutexGuard, PoisonError};

static LOCK: Mutex<()> = Mutex::new(());

/// Serialises tests that read or change the language. Survives a failed test (poisoning is ignored), so one
/// failure doesn't turn every later test red.
pub(crate) fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sets the interface direction without an app: Arabic when `rtl`, else English.
pub(crate) fn set_rtl(rtl: bool) {
    i18n::set_mirror(rtl);
}

/// The start-up sequence of `run`, minus what needs the real PC: English whatever Windows speaks, no Mica,
/// no accent watcher, no housekeeping threads. After this a test can open windows.
pub(crate) fn init(cx: &mut App) {
    gpui_kit::init(cx);
    state::init(cx);
    state::update(cx, |settings| settings.backdrop = Backdrop::Solid);
    i18n::set_mirror(false);
    // Hop mode's switch is the process's too: a test that ended with it on would hide the next one's cards.
    crate::components::hop::off_for_tests();
    theme::apply(cx);
    actions::init(cx);
    core_bridge::init_with(cx, false);
}

/// Opens a window the way the app does (`gpui_kit::open_window`, so the dialog and notification layers are
/// there) at a fixed 1000 x 700, and gives a context to drive it. `build` makes the content view.
pub(crate) fn open_window<V: Render>(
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
pub(crate) struct Host;

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}

/// An app with the skeleton's globals and a window with an empty [`Host`] view.
pub(crate) fn window(cx: &mut TestAppContext) -> VisualTestContext {
    cx.update(init);
    open_window(cx, |_, cx| cx.new(|_| Host)).0
}

/// Renders a frame, then says whether an element with this accessible name is on it.
pub(crate) fn has(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label(label).is_some()
    })
}

/// Renders a frame, then gives the role of the element with this accessible name.
pub(crate) fn role_of(cx: &mut VisualTestContext, label: &str) -> Option<Role> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label(label).and_then(|element| element.role())
    })
}

/// Focuses a box and types into it, as a person does (programmatic changes to a box say nothing).
pub(crate) fn type_into(cx: &mut VisualTestContext, input: &Entity<InputState>, text: &str) {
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
pub(crate) fn click(cx: &mut VisualTestContext, id: impl Into<ElementId>) {
    let id = id.into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    cx.run_until_parked();
}

/// Renders a frame, presses the key, then lets the app settle.
pub(crate) fn press(cx: &mut VisualTestContext, key: &str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.press(key, cx);
    });
    cx.run_until_parked();
}
