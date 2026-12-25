//! The page that a plugin's code shows: when it comes up and goes, and what a press on it does.

use super::*;
use crate::components::file_grid::thumbnail::{self, NoThumbs, Want};
use crate::dialogs::{Question as Kind, confirm};
use crate::explorer::fake::file;
use crate::plugins::fake::Asked;
use crate::testing::{by_id, click, frames, notices, press, role_of};
use glint_model::location::Location;
use gpui_kit::base::ScrollbarMode;
use gpui_kit::component::Theme;
use gpui_kit::{EntityId, Role};
use std::rc::Rc;

/// A note, and buttons at the page's end.
const TWO_BUTTONS: &str = r#"{"title": "Two buttons", "blocks": [
    {"note": "Nothing yet"},
    {"buttons": [{"label": "Later", "closes": true}, {"label": "Go on", "press": "go", "kind": "main"}]}
]}"#;

const GO_ON: &str = "plugin-button-1-1";
const LATER: &str = "plugin-button-1-0";
const TROUBLE: &str = "plugin-note-trouble";
const STOP: &str = "plugin-stop";

#[gpui_kit::test]
fn a_page_comes_up_once_there_is_something_on_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = chosen(cx);
    assert!(!is_open(&mut visual));
    code.shows(TWO_BUTTONS, &mut visual);
    let page = by_id(&mut visual, "plugin-page");
    assert_eq!((page.label(), page.description()), (Some("Two buttons"), Some("Pages")));
    assert_eq!(role_of(&mut visual, "Nothing yet"), Some(Role::Status));
    code.says(Event::Done, &mut visual);
    press(&mut visual, "escape");
    assert!(is_open(&mut visual), "it has only just come up");
    visual.executor().advance_clock(SETTLES);
    press(&mut visual, "escape");
    assert!(!is_open(&mut visual) && code.is_over());
}

#[gpui_kit::test]
fn a_page_without_a_title_is_called_as_the_command_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    // The "…" says in the menu that there is a page to come.
    for title in ["Show", "Show…"] {
        visual.update(|window, cx| run("pages".into(), "Show".into(), title.into(), Arc::new([]), window, cx));
        visual.run_until_parked();
        fake.code().shows_first(r#"["Some words"]"#, &mut visual);
        assert_eq!(label_of(&mut visual, "plugin-page").as_deref(), Some("Show"));
        press(&mut visual, "escape");
    }
}

/// They can go by a setting on its page.
#[gpui_kit::test]
fn a_page_has_the_thumbnails_of_its_plugin_drawn_anew(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    let manifest = r#"{"name": "Pages", "main": "main.js", "commands": [{"label": "Show", "call": "show"}],
        "thumbnails": [{"call": "look", "types": ["stl"]}]}"#;
    fake.has("pages", manifest);
    let thumbnails = visual.update(|_, cx| thumbnail::init_with(cx, Rc::new(NoThumbs)));
    choose_of(&mut visual, "pages", "Show");
    let wants = Want::for_entry(&file(r"C:\x", "boat.stl", 1, 1), 96., 1.);
    thumbnails.update(&mut visual, |thumbnails, cx| {
        thumbnails.show(EntityId::from(1u64), "tab1", wants.into_iter().collect(), cx);
    });
    visual.run_until_parked();
    let is_asked = || matches!(fake.next_list(), Some(Asked::Thumbnail(..)));
    assert!(is_asked() && !is_asked());
    fake.code().says(Event::Renew, &mut visual);
    assert!(is_asked());
}

