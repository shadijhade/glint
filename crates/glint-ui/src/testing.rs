//! Helpers for the headless window tests (compiled for tests only).
//!
//! Language and reading direction are process-wide (see `i18n`), and the test runner runs tests on several
//! threads, so every test that renders a view or flips the direction holds [`lock`] for its whole body. A test
//! that needs another language speaks it on its own thread only (`glint_model::i18n::speaking`).

use crate::components::status_bar::index::{Index, IndexState, Volume};
use crate::kit::prelude::{Context, ElementId, InputState, IntoElement, Role, Styled as _, div};
use crate::platform::dragdrop::{Answer as DropAnswer, Under};
use crate::{actions, core_bridge, i18n, state, theme};
use glint_core::aware::Answer;
use glint_model::aware::Part;
use glint_model::marks::Marks;
use glint_model::paths::into_text;
use glint_model::store::{Backdrop, RemoteConnection};
use gpui_kit::base::Root;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Pixels, Point, Render, TestAppContext, VisualTestContext, Window,
    WindowBounds, WindowOptions, px, size,
};
use std::cell::RefCell;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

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
    crate::components::settings::about::init(cx);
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

/// Renders a frame, then says whether an element with this id is on it.
pub(crate) fn has_id(cx: &mut VisualTestContext, id: impl Into<ElementId>) -> bool {
    let id = id.into();
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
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

/// A text preview answer holding `text`, whole and in the default encoding.
pub(crate) fn read_of(text: &str) -> glint_core::fsx::TextPreview {
    glint_core::fsx::TextPreview {
        text: text.to_string(),
        truncated: false,
        binary: false,
        encoding: None,
        guessed: false,
    }
}

/// An index status with no version or error.
pub(crate) fn index(state: IndexState, volumes: Vec<Volume>) -> Index {
    Index {
        state,
        version: None,
        volumes,
        error: None,
    }
}

/// Renders a frame, then gives the role and label of the peek card, if it is up.
pub(crate) fn card(cx: &mut VisualTestContext) -> Option<(Option<Role>, String)> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .try_find("peek-card")
            .map(|card| (card.role(), card.label().unwrap_or_default().to_string()))
    })
}

/// Answers the `call`th probe a fake aware source was asked, as its worker would.
pub(crate) fn send_answer(senders: &RefCell<Vec<async_channel::Sender<Answer>>>, call: usize, path: &str, part: Part) {
    let sender = senders.borrow()[call].clone();
    assert!(
        sender
            .try_send(Answer {
                path: path.into(),
                part
            })
            .is_ok()
    );
}

/// Renders a frame, then gives the element with this accessible name, if any.
pub(crate) fn element(cx: &mut VisualTestContext, label: &str) -> Option<gpui_kit::test::ElementSnapshot> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label(label)
    })
}

/// Renders three frames, letting the app settle after each.
pub(crate) fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(TestWindowExt::render_frame);
        cx.run_until_parked();
    }
}

/// Renders a frame, then gives the bounds of the element with this id (it must be there).
pub(crate) fn bounds_of(cx: &mut VisualTestContext, id: &'static str) -> Bounds<Pixels> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(id).bounds()
    })
}

/// Lets the app settle (sleeping between rounds, for work on other threads) until `done`, or panics.
pub(crate) fn settle(cx: &mut VisualTestContext, what: &str, mut done: impl FnMut(&mut VisualTestContext) -> bool) {
    for _ in 0..400 {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("{what} never happened");
}

/// A drop answer that accepts, with the copy and move words for a target called `name`.
pub(crate) fn under(name: &str) -> DropAnswer {
    DropAnswer::Accept(Under {
        name: name.into(),
        copy: "Copy to %1".into(),
        moves: "Move to %1".into(),
        always_move: false,
    })
}

/// A remote connection with only an id, a name and an endpoint.
pub(crate) fn share(id: &str, name: &str, endpoint: &str) -> RemoteConnection {
    RemoteConnection {
        id: id.into(),
        name: name.into(),
        endpoint: endpoint.into(),
        ..Default::default()
    }
}

/// Some marks: a label, tags and a comment.
pub(crate) fn marks(label: Option<&str>, tags: &[&str], comment: Option<&str>) -> Marks {
    Marks {
        label: label.map(str::to_string),
        tags: tags.iter().map(ToString::to_string).collect(),
        comment: comment.map(str::to_string),
    }
}

/// Lets what is under way finish, and the notifications that were taken down leave.
pub(crate) fn settle_notifications(cx: &mut VisualTestContext) {
    for _ in 0..40 {
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(2));
    }
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
}

/// Renders a frame, then clicks the element with this accessible name by its own id.
pub(crate) fn click_label(cx: &mut VisualTestContext, label: &str) {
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

/// The last part of `path` as text, which is how the tests name items.
pub(crate) fn name_of(path: &Path) -> String {
    into_text(path.file_name().unwrap_or(path.as_os_str()))
}
