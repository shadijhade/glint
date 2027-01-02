//! The window itself: made when core first tells of an operation, and closed a moment after the last one has ended.
//!
//! It comes up without the keyboard. For what Glint does, that is over the middle of the main window and behind the window of
//! another program that is in front. For what another program does it is where Windows' window for that is, which it stands in
//! for, and in front of the program. Once someone has moved it, it comes up there. Win32 calls that send messages never run
//! inside a GPUI callback (docs/architecture/ui.md): they are posted with [`core_bridge::post_to_ui`].

use super::{Command, Operations, WIDTH, question, question_of, words};
use crate::components::quick_search::window::{centered_on, size_at};
use crate::frame::Frame;
use crate::kit::prelude::*;
use crate::platform::window_state::{self, ProgressState};
use crate::{core_bridge, interface_size, state, theme};
use glint_core::fsx::{Unreported, unreported};
use glint_core::operation_window;
use glint_core::shell::progress::{Operation, Stage, What, show_in};
use glint_win::window::{Hwnd, Point, Rect, Show};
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
    /// How large what is in it was, and how large it was drawn, when it was last placed.
    placed: Option<((f32, f32), f32)>,
    /// What its taskbar button was last told: the title, and the bar in steps of half a percent.
    told: Option<(SharedString, ProgressState, u64)>,
    /// The number of the last operation of another program that it came to the top for.
    raised_for: u64,
    /// The number of the last question that it came to the top for.
    asked_for: u64,
    /// The operations about which a window of Windows' asks something by itself, each with that window, which this one doesn't
    /// cover.
    gives_way: Vec<(u64, Hwnd)>,
}

