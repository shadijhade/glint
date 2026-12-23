//! The question before a plugin runs.

use super::*;
use crate::components::menus::Sources;
use glint_model::location::Location;
use gpui_kit::{Modifiers, MouseButton};

fn choose(cx: &mut VisualTestContext, label: &str) {
    choose_of(cx, "picture-tools", label);
}

fn is_asked(cx: &mut VisualTestContext) -> bool {
    has_id(cx, "plugin-question")
}

/// Whether the question about `plugin` is open, and no other.
fn is_asked_about(cx: &mut VisualTestContext, plugin: &str) -> bool {
    let questions = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_all("plugin-question")
    });
    let title = format!("Run the plugin “{plugin}”?");
    questions.iter().map(|question| question.label()).eq([Some(&*title)])
}

/// Presses the button `id` once the question is no longer new.
fn answer(cx: &mut VisualTestContext, id: &'static str) {
    cx.executor().advance_clock(SETTLES);
    testing::click(cx, id);
    cx.run_until_parked();
}

fn allow(cx: &mut VisualTestContext) {
    answer(cx, "plugin-allow");
}

/// Asks about a plugin with fifty commands for the one called `label`.
fn ask_about_fifty(cx: &mut VisualTestContext, label: &str) {
    choose_of(cx, "sorts", label);
    testing::frames(cx);
}

/// Whether the whole row of the command called `label` is in sight.
fn is_in_sight(cx: &mut VisualTestContext, label: &str) -> bool {
    let list = testing::bounds_of(cx, "plugin-commands");
    let row = testing::by_id(cx, SharedString::from(format!("plugin-command-{label}"))).bounds();
    list.top() <= row.top() && row.bottom() <= list.bottom()
}

/// The plugins that are allowed but for "pages", which is from the start, and with which files.
fn allowed(cx: &mut VisualTestContext) -> BTreeMap<String, Option<String>> {
    let app = cx.update(|_, cx| persistence::app(cx).cloned()).unwrap_or_default();
    let allowed = app.allowed_plugins.into_iter().filter(|(plugin, _)| plugin != "pages");
    allowed.map(|(plugin, agreed)| (plugin, agreed.files)).collect()
}

fn row(label: &str, allowed: Option<&str>) -> (String, Option<String>) {
    (label.into(), allowed.map(Into::into))
}

#[gpui_kit::test]
fn a_plugin_is_allowed_once_and_asked_about_again_when_its_files_change(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    choose(&mut visual, "Halve");
    assert_eq!(fake.asked(), [row("Halve", None)]);
    assert_eq!(
        testing::role_of(&mut visual, "Run the plugin “picture-tools”?"),
        Some(Role::Group)
    );
    allow(&mut visual);
    assert!(!is_asked(&mut visual));
    assert_eq!(fake.asked(), [row("Halve", Some("files 1"))], "it runs at once");
    let kept = BTreeMap::from([("picture-tools".to_owned(), Some("files 1".to_owned()))]);
    assert_eq!(allowed(&mut visual), kept);
    // All its commands were allowed.
    choose(&mut visual, "Sort");
    assert!(!is_asked(&mut visual));
    assert_eq!(fake.asked(), [row("Sort", Some("files 1"))]);
    *lock(&fake.files) = "files 2";
    choose(&mut visual, "Sort");
    assert!(is_asked(&mut visual) && has_id(&mut visual, "plugin-changed"));
    assert_eq!(allowed(&mut visual), kept, "what was allowed is no other files");
}

#[gpui_kit::test]
fn the_question_has_every_line_the_plugin_can_run_and_what_to_mind(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, true);
    choose(&mut visual, "Sort");
    for (label, line) in [
        ("Halve", "powershell.exe -File {plugin}/half.ps1 {paths}"),
        ("Sort", "sort.exe {paths}"),
    ] {
        let id = SharedString::from(format!("plugin-command-{label}"));
        let row = testing::by_id(&mut visual, id);
        assert_eq!((row.label(), row.description()), (Some(label), Some(line)));
    }
    // For who hears it as well.
    let question = testing::by_id(&mut visual, "plugin-question");
    assert!(
        question
            .description()
            .is_some_and(|said| said.starts_with("It can do whatever you can"))
    );
    assert_eq!(testing::by_id(&mut visual, "plugin-folder").label(), Some(FOLDER));
    assert!(has_id(&mut visual, "plugin-downloaded"));
    assert!(!has_id(&mut visual, "plugin-changed"), "it was never allowed");
}

