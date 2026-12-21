//! The wrapper the state is saved in, and reading it back.

use super::{AppState, PERSIST_VERSION};
use serde::Serialize;
use serde_json::{Map, Value};

/// The saved wrapper around the state.
#[derive(Serialize)]
struct PersistedOut<'a> {
    state: &'a AppState,
    version: i64,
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
///
/// A saved state is an object with this version (a missing one isn't 0) and an object for the state. A key written
/// twice, as a hand edit can leave it, gives its last value, as JavaScript reads it: the file is still the person's
/// state, never one to take for the defaults.
#[must_use]
pub fn parse_persisted(text: &str) -> Option<AppState> {
    let mut wrapper = serde_json::from_str::<Map<String, Value>>(text).ok()?;
    if wrapper.get("version").and_then(Value::as_i64) != Some(PERSIST_VERSION) {
        return None;
    }
    let Some(Value::Object(fields)) = wrapper.remove("state") else {
        return None;
    };
    let mut state = AppState::default();
    state.read_fields(fields);
    // A connection that isn't a share's loads with no id: it goes (see `SHARE`).
    state.remotes.retain(|remote| !remote.id.is_empty());
    // A workspace entry that wasn't one (damaged, or from a newer Glint) loads as an empty shell: it goes too.
    state.workspaces.retain(|w| !w.id.is_empty() && !w.name.is_empty());
    // So does a pinned set of fewer than two folders.
    state
        .pinned_sets
        .retain(|pin| !pin.id.is_empty() && pin.set.folders.paths.len() > 1);
    // A name is for a place that is pinned, and has something in it.
    let pinned = &state.pinned;
    state
        .pin_names
        .retain(|key, name| !name.trim().is_empty() && pinned.iter().any(|p| p.map_key() == key.as_str()));
    // And only a pinned place is in Quick access.
    state
        .quick_pins
        .retain(|key| pinned.iter().any(|p| p.map_key() == key.as_str()));
    Some(state)
}
