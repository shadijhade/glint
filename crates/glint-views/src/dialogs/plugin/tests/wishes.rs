//! What a plugin's code asks the person for over its page, and what comes of their answer.

use super::*;
use crate::explorer::FileOp;
use crate::explorer::fake::file;
use crate::platform::pickers::{self, Kind};
use crate::testing::{click, notices, press};
use glint_core::plugins::{Deed, Picks, Reply, Step};
use gpui_kit::Task;
use std::path::PathBuf;

const YES: &str = "plugin-asks-yes";
const NO: &str = "plugin-asks-no";
const STOP: &str = "plugin-stop";

/// What the code hears for something that it asked for: `None` when the person said nothing.
type Heard<T> = Task<Option<T>>;

impl Code {
    /// It asks the person for something, and waits for the answer.
    fn wants<T: Send + 'static>(&self, wish: impl FnOnce(Reply<T>) -> Wish, cx: &mut VisualTestContext) -> Heard<T> {
        let (answer, heard) = Reply::new();
        lock(&self.wishes).push_back(wish(answer));
        self.says(Event::Wish, cx);
        cx.executor().advance_clock(SETTLES);
        cx.foreground_executor().spawn(heard)
    }

    /// It wants `steps` done, whose plan is called "Tidy up".
    fn plans(&self, steps: Vec<Step>, cx: &mut VisualTestContext) -> Heard<Vec<usize>> {
        let title = "Tidy up".to_owned();
        self.wants(|answer| Wish::Plan { title, steps, answer }, cx)
    }
}

/// What the code hears, once the question has gone.
fn heard<T: 'static>(answer: Heard<T>, cx: &mut VisualTestContext) -> Option<T> {
    gone(cx);
    cx.foreground_executor().block_test(answer)
}

/// Waits until a dialog that was closed is off the screen.
fn gone(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    testing::frames(cx);
    cx.run_until_parked();
}

fn is_asked(cx: &mut VisualTestContext) -> bool {
    has_id(cx, "plugin-asks")
}

/// The files `a.txt` to `c.txt` in a folder of a made-up disk.
fn disk(cx: &mut VisualTestContext) -> FakeDisk {
    let disk = FakeDisk::new();
    let files = ["a.txt", "b.txt", "c.txt"].map(|name| file(r"C:\in", name, 1, 1));
    disk.folder(r"C:\in", files.to_vec());
    let source = disk.source();
    cx.update(|_, cx| explorer::init_with(cx, source));
    disk
}

/// All three files go to the recycle bin.
fn recycles() -> Vec<Step> {
    let paths = ["a.txt", "b.txt", "c.txt"].map(|name| Step {
        path: PathBuf::from(r"C:\in").join(name),
        is_folder: false,
        what: Deed::Recycle,
    });
    paths.to_vec()
}

/// All three files get another name.
fn renames() -> Vec<Step> {
    let mut steps = recycles();
    for (step, name) in steps.iter_mut().zip(["1.txt", "2.txt", "3.txt"]) {
        step.what = Deed::Rename(name.into());
    }
    steps
}

#[gpui_kit::test]
fn what_is_ticked_of_a_plan_is_done_and_can_be_taken_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    let disk = disk(&mut visual);
    let answer = code.plans(recycles(), &mut visual);
    let question = testing::by_id(&mut visual, "plugin-asks");
    let words = "“Pages” wants to change 3 items. Untick those that should stay as they are.";
    assert_eq!(
        (question.label(), question.description()),
        (Some("Tidy up"), Some(words))
    );
    assert_eq!(label_of(&mut visual, "plugin-asks-folder").as_deref(), Some(r"C:\in"));
    assert_eq!(label_of(&mut visual, "plugin-rows").as_deref(), Some("3 of 3 ticked"));
    assert_eq!(
        testing::by_id(&mut visual, YES).label(),
        Some("Move to the Recycle Bin")
    );
    click(&mut visual, ("plugin-tick", 1_usize));
    assert_eq!(label_of(&mut visual, "plugin-rows").as_deref(), Some("2 of 3 ticked"));
    click(&mut visual, YES);
    assert_eq!(heard(answer, &mut visual), Some(vec![0, 2]));
    assert!(!is_asked(&mut visual) && is_open(&mut visual));
    let is_there = |name: &str| disk.exists(&format!(r"C:\in\{name}"));
    assert_eq!(["a.txt", "b.txt", "c.txt"].map(is_there), [false, true, false]);
    assert_eq!(notices(&mut visual), 1);
    click(&mut visual, "action-undo");
    gone(&mut visual);
    assert_eq!(["a.txt", "b.txt", "c.txt"].map(is_there), [true; 3]);
}

