//! What a page shows and nobody fills in: texts, notes, facts, pictures and how far something is.

use super::*;
use crate::plugins::page::text;
use crate::testing::{click, frames, press, role_of};
use glint_model::plugins::page::By;
use gpui_kit::base::ScrollbarMode;
use gpui_kit::component::Theme;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{Modifiers, MouseButton, PinchEvent, Role, ScrollDelta, ScrollEvent, point, size};
use image::{DynamicImage, ImageFormat};
use std::io::Cursor;

const BLOCKS: &str = r#"[
    {"note": "Mind this", "tone": "warn"},
    {"facts": [["Size", {"size": 1536}]]},
    {"progress": {"done": 1, "of": 2, "text": "Halfway"}},
    {"columns": [[{"note": "Left"}], [{"note": "Right"}]]},
    {"hologram": {}}
]"#;

#[gpui_kit::test]
fn who_hears_the_page_is_told_what_each_block_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, BLOCKS);
    for (name, role) in [
        ("Mind this", Role::Alert),
        ("Size: 1.5 KB", Role::Group),
        ("Halfway · 50%", Role::ProgressIndicator),
        ("Left", Role::Status),
        ("Right", Role::Status),
        ("A newer version of Glint shows more here.", Role::Label),
    ] {
        assert_eq!(role_of(&mut visual, name), Some(role), "{name}");
    }
}

