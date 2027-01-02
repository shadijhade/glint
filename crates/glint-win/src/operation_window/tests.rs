//! Windows' window for a slow copy, read, hidden, paused, cancelled and answered from another thread, on a desktop that
//! nobody sees.

use super::testing::{Work, done, done_as_before, from_and_to, let_go, window_where};
use super::*;
use crate::desktop::unseen;
use crate::file_dialog::testing::wait;
use crate::message::send_close;
use crate::window::Show;
use std::path::{Path, PathBuf};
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

/// Hides `window` as soon as it is seen, and as something is asked in it.
fn hidden_once_it_asks(window: Hwnd) {
    wait("the question", || {
        (window.is_visible() && titled(window) != Titled::Progress).then_some(())
    });
    window.show_soon(Show::Hidden);
    wait("its end on the screen", || (!window.is_visible()).then_some(()));
}

/// What Windows says, as text.
fn words(said: &OsStr) -> &str {
    said.to_str().expect("Windows' words are text")
}

/// Waits for the end of `window`, which the next one isn't to be taken for.
fn has_gone(window: Hwnd) {
    wait("the end of the window", || (!window.is_window()).then_some(()));
}

/// The question in the only tile of `window`, once it is there.
fn the_question(tiles: &Tiles, window: Hwnd) -> Question {
    wait("the question in the tile", || {
        match tiles.read(window).ok()?.as_slice() {
            [Said::Asks(question)] => Some(question.clone()),
            _ => None,
        }
    })
}

/// How many files are in `folder`.
fn count_in(folder: &Path) -> usize {
    std::fs::read_dir(folder).expect("the folder").count()
}

fn part(id: &str, name: &str) -> Seen {
    Seen {
        id: id.into(),
        name: name.into(),
        is_enabled: true,
    }
}

/// The parts of a tile that asks what to do with names that are taken.
fn about_names() -> Vec<Seen> {
    vec![
        part("eltStartText", "Copying 5 items from "),
        part("eltFirstLocation", "Pictures"),
        part(
            "eltConflictInterruptDescription",
            "The destination has 3 files with the same names",
        ),
        part("IdTileKeepSource", "Replace the files in the destination"),
        part("IdTileKeepDest", "Skip these files"),
        part("IdTileDecideForEach", "Let me decide for each file"),
    ]
}

/// The parts of a tile that says `text` and has the buttons for a file in use.
fn about_a_file(text: &str) -> Vec<Seen> {
    vec![
        part("eltInterruptDescription", text),
        part("eltItemName", "one.txt"),
        part("eltItemProps", "Type: Text Document\nSize: 195 KB"),
        part("eltInterruptDoForAll", "Do this for all current items"),
        part("eltInterruptRetryBtn", "Try Again"),
        part("eltInterruptSkipBtn", "Skip"),
        part("eltInterruptCancelBtn", "Cancel"),
    ]
}

/// What Windows says of a file that `program` has open.
fn in_use_by(program: &str) -> String {
    let text = crate::shell::indirect_string("@shell32.dll,-16812").expect("Windows has the text");
    text.replace('\n', "\r\n").replace("%1", program)
}

#[test]
fn a_tile_is_told_by_what_its_program_calls_it() {
    assert!(is_tile("eltTile1") && is_tile("eltTile12"));
    assert!(!is_tile("eltTile") && !is_tile("eltTileSourceCheckbox") && !is_tile("eltTimeRemaining"));
}

#[test]
fn a_question_about_taken_names_has_three_answers_and_nothing_else() {
    let Said::Asks(question) = said(&about_names()) else {
        panic!("a question")
    };
    assert_eq!(question.title, "Copying 5 items from Pictures");
    assert_eq!(question.text, "The destination has 3 files with the same names");
    assert_eq!(question.answers, [Answer::Replace, Answer::Skip, Answer::Compare]);
    assert!(!question.for_all && question.item.is_empty());

    let changed = |change: fn(&mut Vec<Seen>)| {
        let mut parts = about_names();
        change(&mut parts);
        said(&parts)
    };
    assert_eq!(changed(|parts| parts.push(part("eltSomething", "New"))), Said::Other);
    assert_eq!(changed(|parts| parts.push(part("", "New"))), Said::Other);
    assert_eq!(changed(|parts| drop(parts.pop())), Said::Other);
    assert_eq!(changed(|parts| parts[2].name.clear()), Said::Other);
    assert_eq!(changed(|parts| parts[4].is_enabled = false), Said::Other);
    let both = changed(|parts| parts.push(part("eltInterruptDescription", "And something else")));
    assert_eq!(both, Said::Other);
    // It says nothing.
    assert_ne!(changed(|parts| parts.push(part("", ""))), Said::Other);
}

