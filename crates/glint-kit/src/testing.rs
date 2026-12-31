//! Helpers for the headless window tests, compiled for this crate's tests and, with `test-support`, for the tests
//! of the crates above it.
//!
//! Language and reading direction are process-wide (see `i18n`), and the test runner runs tests on several
//! threads, so every test that renders a view or flips the direction holds [`lock`] for its whole body. A test
//! that needs another language speaks it on its own thread only (`glint_model::i18n::speaking`).

use crate::kit::prelude::{Context, ElementId, InputState, IntoElement, Role, Styled as _, div};
use crate::theme::{self, Looks, WindowsAccent};
use crate::{i18n, interface_size, shortcuts};
use glint_model::shortcuts::Shortcuts;
use glint_model::store::{Backdrop, InterfaceSize, Settings};
use gpui_kit::base::Root;
use gpui_kit::private::serde_json::{self, Value};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{
    AccessibleAction, App, Bounds, Entity, FocusHandle, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    Point, Render, TestAppContext, VisualTestContext, Window, WindowBounds, WindowControlArea, WindowOptions, point,
    px, size,
};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::{Duration, Instant};

/// Process-wide, as the language and the direction it guards are. The crates above take their tests' lock from
/// here, so a test process has one.
static LOCK: Mutex<()> = Mutex::new(());

/// Serialises tests that read or change the language or the direction, as [`init`] does. Survives a failed test (poisoning
/// is ignored), so one failure doesn't turn every later test red.
pub fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sets the interface direction without an app: Arabic when `rtl`, else English.
pub fn set_rtl(rtl: bool) {
    i18n::set_mirror(rtl);
}

/// [`set_rtl`] with the theme, which tells the kit's own parts of it: at which side their scrollbars are.
pub fn mirror(visual: &mut VisualTestContext, rtl: bool) {
    set_rtl(rtl);
    visual.update(|_, cx| theme::apply(cx));
}

/// Where the vertical scrollbar over `area` is, so far down in it.
#[must_use]
pub fn on_scrollbar(area: Bounds<Pixels>, down: Pixels) -> Point<Pixels> {
    let from_edge = px(5.);
    let across = if i18n::is_rtl() {
        area.left() + from_edge
    } else {
        area.right() - from_edge
    };
    point(across, area.top() + down)
}

/// The kit's part of the app's start, minus what needs the real PC: the default looks, never with Mica, left to right
/// whatever Windows speaks, no accent watcher. After this a test can open windows.
///
/// # Panics
///
/// When the test doesn't hold [`lock`]: it would turn the direction around in the middle of another one.
pub fn init(cx: &mut App) {
    let is_held = matches!(LOCK.try_lock(), Err(TryLockError::WouldBlock));
    assert!(is_held, "a test holds `testing::lock()` for as long as it runs");
    gpui_kit::init(cx);
    crate::kit::init(cx);
    theme::set_looks(
        cx,
        Looks {
            backdrop: Backdrop::Solid,
            ..Looks::from(&Settings::default())
        },
    );
    i18n::set_mirror(false);
    theme::apply(cx);
    // The process's, like the direction: a test that failed may have left another.
    interface_size::set(cx, InterfaceSize::default());
    // The thread's, which can have run another test.
    shortcuts::set(cx, &Shortcuts::default());
    shortcuts::init(cx);
}

/// Gives commands other keys, as a person does in Settings: `{"Back":["Alt+A"]}`, and Glint's own to all the others.
///
/// # Panics
/// When `chosen` is no such list.
pub fn choose_keys(cx: &mut App, chosen: &str) {
    let chosen: Shortcuts = serde_json::from_str(chosen).expect("a list of commands and their keys");
    shortcuts::set(cx, &chosen);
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
        gpui_kit::open_window(options, cx, |window, cx| {
            interface_size::apply(window, cx);
            build(window, cx)
        })
        .expect("the test window opens")
    });
    debug_assert!(handle.downcast::<Root>().is_some());
    let visual = VisualTestContext::from_window(handle, cx);
    visual.run_until_parked();
    (visual, view)
}

