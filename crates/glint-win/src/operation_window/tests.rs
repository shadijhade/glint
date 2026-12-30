//! Windows' window for a slow copy, read, hidden, paused and cancelled from another thread, on a desktop that nobody sees.

use super::testing::{Work, done, from_and_to, window_where};
use super::*;
use crate::desktop::unseen;
use crate::file_dialog::testing::wait;
use crate::message::send_close;
use crate::window::Show;
use std::path::PathBuf;
use std::time::Duration;

/// The folder of a test, deleted when this is dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("glint-operation-window-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder of the test's");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn the_window() -> Hwnd {
    wait("the window", || window_where(is_operation_window))
}

fn only_bar(window: Hwnd) -> Option<Bar> {
    let bars = bars(window);
    assert!(bars.len() < 2, "{bars:?}");
    bars.first().copied()
}

#[test]
fn a_tile_is_told_by_what_its_program_calls_it() {
    assert!(is_tile("eltTile1") && is_tile("eltTile12"));
    assert!(!is_tile("eltTile") && !is_tile("eltTileSourceCheckbox") && !is_tile("eltTimeRemaining"));
}

#[test]
fn a_window_that_has_gone_has_no_bars_and_says_nothing() {
    let nothing = Hwnd::from_raw(0x7FFF_0000);
    assert!(!is_operation_window(nothing));
    assert_eq!(bars(nothing), []);
    let tiles = Tiles::new().expect("Windows starts reading");
    assert!(tiles.read(nothing).is_err());
    assert!(tiles.press(nothing, 0, Press::Pause).is_err());
}

#[test]
fn operation_windows_of_a_process_on_a_desktop_that_nobody_sees() {
    unseen("operation_window::tests::a_slow_copy_is_read_while_hidden_and_paused_and_cancelled");
    unseen("operation_window::tests::a_question_has_no_bar_and_brings_the_window_back");
}

#[test]
#[ignore = "the test before runs it in a process on a desktop that nobody sees"]
fn a_slow_copy_is_read_while_hidden_and_paused_and_cancelled() {
    let folder = Folder::new("copy");
    std::thread::scope(|threads| {
        let copies = threads.spawn(|| done(Work::Copy, &folder.0, 100, Duration::from_millis(60)));
        let window = the_window();
        assert!(!window.is_visible(), "Windows waits a second");
        let first = wait("its bar", || only_bar(window));
        assert!(!first.drawn && !first.paused);
        wait("it", || window.is_visible().then_some(()));
        let shown = only_bar(window).expect("its bar");
        assert!(shown.drawn, "a shown window has it in it");
        assert_eq!(shown.window, first.window);

        window.show_soon(Show::Hidden);
        wait("its end on the screen", || (!window.is_visible()).then_some(()));
        let tiles = Tiles::new().expect("Windows starts reading");
        let read = || tiles.read(window).expect("the window answers");
        let said = read();
        let [Some(tile)] = said.as_slice() else {
            panic!("one tile with an operation: {said:?}")
        };
        let what = tile.title.to_str().expect("text");
        assert!(what.contains("from here") && what.contains("to there"), "{what}");
        // It goes on, and says so.
        let on = || only_bar(window).expect("its bar").done.0;
        let before = on();
        wait("some more of it", || (on() > before).then_some(()));
        assert!(!window.is_visible(), "Windows leaves it hidden");

        assert!(tiles.press(window, 0, Press::Pause).expect("the window answers"));
        wait("the pause", || only_bar(window)?.paused.then_some(()));
        assert!(
            !tiles.press(window, 1, Press::Pause).expect("the window answers"),
            "one tile"
        );
        // The button does nothing until the file that it was at is copied.
        wait("the rest", || {
            let pressed = tiles.press(window, 0, Press::Pause).expect("the window answers");
            pressed.then_some(())
        });
        wait("its end", || (!only_bar(window)?.paused).then_some(()));
        assert!(tiles.press(window, 0, Press::Cancel).expect("the window answers"));
        assert!(!copies.join().expect("the copy ends"), "it was cancelled");
        wait("the end of its window", || (only_bar(window).is_none()).then_some(()));
        let there = std::fs::read_dir(from_and_to(&folder.0).1).expect("the folder").count();
        assert!((1..100).contains(&there), "{there} files are copied");
    });
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_question_has_no_bar_and_brings_the_window_back() {
    let folder = Folder::new("question");
    std::thread::scope(|threads| {
        let copies = threads.spawn(|| done(Work::CopyWithOneTaken, &folder.0, 30, Duration::from_millis(60)));
        let window = the_window();
        wait("it", || window.is_visible().then_some(()));
        window.show_soon(Show::Hidden);
        wait("its end on the screen", || (!window.is_visible()).then_some(()));
        wait("the question", || window.is_visible().then_some(()));
        wait("the place of the bar", || (!only_bar(window)?.drawn).then_some(()));
        let tiles = Tiles::new().expect("Windows starts reading");
        assert_eq!(tiles.read(window).expect("the window answers"), [None]);
        // Closing it cancels the rest.
        send_close(window);
        assert!(!copies.join().expect("the copy ends"));
    });
}
