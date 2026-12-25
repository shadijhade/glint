//! Escape on a plugin's page: a button can have it, and else it closes the dialog.

use super::*;
use crate::testing::press;
use gpui_kit::Role;
use gpui_kit::test::TestQueryExt as _;

/// A page with these `buttons`, and something of each kind that can have the keyboard: a field, more choices than stand
/// beside one another, a table and tiles.
fn page_with(buttons: &str) -> String {
    let choices: Vec<_> = (1..=20).map(|n| format!(r#""Choice {n}""#)).collect();
    format!(
        r#"{{"title": "Rows", "blocks": [
            {{"form": [
                {{"id": "name", "label": "Name", "kind": "text", "value": "a"}},
                {{"id": "which", "label": "Which", "kind": "choice", "value": "Choice 2", "of": [{}]}}
            ]}},
            {{"id": "rows", "table": {{"columns": ["Name"], "rows": [["a.txt"], ["b.txt"]]}}}},
            {{"id": "pages", "tiles": {{"each": [{{"title": "Page 1"}}], "open": "open"}}}},
            {{"buttons": [{buttons}]}}
        ]}}"#,
        choices.join(",")
    )
}

const BACK: &str = r#"{"label": "Back", "press": "back", "keys": "Escape"}, {"label": "Go on", "press": "go"}"#;
const GO_ON: &str = r#"{"label": "Go on", "press": "go"}"#;

/// The roles of what the keyboard goes to with Tab on such a page.
const WITH_KEYBOARD: [Role; 5] = [Role::TextInput, Role::ComboBox, Role::Grid, Role::ListBox, Role::Button];

/// Goes to what has this `role` with Tab.
fn goes_to(cx: &mut VisualTestContext, role: Role) {
    let gets_there = (0..12).any(|_| {
        press(cx, "tab");
        cx.update(|window, _| {
            let each = window.find_all_by_role(role);
            each.iter().any(|element| element.focused() == Some(true))
        })
    });
    assert!(gets_there, "Tab goes to a {role:?}");
}

#[gpui_kit::test]
fn escape_presses_the_button_that_has_it_wherever_the_keyboard_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, &page_with(BACK));
    for (before, role) in WITH_KEYBOARD.into_iter().enumerate() {
        goes_to(&mut visual, role);
        press(&mut visual, "escape");
        assert!(is_open(&mut visual), "{role:?}");
        assert_eq!(code.pressed(), vec!["back"; before + 1], "{role:?}");
        // While that runs, it is what Escape stops.
        press(&mut visual, "escape");
        assert_eq!(code.pressed().len(), before + 1, "{role:?}");
    }
}

#[gpui_kit::test]
fn escape_closes_the_dialog_at_once_where_no_button_has_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, fake) = window(cx, false);
    for role in WITH_KEYBOARD {
        choose_of(&mut visual, "pages", "Show");
        let code = fake.code();
        // The key is bound from then on, as the page before had a button with it.
        code.shows_first(&page_with(BACK), &mut visual);
        code.shows(&page_with(GO_ON), &mut visual);
        visual.executor().advance_clock(SETTLES);
        goes_to(&mut visual, role);
        press(&mut visual, "escape");
        assert!(!is_open(&mut visual), "{role:?}");
        assert_eq!(code.pressed(), Vec::<String>::new());
    }
}

/// A list of choices that is open has it first.
#[gpui_kit::test]
fn escape_closes_an_open_list_of_choices_before_anything_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, code) = page(cx, &page_with(BACK));
    goes_to(&mut visual, Role::ComboBox);
    let is_expanded = |cx: &mut VisualTestContext| {
        cx.update(|window, _| {
            let each = window.find_all_by_role(Role::ComboBox);
            each.iter().any(|element| element.expanded() == Some(true))
        })
    };
    press(&mut visual, "down");
    assert!(is_expanded(&mut visual));
    press(&mut visual, "escape");
    assert!(!is_expanded(&mut visual) && code.pressed().is_empty());
    press(&mut visual, "escape");
    assert_eq!(code.pressed(), ["back"]);
}
