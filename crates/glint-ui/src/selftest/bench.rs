//! `GLINT_SELFTEST=bench:<folder>`: a measured run of the real window over a big folder, for `npm run bench -- --ui`
//! (scripts/bench.mjs). Each thing done is a step of what `GLINT_FRAME_STATS` keeps (`perf::step`): the folder opened
//! and left, scrolled, pointed at, walked through and selected with the keys (from near and from far), read again with
//! all of it selected, filtered, shown as a grid, zoomed, and searched by name and inside its files, and a copy shown in
//! its panel. Then Glint quits, with 1 as its exit code when the run couldn't be finished.
//!
//! The pointer, the wheel and the keys are made up and given to Glint's own window: the real ones are left alone. The
//! copy is made up too, and copies nothing. The run only looks: it clicks nothing and presses no key that could change
//! a file.

use crate::explorer::{self, ExplorerEvent, NavOptions, ViewMode, Wider};
use crate::kit::prelude::*;
use crate::{core_bridge, perf, startup};
use glint_core::queue::{JobState, JobView};
use glint_model::location::Location;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// How often the pointer moves and the wheel turns: at each tick of Windows' timers, 64 a second.
const POINTER: Duration = Duration::from_millis(15);
/// How often a key held down repeats: every other tick, close to the fastest Windows can be set to.
const REPEAT: Duration = Duration::from_millis(30);
/// How often a letter is typed.
const TYPING: Duration = Duration::from_millis(120);
/// What a step is given to come to rest before the next: pictures arrive, animations end.
const REST: Duration = Duration::from_millis(700);
/// The longest wait for a folder, and for a search through all of its files.
const FOLDER: Duration = Duration::from_secs(30);
const SEARCH: Duration = Duration::from_secs(180);

/// How many times the folder is opened and left again, and the whole of it selected.
const TIMES: usize = 5;

/// Why a run stopped before its end.
type Stopped = &'static str;

pub(super) fn start(folder: &str, cx: &mut App) {
    // The script names the folder as text.
    let folder = Location::parse(folder);
    cx.spawn(async move |cx| {
        let code = match run(&folder, cx).await {
            Ok(()) => 0,
            Err(why) => {
                eprintln!("glint: the measured run stopped: {why}");
                1
            }
        };
        cx.update(|cx| cx.global::<core_bridge::Core>().app.exit(code));
    })
    .detach();
}

/// The whole run.
///
/// # Errors
///
/// What the window didn't do when it was asked to: from there on the numbers would be of something else.
async fn run(folder: &Location, cx: &mut AsyncApp) -> Result<(), Stopped> {
    const OPENS: Stopped = "the folder didn't open, or has nothing in it";
    rest(cx).await;
    // Frames are drawn as often as the display shows one, so two runs on different displays don't compare.
    if let Some(refresh) = in_main(cx, |window, cx| window.refresh_interval(cx)).flatten() {
        perf::note("refresh", refresh.as_secs_f64() * 1000.0);
    }
    perf::note_memory("start");
    for _ in 0..TIMES {
        check(open(folder, cx).await, OPENS)?;
        check(leave(folder, cx).await, "the folder above didn't open")?;
    }
    check(open(folder, cx).await, OPENS)?;
    perf::note_memory("open");

    scroll("scroll", 120, cx).await;
    point_around(cx).await;
    check(walk(cx).await, "the files didn't take the keys")?;
    select(cx).await;
    reread_selected(cx).await;
    check(filter(cx).await, "the search box didn't take the keys")?;
    perf::note_memory("list");

    as_grid(cx).await;
    perf::note_memory("grid");
    check(search_names(folder, cx).await, "the search by name didn't end")?;
    check(search(cx).await, "the search didn't end")?;
    copying(cx).await;
    // A key that went elsewhere may have left it.
    let stayed = tab(cx, |tab| tab.location == *folder);
    check(stayed, "the window is no longer in the folder")?;

    // What is drawn with nothing to draw for.
    perf::step("idle");
    pause(Duration::from_secs(2), cx).await;
    Ok(())
}

/// # Errors
///
/// `why`, unless the window `did` as it was asked.
fn check(did: bool, why: Stopped) -> Result<(), Stopped> {
    did.then_some(()).ok_or(why)
}