#[gpui_kit::test]
fn names_of_tabs_give_way_and_come_back_with_the_width_of_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let each = (1..=4).map(|n| format!(r#"{{"label": "Files {n}", "icon": "sparkles"}}"#));
    let each = Vec::from_iter(each).join(",");
    let json = format!(r#"[{{"tabs": {{"open": 0, "change": "tab", "each": [{each}]}}}}, "Eleven files"]"#);
    let (mut visual, _) = page(cx, &json);
    // What is on the screen once the window is so wide, and nothing but the page itself has asked for another picture.
    let second_at = |cx: &mut VisualTestContext, width: f32| {
        cx.simulate_resize(size(px(width), px(700.)));
        testing::frame_after(cx, Duration::from_millis(16));
        let [first, second] = ["Files 1", "Files 2"].map(|label| {
            let shown = cx.update(|window, _| window.try_find_by_label(label));
            shown.expect(label).bounds().size.width
        });
        second / first
    };
    for (width, has_names) in [(1000., true), (300., false), (1000., true)] {
        let part = second_at(&mut visual, width);
        assert_eq!(
            part > 0.9,
            has_names,
            "in a window of {width} the second is {part} of the first"
        );
    }
}

#[gpui_kit::test]
fn a_bar_says_how_much_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let bars = r#"[{"id": "sizes", "bars": [["Pictures", {"size": 3072}, 1], ["Music", {"size": 1536}, 0.5]]}]"#;
    let (mut visual, _) = page(cx, bars);
    for (id, name, value) in [
        ("plugin-bar-sizes-0", "Pictures", "3.0 KB"),
        ("plugin-bar-sizes-1", "Music", "1.5 KB"),
    ] {
        let bar = testing::by_id(&mut visual, id);
        assert_eq!((bar.label(), bar.value()), (Some(name), Some(value)));
        assert_eq!(bar.role(), Some(Role::Meter));
    }
}

/// A sentence that is read from the right has marks in it. A screen reader has no use for them.
#[gpui_kit::test]
fn what_a_page_says_is_read_out_without_marks(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let blocks = "[{\"note\": \"\u{202A}a.txt\u{202C} موجود\"}, {\"facts\": [[\"\u{200F}PDF، جديد\", 1]]}]";
    let (mut visual, _) = page(cx, blocks);
    assert_eq!(role_of(&mut visual, "a.txt موجود"), Some(Role::Status));
    assert_eq!(role_of(&mut visual, "PDF، جديد: 1"), Some(Role::Group));
}

/// The first of two columns is where a person begins to read.
#[gpui_kit::test]
fn columns_stand_beside_each_other_from_where_a_line_begins(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for is_rtl in [false, true] {
        let (mut visual, code) = chosen(cx);
        testing::set_rtl(is_rtl);
        code.shows_first(BLOCKS, &mut visual);
        let [first, second] = ["Left", "Right"].map(|name| {
            let column = testing::element(&mut visual, name).expect("the column is there");
            column.bounds()
        });
        assert_eq!(first.top(), second.top());
        assert_eq!(first.right() <= second.left(), !is_rtl);
        assert_eq!(second.right() <= first.left(), is_rtl);
        press(&mut visual, "escape");
    }
    testing::set_rtl(false);
}

/// A long text scrolls by itself. In Arabic its scrollbar is at the left, where lines of English begin.
#[gpui_kit::test]
fn the_scrollbar_of_a_long_text_is_beside_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let text = format!("First\\n\\n{}", "Another line\\n\\n".repeat(2000));
    let (mut visual, _) = page(cx, &format!(r#"[{{"id": "long", "text": "{text}"}}]"#));
    visual.update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
    testing::mirror(&mut visual, true);
    let first = |cx: &mut _| testing::element(cx, "First").map(|line| line.bounds());
    testing::settle(&mut visual, "the text", |cx| first(cx).is_some());
    let block = testing::by_id(&mut visual, "plugin-block-long").bounds();
    let bar = testing::on_scrollbar(block, block.size.height / 2.);
    let before = first(&mut visual).expect("it is there");
    assert!(bar.x + px(8.) < before.left(), "{bar:?} over {before:?}");
    testing::press_at(&mut visual, bar, 1);
    frames(&mut visual);
    let after = first(&mut visual);
    assert!(after.is_none_or(|after| after.top() < before.top()), "{after:?}");
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_fact_can_be_copied(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, r#"[{"facts": [["Name", "a.txt"]]}]"#);
    click(&mut visual, "plugin-copy");
    assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some("a.txt"));
}

#[gpui_kit::test]
fn the_button_that_copies_a_fact_comes_with_the_keyboard_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, r#"[{"facts": [["Name", "a.txt"], ["Size", "3 MB"]]}]"#);
    for button in ["Copy Name", "Copy Size"] {
        testing::assert_comes_with_tab(&mut visual, button, |cx| testing::element(cx, button).expect(button));
    }
}

#[gpui_kit::test]
fn a_long_fact_goes_on_in_the_next_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let long = "Khronos glTF Blender I/O ".repeat(12);
    let (mut visual, _) = page(cx, &format!(r#"[{{"facts": [["By", "a.txt"], ["With", "{long}"]]}}]"#));
    let [short, long] = ["plugin-fact-0-0", "plugin-fact-0-1"].map(|fact| testing::by_id(&mut visual, fact).bounds());
    let page = testing::by_id(&mut visual, "plugin-page").bounds();
    assert!(long.size.height > short.size.height * 2., "{long:?}");
    assert!(long.right() <= page.right(), "{long:?} in {page:?}");
}

/// What a link says in the text can be anything.
#[gpui_kit::test]
fn a_link_is_opened_once_the_person_has_seen_where_it_leads(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = chosen(cx);
    let follow = |cx: &mut VisualTestContext, address: &str| {
        cx.update(|window, cx| text::follow(address, window, cx));
        cx.run_until_parked();
        frames(cx);
    };
    for nowhere in ["file:///C:/Windows/notepad.exe", "#top", "notes.md"] {
        follow(&mut visual, nowhere);
        assert!(!has_dialog(&mut visual), "{nowhere}");
    }
    follow(&mut visual, "https://glint.rafd.tech/docs");
    assert!(has_dialog(&mut visual));
    assert_eq!(visual.opened_url(), None);
    press(&mut visual, "enter");
    assert_eq!(visual.opened_url().as_deref(), Some("https://glint.rafd.tech/docs"));
}

/// A picture would be asked for wherever it is, and tell its server that the page was opened.
#[gpui_kit::test]
fn a_picture_in_a_text_is_only_named(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, r#"["See ![a map](https://example.com/map.png) here"]"#);
    assert_eq!(role_of(&mut visual, "a map"), Some(Role::Image));
}

#[gpui_kit::test]
fn a_picture_is_as_large_as_it_is_and_no_larger_than_the_page(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = chosen(cx);
    let of = |width: usize, height: usize| {
        let length = width * height * 4;
        format!(
            r#"[{{"picture": {{"bytes": [0, {length}], "width": {width}, "height": {height}, "alt": "A field"}}}}]"#
        )
    };
    code.shows_with(&of(40, 20), &[255; 40 * 20 * 4], &mut visual);
    let drawn = |cx: &mut VisualTestContext| {
        testing::settle(cx, "the picture is made", |cx| has_id(cx, "plugin-picture-drawn"));
        testing::by_id(cx, "plugin-picture-drawn").bounds().size
    };
    let size = drawn(&mut visual);
    assert_eq!((size.width, size.height), (px(40.), px(20.)));
    assert_eq!(role_of(&mut visual, "A field"), Some(Role::Image));
    code.shows_with(&of(4000, 10), &vec![0; 4000 * 10 * 4], &mut visual);
    testing::settle(&mut visual, "the next one is made", |cx| drawn(cx).width > px(40.));
    let page = testing::by_id(&mut visual, "plugin-page").bounds();
    assert!(drawn(&mut visual).width <= page.size.width);
}

/// A map of 400 × 200 on a page with a button, and which of the two functions for it there are.
fn map(cx: &mut TestAppContext, moves: &str) -> (VisualTestContext, Arc<Code>) {
    let (mut visual, code) = chosen(cx);
    let map = format!(
        r#"[{{"picture": {{"bytes": [0, 320000], "width": 400, "height": 200, "alt": "A map"{moves}}}}},
            {{"buttons": [{{"label": "Save", "press": "save", "kind": "main"}}]}}]"#
    );
    code.shows_with(&map, &vec![255; 320_000], &mut visual);
    testing::settle(&mut visual, "the picture is made", |cx| {
        has_id(cx, "plugin-picture-drawn")
    });
    visual.executor().advance_clock(SETTLES);
    (visual, code)
}

const BOTH: &str = r#", "drag": "drag map", "zoom": "zoom map""#;
const ALL: &str = r#", "drag": "drag map", "pan": "pan map", "zoom": "zoom map""#;

/// What the plugin heard last of the picture: the function, and how that was moved.
fn moved(code: &Code) -> (String, Option<By>) {
    let press = code.last();
    (press.press, press.by)
}

#[gpui_kit::test]
fn what_is_in_a_picture_is_dragged_and_what_is_done_meanwhile_counts_together(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = map(cx, BOTH);
    let (left, none) = (MouseButton::Left, Modifiers::default());
    let picture = testing::by_id(&mut visual, "plugin-picture-drawn").bounds();
    let middle = picture.center();
    visual.simulate_mouse_down(middle, left, none);
    frames(&mut visual);
    let [mut across, mut down] = [0., 0.];
    let mut goes = |visual: &mut VisualTestContext, x: f32, y: f32| {
        (across, down) = (across + x, down + y);
        visual.simulate_mouse_move(middle + point(px(across), px(down)), left, none);
        frames(visual);
    };
    goes(&mut visual, 100., -50.);
    let drag = |across, down| ("drag map".to_owned(), Some(By::Drag(across, down)));
    assert_eq!(moved(&code), drag(0.25, -0.25));
    // It is drawn meanwhile, and the pointer goes on, out of the picture too.
    goes(&mut visual, 100., 0.);
    goes(&mut visual, 100., 50.);
    assert_eq!(code.pressed().len(), 1);
    code.ends(Ok(()), &mut visual);
    assert_eq!(moved(&code), drag(0.5, 0.25));
    code.ends(Ok(()), &mut visual);
    visual.simulate_mouse_up(middle, left, none);
    frames(&mut visual);
    goes(&mut visual, 20., 0.);
    assert_eq!(code.pressed().len(), 2, "it was let go");
}

/// To have it so many `times` as large, with the pointer in the middle of its height.
fn zoom(times: f64, across: f64) -> By {
    By::Zoom {
        times,
        across,
        down: 0.5,
    }
}

#[gpui_kit::test]
fn what_is_in_a_picture_is_moved_aside_with_another_button_or_shift(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = map(cx, ALL);
    let middle = testing::by_id(&mut visual, "plugin-picture-drawn").bounds().center();
    let pan = |across, down| ("pan map".to_owned(), Some(By::Pan(across, down)));
    for (button, held) in [
        (MouseButton::Right, Modifiers::default()),
        (MouseButton::Middle, Modifiers::default()),
        (MouseButton::Left, Modifiers::shift()),
    ] {
        visual.simulate_mouse_down(middle, button, held);
        frames(&mut visual);
        let count = code.pressed().len();
        visual.simulate_mouse_move(middle + point(px(2.), px(0.)), button, held);
        frames(&mut visual);
        assert_eq!(code.pressed().len(), count, "it is hardly moved");
        visual.simulate_mouse_move(middle + point(px(100.), px(-50.)), button, held);
        frames(&mut visual);
        assert_eq!(moved(&code), pan(0.25, -0.25), "{button:?}");
        code.ends(Ok(()), &mut visual);
        visual.simulate_mouse_up(middle, button, held);
        frames(&mut visual);
        visual.simulate_mouse_move(middle, None, held);
        frames(&mut visual);
        assert_eq!(code.pressed().len(), count + 1, "it was let go");
    }
}

#[gpui_kit::test]
fn another_button_does_nothing_to_a_picture_that_can_only_be_dragged(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = map(cx, BOTH);
    let middle = testing::by_id(&mut visual, "plugin-picture-drawn").bounds().center();
    let (right, none) = (MouseButton::Right, Modifiers::default());
    visual.simulate_mouse_down(middle, right, none);
    frames(&mut visual);
    visual.simulate_mouse_move(middle + point(px(100.), px(0.)), right, none);
    frames(&mut visual);
    assert_eq!(code.pressed(), [""; 0]);
}

#[gpui_kit::test]
fn what_is_in_a_picture_is_seen_larger_with_the_wheel_and_two_fingers(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = map(cx, BOTH);
    let picture = testing::by_id(&mut visual, "plugin-picture-drawn").bounds();
    let position = picture.origin + point(picture.size.width / 4., picture.size.height / 2.);
    let wheel = |modifiers, cx: &mut VisualTestContext| {
        cx.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(point(0., 3.)),
            modifiers,
            ..ScrollEvent::default()
        });
        frames(cx);
    };
    wheel(Modifiers::default(), &mut visual);
    assert_eq!(code.pressed(), [""; 0], "that scrolls the page");
    wheel(Modifiers::control(), &mut visual);
    let zoom = |times| ("zoom map".to_owned(), Some(zoom(times, 0.25)));
    assert_eq!(moved(&code), zoom(1.2), "where the pointer is");
    visual.simulate_event(PinchEvent {
        position,
        delta: 0.5,
        ..PinchEvent::default()
    });
    code.ends(Ok(()), &mut visual);
    assert_eq!(moved(&code), zoom(1.5));
}

