//! Tests of Settings → Right-click menu: a command added, edited, moved, switched off and taken out through the
//! page, what is refused, what is kept when, the keyboard and the mirrored layout.

use super::tests::*;
use super::*;
use crate::testing;
use glint_model::custom::{CustomCommand, Kinds, MOST_COMMANDS, Repeat, Scope};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestAppContext, VisualTestContext};

const ADD: &str = "settings-button-command-add";
const UNDO: &str = "settings-button-command-undo";

/// Settings on the Files page, with a command for each of `labels`: "cmd-1", "cmd-2"…
fn open_commands(cx: &mut TestAppContext, labels: &[&str]) -> (VisualTestContext, Entity<SettingsView>) {
    let (mut visual, view) = open_settings(cx, &Arc::new(Fake::new()), None);
    let command = |(at, label): (usize, &&str)| CustomCommand {
        id: format!("cmd-{}", at + 1),
        label: (*label).to_string(),
        program: "wt.exe".to_string(),
        args: vec!["-d".to_string(), "{folder}".to_string()],
        ..CustomCommand::default()
    };
    let commands: Vec<CustomCommand> = labels.iter().enumerate().map(command).collect();
    visual.update(|window, cx| {
        state::update(cx, |settings| settings.custom_commands = commands);
        // Focus events (and so blur) only reach an active window.
        window.activate_window();
    });
    go_to(&mut visual, "context-menu");
    settle(&mut visual, |_| true);
    (visual, view)
}

/// Presses the button that adds a command, which is over the others: at the page's top.
fn add(cx: &mut VisualTestContext) {
    go_to(cx, "context-menu");
    click(cx, ADD);
}

fn commands(cx: &mut VisualTestContext) -> Vec<CustomCommand> {
    settings(cx).custom_commands
}

fn labels(cx: &mut VisualTestContext) -> Vec<String> {
    commands(cx).into_iter().map(|command| command.label).collect()
}

/// The boxes of command `id`, its name's and its command line's, while it is being edited.
fn boxes(cx: &mut VisualTestContext, view: &Entity<SettingsView>, id: &str) -> Option<[Entity<InputState>; 2]> {
    cx.update(|_, cx| view.read(cx).custom_menu.read(cx).boxes(id))
}

fn text_of(cx: &mut VisualTestContext, input: &Entity<InputState>) -> String {
    cx.update(|_, cx| input.read(cx).value().to_string())
}

fn settings_open(cx: &mut VisualTestContext) -> bool {
    cx.update(WindowExt::has_active_dialog)
}

/// Types `text` into a box that has been drawn with the keyboard in it, as every box has before a person types: until
/// then, nobody hears that it is left.
fn type_in(cx: &mut VisualTestContext, input: &Entity<InputState>, text: &str) {
    cx.update(|window, cx| input.update(cx, |input, cx| input.focus(window, cx)));
    frame(cx);
    cx.run_until_parked();
    type_into(cx, input, text);
}

#[gpui_kit::test]
fn a_command_is_added_and_made_into_another_through_its_boxes_and_choices(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_commands(cx, &[]);
    assert_eq!(role_of(&mut visual, "Right-click menu"), Some(Role::Heading));
    add(&mut visual);
    assert_eq!(labels(&mut visual), ["New command"]);
    let [name, line] = boxes(&mut visual, &view, "cmd-1").expect("a new command is opened");
    assert!(
        visual.update(|window, cx| name.read(cx).focus_handle(cx).is_focused(window)),
        "its name is ready to be typed"
    );
    assert_eq!(text_of(&mut visual, &line), "wt.exe -d {folder}");
    visual.update(|window, cx| window.input("Open in Terminal", cx));
    testing::press(&mut visual, "enter");
    assert_eq!(labels(&mut visual), ["Open in Terminal"], "Enter keeps the name");
    type_in(&mut visual, &name, "Open in  Windows Terminal ");
    leave(&mut visual, &view);
    assert_eq!(
        labels(&mut visual),
        ["Open in Windows Terminal"],
        "and so does leaving it"
    );
    type_in(
        &mut visual,
        &line,
        r#"  "C:\Program Files\wt.exe"  -w 0 nt -d "{folder}" "#,
    );
    leave(&mut visual, &view);
    let now = commands(&mut visual).remove(0);
    assert_eq!(
        (now.program.as_str(), now.args.as_slice()),
        (
            r"C:\Program Files\wt.exe",
            ["-w", "0", "nt", "-d", "{folder}"].map(str::to_string).as_slice()
        ),
        "leaving the box keeps the command line"
    );
    assert_eq!(
        text_of(&mut visual, &line),
        r#""C:\Program Files\wt.exe" -w 0 nt -d {folder}"#,
        "the box shows it as it is kept"
    );

    let kinds = "settings-choice-command-kinds-cmd-1";
    click(&mut visual, "settings-choice-command-scope-cmd-1-2");
    assert_eq!(commands(&mut visual)[0].scope, Scope::Folders);
    assert!(!testing::has_id(&mut visual, kinds), "empty space has no kind of items");
    click(&mut visual, "settings-choice-command-scope-cmd-1-1");
    click(&mut visual, "settings-choice-command-kinds-cmd-1-1");
    click(&mut visual, "settings-choice-command-repeat-cmd-1-1");
    click(&mut visual, "settings-button-command-icon-cmd-1-code");
    let now = commands(&mut visual).remove(0);
    assert_eq!(
        (now.scope, now.kinds, now.repeat, now.icon.as_deref()),
        (Scope::Items, Kinds::Files, Repeat::Each, Some("code"))
    );
    click(&mut visual, "settings-button-command-done-cmd-1");
    assert!(boxes(&mut visual, &view, "cmd-1").is_none() && !testing::has_id(&mut visual, kinds));
    assert_eq!(
        label_of(&mut visual, "settings-commandrow-cmd-1").as_deref(),
        Some("Open in Windows Terminal")
    );
}