/// Opens the folder, as Enter on it would: whether it did.
async fn open(folder: &Location, cx: &mut AsyncApp) -> bool {
    perf::step("open");
    let target = folder.clone();
    cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.navigate(target, NavOptions::default(), cx)));
    let opened = until(FOLDER, cx, |tab| {
        !tab.loading && tab.location == *folder && !tab.rows.is_empty()
    })
    .await;
    rest(cx).await;
    opened
}

/// Goes to the folder above: whether it did.
async fn leave(folder: &Location, cx: &mut AsyncApp) -> bool {
    perf::step("leave");
    cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.go_up(cx).detach()));
    let left = until(FOLDER, cx, |tab| !tab.loading && tab.location != *folder).await;
    rest(cx).await;
    left
}

/// Turns the wheel `notches` down and half as many back up, over the files.
async fn scroll(step: &'static str, notches: usize, cx: &mut AsyncApp) {
    perf::step(step);
    let over = in_window(0.5, 0.6, cx);
    point_at(over, cx);
    for notch in 0..notches + notches / 2 {
        // Three lines a notch, as Windows is set unless told otherwise.
        let lines = if notch < notches { -3. } else { 3. };
        wheel(over, lines, Modifiers::default(), cx);
        pause(POINTER, cx).await;
    }
    rest(cx).await;
}

/// Moves the pointer down and up the files, as a hand on its way somewhere else does.
async fn point_around(cx: &mut AsyncApp) {
    const PLACES: u16 = 60;
    perf::step("hover");
    for sweep in 0..6 {
        for place in 0..PLACES {
            let along = f32::from(if sweep % 2 == 0 { place } else { PLACES - place }) / f32::from(PLACES);
            point_at(in_window(0.4, 0.35 + 0.5 * along, cx), cx);
            pause(POINTER, cx).await;
        }
    }
    rest(cx).await;
}

/// Holds Down: whether the files took it.
async fn walk(cx: &mut AsyncApp) -> bool {
    perf::step("keys");
    focus_files(cx);
    hold("down", 90, cx).await;
    tab(cx, |tab| tab.selection.focus().is_some())
}

/// Holds Shift+Down, then selects to the end and all of it, over and over.
async fn select(cx: &mut AsyncApp) {
    perf::step("select");
    hold("shift-down", 90, cx).await;
    press("home", cx);
    rest(cx).await;
    for (step, keys) in [("select to the end", "shift-end"), ("select all", "ctrl-a")] {
        perf::step(step);
        for _ in 0..TIMES {
            press(keys, cx);
            rest(cx).await;
            press("home", cx);
            rest(cx).await;
        }
    }
    // A selection grown far from where it began: Shift+Down from half a folder away, and Shift+Up back from its end.
    perf::step("select far down");
    let half = cx.update(|cx| {
        let explorer = explorer::explorer(cx);
        let rows = explorer.read(cx).active_tab().map(|tab| tab.rows.clone())?;
        let half = rows.len() / 2;
        explorer.update(cx, |e, cx| e.select_range(&rows, half, false, cx));
        Some(half)
    });
    if half.is_some() {
        rest(cx).await;
        hold("shift-down", 60, cx).await;
    }
    press("home", cx);
    rest(cx).await;
    perf::step("select back from the end");
    press("shift-end", cx);
    rest(cx).await;
    hold("shift-up", 60, cx).await;
    press("home", cx);
    rest(cx).await;
}

/// Reads the folder again with all of it selected, as a change on disk would: the selection is found again in what was
/// read.
async fn reread_selected(cx: &mut AsyncApp) {
    press("ctrl-a", cx);
    rest(cx).await;
    perf::step("read again, all selected");
    for _ in 0..TIMES {
        let reading = cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.reload(None, cx)));
        reading.await;
        rest(cx).await;
    }
    press("home", cx);
    rest(cx).await;
}

