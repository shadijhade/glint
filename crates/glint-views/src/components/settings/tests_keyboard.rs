//! Tests of Settings → Keyboard shortcuts: keys recorded, refused and taken from another command, put back, and found.

use super::tests::*;
use super::*;
use crate::{shortcuts, testing};
use glint_model::shortcuts::MOST_KEYS;
use gpui_kit::private::serde_json;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{TestAppContext, VisualTestContext};

const RECORDER: &str = "settings-shortcut-recorder";
const BACK: &str = "settings-shortcut-Back-0";
const OFFER: &str = "Ctrl+T runs “New tab” now. Press Enter to use it here.";

/// Settings on the page of the shortcuts, in a window that has the keyboard.
fn open_shortcuts(cx: &mut TestAppContext) -> VisualTestContext {
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    visual.update(|window, _| window.activate_window());
    go_to(&mut visual, "shortcuts");
    settle(&mut visual, |_| true);
    visual
}

fn is_open(cx: &mut VisualTestContext) -> bool {
    cx.update(WindowExt::has_active_dialog)
}

/// The keys that a command has now, as they are saved.
fn keys(command: &str) -> Vec<String> {
    let assigned = shortcuts::assigned();
    let command = assigned.iter().find(|assigned| assigned.command == command);
    let keys = &command.expect("a command").keys;
    keys.iter().map(ToString::to_string).collect()
}

/// Whether nothing but Glint's own keys is saved.
fn is_as_glint_has_them(cx: &mut VisualTestContext) -> bool {
    settings(cx).shortcuts.is_empty()
}

fn is_recording(cx: &mut VisualTestContext) -> bool {
    testing::has_id(cx, RECORDER)
}

/// A key goes down, or is still down and comes again.
fn goes_down(cx: &mut VisualTestContext, key: &'static str, is_held: bool) {
    frame(cx);
    cx.simulate_event(KeyDownEvent {
        keystroke: Keystroke::parse(key).expect("a key"),
        is_held,
        prefer_character_input: false,
    });
}

fn comes_up(cx: &mut VisualTestContext, key: &'static str) {
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse(key).expect("a key"),
    });
}

/// Types `words` into the box at the top of the page, after a press on it, in the place of what is there.
fn find(cx: &mut VisualTestContext, words: &str) {
    go_to(cx, "shortcuts");
    let at = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("Find a shortcut").bounds().center()
    });
    testing::press_at(cx, at, 1);
    testing::press(cx, "ctrl-a");
    cx.simulate_input(words);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn keys_pressed_after_a_press_on_a_commands_keys_take_their_place_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_shortcuts(cx);
    assert_eq!(label_of(&mut visual, BACK).as_deref(), Some("Back: Alt+Left"));
    click(&mut visual, BACK);
    assert_eq!(role_of(&mut visual, "Back: Press the new keys"), Some(Role::Group));
    assert_eq!(role_of(&mut visual, "Esc cancels"), Some(Role::Status));
    testing::press(&mut visual, "alt-a");
    assert_eq!(keys("Back"), ["Alt+A"]);
    assert!(!is_recording(&mut visual));
    assert_eq!(testing::heard(&mut visual), "Back: Alt+A, Button");
    // Beside them, more: from the button, by the keyboard.
    click(&mut visual, "settings-button-shortcut-add-Back");
    testing::press(&mut visual, "f9");
    assert_eq!(keys("Back"), ["Alt+A", "F9"]);
    assert_eq!(testing::heard(&mut visual), "Back: F9, Button");
    testing::press(&mut visual, "enter");
    assert!(is_recording(&mut visual), "Enter on the keys records others too");
    testing::press(&mut visual, "ctrl-alt-shift-home");
    assert_eq!(keys("Back"), ["Alt+A", "Ctrl+Alt+Shift+Home"]);
    let saved = visual.update(|_, cx| serde_json::to_string(&state::settings(cx).shortcuts).expect("settings"));
    assert_eq!(saved, r#"{"Back":["Alt+A","Ctrl+Alt+Shift+Home"]}"#);
    assert!(is_open(&mut visual));
}

