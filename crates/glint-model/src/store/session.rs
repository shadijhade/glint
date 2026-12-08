//! The tabs open when the app closed, and the layouts kept under a name.

use serde::{Deserialize, Deserializer, Serialize};

/// How a tab shows a folder: a list with columns, or a grid of thumbnails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    List,
    Grid,
    Columns,
}

/// One pane of the session: its tabs' folders, the active one, and each tab's view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SessionPane {
    pub paths: Vec<String>,
    pub active: usize,
    /// Each tab's view (`views` came later: missing means lists).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub views: Option<Vec<ViewMode>>,
}

/// The tabs open in each pane when the app closed, to reopen them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub dual: bool,
    pub active_pane: usize,
    pub panes: Vec<SessionPane>,
}

/// Where a tab's list was scrolled: `key` names the folder or search it was for (`Tab::view_key`), `top` is how far.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct TabScroll {
    pub key: String,
    pub top: f32,
}

/// The most workspaces that are kept.
pub const MOST_WORKSPACES: usize = 40;

/// The longest name a workspace has, in characters.
pub const LONGEST_WORKSPACE_NAME: usize = 60;

/// A layout of the window kept under a name (`Work`, `Photos`, `Release`): the session's panes with their tabs,
/// folders and views, the split between two panes, and where each tab's list was scrolled. Built from the
/// [`Session`] the window already keeps between runs, so older saved states have none and load as before.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Workspace {
    /// Made when it is first saved ("ws-1"), kept when it is saved again or renamed.
    pub id: String,
    pub name: String,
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
fn clean_name(name: &str, longest: usize) -> String {
    let words = name.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(longest).collect::<String>().trim_end().to_string()
}

lenient_deserialize!(SessionPane { "paths" => paths, "active" => active, "views" => views });
lenient_deserialize!(Session { "dual" => dual, "activePane" => active_pane, "panes" => panes });
lenient_deserialize!(TabScroll { "key" => key, "top" => top });
lenient_deserialize!(Workspace {
    "id" => id,
    "name" => name,
    "session" => session,
    "dualSplit" => dual_split,
    "scrolls" => scrolls,
});