/// As in Glint's own dialogs, whatever order the plugin has them in.
#[gpui_kit::test]
fn the_main_button_at_the_end_of_a_page_is_the_last(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let main_first = r#"[
        {"buttons": [{"label": "Now", "press": "now", "kind": "main"}, {"label": "Not now", "press": "not"}]},
        "Some words",
        {"buttons": [
            {"label": "Go on", "press": "go", "kind": "main"},
            {"label": "Forget it", "press": "forget", "kind": "danger"},
            {"label": "Keep it", "press": "keep"}
        ]}
    ]"#;
    let (mut visual, code) = page(cx, main_first);
    let mut left = |id: &'static str| by_id(&mut visual, id).bounds().left();
    assert!(
        left("plugin-button-0-0") < left("plugin-button-0-1"),
        "within a page they stay"
    );
    let [go, forget, keep] = ["plugin-button-2-0", "plugin-button-2-1", "plugin-button-2-2"].map(left);
    assert!(keep < forget && forget < go, "{keep:?} {forget:?} {go:?}");
    click(&mut visual, "plugin-button-2-2");
    assert_eq!(code.pressed(), ["keep"]);
}

/// Where the buttons of a page need two lines, the main one still stands where a page ends.
#[gpui_kit::test]
fn buttons_of_a_second_line_end_where_those_of_the_first_do(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let words = [
        "Turn to the left",
        "Turn to the right",
        "Take them out",
        "Only the ticked",
    ];
    let others = words.map(|label| format!(r#"{{"label": "{label}", "press": "{label}"}}"#));
    let blocks = format!(
        r#"[{{"note": "Pages"}}, {{"buttons": [{}, {{"label": "Save", "press": "save", "kind": "main"}}]}}]"#,
        others.join(", ")
    );
    for is_rtl in [false, true] {
        let (mut visual, code) = chosen(cx);
        testing::set_rtl(is_rtl);
        code.shows_first(&blocks, &mut visual);
        visual.simulate_resize(size(px(520.), px(600.)));
        frames(&mut visual);
        let [first, note, save] = [words[0], "Pages", "Save"].map(|name| {
            let element = testing::element(&mut visual, name).expect("it is there");
            element.bounds()
        });
        assert!(save.top() >= first.bottom(), "{save:?} under {first:?}");
        let gap = if is_rtl {
            save.left() - note.left()
        } else {
            note.right() - save.right()
        };
        assert!(
            gap.abs() < px(1.),
            "{save:?} at the end of {note:?}, right to left: {is_rtl}"
        );
        press(&mut visual, "escape");
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_command_that_takes_a_while_is_said_and_can_be_stopped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = chosen(cx);
    visual.executor().advance_clock(SLOW);
    visual.run_until_parked();
    assert_eq!(role_of(&mut visual, "Working…"), Some(Role::ProgressIndicator));
    code.is_at(2., 5., "Reading", &mut visual);
    assert_eq!(role_of(&mut visual, "Reading · 40%"), Some(Role::ProgressIndicator));
    assert!(!code.is_over());
    frames(&mut visual);
    visual.executor().advance_clock(SETTLES);
    click(&mut visual, STOP);
    assert!(!is_open(&mut visual) && code.is_over());
}

/// Most commands do their work and show nothing.
#[gpui_kit::test]
fn a_command_that_shows_nothing_leaves_nothing_behind(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    for number in 1..3 {
        choose_of(&mut visual, "pages", "Show");
        choose_of(&mut visual, "pages", "Show");
        assert_eq!(lock(&fake.codes).len(), number, "it runs once at a time");
        let code = fake.code();
        code.says(Event::Over(Ok(())), &mut visual);
        assert!(!is_open(&mut visual) && code.is_over());
    }
    assert_eq!(notices(&mut visual), 0);
}

#[gpui_kit::test]
fn what_went_wrong_before_there_was_a_page_is_a_notice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = chosen(cx);
    code.says(
        Event::Over(Err(Stopped::Said("The table is empty".into()))),
        &mut visual,
    );
    assert!(!is_open(&mut visual) && code.is_over());
    assert_eq!(notices(&mut visual), 1);
}

#[gpui_kit::test]
fn a_press_runs_one_function_and_the_page_shows_what_comes_of_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TWO_BUTTONS);
    click(&mut visual, GO_ON);
    click(&mut visual, GO_ON);
    press(&mut visual, "enter");
    assert_eq!(code.pressed(), ["go"], "one at a time");
    code.shows(r#"["Done"]"#, &mut visual);
    code.ends(Ok(()), &mut visual);
    assert!(is_open(&mut visual) && !has_id(&mut visual, GO_ON));
}

/// The code may have shown something newer by the time it hears of a press.
#[gpui_kit::test]
fn a_press_says_which_state_of_the_page_it_was_done_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TWO_BUTTONS);
    for version in [1, 2] {
        click(&mut visual, GO_ON);
        assert_eq!(code.last().version, version);
        code.ends(Ok(()), &mut visual);
        code.shows(TWO_BUTTONS, &mut visual);
    }
}

