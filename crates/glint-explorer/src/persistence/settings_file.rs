//! The settings file of Settings → About: what Export writes and what Import takes.

use super::error::{ExportError, ExportFileError, ReadSettingsError, SettingsFileError};
use super::file::write_atomic;
use glint_model::location::Location;
use glint_model::marks::{Label, MAX_LABELS, label_of};
use glint_model::num::{saturating_i64, saturating_u64};
use glint_model::path_json;
use glint_model::rank::Visit;
use glint_model::store::{AppState, FolderView, HistoryItem, OrderedMap, RemoteConnection, SavedSearch, Settings};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// The biggest settings file Import takes.
const MAX_SETTINGS_FILE: u64 = 4 << 20;

/// The parts of a settings file, in the order the dialog lists them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    /// Every option except the labels.
    Settings,
    /// The folders pinned in the sidebar, and the names given to them.
    Pinned,
    /// The name searches kept in the sidebar.
    SavedSearches,
    /// The saved connections to Windows shares, without passwords.
    Remotes,
    /// The searches made, newest first.
    History,
    /// The folders opened, which rank the command palette.
    Visits,
    /// Each folder's own view, by its path.
    FolderViews,
    /// The labels, with the tags used lately.
    Labels,
}

/// Every part, in order.
pub const ALL_PARTS: [Part; 8] = [
    Part::Settings,
    Part::Pinned,
    Part::SavedSearches,
    Part::Remotes,
    Part::History,
    Part::Visits,
    Part::FolderViews,
    Part::Labels,
];

/// How many recently used tags are kept (the tags dialog keeps as many).
pub(crate) const KEPT_RECENT_TAGS: usize = 20;
/// The longest a label's name or a tag can be in a file taken.
const LONGEST_NAME: usize = 64;

/// A settings file as written: never a secret (a share's password stays in Windows Credential Manager). Parts not
/// chosen are left out.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsFileOut<'a> {
    /// Always `settings`, which marks the file as Glint's.
    pub glint: &'static str,
    /// The file format's version. Import refuses a file with a newer one.
    pub version: u32,
    /// When, as an ISO date.
    pub exported: String,
    /// From which version of Glint.
    pub app: &'static str,
    /// The settings as JSON, less their `labels` (the Labels part's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settings: Option<Value>,
    /// The folders pinned in the sidebar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned: Option<&'a Vec<Location>>,
    /// The names the pinned places were given in the sidebar, with the Pinned part (none while there are none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin_names: Option<&'a std::collections::BTreeMap<String, String>>,
    /// The name searches kept in the sidebar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved_searches: Option<&'a Vec<SavedSearch>>,
    /// The saved connections to Windows shares.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remotes: Option<&'a Vec<RemoteConnection>>,
    /// The searches made, newest first.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<&'a Vec<HistoryItem>>,
    /// The folders opened, for ranking in the command palette.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visits: Option<&'a OrderedMap<Visit>>,
    /// Each folder's own view, by its path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder_views: Option<&'a OrderedMap<FolderView>>,
    /// The Labels part.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub labels: Option<LabelsOut<'a>>,
}

/// The Labels part as written.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LabelsOut<'a> {
    /// The label definitions.
    pub labels: &'a [Label],
    /// The tags used lately, most recent first.
    pub recent_tags: &'a [String],
}

/// Milliseconds since 1970 as `2026-11-10T12:00:00.000Z` (what `Date.toISOString` gives).
#[must_use]
pub fn iso_date(unix_ms: i64) -> String {
    let secs = unix_ms.div_euclid(1000);
    let ms = unix_ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let in_day = secs.rem_euclid(86_400);
    let (year, month, day) = glint_model::calendar::civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{ms:03}Z",
        in_day / 3600,
        in_day % 3600 / 60,
        in_day % 60
    )
}

/// The text of a settings file holding `parts` of `state`.
///
/// # Errors
///
/// When the settings or the file can't be encoded as JSON.
pub fn export_settings(state: &AppState, parts: &[Part], now_ms: i64) -> Result<String, ExportError> {
    let has = |p: Part| parts.contains(&p);
    let settings = if has(Part::Settings) {
        let mut value = serde_json::to_value(&state.settings)?;
        if let Value::Object(map) = &mut value {
            map.remove("labels");
        }
        Some(value)
    } else {
        None
    };
    let file = SettingsFileOut {
        glint: "settings",
        version: 1,
        exported: iso_date(now_ms),
        app: env!("CARGO_PKG_VERSION"),
        settings,
        pinned: has(Part::Pinned).then_some(&state.pinned),
        pin_names: (has(Part::Pinned) && !state.pin_names.is_empty()).then_some(&state.pin_names),
        saved_searches: has(Part::SavedSearches).then_some(&state.saved_searches),
        remotes: has(Part::Remotes).then_some(&state.remotes),
        history: has(Part::History).then_some(&state.history),
        visits: has(Part::Visits).then_some(&state.visits),
        folder_views: has(Part::FolderViews).then_some(&state.folder_views),
        labels: has(Part::Labels).then_some(LabelsOut {
            labels: &state.settings.labels,
            recent_tags: &state.recent_tags,
        }),
    };
    Ok(serde_json::to_string_pretty(&file)?)
}

