//! Tests of the window of the copies, moves and deletes: its words, and what is in it, in a headless window that no real
//! operation tells of.

use super::*;
use crate::testing::{self, click_label, has, role_of};
use glint_core::shell::progress::Theirs;
use glint_win::window::Hwnd;
use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

const MB: u64 = 1024 * 1024;

fn own(doing: Doing, count: usize) -> Own {
    Own {
        doing,
        count,
        name: Some("trip.jpg".into()),
        dest: matches!(doing, Doing::Copying | Doing::Moving).then(|| r"D:\Backup".into()),
    }
}

/// What a browser does, as Windows' window for it says.
fn another_programs(id: u64) -> Operation {
    Operation {
        id,
        what: What::Theirs(Theirs {
            program: None,
            called: "Google Chrome".into(),
            title: "Copying 60 items from Pictures to Backup".into(),
            time: "Time remaining: About 5 seconds".into(),
            items: "Items remaining: 51 (9.72 MB)".into(),
            window: Hwnd::from_raw(0x1234),
        }),
        stage: Stage::Going,
        progress: Progress {
            points: (430, 1000),
            ..Progress::default()
        },
        current: Some("IMG_2041.jpg".into()),
        speed: 0.0,
        left: None,
    }
}

fn copying(id: u64) -> Operation {
    Operation {
        id,
        what: What::Own(own(Doing::Copying, 3)),
        stage: Stage::Going,
        progress: Progress {
            points: (40, 100),
            bytes: (400 * MB, 1000 * MB),
            items: (1_204, 5_012),
        },
        current: Some("IMG_2041.jpg".into()),
        speed: 98.0 * 1024.0 * 1024.0,
        left: Some(Duration::from_secs(8)),
    }
}

