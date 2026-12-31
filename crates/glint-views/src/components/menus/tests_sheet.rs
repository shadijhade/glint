//! Tests of a menu that goes past the edges of Glint's window: where it is drawn, who has the keyboard, and what closes it.

use super::sheet::{self, fake};
use super::tests::*;
use super::*;
use crate::testing;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};

/// The window with the option on and the menus' window made, and no menu open.
fn past(cx: &mut TestAppContext) -> Ui {
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.visual.update(|_, cx| {
        crate::state::update(cx, |s| s.right_click.past_window = true);
        sheet::prepare(cx);
    });
    ui.select(&[ALPHA]);
    ui
}

/// Opens the menu of alpha.txt near the foot of the window, which is 700 high.
fn open_low(ui: &mut Ui) {
    ui.open_menu(Some(ALPHA), Some(at(100., 660.)), false);
    // Once it is in place it is drawn.
    ui.frame();
}

fn is_apart(ui: &mut Ui) -> bool {
    ui.visual.update(|_, cx| fake::is_taken(cx))
}

/// Does `act` in the menus' window, as it is drawn now.
fn there<R: 'static>(ui: &mut Ui, act: impl FnOnce(&mut Window, &mut App) -> R) -> R {
    let made = ui.visual.update(|_, cx| {
        let window = fake::window(cx).expect("the menus' window");
        window.update(cx, |_, window, cx| {
            window.render_frame(cx);
            act(window, cx)
        })
    });
    let done = made.expect("it is open");
    ui.frame();
    done
}

/// Clicks the row `label` of the menu, which is in a window of its own.
fn click_there(ui: &mut Ui, label: &'static str) {
    let view = ui.view();
    let row = ui.nodes().iter().position(|node| match node {
        Node::Item(entry) => entry.label == label,
        Node::Menu { label: own, .. } => own == label,
        _ => false,
    });
    view.update(&mut ui.visual, |view, _| view.reveal(0, row.expect(label)));
    there(ui, TestWindowExt::render_frame);
    let row = there(ui, move |window, _| window.find_by_label(label).bounds());
    let window = ui.visual.update(|_, cx| fake::window(cx)).expect("the menus' window");
    let mut own = VisualTestContext::from_window(window, &ui.visual);
    own.simulate_click(row.center(), Modifiers::default());
    ui.frame();
}

#[gpui_kit::test]
fn a_menu_is_in_glints_window_until_it_may_go_past_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.select(&[ALPHA]);
    open_low(&mut ui);
    assert!(ui.menu_bounds("Item menu").bottom() < px(700.));
    assert!(ui.visual.update(|_, cx| fake::window(cx).is_none()));
    ui.press("escape");

    // Turned on, the first menu is in Glint's window while the other is made, which is there for the next.
    ui.visual
        .update(|_, cx| crate::state::update(cx, |s| s.right_click.past_window = true));
    open_low(&mut ui);
    assert!(!is_apart(&mut ui));
    assert!(ui.visual.update(|_, cx| fake::window(cx).is_some()));
    ui.press("escape");
    open_low(&mut ui);
    assert!(is_apart(&mut ui));
}

#[gpui_kit::test]
fn it_hangs_from_its_point_past_the_edge_and_no_more_of_its_window_is_there_than_is_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = past(cx);
    // High enough on the monitor for the menu to open down from it.
    ui.open_menu(Some(ALPHA), Some(at(100., 400.)), false);
    ui.frame();
    let menu = there(&mut ui, |window, _| window.find_by_label("Item menu").bounds());
    assert_eq!(menu.origin, at(100., 400.));
    assert!(menu.bottom() > px(700.), "{menu:?}");
    assert_eq!(ui.visual.update(|_, cx| fake::parts(cx)), 1);
    click_there(&mut ui, "More");
    assert_eq!(ui.depth(), 2);
    assert_eq!(ui.visual.update(|_, cx| fake::parts(cx)), 2, "the flyout is there too");
    ui.press("escape");
    ui.press("escape");
    assert!(!ui.is_open());
    assert!(!is_apart(&mut ui), "its window lets go of it");
}

#[gpui_kit::test]
fn the_keyboard_stays_in_glints_window_and_works_the_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = past(cx);
    open_low(&mut ui);
    let first = ui.selected();
    ui.press("down");
    assert_ne!(ui.selected(), first);
    ui.press("escape");
    assert!(!ui.is_open());
    assert!(ui.list_has_keyboard());
    // What is typed finds a row, and Enter does what it says in Glint's window.
    open_low(&mut ui);
    for key in ["r", "e", "n", "a", "m", "e"] {
        ui.press(key);
    }
    ui.press("enter");
    assert!(!ui.is_open());
    assert_eq!(ui.logged(), ["Rename"]);
}

#[gpui_kit::test]
fn a_click_on_a_row_is_done_in_glints_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = past(cx);
    open_low(&mut ui);
    click_there(&mut ui, "Quick Look");
    assert!(!ui.is_open());
    assert_eq!(ui.logged(), ["QuickLook"]);
    assert!(ui.list_has_keyboard());
}

#[gpui_kit::test]
fn a_press_in_glints_window_or_another_program_in_front_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = past(cx);
    open_low(&mut ui);
    ui.visual.simulate_click(at(950., 50.), Modifiers::default());
    ui.frame();
    assert!(!ui.is_open());
    assert!(!is_apart(&mut ui));
    open_low(&mut ui);
    assert!(is_apart(&mut ui));
    ui.visual.deactivate_window();
    ui.frame();
    assert!(!ui.is_open());
    assert_eq!(ui.logged(), Vec::<&str>::new());
}

#[gpui_kit::test]
fn a_menu_that_comes_after_another_has_the_window_to_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = past(cx);
    open_low(&mut ui);
    ui.select(&[DOCS]);
    ui.open_menu(Some(DOCS), Some(at(300., 200.)), false);
    ui.frame();
    assert!(is_apart(&mut ui));
    let menus = there(&mut ui, |window, _| window.find_all_by_role(Role::Menu).len());
    assert_eq!(menus, 1);
    let menu = there(&mut ui, |window, _| window.find_by_label("Item menu").bounds());
    assert_eq!(menu.origin, at(300., 200.));
}

#[gpui_kit::test]
fn while_a_screen_reader_runs_a_menu_stays_in_glints_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = past(cx);
    let menus = ui.menus.clone();
    ui.visual
        .update(|_, cx| menus.update(cx, |host, _| host.sources.has_screen_reader = || true));
    open_low(&mut ui);
    assert!(ui.is_open());
    assert!(!is_apart(&mut ui));
    assert!(ui.menu_bounds("Item menu").bottom() < px(700.));
}