#[test]
fn a_question_about_something_in_use_is_known_by_its_text() {
    let Said::Asks(question) = said(&about_a_file(&in_use_by("Microsoft Word"))) else {
        panic!("a question")
    };
    let title = crate::shell::indirect_string("@shell32.dll,-16706").expect("Windows has the text");
    assert_eq!(question.title, *title, "the tile has none");
    assert_eq!(question.item, "one.txt");
    assert_eq!(question.answers, [Answer::TryAgain, Answer::Skip, Answer::Cancel]);
    assert!(question.for_all && !question.is_folder);
    // A folder, and nobody knows whose it is.
    let folder = crate::shell::indirect_string("@shell32.dll,-16815").expect("Windows has the text");
    let Said::Asks(question) = said(&about_a_file(&folder)) else {
        panic!("a question")
    };
    assert!(question.is_folder);
    // As for a single item.
    let mut one = about_a_file(&in_use_by("Microsoft Word"));
    one.retain(|part| !["eltInterruptDoForAll", "eltInterruptSkipBtn"].contains(&part.id.as_str()));
    let Said::Asks(question) = said(&one) else {
        panic!("a question")
    };
    assert_eq!(question.answers, [Answer::TryAgain, Answer::Cancel]);
    assert!(!question.for_all);

    // Other questions have the same buttons.
    let another = "Could not find this item\r\n\r\nThis is no longer located in C:\\from.";
    assert_eq!(said(&about_a_file(another)), Said::Other);
    assert_eq!(said(&about_a_file(&in_use_by(""))), Said::Other);
    assert_eq!(said(&about_a_file("")), Said::Other);
    let mut more = about_a_file(&in_use_by("Microsoft Word"));
    more.push(part("eltInterruptElevateBtn", "Continue"));
    assert_eq!(said(&more), Said::Other);
}

#[test]
fn a_window_that_has_gone_has_no_bars_and_says_nothing() {
    let nothing = Hwnd::from_raw(0x7FFF_0000);
    assert!(!is_operation_window(nothing));
    assert_eq!(bars(nothing), []);
    let tiles = Tiles::new().expect("Windows starts reading");
    assert!(tiles.read(nothing).is_err());
    assert!(tiles.press(nothing, 0, Press::Pause).is_err());
    let skip = (Answer::Skip, false);
    assert!(tiles.answer(nothing, nothing, &Question::default(), skip).is_err());
    assert_eq!(titled(nothing), Titled::Progress);
}

