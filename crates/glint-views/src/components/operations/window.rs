//! The window itself: made when core first tells of an operation, and closed a moment after the last one has ended.
//!
//! It comes up without the keyboard, over the middle of the main window or where someone has moved it to, and behind the
//! window of another program that is in front. Win32 calls that send messages never run inside a GPUI callback
//! (docs/architecture/ui.md): they are posted with [`core_bridge::post_to_ui`].

use super::{Command, Operations, WIDTH, words};
use crate::components::quick_search::window::{centered_on, size_at};
use crate::frame::Frame;
use crate::kit::prelude::*;
use crate::platform::window_state::{self, ProgressState};
use crate::{core_bridge, interface_size, state};
use glint_core::fsx::{Unreported, unreported};
use glint_core::shell::progress::{Operation, Stage, show_in};
use glint_win::window::{Hwnd, Rect};
use std::cell::Cell;
use std::ffi::OsStr;
use std::time::Duration;

/// How long the window stays once the last operation has ended, with its bar full.
const STAYS_FOR: Duration = Duration::from_millis(400);

/// The window, once it is there.
struct Made {
    handle: AnyWindowHandle,
    view: Entity<Operations>,
    hwnd: Hwnd,
    /// How high what is in it was, and how large it was drawn, when it was last placed.
    placed: Option<(f32, f32)>,
    /// What its taskbar button was last told: the title, and the bar in steps of half a percent.
    told: Option<(SharedString, ProgressState, u64)>,
}

/// The window while there is one, and what outlives it.
#[derive(Default)]
struct OperationsWindow {
    made: Option<Made>,
    /// The wait before it goes.
    leaving: Option<Task<()>>,
}

impl Global for OperationsWindow {}

thread_local! {
    /// Where the window was put, to tell whether someone has moved it since.
    static PUT_AT: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    /// Where someone has moved it to, for as long as Glint runs.
    static MOVED_TO: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
}

/// Shows the progress of what Windows does for Glint from now on, for as long as the setting says so. Call once, from
/// start-up.
pub fn init(cx: &mut App) {
    let Some(core) = cx.try_global::<core_bridge::Core>() else {
        return;
    };
    let (app, events) = (core.app.clone(), core.events.clone());
    cx.set_global(OperationsWindow::default());
    cx.subscribe(&events, |_, event: &core_bridge::CoreEvent, cx| {
        if let core_bridge::CoreEvent::Operations(operations) = event {
            show(operations, cx);
        }
    })
    .detach();
    let mut shows = state::settings(cx).transfers.own_progress;
    show_in(&app, shows);
    cx.observe_global::<state::UiState>(move |cx| {
        let wanted = state::settings(cx).transfers.own_progress;
        if wanted != shows {
            shows = wanted;
            show_in(&app, shows);
        }
    })
    .detach();
}

/// Whether `handle` is this window, so a "last window closed" check can leave it out.
#[must_use]
pub fn is_operations_window(cx: &App, handle: AnyWindowHandle) -> bool {
    let window = cx.try_global::<OperationsWindow>();
    window
        .and_then(|window| window.made.as_ref())
        .is_some_and(|made| made.handle == handle)
}

/// Takes core's list of the operations that go on, and makes the window for the first or lets it go after the last.
fn show(operations: &[Operation], cx: &mut App) {
    let is_there = cx.global::<OperationsWindow>().made.is_some();
    if operations.is_empty() {
        if is_there {
            let leaving = cx.spawn(async move |cx| {
                cx.background_executor().timer(STAYS_FOR).await;
                cx.update(close);
            });
            cx.global_mut::<OperationsWindow>().leaving = Some(leaving);
        }
    } else {
        cx.global_mut::<OperationsWindow>().leaving = None;
        if !is_there && !make(operations, cx) {
            return;
        }
    }
    if let Some(view) = view(cx) {
        view.update(cx, |view, cx| view.apply(operations, cx));
    }
}