#[gpui_kit::test]
fn nothing_is_done_of_a_plan_that_the_person_leaves(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    let disk = disk(&mut visual);
    for is_by_key in [false, true] {
        let answer = code.plans(recycles(), &mut visual);
        assert!(is_asked(&mut visual));
        if is_by_key {
            press(&mut visual, "escape");
        } else {
            click(&mut visual, NO);
        }
        assert_eq!(heard(answer, &mut visual), None);
        assert!(
            !is_asked(&mut visual) && is_open(&mut visual),
            "the page is still there"
        );
    }
    assert_eq!((disk.ops().len(), notices(&mut visual)), (0, 0));
}

#[gpui_kit::test]
fn a_plan_with_nothing_ticked_cant_be_agreed_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    disk(&mut visual);
    let _answer = code.plans(recycles(), &mut visual);
    let is_off = |cx: &mut VisualTestContext| testing::by_id(cx, YES).disabled() == Some(true);
    click(&mut visual, "plugin-tick-all");
    assert!(is_off(&mut visual));
    click(&mut visual, ("plugin-tick", 0_usize));
    assert!(!is_off(&mut visual));
}

#[gpui_kit::test]
fn enter_agrees_to_other_names_and_not_to_the_recycle_bin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    let disk = disk(&mut visual);
    let _answer = code.plans(recycles(), &mut visual);
    press(&mut visual, "enter");
    assert!(is_asked(&mut visual));
    press(&mut visual, "escape");
    gone(&mut visual);
    let answer = code.plans(renames(), &mut visual);
    press(&mut visual, "enter");
    assert_eq!(heard(answer, &mut visual), Some(vec![0, 1, 2]));
    assert!(disk.exists(r"C:\in\3.txt"));
}

/// The press that was meant for the page isn't an answer.
#[gpui_kit::test]
fn a_question_that_is_new_isnt_answered(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    disk(&mut visual);
    let (answer, _heard) = Reply::new();
    let (title, steps) = ("Tidy up".to_owned(), renames());
    lock(&code.wishes).push_back(Wish::Plan { title, steps, answer });
    code.says(Event::Wish, &mut visual);
    testing::frames(&mut visual);
    click(&mut visual, YES);
    press(&mut visual, "enter");
    press(&mut visual, "escape");
    assert!(is_asked(&mut visual));
}

#[gpui_kit::test]
fn a_plan_says_how_far_it_is_and_can_be_stopped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    let disk = disk(&mut visual);
    let answer = code.plans(recycles(), &mut visual);
    let goes_on = disk.hold_ops();
    click(&mut visual, YES);
    gone(&mut visual);
    assert_eq!(
        label_of(&mut visual, "plugin-under-way").as_deref(),
        Some("0 of 3 done · 0%")
    );
    click(&mut visual, STOP);
    drop(goes_on);
    assert_eq!(heard(answer, &mut visual), Some(vec![0]), "the one that was begun");
    assert!(!has_id(&mut visual, "plugin-under-way"));
    assert_eq!(disk.ops().len(), 1);
}

#[gpui_kit::test]
fn what_went_wrong_with_a_plan_is_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    let disk = disk(&mut visual);
    let answer = code.plans(recycles(), &mut visual);
    disk.fail_next("It is open in Word");
    click(&mut visual, YES);
    assert_eq!(heard(answer, &mut visual), Some(Vec::new()));
    assert_eq!(notices(&mut visual), 1, "there is nothing to take back");
}

/// A command that shows no page: its name comes up first, or nobody would know who asks.
#[gpui_kit::test]
fn a_command_without_a_page_asks_over_one_that_says_whose_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = chosen(cx);
    disk(&mut visual);
    let answer = code.plans(recycles(), &mut visual);
    assert!(is_asked(&mut visual) && is_open(&mut visual));
    assert_eq!(label_of(&mut visual, "plugin-page").as_deref(), Some("Show"));
    click(&mut visual, YES);
    assert_eq!(heard(answer, &mut visual), Some(vec![0, 1, 2]));
    code.says(Event::Over(Ok(())), &mut visual);
    gone(&mut visual);
    assert!(!has_dialog(&mut visual));
}

#[gpui_kit::test]
fn a_question_goes_with_the_code_that_asked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    disk(&mut visual);
    let answer = code.plans(recycles(), &mut visual);
    code.says(Event::Over(Err(Stopped::Ended)), &mut visual);
    assert_eq!(heard(answer, &mut visual), None);
    assert!(!is_asked(&mut visual) && is_open(&mut visual));
}