/// Types a word into the search box and takes it out again: whether the box took both.
async fn filter(cx: &mut AsyncApp) -> bool {
    const WORD: [&str; 6] = ["r", "e", "p", "o", "r", "t"];
    perf::step("filter");
    press("ctrl-f", cx);
    rest(cx).await;
    for letter in WORD {
        press(letter, cx);
        pause(TYPING, cx).await;
    }
    let typed = until(FOLDER, cx, |tab| tab.filter == WORD.concat()).await;
    rest(cx).await;
    for _ in WORD {
        press("backspace", cx);
        pause(TYPING, cx).await;
    }
    let cleared = until(FOLDER, cx, |tab| {
        tab.filter.is_empty() && tab.find.is_none() && !tab.loading
    })
    .await;
    rest(cx).await;
    focus_files(cx);
    typed && cleared
}

/// Shows the files as pictures, scrolls and zooms them, and goes back to the list.
async fn as_grid(cx: &mut AsyncApp) {
    show_as(ViewMode::Grid, cx).await;
    scroll("grid scroll", 60, cx).await;
    perf::step("grid zoom");
    let over = in_window(0.5, 0.6, cx);
    // A notch toward bigger, and as many back.
    for lines in [3., 3., 3., -3., -3., -3.] {
        wheel(over, lines, Modifiers::control(), cx);
        rest(cx).await;
    }
    show_as(ViewMode::List, cx).await;
}

async fn show_as(view: ViewMode, cx: &mut AsyncApp) {
    perf::step("change view");
    cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.set_view(view, None, cx)));
    rest(cx).await;
}

/// Lists every file below the folder, as the flat view does: whether that ended.
async fn search_names(folder: &Location, cx: &mut AsyncApp) -> bool {
    perf::step("search names");
    let done = find("", &Wider::flat_in(folder.clone()).without_limit(), cx).await;
    perf::note_memory("search names");
    cx.update(|cx| explorer::explorer(cx).update(cx, explorer::Explorer::clear_find));
    rest(cx).await;
    done
}

/// Searches, and keeps how long it was until the list had every row in its place: whether the search ended.
async fn find(query: &str, wider: &Wider, cx: &mut AsyncApp) -> bool {
    let from = Instant::now();
    let last = Rc::new(Cell::new(from));
    let rows = last.clone();
    let _heard = cx.update(|cx| {
        cx.subscribe(&explorer::explorer(cx), move |_, event, _| {
            if matches!(event, ExplorerEvent::RowsChanged(_)) {
                rows.set(Instant::now());
            }
        })
    });
    cx.update(|cx| explorer::explorer(cx).update(cx, |e, cx| e.run_find(query, wider, cx).detach()));
    let done = until(SEARCH, cx, |tab| {
        tab.find
            .as_ref()
            .is_some_and(|find| !find.running && !find.inside.running)
    })
    .await;
    rest(cx).await;
    perf::note("all in place", last.get().duration_since(from).as_secs_f64() * 1000.0);
    done
}

/// Shows a copy in its panel while it goes on, told of it as core tells: 10,000 files out of 2,000 folders, as a search
/// finds them. The copy is made up.
async fn copying(cx: &mut AsyncApp) {
    const FILES: u64 = 10_000;
    const FOLDERS: u64 = 2_000;
    const TOLD: u64 = 40;
    perf::step("copying");
    let tell = |jobs: Vec<JobView>, cx: &mut AsyncApp| {
        cx.update(|cx| {
            let core = cx.global::<core_bridge::Core>();
            core.app.emit(core_bridge::CoreEvent::CopyQueue(jobs));
        });
    };
    let mut job = JobView {
        sources: (0..FILES)
            .map(|i| format!("D:\\Photos\\album {}\\{i}.jpg", i % FOLDERS))
            .collect(),
        dest: "E:\\Backup".into(),
        state: JobState::Copying,
        files: FILES,
        bytes: FILES * 4096,
        ..JobView::default()
    };
    cx.update(|cx| explorer::explorer(cx).update(cx, |_, cx| cx.emit(ExplorerEvent::QueueOpened)));
    for _ in 0..TOLD {
        job.files_done += FILES / TOLD;
        job.bytes_done = job.files_done * 4096;
        tell(vec![job.clone()], cx);
        // How often core tells.
        pause(Duration::from_millis(150), cx).await;
    }
    tell(Vec::new(), cx);
    rest(cx).await;
}