/// A window can be short and a plugin have fifty commands.
#[gpui_kit::test]
fn a_long_list_shows_the_chosen_command_and_leaves_the_buttons_in_sight(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, true);
    ask_about_fifty(&mut visual, "Sort 40");
    assert!(is_in_sight(&mut visual, "Sort 40") && !is_in_sight(&mut visual, "Sort 1"));
    let list = testing::bounds_of(&mut visual, "plugin-commands");
    let button = testing::bounds_of(&mut visual, "plugin-allow");
    let window = visual.update(|window, _| window.viewport_size());
    assert!(
        list.bottom() < button.top() && button.bottom() < window.height,
        "{button:?}"
    );
}

/// Whoever has no mouse is asked to allow every line as well.
#[gpui_kit::test]
fn the_keyboard_goes_through_a_long_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, false);
    ask_about_fifty(&mut visual, "Sort 1");
    let gets_there = (0..9).any(|_| {
        testing::press(&mut visual, "tab");
        testing::by_id(&mut visual, "plugin-commands").focused() == Some(true)
    });
    assert!(gets_there, "Tab goes to the list");
    for (key, label) in [("pagedown", "Sort 50"), ("pageup", "Sort 1")] {
        assert!(!is_in_sight(&mut visual, label), "{label}");
        let gets_there = (0..50).any(|_| {
            testing::press(&mut visual, key);
            is_in_sight(&mut visual, label)
        });
        assert!(gets_there, "{key} to {label}");
    }
}

/// Enter is what chose the command in the palette.
#[gpui_kit::test]
fn enter_and_escape_and_cancel_allow_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    choose(&mut visual, "Halve");
    assert!(!has_id(&mut visual, "plugin-downloaded"));
    visual.executor().advance_clock(SETTLES);
    testing::press(&mut visual, "enter");
    assert!(is_asked(&mut visual), "Enter leaves the question as it is");
    testing::press(&mut visual, "escape");
    assert!(!is_asked(&mut visual));
    choose(&mut visual, "Halve");
    answer(&mut visual, "plugin-cancel");
    assert!(!is_asked(&mut visual));
    assert_eq!(
        fake.asked(),
        [row("Halve", None), row("Halve", None)],
        "nothing was asked to run again"
    );
    assert_eq!(allowed(&mut visual), BTreeMap::new());
}

/// The question comes up once the plugin's files are read, perhaps right under a click.
#[gpui_kit::test]
fn a_click_that_was_meant_for_something_else_answers_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, false);
    choose(&mut visual, "Halve");
    let (left, none) = (MouseButton::Left, Modifiers::none());
    let button = testing::bounds_of(&mut visual, "plugin-allow").center();
    let cancel = testing::bounds_of(&mut visual, "plugin-cancel").center();
    // Beside the question, on its buttons, and Escape.
    for place in [BESIDE, cancel, button] {
        testing::press_at(&mut visual, place, 1);
        assert!(is_asked(&mut visual), "{place:?}");
    }
    testing::press(&mut visual, "escape");
    assert!(is_asked(&mut visual), "it has only just come up");
    visual.simulate_mouse_down(button, left, none);
    visual.executor().advance_clock(SETTLES);
    visual.simulate_mouse_up(button, left, none);
    assert!(is_asked(&mut visual), "the button was held");
    for count in 2..5 {
        testing::press_at(&mut visual, button, count);
        assert!(is_asked(&mut visual), "press {count} of a quick series");
    }
    assert_eq!(allowed(&mut visual), BTreeMap::new());
    testing::press_at(&mut visual, button, 1);
    assert!(!is_asked(&mut visual));
    assert_eq!(allowed(&mut visual).len(), 1);
}

/// The second press comes once the question has settled, but the first did not.
#[gpui_kit::test]
fn a_double_click_beside_it_that_began_too_soon_leaves_it_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, false);
    choose(&mut visual, "Halve");
    testing::frames(&mut visual);
    for count in 1..3 {
        visual.executor().advance_clock(SETTLES * 2 / 3);
        testing::press_at(&mut visual, BESIDE, count);
        assert!(is_asked(&mut visual), "press {count}");
    }
    visual.executor().advance_clock(SETTLES);
    testing::press_at(&mut visual, BESIDE, 1);
    assert!(!is_asked(&mut visual), "a press there closes it otherwise");
}

