//! The tiles of a page: how they are ticked, opened and put into another order, and what the plugin is told of that.

use super::*;
use crate::testing::{by_id, click, frames, press, press_at};
use gpui_kit::{Modifiers, MouseButton, Role};

const PAGES: &str = r#"[
    {"id": "pages", "tiles": {
        "each": [{"title": "1"}, {"title": "2", "detail": "Turned"}, {"title": "3"}, {"title": "4"}],
        "pick": "many", "change": "change", "open": "look", "order": "order"
    }},
    {"buttons": [{"label": "Save", "press": "save", "kind": "main"}]}
]"#;

/// The middle of the tile of the number `number`.
fn middle(cx: &mut VisualTestContext, number: usize) -> Point<Pixels> {
    by_id(cx, ("plugin-tile", number)).bounds().center()
}

/// The tiles that are ticked.
fn ticked(cx: &mut VisualTestContext) -> Vec<usize> {
    let is_ticked = |number: &usize| by_id(cx, ("plugin-tile", *number)).selected() == Some(true);
    (0..4).filter(is_ticked).collect()
}

/// Ends the function that was pressed last, and says which it was.
fn heard(code: &Code, cx: &mut VisualTestContext) -> Press {
    code.ends(Ok(()), cx);
    code.last()
}

#[gpui_kit::test]
fn who_hears_the_page_is_told_what_each_tile_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, PAGES);
    let tile = by_id(&mut visual, ("plugin-tile", 1_usize));
    assert_eq!(
        (tile.label(), tile.role()),
        (Some("2, Turned"), Some(Role::ListBoxOption))
    );
    let list = by_id(&mut visual, "plugin-tiles");
    assert_eq!((list.role(), list.focused()), (Some(Role::ListBox), Some(true)));
    let count = label_of(&mut visual, "plugin-tiles-count");
    assert_eq!(count.as_deref(), Some("0 of 4 ticked"));
}

#[gpui_kit::test]
fn tiles_are_ticked_and_opened_by_mouse_and_by_keys(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, PAGES);
    click(&mut visual, ("plugin-tile", 1_usize));
    let press_of = heard(&code, &mut visual);
    assert_eq!(
        (press_of.press.as_str(), &press_of.picked["pages"]),
        ("change", &vec![1])
    );
    let last = middle(&mut visual, 3);
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    visual.simulate_click(last, shift);
    assert_eq!(heard(&code, &mut visual).picked["pages"], [1, 2, 3]);
    press(&mut visual, "home");
    press(&mut visual, "space");
    assert_eq!(heard(&code, &mut visual).picked["pages"], [0, 1, 2, 3]);
    press(&mut visual, "right");
    press(&mut visual, "enter");
    let opened = heard(&code, &mut visual);
    assert_eq!((opened.press.as_str(), opened.row), ("look", Some(1)));
    // The second press of two takes back what the first one did.
    for count in 1..3 {
        press_at(&mut visual, last, count);
    }
    assert_eq!(ticked(&mut visual), [0, 1, 2, 3]);
    let opened = heard(&code, &mut visual);
    assert_eq!((opened.press.as_str(), opened.row), ("look", Some(3)));
    assert!(!opened.in_passing);
}

/// `PAGES` in the order that the plugin was asked for.
fn in_order(order: &[usize]) -> String {
    let all = [
        r#"{"title": "1"}"#,
        r#"{"title": "2", "detail": "Turned"}"#,
        r#"{"title": "3"}"#,
        r#"{"title": "4"}"#,
    ];
    let new = order.iter().map(|&number| all[number]).collect::<Vec<_>>();
    PAGES.replace(&all.join(", "), &new.join(", "))
}

#[gpui_kit::test]
fn tiles_go_elsewhere_with_the_keyboard_and_stay_ticked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, PAGES);
    press(&mut visual, "space");
    heard(&code, &mut visual);
    press(&mut visual, "alt-shift-right");
    let order = code.last();
    assert_eq!(
        (order.press.as_str(), order.order.as_deref()),
        ("order", Some(&[1, 0, 2, 3][..]))
    );
    code.shows(&in_order(&[1, 0, 2, 3]), &mut visual);
    code.ends(Ok(()), &mut visual);
    assert_eq!(ticked(&mut visual), [1]);
    // The keyboard went along.
    press(&mut visual, "alt-shift-right");
    assert_eq!(code.last().order.as_deref(), Some(&[0, 2, 1, 3][..]));
}

#[gpui_kit::test]
fn tiles_are_dragged_to_where_they_are_to_be(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, PAGES);
    let [from, to] = [3, 1].map(|number| middle(&mut visual, number));
    let before = point(to.x - px(20.), to.y);
    visual.simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    for at in [from - point(px(10.), px(0.)), before] {
        visual.simulate_mouse_move(at, MouseButton::Left, Modifiers::default());
        frames(&mut visual);
    }
    visual.simulate_mouse_up(before, MouseButton::Left, Modifiers::default());
    let order = code.last();
    assert_eq!(
        (order.press.as_str(), order.order.as_deref()),
        ("order", Some(&[0, 3, 1, 2][..]))
    );
    assert!(order.in_passing, "nobody pressed anything for it");
}

#[gpui_kit::test]
fn tiles_come_back_as_the_person_left_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, PAGES);
    press(&mut visual, "end");
    press(&mut visual, "space");
    heard(&code, &mut visual);
    press(&mut visual, "enter");
    let of_one = PAGES.replace("title\": \"", "title\": \"Part ").replace("Save", "Back");
    code.shows(&of_one, &mut visual);
    let opened = heard(&code, &mut visual);
    assert_eq!((opened.press.as_str(), opened.row), ("look", Some(3)));
    visual.executor().advance_clock(SETTLES);
    assert_eq!(ticked(&mut visual), [0; 0], "they are others");
    press(&mut visual, "enter");
    assert_eq!(heard(&code, &mut visual).row, Some(0), "with the keyboard on the first");
    click(&mut visual, "plugin-button-1-0");
    code.shows(PAGES, &mut visual);
    heard(&code, &mut visual);
    visual.executor().advance_clock(SETTLES);
    assert_eq!(ticked(&mut visual), [3]);
    press(&mut visual, "enter");
    assert_eq!(heard(&code, &mut visual).row, Some(3));
}

/// A plugin that knows the shape of its pictures has no empty room over and under them.
#[gpui_kit::test]
fn tiles_are_as_tall_as_pictures_of_their_shape(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, &PAGES.replace(r#""pick""#, r#""ratio": 1, "pick""#));
    let tile = |cx: &mut VisualTestContext| by_id(cx, ("plugin-tile", 0_usize)).bounds().size;
    let square = tile(&mut visual);
    code.shows(&PAGES.replace(r#""pick""#, r#""ratio": 4, "pick""#), &mut visual);
    frames(&mut visual);
    let low = tile(&mut visual);
    let (rem, picture) = (px(16.), low.width - px(2.));
    let less = (picture - rem * 0.75) * 0.75;
    assert_eq!(low.width, square.width);
    assert!(
        (square.height - low.height - less).abs() <= px(1.),
        "{square:?}, {low:?}"
    );
}

/// A page that only shows them has nothing to press.
#[gpui_kit::test]
fn tiles_that_do_nothing_are_no_stop_for_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, r#"[{"tiles": {"each": [{"title": "1"}], "total": 1200}}]"#);
    let list = by_id(&mut visual, "plugin-tiles");
    assert_eq!((list.role(), list.focused()), (Some(Role::List), None));
    let count = label_of(&mut visual, "plugin-tiles-count");
    assert_eq!(count.as_deref(), Some("1 of 1,200 items"));
}
