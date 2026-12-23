//! The page of a command whose plugin the person makes, and changes while it is open.

use super::*;
use crate::plugins::making::fake::{Fake as Maker, fake as maker, wrong};
use crate::testing::{by_id, click, frames, notices, press};
use glint_model::plugins::form::Held;
use glint_model::plugins::wire::Spot;

const FORM: &str = r#"[
    {"form": [{"id": "name", "label": "Name", "kind": "text", "value": "a"}]},
    {"buttons": [{"label": "Save", "press": "save", "kind": "main"}]}
]"#;

const TROUBLE: &str = "plugin-note-trouble";
const OLD: &str = "plugin-note-old";
const EDIT: &str = "plugin-edit";
const AGAIN: &str = "plugin-again";
const SAVE: &str = "plugin-button-1-0";

/// A window in which the person makes the plugin "pages", and has chosen its "Show".
fn chosen_of_own(cx: &mut TestAppContext) -> (VisualTestContext, Arc<Fake>, Arc<Maker>) {
    let (mut visual, fake) = window(cx, false);
    let pages = r#"{"name": "Seiten", "main": "main.js", "commands": [{"label": "Show", "call": "show"}]}"#;
    let maker = visual.update(|_, cx| maker("pages", pages, cx));
    visual.run_until_parked();
    choose_of(&mut visual, "pages", "Show");
    (visual, fake, maker)
}

fn runs(fake: &Fake) -> usize {
    lock(&fake.codes).len()
}

fn fault() -> (Spot, Stopped) {
    let spot = wrong("src/pages.ts", 3, "").spot().expect("a place in a file");
    (spot.clone(), Stopped::BrokenAt(spot, "rows is not defined".into()))
}

/// Whoever changes how a page looks has it before them, as far as they had come in it.
#[gpui_kit::test]
fn the_page_is_the_new_one_once_a_file_is_saved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake, maker) = chosen_of_own(cx);
    let before = fake.code();
    before.shows_first(FORM, &mut visual);
    types(&mut visual, "bc");
    maker.saves("pages", &mut visual);
    assert_eq!(runs(&fake), 2);
    assert!(
        before.is_over() && is_open(&mut visual),
        "what there was stays in sight"
    );
    let after = fake.code();
    after.shows_first(&FORM.replace("Save", "Keep"), &mut visual);
    assert_eq!(by_id(&mut visual, SAVE).label(), Some("Keep"));
    click(&mut visual, SAVE);
    let name = after.last().fields.remove("name");
    assert_eq!(name, Some(Held::Text("abc".into())), "as it was typed");
    assert_eq!(before.pressed(), [""; 0]);
}

/// While the new code has shown nothing, a press would go nowhere.
#[gpui_kit::test]
fn what_is_left_of_the_page_before_cannot_be_pressed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake, maker) = chosen_of_own(cx);
    fake.code().shows_first(FORM, &mut visual);
    maker.saves("pages", &mut visual);
    let after = fake.code();
    click(&mut visual, SAVE);
    press(&mut visual, "enter");
    assert_eq!(after.pressed(), [""; 0]);
    assert_ne!(by_id(&mut visual, SAVE).disabled(), Some(true), "most begin at once");
    visual.executor().advance_clock(Duration::from_millis(200));
    visual.run_until_parked();
    frames(&mut visual);
    assert_eq!(by_id(&mut visual, SAVE).disabled(), Some(true));
    after.shows_first(FORM, &mut visual);
    click(&mut visual, SAVE);
    assert_eq!(after.pressed(), ["save"]);
}

/// A command that has written a file would write another one.
#[gpui_kit::test]
fn what_would_be_done_twice_waits_for_a_press(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake, maker) = chosen_of_own(cx);
    let code = fake.code();
    code.shows_first(FORM, &mut visual);
    assert!(!has_id(&mut visual, AGAIN));
    code.has_acted.store(true, Ordering::Relaxed);
    maker.saves("pages", &mut visual);
    assert_eq!(runs(&fake), 1);
    assert!(has_id(&mut visual, OLD));
    assert_eq!(by_id(&mut visual, AGAIN).label(), Some("Run again"));
    click(&mut visual, SAVE);
    assert_eq!(code.pressed(), ["save"], "the code before goes on until then");
    code.ends(Ok(()), &mut visual);
    click(&mut visual, AGAIN);
    assert_eq!(runs(&fake), 2);
    fake.code().shows_first(FORM, &mut visual);
    assert!(!has_id(&mut visual, OLD) && !has_id(&mut visual, AGAIN));
}

#[gpui_kit::test]
fn a_fault_in_the_code_leaves_the_page_there_with_the_way_to_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake, maker) = chosen_of_own(cx);
    fake.code().shows_first(FORM, &mut visual);
    maker.saves("pages", &mut visual);
    let (spot, stopped) = fault();
    fake.code().says(Event::Over(Err(stopped)), &mut visual);
    let trouble = by_id(&mut visual, TROUBLE);
    assert_eq!(
        trouble.label(),
        Some("There is a fault in the plugin, in src/pages.ts, line 3: rows is not defined")
    );
    click(&mut visual, EDIT);
    assert_eq!(maker.edited(), [("pages".to_owned(), Some(spot))]);
    assert_eq!(by_id(&mut visual, AGAIN).label(), Some("Try again"));
    maker.saves("pages", &mut visual);
    fake.code().shows_first(FORM, &mut visual);
    assert!(!has_id(&mut visual, TROUBLE) && !has_id(&mut visual, EDIT));
}

/// Their next save has the command run again: there is nothing to choose once more in the menu.
#[gpui_kit::test]
fn a_command_that_breaks_before_it_shows_anything_waits_for_the_next_save(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake, maker) = chosen_of_own(cx);
    fake.code().says(Event::Over(Err(fault().1)), &mut visual);
    assert_eq!(notices(&mut visual), 0);
    assert!(is_open(&mut visual) && has_id(&mut visual, TROUBLE) && has_id(&mut visual, EDIT));
    maker.saves("pages", &mut visual);
    fake.code().shows_first(FORM, &mut visual);
    assert!(!has_id(&mut visual, TROUBLE) && has_id(&mut visual, SAVE));
    press(&mut visual, "escape");
    assert!(!is_open(&mut visual));
    maker.saves("pages", &mut visual);
    assert_eq!(runs(&fake), 2, "a closed page doesn't come back");
}

/// Who only uses a plugin can do nothing about its code.
#[gpui_kit::test]
fn nobody_else_is_led_into_the_code(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, FORM);
    click(&mut visual, SAVE);
    code.ends(Err(fault().1), &mut visual);
    assert!(has_id(&mut visual, TROUBLE) && !has_id(&mut visual, EDIT));
}