/// Another window comes to the front, to copy something from it: the box is left, but not by the person.
#[gpui_kit::test]
fn a_half_typed_line_waits_while_another_window_is_in_front(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_commands(cx, &["One"]);
    let before = commands(&mut visual);
    click(&mut visual, "settings-button-command-edit-cmd-1");
    let [_, line] = boxes(&mut visual, &view, "cmd-1").expect("its boxes");
    type_in(&mut visual, &line, "wt.exe -d {folder} -p ");
    visual.deactivate_window();
    frame(&mut visual);
    visual.run_until_parked();
    assert_eq!(commands(&mut visual), before);
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    frame(&mut visual);
    visual.update(|window, cx| window.input("Ubuntu", cx));
    assert_eq!(text_of(&mut visual, &line), "wt.exe -d {folder} -p Ubuntu");
    leave(&mut visual, &view);
    assert_eq!(commands(&mut visual)[0].args, ["-d", "{folder}", "-p", "Ubuntu"]);
}

#[gpui_kit::test]
fn a_text_that_cant_be_kept_says_why_and_escape_drops_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_commands(cx, &["One", "Two"]);
    let before = commands(&mut visual);
    click(&mut visual, "settings-button-command-edit-cmd-2");
    let [name, line] = boxes(&mut visual, &view, "cmd-2").expect("its boxes");
    type_into(&mut visual, &line, "wt.exe -d {fodler}");
    testing::press(&mut visual, "enter");
    let unknown = "Glint doesn't know {fodler}. Double its braces to keep it as it is.";
    assert_eq!(role_of(&mut visual, unknown), Some(Role::Alert));
    type_into(&mut visual, &name, "ONE");
    click(&mut visual, "settings-button-command-done-cmd-2");
    assert_eq!(
        role_of(&mut visual, "Another command is called that"),
        Some(Role::Alert)
    );
    assert!(boxes(&mut visual, &view, "cmd-2").is_some(), "it stays open to say so");
    assert_eq!(commands(&mut visual), before, "nothing was changed");

    // Escape drops what is typed, then closes the boxes, then Settings: the keyboard is never left nowhere.
    visual.update(|window, cx| name.update(cx, |input, cx| input.focus(window, cx)));
    testing::press(&mut visual, "escape");
    assert_eq!(text_of(&mut visual, &name), "Two");
    assert_eq!(text_of(&mut visual, &line), "wt.exe -d {folder}");
    assert!(!has(&mut visual, unknown) && !has(&mut visual, "Another command is called that"));
    testing::press(&mut visual, "escape");
    assert!(boxes(&mut visual, &view, "cmd-2").is_none() && settings_open(&mut visual));
    testing::press(&mut visual, "escape");
    assert!(!settings_open(&mut visual));
    assert_eq!(commands(&mut visual), before);
}

