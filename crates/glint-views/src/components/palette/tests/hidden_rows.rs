//! The rows that Settings hide from the right-click menus, which the palette finds all the same.

use super::super::commands::{self, Inputs, Run};
use crate::components::menus::{self, HiddenRow, MenuEvent};
use crate::kit::prelude::*;
use crate::testing;

fn row(label: &str, run: menus::Run) -> HiddenRow {
    HiddenRow {
        label: label.to_owned().into(),
        english: None,
        icon: IconName::Info,
        hint: None,
        run,
    }
}

#[test]
fn a_hidden_row_is_listed_once_and_only_when_something_is_typed() {
    let _guard = testing::lock();
    let hidden = vec![
        row("Compress to › photos.zip", menus::Run::Ask(MenuEvent::EditMenuRows)),
        // The palette has this one under a name of its own.
        row("Read it again", menus::Run::Command(menus::Command::Refresh)),
    ];
    let inputs = Inputs {
        hidden_rows: hidden.clone(),
        ..super::marks::inputs()
    };
    let listed = commands::actions_with(&inputs, &[]);
    let found: Vec<_> = listed.iter().filter(|c| matches!(c.run, Run::Row(_))).collect();
    let [compress] = found.as_slice() else {
        panic!("{:?}", found.iter().map(|c| &c.label).collect::<Vec<_>>())
    };
    assert_eq!(compress.label, hidden[0].label);
    assert!(compress.search_only);
}
