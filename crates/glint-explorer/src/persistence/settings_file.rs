//! The settings file of Settings → About: what Export writes and what Import takes.

use super::error::{ExportError, ExportFileError, ReadSettingsError, SettingsFileError, SettingsPartError};
use super::file::write_atomic;
use glint_model::custom;
use glint_model::location::Location;
use glint_model::marks::{Label, MAX_LABELS, label_of};
use glint_model::num::{saturating_i64, saturating_u64};
use glint_model::rank::Visit;
use glint_model::store::{
    AppState, FolderView, HistoryItem, OrderedMap, PinKind, RemoteConnection, SavedSearch, Settings,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::Path;

/// The biggest settings file Import takes.
const MAX_SETTINGS_FILE: u64 = 32 << 20;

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
    /// The pinned places that are in Quick access, with the Pinned part (none while there are none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quick_pins: Option<&'a std::collections::BTreeSet<String>>,
    /// The files pinned in the sidebar, with the Pinned part (none while there are none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pinned_files: Option<&'a Vec<Location>>,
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
        quick_pins: (has(Part::Pinned) && !state.quick_pins.is_empty()).then_some(&state.quick_pins),
        pinned_files: (has(Part::Pinned) && !state.pinned_files.is_empty()).then_some(&state.pinned_files),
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
        let count = |value: Option<&Value>| match value {
            Some(Value::Array(items)) => items.len(),
            Some(Value::Object(map)) => map.len(),
            _ => 0,
        };
        let files = (part == Part::Pinned).then(|| self.root.get("pinnedFiles")).flatten();
        count(self.part_value(part)) + count(files)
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
    /// What taking `part` did: how many of its entries were taken, and how many were left out.
    fn took(&self, part: Part) -> Took {
        Took {
            part,
            count: self.read.len(),
            left_out: self.left_out,
        }
    }
}

/// What an import took of one part of a settings file ([`import_settings`]). The window words it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Took {
    /// The part.
    pub part: Part,
    /// How many of its entries were taken: options, labels, pinned folders, searches, connections, folders or views.
    pub count: usize,
    /// How many others the file holds for it, left out because they don't read.
    pub left_out: usize,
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

/// `existing` (or nothing when replacing) followed by the `incoming` items that `is_new` says aren't there yet:
/// in what was there, or in what an earlier one of `incoming` added.
fn merged<T: Clone>(existing: &[T], replace: bool, incoming: &[T], is_new: impl Fn(&[T], &T) -> bool) -> Vec<T> {
    let mut all: Vec<T> = if replace { Vec::new() } else { existing.to_vec() };
    for new in incoming {
        if is_new(&all, new) {
            all.push(new.clone());
        }
    }
    all
}

