//! The fields of a page: how each is filled in, what the plugin gets of it, and what stays when the page is shown again.

use super::*;
use crate::testing::{by_id, click, frames, press, press_at, role_of};
use glint_model::plugins::form::Held;
use gpui_kit::{Modifiers, MouseButton, Role};

const FIELDS: &str = r#"[
    {"form": [
        {"id": "name", "label": "Name", "kind": "text", "value": "a"},
        {"id": "width", "label": "Width", "kind": "number", "value": 800, "min": 1, "max": 4000, "unit": "px"},
        {"id": "quality", "label": "Quality", "kind": "slider", "value": 80, "min": 0, "max": 100, "unit": "%"},
        {"id": "as", "label": "Save as", "kind": "choice", "value": "png", "of": ["png", "webp"]},
        {"id": "keep", "label": "Keep the original", "kind": "switch", "value": true}
    ]},
    {"buttons": [{"label": "Save", "press": "save", "kind": "main"}]}
]"#;

fn held(id: &str, code: &Code) -> Held {
    code.last().fields.remove(id).unwrap_or_else(|| panic!("no field {id}"))
}

/// Ends the function that was pressed last, and lets the next press count.
fn go_on(code: &Code, cx: &mut VisualTestContext) {
    code.ends(Ok(()), cx);
    cx.executor().advance_clock(SETTLES);
}

#[gpui_kit::test]
fn a_press_has_what_is_in_every_field(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FIELDS);
    // The keyboard is in the first box.
    types(&mut visual, "bc");
    press(&mut visual, "enter");
    assert_eq!(
        code.last().fields,
        BTreeMap::from([
            ("name".to_owned(), Held::Text("abc".into())),
            ("width".to_owned(), Held::Number(Some(800.))),
            ("quality".to_owned(), Held::Number(Some(80.))),
            ("as".to_owned(), Held::Text("png".into())),
            ("keep".to_owned(), Held::Switch(true)),
        ])
    );
    go_on(&code, &mut visual);
    click(&mut visual, "plugin-field-keep");
    press(&mut visual, "enter");
    assert_eq!(
        held("keep", &code),
        Held::Switch(false),
        "Enter doesn't turn the switch that has the keyboard"
    );
}

#[gpui_kit::test]
fn on_another_page_the_keyboard_is_in_the_first_box_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let with = |title: &str, id: &str| {
        format!(
            r#"{{"title": "{title}", "blocks": [{{"form": [{{"id": "{id}", "label": "Word", "kind": "text", "value": ""}}]}},
            {{"buttons": [{{"label": "Go", "press": "go", "kind": "main"}}]}}]}}"#
        )
    };
    let (mut visual, code) = page(cx, &with("Begin", "mood"));
    types(&mut visual, "a");
    code.shows(&with("Find", "word"), &mut visual);
    frames(&mut visual);
    types(&mut visual, "b");
    press(&mut visual, "enter");
    assert_eq!(held("word", &code), Held::Text("b".into()));
}

