//! The settings file of Settings → About: what Export writes and what Import takes.

use super::error::{ExportError, ExportFileError, ReadSettingsError, SettingsFileError, SettingsPartError};
use super::file::write_atomic;
use crate::t;
use glint_model::format::{format_count, plural};
use glint_model::location::Location;
use glint_model::marks::{Label, MAX_LABELS, label_of};
use glint_model::num::{saturating_i64, saturating_u64};
use glint_model::rank::Visit;
use glint_model::store::{AppState, FolderView, HistoryItem, OrderedMap, RemoteConnection, SavedSearch, Settings};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::Path;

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

/// `settings` as the JSON object a settings file holds them in.
///
/// # Errors
///
/// When they can't be turned into JSON, or turn into JSON that isn't an object.
pub(super) fn settings_json(settings: &Settings) -> Result<Map<String, Value>, SettingsPartError> {
    match serde_json::to_value(settings).map_err(SettingsPartError::Encode)? {
        Value::Object(map) => Ok(map),
        _ => Err(SettingsPartError::NotObject),
    }
}

/// The options in the file's Settings part that are Glint settings, whatever their values: each is taken or left out
/// on its own ([`Settings::read_fields`]).
fn known_settings(given: Option<&Value>) -> Map<String, Value> {
    let Some(Value::Object(given)) = given else {
        return Map::new();
    };
    given
        .iter()
        .filter(|(key, _)| Settings::FIELDS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

/// A part's entries that read, and how many others the file holds, which are left out.
struct Entries<T> {
    read: Vec<T>,
    left_out: usize,
}

impl<T> Default for Entries<T> {
    fn default() -> Self {
        Entries {
            read: Vec::new(),
            left_out: 0,
        }
    }
}

impl<T> Entries<T> {
    /// What taking the part did, in a few words ([`said`]): `entries` words how many were read.
    fn said(&self, entries: impl FnOnce(usize) -> String) -> String {
        said(entries(self.read.len()), self.left_out)
    }
}

/// What taking a part did, in a few words in the interface's language: `entries`, how many of its entries were taken
/// as the part words it ("3 pinned folders"), and how many others were left out as they don't read.
fn said(entries: String, left_out: usize) -> String {
    match left_out {
        0 => entries,
        // For translators: what an import took of a part, and how many more it left out: "3 pinned folders, 1 left
        // out".
        left_out => t!(
            "{entries}, {left_out} left out",
            entries = entries,
            left_out = format_count(left_out)
        )
        .to_string(),
    }
}

/// How many saved searches an import took.
fn saved_searches(n: usize) -> String {
    let count = format_count(n);
    if n == 1 {
        t!("{n} saved search", n = count)
    } else {
        t!("{n} saved searches", n = count)
    }
    .to_string()
}

/// How many searches of the history an import took.
fn searches_in_the_history(n: usize) -> String {
    let count = format_count(n);
    if n == 1 {
        t!("{n} search in the history", n = count)
    } else {
        t!("{n} searches in the history", n = count)
    }
    .to_string()
}

/// How many of the folders the command palette ranks an import took.
fn folders_remembered(n: usize) -> String {
    let count = format_count(n);
    if n == 1 {
        t!("{n} folder remembered", n = count)
    } else {
        t!("{n} folders remembered", n = count)
    }
    .to_string()
}

/// The objects of `value` (an array) that `keep` accepts, read as `T`, and how many of its entries are left out.
fn list<T: serde::de::DeserializeOwned>(
    value: Option<&Value>,
    keep: impl Fn(&Map<String, Value>) -> bool,
) -> Entries<T> {
    let Some(Value::Array(items)) = value else {
        return Entries::default();
    };
    let read: Vec<T> = items
        .iter()
        .filter_map(|item| match item {
            Value::Object(map) if keep(map) => serde_json::from_value(item.clone()).ok(),
            _ => None,
        })
        .collect();
    let left_out = items.len() - read.len();
    Entries { read, left_out }
}

fn is_str(map: &Map<String, Value>, key: &str) -> bool {
    map.get(key).is_some_and(Value::is_string)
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

/// The labels a file holds, each one valid, no two alike in any case, at most `MAX_LABELS`: the file is data. The
/// others are left out.
fn read_labels(value: Option<&Value>) -> Entries<Label> {
    let Some(Value::Array(items)) = value else {
        return Entries::default();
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
    let left_out = items.len() - out.len();
    Entries { read: out, left_out }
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
/// replacing it. Returns what it did, a few words for each part in the interface's language, to be listed: how many
/// of a part's entries were taken and how many were left out because they don't read.
pub fn import_settings(state: &mut AppState, file: &SettingsFile, parts: &[Part], replace: bool) -> Vec<String> {
    let has = |p: Part| parts.contains(&p);
    let mut did = Vec::new();
    // The history's size follows the settings as they were before this import.
    let max_history = state.settings.max_history_items.max(10) as usize;
    let labels_here = state.settings.labels.clone();
    // A file from before the Labels part carried its labels inside its Settings part.
    let mut old_labels = None;

    if has(Part::Settings) {
        let taken = import_settings_part(state, file, replace, &labels_here);
        old_labels = taken.old_labels;
        did.push(match taken.left_out {
            // For translators: what an import took, first in a list such as "the settings, 3 pinned folders and 1
            // connection".
            0 => t!("the settings").to_string(),
            left_out => t!("the settings, {options} left out", options = plural(left_out, "option")).to_string(),
        });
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

/// The Settings part: the file's options laid over the current ones (or the defaults when replacing), each on its
/// own. An option whose value doesn't read keeps what it had, as one the file doesn't have does, and is left out.
/// Returns the labels an old file carried inside it.
fn import_settings_part(
    state: &mut AppState,
    file: &SettingsFile,
    replace: bool,
    labels_here: &[Label],
) -> SettingsTaken {
    let mut known = known_settings(file.part_value(Part::Settings));
    let old_labels = known
        .remove("labels")
        .filter(|_| file.part_value(Part::Labels).is_none());
    let mut settings = if replace {
        Settings::default()
    } else {
        state.settings.clone()
    };
    let left_out = settings.read_fields(known).len();
    // The Settings part leaves the labels to the Labels part (or to an old file's own).
    settings.labels = labels_here.to_vec();
    state.settings = settings;
    SettingsTaken { left_out, old_labels }
}

/// What taking the Settings part did.
struct SettingsTaken {
    /// How many of the file's options were left out, as their values don't read.
    left_out: usize,
    /// The labels a file from before the Labels part carried in its Settings part.
    old_labels: Option<Value>,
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
    if !from_file.read.is_empty() {
        let mut all = if replace { Vec::new() } else { labels_here };
        for label in &from_file.read {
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
    Some(from_file.said(|n| plural(n, "label")))
}

/// The Pinned part, with the names the sidebar shows for the pins.
fn import_pinned(state: &mut AppState, file: &SettingsFile, replace: bool) -> String {
    let (pins, left_out): (Vec<Location>, usize) = match file.part_value(Part::Pinned) {
        Some(Value::Array(items)) => {
            let pins: Vec<Location> = items.iter().filter_map(|v| Location::deserialize(v).ok()).collect();
            let left_out = items.len() - pins.len();
            (pins, left_out)
        }
        _ => (Vec::new(), 0),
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
    said(plural(pins.len(), "pinned folder"), left_out)
}

/// The saved searches part.
fn import_saved_searches(state: &mut AppState, file: &SettingsFile, replace: bool) -> String {
    let searches: Entries<SavedSearch> = list(file.part_value(Part::SavedSearches), |v| {
        is_str(v, "query") && is_location(v, "folder")
    });
    state.saved_searches = merged(&state.saved_searches, replace, &searches.read, |kept, n| {
        !kept
            .iter()
            .any(|o| o.query == n.query && o.folder.lower_key() == n.folder.lower_key())
    });
    searches.said(saved_searches)
}

/// The Remotes part.
fn import_remotes(state: &mut AppState, file: &SettingsFile, replace: bool) -> String {
    let mut remotes: Entries<RemoteConnection> = list(file.part_value(Part::Remotes), |v| {
        is_str(v, "id") && is_str(v, "name") && is_str(v, "kind")
    });
    // A connection of a kind Glint no longer has reads as one with no id: it's left out.
    let read = remotes.read.len();
    remotes.read.retain(|r| !r.id.is_empty());
    remotes.left_out += read - remotes.read.len();
    state.remotes = merged(&state.remotes, replace, &remotes.read, |kept, n| {
        !kept.iter().any(|k| k.id == n.id)
    });
    remotes.said(|n| plural(n, "connection"))
}

/// The History part: newest first, one entry per query and folder, at most `max_history`.
fn import_history(state: &mut AppState, file: &SettingsFile, replace: bool, max_history: usize) -> String {
    let history: Entries<HistoryItem> = list(file.part_value(Part::History), |v| {
        is_str(v, "query") && is_location(v, "path") && v.get("timestamp").is_some_and(Value::is_number)
    });
    let mut all: Vec<HistoryItem> = if replace { Vec::new() } else { state.history.clone() };
    all.extend(history.read.iter().cloned());
    // A stable sort, newest first.
    all.sort_by_key(|h| std::cmp::Reverse(h.timestamp));
    let mut seen = std::collections::HashSet::new();
    all.retain(|h| seen.insert((h.query.clone(), h.path.clone())));
    all.truncate(max_history);
    state.history = all;
    history.said(searches_in_the_history)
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
    let mut left_out = 0;
    for (path, v) in given {
        let (Some(count), Some(last)) = (
            v.get("count").and_then(Value::as_f64),
            v.get("last").and_then(Value::as_f64),
        ) else {
            left_out += 1;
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
    Some(said(folders_remembered(given.len() - left_out), left_out))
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
    let mut left_out = 0;
    for (key, v) in given {
        if !v.get("at").is_some_and(Value::is_number) {
            left_out += 1;
            continue;
        }
        let key = Location::from_map_key(key).lower_key();
        if before.contains_key(&key) {
            continue;
        }
        match serde_json::from_value::<FolderView>(v.clone()) {
            Ok(view) => {
                views.insert(key, view);
            }
            Err(_) => left_out += 1,
        }
    }
    state.folder_views = views;
    Some(said(plural(given.len() - left_out, "folder view"), left_out))
}