#[gpui_kit::test]
fn commands_are_moved_switched_off_taken_out_and_put_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_commands(cx, &["One", "Two", "Three"]);
    assert_eq!(disabled(&mut visual, "settings-button-command-up-cmd-1"), Some(true));
    assert_eq!(disabled(&mut visual, "settings-button-command-down-cmd-3"), Some(true));
    click(&mut visual, "settings-button-command-down-cmd-1");
    click(&mut visual, "settings-button-command-up-cmd-3");
    assert_eq!(labels(&mut visual), ["Two", "Three", "One"]);
    assert_eq!(role_of(&mut visual, "Show “Three”"), Some(Role::Switch));
    click(&mut visual, "settings-switch-command-cmd-3");
    let on: Vec<bool> = commands(&mut visual).iter().map(|command| command.enabled).collect();
    assert_eq!(on, [true, false, true]);
    let before = commands(&mut visual);
    click(&mut visual, "settings-button-command-remove-cmd-3");
    assert_eq!(labels(&mut visual), ["Two", "One"]);
    assert_eq!(role_of(&mut visual, "Removed “Three”"), Some(Role::Status));
    click(&mut visual, UNDO);
    assert_eq!(commands(&mut visual), before, "back where it was, as it was");
    assert!(!testing::has_id(&mut visual, UNDO));
    for id in ["cmd-1", "cmd-2", "cmd-3"] {
        click(&mut visual, &format!("settings-button-command-remove-{id}"));
    }
    assert_eq!(commands(&mut visual), []);
    assert!(
        has(&mut visual, "Removed “Three”"),
        "the last one taken out is the one to put back"
    );
    visual.update(|_, cx| state::update(cx, |settings| settings.custom_commands = before));
    assert!(!testing::has_id(&mut visual, UNDO), "it came back another way");
    testing::press(&mut visual, "escape");
    assert!(!settings_open(&mut visual), "the keyboard is still in Settings");
}

#[gpui_kit::test]
fn a_command_taken_out_comes_back_with_what_was_typed_and_under_a_name_of_its_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_commands(cx, &["One", "Two"]);
    click(&mut visual, "settings-button-command-edit-cmd-2");
    let [name, line] = boxes(&mut visual, &view, "cmd-2").expect("its boxes");
    type_in(&mut visual, &name, "New command");
    type_in(&mut visual, &line, "code {folder}");
    click(&mut visual, "settings-button-command-remove-cmd-2");
    // The new one has the place, the id and the name of the one taken out.
    add(&mut visual);
    assert_eq!(labels(&mut visual), ["One", "New command"]);
    visual.update(|_, cx| view.read(cx).scroll_by(px(-4000.)));
    click(&mut visual, UNDO);
    let now: Vec<_> = commands(&mut visual)
        .into_iter()
        .map(|command| (command.id, command.label, command.program))
        .collect();
    let back = ("cmd-3", "New command 2", "code");
    assert_eq!(
        now[1..],
        [back, ("cmd-2", "New command", "wt.exe")].map(|(id, label, program)| (
            id.into(),
            label.into(),
            program.into()
        ))
    );
    testing::press(&mut visual, "escape");
    assert!(!settings_open(&mut visual), "the keyboard is still in Settings");
}

#[gpui_kit::test]
fn the_keyboard_stays_in_settings_when_the_command_it_is_in_goes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_commands(cx, &["One", "Two"]);
    click(&mut visual, "settings-button-command-edit-cmd-1");
    let [name, _] = boxes(&mut visual, &view, "cmd-1").expect("its boxes");
    type_in(&mut visual, &name, "First");
    click(&mut visual, "settings-button-command-remove-cmd-1");
    testing::press(&mut visual, "escape");
    assert!(!settings_open(&mut visual));
}

#[gpui_kit::test]
fn what_is_typed_is_kept_when_settings_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_commands(cx, &["One", "Two"]);
    click(&mut visual, "settings-button-command-edit-cmd-1");
    click(&mut visual, "settings-button-command-edit-cmd-2");
    let [first, _] = boxes(&mut visual, &view, "cmd-1").expect("both are open");
    let [second, line] = boxes(&mut visual, &view, "cmd-2").expect("both are open");
    type_into(&mut visual, &first, "First");
    type_into(&mut visual, &second, "Second");
    type_into(&mut visual, &line, "wt.exe {");
    drop((first, second, line, view));
    visual.update(WindowExt::close_dialog);
    visual.run_until_parked();
    assert_eq!(labels(&mut visual), ["First", "Second"]);
    assert_eq!(commands(&mut visual)[1].args, ["{"]);
}