#[gpui_kit::test]
fn keys_that_a_command_cant_have_are_refused_with_the_reason(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_shortcuts(cx);
    click(&mut visual, BACK);
    for (key, why) in [
        (
            "b",
            "Letters, digits and signs find a file by its name. Hold Ctrl or Alt with them.",
        ),
        ("down", "These keys move through the files. Hold Alt with them."),
        ("shift-tab", "Glint has these keys for moving around with the keyboard."),
        ("alt-f4", "Windows has these keys for itself."),
        ("cmd-e", "Windows has these keys for itself."),
    ] {
        testing::press(&mut visual, key);
        assert_eq!(role_of(&mut visual, why), Some(Role::Alert), "{key}");
        assert!(is_recording(&mut visual) && is_as_glint_has_them(&mut visual), "{key}");
    }
    // Its own keys end it. Beside them they are no others.
    testing::press(&mut visual, "alt-left");
    assert!(!is_recording(&mut visual) && is_as_glint_has_them(&mut visual));
    click(&mut visual, "settings-button-shortcut-add-Back");
    testing::press(&mut visual, "alt-left");
    assert_eq!(role_of(&mut visual, "It has these keys already"), Some(Role::Alert));
    testing::press(&mut visual, "escape");
    assert!(!is_recording(&mut visual) && is_open(&mut visual));
    assert!(is_as_glint_has_them(&mut visual));
    testing::press(&mut visual, "escape");
    assert!(!is_open(&mut visual), "the keyboard never left Settings");
}

#[gpui_kit::test]
fn keys_of_another_command_are_offered_and_not_just_taken(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_shortcuts(cx);
    click(&mut visual, BACK);
    testing::press(&mut visual, "ctrl-t");
    assert_eq!(role_of(&mut visual, OFFER), Some(Role::Alert));
    assert!(is_as_glint_has_them(&mut visual));
    click(&mut visual, "settings-button-shortcut-cancel");
    assert!(!is_recording(&mut visual) && is_as_glint_has_them(&mut visual));

    click(&mut visual, BACK);
    testing::press(&mut visual, "ctrl-t");
    testing::press(&mut visual, "enter");
    assert_eq!((keys("Back"), keys("NewTab")), (vec!["Ctrl+T".to_owned()], Vec::new()));
    // New tab gets its keys again, and they leave the command that they went to.
    find(&mut visual, "new tab");
    click(&mut visual, "settings-button-shortcut-reset-NewTab");
    assert_eq!((keys("Back"), keys("NewTab")), (Vec::new(), vec!["Ctrl+T".to_owned()]));

    find(&mut visual, "back");
    click(&mut visual, "settings-button-shortcut-add-Back");
    testing::press(&mut visual, "ctrl-t");
    click(&mut visual, "settings-button-shortcut-use");
    assert_eq!(keys("Back"), ["Ctrl+T"]);
}

/// Windows sends a key again and again while it is held.
#[gpui_kit::test]
fn a_key_that_is_held_is_one_press(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_shortcuts(cx);
    click(&mut visual, BACK);
    goes_down(&mut visual, "enter", false);
    let offer = "Enter runs “Open” now. Press Enter to use it here.";
    assert_eq!(role_of(&mut visual, offer), Some(Role::Alert));
    goes_down(&mut visual, "enter", true);
    assert!(is_as_glint_has_them(&mut visual), "it doesn't take its own offer");
    comes_up(&mut visual, "enter");
    testing::press(&mut visual, "enter");
    assert_eq!(keys("Back"), ["Enter"]);
    assert!(
        !is_recording(&mut visual),
        "nor does the key press the button it is on then"
    );

    click(&mut visual, BACK);
    goes_down(&mut visual, "escape", false);
    goes_down(&mut visual, "escape", true);
    assert!(
        !is_recording(&mut visual) && is_open(&mut visual),
        "Settings stays open"
    );
    comes_up(&mut visual, "escape");
    testing::press(&mut visual, "escape");
    assert!(!is_open(&mut visual));
}