#[gpui_kit::test]
fn what_is_in_a_picture_is_moved_by_keys(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = map(cx, ALL);
    let picture = testing::by_id(&mut visual, "plugin-picture");
    assert!(picture.description().is_some_and(|keys| keys.contains("With Ctrl")));
    // There is nothing else on the page for the keyboard, so it is on the picture from the start.
    for (key, function, by) in [
        ("right", "drag map", By::Drag(0.05, 0.)),
        ("shift-up", "drag map", By::Drag(0., -0.25)),
        ("ctrl-left", "pan map", By::Pan(-0.05, 0.)),
        ("+", "zoom map", zoom(1.2, 0.5)),
    ] {
        press(&mut visual, key);
        assert_eq!(moved(&code), (function.to_owned(), Some(by)), "{key}");
        code.ends(Ok(()), &mut visual);
    }
    // While what was pressed runs, nothing else does, and nothing leaps once it has ended.
    press(&mut visual, "enter");
    press(&mut visual, "right");
    code.ends(Ok(()), &mut visual);
    assert_eq!(moved(&code), ("save".to_owned(), None));
}

#[gpui_kit::test]
fn a_picture_without_functions_stays_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = map(cx, "");
    let picture = testing::by_id(&mut visual, "plugin-picture");
    assert_eq!((picture.focused(), picture.description()), (None, None));
    press(&mut visual, "right");
    press(&mut visual, "+");
    assert_eq!(code.pressed(), [""; 0]);
}