/// Takes `parts` of a settings file: each added to what's in `state` (what's there kept where both have it), or
/// replacing it. Returns what it took of each part, in the order taken: how many of the part's entries, and how many
/// it left out because they don't read.
pub fn import_settings(state: &mut AppState, file: &SettingsFile, parts: &[Part], replace: bool) -> Vec<Took> {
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
        did.push(Took {
            part: Part::Settings,
            count: taken.count,
            left_out: taken.left_out,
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
/// own. An option whose value doesn't read keeps what it had, as one the file doesn't have does, and is left out. The
/// right-click menu's commands are a list, and so are the themes saved here, so the file's are added to those here. Returns
/// the labels an old file carried inside it.
fn import_settings_part(
    state: &mut AppState,
    file: &SettingsFile,
    replace: bool,
    labels_here: &[Label],
) -> SettingsTaken {
    let mut known = known_settings(file.part_value(Part::Settings));
    let portable = glint_core::portable::is_portable();
    if portable {
        known.retain(|option, _| !OUTSIDE.contains(&option.as_str()));
    }
    let old_labels = known
        .remove("labels")
        .filter(|_| file.part_value(Part::Labels).is_none());
    let mut settings = if replace {
        super::first_settings()
    } else {
        state.settings.clone()
    };
    let commands_here = settings.custom_commands.clone();
    let themes_here = settings.themes.clone();
    let shortcuts_here = settings.shortcuts.clone();
    let offered = known.len();
    let left_out = settings.read_fields(known).len();
    settings.custom_commands = custom::merged(&commands_here, &settings.custom_commands);
    let themes = std::mem::replace(&mut settings.themes, themes_here);
    for theme in themes {
        if !settings.themes.iter().any(|here| here.is_named(&theme.name)) {
            settings.themes.push(theme);
        }
    }
    let shortcuts = std::mem::replace(&mut settings.shortcuts, shortcuts_here);
    settings.shortcuts.lay_over(&shortcuts);
    // The Settings part leaves the labels to the Labels part (or to an old file's own).
    settings.labels = labels_here.to_vec();
    if portable {
        keep_to_its_window(&mut settings, &state.settings);
    }
    state.settings = settings;
    SettingsTaken {
        count: offered - left_out,
        left_out,
        old_labels,
    }
}

/// The options that reach past Glint's own window, by their names in a file, which a portable copy doesn't take. The file
/// is mostly an installed Glint's, and with these on it would take from that one on its own PC, and stay running on
/// another. So would the switch of Open and Save dialogs, an option with a list of programs beside it, which is taken.
const OUTSIDE: [&str; 4] = ["quickShortcut", "keepInTray", "startWithWindows", "othersProgress"];

/// Leaves [`OUTSIDE`] and the switch of the dialogs in `settings` as they are `here`, where replacing or the file has
/// changed them.
fn keep_to_its_window(settings: &mut Settings, here: &Settings) {
    settings.quick_shortcut.clone_from(&here.quick_shortcut);
    settings.file_dialogs.on = here.file_dialogs.on;
    settings.startup.keep_in_tray = here.startup.keep_in_tray;
    settings.startup.start_with_windows = here.startup.start_with_windows;
    settings.transfers.others_progress = here.transfers.others_progress;
}

/// What taking the Settings part did.
struct SettingsTaken {
    /// How many of the file's options were taken.
    count: usize,
    /// How many of the file's options were left out, as their values don't read.
    left_out: usize,
    /// The labels a file from before the Labels part carried in its Settings part.
    old_labels: Option<Value>,
}

/// The Labels part (or an old file's labels from its Settings part), and with the part itself the recent tags.
/// Returns what it took when the part is there.
fn import_labels(
    state: &mut AppState,
    file: &SettingsFile,
    replace: bool,
    labels_here: Vec<Label>,
    old_labels: Option<&Value>,
    has_part: bool,
) -> Option<Took> {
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
    Some(from_file.took(Part::Labels))
}

/// The places in a list of a settings file, and how many of its entries aren't one.
fn places(given: Option<&Value>) -> (Vec<Location>, usize) {
    match given {
        Some(Value::Array(items)) => {
            let places: Vec<Location> = items.iter().filter_map(|v| Location::deserialize(v).ok()).collect();
            let left_out = items.len() - places.len();
            (places, left_out)
        }
        _ => (Vec::new(), 0),
    }
}

/// The Pinned part, folders and files, with the names the sidebar shows for the pins and which of them are in Quick
/// access.
fn import_pinned(state: &mut AppState, file: &SettingsFile, replace: bool) -> Took {
    let (folders, no_folders) = places(file.part_value(Part::Pinned));
    let (files, no_files) = places(file.root.get("pinnedFiles"));
    if replace {
        state.pinned.clear();
        state.pinned_files.clear();
        state.pin_names.clear();
        state.quick_pins.clear();
    }
    let lower: std::collections::HashSet<String> = state.pins().map(Location::lower_key).collect();
    for (pins, kind) in [(&folders, PinKind::Folder), (&files, PinKind::File)] {
        for pin in pins.iter().filter(|p| !lower.contains(&p.lower_key())) {
            state.pin(pin, kind);
        }
    }
    // Their names in the sidebar come along: a pin this PC has already keeps the name it has here.
    if let Some(Value::Object(names)) = file.root.get("pinNames") {
        for (key, name) in names {
            let Some(name) = name.as_str().map(glint_model::store::clean_pin_name) else {
                continue;
            };
            let named = Location::from_map_key(key).lower_key();
            let here = state.pins().find(|p| p.lower_key() == named).cloned();
            if let (Some(here), false) = (here, name.is_empty())
                && folders.iter().chain(&files).any(|p| p.lower_key() == named)
            {
                state.pin_names.entry(here.map_key().into_owned()).or_insert(name);
            }
        }
    }
    // So does being in Quick access: a pin this PC has already stays in the section it is in here.
    if let Some(Value::Array(quick)) = file.root.get("quickPins") {
        for key in quick.iter().filter_map(Value::as_str) {
            let pin = Location::from_map_key(key).lower_key();
            let here = state.pins().find(|p| p.lower_key() == pin).cloned();
            if let Some(here) = here.filter(|_| !lower.contains(&pin)) {
                state.quick_pins.insert(here.map_key().into_owned());
            }
        }
    }
    let (pinned, pinned_files) = (&state.pinned, &state.pinned_files);
    let is_pinned = |key: &str| pinned.iter().chain(pinned_files).any(|p| p.map_key() == key);
    state.pin_names.retain(|key, _| is_pinned(key));
    state.quick_pins.retain(|key| is_pinned(key));
    Took {
        part: Part::Pinned,
        count: folders.len() + files.len(),
        left_out: no_folders + no_files,
    }
}

/// The saved searches part.
fn import_saved_searches(state: &mut AppState, file: &SettingsFile, replace: bool) -> Took {
    let searches: Entries<SavedSearch> = list(file.part_value(Part::SavedSearches), |v| {
        is_str(v, "query") && is_location(v, "folder")
    });
    state.saved_searches = merged(&state.saved_searches, replace, &searches.read, |kept, n| {
        !kept
            .iter()
            .any(|o| o.query == n.query && o.folder.lower_key() == n.folder.lower_key())
    });
    searches.took(Part::SavedSearches)
}

/// The Remotes part.
fn import_remotes(state: &mut AppState, file: &SettingsFile, replace: bool) -> Took {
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
    remotes.took(Part::Remotes)
}

/// The History part: newest first, one entry per query and folder, at most `max_history`.
fn import_history(state: &mut AppState, file: &SettingsFile, replace: bool, max_history: usize) -> Took {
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
    history.took(Part::History)
}

/// The Visits part (the ranked folders), when the file has it as an object.
fn import_visits(state: &mut AppState, file: &SettingsFile, replace: bool) -> Option<Took> {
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
    Some(Took {
        part: Part::Visits,
        count: given.len() - left_out,
        left_out,
    })
}

/// The folder views part, when the file has it as an object: a folder this PC already has a view for keeps it.
fn import_folder_views(state: &mut AppState, file: &SettingsFile, replace: bool) -> Option<Took> {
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
    Some(Took {
        part: Part::FolderViews,
        count: given.len() - left_out,
        left_out,
    })
}