/// Windows has the accent color `accent` from now on, and shades that are the same.
pub fn set_windows_accent(cx: &mut App, accent: [u8; 3]) {
    let (light, dark) = ([accent; 3], [accent; 3]);
    theme::set_windows_accent(cx, WindowsAccent { accent, light, dark });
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

/// What a screen reader says of the place where the keyboard is: `notes.txt, ListBoxOption, selected, 2 of 4`.
///
/// It is read from the tree that Windows gets, as AccessKit hands it on: places and levels count from 0 there, and how many
/// there are is asked of what is around. "The window" is said when the place with the keyboard has no role, whatever row the
/// keyboard is on.
///
/// # Panics
///
/// When the window gives no tree.
pub fn heard(cx: &mut VisualTestContext) -> String {
    // It is asked of nothing. Accessibility is on from the first time on.
    cx.simulate_a11y_action(&[], AccessibleAction::Focus);
    let tree = cx.update(|window, cx| {
        window.render_frame(cx);
        window.debug_a11y_tree_json()
    });
    let tree: Value = serde_json::from_str(&tree.unwrap_or_default()).expect("the tree is written as JSON");
    let place = tree["active_descendant_focus"].as_str();
    let Some(at) = place.or_else(|| tree["gpui_focus"].as_str()) else {
        return "The window".to_owned();
    };
    let nodes = tree["nodes"].as_object().expect("the tree has nodes");
    let around = |id: &str| {
        let holds = |node: &Value| {
            let inside = node["children"].as_array();
            inside.is_some_and(|inside| inside.iter().any(|child| child == id))
        };
        nodes.iter().find(|(_, node)| holds(node)).map(|(id, _)| id.as_str())
    };
    let count = std::iter::successors(around(at), |id| around(id))
        .find_map(|id| nodes[id]["aria"]["size_of_set"].as_u64())
        .map_or_else(|| "?".to_owned(), |count| count.to_string());
    let said = &nodes[at]["aria"];
    let named = [&said["label"], &said["role"]].map(|word| word.as_str().map(ToOwned::to_owned));
    let selected = (said["selected"] == true).then(|| "selected".to_owned());
    let level = said["level"].as_u64().map(|level| format!("level {}", level + 1));
    let place = said["position_in_set"].as_u64();
    let place = place.map(|place| format!("{} of {count}", place + 1));
    let words: Vec<String> = named.into_iter().chain([selected, level, place]).flatten().collect();
    words.join(", ")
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

/// Presses and releases the left button at `position` as two events, the way Windows sends them, and runs the app
/// until it is idle after each. The second press of a double click has a `click_count` of 2.
pub fn press_at(cx: &mut VisualTestContext, position: Point<Pixels>, click_count: usize) {
    press_with_at(cx, position, click_count, Modifiers::none());
}

/// [`press_at`] with the keys `modifiers` held.
pub fn press_with_at(cx: &mut VisualTestContext, position: Point<Pixels>, click_count: usize, modifiers: Modifiers) {
    let button = MouseButton::Left;
    cx.simulate_event(MouseDownEvent {
        position,
        button,
        click_count,
        modifiers,
        ..MouseDownEvent::default()
    });
    cx.simulate_event(MouseUpEvent {
        position,
        button,
        click_count,
        modifiers,
    });
}

/// Whether files can be dragged out of the window from `at`: a press there leaves a window that is behind another one
/// where it is until the button is let go.
pub fn drags_out(cx: &mut VisualTestContext, at: Point<Pixels>) -> bool {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.update(|window, _| window.window_control_at_mouse() == Some(WindowControlArea::DragOut))
}

/// The second click of a double click at `position`, whose first went to something that is no longer there: the button
/// of a dialog that it closed, say.
pub fn second_click_at(cx: &mut VisualTestContext, position: Point<Pixels>) {
    // Outside the window, where nothing takes it.
    press_at(cx, point(px(-9.), px(-9.)), 1);
    press_at(cx, position, 2);
}

/// Renders a frame, presses the key, then lets the app settle.
pub fn press(cx: &mut VisualTestContext, key: &str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.press(key, cx);
    });
    cx.run_until_parked();
}

