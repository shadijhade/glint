//! The wrapper the state is saved in, and reading it back.

use super::{Anchors, AppState, PERSIST_VERSION, Travel};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::HashSet;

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
    parse_persisted_at(text, Anchors::default()).map(|(state, _)| state)
}

/// [`parse_persisted`] on the PC with the anchors `here`, where the paths that a portable copy wrote from its own lead to
/// the same folders. A path from an anchor that isn't known here is what it was on the PC that saved it. The [`Travel`]
/// is what a portable copy saves the state with again.
#[must_use]
pub fn parse_persisted_at(text: &str, here: Anchors) -> Option<(AppState, Travel)> {
    let mut wrapper = serde_json::from_str::<Map<String, Value>>(text).ok()?;
    if wrapper.get("version").and_then(Value::as_i64) != Some(PERSIST_VERSION) {
        return None;
    }
    let mut fields = wrapper.remove("state")?;
    let mut travel = Travel::new(here);
    let travelled = wrapper.get("at").map(Anchors::read);
    if let Some(was) = &travelled {
        travel.read(&mut fields, was);
    }
    let Value::Object(fields) = fields else {
        return None;
    };
    let mut state = AppState::default();
    state.read_fields(fields);
    if travelled.is_some() {
        // Folders of two PCs can be one path here, and a place is pinned once.
        let mut pinned = HashSet::new();
        state.pinned.retain(|place| pinned.insert(place.map_key().into_owned()));
    }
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
    Some((state, travel))
}