#[test]
fn operation_windows_of_a_process_on_a_desktop_that_nobody_sees() {
    std::thread::scope(|threads| {
        for test in [
            "a_slow_copy_is_read_while_hidden_and_paused_and_cancelled",
            "a_question_has_no_bar_and_brings_the_window_back",
            "taken_names_are_answered_in_a_hidden_window",
            "a_file_in_use_is_asked_about_until_it_is_free",
            "the_older_call_asks_the_same",
            "a_question_is_answered_in_the_tile_of_its_operation",
        ] {
            threads.spawn(move || unseen(&format!("operation_window::tests::{test}")));
        }
    });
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
        let [Said::Goes(tile)] = said.as_slice() else {
            panic!("one tile with an operation: {said:?}")
        };
        let what = tile.title.to_str().expect("text");
        // Windows localizes its progress title to this PC's display language.
        assert!(!what.is_empty(), "{what}");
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
        let copies = threads.spawn(|| done(Work::CopyWithOneGone, &folder.0, 30, Duration::from_millis(60)));
        let window = the_window();
        wait("it", || window.is_visible().then_some(()));
        assert_eq!(titled(window), Titled::Progress);
        window.show_soon(Show::Hidden);
        wait("its end on the screen", || (!window.is_visible()).then_some(()));
        wait("the question", || window.is_visible().then_some(()));
        wait("the place of the bar", || (!only_bar(window)?.drawn).then_some(()));
        wait("its title", || (titled(window) == Titled::Other).then_some(()));
        let tiles = Tiles::new().expect("Windows starts reading");
        assert_eq!(tiles.read(window).expect("the window answers"), [Said::Other]);
        // Closing it cancels the rest.
        send_close(window);
        assert!(!copies.join().expect("the copy ends"));
    });
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn taken_names_are_answered_in_a_hidden_window() {
    let tiles = Tiles::new().expect("Windows starts reading");
    for answer in [Answer::Skip, Answer::Replace] {
        let folder = Folder::new(&format!("{answer:?}"));
        std::thread::scope(|threads| {
            let copies = threads.spawn(|| done(Work::CopyWithOneTaken, &folder.0, 5, Duration::from_millis(1)));
            let window = the_window();
            hidden_once_it_asks(window);
            assert_eq!(titled(window), Titled::Question);
            let question = the_question(&tiles, window);
            assert!(words(&question.text).contains("file 004"), "{question:?}");
            assert!(!question.title.is_empty(), "{question:?}");
            assert_eq!(question.answers, [Answer::Replace, Answer::Skip, Answer::Compare]);
            let bar = only_bar(window).expect("its bar");
            assert!(!bar.drawn);

            let give = |bar, question, answer| tiles.answer(window, bar, question, (answer, false));
            let another = Question {
                text: "Something else".into(),
                ..question.clone()
            };
            assert!(!give(bar.window, &another, answer).expect("the window answers"));
            assert!(!give(window, &question, answer).expect("the window answers"));
            assert!(!give(bar.window, &question, Answer::TryAgain).expect("the window answers"));
            assert_eq!(the_question(&tiles, window), question, "nothing was answered");
            assert!(give(bar.window, &question, answer).expect("the window answers"));
            assert!(copies.join().expect("the copy ends"));
            has_gone(window);
        });
        let (_, to) = from_and_to(&folder.0);
        assert_eq!(count_in(&to), 5);
        let size = std::fs::metadata(to.join("file 004.txt")).expect("the file").len();
        assert_eq!(size == 20_000, answer == Answer::Replace, "{size} after {answer:?}");
    }
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_file_in_use_is_asked_about_until_it_is_free() {
    let tiles = Tiles::new().expect("Windows starts reading");
    let folder = Folder::new("in-use");
    std::thread::scope(|threads| {
        let deletes = threads.spawn(|| done(Work::DeleteWithOneInUse, &folder.0, 5, Duration::from_millis(1)));
        let window = the_window();
        hidden_once_it_asks(window);
        assert_eq!(titled(window), Titled::Question);
        let question = the_question(&tiles, window);
        assert_eq!(question.answers, [Answer::TryAgain, Answer::Skip, Answer::Cancel]);
        assert!(question.for_all);
        assert!(words(&question.item).starts_with("file 004"), "{question:?}");
        assert!(words(&question.details).lines().count() > 1, "{question:?}");

        let give = |answer| {
            let bar = only_bar(window).expect("its bar").window;
            tiles
                .answer(window, bar, &question, answer)
                .expect("the window answers")
        };
        assert!(give((Answer::TryAgain, false)));
        // It is still open, so the same is asked again, and shown.
        wait("the bar", || only_bar(window)?.drawn.then_some(()));
        hidden_once_it_asks(window);
        assert_eq!(the_question(&tiles, window), question);
        let_go(&folder.0);
        assert!(give((Answer::TryAgain, true)));
        assert!(deletes.join().expect("the delete ends"));
    });
    assert_eq!(count_in(&from_and_to(&folder.0).0), 0);
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn the_older_call_asks_the_same() {
    let tiles = Tiles::new().expect("Windows starts reading");
    for (work, answer, all) in [
        (Work::CopyWithOneTaken, Answer::Skip, false),
        (Work::DeleteWithOneInUse, Answer::Skip, true),
        (Work::DeleteWithOneInUse, Answer::Cancel, false),
    ] {
        let folder = Folder::new(&format!("older-{work:?}-{answer:?}"));
        std::thread::scope(|threads| {
            let works = threads.spawn(|| done_as_before(work, &folder.0, 5));
            let window = the_window();
            hidden_once_it_asks(window);
            let question = the_question(&tiles, window);
            let bar = only_bar(window).expect("its bar").window;
            let given = tiles.answer(window, bar, &question, (answer, all));
            assert!(given.expect("the window answers"), "{question:?}");
            assert_eq!(works.join().expect("it ends"), work.copies(), "{work:?} {answer:?}");
            has_gone(window);
        });
        if work == Work::DeleteWithOneInUse {
            // The folder couldn't be deleted.
            let_go(&folder.0);
        }
    }
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_question_is_answered_in_the_tile_of_its_operation() {
    let tiles = Tiles::new().expect("Windows starts reading");
    let (asks, goes) = (Folder::new("asks"), Folder::new("goes"));
    std::thread::scope(|threads| {
        // Windows has both in one window, in the order in which they began.
        let slow = threads.spawn(|| done(Work::Copy, &goes.0, 100, Duration::from_millis(60)));
        let window = the_window();
        let first = wait("the first bar", || only_bar(window)).window;
        let asking = threads.spawn(|| done(Work::CopyWithOneTaken, &asks.0, 5, Duration::from_millis(1)));
        let second = wait("the second bar", || {
            let all = bars(window);
            let [one, two] = all.as_slice() else { return None };
            assert_eq!(one.window, first);
            Some(two.window)
        });
        wait("it", || window.is_visible().then_some(()));
        window.show_soon(Show::Hidden);
        let question = wait("the question of the second", || {
            match tiles.read(window).ok()?.as_slice() {
                [Said::Goes(_), Said::Asks(question)] => Some(question.clone()),
                _ => None,
            }
        });
        let give = |bar| tiles.answer(window, bar, &question, (Answer::Skip, false));
        assert!(!give(first).expect("the window answers"));
        assert!(give(second).expect("the window answers"));
        assert!(asking.join().expect("the copy ends"));
        assert!(tiles.press(window, 0, Press::Cancel).expect("the window answers"));
        assert!(!slow.join().expect("the copy ends"));
    });
}