/// The keyboard is where a person begins: in a box that comes first, and never in one that comes after other things.
#[gpui_kit::test]
fn the_keyboard_begins_only_in_a_box_that_comes_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let choice = r#"{"id": "as", "label": "Save as", "kind": "choice", "value": "png", "of": ["png", "webp"]}"#;
    let name = r#"{"id": "name", "label": "Name", "kind": "text", "value": "a"}"#;
    let (mut visual, fake) = window(cx, false);
    for (blocks, is_typed) in [
        (format!(r#"["Some words", {{"form": [{name}, {choice}]}}]"#), true),
        (format!(r#"[{{"form": [{choice}, {name}]}}]"#), false),
        (
            format!(r#"[{{"form": [{choice}]}}, "Some words", {{"form": [{name}]}}]"#),
            false,
        ),
        (
            format!(r#"[{{"picture": {{"file": "C:/a.png", "changed": 0}}}}, {{"form": [{name}]}}]"#),
            false,
        ),
    ] {
        choose_of(&mut visual, "pages", "Show");
        fake.code().shows_first(&blocks, &mut visual);
        types(&mut visual, "b");
        let shown = testing::element(&mut visual, "Name").and_then(|name| name.value().map(str::to_owned));
        assert_eq!(shown.as_deref() == Some("ab"), is_typed, "{blocks}");
        press(&mut visual, "escape");
    }
}

/// Fields begin under one another on the whole page, and a long label never runs under what it is of.
#[gpui_kit::test]
fn labels_have_the_room_that_the_longest_of_them_needs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FIELDS);
    let at = |cx: &mut VisualTestContext, id: &'static str| by_id(cx, id).bounds();
    let short = at(&mut visual, "plugin-label-name").size.width;
    let two = r#"[
        {"form": [{"id": "a", "label": "Name", "kind": "switch", "value": true}]},
        "Some words",
        {"form": [{"id": "b", "label": "LONG", "kind": "switch", "value": true}]}
    ]"#;
    for (label, is_wider) in [
        ("Width", false),
        ("Quality of the pictures", true),
        ("Make pictures larger that are smaller than what is chosen here", true),
    ] {
        code.shows(&two.replace("LONG", label), &mut visual);
        let labels = ["plugin-label-a", "plugin-label-b"].map(|id| at(&mut visual, id));
        let fields = ["plugin-field-a", "plugin-field-b"].map(|id| at(&mut visual, id));
        assert_eq!(fields[0].left(), fields[1].left(), "{label}");
        assert_eq!(labels[0].size.width > short, is_wider, "{label}");
        assert!(labels[1].right() <= fields[1].left(), "{label}");
    }
}

/// In a narrow page a field stands under its label, which then has the whole line. A switch needs no more than its own room.
#[gpui_kit::test]
fn a_label_over_its_field_has_the_whole_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let blocks = r#"[{"form": [
        {"id": "word", "label": "A word for it, or a mood", "kind": "choice", "value": "a", "of": ["a", "b"]},
        {"id": "keep", "label": "Keep", "kind": "switch", "value": true}
    ]}]"#;
    let (mut visual, _) = page(cx, blocks);
    visual.simulate_resize(size(px(380.), px(600.)));
    visual.run_until_parked();
    let [word, keep] = ["plugin-label-word", "plugin-label-keep"].map(|id| by_id(&mut visual, id).bounds());
    let [field, switch] = ["plugin-field-word", "plugin-field-keep"].map(|id| by_id(&mut visual, id).bounds());
    assert!(field.top() >= word.bottom(), "{field:?} under {word:?}");
    assert_eq!(word.size.height, keep.size.height);
    assert!(word.size.width > keep.size.width);
    assert!(
        switch.top() < keep.bottom() && switch.left() > keep.right(),
        "{switch:?} beside {keep:?}"
    );
}

#[gpui_kit::test]
fn who_hears_the_page_is_told_what_each_field_is_called(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = page(cx, FIELDS);
    for (name, role) in [
        ("Name", Role::TextInput),
        ("Width", Role::TextInput),
        ("Quality", Role::Slider),
        ("Save as", Role::RadioGroup),
        ("Keep the original", Role::Switch),
    ] {
        assert_eq!(role_of(&mut visual, name), Some(role), "{name}");
    }
    assert_eq!(by_id(&mut visual, "plugin-field-quality").value(), Some("80%"));
}

#[gpui_kit::test]
fn a_password_is_for_the_plugin_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let secret = r#"[
        {"form": [{"id": "key", "label": "Key", "kind": "secret", "placeholder": "Of the server"}]},
        {"buttons": [{"label": "Save", "press": "save", "kind": "main"}]}
    ]"#;
    let (mut visual, code) = page(cx, secret);
    types(&mut visual, "abc");
    assert_eq!(role_of(&mut visual, "Key"), Some(Role::PasswordInput));
    let shown = testing::element(&mut visual, "Key").and_then(|key| key.value().map(str::to_owned));
    assert!(shown.is_none_or(|shown| !shown.contains("abc")));
    press(&mut visual, "enter");
    assert_eq!(held("key", &code), Held::Text("abc".into()));
}