#[test]
fn an_operation_is_called_by_what_is_done_to_what() {
    let _guard = testing::lock();
    let said = |doing, count, dest: Option<&str>| {
        let what = What::Own(Own {
            dest: dest.map(str::to_owned),
            ..own(doing, count)
        });
        words::title(&Operation { what, ..copying(1) }).to_string()
    };
    let backup = Some(r"D:\Backup");
    assert_eq!(said(Doing::Copying, 1, backup), "Copying “trip.jpg” to “Backup”");
    assert_eq!(said(Doing::Copying, 3, backup), "Copying 3 items to “Backup”");
    assert_eq!(said(Doing::Moving, 3, Some(r"E:\")), "Moving 3 items to “E:”");
    // Undo puts them back where each was.
    assert_eq!(said(Doing::Moving, 3, None), "Moving 3 items…");
    assert_eq!(said(Doing::Copying, 3, None), "Copying 3 items…");
    assert_eq!(said(Doing::Deleting, 1, None), "Deleting “trip.jpg”…");
    assert_eq!(said(Doing::Recycling, 3, None), "Deleting 3 items…");
    assert_eq!(said(Doing::Restoring, 1, None), "Restoring “trip.jpg”…");
    // One of the Recycle Bin's, whose name there says nothing.
    let what = What::Own(Own {
        name: None,
        ..own(Doing::Deleting, 1)
    });
    assert_eq!(words::title(&Operation { what, ..copying(1) }), "Deleting 1 item…");
}

#[test]
fn the_status_says_how_far_it_is_and_what_it_waits_for() {
    let _guard = testing::lock();
    let at = |stage| words::status(&Operation { stage, ..copying(1) });
    let far = "1,204 of 5,012 items · 400 MB of 1,000 MB";
    assert_eq!(at(Stage::Going), format!("{far} · 98 MB/s · 8 s left"));
    assert_eq!(at(Stage::Paused), format!("Paused · {far}"));
    assert_eq!(at(Stage::Asking), format!("Waiting for your answer · {far}"));
    assert_eq!(at(Stage::Stopping), format!("Stopping… · {far}"));
    // Nothing is done yet, and there can be more than was counted so far.
    assert_eq!(at(Stage::Counting), "Counting the items… · 5,012 items · 1,000 MB");
    let begins = Operation {
        stage: Stage::Counting,
        progress: Progress::default(),
        ..copying(1)
    };
    assert_eq!(words::status(&begins), "Counting the items…");
    // Empty folders have no bytes, and what is deleted no speed.
    let folders = Operation {
        progress: Progress {
            bytes: (0, 0),
            ..copying(1).progress
        },
        speed: 0.0,
        left: None,
        ..copying(1)
    };
    assert_eq!(words::status(&folders), "1,204 of 5,012 items");
}

#[test]
fn the_window_is_called_by_its_operation_and_how_much_is_done() {
    let _guard = testing::lock();
    assert_eq!(words::window_title(&[copying(1)]), "Copying 3 items to “Backup”: 40%");
    let what = What::Own(own(Doing::Deleting, 1));
    let deleting = Operation { what, ..copying(1) };
    assert_eq!(words::window_title(&[deleting]), "Deleting “trip.jpg”: 40%");
    let mut done = copying(2);
    done.progress.points = (100, 100);
    assert_eq!(words::window_title(&[copying(1), done.clone()]), "Glint: 70%");
    // As long as one is counted, nobody knows.
    done.stage = Stage::Counting;
    assert_eq!(words::window_title(&[copying(1), done]), "Glint");
}

#[test]
fn what_another_program_does_is_said_in_windows_words() {
    let _guard = testing::lock();
    let theirs = another_programs(1);
    assert_eq!(words::title(&theirs), "Copying 60 items from Pictures to Backup");
    assert_eq!(words::status(&theirs), "43% · Time remaining: About 5 seconds");
    assert_eq!(
        words::at(&theirs).as_deref(),
        Some("IMG_2041.jpg · Items remaining: 51 (9.72 MB)")
    );
    let at = |stage| {
        words::status(&Operation {
            stage,
            ..another_programs(1)
        })
    };
    assert_eq!(at(Stage::Paused), "Paused · 43%");
    assert_eq!(at(Stage::Asking), "Waiting for your answer · 43%");
    assert_eq!(at(Stage::Stopping), "Stopping… · 43%");
    // Windows' window says no more than this until someone asks it for more details.
    let Operation {
        what: What::Theirs(mut said),
        ..
    } = another_programs(1)
    else {
        unreachable!()
    };
    (said.time, said.items) = (String::new(), String::new());
    let plain = Operation {
        what: What::Theirs(said),
        current: None,
        ..another_programs(1)
    };
    assert_eq!(words::status(&plain), "43%");
    assert_eq!(words::at(&plain), None);
    assert_eq!(words::at(&copying(1)).as_deref(), Some("IMG_2041.jpg"));

    assert_eq!(
        words::window_title(&[another_programs(1)]),
        "Copying 60 items from Pictures to Backup: 43%"
    );
    // Half of 40% and 43%, however many points Glint's own has.
    let mut own = copying(1);
    own.progress.points = (4_000_000, 10_000_000);
    assert_eq!(words::window_title(&[own, another_programs(2)]), "Glint: 42%");
}

/// The commands that were sent.
type Sent = Rc<RefCell<Vec<Command>>>;

fn open(cx: &mut TestAppContext) -> (VisualTestContext, Entity<Operations>, Sent) {
    cx.update(testing::init);
    let sent = Sent::default();
    let to = sent.clone();
    let (visual, view) = testing::open_window(cx, move |_, cx| {
        cx.new(|cx| Operations::new(move |command| to.borrow_mut().push(command), cx))
    });
    (visual, view, sent)
}

fn tell(visual: &mut VisualTestContext, view: &Entity<Operations>, operations: &[Operation]) {
    visual.update(|_, cx| view.update(cx, |view, cx| view.apply(operations, cx)));
    visual.run_until_parked();
}

#[gpui_kit::test]
fn a_card_has_its_operations_words_its_bar_and_buttons_that_tell_core(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, sent) = open(cx);
    tell(&mut visual, &view, &[copying(7)]);
    let title = "Copying 3 items to “Backup”";
    let status = "1,204 of 5,012 items · 400 MB of 1,000 MB · 98 MB/s · 8 s left";
    assert_eq!(
        role_of(&mut visual, &format!("{title}. {status}")),
        Some(Role::ListItem)
    );
    let bar = format!("{title}: 40%");
    assert_eq!(role_of(&mut visual, &bar), Some(Role::ProgressIndicator));

    click_label(&mut visual, "Pause");
    let paused = Operation {
        stage: Stage::Paused,
        ..copying(7)
    };
    tell(&mut visual, &view, &[paused]);
    assert!(!has(&mut visual, "Pause"));
    click_label(&mut visual, "Resume");
    click_label(&mut visual, "Cancel");
    let all = [Command::Pause(7), Command::Resume(7), Command::Cancel(7)];
    assert_eq!(*sent.borrow(), all);

    // Neither does anything while Windows' question is open, nor once it stops.
    for stage in [Stage::Asking, Stage::Stopping] {
        let waits = Operation { stage, ..copying(7) };
        tell(&mut visual, &view, &[waits]);
        click_label(&mut visual, "Pause");
        click_label(&mut visual, "Cancel");
        assert_eq!(sent.borrow().len(), 3, "{stage:?}");
    }
}

#[gpui_kit::test]
fn the_card_of_another_program_names_it_and_its_buttons_tell_core(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, sent) = open(cx);
    tell(&mut visual, &view, &[another_programs(7)]);
    let title = "Copying 60 items from Pictures to Backup";
    let said = format!("Google Chrome: {title}. 43% · Time remaining: About 5 seconds");
    assert_eq!(role_of(&mut visual, &said), Some(Role::ListItem));
    assert_eq!(
        role_of(&mut visual, &format!("{title}: 43%")),
        Some(Role::ProgressIndicator)
    );
    click_label(&mut visual, "Pause");
    click_label(&mut visual, "Cancel");
    assert_eq!(*sent.borrow(), [Command::Pause(7), Command::Cancel(7)]);
    // Over, it says nothing of what is left.
    tell(&mut visual, &view, &[]);
    assert!(has(&mut visual, &format!("Google Chrome: {title}. 100%")));
}

#[gpui_kit::test]
fn the_last_one_is_shown_full_for_a_moment_and_one_that_was_stopped_as_it_was(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, sent) = open(cx);
    let slide = |visual: &mut VisualTestContext, id| view.read_with(visual, |view, _| view.slides[&id].to);
    tell(&mut visual, &view, &[copying(1), copying(2)]);
    // The other one goes on.
    tell(&mut visual, &view, &[copying(2)]);
    assert!(!view.read_with(&visual, |view, _| view.slides.contains_key(&1)));
    tell(&mut visual, &view, &[]);
    assert!((slide(&mut visual, 2) - 1.0).abs() < f32::EPSILON);
    let done = "Copying 3 items to “Backup”. 5,012 of 5,012 items · 1,000 MB of 1,000 MB";
    assert!(has(&mut visual, done));
    click_label(&mut visual, "Cancel");
    assert!(sent.borrow().is_empty(), "there is nothing left to cancel");
    let stops = Operation {
        stage: Stage::Stopping,
        ..copying(3)
    };
    tell(&mut visual, &view, &[stops]);
    tell(&mut visual, &view, &[]);
    assert!((slide(&mut visual, 3) - 0.4).abs() < f32::EPSILON);
}