fn view(cx: &App) -> Option<Entity<Operations>> {
    let window = cx.try_global::<OperationsWindow>()?;
    window.made.as_ref().map(|made| made.view.clone())
}

/// Opens the window, hidden. Where that fails, says why in the crash log, has Windows show the progress of what comes next,
/// and answers false.
fn make(operations: &[Operation], cx: &mut App) -> bool {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(WIDTH * 4.), px(WIDTH)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(words::window_title(operations)),
            ..TitleBar::title_bar_options()
        }),
        // Placed and shown below, without the keyboard: whoever copies goes on with something else.
        focus: false,
        show: false,
        is_resizable: false,
        window_background: WindowBackgroundAppearance::Opaque,
        ..Default::default()
    };
    let opened = open_window(options, cx, |window, cx| {
        interface_size::apply(window, cx);
        cx.new(|cx| Operations::new(Command::send, cx))
    });
    let made = opened.and_then(|(handle, view)| {
        let content = view.clone();
        let hwnd = handle.update(cx, |_, window, cx| {
            window.on_window_should_close(cx, move |window, cx| {
                if content.update(cx, |view, cx| view.closes(window, cx)) {
                    cx.defer(close);
                }
                false
            });
            core_bridge::hwnd_of(window)
        })?;
        Ok(hwnd.map(|hwnd| Made {
            handle,
            view,
            hwnd,
            placed: None,
            told: None,
        }))
    });
    match made {
        Ok(Some(made)) => {
            Frame::of(cx).give(made.hwnd);
            // Whatever changes in it.
            cx.observe(&made.view, |_, cx| follow(cx)).detach();
            cx.global_mut::<OperationsWindow>().made = Some(made);
            true
        }
        failed => {
            let why = failed
                .err()
                .map_or_else(|| "it has no handle".to_owned(), |error| format!("{error:#}"));
            glint_core::crash::note(format_args!("couldn't make the window of the copies: {why}"));
            if let Some(core) = cx.try_global::<core_bridge::Core>() {
                show_in(&core.app, false);
            }
            false
        }
    }
}

/// Has the window as large as what is in it, and its taskbar button say how far that is.
fn follow(cx: &mut App) {
    let over = core_bridge::main_window(cx).and_then(|main| Some(Hwnd::from_raw(main.hwnd().ok()?.0 as isize)));
    let Some(view) = view(cx) else { return };
    let (height, title, state, points) = view.read_with(cx, |view, _| {
        (
            view.height(),
            words::window_title(&view.all),
            bar_state(&view.all),
            words::points(&view.all),
        )
    });
    let Some(made) = cx.global_mut::<OperationsWindow>().made.as_mut() else {
        return;
    };
    let (hwnd, handle) = (made.hwnd, made.handle);
    let size = Some((height, interface_size::scale_at(hwnd.dpi())));
    // A minimized one is placed once it is back.
    if made.placed != size && !hwnd.is_minimized() {
        let is_new = made.placed.is_none();
        made.placed = size;
        core_bridge::post_to_ui(move || place(hwnd, height * 4., is_new, over));
    }
    let steps = words::share(points).map_or(0, |share| glint_model::num::saturating_u64((share * 200.0).round()));
    let now = Some((title.clone(), state, steps));
    if made.told == now {
        return;
    }
    made.told = now;
    core_bridge::post_to_ui(move || hwnd.set_text(OsStr::new(title.as_ref())));
    // In a task, so it runs between updates, with the window free (this may be inside one).
    cx.spawn(async move |cx| {
        let (done, all) = points;
        cx.update_window(handle, |_, window, _| {
            window_state::taskbar_share(window, state, Some(done), Some(all));
        })
        .ok();
    })
    .detach();
}

/// How the bar on the taskbar button looks: yellow when one of the operations asks something or all of them are paused, green
/// once what there is to do is known, and running to and fro until then.
fn bar_state(operations: &[Operation]) -> ProgressState {
    let is = |stage: Stage| move |operation: &Operation| operation.stage == stage;
    if operations.iter().any(is(Stage::Asking)) || operations.iter().all(is(Stage::Paused)) {
        ProgressState::Paused
    } else if words::percent(operations).is_some() {
        ProgressState::Normal
    } else {
        ProgressState::Indeterminate
    }
}

