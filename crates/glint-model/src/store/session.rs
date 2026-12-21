//! The tabs open when the app closed, and the layouts kept under a name.

use crate::grid::TileSize;
use crate::location::Location;
use crate::mosaic::Saved;
use serde::{Deserialize, Deserializer, Serialize};

/// How a tab shows a folder: a list with columns, or a grid of thumbnails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    /// Rows with one column per attribute.
    List,
    /// Thumbnail tiles.
    Grid,
    /// One column per folder level, each listing the folder chosen in the one before.
    Columns,
}

/// One pane of the session: its tabs' folders, the active one, and how each tab shows folders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SessionPane {
    /// Each tab's folder, in tab order.
    pub paths: Vec<Location>,
    /// The index of the active tab in `paths`.
    pub active: usize,
    /// How each tab shows the folders that have no view of their own
    /// ([`AppState::folder_views`](super::AppState::folder_views)). The field was added later, so a missing one means
    /// lists.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub views: Option<Vec<ViewMode>>,
    /// Each tab's own tile size in the grid; none for a tab that follows [`Settings::tile_size`](super::Settings). Left
    /// out when every tab does.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tiles: Option<Vec<Option<TileSize>>>,
}

impl SessionPane {
    /// The own tile size of the tab at `index`, if it had one.
    #[must_use]
    pub fn tiles_of(&self, index: usize) -> Option<TileSize> {
        self.tiles.as_ref()?.get(index).copied().flatten()
    }
}

/// The tabs open in each pane when the app closed, to reopen them.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    /// Whether two panes were open.
    pub dual: bool,
    /// The index of the focused pane in `panes`.
    pub active_pane: usize,
    /// The panes, the first at the start edge unless `mosaic` says otherwise.
    pub panes: Vec<SessionPane>,
    /// How the panes are laid out, each by its number in `panes`. The field was added later, and is left out for a
    /// single pane: without it two panes are side by side.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mosaic: Option<Saved>,
}

/// A tab's list scroll position. `key` names the folder or search it applies to (`Tab::view_key`), and `top` is
/// the offset.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct TabScroll {
    /// The view key of the folder or search the offset belongs to.
    pub key: String,
    /// The offset from the top of the list, in logical pixels.
    pub top: f32,
}

/// The most workspaces that are kept.
pub const MOST_WORKSPACES: usize = 40;

/// The longest name a workspace has, in characters.
pub const LONGEST_WORKSPACE_NAME: usize = 60;

/// Why [`AppState::save_workspace`](super::AppState::save_workspace) kept nothing. Nothing was changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum WorkspaceNotSaved {
    /// The name has nothing in it but spaces.
    #[error("the name is empty")]
    NoName,
    /// The layout has no tab.
    #[error("the layout has no tab")]
    NoTabs,
    /// The name is a new one, and as many workspaces as are kept ([`MOST_WORKSPACES`]) are kept already.
    #[error("as many workspaces as are kept are kept already")]
    TooMany,
}

/// A window layout kept under a name, such as `Work`, `Photos` or `Release`. It holds the session's panes with
/// their tabs, folders and views, the split between two panes, and each tab's scroll position. It is built from
/// the [`Session`] saved between runs, so older saved states have none and load as before.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    /// Assigned on first save, for example "ws-1", and kept when saved again or renamed.
    pub id: String,
    /// The name as kept by [`clean_workspace_name`].
    pub name: String,
    /// The panes with their tabs, folders and views.
    pub session: Session,
    /// Dual-pane view: the first pane's share of the width (`Settings::dual_split`; none is half).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dual_split: Option<f64>,
    /// Where each tab was scrolled: `scrolls[pane][tab]`, in the order of the session's panes and paths.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scrolls: Vec<Vec<Option<TabScroll>>>,
}

/// A workspace's name as it is kept: the words with single spaces between them, at most
/// [`LONGEST_WORKSPACE_NAME`] characters.
#[must_use]
pub fn clean_workspace_name(name: &str) -> String {
    clean_name(name, LONGEST_WORKSPACE_NAME)
}

/// The longest name a pinned place is given in the sidebar, in characters.
pub const LONGEST_PIN_NAME: usize = 60;

/// A pinned place's name in the sidebar as it is kept: the words with single spaces between them, at most
/// [`LONGEST_PIN_NAME`] characters.
#[must_use]
pub fn clean_pin_name(name: &str) -> String {
    clean_name(name, LONGEST_PIN_NAME)
}

/// `name`'s words with single spaces between them, at most `longest` characters.
pub(crate) fn clean_name(name: &str, longest: usize) -> String {
    let words = name.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(longest).collect::<String>().trim_end().to_string()
}

lenient_deserialize!(SessionPane { "paths" => paths, "active" => active, "views" => views, "tiles" => tiles });
lenient_deserialize!(Session {
    "dual" => dual,
    "activePane" => active_pane,
    "panes" => panes,
    "mosaic" => mosaic,
});
lenient_deserialize!(TabScroll { "key" => key, "top" => top });
lenient_deserialize!(Workspace {
    "id" => id,
    "name" => name,
    "session" => session,
    "dualSplit" => dual_split,
    "scrolls" => scrolls,
});