#[gpui_kit::test]
fn what_is_wrong_with_a_field_stands_there_until_it_is_another(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let hint = r#""label": "Name", "hint": "Of the album","#;
    let hinted = FIELDS.replace(r#""label": "Name","#, hint);
    let (mut visual, code) = page(cx, &hinted);
    assert_eq!(
        label_of(&mut visual, "plugin-hint-name").as_deref(),
        Some("Of the album")
    );
    let wrong = hinted.replace(hint, &format!(r#"{hint} "wrong": "There is one","#));
    code.shows(&wrong, &mut visual);
    let said = by_id(&mut visual, "plugin-wrong-name");
    assert_eq!((said.label(), said.role()), (Some("There is one"), Some(Role::Alert)));
    assert_eq!(label_of(&mut visual, "plugin-hint-name"), None);
    types(&mut visual, "b");
    assert_eq!(label_of(&mut visual, "plugin-wrong-name"), None);
    code.shows(&wrong, &mut visual);
    assert_eq!(
        label_of(&mut visual, "plugin-wrong-name").as_deref(),
        Some("There is one")
    );
}

/// What a person typed isn't lost to what the plugin says again.
#[gpui_kit::test]
fn what_was_filled_in_stays_unless_the_plugin_says_something_new(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FIELDS);
    types(&mut visual, "bc");
    code.shows(FIELDS, &mut visual);
    types(&mut visual, "d");
    press(&mut visual, "enter");
    assert_eq!(
        held("name", &code),
        Held::Text("abcd".into()),
        "and the caret where it was"
    );
    go_on(&code, &mut visual);
    code.shows(&FIELDS.replace(r#""value": "a""#, r#""value": "x""#), &mut visual);
    press(&mut visual, "enter");
    assert_eq!(held("name", &code), Held::Text("x".into()));
}

#[gpui_kit::test]
fn a_number_stays_between_its_ends_and_can_be_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let number = r#"[{"form": [{"id": "n", "kind": "number", "value": 5, "min": 1, "max": 10}]},
        {"buttons": [{"label": "Go", "press": "go", "kind": "main"}]}]"#;
    let (mut visual, code) = page(cx, number);
    for (typed, is) in [("20", Some(10.)), ("7", Some(7.)), ("", None), ("x", None)] {
        press(&mut visual, "ctrl-a");
        press(&mut visual, "backspace");
        types(&mut visual, typed);
        press(&mut visual, "enter");
        assert_eq!(held("n", &code), Held::Number(is), "{typed}");
        go_on(&code, &mut visual);
    }
}

/// Enter begins the next line there.
#[gpui_kit::test]
fn ctrl_and_enter_in_a_box_of_several_lines_press_the_main_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let lines = r#"[{"form": [{"id": "t", "kind": "text", "lines": 3}]},
        {"buttons": [{"label": "Go", "press": "go", "kind": "main"}]}]"#;
    let (mut visual, code) = page(cx, lines);
    types(&mut visual, "a");
    press(&mut visual, "enter");
    types(&mut visual, "b");
    assert_eq!(code.pressed(), [""; 0]);
    press(&mut visual, "ctrl-enter");
    assert_eq!(held("t", &code), Held::Text("a\nb".into()));
}