/// Goes to the button `id` with `key`, Tab or Shift+Tab.
fn go_to(cx: &mut VisualTestContext, key: &str, id: &'static str) {
    let gets_there = (0..9).any(|_| {
        testing::press(cx, key);
        testing::by_id(cx, id).focused() == Some(true)
    });
    assert!(gets_there, "{key} goes to {id}");
}

/// Whoever has no mouse answers it as well, and no sooner.
#[gpui_kit::test]
fn enter_and_space_press_the_button_the_keyboard_is_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for key in ["enter", "space"] {
        let (mut visual, _) = window(cx, false);
        choose(&mut visual, "Halve");
        go_to(&mut visual, "shift-tab", "plugin-allow");
        testing::press(&mut visual, key);
        assert!(is_asked(&mut visual), "{key} at once");
        visual.executor().advance_clock(SETTLES);
        go_to(&mut visual, "shift-tab", "plugin-cancel");
        testing::press(&mut visual, key);
        assert!(!is_asked(&mut visual), "{key} on Cancel");
        assert_eq!(allowed(&mut visual), BTreeMap::new());
        choose(&mut visual, "Halve");
        visual.executor().advance_clock(SETTLES);
        go_to(&mut visual, "tab", "plugin-allow");
        testing::press(&mut visual, key);
        assert!(!is_asked(&mut visual), "{key} on the button");
        assert_eq!(allowed(&mut visual).len(), 1);
    }
}

/// It can come up behind another window, where nobody sees it.
#[gpui_kit::test]
fn it_is_new_until_the_window_has_been_in_front_for_a_moment(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, false);
    visual.deactivate_window();
    choose(&mut visual, "Halve");
    testing::frames(&mut visual);
    visual.executor().advance_clock(SETTLES);
    // The press that brings the window to the front comes before the window hears that it is there.
    testing::press_at(&mut visual, BESIDE, 1);
    assert!(is_asked(&mut visual));
    visual.executor().advance_clock(SETTLES);
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    let button = testing::bounds_of(&mut visual, "plugin-allow").center();
    testing::press_at(&mut visual, button, 1);
    assert!(is_asked(&mut visual), "the window only just came to the front");
    visual.executor().advance_clock(SETTLES);
    testing::press_at(&mut visual, button, 1);
    assert!(!is_asked(&mut visual));
}

/// One can be opened while the plugin's files are read.
#[gpui_kit::test]
fn it_closes_a_menu_that_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    let menus = visual.update(|_, cx| cx.new(|cx| MenuHost::with_sources(Sources::empty(), cx)));
    let (read, reads) = async_channel::unbounded();
    *lock(&fake.reads) = Some(reads);
    choose(&mut visual, "Halve");
    visual.update(|window, cx| {
        menus.update(cx, |menus, cx| {
            menus.open_folder_menu(&Location::from_path(FOLDER), BESIDE, window, cx);
        });
    });
    assert!(menus.read_with(&visual, |menus, _| menus.is_open()));
    read.try_send(()).expect("the command waits for them");
    visual.run_until_parked();
    assert!(!menus.read_with(&visual, |menus, _| menus.is_open()));
    assert!(is_asked(&mut visual));
    visual.executor().advance_clock(SETTLES);
    testing::press(&mut visual, "escape");
    assert!(!is_asked(&mut visual), "the keyboard is in the question");
}

/// A large plugin takes a while to read, and more can be chosen until its question comes up.
#[gpui_kit::test]
fn one_question_is_about_all_that_was_chosen_from_a_plugin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    let (read, reads) = async_channel::unbounded();
    *lock(&fake.reads) = Some(reads);
    for label in ["Halve", "Sort", "Halve"] {
        choose(&mut visual, label);
    }
    assert_eq!(fake.asked(), [row("Halve", None)], "its files are read once");
    read.try_send(()).expect("the first waits for them");
    visual.run_until_parked();
    *lock(&fake.reads) = None;
    assert!(is_asked_about(&mut visual, "picture-tools"));
    allow(&mut visual);
    assert!(!is_asked(&mut visual));
    assert_eq!(
        fake.asked(),
        [row("Halve", Some("files 1")), row("Sort", Some("files 1"))],
        "each runs once, in the order they were chosen in"
    );
    choose(&mut visual, "Halve");
    assert_eq!(
        fake.asked(),
        [row("Halve", Some("files 1"))],
        "and again when it is chosen again"
    );
}