/// Writes a settings file to `path`. Blocks: call it from a background task.
///
/// # Errors
///
/// When the file can't be encoded ([`export_settings`]) or written ([`write_atomic`]).
pub fn write_settings_file(path: &Path, state: &AppState, parts: &[Part]) -> Result<(), ExportFileError> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));
    let text = export_settings(state, parts, now)?;
    Ok(write_atomic(path, text.as_bytes())?)
}

/// A settings file read for Import: the JSON as given, checked to be a Glint settings file. Each part is
/// looked at (and tolerated) only when taken.
#[derive(Debug, Clone)]
pub struct SettingsFile {
    root: Map<String, Value>,
}

impl SettingsFile {
    /// Reads the text of a settings file: what's in it, or why it isn't one Glint can take.
    ///
    /// # Errors
    ///
    /// When `text` isn't JSON, isn't a Glint settings file, or is from a newer Glint.
    pub fn parse(text: &str) -> Result<SettingsFile, SettingsFileError> {
        let value: Value =
            serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| SettingsFileError::NotJson)?;
        let Value::Object(root) = value else {
            return Err(SettingsFileError::NotSettings);
        };
        if root.get("glint").and_then(Value::as_str) != Some("settings") {
            return Err(SettingsFileError::NotSettings);
        }
        match root.get("version").and_then(Value::as_f64) {
            Some(version) if version <= 1.0 => Ok(SettingsFile { root }),
            _ => Err(SettingsFileError::Newer),
        }
    }

    /// When it was exported, as the file says.
    pub fn exported(&self) -> Option<&str> {
        self.root.get("exported").and_then(Value::as_str)
    }

    /// The Glint version that wrote it.
    pub fn app(&self) -> Option<&str> {
        self.root.get("app").and_then(Value::as_str)
    }

    fn part_value(&self, part: Part) -> Option<&Value> {
        let key = match part {
            Part::Settings => "settings",
            Part::Pinned => "pinned",
            Part::SavedSearches => "savedSearches",
            Part::Remotes => "remotes",
            Part::History => "history",
            Part::Visits => "visits",
            Part::FolderViews => "folderViews",
            Part::Labels => "labels",
        };
        self.root.get(key)
    }

    /// How many of a part the file holds (for Settings, how many of its options are Glint settings).
    pub fn count_of(&self, part: Part) -> usize {
        if part == Part::Settings {
            return known_settings(self.part_value(part)).len();
        }
        if part == Part::Labels {
            return match self.part_value(part) {
                Some(Value::Object(map)) => map.get("labels").and_then(Value::as_array).map_or(0, Vec::len),
                _ => 0,
            };
        }
        match self.part_value(part) {
            Some(Value::Array(items)) => items.len(),
            Some(Value::Object(map)) => map.len(),
            _ => 0,
        }
    }
}

/// Reads a settings file from disk. Blocks: call it from a background task.
///
/// # Errors
///
/// When `path` can't be read, is over the size a settings file can have, isn't UTF-8, or isn't a settings file: see
/// [`SettingsFile::parse`].
pub fn read_settings_file(path: &Path) -> Result<SettingsFile, ReadSettingsError> {
    let read_error = |source| ReadSettingsError::Read {
        path: path.to_path_buf(),
        source,
    };
    let meta = std::fs::metadata(path).map_err(read_error)?;
    if meta.len() > MAX_SETTINGS_FILE {
        return Err(ReadSettingsError::TooBig);
    }
    let bytes = std::fs::read(path).map_err(read_error)?;
    let text = String::from_utf8(bytes).map_err(|_| ReadSettingsError::NotText)?;
    Ok(SettingsFile::parse(&text)?)
}

/// What a value in the settings file is, to check it against its setting's default.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ValueKind {
    /// `true` or `false`.
    Bool,
    /// A number.
    Number,
    /// Text.
    Text,
    /// Anything else: null, an object or a list.
    Other,
}