#[gpui_kit::test]
fn two_pictures_are_compared_with_a_line_between_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = chosen(cx);
    let part = |from: usize| format!(r#"{{"bytes": [{from}, 3200], "width": 40, "height": 20}}"#);
    let both = format!(r#"[{{"compare": [{}, {}], "alt": "A cat"}}]"#, part(0), part(3200));
    code.shows_with(&both, &[255; 6400], &mut visual);
    testing::settle(&mut visual, "both are made", |cx| {
        role_of(cx, "A cat") == Some(Role::Slider)
    });
    let line = |cx: &mut VisualTestContext| {
        let line = testing::by_id(cx, "plugin-compare");
        line.value().expect("where it stands").to_owned()
    };
    let middle = line(&mut visual);
    click(&mut visual, "plugin-compare");
    press(&mut visual, "home");
    let first = line(&mut visual);
    press(&mut visual, "end");
    let last = line(&mut visual);
    assert!(
        first != middle && middle != last && first != last,
        "{first}, {middle}, {last}"
    );
}

/// What was made smaller lies over what it was, and a part that was cut out keeps its size to the whole.
#[gpui_kit::test]
fn a_smaller_picture_is_compared_in_the_same_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = chosen(cx);
    let of = |width: usize, height: usize| {
        let bytes = width * height * 4;
        format!(r#"{{"bytes": [0, {bytes}], "width": {width}, "height": {height}}}"#)
    };
    let mut sizes_of = |after: String| {
        let both = format!(r#"[{{"compare": [{}, {after}]}}]"#, of(90, 60));
        code.shows_with(&both, &vec![255; 90 * 60 * 4], &mut visual);
        testing::settle(&mut visual, "both are made", |cx| has_id(cx, "plugin-compared-after"));
        frames(&mut visual);
        ["plugin-compared-before", "plugin-compared-after"].map(|id| testing::bounds_of(&mut visual, id).size)
    };
    let whole = size(px(90.), px(60.));
    assert_eq!(sizes_of(of(31, 21)), [whole; 2]);
    assert_eq!(sizes_of(of(30, 30)), [whole, size(px(30.), px(30.))]);
}

#[gpui_kit::test]
fn a_picture_that_comes_as_a_file_needs_no_name_for_its_kind(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = chosen(cx);
    let mut png = Cursor::new(Vec::new());
    let made = DynamicImage::new_rgb8(30, 10).write_to(&mut png, ImageFormat::Png);
    made.expect("a PNG");
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="50" height="20"><rect width="50" height="20"/></svg>"#;
    for (bytes, width, height) in [(png.into_inner(), 30., 10.), (svg.into(), 50., 20.)] {
        let shown = format!(r#"[{{"picture": {{"bytes": [0, {}]}}}}]"#, bytes.len());
        code.shows_with(&shown, &bytes, &mut visual);
        testing::settle(&mut visual, "the picture is made", |cx| {
            has_id(cx, "plugin-picture-drawn")
                && testing::by_id(cx, "plugin-picture-drawn").bounds().size == size(px(width), px(height))
        });
    }
}

#[gpui_kit::test]
fn a_picture_that_is_none_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = chosen(cx);
    code.shows_with(r#"[{"picture": {"bytes": [0, 5]}}]"#, b"words", &mut visual);
    testing::settle(&mut visual, "it is looked at", |cx| {
        let picture = testing::by_id(cx, "plugin-picture");
        picture.description() == Some("This picture can't be shown.")
    });
}
