//! The menu a right-click opens in a text box: Windows' own, with Glint's words.

use crate::{i18n, t};
use gpui_kit::component::input::{Copy, Cut, InputContextMenuCapabilities, Paste, Redo, SelectAll, Undo};
use gpui_kit::component::native_menu::NativeMenu;
use gpui_kit::{Action, SharedString};

/// A row: what it says, whether it can be chosen now, and what it does.
struct Row {
    label: SharedString,
    enabled: bool,
    action: Box<dyn Action>,
}

impl Row {
    fn new(label: SharedString, enabled: bool, action: impl Action) -> Self {
        Self {
            label,
            enabled,
            action: Box::new(action),
        }
    }
}

/// The rows for a text box that `can` do these things, in groups. One that can't be typed in has only the rows that
/// leave its text as it is.
fn groups(can: InputContextMenuCapabilities) -> Vec<Vec<Row>> {
    let copy = Row::new(t!("Copy"), can.is_copyable(), Copy);
    let all = Row::new(t!("Select all"), true, SelectAll);
    if !can.is_editable() {
        return vec![vec![copy, all]];
    }
    vec![
        vec![
            Row::new(t!("Undo"), can.can_undo(), Undo),
            Row::new(t!("Redo"), can.can_redo(), Redo),
        ],
        vec![
            Row::new(t!("Cut"), can.is_copyable(), Cut),
            copy,
            // Also with nothing to paste: the clipboard isn't read before the person asks for it.
            Row::new(t!("Paste"), true, Paste),
        ],
        vec![all],
    ]
}

/// The menu of a text box that `can` do these things.
pub(super) fn of(can: InputContextMenuCapabilities) -> NativeMenu {
    let mut menu = NativeMenu::new().right_to_left(i18n::is_rtl());
    for (at, group) in groups(can).into_iter().enumerate() {
        if at > 0 {
            menu = menu.separator();
        }
        for row in group {
            menu = menu.menu_with_disabled(row.label, !row.enabled, row.action);
        }
    }
    menu
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;

    /// The rows that can be chosen, and all there are.
    fn rows(can: InputContextMenuCapabilities) -> (Vec<String>, Vec<String>) {
        let rows: Vec<Row> = groups(can).into_iter().flatten().collect();
        let named = |rows: &[&Row]| rows.iter().map(|row| row.label.to_string()).collect();
        let on: Vec<&Row> = rows.iter().filter(|row| row.enabled).collect();
        (named(&on), named(&rows.iter().collect::<Vec<_>>()))
    }

    #[test]
    fn a_box_offers_what_would_do_something_now() {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let box_ = InputContextMenuCapabilities::new();
        let all = ["Undo", "Redo", "Cut", "Copy", "Paste", "Select all"];
        assert_eq!(
            rows(box_),
            (
                vec!["Paste".into(), "Select all".into()],
                all.map(String::from).to_vec()
            )
        );
        let (on, _) = rows(box_.undo(true).selection(true));
        assert_eq!(on, ["Undo", "Cut", "Copy", "Paste", "Select all"]);
        let (on, _) = rows(box_.redo(true).selection(true).masked(true));
        assert_eq!(on, ["Redo", "Paste", "Select all"], "a password isn't copied");
    }

    #[test]
    fn a_text_that_cannot_be_changed_offers_only_to_copy() {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let text = InputContextMenuCapabilities::new()
            .readonly(true)
            .undo(true)
            .selection(true);
        assert_eq!(rows(text).1, ["Copy", "Select all"]);
        assert_eq!(rows(text.selection(false)).0, ["Select all"]);
    }
}