/// In what the plugin wrote there is often no more to press than one button.
#[gpui_kit::test]
fn enter_presses_the_main_button_and_never_one_that_is_dangerous(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TWO_BUTTONS);
    press(&mut visual, "enter");
    assert_eq!(code.pressed(), ["go"]);
    let danger = r#"[{"buttons": [{"label": "Delete all", "press": "delete", "kind": "danger"}]}]"#;
    code.shows(danger, &mut visual);
    code.ends(Ok(()), &mut visual);
    visual.executor().advance_clock(SETTLES);
    press(&mut visual, "enter");
    assert_eq!(code.pressed(), ["go"]);
    click(&mut visual, "plugin-button-0-0");
    assert_eq!(code.pressed(), ["go", "delete"]);
}

/// As one that looks through a folder, and shows what it has found so far.
#[gpui_kit::test]
fn what_goes_on_once_there_is_something_to_see_can_be_stopped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = chosen(cx);
    code.shows(TWO_BUTTONS, &mut visual);
    visual.executor().advance_clock(SETTLES);
    visual.run_until_parked();
    assert!(!has_id(&mut visual, STOP), "most are over soon");
    visual.executor().advance_clock(Duration::from_secs(1));
    visual.run_until_parked();
    assert_eq!(role_of(&mut visual, "Working…"), Some(Role::ProgressIndicator));
    assert_ne!(by_id(&mut visual, GO_ON).disabled(), Some(true));
    click(&mut visual, STOP);
    visual.run_until_parked();
    assert!(is_open(&mut visual) && !has_id(&mut visual, STOP) && !code.is_over());
}

#[gpui_kit::test]
fn what_takes_a_while_can_be_stopped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TWO_BUTTONS);
    for by_escape in [false, true] {
        click(&mut visual, GO_ON);
        assert!(!has_id(&mut visual, STOP), "not where it is over at once");
        assert_ne!(by_id(&mut visual, GO_ON).disabled(), Some(true));
        visual.executor().advance_clock(Duration::from_millis(200));
        visual.run_until_parked();
        code.is_at(1., 4., "Writing", &mut visual);
        assert_eq!(
            label_of(&mut visual, "plugin-under-way").as_deref(),
            Some("Writing · 25%")
        );
        assert_eq!(by_id(&mut visual, GO_ON).disabled(), Some(true));
        assert!(code.is_waited_for());
        if by_escape {
            press(&mut visual, "escape");
        } else {
            click(&mut visual, STOP);
        }
        assert!(!code.is_waited_for() && !code.is_over());
        assert!(is_open(&mut visual), "only what ran is stopped");
        code.is_at(2., 4., "Writing", &mut visual);
        assert!(
            !has_id(&mut visual, STOP) && !has_id(&mut visual, "plugin-under-way"),
            "nor by what it said on its way out"
        );
    }
    press(&mut visual, "escape");
    assert!(!is_open(&mut visual) && code.is_over());
}

#[gpui_kit::test]
fn what_goes_wrong_is_said_on_the_page_until_the_next_press(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TWO_BUTTONS);
    click(&mut visual, GO_ON);
    code.ends(Err(Stopped::Said("There is no room".into())), &mut visual);
    let trouble = by_id(&mut visual, TROUBLE);
    assert_eq!(
        (trouble.label(), trouble.role()),
        (Some("There is no room"), Some(Role::Alert))
    );
    click(&mut visual, GO_ON);
    assert!(!has_id(&mut visual, TROUBLE));
}

