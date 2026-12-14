//! Quick Look: opening it, its keys and its buttons, and the previewer it takes from the pane.

use super::*;
use crate::components::preview::quick_look::{self, QuickLook};

#[gpui_kit::test]
fn space_opens_quick_look_on_the_focused_item_and_space_or_escape_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let first = env.path("notes.txt");
    env.explorer
        .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&first)), cx));
    env.visual.run_until_parked();
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    assert!(env.dialog_open());
    assert!(env.explorer.read_with(&env.visual, |e, _| e.quick_look));
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("it is open");
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), "notes.txt");
    assert!(env.has("Quick Look: notes.txt"));
    // The same previewer, large, with a Close button and Maximize.
    assert!(env.has_id("quick-look-close") || env.has("Close"));
    assert!(env.has("Maximize preview"));

    // Space closes it.
    env.press("space");
    assert!(!env.dialog_open(), "Space closes it");
    assert!(!env.explorer.read_with(&env.visual, |e, _| e.quick_look));
    // Escape too.
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    assert!(env.dialog_open());
    env.press("escape");
    assert!(!env.dialog_open(), "Escape closes it");
    assert!(!env.explorer.read_with(&env.visual, |e, _| e.quick_look));
}

#[gpui_kit::test]
fn the_arrows_in_quick_look_move_through_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    let first = env.path("notes.txt");
    env.explorer
        .update(&mut env.visual, |e, cx| e.select_only(Some(Path::new(&first)), cx));
    env.visual.run_until_parked();
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("it is open");
    let rows: Vec<String> = env.explorer.read_with(&env.visual, |e, _| {
        e.active_tab()
            .map(|t| t.rows.iter().map(|r| r.name.clone()).collect())
            .unwrap_or_default()
    });
    let at = rows.iter().position(|n| n == "notes.txt").expect("listed");
    // The first step shows at once.
    env.press("down");
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), rows[at + 1]);
    // The list underneath moved with it.
    let selected = env.explorer.read_with(&env.visual, |e, _| {
        e.active_tab()
            .and_then(|t| t.selection.iter().next().map(|p| p.to_str().unwrap().to_owned()))
    });
    assert_eq!(selected, Some(env.path(&rows[at + 1])));
    // A step right after it waits for the 70 ms to pass (a held key shows an item each 70 ms, not every row).
    env.press("right");
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), rows[at + 1]);
    env.settle();
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), rows[at + 2]);
    // Steps while it waits: the row the keyboard is on when the wait is over is the one shown.
    env.press("up");
    env.press("left");
    env.settle();
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), "notes.txt");
    // At the first row there is no previous: it stays.
    env.explorer.update(&mut env.visual, |e, cx| {
        e.select_only(Some(Path::new(&format!("{}\\{}", env.folder, rows[0]))), cx);
    });
    env.settle();
    env.press("up");
    assert_eq!(ql.read_with(&env.visual, |q, cx| q.entry(cx).name), rows[0]);
    // The pane beside it settles on the same item.
    env.settle();
    assert!(matches!(env.shown(), Shown::One(ref entry) if entry.name == rows[0]));
}

#[gpui_kit::test]
fn quick_look_can_be_maximized_and_closed_with_its_buttons(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("open");
    assert!(!ql.read_with(&env.visual, QuickLook::is_maximized));
    env.click("quick-look-maximize");
    assert!(ql.read_with(&env.visual, QuickLook::is_maximized));
    assert!(env.has("Restore size"));
    env.click("quick-look-close");
    assert!(!env.dialog_open());
}

/// The pane's preview in the log is 1, Quick Look's 2, and the pane's is 3 when it's asked for again.
fn quick_look_borrows_windows_previewer(cx: &mut TestAppContext, the_panes_was_ready: bool) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    let path = env.path("report.doc");
    assert_eq!(env.fake.count(&format!("show 1 {path}")), 1);
    if the_panes_was_ready {
        env.fake.say(Event::Ready);
    }
    env.look();
    env.fake.say(Event::Ready);
    testing::frames(&mut env.visual);
    assert_eq!(env.fake.count(&format!("show 2 {path}")), 1, "{:?}", env.fake.logged());
    // The pane's own is covered by the dialog and doesn't fight for the host.
    assert_eq!(env.fake.count("show"), 2);
    env.press("space");
    testing::frames(&mut env.visual);
    let log = env.fake.logged();
    let at = |line: &str| log.iter().position(|logged| logged == line);
    let (gone, back) = (at("unload 2"), at(&format!("show 3 {path}")));
    assert!(
        gone.is_some() && back > gone,
        "the pane's previewer is shown again once Quick Look's is gone: {log:?}"
    );
    assert_eq!(env.fake.count("show"), 3);
}