#[gpui_kit::test]
fn one_thing_is_asked_after_another(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    let servers = ["https://a.example", "https://b.example"].map(|address| {
        let address = address.to_owned();
        code.wants(|answer| Wish::Server { address, answer }, &mut visual)
    });
    let [first, second] = servers;
    assert_eq!(
        label_of(&mut visual, "plugin-address").as_deref(),
        Some("https://a.example")
    );
    click(&mut visual, YES);
    assert_eq!(heard(first, &mut visual), Some(true));
    assert_eq!(
        label_of(&mut visual, "plugin-address").as_deref(),
        Some("https://b.example")
    );
    visual.executor().advance_clock(SETTLES);
    click(&mut visual, NO);
    assert_eq!(heard(second, &mut visual), None);
    assert!(!is_asked(&mut visual));
}

#[gpui_kit::test]
fn a_server_that_others_can_listen_to_is_said_to_be_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    for (address, is_readable) in [("http://nas:5000", true), ("https://nas:5001", false)] {
        let address = address.to_owned();
        let _answer = code.wants(|answer| Wish::Server { address, answer }, &mut visual);
        assert_eq!(has_id(&mut visual, "plugin-readable"), is_readable);
        click(&mut visual, NO);
        gone(&mut visual);
    }
}

/// The address can tell the server what the plugin knows, so all of it is seen.
#[gpui_kit::test]
fn a_web_page_is_opened_once_the_person_has_seen_its_address(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    let address = format!("https://example.com/?with={}", "much%20more".repeat(40));
    let shown = address.clone();
    let answer = code.wants(|answer| Wish::Visit { address, answer }, &mut visual);
    assert_eq!(label_of(&mut visual, "plugin-address"), Some(shown));
    click(&mut visual, YES);
    assert_eq!(heard(answer, &mut visual), Some(true));
    assert_eq!(visual.opened_url(), None, "the code's side says when");
}

#[gpui_kit::test]
fn a_folder_or_a_file_is_picked_in_windows_own_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    pickers::fake::answer_with(vec![
        Ok(vec![r"C:\Photos".to_owned()]),
        Ok(vec![r"C:\logo.png".to_owned()]),
        Ok(Vec::new()),
    ]);
    let folder = |answer| Wish::Pick {
        what: Picks::Folder,
        title: Some("Where your photos are".into()),
        answer,
    };
    let picked = code.wants(folder, &mut visual);
    assert_eq!(heard(picked, &mut visual), Some(Some(r"C:\Photos".into())));
    let picture = |answer| Wish::Pick {
        what: Picks::File(vec!["png".into(), "jpg".into()]),
        title: None,
        answer,
    };
    let picked = code.wants(picture, &mut visual);
    assert_eq!(heard(picked, &mut visual), Some(Some(r"C:\logo.png".into())));
    let any = |answer| Wish::Pick {
        what: Picks::File(Vec::new()),
        title: None,
        answer,
    };
    let picked = code.wants(any, &mut visual);
    assert_eq!(heard(picked, &mut visual), Some(None), "they didn't want to");
    let asked = pickers::fake::asked();
    let kinds: Vec<&Kind> = asked.iter().map(|request| &request.kind).collect();
    assert_eq!(
        kinds,
        [
            &Kind::Folders { multiple: false },
            &Kind::OpenFiles { multiple: false },
            &Kind::OpenFiles { multiple: false }
        ]
    );
    let titles: Vec<Option<&str>> = asked.iter().map(|request| request.options.title.as_deref()).collect();
    let file = Some("Pick a file for “Pages”");
    assert_eq!(titles, [Some("Where your photos are"), file, file]);
    let types: Vec<Vec<String>> = asked
        .iter()
        .map(|request| request.options.filters.iter().map(pickers::Filter::spec).collect())
        .collect();
    assert_eq!(types, [vec![], vec!["*.png;*.jpg".to_owned()], vec![]]);
}

/// What Glint does for a plugin is seen in the operations it does, whatever kinds they are.
#[gpui_kit::test]
fn a_plan_of_two_kinds_is_done_in_its_order(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, r#"["Some words"]"#);
    let disk = disk(&mut visual);
    let mut steps = recycles();
    steps[1].what = Deed::Rename("d.txt".into());
    steps.pop();
    let answer = code.plans(steps, &mut visual);
    assert_eq!(testing::by_id(&mut visual, YES).label(), Some("Make these changes"));
    click(&mut visual, YES);
    assert_eq!(heard(answer, &mut visual), Some(vec![0, 1]));
    let ops = disk.ops();
    assert!(matches!(
        ops.as_slice(),
        [FileOp::Delete { .. }, FileOp::Rename { name, .. }] if name == "d.txt"
    ));
}
