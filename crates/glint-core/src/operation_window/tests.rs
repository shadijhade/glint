//! Another program's slow copies, on a desktop that nobody sees, and what becomes of Windows' window for them. The other
//! program, and the Glint that is stopped, are this one, started again.

use super::*;
use crate::host::Event;
use glint_win::delete_question::{About, Answer};
use glint_win::desktop::unseen;
use glint_win::file_dialog::testing::wait;
use glint_win::message::send_close;
use glint_win::operation_window::testing::{Work, done, from_and_to, window_where};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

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

/// Has this process be the Glint that shows other programs' operations, and asks before their deletes.
fn be_glint() -> AppHandle {
    let hear = |event| match event {
        Event::Operations(operations) => told().operations = operations,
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
        let is_shown = AtomicBool::new(false);
        let was_seen = std::thread::scope(|threads| {
            let watch = threads.spawn(|| {
                let mut seen = false;
                while !is_shown.load(Ordering::Relaxed) {
                    seen |= window.is_on_taskbar();
                    std::thread::sleep(Duration::from_millis(1));
                }
                seen
            });
            one_at(Stage::Going);
            is_shown.store(true, Ordering::Relaxed);
            watch.join().expect("it ends")
        });
        if !was_seen {
            return (folder, program, window);
        }
        drop(program);
        is_over();
    }
    panic!("Windows' window was on the screen each time");
}

/// The question that Glint is told of.
fn the_question() -> Question {
    wait("the question", || told().questions.first().cloned())
}

/// Another program that asks before it deletes a file, and Windows' dialog box for that.
fn one_that_asks(folder: &Folder) -> (Other, Hwnd) {
    let program = Other::runs("the_other_program", "delete", folder);
    let window = wait("Windows' question", || {
        window_where(|window| window.process_id() == program.0.id() && delete_question::about(window).is_some())
    });
    (program, window)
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

#[test]
fn other_programs_operations_on_a_desktop_that_nobody_sees() {
    std::thread::scope(|threads| {
        for test in [
            "a_copy_is_shown_held_and_cancelled_and_its_window_never_seen",
            "a_window_that_asks_is_seen_until_it_has_its_answer",
            "a_window_is_given_back_when_glint_is_stopped",
            "a_question_is_asked_in_the_place_of_windows_and_answered_there",
            "a_question_is_windows_again_when_nothing_takes_its_place",
            "a_question_is_given_back_when_glint_is_stopped",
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
    let (work, files) = match work.as_str() {
        "copy" => (Work::Copy, 200),
        "ask" => (Work::CopyWithOneTaken, 30),
        "delete" => (Work::Delete, 1),
        other => panic!("{other} is nothing it can do"),
    };
    let _ = done(work, folder.as_ref(), files, Duration::from_millis(60));
}

/// What a Glint does that is stopped in the middle.
#[test]
#[ignore = "another test starts it as another program"]
fn the_other_glint() {
    let _app = be_glint();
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
    assert!(title.contains("from here") && title.contains("to there"), "{title}");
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
fn a_window_that_asks_is_seen_until_it_has_its_answer() {
    let folder = Folder::new("ask");
    let app = be_glint();
    let program = Other::runs("the_other_program", "ask", &folder);
    let window = program.window();
    // It came before Glint could hear of it.
    listening();
    let one = one_at(Stage::Going);
    assert!(!window.is_visible());
    assert_eq!(one_at(Stage::Asking).id, one.id);
    assert!(window.is_on_taskbar(), "Windows asks in its own window");
    assert_eq!(window.mark(MARK), None);

    // A program that has just been given the window back can leave it hidden with its question.
    set_on(&app, false);
    wait("the thread's end", || watching().in_hand.is_empty().then_some(()));
    window.show_soon(Show::Hidden);
    wait("its end on the screen", || (!window.is_visible()).then_some(()));
    set_on(&app, true);
    wait("the question again", || window.is_on_taskbar().then_some(()));
    // Closed, it cancels what is left.
    send_close(window);
    wait("the end of the window", || (!window.is_window()).then_some(()));
    is_over();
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
fn a_question_is_asked_in_the_place_of_windows_and_answered_there() {
    let folder = Folder::new("question");
    let _app = be_glint();
    let (mut program, window) = one_that_asks(&folder);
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
    assert_eq!(the_question().keyboard_on, Some(Answer::Yes));

    answer(window, Answer::No);
    wait("the end of the question", || told().questions.is_empty().then_some(()));
    let _ = program.0.wait();
    assert_eq!(left_in(&folder), 1);
    // It has been answered, which is nothing to say.
    answer(window, Answer::Yes);

    let (mut program, window) = one_that_asks(&folder);
    noticed(window);
    stands_in(the_question().window, no_window());
    answer(window, Answer::Yes);
    let _ = program.0.wait();
    assert_eq!(left_in(&folder), 0);
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_question_is_windows_again_when_nothing_takes_its_place() {
    let folder = Folder::new("late");
    let _app = be_glint();
    let (_program, window) = one_that_asks(&folder);
    noticed(window);
    assert_eq!(the_question().window, window);
    wait("Windows' question", || told().questions.is_empty().then_some(()));
    wait("it on the screen", || is_given_back(window).then_some(()));
    assert_eq!(
        delete_question::keyboard_on(window),
        Some(Answer::Yes),
        "it kept the keyboard"
    );
}

#[test]
#[ignore = "a test above runs it in a process on a desktop that nobody sees"]
fn a_question_is_given_back_when_glint_is_stopped() {
    let folder = Folder::new("question-stopped");
    let (program, window) = one_that_asks(&folder);
    // Only a program that took more than a second to ask has shown its window for the progress.
    let of_progress = program.window();
    let was_seen = of_progress.is_visible();
    let glint = Other::runs("the_other_glint", "", &folder);
    let of_glint = Some(glint.0.id() as usize);
    wait("its end on the screen", || window.is_faded().then_some(()));
    wait("the hold on the other window", || {
        (of_progress.mark(MARK) == of_glint).then_some(())
    });
    std::thread::sleep(Duration::from_millis(1000));
    assert!(window.is_faded(), "a window is in its place");
    assert_eq!(window.mark(MARK), of_glint);
    drop(glint);
    wait("Windows' question again", || is_given_back(window).then_some(()));
    wait("the end of the hold", || of_progress.mark(MARK).is_none().then_some(()));
    std::thread::sleep(Duration::from_millis(200));
    wait("the other window as it was", || {
        (of_progress.is_visible() == was_seen).then_some(())
    });
    assert!(!of_progress.is_faded());
}