impl ValueKind {
    /// The kind of `value`.
    fn of(value: &Value) -> ValueKind {
        match value {
            Value::Bool(_) => ValueKind::Bool,
            Value::Number(_) => ValueKind::Number,
            Value::String(_) => ValueKind::Text,
            Value::Null | Value::Object(_) | Value::Array(_) => ValueKind::Other,
        }
    }
}

/// The options in the file that are Glint settings, each of the type its default has.
fn known_settings(given: Option<&Value>) -> Map<String, Value> {
    let mut known = Map::new();
    let Some(Value::Object(given)) = given else {
        return known;
    };
    let Ok(Value::Object(defaults)) = serde_json::to_value(Settings::default()) else {
        return known;
    };
    for (key, fallback) in &defaults {
        let Some(value) = given.get(key) else { continue };
        let fits = fallback.is_null()
            || value.is_null()
            || if fallback.is_array() {
                value.is_array()
            } else {
                ValueKind::of(value) == ValueKind::of(fallback)
                    // A path that isn't valid Unicode is saved as its UTF-16 units, not as text.
                    || (key == "editorPath" && is_path(value))
            };
        if fits {
            known.insert(key.clone(), value.clone());
        }
    }
    known
}

/// The objects of `value` (an array) that `keep` accepts, read as `T`.
fn list<T: serde::de::DeserializeOwned>(value: Option<&Value>, keep: impl Fn(&Map<String, Value>) -> bool) -> Vec<T> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| match item {
            Value::Object(map) if keep(map) => serde_json::from_value(item.clone()).ok(),
            _ => None,
        })
        .collect()
}

fn is_str(map: &Map<String, Value>, key: &str) -> bool {
    map.get(key).is_some_and(Value::is_string)
}

/// Whether `value` is a path in a form the settings write: its text, or its units when it isn't valid Unicode.
fn is_path(value: &Value) -> bool {
    path_json::deserialize::<_, PathBuf>(value).is_ok()
}

/// Whether `key` holds a place in a form the saved state writes: its text, or its units when it isn't valid Unicode.
fn is_location(map: &Map<String, Value>, key: &str) -> bool {
    map.get(key).is_some_and(|value| Location::deserialize(value).is_ok())
}

/// A name (a label's, an old name's, a tag) from a file: trimmed, and none that is empty, long or broken in lines.
fn clean_name(value: &Value) -> Option<String> {
    let name = value.as_str()?.trim();
    let fine = !name.is_empty() && name.chars().count() <= LONGEST_NAME && !name.contains(['\n', '\r']);
    fine.then(|| name.to_string())
}

/// The labels a file holds, each one valid, no two alike in any case, at most `MAX_LABELS`: the file is data.
fn read_labels(value: Option<&Value>) -> Vec<Label> {
    let Some(Value::Array(items)) = value else {
        return Vec::new();
    };
    let mut out: Vec<Label> = Vec::new();
    for item in items {
        let Value::Object(map) = item else { continue };
        let Some(name) = map.get("name").and_then(clean_name) else {
            continue;
        };
        if out.len() >= MAX_LABELS || out.iter().any(|l| l.name.to_lowercase() == name.to_lowercase()) {
            continue;
        }
        // A saturating cast, then the low 24 bits: no number in a file can panic here.
        let color = map
            .get("color")
            .and_then(Value::as_f64)
            .map_or(0, |c| (saturating_u64(c) & 0xff_ffff) as u32);
        let was = match map.get("was") {
            Some(Value::Array(names)) => names.iter().filter_map(clean_name).collect(),
            _ => Vec::new(),
        };
        out.push(Label { name, color, was });
    }
    out
}

/// `existing` (or nothing when replacing) followed by the `incoming` items that `is_new` says aren't there.
fn merged<T: Clone>(existing: &[T], replace: bool, incoming: &[T], is_new: impl Fn(&[T], &T) -> bool) -> Vec<T> {
    let kept: Vec<T> = if replace { Vec::new() } else { existing.to_vec() };
    let fresh: Vec<T> = incoming.iter().filter(|n| is_new(&kept, n)).cloned().collect();
    let mut all = kept;
    all.extend(fresh);
    all
}

