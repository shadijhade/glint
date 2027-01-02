//! Another program's slow copies, on a desktop that nobody sees, and what becomes of Windows' window for them. The other
//! program, and the Glint that is stopped, are this one, started again.

use super::*;
use crate::host::Event;
use crate::shell::progress::Asked;
use glint_win::delete_question::{About, Answer as OfDelete};
use glint_win::desktop::unseen;
use glint_win::file_dialog::testing::wait;
use glint_win::message::{AppMessage, Procedure, Window, send_close};
use glint_win::operation_window::testing::{
    Work, ask_for_another, done, done_as_before, from_and_to, is_titled, keep_a_window, let_go, window_where,
};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;

/// The variable that says what the other program is to do, and the one that says in which folder.
const WORK: &str = "GLINT_TEST_WORK";
const FOLDER: &str = "GLINT_TEST_FOLDER";

/// A process of this program that runs `test`. It is stopped when this is dropped.
struct Other(Child);

impl Other {
    fn runs(test: &str, work: &str, folder: &Folder) -> Self {
        let child = Command::new(std::env::current_exe().expect("the tests' own program"))
            .args(["--exact", "--ignored", &format!("operation_window::tests::{test}")])
            .env(WORK, work)
            .env(FOLDER, &folder.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        Self(child.expect("the program starts again"))
    }

    /// Windows' window for what it does, once it is there.
    fn window(&self) -> Hwnd {
        wait("the window of the other program", || {
            window_where(|window| window.process_id() == self.0.id() && is_operation_window(window))
        })
    }
}

impl Drop for Other {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The folder of a test, deleted when this is dropped.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("glint-others-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("a folder of the test's");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What the Glint that this process is was told last.
#[derive(Default)]
struct Told {
    operations: Vec<Operation>,
    questions: Vec<Question>,
}

fn told() -> MutexGuard<'static, Told> {
    static TOLD: OnceLock<Mutex<Told>> = OnceLock::new();
    let told = TOLD.get_or_init(Mutex::default);
    told.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What asks the questions about operations in the place of Glint's window, if there is such a window.
static ASKS_IN: AtomicIsize = AtomicIsize::new(0);

/// A window that is seen, though there is nothing in it, and that the questions are asked in for as long as this is kept. It
/// has a thread of its own, as Glint's has.
struct Ours(Option<JoinHandle<()>>, Arc<AtomicU8>);

/// What the thread of [`Ours`] does.
const WORKS: u8 = 0;
const HANGS: u8 = 1;
const ENDS: u8 = 2;

impl Procedure for Ours {
    fn handle(_: Hwnd, _: AppMessage, _: usize, _: isize) -> Option<isize> {
        None
    }
}

impl Ours {
    fn new() -> Self {
        let does = Arc::new(AtomicU8::new(WORKS));
        let told = Arc::clone(&does);
        let thread = std::thread::spawn(move || {
            let window = Window::hidden::<Self>("GlintTestOperations", "").expect("a window");
            window.handle().show(Show::Behind);
            assert!(window.handle().is_visible());
            ASKS_IN.store(window.handle().raw(), Ordering::Relaxed);
            loop {
                match told.load(Ordering::Relaxed) {
                    WORKS => message::wait(SOON).expect("it waits"),
                    HANGS => std::thread::sleep(SOON),
                    _ => break,
                }
            }
            ASKS_IN.store(0, Ordering::Relaxed);
        });
        wait("Glint's window", || {
            (ASKS_IN.load(Ordering::Relaxed) != 0).then_some(())
        });
        Self(Some(thread), does)
    }

    fn hangs(&self) {
        self.1.store(HANGS, Ordering::Relaxed);
    }
}

impl Drop for Ours {
    fn drop(&mut self) {
        self.1.store(ENDS, Ordering::Relaxed);
        let _ = self.0.take().map(JoinHandle::join);
    }
}

/// What `operation` asks through Glint.
fn question_of(operation: &Operation) -> Option<&Asked> {
    match &operation.what {
        What::Theirs(theirs) => theirs.question.as_ref(),
        What::Own(_) => None,
    }
}

/// Has this process be the Glint that shows other programs' operations, and asks before their deletes.
fn be_glint() -> AppHandle {
    let hear = |event| match event {
        Event::Operations(operations) => {
            let asked: Vec<u64> = operations
                .iter()
                .filter_map(question_of)
                .map(|asked| asked.id)
                .collect();
            told().operations = operations;
            let ours = Hwnd::from_raw(ASKS_IN.load(Ordering::Relaxed));
            if ours.is_visible() {
                for question in asked {
                    is_asked_in(question, ours);
                }
            }
        }
        Event::DeleteQuestions(questions) => told().questions = questions,
        _ => {}
    };
    let app = AppHandle::new(hear, |_| (), |_| ());
    progress::show_in(&app, false);
    set_on(&app, true);
    app
}

/// The operation that Glint is told of, once it is at `stage`.
fn one_at(stage: Stage) -> Operation {
    wait(&format!("an operation that is {stage:?}"), || {
        let all = &told().operations;
        assert!(all.len() < 2, "{all:?}");
        all.first().filter(|one| one.stage == stage).cloned()
    })
}

/// The operation that Glint is told of, once it is. On a busy PC it can ask something by then.
fn one_there() -> Operation {
    wait("an operation", || told().operations.first().cloned())
}

fn is_over() {
    wait("the end of the operation", || {
        told().operations.is_empty().then_some(())
    });
}

/// Another program that copies, and Windows' window for that, which wasn't on the screen before Glint showed the copy. Glint
/// can be late when the PC is busy, so there are a few tries.
fn one_never_seen() -> (Folder, Other, Hwnd) {
    for attempt in 0..5 {
        let folder = Folder::new(&format!("copy-{attempt}"));
        let program = Other::runs("the_other_program", "copy", &folder);
        let window = program.window();
        noticed(window);
        let (is_seen, _) = was_seen(window, || one_at(Stage::Going));
        if !is_seen {
            return (folder, program, window);
        }
        drop(program);
        is_over();
    }
    panic!("Windows' window was on the screen each time");
}

/// The operation that Glint is told of and what it is to ask about it, once that is another question than `last`.
fn asked_after(last: u64) -> (u64, Asked) {
    wait("a question for Glint", || {
        let all = &told().operations;
        let one = all.first().filter(|one| one.stage == Stage::Asking)?;
        let asked = question_of(one).filter(|asked| asked.id != last)?;
        Some((one.id, asked.clone()))
    })
}

/// Waits until Glint is told that Windows' window asks about the operation `id` itself.
fn windows_asks(id: u64) {
    wait("a question that isn't Glint's", || {
        let one = one_at(Stage::Asking);
        assert_eq!(one.id, id);
        question_of(&one).is_none().then_some(())
    });
}

/// Does `what` and says whether `window` was on the screen meanwhile.
fn was_seen<T>(window: Hwnd, what: impl FnOnce() -> T) -> (bool, T) {
    let is_over = AtomicBool::new(false);
    std::thread::scope(|threads| {
        let watch = threads.spawn(|| {
            let mut seen = false;
            while !is_over.load(Ordering::Relaxed) {
                seen |= !is_unseen(window);
                std::thread::sleep(Duration::from_millis(1));
            }
            seen
        });
        let done = what();
        is_over.store(true, Ordering::Relaxed);
        (watch.join().expect("it ends"), done)
    })
}

/// Whether nobody sees `window`. On a busy PC it can still be about to be hidden.
fn is_unseen(window: Hwnd) -> bool {
    !window.is_visible() || window.is_faded()
}

/// Whether Windows' window is on the screen as its program made it, for someone to answer what is asked in it.
fn is_seen_as_it_was(window: Hwnd) -> bool {
    window.is_on_taskbar() && !window.is_faded() && window.mark(MARK).is_none()
}

/// The question that Glint is told of.
fn the_question() -> Question {
    wait("the question", || told().questions.first().cloned())
}

/// Another program that does `work`, which begins with the question before a delete, and Windows' dialog box for that.
fn one_that_asks(work: &str, folder: &Folder) -> (Other, Hwnd) {
    let program = Other::runs("the_other_program", work, folder);
    let window = wait("Windows' question", || {
        window_where(|window| window.process_id() == program.0.id() && delete_question::about(window).is_some())
    });
    (program, window)
}

/// The folders in `folder` for a delete and for a copy beside it.
fn beside(folder: &std::path::Path) -> (PathBuf, PathBuf) {
    (folder.join("deleted"), folder.join("copied"))
}

/// What stands for Glint's window, which no test here has.
fn no_window() -> Hwnd {
    Hwnd::from_raw(0x7FFF_0000)
}

/// Whether the dialog box `window` is as Windows made it.
fn is_given_back(window: Hwnd) -> bool {
    window.is_visible() && !window.is_faded() && window.mark(MARK).is_none()
}

/// The files that the other program has left where they were.
fn left_in(folder: &Folder) -> usize {
    let files = std::fs::read_dir(from_and_to(&folder.0).0);
    files.expect("the folder").count()
}

/// Nobody can answer in Glint's window about an operation that is about to stop.
#[test]
fn what_is_asked_of_a_cancelled_operation_can_be_answered() {
    let asks = |text: &str| of_windows::Question {
        text: text.into(),
        ..Default::default()
    };
    let mut one = Shown::new(no_window(), Tile::default());
    one.is_asked(asks("one"));
    (one.wish, one.stops) = (Some(Wish::Cancel), true);
    one.is_answered(Answer::Cancel);
    one.is_asked(asks("one"));
    assert!(one.open.is_none() && one.stops, "Windows takes a moment");
    one.is_asked(asks("another"));
    assert!(one.open.is_some() && one.stops, "it is still to be cancelled");
    one.wish = None;
    one.is_answered(Answer::Cancel);
    one.is_asked(asks("one more"));
    assert!(one.open.is_some() && !one.stops);
}

#[test]
fn an_answer_that_comes_too_late_cancels_nothing() {
    let bar = Bar {
        window: no_window(),
        drawn: false,
        paused: false,
        done: (0, 1000),
    };
    let mut follower = Follower::new(no_window());
    let tiles = Tiles::new().expect("Windows starts reading");
    follower.known = Some(Known {
        program: None,
        called: String::new(),
        tiles,
    });
    follower.shown.push(Shown::new(bar.window, Tile::default()));
    let id = follower.shown[0].id;
    let mut is_told = |answer: Wish| {
        watching().wishes.push((id, answer));
        assert_eq!(follower.obey(&[bar]), None);
        let one = &mut follower.shown[0];
        assert!(one.wish.is_none() && !one.stops);
        one.is_asked(of_windows::Question::default());
        one.open.as_ref().expect("a question").asked.id
    };
    let question = is_told(Wish::Answer(0, Answer::Cancel, false));
    assert_eq!(is_told(Wish::Answer(question - 1, Answer::Cancel, false)), question);
}

#[test]
fn other_programs_operations_on_a_desktop_that_nobody_sees() {
    std::thread::scope(|threads| {
        for test in [
            "a_copy_is_shown_held_and_cancelled_and_its_window_never_seen",
            "taken_names_are_asked_about_by_glint_and_windows_window_never_seen",
            "a_file_in_use_is_asked_about_each_time_it_is_tried_again",
            "a_question_at_the_very_start_is_asked_by_glint",
            "a_window_with_the_title_of_the_operation_before_is_left_alone",
            "a_copy_that_asks_is_cancelled",
            "the_files_are_compared_in_windows_window",
            "a_window_with_another_question_is_seen_until_it_has_its_answer",
            "windows_window_asks_when_glints_does_not_come_or_goes_or_hangs",
            "a_window_is_given_back_when_glint_is_stopped",
            "a_window_that_asks_is_given_back_when_glint_is_stopped",
            "a_question_is_asked_in_the_place_of_windows_and_answered_there",
            "a_question_is_windows_again_when_nothing_takes_its_place",
            "a_question_is_given_back_when_glint_is_stopped",
            "nothing_empty_comes_over_a_question_that_stays_open",
            "a_copy_goes_on_beside_an_open_question",
            "a_question_in_another_process_of_the_program_is_waited_for",
        ] {
            threads.spawn(move || unseen(&format!("operation_window::tests::{test}")));
        }
    });
}

/// What the other program does.
#[test]
#[ignore = "another test starts it as another program"]
fn the_other_program() {
    let (Ok(work), Some(folder)) = (std::env::var(WORK), std::env::var_os(FOLDER)) else {
        return;
    };
    if work == "delete and names" {
        // As from two windows of File Explorer, which has one window for what goes on in both.
        let (deleted, copied) = beside(folder.as_ref());
        std::thread::scope(|threads| {
            threads.spawn(|| done(Work::Delete, &deleted, 1, Duration::ZERO));
            // Until it asks.
            std::thread::sleep(Duration::from_millis(500));
            threads.spawn(|| done(Work::CopyWithOneTaken, &copied, 60, Duration::from_millis(60)));
        });
        return;
    }
    let slow = Some(Duration::from_millis(60));
    let at_once = Some(Duration::ZERO);
    // How long it waits before each file, and nothing for the call that programs had before.
    let (work, files, each) = match work.as_str() {
        "copy" => (Work::Copy, 200, slow),
        "names" => (Work::CopyWithOneTaken, 30, slow),
        "names at once" => (Work::CopyWithOneTaken, 3, at_once),
        // Long enough for Glint to show it before it asks what only Windows' window can.
        "gone" => (Work::CopyWithOneGone, 60, slow),
        "in use" => (Work::DeleteWithOneInUse, 30, slow),
        "delete" => (Work::Delete, 1, slow),
        "delete many" => (Work::Delete, 60, slow),
        "names, as before" => (Work::CopyWithOneTaken, 3, None),
        "in use, as before" => (Work::DeleteWithOneInUse, 3, None),
        "keeps its window" => keep_a_window(folder.as_ref()),
        "asks for another" => ask_for_another(),
        other => panic!("{other} is nothing it can do"),
    };
    let _ = match each {
        Some(each) => done(work, folder.as_ref(), files, each),
        None => done_as_before(work, folder.as_ref(), files),
    };
}

/// What a Glint does that is stopped in the middle.
#[test]
#[ignore = "another test starts it as another program"]
fn the_other_glint() {
    let _app = be_glint();
    let _ours = Ours::new();
    while std::env::var_os(FOLDER).is_some() {
        if let Some(window) = window_where(|window| is_operation_window(window) || is_dialog_box(window)) {
            noticed(window);
        }
        for question in &told().questions {
            stands_in(question.window, no_window());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// What the guard does ([`guard::start`]).
#[test]
#[ignore = "Glint starts it as another program"]
fn the_guard() {
    guard::watch_over(std::io::stdin().lock());
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_copy_is_shown_held_and_cancelled_and_its_window_never_seen() {
    let app = be_glint();
    let (_folder, _program, window) = one_never_seen();
    let one = one_at(Stage::Going);
    assert!(!window.is_visible());
    assert_eq!(window.mark(MARK), Some(std::process::id() as usize));
    let What::Theirs(theirs) = &one.what else {
        panic!("another program's: {one:?}")
    };
    assert_eq!(theirs.program, std::env::current_exe().ok());
    assert_ne!(theirs.called, "");
    let title = &theirs.title;
    assert!(is_titled(title, &["from here", "to there"]), "{title}");
    assert_eq!(one.progress.points.1, 1000);

    // Someone switches it off and on again.
    set_on(&app, false);
    wait("Windows' window", || window.is_on_taskbar().then_some(()));
    is_over();
    assert_eq!(window.mark(MARK), None);
    wait("the thread's end", || watching().in_hand.is_empty().then_some(()));
    set_on(&app, true);
    wait("its end on the screen", || (!window.is_visible()).then_some(()));

    let one = one_at(Stage::Going);
    let further = wait("some more of it", || {
        let now = one_at(Stage::Going).progress.points.0;
        (now > one.progress.points.0).then_some(now)
    });
    progress::pause(one.id, true);
    let paused = one_at(Stage::Paused);
    assert!(paused.progress.points.0 >= further);
    // Nobody sees how it gives the keyboard away. Which window has that can't be told on this desktop.
    let (is_seen, ()) = was_seen(window, || {
        hide_again(window);
        // Glint has looked at it by then.
        std::thread::sleep(Duration::from_millis(300));
    });
    assert!(!is_seen && !window.is_visible());
    assert_eq!(one_at(Stage::Paused).id, one.id);
    progress::pause(one.id, false);
    assert_eq!(one_at(Stage::Going).id, one.id);
    progress::cancel(one.id);
    is_over();
    // It has ended, which is nothing to say.
    progress::cancel(one.id);
    assert_eq!(watching().wishes, [] as [(u64, Wish); 0]);
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn taken_names_are_asked_about_by_glint_and_windows_window_never_seen() {
    let _app = be_glint();
    let _ours = Ours::new();
    for answer in [Answer::Skip, Answer::Replace] {
        let folder = Folder::new(&format!("{answer:?}"));
        let program = Other::runs("the_other_program", "names", &folder);
        let window = program.window();
        noticed(window);
        let one = one_there();
        let (is_seen, asked) = was_seen(window, || {
            let (id, asked) = asked_after(0);
            assert_eq!(id, one.id);
            // It is still there however long it takes to answer.
            std::thread::sleep(Duration::from_millis(1500));
            assert_eq!(asked_after(0), (id, asked.clone()));
            progress::answer(id, asked.id, answer, false);
            is_over();
            asked
        });
        assert!(!is_seen, "Windows' window was on the screen");
        assert!(asked.text.contains("file 029"), "{asked:?}");
        assert_eq!(asked.answers, [Answer::Replace, Answer::Skip, Answer::Compare]);
        let (_, to) = from_and_to(&folder.0);
        let size = std::fs::metadata(to.join("file 029.txt")).expect("the file").len();
        assert_eq!(size == 20_000, answer == Answer::Replace, "{size} after {answer:?}");
        // It has had its answer, which is nothing to say.
        progress::answer(one.id, asked.id, answer, false);
        assert_eq!(watching().wishes, [] as [(u64, Wish); 0]);
    }
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_file_in_use_is_asked_about_each_time_it_is_tried_again() {
    let _app = be_glint();
    let _ours = Ours::new();
    let folder = Folder::new("in-use");
    let program = Other::runs("the_other_program", "in use", &folder);
    let window = program.window();
    noticed(window);
    one_there();
    let (is_seen, ()) = was_seen(window, || {
        let (id, first) = asked_after(0);
        assert!(first.item.starts_with("file 029"), "{first:?}");
        assert!(first.for_all && first.details.len() > 1, "{first:?}");
        assert_eq!(first.answers, [Answer::TryAgain, Answer::Skip, Answer::Cancel]);
        progress::answer(id, first.id, Answer::TryAgain, false);
        let (_, second) = asked_after(first.id);
        assert_eq!((second.text, second.item), (first.text, first.item));
        let_go(&folder.0);
        progress::answer(id, second.id, Answer::TryAgain, true);
        is_over();
    });
    assert!(!is_seen, "Windows' window was on the screen");
    assert_eq!(left_in(&folder), 0);
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_question_at_the_very_start_is_asked_by_glint() {
    let _app = be_glint();
    let _ours = Ours::new();
    for (work, answer) in [
        ("names at once", Answer::Skip),
        ("names, as before", Answer::Replace),
        ("in use, as before", Answer::Cancel),
    ] {
        let folder = Folder::new(&work.replace([' ', ','], "-"));
        let mut program = Other::runs("the_other_program", work, &folder);
        let window = program.window();
        noticed(window);
        let (id, asked) = asked_after(0);
        assert_ne!(asked.text, "");
        // Glint can be too late for it not to be seen at all, but not for long.
        wait("Windows' window to be unseen", || (!window.is_visible()).then_some(()));
        progress::answer(id, asked.id, answer, false);
        is_over();
        let _ = program.0.wait();
    }
}

/// File Explorer keeps its window, and with it the title of what it asked last.
#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_window_with_the_title_of_the_operation_before_is_left_alone() {
    let _app = be_glint();
    let folder = Folder::new("kept");
    let program = Other::runs("the_other_program", "keeps its window", &folder);
    let window = program.window();
    assert_eq!(titled(window), Titled::Question);
    noticed(window);
    // Glint has looked at it by then.
    std::thread::sleep(Duration::from_millis(1000));
    std::fs::create_dir(from_and_to(&folder.0).0).expect("a folder of the test's");
    wait("the next operation", || (!bars(window).is_empty()).then_some(()));
    let (is_seen, ()) = was_seen(window, || std::thread::sleep(Duration::from_millis(1000)));
    assert!(!is_seen, "Windows' window was on the screen");
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_copy_that_asks_is_cancelled() {
    let _app = be_glint();
    let _ours = Ours::new();
    for work in ["names", "in use"] {
        let folder = Folder::new(&format!("cancelled-{}", work.replace(' ', "-")));
        let mut program = Other::runs("the_other_program", work, &folder);
        noticed(program.window());
        let (id, _) = asked_after(0);
        progress::cancel(id);
        is_over();
        let _ = program.0.wait();
        let (from, to) = from_and_to(&folder.0);
        let last = if work == "names" { to } else { from }.join("file 029.txt");
        let size = std::fs::metadata(last).expect("the file").len();
        assert_eq!(size == 20_000, work == "in use", "it is as it was: {size}");
    }
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn the_files_are_compared_in_windows_window() {
    let _app = be_glint();
    let _ours = Ours::new();
    let folder = Folder::new("compared");
    let program = Other::runs("the_other_program", "names", &folder);
    let window = program.window();
    noticed(window);
    let (id, asked) = asked_after(0);
    progress::answer(id, asked.id, Answer::Compare, false);
    wait("Windows' window", || is_seen_as_it_was(window).then_some(()));
    let files = wait("the files beside each other", || {
        window_where(|one| one.owner() == Some(window) && one.is_visible())
    });
    windows_asks(id);
    // It is Windows' to ask until it has its answer.
    std::thread::sleep(Duration::from_millis(1000));
    assert!(is_seen_as_it_was(window) && files.is_visible());
    send_close(files);
    wait("the end of that", || (!files.is_window()).then_some(()));
    assert!(is_seen_as_it_was(window));
    let tiles = Tiles::new().expect("Windows starts reading");
    let bar = bars(window)[0].window;
    let said = tiles.read(window).expect("the window answers");
    let [Said::Asks(question)] = said.as_slice() else {
        panic!("the question: {said:?}")
    };
    assert!(
        tiles
            .answer(window, bar, question, (Answer::Skip, false))
            .expect("it answers")
    );
    is_over();
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_window_with_another_question_is_seen_until_it_has_its_answer() {
    let folder = Folder::new("another");
    let app = be_glint();
    let _ours = Ours::new();
    let program = Other::runs("the_other_program", "gone", &folder);
    let window = program.window();
    // It came before Glint could hear of it.
    listening();
    let one = one_at(Stage::Going);
    assert!(!window.is_visible());
    windows_asks(one.id);
    wait("Windows' question", || is_seen_as_it_was(window).then_some(()));

    // A program that has just been given the window back can leave it hidden with its question.
    set_on(&app, false);
    wait("the thread's end", || watching().in_hand.is_empty().then_some(()));
    window.show_soon(Show::Hidden);
    wait("its end on the screen", || (!window.is_visible()).then_some(()));
    see_to(&[window]);
    assert!(is_seen_as_it_was(window), "the question again");
    window.show_soon(Show::Hidden);
    wait("its end on the screen", || (!window.is_visible()).then_some(()));
    set_on(&app, true);
    wait("the question again", || is_seen_as_it_was(window).then_some(()));
    // Closed, it cancels what is left.
    send_close(window);
    wait("the end of the window", || (!window.is_window()).then_some(()));
    is_over();
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn windows_window_asks_when_glints_does_not_come_or_goes_or_hangs() {
    let _app = be_glint();
    for what in ["never comes", "goes", "hangs"] {
        let folder = Folder::new(&what.replace(' ', "-"));
        let program = Other::runs("the_other_program", "names", &folder);
        let window = program.window();
        noticed(window);
        let mut ours = (what != "never comes").then(Ours::new);
        let (id, _) = asked_after(0);
        if let Some(ours) = &ours {
            std::thread::sleep(Duration::from_millis(1000));
            assert!(is_unseen(window), "Glint's window asks");
            if what == "hangs" {
                ours.hangs();
            }
        }
        if what == "goes" {
            ours = None;
        }
        wait("Windows' question", || is_seen_as_it_was(window).then_some(()));
        drop(ours);
        windows_asks(id);
        send_close(window);
        is_over();
    }
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_window_is_given_back_when_glint_is_stopped() {
    let folder = Folder::new("stopped");
    let program = Other::runs("the_other_program", "copy", &folder);
    let window = program.window();
    let glint = Other::runs("the_other_glint", "", &folder);
    let of_glint = Some(glint.0.id() as usize);
    let is_shown_instead = || {
        let all = bars(window);
        !window.is_visible() && !all.is_empty() && all.iter().all(|bar| bar.drawn)
    };
    wait("Glint in its place", || is_shown_instead().then_some(()));
    assert_eq!(window.mark(MARK), of_glint);
    drop(glint);
    wait("Windows' window again", || window.is_on_taskbar().then_some(()));
    assert_eq!(window.mark(MARK), None);
    assert!(!bars(window).is_empty(), "it went on meanwhile");
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_window_that_asks_is_given_back_when_glint_is_stopped() {
    // The question is open for as long as each of these, or about to come.
    for after in [1000, 0] {
        let folder = Folder::new(&format!("asks-stopped-{after}"));
        let program = Other::runs("the_other_program", "names", &folder);
        let window = program.window();
        let glint = Other::runs("the_other_glint", "", &folder);
        let of_glint = Some(glint.0.id() as usize);
        wait("the hold on the window", || {
            (window.mark(MARK) == of_glint).then_some(())
        });
        wait("the question", || (titled(window) == Titled::Question).then_some(()));
        std::thread::sleep(Duration::from_millis(after));
        assert!(after == 0 || is_unseen(window), "Glint asks");
        drop(glint);
        wait("Windows' question", || is_seen_as_it_was(window).then_some(()));
        std::thread::sleep(Duration::from_millis(500));
        assert!(is_seen_as_it_was(window) && titled(window) == Titled::Question);
    }
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_question_is_asked_in_the_place_of_windows_and_answered_there() {
    let folder = Folder::new("question");
    let _app = be_glint();
    let (mut program, window) = one_that_asks("delete", &folder);
    noticed(window);
    let asked = the_question();
    assert_eq!((asked.window, asked.about), (window, About::File));
    assert!(asked.item.starts_with("file 000"), "{asked:?}");
    assert!(
        asked.details.len() > 1 && !asked.details.contains(&String::new()),
        "{asked:?}"
    );
    stands_in(window, no_window());
    // It isn't seen however long it takes to answer.
    std::thread::sleep(Duration::from_millis(1000));
    assert!(window.is_visible() && window.is_faded());
    assert_eq!(window.mark(MARK), Some(std::process::id() as usize));
    assert_eq!(the_question().keyboard_on, Some(OfDelete::Yes));

    answer(window, OfDelete::No);
    wait("the end of the question", || told().questions.is_empty().then_some(()));
    let _ = program.0.wait();
    assert_eq!(left_in(&folder), 1);
    // It has been answered, which is nothing to say.
    answer(window, OfDelete::Yes);

    let (mut program, window) = one_that_asks("delete", &folder);
    noticed(window);
    stands_in(the_question().window, no_window());
    answer(window, OfDelete::Yes);
    let _ = program.0.wait();
    assert_eq!(left_in(&folder), 0);
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_question_is_windows_again_when_nothing_takes_its_place() {
    let folder = Folder::new("late");
    let _app = be_glint();
    let (_program, window) = one_that_asks("delete", &folder);
    noticed(window);
    assert_eq!(the_question().window, window);
    wait("Windows' question", || told().questions.is_empty().then_some(()));
    wait("it on the screen", || is_given_back(window).then_some(()));
    assert_eq!(
        delete_question::keyboard_on(window),
        Some(OfDelete::Yes),
        "it kept the keyboard"
    );
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_question_is_given_back_when_glint_is_stopped() {
    let folder = Folder::new("question-stopped");
    let (program, window) = one_that_asks("delete", &folder);
    // Only a program that took more than a second to ask has shown its window for the progress. Nothing is in that until the
    // question has its answer, so Glint holds it only to hide it.
    let of_progress = program.window();
    let was_seen = of_progress.is_visible();
    let glint = Other::runs("the_other_glint", "", &folder);
    let of_glint = Some(glint.0.id() as usize);
    wait("its end on the screen", || window.is_faded().then_some(()));
    std::thread::sleep(Duration::from_millis(1000));
    assert!(window.is_faded(), "a window is in its place");
    assert_eq!(window.mark(MARK), of_glint);
    wait("what becomes of the other window", || {
        (of_progress.mark(MARK) == of_glint.filter(|_| was_seen)).then_some(())
    });
    drop(glint);
    wait("Windows' question again", || is_given_back(window).then_some(()));
    wait("the end of the hold", || of_progress.mark(MARK).is_none().then_some(()));
    std::thread::sleep(Duration::from_millis(200));
    wait("the other window as it was", || {
        (of_progress.is_visible() == was_seen).then_some(())
    });
    assert!(!of_progress.is_faded());
}

/// File Explorer brings its window for the progress to the front before it shows it, so Glint stays with that from the start.
#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn nothing_empty_comes_over_a_question_that_stays_open() {
    let folder = Folder::new("open");
    let _app = be_glint();
    let (mut program, window) = one_that_asks("delete many", &folder);
    let of_progress = program.window();
    noticed(of_progress);
    noticed(window);
    stands_in(the_question().window, no_window());
    // A program that took more than a second to ask has shown it.
    wait("its end on the screen", || is_unseen(of_progress).then_some(()));
    let (is_seen, ()) = was_seen(of_progress, || {
        std::thread::sleep(DRAWN_AFTER + Duration::from_secs(1));
    });
    assert!(!is_seen, "nothing is in it");
    assert!(told().operations.is_empty(), "nothing is deleted yet");
    assert_eq!(the_question().window, window);

    answer(window, OfDelete::Yes);
    let operation = one_there();
    assert!(is_unseen(of_progress), "{operation:?}");
    let _ = program.0.wait();
    assert_eq!(left_in(&folder), 0);
    is_over();
}

/// Windows has a bar for the delete above that of the copy, and nothing else of it.
#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_copy_goes_on_beside_an_open_question() {
    let folder = Folder::new("beside");
    let (deleted, copied) = beside(&folder.0);
    let _app = be_glint();
    let _ours = Ours::new();
    let (mut program, window) = one_that_asks("delete and names", &folder);
    let of_progress = program.window();
    noticed(of_progress);
    noticed(window);
    stands_in(the_question().window, no_window());

    let id = one_at(Stage::Going).id;
    assert!(is_unseen(of_progress));
    ask(id, Wish::Pause);
    assert_eq!(one_at(Stage::Paused).id, id);
    ask(id, Wish::GoOn);
    let (asks, asked) = asked_after(0);
    assert_eq!(asks, id);
    assert!(is_unseen(of_progress));
    ask(id, Wish::Answer(asked.id, Answer::Skip, false));
    is_over();
    let (_, to) = from_and_to(&copied);
    let taken = std::fs::read_to_string(to.join("file 059.txt")).expect("the file that was there");
    assert_eq!(taken, "another", "it was left out");
    assert_eq!(the_question().window, window, "it is still open");
    assert!(is_unseen(of_progress));

    answer(window, OfDelete::No);
    let _ = program.0.wait();
    let left = std::fs::read_dir(from_and_to(&deleted).0).expect("the folder").count();
    assert_eq!(left, 1);
}

/// File Explorer can have its folders, and so its questions, in another process than its window for the progress.
#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_question_in_another_process_of_the_program_is_waited_for() {
    let folder = Folder::new("another");
    let _app = be_glint();
    let asks = Other::runs("the_other_program", "asks for another", &folder);
    wait("the question", || {
        window_where(|window| window.process_id() == asks.0.id() && delete_question::is_question_box(window))
    });
    let shows = Other::runs("the_other_program", "keeps its window", &folder);
    let window = shows.window();
    noticed(window);
    // Glint has looked at it by then.
    std::thread::sleep(Duration::from_millis(1000));
    std::fs::create_dir(from_and_to(&folder.0).0).expect("a folder of the test's");
    wait("the operation", || (!bars(window).is_empty()).then_some(()));
    let (is_seen, ()) = was_seen(window, || {
        std::thread::sleep(DRAWN_AFTER + Duration::from_secs(1));
    });
    assert!(!is_seen, "nothing is in it");

    // Once it is answered, a window that says nothing for that long can have another question in it.
    drop(asks);
    wait("Windows' window", || is_seen_as_it_was(window).then_some(()));
}