/// What a new window stands in for or belongs to.
#[derive(Clone, Copy)]
enum Over {
    /// Windows' window, by its top left corner: its size says nothing before it was drawn.
    Windows(Hwnd),
    /// The main window, by its middle.
    Main(Hwnd),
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

/// Shows the progress of what Windows does for Glint from now on, for as long as the setting says so, and with `others` that
/// of other programs too, and asks before their deletes, where their setting says so. Call once, from start-up.
pub fn init(others: bool, cx: &mut App) {
    let Some(core) = cx.try_global::<core_bridge::Core>() else {
        return;
    };
    let (app, events) = (core.app.clone(), core.events.clone());
    cx.set_global(OperationsWindow::default());
    cx.subscribe(&events, |_, event: &core_bridge::CoreEvent, cx| match event {
        core_bridge::CoreEvent::Operations(operations) => show(operations, cx),
        core_bridge::CoreEvent::DeleteQuestions(questions) => question::show(questions, cx),
        _ => {}
    })
    .detach();
    let wanted = move |cx: &App| {
        let transfers = state::settings(cx).transfers;
        (transfers.own_progress, others && transfers.others_progress)
    };
    let mut shows = wanted(cx);
    show_in(&app, shows.0);
    operation_window::set_on(&app, shows.1);
    cx.observe_global::<state::UiState>(move |cx| {
        let now = wanted(cx);
        if now != shows {
            shows = now;
            show_in(&app, shows.0);
            operation_window::set_on(&app, shows.1);
        }
    })
    .detach();
}

/// Whether `handle` is this window or that of a question, so a "last window closed" check can leave it out.
#[must_use]
pub fn is_operations_window(cx: &App, handle: AnyWindowHandle) -> bool {
    let window = cx.try_global::<OperationsWindow>();
    let made = window.and_then(|window| window.made.as_ref());
    made.is_some_and(|made| made.handle == handle) || question::is_one(cx, handle)
}

/// Takes core's list of the operations that go on, and makes the window for the first or lets it go after the last.
fn show(operations: &[Operation], cx: &mut App) {
    let is_there = cx.global::<OperationsWindow>().made.is_some();
    if operations.is_empty() {
        if is_there {
            let leaving = cx.spawn(async move |cx| {
                cx.background_executor().timer(STAYS_FOR).await;
                cx.update(leave);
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

/// Opens the window, hidden. Where that fails, says why in the crash log, has Windows show the progress of what comes next and
/// of what other programs do, and answers false.
fn make(operations: &[Operation], cx: &mut App) -> bool {
    let opened = open_window(options(words::window_title(operations), cx), cx, |window, cx| {
        interface_size::apply(window, cx);
        cx.new(|cx| {
            let mut view = Operations::new(Command::send, cx);
            // The first frame is drawn before the window is placed, and says how high a question is. This isn't told of:
            // `follow` doesn't listen yet, and of several changes in one update GPUI tells only once.
            view.take(operations, cx);
            view
        })
    });
    let made = opened.and_then(|(handle, view)| {
        let content = view.clone();
        let hwnd = handle.update(cx, |_, window, cx| {
            window.on_window_should_close(cx, move |window, cx| {
                if content.update(cx, |view, cx| view.closes(window, cx)) {
                    cx.defer(leave);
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
            raised_for: 0,
            asked_for: 0,
            gives_way: Vec::new(),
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
                operation_window::set_on(&core.app, false);
            }
            false
        }
    }
}

/// How a window called `title` is opened: hidden, to be placed and shown later without the keyboard, as whoever copies goes on
/// with something else.
pub(in crate::components) fn options(title: SharedString, cx: &App) -> WindowOptions {
    let (width, height) = room_for(WIDTH / 4., cx);
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title),
            ..TitleBar::title_bar_options()
        }),
        focus: false,
        show: false,
        is_resizable: false,
        window_background: WindowBackgroundAppearance::Opaque,
        ..Default::default()
    }
}

/// The room that what is in the window takes, `height` of [`space`]'s units high, in logical pixels: both follow the text size.
pub(super) fn room_for(height: f32, cx: &App) -> (f32, f32) {
    let unit = f32::from(space(1.).to_pixels(theme::rem_size(cx)));
    (WIDTH * unit, height * unit)
}

/// Has the window as large as what is in it and where it is seen, and its taskbar button say how far that is.
fn follow(cx: &mut App) {
    let main = core_bridge::main_window(cx).and_then(|main| Some(Hwnd::from_raw(main.hwnd().ok()?.0 as isize)));
    let Some(view) = view(cx) else { return };
    let (room, all) = view.read_with(cx, |view, cx| (room_for(view.height(), cx), view.all.clone()));
    let Some(made) = cx.global_mut::<OperationsWindow>().made.as_mut() else {
        return;
    };
    let (hwnd, handle) = (made.hwnd, made.handle);
    let size = Some((room, interface_size::scale_at(hwnd.dpi())));
    let asked = made.not_asked_yet(&all);
    let first = asked.first().copied();
    let mut is_minimized = hwnd.is_minimized();
    if is_minimized && first.is_some() {
        core_bridge::post_to_ui(move || hwnd.show(Show::RestoredBehind));
        is_minimized = false;
    }
    // A minimized one is placed once it is back.
    if made.placed != size && !is_minimized {
        let is_new = made.placed.is_none();
        made.placed = size;
        let last = theirs(&all).last().map(|(_, window)| Over::Windows(*window));
        let over = last.or_else(|| main.map(Over::Main));
        core_bridge::post_to_ui(move || place(hwnd, room, is_new, over));
    }
    made.comes_up(&all, asked);
    let (title, state, points) = (words::window_title(&all), bar_state(&all), words::points(&all));
    let steps = words::share(points).map_or(0, |share| glint_model::num::saturating_u64((share * 200.0).round()));
    let now = Some((title.clone(), state, steps));
    let is_news = made.told != now;
    made.told = now;
    if is_news {
        core_bridge::post_to_ui(move || hwnd.set_text(OsStr::new(title.as_ref())));
    }
    if !is_news && first.is_none() {
        return;
    }
    // In a task, so it runs between updates, with the window free (this may be inside one).
    cx.spawn(async move |cx| {
        let (done, all) = points;
        cx.update_window(handle, |_, window, cx| {
            if is_news {
                window_state::taskbar_share(window, state, Some(done), Some(all));
            }
            if let Some(question) = first {
                window_state::ask_for_attention(window);
                view.update(cx, |view, cx| view.turns_to(question, window, cx));
            }
        })
        .ok();
    })
    .detach();
}

/// The operations of other programs among `all`, the last to begin last, each with Windows' window for it.
fn theirs(all: &[Operation]) -> Vec<(&Operation, Hwnd)> {
    let theirs = all.iter().filter_map(|one| match &one.what {
        What::Theirs(theirs) => Some((one, theirs.window)),
        What::Own(_) => None,
    });
    let mut theirs: Vec<_> = theirs.collect();
    theirs.sort_by_key(|(one, _)| one.id);
    theirs
}

/// The operations among `all` about which a window of Windows' asks something by itself, each with that window. The last to
/// begin is last.
fn asked_by_windows(all: &[Operation]) -> Vec<(u64, Hwnd)> {
    let asking = all.iter().filter(|one| one.stage == Stage::Asking);
    let windows = asking.filter_map(|one| {
        let window = match &one.what {
            What::Theirs(theirs) => theirs.question.is_none().then_some(theirs.window),
            What::Own(own) => own.asks_in,
        };
        Some((one.id, window?))
    });
    let mut windows: Vec<_> = windows.collect();
    windows.sort_by_key(|(id, _)| *id);
    windows
}

impl Made {
    /// The questions about `all` that the window hasn't come to the top for.
    fn not_asked_yet(&self, all: &[Operation]) -> Vec<u64> {
        let asked = all.iter().filter_map(question_of).map(|asked| asked.id);
        asked.filter(|id| *id > self.asked_for).collect()
    }

    /// Has the window come to the top for an operation of another program that is new, and for the questions `asked`, which
    /// core then hears are asked in it. It goes under a window of Windows' that asks something by itself: that of another
    /// program's operation is in the same place, and that of Glint's own came first.
    fn comes_up(&mut self, all: &[Operation], asked: Vec<u64>) {
        let theirs = theirs(all);
        let last = theirs.last().map_or(0, |(one, _)| one.id);
        // The program that it is for is in front.
        let rises = last > self.raised_for || !asked.is_empty();
        self.raised_for = self.raised_for.max(last);
        self.asked_for = asked.iter().copied().fold(self.asked_for, u64::max);
        let gives_way = asked_by_windows(all);
        let above: Vec<Hwnd> = gives_way.iter().map(|(_, window)| *window).collect();
        let moves = rises || gives_way.iter().any(|asks| !self.gives_way.contains(asks));
        self.gives_way = gives_way;
        if !moves {
            return;
        }
        let hwnd = self.hwnd;
        core_bridge::post_to_ui(move || {
            if rises {
                hwnd.raise();
            }
            // The last has come to the top last.
            above.into_iter().rev().for_each(|window| hwnd.put_under(window));
            // Core has Windows' window ask when it isn't told so.
            for question in asked.into_iter().filter(|_| hwnd.is_visible()) {
                operation_window::is_asked_in(question, hwnd);
            }
        });
    }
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

/// Closes the window, if it is there, and those of the questions.
pub fn close(cx: &mut App) {
    question::close(cx);
    leave(cx);
}

/// Closes the window, if it is there.
fn leave(cx: &mut App) {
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

/// Makes the window as large as it is with `inside` in it, in logical pixels, all of it on its monitor. A new one goes where
/// the last was moved to, or where `over` says, and is shown.
fn place(hwnd: Hwnd, inside: (f32, f32), is_new: bool, over: Option<Over>) {
    // Windows' window is hidden, and in its place all the same. The main window can be in the tray.
    let (corner, middle) = match over {
        Some(Over::Windows(window)) => (window.rect().ok().map(|rect| (rect.left, rect.top)), None),
        Some(Over::Main(main)) if main.is_visible() && !main.is_minimized() => (None, main.rect().ok()),
        Some(Over::Main(_)) | None => (None, None),
    };
    let corner = MOVED_TO.get().or(corner);
    if is_new {
        // To its monitor first, whose scale it is then drawn at.
        if let Some((x, y)) = corner.or_else(|| middle.map(|over| (over.left, over.top))) {
            unreported(hwnd.move_corner_to(Point { x, y }), Unreported::Cosmetic);
        }
    }
    let (Ok(rect), Some((wanted, free))) = (hwnd.rect(), size_for(hwnd, inside)) else {
        return;
    };
    let place = if is_new && corner.is_none() {
        middle_of(middle.unwrap_or(free), wanted, free)
    } else {
        within((rect.left, rect.top), wanted, free)
    };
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

/// How large the window is with `inside` in it, in logical pixels, and the room on its monitor.
fn size_for(hwnd: Hwnd, inside: (f32, f32)) -> Option<((i32, i32), Rect)> {
    let (whole, content, free) = (
        hwnd.rect().ok()?,
        hwnd.client_size().ok()?,
        hwnd.monitor_work_area().ok()?,
    );
    let size = |r: Rect| (r.right.saturating_sub(r.left), r.bottom.saturating_sub(r.top));
    let whole = size(whole);
    let border = (whole.0.saturating_sub(content.0), whole.1.saturating_sub(content.1));
    let scale = interface_size::scale_at(hwnd.dpi());
    Some((size_at(inside, scale, border, size(free)), free))
}

/// The place of the window over the middle of `over`, with `inside` in it, in logical pixels. It is on the monitor of that
/// from now on.
pub(in crate::components) fn over_the_middle(hwnd: Hwnd, inside: (f32, f32), over: Rect) -> Option<Rect> {
    // To its monitor first, whose scale it is then drawn at.
    let (x, y) = (over.left, over.top);
    unreported(hwnd.move_corner_to(Point { x, y }), Unreported::Cosmetic);
    let (size, free) = size_for(hwnd, inside)?;
    Some(middle_of(over, size, free))
}

/// A window of `size` over the middle of `over`, or as near to that as all of the window is in `free`.
fn middle_of(over: Rect, size: (i32, i32), free: Rect) -> Rect {
    let at = centered_on((over.left, over.top, over.right, over.bottom), size.0, size.1);
    within(at, size, free)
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
    use glint_core::shell::progress::{Doing, Own, Progress, Theirs};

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

    /// Bug: Windows' question about a file that Glint copied came first, and Glint's window over it.
    #[test]
    fn the_window_goes_under_each_that_windows_asks_in_by_itself() {
        let at = |stage, id: u64, what| Operation {
            id,
            what,
            stage,
            progress: Progress::default(),
            current: None,
            speed: 0.0,
            left: None,
        };
        let own = |window: Option<isize>| {
            What::Own(Own {
                doing: Doing::Copying,
                count: 1,
                name: None,
                dest: None,
                asks_in: window.map(Hwnd::from_raw),
            })
        };
        let theirs = |window: isize| {
            What::Theirs(Theirs {
                program: None,
                called: String::new(),
                title: String::new(),
                time: String::new(),
                items: String::new(),
                question: None,
                window: Hwnd::from_raw(window),
            })
        };
        let all = [
            at(Stage::Asking, 4, theirs(40)),
            // Its window isn't known yet.
            at(Stage::Asking, 3, own(None)),
            at(Stage::Asking, 2, own(Some(20))),
            // It has had its answer.
            at(Stage::Going, 1, own(Some(10))),
            at(Stage::Going, 5, theirs(50)),
        ];
        assert_eq!(
            asked_by_windows(&all),
            [(2, Hwnd::from_raw(20)), (4, Hwnd::from_raw(40))]
        );
    }
}