#[gpui_kit::test]
fn a_slider_goes_by_mouse_and_by_keys(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for is_rtl in [false, true] {
        let (mut visual, code) = chosen(cx);
        testing::set_rtl(is_rtl);
        code.shows_first(FIELDS, &mut visual);
        let slider = "plugin-field-quality";
        let track = by_id(&mut visual, slider).bounds();
        press_at(&mut visual, track.center(), 1);
        assert_eq!(by_id(&mut visual, slider).value(), Some("50%"));
        let (more, less) = if is_rtl { ("left", "right") } else { ("right", "left") };
        for (key, at) in [
            (more, "51%"),
            ("up", "52%"),
            (less, "51%"),
            ("pageup", "61%"),
            ("end", "100%"),
            ("home", "0%"),
        ] {
            press(&mut visual, key);
            assert_eq!(by_id(&mut visual, slider).value(), Some(at), "{key}, {is_rtl}");
        }
        // Held, it follows the pointer past its end.
        let (left, none) = (MouseButton::Left, Modifiers::none());
        visual.simulate_mouse_down(track.center(), left, none);
        frames(&mut visual);
        let past = point(track.right() + px(200.), track.top());
        visual.simulate_mouse_move(past, left, none);
        visual.simulate_mouse_up(past, left, none);
        let end = if is_rtl { "0%" } else { "100%" };
        assert_eq!(by_id(&mut visual, slider).value(), Some(end));
        visual.simulate_mouse_move(track.center(), None, none);
        assert_eq!(by_id(&mut visual, slider).value(), Some(end), "it was let go");
        press(&mut visual, "escape");
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_choice_and_a_switch_are_one_click(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FIELDS);
    testing::click_label(&mut visual, "webp");
    // Its label is a part of the switch.
    click(&mut visual, "plugin-label-keep");
    click(&mut visual, "plugin-button-1-0");
    assert_eq!(held("as", &code), Held::Text("webp".into()));
    assert_eq!(held("keep", &code), Held::Switch(false));
}

const CHANGES: &str = r#"[{"form": [{"id": "name", "kind": "text", "change": "look"}]},
    {"buttons": [{"label": "Go", "press": "go", "kind": "main"}]}]"#;

/// Whoever types is faster than a plugin looks something up.
#[gpui_kit::test]
fn while_a_change_is_looked_at_only_the_newest_waits(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, CHANGES);
    for letter in ["a", "b", "c"] {
        types(&mut visual, letter);
    }
    assert_eq!(
        (code.pressed(), held("name", &code)),
        (vec!["look".into()], Held::Text("a".into()))
    );
    code.shows(
        &CHANGES.replace(r#""kind": "text""#, r#""kind": "text", "value": "a""#),
        &mut visual,
    );
    code.ends(Ok(()), &mut visual);
    assert_eq!(code.pressed(), ["look", "look"]);
    assert_eq!(
        held("name", &code),
        Held::Text("abc".into()),
        "what it says of the first is too old"
    );
    code.ends(Ok(()), &mut visual);
    assert_eq!(code.pressed(), ["look", "look"]);
}

const TWO: &str = r#"[{"form": [{"id": "name", "kind": "text", "change": "look"},
    {"id": "by", "kind": "text", "value": "me", "change": "look"}]}]"#;

/// Something else than the person can change the page too, such as their agent.
#[gpui_kit::test]
fn while_a_change_waits_all_other_fields_are_as_the_plugin_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TWO);
    for letter in ["a", "b"] {
        types(&mut visual, letter);
    }
    code.shows(&TWO.replace(r#""me""#, r#""you""#), &mut visual);
    code.ends(Ok(()), &mut visual);
    assert_eq!(code.pressed(), ["look", "look"]);
    assert_eq!(held("name", &code), Held::Text("ab".into()));
    assert_eq!(held("by", &code), Held::Text("you".into()));
}

#[gpui_kit::test]
fn a_press_ends_what_looks_at_a_change(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, CHANGES);
    types(&mut visual, "a");
    types(&mut visual, "b");
    press(&mut visual, "enter");
    assert_eq!(code.pressed(), ["look", "go"]);
    code.ends(Ok(()), &mut visual);
    assert_eq!(code.pressed(), ["look", "go"], "it had what was typed");
}

