//! What a window says when a change the person asked for, to what Glint keeps for every window, wasn't made
//! (`persistence::try_update_app`). A secondary window leaves those to the main window.

use crate::kit::prelude::*;
use crate::persistence::{self, NotChanged};
use crate::t;
use glint_model::store::AppState;

/// A change to what Glint keeps, as the notice that says it wasn't made names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Pinning a place to the sidebar.
    Pin,
    /// Unpinning one.
    Unpin,
    /// Giving a pinned place a name of its own in the sidebar.
    RenamePin,
    /// Putting a pinned place elsewhere among them.
    MovePin,
    /// Keeping a search in the sidebar.
    SaveSearch,
    /// Taking a saved search out of the sidebar.
    RemoveSavedSearch,
    /// Keeping the layout as a workspace.
    SaveWorkspace,
    /// Renaming a workspace.
    RenameWorkspace,
    /// Deleting a workspace.
    DeleteWorkspace,
    /// Adding a connection, or changing one.
    SaveConnection,
    /// Removing a connection.
    RemoveConnection,
    /// Taking a search out of the recent searches.
    ForgetSearch,
}

impl Change {
    /// What didn't happen, as the notice's title says it.
    fn title(self) -> SharedString {
        match self {
            Change::Pin => t!("Couldn't pin it"),
            Change::Unpin => t!("Couldn't unpin it"),
            Change::RenamePin => t!("Couldn't rename it in the sidebar"),
            Change::MovePin => t!("Couldn't move it in the sidebar"),
            Change::SaveSearch => t!("Couldn't save the search"),
            Change::RemoveSavedSearch => t!("Couldn't remove the saved search"),
            Change::SaveWorkspace => t!("Couldn't save the workspace"),
            Change::RenameWorkspace => t!("Couldn't rename the workspace"),
            Change::DeleteWorkspace => t!("Couldn't delete the workspace"),
            Change::SaveConnection => t!("Couldn't save the connection"),
            Change::RemoveConnection => t!("Couldn't remove the connection"),
            Change::ForgetSearch => t!("Couldn't remove it from the recent searches"),
        }
    }
}

/// Why a change wasn't made, as the notice says it.
fn reason(why: NotChanged) -> SharedString {
    match why {
        NotChanged::SecondaryWindow => {
            t!("Pins, saved searches, workspaces, connections and recent searches are kept by the main Glint window.")
        }
        NotChanged::NoSavedState => t!("Glint has no app data folder to keep it in."),
    }
}

/// The notice that says `change` wasn't made, and why.
#[must_use]
pub fn notice(change: Change, why: NotChanged) -> Notification {
    Notification::warning(reason(why)).title(change.title())
}

/// Makes `apply`, a change the person asked for, to what Glint keeps, or says in `window` that `change` wasn't made
/// and why. Whether it was made.
pub fn make(change: Change, window: &mut Window, cx: &mut App, apply: impl FnOnce(&mut AppState)) -> bool {
    match persistence::try_update_app(cx, apply) {
        Ok(()) => true,
        Err(why) => {
            window.push_notification(notice(change, why), cx);
            false
        }
    }
}