#[gpui_kit::test]
fn closing_the_window_cancels_the_one_in_it_and_asks_about_several(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, sent) = open(cx);
    let close = |visual: &mut VisualTestContext| {
        let closes = visual.update(|window, cx| view.update(cx, |view, cx| view.closes(window, cx)));
        visual.run_until_parked();
        closes
    };
    let height = |visual: &mut VisualTestContext| view.read_with(visual, |view, _| view.height());

    tell(&mut visual, &view, &[copying(1)]);
    assert!(!close(&mut visual), "it goes once the copy has stopped");
    assert_eq!(sent.take(), [Command::Cancel(1)]);

    tell(&mut visual, &view, &[copying(1), copying(2)]);
    let before = height(&mut visual);
    assert!(!close(&mut visual));
    assert!(has(&mut visual, "Cancel all of them?"));
    assert!(height(&mut visual) > before, "the question has room of its own");
    click_label(&mut visual, "Keep going");
    assert!(!has(&mut visual, "Cancel all of them?"));
    assert!(!close(&mut visual));
    visual.simulate_keystrokes("escape");
    assert!(!has(&mut visual, "Cancel all of them?"));
    assert!(sent.borrow().is_empty());

    assert!(!close(&mut visual));
    click_label(&mut visual, "Cancel all");
    assert_eq!(sent.take(), [Command::Cancel(1), Command::Cancel(2)]);
    assert!(!has(&mut visual, "Cancel all of them?"));

    // Once there is one left, the question has none to be about.
    assert!(!close(&mut visual));
    tell(&mut visual, &view, &[copying(2)]);
    assert!(!has(&mut visual, "Cancel all of them?"));
    tell(&mut visual, &view, &[]);
    assert!(close(&mut visual), "nothing goes on in it");
    assert!(sent.borrow().is_empty());
}

#[gpui_kit::test]
fn the_window_grows_with_its_operations_up_to_a_height(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _) = open(cx);
    let mut height = |count: u64| {
        let operations: Vec<Operation> = (1..=count).map(copying).collect();
        tell(&mut visual, &view, &operations);
        view.read_with(&visual, |view, _| view.height())
    };
    let one = height(1);
    assert!((one - (TITLE + CARD)).abs() < f32::EPSILON);
    assert!((height(3) - one - 2. * CARD).abs() < f32::EPSILON);
    assert!((height(9) - height(5)).abs() < f32::EPSILON, "the rest is scrolled to");
}