#[gpui_kit::test]
fn delete_takes_keys_out_and_the_keyboard_goes_to_the_next_ones(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_shortcuts(cx);
    assert_eq!(keys("FocusAddress"), ["Ctrl+L", "Alt+D", "F4"]);
    click(&mut visual, "settings-shortcut-FocusAddress-1");
    click(&mut visual, "settings-button-shortcut-remove");
    assert_eq!(keys("FocusAddress"), ["Ctrl+L", "F4"]);
    assert_eq!(testing::heard(&mut visual), "Type a path: F4, Button");
    testing::press(&mut visual, "delete");
    assert_eq!(testing::heard(&mut visual), "Type a path: Ctrl+L, Button");
    testing::press(&mut visual, "backspace");
    assert_eq!(keys("FocusAddress"), Vec::<String>::new());
    assert_eq!(testing::heard(&mut visual), "Add keys to “Type a path”, Button");
    let reset = "settings-button-shortcut-reset-FocusAddress";
    assert_eq!(
        label_of(&mut visual, reset).as_deref(),
        Some("Reset to Ctrl+L, Alt+D and F4")
    );
    click(&mut visual, reset);
    assert!(is_as_glint_has_them(&mut visual) && !testing::has_id(&mut visual, reset));
    assert_eq!(testing::heard(&mut visual), "Type a path: Ctrl+L, Button");
}

#[gpui_kit::test]
fn a_command_has_room_for_six(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_shortcuts(cx);
    let add = "settings-button-shortcut-add-Back";
    for at in keys("Back").len()..MOST_KEYS {
        click(&mut visual, add);
        testing::press(&mut visual, &format!("ctrl-alt-shift-f{}", at + 1));
    }
    assert_eq!(keys("Back").len(), MOST_KEYS);
    assert!(!testing::has_id(&mut visual, add));
    testing::press(&mut visual, "delete");
    assert!(testing::has_id(&mut visual, add));
}

#[gpui_kit::test]
fn all_keys_go_back_to_glints_and_undo_brings_the_changed_ones_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_shortcuts(cx);
    let all = "settings-button-shortcuts-reset";
    assert!(!testing::has_id(&mut visual, all), "nothing to reset");
    click(&mut visual, BACK);
    testing::press(&mut visual, "alt-a");
    click(&mut visual, all);
    assert!(is_as_glint_has_them(&mut visual) && !testing::has_id(&mut visual, all));
    assert_eq!(keys("Back"), ["Alt+Left"]);
    press_notice(&mut visual, "settings-undo-shortcuts");
    assert_eq!(keys("Back"), ["Alt+A"]);
    testing::press(&mut visual, "escape");
    assert!(!is_open(&mut visual), "the keyboard never left Settings");
}

#[gpui_kit::test]
fn a_command_is_found_by_what_it_does_and_by_its_keys(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_shortcuts(cx);
    let (new_tab, quick) = ("settings-shortcutrow-NewTab", "settings-shortcutrow-quick-search");
    find(&mut visual, "alt+left");
    assert!(testing::has_id(&mut visual, BACK) && !testing::has_id(&mut visual, new_tab));
    // The row stays while the words do, though its keys aren't these any longer.
    click(&mut visual, BACK);
    testing::press(&mut visual, "f9");
    assert!(testing::has_id(&mut visual, BACK));
    find(&mut visual, "alt+left xyz");
    assert!(!testing::has_id(&mut visual, BACK));
    let nothing = "No shortcut has “alt+left xyz” in it";
    assert_eq!(role_of(&mut visual, nothing), Some(Role::Status));
    testing::press(&mut visual, "escape");
    assert!(
        testing::has_id(&mut visual, new_tab) && is_open(&mut visual),
        "Escape clears the box first"
    );
    find(&mut visual, "any app");
    assert_eq!(
        label_of(&mut visual, quick).as_deref(),
        Some("Quick search, from any app: Ctrl+Alt+F")
    );
    assert!(!testing::has_id(&mut visual, new_tab));
    click(&mut visual, "settings-button-shortcut-quick-search");
    assert!(testing::has_id(&mut visual, "settings-quick-search") && !testing::has_id(&mut visual, quick));
}