/// Presses Tab until `focus` has the keyboard, and says whether it ever had.
pub fn tab_reaches(cx: &mut VisualTestContext, focus: &FocusHandle) -> bool {
    /// More than there are controls in any window of the tests.
    const MANY: usize = 200;
    // In a window just opened nothing has the keyboard, and a key goes nowhere.
    cx.update(|window, cx| {
        if window.focused(cx).is_none() {
            window.focus_next(cx);
        }
    });
    (0..MANY).any(|_| {
        press(cx, "tab");
        cx.update(|window, _| focus.is_focused(window))
    })
}

/// Checks that `what`, a button that comes with the pointer, comes with the keyboard as well: it is out of sight until Tab
/// gets to it, and again once Tab has gone on. `find` gives it as it is on screen, and it is the last of those that come
/// together. Of several, each can be checked after the one before it: Tab may be on it already.
///
/// # Panics
/// When it doesn't, or when Tab doesn't get to it.
#[track_caller]
pub fn assert_comes_with_tab(
    cx: &mut VisualTestContext,
    what: &str,
    mut find: impl FnMut(&mut VisualTestContext) -> gpui_kit::test::ElementSnapshot,
) {
    /// More than there are controls in any window of the tests.
    const MANY: usize = 200;
    let now = find(cx);
    assert!(now.has_keyboard() || !now.in_sight(), "{what} is in sight before");
    // In a window just opened nothing has the keyboard, and a key goes nowhere.
    cx.update(|window, cx| {
        if window.focused(cx).is_none() {
            window.focus_next(cx);
        }
    });
    let reached = (0..MANY).any(|_| {
        let is_on = find(cx).has_keyboard();
        if !is_on {
            press(cx, "tab");
        }
        is_on
    });
    assert!(reached, "Tab doesn't get to {what}");
    assert!(find(cx).in_sight(), "{what} has the keyboard, and isn't in sight");
    press(cx, "tab");
    assert!(!find(cx).in_sight(), "{what} stays in sight");
}

/// Renders a frame, then gives the element with this accessible name, if any.
pub fn element(cx: &mut VisualTestContext, label: &str) -> Option<gpui_kit::test::ElementSnapshot> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label(label)
    })
}

/// [`press`], saying whether nothing used the key: no binding, view, menu or dialog. An Escape that nothing uses
/// minimizes Glint's window, so whatever closes on Escape has to keep the key.
pub fn passes_on(cx: &mut VisualTestContext, key: &str) -> bool {
    let unused = Rc::new(Cell::new(false));
    let heard = unused.clone();
    let _listening = cx.update(|_, cx| cx.observe_keystrokes(move |event, _, _| heard.set(event.action.is_none())));
    press(cx, key);
    unused.get()
}

/// Lets `time` go by on the app's clock, then plays the window's next frame, which takes what moves with the frames on
/// ([`crate::frames`]).
pub fn frame_after(cx: &mut VisualTestContext, time: Duration) {
    cx.executor().advance_clock(time);
    cx.update(Window::simulate_next_frame);
    cx.run_until_parked();
}

/// Renders three frames, letting the app settle after each.
pub fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(TestWindowExt::render_frame);
        cx.run_until_parked();
    }
}

/// Renders a frame, then gives the element with this id (it must be there).
pub fn by_id(cx: &mut VisualTestContext, id: impl Into<ElementId>) -> gpui_kit::test::ElementSnapshot {
    let id = id.into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(id)
    })
}

/// Renders a frame, then gives the bounds of the element with this id (it must be there).
pub fn bounds_of(cx: &mut VisualTestContext, id: &'static str) -> Bounds<Pixels> {
    by_id(cx, id).bounds()
}

