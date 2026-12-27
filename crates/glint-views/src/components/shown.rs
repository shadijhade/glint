//! Which of a pane's views is on screen. The window keeps every view of a pane for its whole life, draws the one
//! named here, and only that one follows the pane's tab: a view kept out of sight opens no rename box, so it never
//! takes the keyboard from the one drawn. [`choose_view`] is how a person's choice of a view brings the files back.

use crate::components::{disk_usage, time_machine};
use crate::explorer::{self, LoadState, Tab, TabId};
use crate::kit::prelude::*;
use glint_model::grid::TileSize;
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
    /// The tiles: the grid's, or photos in their own shapes.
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
    } else if let Some(cover) = cover(tab.id, cx) {
        cover
    } else if tab.view.is_tiles() && !has_only_a_reason(tab) {
        Shown::Grid
    } else if tab.view == ViewMode::Columns {
        Shown::Columns
    } else {
        Shown::List
    })
}

/// What stands in the place of the files of `tab`: the map, Time Machine or nothing.
#[must_use]
pub fn cover(tab: TabId, cx: &App) -> Option<Shown> {
    if disk_usage::visible(cx, tab) {
        return Some(Shown::DiskUsage);
    }
    time_machine::visible(cx, tab).then_some(Shown::TimeMachine)
}

/// Has the files of the tab in front on screen: the map or Time Machine that it shows in their place goes.
pub fn show_files(cx: &mut App) {
    let tab = explorer::explorer(cx).read(cx).active_tab_id();
    disk_usage::set(cx, tab, false);
    time_machine::set(cx, tab, false);
}

/// Shows the files of the tab in front in `view`: a map or Time Machine it showed goes first.
pub fn choose_view(view: ViewMode, cx: &mut App) {
    show_files(cx);
    explorer::explorer(cx).update(cx, |e, cx| e.set_view(view, None, cx));
}

/// Shows the files of the tab in front as tiles of `size`: as photos if they are shown as photos already, or else as a grid.
pub fn choose_tiles(size: TileSize, cx: &mut App) {
    let explorer = explorer::explorer(cx);
    explorer.update(cx, |e, cx| e.set_tile_size(size, None, cx));
    let view = explorer.read(cx).active_tab().map(|tab| tab.view);
    choose_view(view.filter(|view| view.is_tiles()).unwrap_or(ViewMode::Grid), cx);
}

/// Whether all there is to show of `tab` is why its folder can't be: the list says that, with what can be done.
fn has_only_a_reason(tab: &Tab) -> bool {
    let has_items = tab.listing.is_some() || tab.find.is_some();
    !has_items && (tab.is_closed() || matches!(tab.load, LoadState::Failed(_)))
}