#[gpui_kit::test]
fn a_button_that_closes_the_page_does_so_once_its_function_has_ended_well(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let saves = r#"["Words", {"buttons": [{"label": "Save", "press": "save", "kind": "main", "closes": true}]}]"#;
    let (mut visual, code) = page(cx, saves);
    let save = "plugin-button-1-0";
    click(&mut visual, save);
    code.ends(Err(Stopped::Said("The file is open".into())), &mut visual);
    assert!(is_open(&mut visual) && has_id(&mut visual, TROUBLE));
    click(&mut visual, save);
    code.ends(Ok(()), &mut visual);
    assert!(!is_open(&mut visual) && code.is_over());
}

#[gpui_kit::test]
fn a_button_that_only_closes_asks_nothing_of_the_plugin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TWO_BUTTONS);
    click(&mut visual, LATER);
    assert!(!is_open(&mut visual) && code.is_over());
    assert_eq!(code.pressed(), [""; 0]);
}

/// A press on its way when other buttons come under the pointer was meant for those before.
#[gpui_kit::test]
fn other_buttons_take_no_press_at_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let of = |label: &str| format!(r#"[{{"buttons": [{{"label": "{label}", "press": "{label}", "kind": "main"}}]}}]"#);
    let button = "plugin-button-0-0";
    let (mut visual, code) = page(cx, &of("Take 1"));
    click(&mut visual, button);
    // A number in it is another each time.
    code.shows(&of("Take 2"), &mut visual);
    code.ends(Ok(()), &mut visual);
    click(&mut visual, button);
    code.shows(&of("Delete 2"), &mut visual);
    code.ends(Ok(()), &mut visual);
    click(&mut visual, button);
    press(&mut visual, "enter");
    assert_eq!(code.pressed(), ["Take 1", "Take 2"]);
    visual.executor().advance_clock(SETTLES);
    click(&mut visual, button);
    assert_eq!(code.pressed(), ["Take 1", "Take 2", "Delete 2"]);
}

#[gpui_kit::test]
fn a_page_whose_code_is_gone_can_still_be_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TWO_BUTTONS);
    code.says(Event::Over(Err(Stopped::Ended)), &mut visual);
    assert_eq!(by_id(&mut visual, TROUBLE).role(), Some(Role::Alert));
    assert!(has_id(&mut visual, "plugin-note-0"));
    assert_eq!(by_id(&mut visual, GO_ON).disabled(), Some(true));
    click(&mut visual, LATER);
    assert!(!is_open(&mut visual));
}

#[gpui_kit::test]
fn a_plugin_opens_folders_copies_and_tells(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    let explorer = explorer_at(&mut visual, FOLDER);
    choose_of(&mut visual, "pages", "Show");
    let code = fake.code();
    code.says(
        Event::Open {
            path: FOLDER.into(),
            is_folder: true,
        },
        &mut visual,
    );
    let shown = explorer.read_with(&visual, |explorer, _| explorer.current_location().clone());
    assert_eq!(shown, Location::from_path(FOLDER));
    code.says(Event::Copy("abc".into()), &mut visual);
    assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some("abc"));
    lock(&code.news).notice = Some("3 files written".into());
    code.says(Event::News, &mut visual);
    assert_eq!(notices(&mut visual), 1);
    assert!(!is_open(&mut visual), "there is no page yet");
}

/// The keyboard is on what the page is about, and a page shown again leaves it there.
#[gpui_kit::test]
fn the_page_is_used_without_a_mouse(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TWO_BUTTONS);
    let goes_to = |cx: &mut VisualTestContext, id: &'static str| {
        let gets_there = (0..5).any(|_| {
            press(cx, "tab");
            by_id(cx, id).focused() == Some(true)
        });
        assert!(gets_there, "Tab goes to {id}");
    };
    goes_to(&mut visual, GO_ON);
    press(&mut visual, "space");
    code.shows(TWO_BUTTONS, &mut visual);
    code.ends(Ok(()), &mut visual);
    assert_eq!(by_id(&mut visual, GO_ON).focused(), Some(true));
    // The button that has it goes away.
    press(&mut visual, "enter");
    assert_eq!(code.pressed(), ["go", "go"]);
    code.shows(r#"["Done"]"#, &mut visual);
    code.ends(Ok(()), &mut visual);
    visual.executor().advance_clock(SETTLES);
    press(&mut visual, "escape");
    assert!(!is_open(&mut visual), "Escape still closes it");
}