/// Takes `parts` of a settings file: each added to what's in `state` (what's there kept where both have it), or
/// replacing it. Returns what it did, in a few words each.
pub fn import_settings(state: &mut AppState, file: &SettingsFile, parts: &[Part], replace: bool) -> Vec<String> {
    let has = |p: Part| parts.contains(&p);
    let mut did = Vec::new();
    // The history's size follows the settings as they were before this import.
    let max_history = state.settings.max_history_items.max(10) as usize;
    let labels_here = state.settings.labels.clone();
    // A file from before the Labels part carried its labels inside its Settings part.
    let mut old_labels = None;

    if has(Part::Settings) {
        old_labels = import_settings_part(state, file, replace, &labels_here);
        did.push("settings".to_string());
    }
    if has(Part::Labels) || old_labels.is_some() {
        did.extend(import_labels(
            state,
            file,
            replace,
            labels_here,
            old_labels.as_ref(),
            has(Part::Labels),
        ));
    }
    if has(Part::Pinned) {
        did.push(import_pinned(state, file, replace));
    }
    if has(Part::SavedSearches) {
        did.push(import_saved_searches(state, file, replace));
    }
    if has(Part::Remotes) {
        did.push(import_remotes(state, file, replace));
    }
    if has(Part::History) {
        did.push(import_history(state, file, replace, max_history));
    }
    if has(Part::Visits) {
        did.extend(import_visits(state, file, replace));
    }
    if has(Part::FolderViews) {
        did.extend(import_folder_views(state, file, replace));
    }
    did
}

/// The Settings part: the file's settings laid over the current ones (or the defaults when replacing). Returns the
/// labels an old file carried inside it.
fn import_settings_part(
    state: &mut AppState,
    file: &SettingsFile,
    replace: bool,
    labels_here: &[Label],
) -> Option<Value> {
    let mut known = known_settings(file.part_value(Part::Settings));
    let old_labels = known
        .remove("labels")
        .filter(|_| file.part_value(Part::Labels).is_none());
    let base = if replace {
        Settings::default()
    } else {
        state.settings.clone()
    };
    if let Ok(Value::Object(mut all)) = serde_json::to_value(&base) {
        all.extend(known);
        if let Ok(settings) = serde_json::from_value::<Settings>(Value::Object(all)) {
            state.settings = settings;
        }
    }
    // The Settings part leaves the labels to the Labels part (or to an old file's own).
    state.settings.labels = labels_here.to_vec();
    old_labels
}

/// The Labels part (or an old file's labels from its Settings part), and with the part itself the recent tags.
/// Returns what it did when the part is there.
fn import_labels(
    state: &mut AppState,
    file: &SettingsFile,
    replace: bool,
    labels_here: Vec<Label>,
    old_labels: Option<&Value>,
    has_part: bool,
) -> Option<String> {
    let given = file.part_value(Part::Labels);
    let from_file = match old_labels {
        Some(labels) => read_labels(Some(labels)),
        None => read_labels(given.and_then(|g| g.get("labels"))),
    };
    // A file whose labels are all damaged leaves the PC's as they are.
    if !from_file.is_empty() {
        let mut all = if replace { Vec::new() } else { labels_here };
        for label in &from_file {
            if all.len() < MAX_LABELS && (replace || label_of(&all, &label.name).is_none()) {
                all.push(label.clone());
            }
        }
        state.settings.labels = all;
    }
    if !has_part {
        return None;
    }
    let tags: Vec<String> = match given.and_then(|g| g.get("recentTags")) {
        Some(Value::Array(items)) => items.iter().filter_map(clean_name).collect(),
        _ => Vec::new(),
    };
    let mut seen = std::collections::HashSet::new();
    let mut all: Vec<String> = tags.iter().chain(state.recent_tags.iter()).cloned().collect();
    all.retain(|t| seen.insert(t.to_lowercase()));
    all.truncate(KEPT_RECENT_TAGS);
    state.recent_tags = all;
    Some(format!("{} labels", from_file.len()))
}

/// The Pinned part, with the names the sidebar shows for the pins.
fn import_pinned(state: &mut AppState, file: &SettingsFile, replace: bool) -> String {
    let pins: Vec<Location> = match file.part_value(Part::Pinned) {
        Some(Value::Array(items)) => items.iter().filter_map(|v| Location::deserialize(v).ok()).collect(),
        _ => Vec::new(),
    };
    let lower: std::collections::HashSet<String> = if replace {
        std::collections::HashSet::new()
    } else {
        state.pinned.iter().map(Location::lower_key).collect()
    };
    let mut all = if replace { Vec::new() } else { state.pinned.clone() };
    all.extend(pins.iter().filter(|p| !lower.contains(&p.lower_key())).cloned());
    state.pinned = all;
    // Their names in the sidebar come along: a pin this PC has already keeps the name it has here.
    if replace {
        state.pin_names.clear();
    }
    if let Some(Value::Object(names)) = file.root.get("pinNames") {
        for (key, name) in names {
            let Some(name) = name.as_str().map(glint_model::store::clean_pin_name) else {
                continue;
            };
            let named = Location::from_map_key(key).lower_key();
            let here = state.pinned.iter().find(|p| p.lower_key() == named);
            if let (Some(here), false) = (here, name.is_empty())
                && pins.iter().any(|p| p.lower_key() == named)
            {
                state.pin_names.entry(here.map_key().into_owned()).or_insert(name);
            }
        }
    }
    let pinned = &state.pinned;
    state
        .pin_names
        .retain(|key, _| pinned.iter().any(|p| p.map_key() == key.as_str()));
    format!("{} pinned", pins.len())
}