#[gpui_kit::test]
fn what_is_typed_is_kept_when_the_window_closes_under_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_commands(cx, &["One"]);
    click(&mut visual, "settings-button-command-edit-cmd-1");
    let [name, _] = boxes(&mut visual, &view, "cmd-1").expect("its boxes");
    type_into(&mut visual, &name, "First");
    drop((name, view));
    visual.update(|window, _| window.remove_window());
    cx.run_until_parked();
    cx.update(|cx| assert_eq!(state::settings(cx).custom_commands[0].label, "First"));
}

#[gpui_kit::test]
fn the_boxes_follow_a_change_from_elsewhere_and_close_with_their_command(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_commands(cx, &["One", "Two"]);
    click(&mut visual, "settings-button-command-edit-cmd-1");
    let [name, line] = boxes(&mut visual, &view, "cmd-1").expect("its boxes");
    type_into(&mut visual, &name, "Being typed");
    visual.update(|_, cx| state::update(cx, |settings| settings.custom_commands[0].program = "code".to_string()));
    frame(&mut visual);
    assert_eq!(text_of(&mut visual, &line), "code -d {folder}");
    assert_eq!(text_of(&mut visual, &name), "Being typed");
    visual.update(|_, cx| state::update(cx, |settings| settings.custom_commands.clear()));
    frame(&mut visual);
    assert!(boxes(&mut visual, &view, "cmd-1").is_none());
    assert!(
        commands(&mut visual).is_empty(),
        "what was being typed doesn't bring it back"
    );
}

#[gpui_kit::test]
fn there_is_room_for_fifty_and_then_adding_is_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_commands(cx, &["Many"; MOST_COMMANDS]);
    assert_eq!(disabled(&mut visual, ADD), Some(true));
    click(&mut visual, "settings-button-command-remove-cmd-1");
    assert_eq!(disabled(&mut visual, ADD), Some(false));
    assert!(testing::has_id(&mut visual, UNDO) && !has(&mut visual, "50 commands at most"));
    add(&mut visual);
    assert_eq!(commands(&mut visual).len(), MOST_COMMANDS);
    assert_eq!(disabled(&mut visual, ADD), Some(true));
    assert!(has(&mut visual, "50 commands at most"));
    assert!(!testing::has_id(&mut visual, UNDO), "there is no room to put one back");
}

/// Whether the row of command `id` shows whole, or from its top down where it is taller than the page.
fn shows(cx: &mut VisualTestContext, id: &str) -> bool {
    let id = SharedString::from(format!("settings-commandrow-{id}"));
    // The page is scrolled once the row has been drawn: the frame after shows it.
    for _ in 0..2 {
        frame(cx);
        cx.run_until_parked();
    }
    let (page, row) = cx.update(|window, _| (window.find("settings-body").bounds(), window.find(id).bounds()));
    row.top() >= page.top() && (row.bottom() <= page.bottom() || row.top() < page.top() + px(1.))
}

#[gpui_kit::test]
fn a_command_whose_boxes_open_or_close_is_in_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_commands(cx, &["One"; 12]);
    click(&mut visual, "settings-button-command-edit-cmd-12");
    assert!(shows(&mut visual, "cmd-12"), "opened at the bottom of the page");
    click(&mut visual, "settings-button-command-done-cmd-12");
    assert!(shows(&mut visual, "cmd-12"), "closed from its end");
    add(&mut visual);
    assert!(shows(&mut visual, "cmd-13"), "added under the others");
}

#[gpui_kit::test]
fn a_row_mirrors_and_nothing_in_it_overlaps(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_commands(cx, &["افتح في الطرفية", "Two"]);
    testing::set_rtl(true);
    visual.update(|_, cx| cx.refresh_windows());
    visual.run_until_parked();
    reveal(&mut visual, &view, "settings-commandrow-cmd-1");
    let (row, places) = visual.update(|window, cx| {
        window.render_frame(cx);
        let places = [
            "settings-switch-command-cmd-1",
            "settings-button-command-up-cmd-1",
            "settings-button-command-down-cmd-1",
            "settings-button-command-edit-cmd-1",
            "settings-button-command-remove-cmd-1",
        ]
        .map(|id| window.find(id).bounds());
        (window.find("settings-commandrow-cmd-1").bounds(), places)
    });
    testing::set_rtl(false);
    assert!(
        places.windows(2).all(|pair| pair[1].right() <= pair[0].left()),
        "each is to the left of the one before: {places:?}"
    );
    assert!(
        places[0].right() < row.right() && places[4].left() >= row.left(),
        "{row:?}"
    );
}