#[gpui_kit::test]
fn quick_look_takes_windows_previewer_from_the_pane_and_gives_it_back(cx: &mut TestAppContext) {
    quick_look_borrows_windows_previewer(cx, true);
}

#[gpui_kit::test]
fn quick_look_takes_windows_previewer_while_the_panes_is_starting_and_gives_it_back(cx: &mut TestAppContext) {
    quick_look_borrows_windows_previewer(cx, false);
}

#[gpui_kit::test]
fn the_models_flag_opens_and_closes_quick_look_through_sync(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("notes.txt");
    env.explorer.update(&mut env.visual, |e, _| e.quick_look = true);
    env.visual.update(quick_look::sync);
    env.visual.run_until_parked();
    assert!(env.dialog_open());
    // Another tab coming forward clears the flag: Quick Look goes.
    env.explorer.update(&mut env.visual, |e, cx| {
        e.quick_look = false;
        cx.notify();
    });
    env.visual.run_until_parked();
    assert!(!env.dialog_open());
}

#[gpui_kit::test]
fn quick_look_does_nothing_without_an_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.explorer.update(&mut env.visual, |e, cx| e.select_only(None, cx));
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    assert!(!env.dialog_open());
    assert!(!env.explorer.read_with(&env.visual, |e, _| e.quick_look));
}

/// Another view of the file takes the place of the one that has the keyboard: Quick Look has it then, or no key would
/// do anything any more, Escape least of all.
#[gpui_kit::test]
fn the_keys_still_work_after_the_view_that_had_the_keyboard_is_gone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = setup(cx);
    env.open_files("data", &[("a.json", br#"{"name": "glint"}"#), ("b.txt", b"text")]);
    env.select("a.json");
    env.look();
    let tree = env.looked_as::<super::super::data::DataTree>();
    env.focus(&tree);
    env.show_as(View::Source);
    assert_eq!(env.looked().read_with(&env.visual, |view, _| view.body()), Body::Text);
    env.press("down");
    env.settle();
    assert_eq!(env.looked_at().as_deref(), Some("b.txt"), "the arrows are Quick Look's");
    env.press("escape");
    assert_eq!(env.looked_at(), None);
}

/// The header's menu has its own keys while it is open.
#[gpui_kit::test]
fn the_menu_open_in_quick_look_takes_the_arrows_and_escape(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = setup(cx);
    env.select("notes.txt");
    env.look();
    env.click("quick-look-more");
    env.press("down");
    env.settle();
    assert_eq!(
        env.looked_at().as_deref(),
        Some("notes.txt"),
        "the arrow moved in the menu"
    );
    env.press("escape");
    assert_eq!(env.looked_at().as_deref(), Some("notes.txt"), "Escape closed the menu");
    env.press("escape");
    assert_eq!(env.looked_at(), None, "and the next one Quick Look");
}

/// Enter and Space on a button of the header press it: the dialog layer and Quick Look don't take them.
#[gpui_kit::test]
fn the_headers_buttons_are_pressed_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = setup(cx);
    env.select("notes.txt");
    env.look();
    let ql = env.visual.update(|_, cx| quick_look::current(cx)).expect("it is open");
    let maximized = |env: &Env| ql.read_with(&env.visual, QuickLook::is_maximized);
    let on_the_button = |env: &mut Env| {
        testing::element(&mut env.visual, "Maximize preview").and_then(|button| button.focused()) == Some(true)
    };
    for _ in 0..10 {
        if !on_the_button(&mut env) {
            env.press("tab");
        }
    }
    assert!(on_the_button(&mut env), "Tab comes to it");
    env.press("space");
    assert!(maximized(&env), "Space pressed the button");
    assert!(env.dialog_open(), "and did not close Quick Look");
    env.press("enter");
    assert!(!maximized(&env), "Enter pressed it again");
    assert!(env.dialog_open());
}