/// Closes the window, if it is there.
pub fn close(cx: &mut App) {
    if !cx.has_global::<OperationsWindow>() {
        return;
    }
    let window = cx.global_mut::<OperationsWindow>();
    window.leaving = None;
    let Some(made) = window.made.take() else { return };
    // A minimized window is nowhere.
    if let Ok(rect) = made.hwnd.rect()
        && !made.hwnd.is_minimized()
        && PUT_AT.get().is_some_and(|put| put != (rect.left, rect.top))
    {
        MOVED_TO.set(Some((rect.left, rect.top)));
    }
    made.handle.update(cx, |_, window, _| window.remove_window()).ok();
}

/// Makes the window `height` logical pixels high, all of it on its monitor. A new one goes where the last was moved to, or
/// over the middle of the window `over`, and is shown.
fn place(hwnd: Hwnd, height: f32, is_new: bool, over: Option<Hwnd>) {
    let over = over.filter(|over| over.is_visible() && !over.is_minimized());
    if is_new {
        // To its monitor first, whose scale it is then drawn at.
        let at = MOVED_TO
            .get()
            .or_else(|| over?.rect().ok().map(|over| (over.left, over.top)));
        if let Some((x, y)) = at {
            unreported(
                hwnd.move_corner_to(glint_win::window::Point { x, y }),
                Unreported::Cosmetic,
            );
        }
    }
    let (Ok(rect), Ok(content), Ok(free)) = (hwnd.rect(), hwnd.client_size(), hwnd.monitor_work_area()) else {
        return;
    };
    let size = |r: Rect| (r.right.saturating_sub(r.left), r.bottom.saturating_sub(r.top));
    let whole = size(rect);
    let border = (whole.0.saturating_sub(content.0), whole.1.saturating_sub(content.1));
    let wanted = size_at(
        (WIDTH * 4., height),
        interface_size::scale_at(hwnd.dpi()),
        border,
        size(free),
    );
    let at = if is_new && MOVED_TO.get().is_none() {
        let middle = over.and_then(|over| over.rect().ok()).unwrap_or(free);
        centered_on(
            (middle.left, middle.top, middle.right, middle.bottom),
            wanted.0,
            wanted.1,
        )
    } else {
        (rect.left, rect.top)
    };
    let place = within(at, wanted, free);
    if is_new {
        PUT_AT.set(Some((place.left, place.top)));
        unreported(hwnd.show_in(place), Unreported::Cosmetic);
    } else {
        // Moved up to have room is not moved by someone.
        if PUT_AT.get() == Some((rect.left, rect.top)) {
            PUT_AT.set(Some((place.left, place.top)));
        }
        unreported(hwnd.move_to(place), Unreported::Cosmetic);
    }
}

/// A window of `size` whose top left corner is at `at`, or as near to that as all of the window is in `free`.
fn within(at: (i32, i32), size: (i32, i32), free: Rect) -> Rect {
    let near = |at: i32, size: i32, least: i32, most: i32| at.min(most.saturating_sub(size)).max(least);
    let left = near(at.0, size.0, free.left, free.right);
    let top = near(at.1, size.1, free.top, free.bottom);
    Rect {
        left,
        top,
        right: left.saturating_add(size.0),
        bottom: top.saturating_add(size.1),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_of_the_window_is_on_its_monitor() {
        let free = Rect {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1040,
        };
        let at = |x, y| {
            let place = within((x, y), (440, 130), free);
            assert_eq!((place.right - place.left, place.bottom - place.top), (440, 130));
            (place.left, place.top)
        };
        assert_eq!(at(-1000, 500), (-1000, 500));
        // A card more than there is room for under it, and a monitor that is gone.
        assert_eq!(at(-1000, 1000), (-1000, 910));
        assert_eq!(at(700, -300), (-440, 0));
    }
}
