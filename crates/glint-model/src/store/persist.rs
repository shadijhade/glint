//! The wrapper the state is saved in, and reading it back.

use super::{AppState, PERSIST_VERSION};
use serde::{Deserialize, Serialize};

/// The saved wrapper around the state.
#[derive(Serialize)]
struct PersistedOut<'a> {
    state: &'a AppState,
    version: i64,
}

/// The wrapper read back. A missing `version` is not 0, so the file is not taken.
#[derive(Deserialize)]
struct PersistedIn {
    #[serde(default)]
    state: Option<AppState>,
    #[serde(default)]
    version: Option<i64>,
}

/// The text saved for `state`: `{"state":{...},"version":0}`.
///
/// # Errors
///
/// When `state` can't be written as JSON.
pub fn persisted_json(state: &AppState) -> Result<String, serde_json::Error> {
    serde_json::to_string(&PersistedOut {
        state,
        version: PERSIST_VERSION,
    })
}

/// The state kept in `text`, with defaults for what it lacks. Text that isn't a saved state, or one of another
/// version, gives the defaults.
#[must_use]
pub fn load_persisted(text: &str) -> AppState {
    parse_persisted(text).unwrap_or_default()
}

/// [`load_persisted`] that says whether `text` was a saved state of this version with a state in it: None for
/// anything else. One parse of the text, so a caller that must know which it was doesn't read it twice.
#[must_use]
pub fn parse_persisted(text: &str) -> Option<AppState> {
    let PersistedIn {
        state: Some(mut state),
        version: Some(PERSIST_VERSION),
    } = serde_json::from_str::<PersistedIn>(text).ok()?
    else {
        return None;
    };
    // A connection that isn't a share's loads with no id: it goes (see `SHARE`).
    state.remotes.retain(|remote| !remote.id.is_empty());
    // A workspace entry that wasn't one (damaged, or from a newer Glint) loads as an empty shell: it goes too.
    state.workspaces.retain(|w| !w.id.is_empty() && !w.name.is_empty());
    // A name is for a place that is pinned, and has something in it.
    let pinned = &state.pinned;
    state
        .pin_names
        .retain(|key, name| !name.trim().is_empty() && pinned.iter().any(|p| p.map_key() == key.as_str()));
    Some(state)
}