/// Looks inside every file for the word the generated ones hold (`Glint.exe bench --fill`), all that is found kept:
/// whether the search ended.
async fn search(cx: &mut AsyncApp) -> bool {
    perf::step("search");
    let wider = Wider {
        unlimited: true,
        ..Wider::default()
    };
    let done = find("needle", &wider, cx).await;
    perf::note_memory("search");
    perf::step("search left");
    cx.update(|cx| explorer::explorer(cx).update(cx, explorer::Explorer::clear_find));
    rest(cx).await;
    done
}

/// What `of` says of the tab shown; false without one.
fn tab(cx: &mut AsyncApp, of: impl FnOnce(&explorer::Tab) -> bool) -> bool {
    cx.update(|cx| explorer::explorer(cx).read(cx).active_tab().is_some_and(of))
}

fn focus_files(cx: &mut AsyncApp) {
    if let Some(workspace) = cx.update(|cx| startup::main_workspace(cx)) {
        in_main(cx, |window, cx| {
            workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
        });
    }
}

/// A key held down: pressed `times`, as often as Windows repeats it, then let go of for a moment.
async fn hold(keys: &'static str, times: usize, cx: &mut AsyncApp) {
    for _ in 0..times {
        press(keys, cx);
        pause(REPEAT, cx).await;
    }
    rest(cx).await;
}

fn press(keys: &'static str, cx: &mut AsyncApp) {
    if let Ok(keystroke) = Keystroke::parse(keys) {
        in_main(cx, |window, cx| window.dispatch_keystroke(keystroke, cx));
    }
}

fn point_at(position: Point<Pixels>, cx: &mut AsyncApp) {
    let moved = MouseMoveEvent {
        position,
        pressed_button: None,
        modifiers: Modifiers::default(),
    };
    in_main(cx, |window, cx| {
        window.dispatch_event(PlatformInput::MouseMove(moved), cx)
    });
}

/// Turns the wheel by `lines` (down when it is negative) with `modifiers` held.
fn wheel(position: Point<Pixels>, lines: f32, modifiers: Modifiers, cx: &mut AsyncApp) {
    let turned = ScrollEvent {
        position,
        delta: ScrollDelta::Lines(point(0., lines)),
        modifiers,
        ..Default::default()
    };
    in_main(cx, |window, cx| {
        window.dispatch_event(PlatformInput::Scroll(turned), cx)
    });
}

/// The place `across` and `down` the window, each from 0 to 1.
fn in_window(across: f32, down: f32, cx: &mut AsyncApp) -> Point<Pixels> {
    in_main(cx, |window, _| {
        let size = window.viewport_size();
        point(size.width * across, size.height * down)
    })
    .unwrap_or_default()
}

/// Runs `act` on the main window. `None` once it is gone: the run's next check says what wasn't done then.
fn in_main<T>(cx: &mut AsyncApp, act: impl FnOnce(&mut Window, &mut App) -> T) -> Option<T> {
    cx.update(|cx| {
        startup::main_window(cx)?
            .update(cx, |_, window, cx| act(window, cx))
            .ok()
    })
}

/// Waits until `ready` holds of the tab shown, or `limit` passes: whether it held.
async fn until(limit: Duration, cx: &mut AsyncApp, ready: impl Fn(&explorer::Tab) -> bool) -> bool {
    let from = Instant::now();
    while from.elapsed() < limit {
        if tab(cx, &ready) {
            return true;
        }
        pause(POINTER, cx).await;
    }
    false
}

async fn rest(cx: &mut AsyncApp) {
    let from = Instant::now();
    while from.elapsed() < REST {
        pause(POINTER, cx).await;
    }
}

/// Waits `time`, and keeps how late the UI thread was to go on after it. What keeps it busy between two frames (results
/// taken in, rows put in order) is in no frame's cost, and a click waits for it just as long.
async fn pause(time: Duration, cx: &mut AsyncApp) {
    let timer = cx.background_executor().timer(time);
    let due = cx.background_spawn(async move {
        timer.await;
        Instant::now()
    });
    perf::note("ui thread late", perf::ms(due.await));
}