/// How long [`until`] and [`settle`] wait for a test's condition before they give up. A test that passes stops
/// waiting as soon as its condition holds, so this is only the time a failing one takes: long, because how soon a
/// busy machine runs the threads the condition waits on is not known.
const GIVE_UP_AFTER: Duration = Duration::from_secs(60);

/// How long each round of [`until`] sleeps, and how far each round of [`settle`] moves the executor's clock (and,
/// once that clock has had its minute, sleeps too).
const A_MOMENT: Duration = Duration::from_millis(5);

/// Runs `round` on `state` until `done` holds of it, sleeping a moment between rounds for work on other threads
/// (core's, the disk's), which no executor runs to its end.
///
/// # Panics
///
/// When `done` still doesn't hold after a minute, with `what` in the message.
pub fn until<T: ?Sized>(
    state: &mut T,
    what: &str,
    mut round: impl FnMut(&mut T),
    mut done: impl FnMut(&mut T) -> bool,
) {
    let started = Instant::now();
    loop {
        round(state);
        if done(state) {
            return;
        }
        assert!(started.elapsed() < GIVE_UP_AFTER, "never happened: {what}");
        std::thread::sleep(A_MOMENT);
    }
}

/// Lets the app run what is ready until `done`, as [`until`] does, on the executor's clock: the app's timers run when
/// they are due, with no real waiting. After a minute on that clock, what is still missing comes from another thread
/// (core's, the disk's, a fake server's), which only real time moves on, so the rounds then sleep as well, until a
/// minute has passed on the wall clock too.
///
/// # Panics
///
/// When `done` still doesn't hold after a minute on both clocks, with `what` in the message.
pub fn settle(cx: &mut VisualTestContext, what: &str, done: impl FnMut(&mut VisualTestContext) -> bool) {
    settle_within(cx, what, GIVE_UP_AFTER, done);
}

/// [`settle`], with `clock` in place of the minute it gives the executor's clock.
///
/// # Panics
///
/// As [`settle`].
fn settle_within(
    cx: &mut VisualTestContext,
    what: &str,
    clock: Duration,
    mut done: impl FnMut(&mut VisualTestContext) -> bool,
) {
    let started = Instant::now();
    let mut waited = Duration::ZERO;
    loop {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        if waited >= clock {
            // The app's timers have had their time. What is still missing comes from another thread, which only
            // real time moves on.
            assert!(started.elapsed() < GIVE_UP_AFTER, "never happened: {what}");
            std::thread::sleep(A_MOMENT);
        }
        cx.executor().advance_clock(A_MOMENT);
        waited += A_MOMENT;
    }
}

/// Lets what is under way on the app's own executors finish, and the notifications that were taken down leave: their
/// way out runs on the test clock, which this moves on. Work on other threads (core's runtime) isn't waited for here:
/// wait for what it brings with [`settle`].
pub fn settle_notifications(cx: &mut VisualTestContext) {
    cx.run_until_parked();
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

#[cfg(test)]
mod tests {
    use super::{Host, init, lock, open_window, settle_within};
    use gpui_kit::{AppContext as _, TestAppContext};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    #[gpui_kit::test]
    fn settle_waits_in_real_time_for_another_thread_once_the_clock_has_had_its_turn(cx: &mut TestAppContext) {
        let _guard = lock();
        cx.update(init);
        let (mut visual, _) = open_window(cx, |_, cx| cx.new(|_| Host));
        let done = Arc::new(AtomicBool::new(false));
        let worker = std::thread::spawn({
            let done = Arc::clone(&done);
            move || {
                std::thread::sleep(Duration::from_millis(200));
                done.store(true, Ordering::Release);
            }
        });
        // Ten rounds on the test clock take far less real time than the thread does.
        settle_within(&mut visual, "the other thread", Duration::from_millis(50), |_| {
            done.load(Ordering::Acquire)
        });
        worker.join().unwrap();
    }
}
