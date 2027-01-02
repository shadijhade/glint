//! Tests of the window of the copies, moves and deletes: its words, and what is in it, in a headless window that no real
//! operation tells of.

use super::window::room_for;
use super::*;
use crate::state;
use crate::testing::{self, by_id, click, click_label, has, has_id, role_of};
use glint_core::shell::progress::{Asked, Theirs};
use glint_model::store::FontSize;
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
        asks_in: None,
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
            question: None,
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

/// What a browser does, while Windows asks this about it.
fn asking(id: u64, asked: Asked) -> Operation {
    let mut operation = another_programs(id);
    operation.stage = Stage::Asking;
    if let What::Theirs(theirs) = &mut operation.what {
        theirs.question = Some(asked);
    }
    operation
}

/// What Windows asks when names are taken.
fn about_names(id: u64) -> Asked {
    Asked {
        id,
        text: "The destination has 3 files with the same names".into(),
        item: String::new(),
        details: Vec::new(),
        is_folder: false,
        answers: vec![Answer::Replace, Answer::Skip, Answer::Compare],
        for_all: false,
    }
}

/// What Windows asks when a program has a file open.
fn about_a_file(id: u64) -> Asked {
    let text = "The action can't be completed because the file is open in Microsoft Word";
    Asked {
        id,
        text: format!("{text}\r\n\r\nClose the file and try again."),
        item: "budget.docx".into(),
        details: vec![
            "Type: Microsoft Word Document".into(),
            "Size: 195 KB".into(),
            "Date modified: 12/30/2026 3:53 PM".into(),
        ],
        is_folder: false,
        answers: vec![Answer::TryAgain, Answer::Skip, Answer::Cancel],
        for_all: true,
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
fn what_windows_asks_is_asked_in_the_card_and_answered_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, sent) = open(cx);
    let answer = |question, answer| Command::Answer {
        id: 7,
        question,
        answer,
        for_all: false,
    };
    tell(&mut visual, &view, &[asking(7, about_names(1))]);
    assert_eq!(role_of(&mut visual, &about_names(1).text), Some(Role::Alert));
    assert!(
        !has_id(&mut visual, ("operation-for-all", 7_usize)),
        "Windows has none for these"
    );
    let title = "Copying 60 items from Pictures to Backup";
    let said = format!("Google Chrome: {title}. Waiting for your answer · 43%");
    assert_eq!(role_of(&mut visual, &said), Some(Role::ListItem));
    for label in ["Replace", "Skip", "Compare"] {
        assert_eq!(role_of(&mut visual, label), Some(Role::Button), "{label}");
    }
    click_label(&mut visual, "Pause");
    assert!(sent.borrow().is_empty(), "it stands still");
    click_label(&mut visual, "Skip");
    // Windows takes a moment to take it.
    click_label(&mut visual, "Replace");
    click_label(&mut visual, "Skip");
    assert_eq!(sent.take(), [answer(1, Answer::Skip)]);
    // It is there until the operation goes on or asks the next, so that nothing jumps.
    let answered = Operation {
        stage: Stage::Going,
        ..asking(7, about_names(1))
    };
    tell(&mut visual, &view, &[answered]);
    click_label(&mut visual, "Replace");
    assert!(sent.borrow().is_empty(), "it has its answer");

    // The same is asked once more.
    tell(&mut visual, &view, &[asking(7, about_names(2))]);
    click_label(&mut visual, "Compare");
    assert_eq!(sent.take(), [answer(2, Answer::Compare)]);

    // Windows' window asks from here on.
    let there = Operation {
        stage: Stage::Asking,
        ..another_programs(7)
    };
    tell(&mut visual, &view, &[there]);
    assert!(!has(&mut visual, "Replace"));
    click_label(&mut visual, "Cancel");
    assert!(sent.borrow().is_empty(), "it is cancelled there");
}

#[gpui_kit::test]
fn an_answer_is_for_all_once_the_box_beside_it_has_its_tick(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, sent) = open(cx);
    let answer = |question, answer, for_all| Command::Answer {
        id: 7,
        question,
        answer,
        for_all,
    };
    tell(&mut visual, &view, &[asking(7, about_a_file(1))]);
    let said = format!("{}\nbudget.docx", about_a_file(1).text);
    assert_eq!(role_of(&mut visual, &said), Some(Role::Alert));
    let all = "Do this for all";
    assert_eq!(role_of(&mut visual, all), Some(Role::CheckBox));
    click_label(&mut visual, all);
    // What else goes on in the meantime changes nothing about it.
    tell(&mut visual, &view, &[asking(7, about_a_file(1)), copying(8)]);
    click(&mut visual, ("operation-try-again", 7_usize));
    assert_eq!(sent.take(), [answer(1, Answer::TryAgain, true)]);
    // Another question is another choice.
    tell(&mut visual, &view, &[asking(7, about_a_file(2)), copying(8)]);
    click(&mut visual, ("operation-answer-cancel", 7_usize));
    assert_eq!(sent.take(), [answer(2, Answer::Cancel, false)]);

    // One that is asked about can be cancelled as any other, too.
    tell(&mut visual, &view, &[asking(7, about_names(3))]);
    click(&mut visual, ("operation-cancel", 7_usize));
    assert_eq!(sent.take(), [Command::Cancel(7)]);
}

