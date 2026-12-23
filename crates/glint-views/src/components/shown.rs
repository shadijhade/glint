//! Which of a pane's views is on screen. The window keeps every view of a pane for its whole life, draws the one
//! named here, and only that one follows the pane's tab: a view kept out of sight opens no rename box, so it never
//! takes the keyboard from the one drawn.

use crate::components::{disk_usage, time_machine};
use crate::explorer;
use crate::kit::prelude::*;
use glint_model::store::ViewMode;

/// Which of a pane's views is on screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// This PC's drives and folders.
    ThisPc,
    /// A page that a plugin has for a tab.
    Plugin,
    /// The map of what fills the folder.
    DiskUsage,
    /// Time Machine's moments of the folder.
    TimeMachine,
    /// The tiles.
    Grid,
    /// The rows.
    List,
    /// The list between the folder above and the focused folder.
    Columns,
}

impl Shown {
    /// Whether this view draws the pane's list: the List view does, and the Columns view between its side columns.
    #[must_use]
    pub fn draws_list(self) -> bool {
        matches!(self, Shown::List | Shown::Columns)
    }
}

/// Which of `pane`'s views is on screen; None when the pane isn't shown (the second one, with one pane) or has no tab.
#[must_use]
pub fn shown_in(pane: usize, cx: &App) -> Option<Shown> {
    let explorer = explorer::explorer(cx);
    let explorer = explorer.read(cx);
    if !explorer.is_on_screen(pane) {
        return None;
    }
    let tab = explorer.pane_tab(pane)?;
    // A search of every drive is run from This PC: its results are rows, not the This PC page.
    Some(if tab.shows_this_pc() {
        Shown::ThisPc
    } else if tab.plugin_place().is_some() {
        Shown::Plugin
    } else if disk_usage::visible(cx, tab.id) {
        Shown::DiskUsage
    } else if time_machine::visible(cx, tab.id) {
        Shown::TimeMachine
    } else if tab.view == ViewMode::Grid {
        Shown::Grid
    } else if tab.view == ViewMode::Columns {
        Shown::Columns
    } else {
        Shown::List
    })
}