#[gpui_kit::test]
fn what_is_pressed_elsewhere_ends_it_and_is_heard_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_shortcuts(cx);
    let center = |cx: &mut VisualTestContext, id: &'static str| testing::by_id(cx, id).bounds().center();
    // One press ends the first command's and starts the other's, though the row under the first grew.
    click(&mut visual, BACK);
    let forward = center(&mut visual, "settings-shortcut-Forward-0");
    testing::press_at(&mut visual, forward, 1);
    assert_eq!(role_of(&mut visual, "Forward: Press the new keys"), Some(Role::Group));
    testing::press(&mut visual, "f9");
    assert_eq!(
        (keys("Back"), keys("Forward")),
        (vec!["Alt+Left".to_owned()], vec!["F9".to_owned()])
    );
    // In the box a letter is typed, and is no command's.
    click(&mut visual, BACK);
    find(&mut visual, "b");
    assert!(!is_recording(&mut visual));
    assert_eq!(keys("Back"), ["Alt+Left"]);
    // Another window's keys are its own.
    click(&mut visual, BACK);
    assert!(is_recording(&mut visual));
    visual.deactivate_window();
    frame(&mut visual);
    visual.run_until_parked();
    assert!(!is_recording(&mut visual));
}

/// There are more than a hundred rows, and no time to draw them all in a frame.
#[gpui_kit::test]
fn a_row_that_cant_be_seen_has_its_place_and_its_name_only(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_shortcuts(cx);
    let view = visual
        .update(|_, cx| cx.global::<Open>().0.upgrade())
        .expect("Settings");
    let (row, add) = ("settings-shortcutrow-NewTab", "settings-button-shortcut-add-NewTab");
    assert_eq!(label_of(&mut visual, row).as_deref(), Some("New tab: Ctrl+T"));
    assert!(!testing::has_id(&mut visual, add));
    let height = testing::by_id(&mut visual, row).bounds().size.height;
    reveal(&mut visual, &view, row);
    assert_eq!(label_of(&mut visual, row).as_deref(), Some("New tab"));
    assert!(testing::has_id(&mut visual, add) && !testing::has_id(&mut visual, BACK));
    assert_eq!(testing::by_id(&mut visual, row).bounds().size.height, height);
}

#[gpui_kit::test]
fn labels_go_by_the_names_a_person_gave_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_shortcuts(cx);
    let count = visual.update(|_, cx| {
        state::update(cx, |settings| {
            settings.labels.truncate(2);
            settings.labels[1].name = "To pay".to_owned();
        });
        state::settings(cx).labels.len()
    });
    assert_eq!(count, 2);
    find(&mut visual, "label");
    assert!(has(&mut visual, "Label: To pay") && has(&mut visual, "Label: To pay: Alt+2"));
    assert!(testing::has_id(&mut visual, "settings-shortcutrow-Label2"));
    assert!(
        !testing::has_id(&mut visual, "settings-shortcutrow-Label3"),
        "no label, no row"
    );
}

#[gpui_kit::test]
fn the_rows_are_mirrored_in_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open_shortcuts(cx);
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        visual.update(|window, _| window.refresh());
        let row = testing::by_id(&mut visual, "settings-shortcutrow-Back").bounds();
        let add = testing::by_id(&mut visual, "settings-button-shortcut-add-Back").bounds();
        let keys = testing::by_id(&mut visual, BACK).bounds();
        assert_eq!(add.center().x < row.center().x, rtl);
        assert_eq!(add.center().x < keys.center().x, rtl);
    }
    testing::set_rtl(false);
}