/// Longer lists of choices open.
#[gpui_kit::test]
fn many_choices_are_a_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let of: Vec<_> = (1..=8).map(|n| format!(r#""Choice {n}""#)).collect();
    let json = format!(
        r#"[{{"form": [{{"id": "c", "label": "Which", "kind": "choice", "value": "Choice 2", "of": [{}]}}]}},
            {{"buttons": [{{"label": "Go", "press": "go", "kind": "main"}}]}}]"#,
        of.join(",")
    );
    let (mut visual, code) = page(cx, &json);
    click(&mut visual, "plugin-field-c");
    for key in ["down", "down", "enter"] {
        press(&mut visual, key);
    }
    click(&mut visual, "plugin-button-1-0");
    assert_eq!(held("c", &code), Held::Text("Choice 4".into()));
}

#[gpui_kit::test]
fn a_field_that_is_off_is_left_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let off = r#"[{"form": [
        {"id": "keep", "label": "Keep", "kind": "switch", "value": true, "off": true},
        {"id": "size", "label": "Size", "kind": "slider", "value": 10, "min": 0, "max": 100, "off": true}
    ]}, {"buttons": [{"label": "Go", "press": "go", "kind": "main"}]}]"#;
    let (mut visual, code) = page(cx, off);
    click(&mut visual, "plugin-label-keep");
    let track = by_id(&mut visual, "plugin-field-size").bounds();
    press_at(&mut visual, track.center(), 1);
    click(&mut visual, "plugin-button-1-0");
    assert_eq!(held("keep", &code), Held::Switch(true));
    assert_eq!(held("size", &code), Held::Number(Some(10.)));
}

const TAKES_BACK: &str = r#"[
    {"form": [{"id": "by", "label": "By", "kind": "text", "value": ""}]},
    {"buttons": [
        {"label": "Move", "press": "move", "kind": "main"},
        {"label": "Undo", "press": "undo", "keys": "Ctrl+Z"},
        {"label": "Redo", "press": "redo", "keys": "Ctrl+Y"}
    ]}
]"#;

/// The first box has the keyboard when a page opens and keeps it, so the page's own Undo is to be reached from there.
#[gpui_kit::test]
fn ctrl_z_in_a_box_takes_back_what_was_done_last(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TAKES_BACK);
    let typed = |cx: &mut VisualTestContext| testing::element(cx, "By").and_then(|by| by.value().map(str::to_owned));
    types(&mut visual, "1");
    click(&mut visual, "plugin-button-1-0");
    go_on(&code, &mut visual);
    types(&mut visual, "2");
    press(&mut visual, "ctrl-z");
    assert_eq!(code.pressed(), ["move"], "the typing was last");
    press(&mut visual, "ctrl-y");
    assert_eq!(typed(&mut visual).as_deref(), Some("12"));
    press(&mut visual, "enter");
    go_on(&code, &mut visual);
    for (key, pressed) in [("ctrl-z", "undo"), ("ctrl-z", "undo"), ("ctrl-y", "redo")] {
        press(&mut visual, key);
        assert_eq!(code.pressed().last().map(String::as_str), Some(pressed));
        assert_eq!(typed(&mut visual).as_deref(), Some("12"), "{key} left the box alone");
        go_on(&code, &mut visual);
    }
    assert_eq!(code.pressed(), ["move", "move", "undo", "undo", "redo"]);
}

#[gpui_kit::test]
fn ctrl_z_in_a_box_without_typing_presses_the_page_s_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, TAKES_BACK);
    press(&mut visual, "ctrl-z");
    assert_eq!(code.pressed(), ["undo"]);
}

/// With nothing for the page to take back, the box has the keys as everywhere else.
#[gpui_kit::test]
fn ctrl_z_is_the_box_s_while_the_page_s_undo_is_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let off = TAKES_BACK.replace(r#""keys": "Ctrl+Z""#, r#""keys": "Ctrl+Z", "off": true"#);
    let (mut visual, code) = page(cx, &off);
    types(&mut visual, "1");
    press(&mut visual, "enter");
    go_on(&code, &mut visual);
    press(&mut visual, "ctrl-z");
    let typed = testing::element(&mut visual, "By").and_then(|by| by.value().map(str::to_owned));
    assert_eq!(typed.unwrap_or_default(), "");
    assert_eq!(code.pressed(), ["move"]);
}