#[gpui_kit::test]
fn the_keys_for_a_page_scroll_what_does_not_fit(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let notes: Vec<_> = (0..80).map(|n| format!(r#"{{"note": "Note {n}"}}"#)).collect();
    let buttons = r#"{"buttons": [{"label": "Go on", "press": "go"}]}"#;
    let (mut visual, _) = page(cx, &format!("[{}, {buttons}]", notes.join(",")));
    let top = |cx: &mut VisualTestContext| by_id(cx, "plugin-note-0").bounds().top();
    let (before, button) = (top(&mut visual), by_id(&mut visual, "plugin-button-80-0").bounds());
    let window = visual.update(|window, _| window.viewport_size());
    assert!(button.bottom() < window.height, "the last line stays in sight");
    press(&mut visual, "pagedown");
    assert!(top(&mut visual) < before);
    assert_eq!(by_id(&mut visual, "plugin-button-80-0").bounds(), button);
    press(&mut visual, "pageup");
    assert_eq!(top(&mut visual), before);
}

/// The scrollbar is beside what is on the page, at the end of the lines in either direction.
#[gpui_kit::test]
fn the_scrollbar_of_a_page_lies_over_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let notes: Vec<_> = (0..80).map(|n| format!(r#"{{"note": "Note {n}"}}"#)).collect();
    let notes = format!("[{}]", notes.join(","));
    for is_rtl in [false, true] {
        let (mut visual, _) = page(cx, &notes);
        visual.update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
        testing::mirror(&mut visual, is_rtl);
        frames(&mut visual);
        let mut bounds = |id: &'static str| by_id(&mut visual, id).bounds();
        let (page, note) = (bounds("plugin-page"), bounds("plugin-note-0"));
        // It is in the margin of the page.
        let bar = testing::on_scrollbar(page.dilate(px(12.)), page.size.height / 2.);
        assert!(!(note.left()..note.right()).contains(&bar.x), "{bar:?} over {note:?}");
        testing::press_at(&mut visual, bar, 1);
        frames(&mut visual);
        let scrolled = by_id(&mut visual, "plugin-note-0").bounds();
        assert!(scrolled.top() < note.top(), "right to left: {is_rtl}");
        press(&mut visual, "escape");
    }
    testing::set_rtl(false);
}

/// Over each other, a screen reader's press on the button of one would go to the other's.
#[gpui_kit::test]
fn pages_come_up_one_after_another(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    choose_of(&mut visual, "pages", "Show");
    let first = fake.code();
    choose_of(&mut visual, "pages", "Tell");
    let second = fake.code();
    second.shows(r#"{"title": "Second", "blocks": ["b"]}"#, &mut visual);
    first.shows(r#"{"title": "First", "blocks": ["a"]}"#, &mut visual);
    assert_eq!(label_of(&mut visual, "plugin-page").as_deref(), Some("Second"));
    visual.executor().advance_clock(SETTLES);
    press(&mut visual, "escape");
    assert!(second.is_over() && !first.is_over());
    assert_eq!(label_of(&mut visual, "plugin-page").as_deref(), Some("First"));
}

/// What closes a page can end while a question lies over it.
#[gpui_kit::test]
fn a_page_closes_under_another_dialog_and_leaves_that_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TWO_BUTTONS);
    visual.update(|window, cx| {
        let words = "Sure?".into();
        confirm(
            window,
            cx,
            "Another".into(),
            words,
            "Yes".into(),
            Kind::Plain,
            |_, _| {},
        );
    });
    frames(&mut visual);
    code.says(Event::Over(Ok(())), &mut visual);
    frames(&mut visual);
    assert!(!is_open(&mut visual) && code.is_over());
    assert!(has_dialog(&mut visual));
    press(&mut visual, "escape");
    assert!(!has_dialog(&mut visual));
}