/// Over each other, the button of one would take a screen reader's press on the other's.
#[gpui_kit::test]
fn questions_about_several_plugins_come_up_one_after_another(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    for (plugin, label) in [
        ("picture-tools", "Halve"),
        ("word-tools", "Sort"),
        ("sorts", "Sort 1"),
        ("picture-tools", "Sort"),
    ] {
        choose_of(&mut visual, plugin, label);
    }
    fake.asked();
    for (plugin, button) in [
        ("picture-tools", "plugin-allow"),
        ("word-tools", "plugin-cancel"),
        ("sorts", "plugin-allow"),
    ] {
        assert!(is_asked_about(&mut visual, plugin), "{plugin}");
        answer(&mut visual, button);
    }
    assert!(!is_asked(&mut visual));
    assert_eq!(
        fake.asked(),
        ["Halve", "Sort", "Sort 1"].map(|label| row(label, Some("files 1"))),
        "nothing of the one that was refused"
    );
    assert_eq!(
        allowed(&mut visual).into_keys().collect::<Vec<_>>(),
        ["picture-tools", "sorts"]
    );
    choose_of(&mut visual, "word-tools", "Sort");
    assert!(is_asked_about(&mut visual, "word-tools"), "it asks again");
}

#[gpui_kit::test]
fn a_command_that_does_not_run_is_said(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = window(cx, false);
    choose(&mut visual, "Gone");
    assert!(!is_asked(&mut visual));
    assert_eq!(testing::notices(&mut visual), 1);
}

#[gpui_kit::test]
fn its_files_can_be_looked_at_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    let explorer = explorer_at(&mut visual, FOLDER);
    choose(&mut visual, "Halve");
    fake.asked();
    answer(&mut visual, "plugin-open-folder");
    assert!(!is_asked(&mut visual));
    let shown = explorer.read_with(&visual, |explorer, _| explorer.current_location().clone());
    assert_eq!(shown, Location::from_path(FOLDER));
    assert_eq!((fake.asked(), allowed(&mut visual)), (Vec::new(), BTreeMap::new()));
}

/// The code of a plugin can do no more than it was allowed, whatever its files are.
#[gpui_kit::test]
fn a_plugin_that_starts_no_programs_is_asked_about_again_only_when_it_wants_more(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    choose_of(&mut visual, "reader", "Look");
    assert!(is_asked_about(&mut visual, "Reader"));
    let question = testing::by_id(&mut visual, "plugin-question");
    let trust = question.description().unwrap_or_default();
    assert!(
        trust.starts_with("It can do what is listed here and nothing else"),
        "{trust}"
    );
    let reads = testing::by_id(&mut visual, ("plugin-may", 0_usize));
    assert_eq!(
        (reads.label(), reads.description()),
        (
            Some("Read the files and folders you choose it for"),
            Some("Its reason: To show what is in them")
        )
    );
    allow(&mut visual);
    fake.code().says(Event::Over(Ok(())), &mut visual);
    *lock(&fake.files) = "files 2";
    choose_of(&mut visual, "reader", "Look");
    assert!(!is_asked(&mut visual));
    fake.code().says(Event::Over(Ok(())), &mut visual);
    fake.has(
        "reader",
        &reader(r#", {"reach": ["example.com"], "why": "To compare them"}"#),
    );
    choose_of(&mut visual, "reader", "Look");
    assert!(is_asked(&mut visual) && has_id(&mut visual, "plugin-wants-more"));
    assert!(!has_id(&mut visual, "plugin-changed"));
    let reads = testing::by_id(&mut visual, ("plugin-may", 0_usize));
    let reaches = testing::by_id(&mut visual, ("plugin-may", 1_usize));
    assert_eq!(
        reaches.description(),
        Some("Not allowed yet\nIts reason: To compare them")
    );
    assert!(
        reaches.bounds().bottom() <= reads.bounds().top(),
        "what is new stands first"
    );
    allow(&mut visual);
    assert_eq!(lock(&fake.codes).len(), 3);
}

/// A plugin that asks for nothing shows only what its author wrote into it.
#[gpui_kit::test]
fn a_plugin_that_asks_for_nothing_is_asked_about_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    visual.update(|_, cx| persistence::update_app(cx, |app| app.allowed_plugins.clear()));
    choose_of(&mut visual, "pages", "Show");
    assert!(is_asked_about(&mut visual, "Pages"));
    assert!(!has_id(&mut visual, "plugin-commands"), "there is nothing to list");
    allow(&mut visual);
    assert!(!is_asked(&mut visual));
    assert_eq!(lock(&fake.codes).len(), 1);
}
