//! The label beside the scroll bar.

use super::*;
use gpui_kit::base::ScrollbarMode;
use gpui_kit::component::Theme;

#[gpui_kit::test]
fn while_the_thumb_is_held_a_label_says_what_the_list_has_come_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &big_disk(2000), "C:\\big");
    ui.visual
        .update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
    let area = ui.area();
    let on_bar = |down: f32| point(area.right() - px(5.), area.top() + px(down));
    assert!(!testing::has_id(&mut ui.visual, "whereabouts"));

    ui.down(on_bar(20.));
    assert!(testing::has(&mut ui.visual, "file000000"));
    ui.drag_to(on_bar(200.));
    let first = ui
        .list
        .read_with(&ui.visual, |list, _| saturating_usize(list.scroll_top() / 32.));
    assert!(first > 100, "{first}");
    assert!(testing::has(&mut ui.visual, &format!("file{first:06}")), "{first}");
    // At the pointer's height, beside the bar.
    let label = testing::bounds_of(&mut ui.visual, "whereabouts");
    assert!((label.center().y - on_bar(200.).y).abs() <= px(1.), "{label:?}");
    assert!(label.right() < area.right() - px(16.), "{label:?}");

    ui.up(on_bar(200.));
    assert!(!testing::has_id(&mut ui.visual, "whereabouts"));
}

#[gpui_kit::test]
fn in_arabic_the_label_and_the_bar_are_at_the_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &big_disk(2000), "C:\\big");
    ui.visual
        .update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
    testing::mirror(&mut ui.visual, true);
    let area = ui.area();
    let [begins, ends] = [20., 200.].map(|down| testing::on_scrollbar(area, px(down)));
    ui.down(begins);
    ui.drag_to(ends);
    let label = testing::bounds_of(&mut ui.visual, "whereabouts");
    ui.up(ends);
    testing::set_rtl(false);
    assert!(ui.list.read_with(&ui.visual, |list, _| list.scroll_top()) > 3200.);
    assert!((label.center().y - ends.y).abs() <= px(1.), "{label:?}");
    let from_edge = label.left() - area.left();
    assert!(from_edge > px(16.) && from_edge < px(40.), "{label:?}");
}

#[gpui_kit::test]
fn the_label_stays_in_the_list_when_the_pointer_leaves_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &big_disk(2000), "C:\\big");
    ui.visual
        .update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
    let area = ui.area();
    let on_bar = |down: Pixels| point(area.right() - px(5.), area.top() + down);
    ui.down(on_bar(px(20.)));
    ui.drag_to(on_bar(area.size.height + px(300.)));
    let label = testing::bounds_of(&mut ui.visual, "whereabouts");
    assert_eq!(label.bottom(), area.bottom());
    // On the last page the page before tells what is said.
    let first = ui
        .list
        .read_with(&ui.visual, |list, _| saturating_usize(list.scroll_top() / 32.));
    assert!(testing::has(&mut ui.visual, &format!("file{first:06}")), "{first}");
}
