//! Quick Look: opening it, its keys and its buttons, and the previewer it takes from the pane.

use super::*;
use crate::components::preview::quick_look;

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
    assert!(!ql.read_with(&env.visual, |q, _| q.is_maximized()));
    env.click("quick-look-maximize");
    assert!(ql.read_with(&env.visual, |q, _| q.is_maximized()));
    assert!(env.has("Restore size"));
    env.click("quick-look-close");
    assert!(!env.dialog_open());
}

#[gpui_kit::test]
fn quick_look_takes_windows_previewer_from_the_pane_and_gives_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut env = setup(cx);
    env.select("report.doc");
    let path = env.path("report.doc");
    assert_eq!(env.fake.count(&format!("show {PANE} {path}")), 1);
    env.visual.update(quick_look::toggle);
    env.visual.run_until_parked();
    env.visual.update(TestWindowExt::render_frame);
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(
        env.fake.count(&format!("show {QUICK_LOOK} {path}")),
        1,
        "{:?}",
        env.fake.logged()
    );
    // The pane's own is covered by the dialog and doesn't fight for the host.
    assert_eq!(env.fake.count(&format!("show {PANE} {path}")), 1);
    env.press("space");
    env.visual.update(TestWindowExt::render_frame);
    env.visual.update(TestWindowExt::render_frame);
    assert_eq!(env.fake.count(&format!("unload {QUICK_LOOK}")), 1);
    assert_eq!(
        env.fake.count(&format!("show {PANE} {path}")),
        2,
        "the pane's previewer is shown again: {:?}",
        env.fake.logged()
    );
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