/// Core tells of a question at the very start once, and of nothing more until it has an answer.
#[gpui_kit::test]
fn what_is_in_a_new_window_is_told_to_who_places_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    let heard = Rc::new(RefCell::new(0));
    let counts = heard.clone();
    let _view = cx.update(|cx| {
        let asks = [asking(7, about_names(1))];
        let view = cx.new(|cx| {
            let mut view = Operations::new(|_| (), cx);
            view.take(&asks, cx);
            view
        });
        cx.observe(&view, move |_, _| *counts.borrow_mut() += 1).detach();
        view.update(cx, |view, cx| view.apply(&asks, cx));
        view
    });
    assert_eq!(heard.take(), 1);
}

#[gpui_kit::test]
fn the_keyboard_is_a_tab_away_from_the_answers(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, sent) = open(cx);
    let turn_to = |visual: &mut VisualTestContext, question| {
        visual.update(|window, cx| view.update(cx, |view, cx| view.turns_to(question, window, cx)));
    };
    tell(&mut visual, &view, &[asking(7, about_names(1))]);
    turn_to(&mut visual, 1);
    assert!(testing::heard(&mut visual).starts_with(&about_names(1).text));
    testing::press(&mut visual, "enter");
    testing::press(&mut visual, "space");
    assert!(sent.borrow().is_empty(), "nobody has chosen an answer");
    for answer in ["Replace", "Skip"] {
        testing::press(&mut visual, "tab");
        assert!(testing::heard(&mut visual).starts_with(answer), "{answer}");
    }
    // Another one doesn't take the keyboard from where someone has put it.
    tell(
        &mut visual,
        &view,
        &[asking(7, about_names(1)), asking(8, about_names(2))],
    );
    turn_to(&mut visual, 2);
    testing::press(&mut visual, "enter");
    let skipped = Command::Answer {
        id: 7,
        question: 1,
        answer: Answer::Skip,
        for_all: false,
    };
    assert_eq!(sent.take(), [skipped]);
}

#[gpui_kit::test]
fn the_window_has_room_for_all_that_is_asked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _) = open(cx);
    let folder = Asked {
        item: format!("{}.docx", "a_name_without_a_space_".repeat(5)),
        is_folder: true,
        ..about_a_file(3)
    };
    // Bug (#223): the window had the same size at every text size, and a larger text was cut off.
    for text in [FontSize::ExtraLarge, FontSize::Medium] {
        let (wide, rem) = visual.update(|_, cx| {
            state::update(cx, |settings| settings.font_size = text);
            (room_for(0., cx).0, f32::from(theme::rem_size(cx)))
        });
        visual.simulate_resize(size(px(wide), px(1100.)));
        let mut room = |operations: &[Operation], last| {
            tell(&mut visual, &view, operations);
            let end = f32::from(by_id(&mut visual, (last, 7_usize)).bounds().bottom());
            view.read_with(&visual, |view, cx| room_for(view.height(), cx)).1 - end
        };
        // Under the box there is as much room as there is above the title.
        for asked in [about_names(1), about_a_file(2), folder.clone()] {
            let room = room(&[copying(1), asking(7, asked)], "operation-question");
            assert!((room - rem * 0.625).abs() < 1., "{text:?}: {room}");
        }
        let plain = room(&[copying(1), another_programs(7)], "operation");
        assert!(plain.abs() < 1., "{text:?}: {plain}");
    }
    // What is asked again has the same room before it is drawn.
    tell(&mut visual, &view, &[asking(7, about_a_file(5))]);
    let drawn = view.read_with(&visual, |view, _| view.height());
    let again = visual.update(|_, cx| {
        view.update(cx, |view, cx| {
            view.take(&[asking(7, about_a_file(6))], cx);
            view.height()
        })
    });
    assert!(drawn > TITLE + CARD && (again - drawn).abs() < f32::EPSILON);

    // With more than there is room for, nobody has to scroll to a question.
    let mut many: Vec<Operation> = (8..18).map(copying).collect();
    many.push(asking(7, about_names(4)));
    tell(&mut visual, &view, &many);
    let question = by_id(&mut visual, ("operation-question", 7_usize)).bounds();
    let height = view.read_with(&visual, |view, _| view.height()) * 4.;
    assert!(f32::from(question.bottom()) < height, "{question:?} in {height}");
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
fn its_first_row_moves_the_window_but_for_the_two_buttons(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _) = open(cx);
    tell(&mut visual, &view, &[copying(1)]);
    testing::assert_frame_buttons(
        &mut visual,
        "operations-title",
        "operations-minimize",
        "operations-close",
    );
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
