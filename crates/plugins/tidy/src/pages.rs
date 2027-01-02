//! What the person sees of Tidy.

pub mod agent;
pub mod desk;
pub mod marks;
pub mod rules;
pub mod search;
pub mod workbench;

use crate::engine::kept::Desk;
use crate::engine::{Casing, Recipe, Shelves};
use glint_plugin::page::{Block, Button};
use glint_plugin::say;
use std::fmt;

/// What the page writes in the field for each of them.
macro_rules! written_by_id {
    ($($kind:ty),+) => {$(
        impl fmt::Display for $kind {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.id())
            }
        }
    )+};
}
written_by_id!(Recipe, Shelves, Casing);

/// How a folder on the desk is put in order.
fn way_of(desk: &Desk) -> String {
    if desk.by_rules {
        say!("Custom rules")
    } else {
        desk.recipe.label()
    }
}

/// Buttons side by side, each as wide as the others.
fn beside(buttons: Vec<Button>) -> Block {
    let each = buttons.into_iter().map(|button| vec![button.into()]);
    Block::Columns(each.collect())
}
