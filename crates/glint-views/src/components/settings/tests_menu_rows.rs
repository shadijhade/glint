//! Tests of Settings → Right-click menu, the rows of Glint's menus: hidden, moved by button, key and mouse, and put back.

use super::menu_rows::SECTION;
use super::tests::*;
use super::*;
use crate::kit::prelude::point;
use crate::testing;
use glint_model::i18n::{Language, speaking};
use glint_model::menu_rows::{MenuLayout, RowMenu};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};

const LIST: &str = "settings-menurow-list";

/// Settings with the list of the rows unfolded, as a menu whose rows are all hidden opens it.
fn open_rows(cx: &mut TestAppContext) -> (VisualTestContext, Entity<SettingsView>) {
    let (mut visual, view) = open_settings(cx, &Arc::new(Fake::new()), Some(SECTION));
    visual.update(|window, _| window.activate_window());
    frame(&mut visual);
    (visual, view)
}

fn layout(cx: &mut VisualTestContext, menu: RowMenu) -> MenuLayout {
    settings(cx).menu_rows.of(menu).clone()
}

/// Where the row called `code` is in the whole order of `menu`.
fn place(cx: &mut VisualTestContext, menu: RowMenu, code: &str) -> usize {
    let whole = layout(cx, menu).whole(menu, &[]);
    whole.iter().position(|here| here == code).expect(code)
}

/// Presses Tab until the control `id` has the keyboard.
fn tab_to(cx: &mut VisualTestContext, id: &str) {
    for _ in 0..200 {
        let has_it = cx.update(|window, cx| {
            window.render_frame(cx);
            window.find(id.to_owned()).has_keyboard()
        });
        if has_it {
            return;
        }
        testing::press(cx, "tab");
    }
    panic!("Tab never comes to {id}");
}

fn centre(cx: &mut VisualTestContext, id: &str) -> Point<Pixels> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.find(id.to_owned()).bounds().center()
    })
}

#[gpui_kit::test]
fn the_list_is_folded_away_until_it_is_asked_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "context-menu");
    assert!(!testing::has_id(&mut visual, LIST));
    click(&mut visual, "settings-button-menu-rows");
    assert!(testing::has_id(&mut visual, LIST));
    click(&mut visual, "settings-button-menu-rows");
    assert!(!testing::has_id(&mut visual, LIST));
}

#[gpui_kit::test]
fn a_row_is_hidden_from_the_menu_that_is_shown_and_everything_is_put_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_rows(cx);
    click(&mut visual, "settings-switch-menurow-compress");
    assert_eq!(layout(&mut visual, RowMenu::Files).hidden, ["compress"]);
    assert!(layout(&mut visual, RowMenu::Folders).is_usual());
    // Back up to the choice of the menu, and the empty space's.
    visual.update(|_, cx| view.update(cx, |view, cx| view.scroll_to(SECTION, cx)));
    click(&mut visual, "settings-choice-menu-rows-2");
    click(&mut visual, "settings-switch-menurow-newFolder");
    click(&mut visual, "settings-button-menurow-down-new");
    let space = layout(&mut visual, RowMenu::Space);
    assert!(space.is_hidden("newFolder") && !space.order.is_empty());
    visual.update(|_, cx| view.update(cx, |view, cx| view.scroll_to(SECTION, cx)));
    click(&mut visual, "settings-button-menu-rows-reset");
    assert!(layout(&mut visual, RowMenu::Space).is_usual());
    assert_eq!(
        layout(&mut visual, RowMenu::Files).hidden,
        ["compress"],
        "the other menu's stay"
    );
}

#[gpui_kit::test]
fn a_row_goes_up_and_down_by_its_buttons_and_by_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_rows(cx);
    let menu = RowMenu::Files;
    let at = place(&mut visual, menu, "fileLocation");
    click(&mut visual, "settings-button-menurow-down-fileLocation");
    assert_eq!(place(&mut visual, menu, "fileLocation"), at + 1);
    // The keyboard in one of the row's controls moves the row, and goes with it.
    tab_to(&mut visual, "settings-switch-menurow-fileLocation");
    testing::press(&mut visual, "alt-shift-down");
    testing::press(&mut visual, "alt-shift-down");
    assert_eq!(place(&mut visual, menu, "fileLocation"), at + 3);
    for _ in 0..3 {
        testing::press(&mut visual, "alt-shift-up");
    }
    assert!(
        layout(&mut visual, menu).is_usual(),
        "back where it was, nothing is kept"
    );
}

#[gpui_kit::test]
fn a_row_is_dragged_to_another_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_rows(cx);
    let menu = RowMenu::Files;
    let from = centre(&mut visual, "settings-menurow-extract");
    let to = centre(&mut visual, "settings-menurow-open");
    // Over the upper half of the first row: before it.
    visual.update(|window, cx| window.drag(from, to - point(px(0.), px(8.)), cx));
    visual.run_until_parked();
    assert_eq!(
        (place(&mut visual, menu, "extract"), place(&mut visual, menu, "open")),
        (0, 1)
    );
    // A press alone moves nothing.
    let before = layout(&mut visual, menu);
    testing::press_at(&mut visual, from, 1);
    assert_eq!(layout(&mut visual, menu), before);
}

#[gpui_kit::test]
fn the_list_is_read_out_and_mirrored(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    speaking(Language::Ar, || {
        let (mut visual, _) = open_rows(cx);
        let [row, switch] = visual.update(|window, cx| {
            window.render_frame(cx);
            let row = window.find("settings-menurow-open");
            assert_eq!(row.role(), Some(Role::Group));
            assert!(row.label().is_some_and(|label| label != "Open"));
            [row.bounds(), window.find("settings-switch-menurow-open").bounds()]
        });
        assert!(
            switch.center().x < row.center().x,
            "the switch is at the line's end, on the left"
        );
    });
}