/// The saved searches part.
fn import_saved_searches(state: &mut AppState, file: &SettingsFile, replace: bool) -> String {
    let searches: Vec<SavedSearch> = list(file.part_value(Part::SavedSearches), |v| {
        is_str(v, "query") && is_location(v, "folder")
    });
    state.saved_searches = merged(&state.saved_searches, replace, &searches, |kept, n| {
        !kept
            .iter()
            .any(|o| o.query == n.query && o.folder.lower_key() == n.folder.lower_key())
    });
    format!("{} saved searches", searches.len())
}

/// The Remotes part.
fn import_remotes(state: &mut AppState, file: &SettingsFile, replace: bool) -> String {
    // A connection of a kind Glint no longer has reads as one with no id: it's left out.
    let remotes: Vec<RemoteConnection> = list(file.part_value(Part::Remotes), |v| {
        is_str(v, "id") && is_str(v, "name") && is_str(v, "kind")
    })
    .into_iter()
    .filter(|r: &RemoteConnection| !r.id.is_empty())
    .collect();
    state.remotes = merged(&state.remotes, replace, &remotes, |kept, n| {
        !kept.iter().any(|k| k.id == n.id)
    });
    format!("{} connections", remotes.len())
}

/// The History part: newest first, one entry per query and folder, at most `max_history`.
fn import_history(state: &mut AppState, file: &SettingsFile, replace: bool, max_history: usize) -> String {
    let history: Vec<HistoryItem> = list(file.part_value(Part::History), |v| {
        is_str(v, "query") && is_location(v, "path") && v.get("timestamp").is_some_and(Value::is_number)
    });
    let mut all: Vec<HistoryItem> = if replace { Vec::new() } else { state.history.clone() };
    all.extend(history.iter().cloned());
    // A stable sort, newest first.
    all.sort_by_key(|h| std::cmp::Reverse(h.timestamp));
    let mut seen = std::collections::HashSet::new();
    all.retain(|h| seen.insert((h.query.clone(), h.path.clone())));
    all.truncate(max_history);
    state.history = all;
    format!("{} searches in the history", history.len())
}

/// The Visits part (the ranked folders), when the file has it as an object.
fn import_visits(state: &mut AppState, file: &SettingsFile, replace: bool) -> Option<String> {
    let Some(Value::Object(given)) = file.part_value(Part::Visits) else {
        return None;
    };
    let mut visits: OrderedMap<Visit> = if replace {
        OrderedMap::new()
    } else {
        state.visits.clone()
    };
    for (path, v) in given {
        let Value::Object(v) = v else { continue };
        let (Some(count), Some(last)) = (
            v.get("count").and_then(Value::as_f64),
            v.get("last").and_then(Value::as_f64),
        ) else {
            continue;
        };
        // Saturating conversions: no value in a file can panic here.
        let (count, last) = (saturating_u64(count.max(0.0)), saturating_i64(last));
        let merged = match visits.get(path) {
            Some(here) => Visit {
                count: here.count.max(count),
                last: here.last.max(last),
            },
            None => Visit { count, last },
        };
        visits.insert(path.clone(), merged);
    }
    state.visits = visits;
    Some(format!("{} ranked folders", given.len()))
}

/// The folder views part, when the file has it as an object: a folder this PC already has a view for keeps it.
fn import_folder_views(state: &mut AppState, file: &SettingsFile, replace: bool) -> Option<String> {
    let Some(Value::Object(given)) = file.part_value(Part::FolderViews) else {
        return None;
    };
    let mut views: OrderedMap<FolderView> = if replace {
        OrderedMap::new()
    } else {
        state.folder_views.clone()
    };
    let before = views.clone();
    for (key, v) in given {
        let Value::Object(map) = v else { continue };
        if !map.get("at").is_some_and(Value::is_number) {
            continue;
        }
        let key = Location::from_map_key(key).lower_key();
        if before.contains_key(&key) {
            continue;
        }
        if let Ok(view) = serde_json::from_value::<FolderView>(v.clone()) {
            views.insert(key, view);
        }
    }
    state.folder_views = views;
    Some(format!("{} folders' views", given.len()))
}
