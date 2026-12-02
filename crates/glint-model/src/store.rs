//! Glint's settings and saved state: their types, defaults, JSON shape and the pure update rules.
//!
//! The UI layer owns the live state; here is everything that decides what ends up on disk or is read back from it:
//!
//! - the types, with their field names (`camelCase`) and values;
//! - the defaults ([`Settings::default`] and [`AppState::default`]);
//! - the persisted shape: the `{"state": {...}, "version": 0}` wrapper, every data field of the state, and the
//!   merge that gives fields missing from an older file their defaults ([`load_persisted`], [`persisted_json`]);
//! - the update rules as pure functions on [`AppState`].
//!
//! Loading is tolerant: a file from an older or a newer Glint always loads. A value this version does not
//! understand (an unknown enum value, a field of the wrong type) costs only that field, which gets its
//! default; every other field is kept.

use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::marker::PhantomData;

/// The saved wrapper's version: always 0, and a file of another version is not read.
pub const PERSIST_VERSION: i64 = 0;

/// The most folders whose own views are kept.
pub const MAX_FOLDER_VIEWS: usize = 500;

/// The most folders whose visits are kept.
pub const MAX_VISITS: usize = 300;

use crate::columns::ColumnId;
use crate::entries::{Sort, SortKey};
use crate::grid::TileSize;
use crate::groups::GroupBy;
use crate::marks::{Label, default_labels};
use crate::rank::{Visit, frecency};

/// A map from text to values that keeps the order keys were first added in. The order shows in the saved JSON and
/// decides which entries are forgotten first among equals, so a `HashMap` or a sorted map would not do.
#[derive(Debug, Clone, PartialEq)]
pub struct OrderedMap<V> {
    entries: Vec<(String, V)>,
}

impl<V> Default for OrderedMap<V> {
    fn default() -> Self {
        OrderedMap { entries: Vec::new() }
    }
}

impl<V> OrderedMap<V> {
    /// An empty map.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// How many entries there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there are none.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The value under `key`.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&V> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// Whether `key` is there.
    #[must_use]
    pub fn contains_key(&self, key: &str) -> bool {
        self.entries.iter().any(|(k, _)| k == key)
    }

    /// Sets `key`: an existing key keeps its place, a new one goes last.
    pub fn insert(&mut self, key: String, value: V) {
        match self.entries.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = value,
            None => self.entries.push((key, value)),
        }
    }

    /// Takes `key` out.
    pub fn remove(&mut self, key: &str) -> Option<V> {
        let at = self.entries.iter().position(|(k, _)| k == key)?;
        Some(self.entries.remove(at).1)
    }

    /// The entries, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &V)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }

    /// The keys, in order.
    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(k, _)| k.as_str())
    }
}

impl<V: Serialize> Serialize for OrderedMap<V> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.entries.len()))?;
        for (k, v) in &self.entries {
            map.serialize_entry(k, v)?;
        }
        map.end()
    }
}

impl<'de, V: Deserialize<'de>> Deserialize<'de> for OrderedMap<V> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct MapVisitor<V>(PhantomData<V>);
        impl<'de, V: Deserialize<'de>> Visitor<'de> for MapVisitor<V> {
            type Value = OrderedMap<V>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a map")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
                let mut map = OrderedMap::new();
                while let Some((k, v)) = access.next_entry::<String, V>()? {
                    map.insert(k, v);
                }
                Ok(map)
            }
        }
        deserializer.deserialize_map(MapVisitor(PhantomData))
    }
}

/// A search made, kept for Home.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HistoryItem {
    pub query: String,
    pub path: String,
    /// Unix milliseconds.
    pub timestamp: i64,
}

/// How a text search matches its words: the switches both a search of files' text and one of documents' have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MatchOptions {
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// The switches of a text search.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SearchOptions {
    #[serde(flatten)]
    pub matching: MatchOptions,
    /// The text inside documents (PDF, Office, OpenDocument, EPUB) rather than files' own (doctext.rs).
    pub documents: bool,
    /// With documents: pictures' text too, read by Windows' OCR (ocr.rs).
    pub ocr: bool,
}

/// One of [`SearchOptions`]' switches, for [`AppState::set_option`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchOptionKey {
    CaseSensitive,
    WholeWord,
    Regex,
    Documents,
    Ocr,
}

/// Which search the main box runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Files,
    Text,
}

/// How a tab shows a folder: a list with columns, or a grid of thumbnails.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ViewMode {
    List,
    Grid,
    Columns,
}

/// One pane of the session: its tabs' folders, the active one, and each tab's view.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SessionPane {
    pub paths: Vec<String>,
    pub active: usize,
    /// Each tab's view (`views` came later: missing means lists).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub views: Option<Vec<ViewMode>>,
}

/// The tabs open in each pane when the app closed, to reopen them.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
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

/// The interface's theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
    System,
}

/// Windows 11's Mica behind the title bar and the sidebar, or a solid window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backdrop {
    Mica,
    Solid,
}

/// Glint's pink, or the accent color chosen in Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    Glint,
    Windows,
}

/// The text size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontSize {
    Small,
    Medium,
    Large,
}

/// Where Glint opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartFolder {
    Home,
    ThisPc,
    Recent,
    Last,
}

/// The list's columns whose width can be dragged (the name takes what's left).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Column {
    Date,
    Type,
    Size,
    Taken,
    Dimensions,
    Duration,
    Artist,
    Album,
    Label,
    Tags,
    Comment,
}

/// Widths dragged in the list's header, in pixels; unset: the default (`Partial<Record<Column, number>>`).
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct ColumnWidths {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#type: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taken: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment: Option<f64>,
}

/// Glint's settings. They are saved flat, in the order of the `lenient_deserialize!` list below, whichever group a
/// switch is kept in here (`Serialize` is written out for that).
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub theme: Theme,
    pub backdrop: Backdrop,
    pub accent: Accent,
    pub font_size: FontSize,
    pub default_search_path: String,
    pub max_results: Option<u64>,
    /// Program used to open files; empty = system default.
    pub editor_path: String,
    pub exclusions: Vec<String>,
    pub max_history_items: u32,
    // Files
    pub start_folder: StartFolder,
    pub show_hidden: bool,
    pub folders_first: bool,
    /// Group by in the list: headers over each kind, date, size, type or label.
    pub group_by: GroupBy,
    pub list_columns: Vec<ColumnId>,
    /// Gallery: folders whose photos and videos it shows, besides Pictures and Videos.
    pub gallery_folders: Vec<String>,
    /// How big the grid's tiles are, in every tab.
    pub tile_size: TileSize,
    pub sort: Sort,
    // Find files (fd)
    pub find_respect_ignore: bool,
    pub find_max_results: Option<u64>,
    pub find_exclusions: Vec<String>,
    // Quick search: a shortcut from anywhere (None: off)
    pub quick_shortcut: Option<String>,
    /// Widths dragged in the list's header.
    pub columns: ColumnWidths,
    /// The preview pane's width in pixels (None: the default).
    pub preview_width: Option<f64>,
    /// Dual-pane view: the first pane's share of the width (None: half).
    pub dual_split: Option<f64>,
    /// The disk-usage map's Growth colors: what grew in the last this many days (1, 7 or 30).
    pub growth_days: u32,
    /// The labels a file can carry, in their order (Settings → Files → Labels).
    pub labels: Vec<Label>,
    /// The sidebar's sections that are folded to their title, by that title as the code names it ("Tags").
    pub sidebar_folded: Vec<String>,
    /// What the text search shows and asks.
    pub text_search: TextSearchSettings,
    /// Previews of files.
    pub preview: PreviewSettings,
    /// What a folder keeps and shows of its own.
    pub folder: FolderSettings,
    /// How Glint starts and stays.
    pub startup: StartupSettings,
    /// The sidebar.
    pub sidebar: SidebarSettings,
    /// Copying and deleting.
    pub file_ops: FileOpSettings,
    /// Comparing the two panes.
    pub compare: CompareSettings,
    /// The app itself.
    pub app: AppSettings,
}

/// What the text search shows and asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextSearchSettings {
    pub show_line_numbers: bool,
    pub confirm_before_replace: bool,
    pub save_search_history: bool,
}

/// Previews of files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewSettings {
    pub show_preview_pane: bool,
    /// Small thumbnails of pictures and videos in the list's icon column.
    pub list_thumbnails: bool,
    pub auto_open_preview: bool,
}

/// What a folder keeps and shows of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FolderSettings {
    /// Each folder keeps its own columns, sort and view; off, every folder has `list_columns` and `sort`.
    pub per_folder_views: bool,
    /// A folder's README.md above its list, and whether it's open (or folded to its title).
    pub show_readme: bool,
    pub readme_open: bool,
}

/// How Glint starts and stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartupSettings {
    /// Reopen last time's tabs and panes; `start_folder` when there are none.
    pub restore_tabs: bool,
    pub keep_in_tray: bool,
    pub start_with_windows: bool,
}

/// The sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SidebarSettings {
    /// The sidebar's folder tree: drives, Quick access and pinned folders open to show their folders.
    pub folder_tree: bool,
    /// The tree opens down to the folder shown, as File Explorer's "Expand to open folder".
    pub tree_follows: bool,
    /// The sidebar's Quick access as tiles, two to a line; off, one place a line, each with the folder tree's
    /// arrow.
    pub sidebar_tiles: bool,
}

/// Copying and deleting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileOpSettings {
    /// Copies and moves go through Glint's copy queue rather than Windows' copy dialog.
    pub copy_queue: bool,
    /// The queue reads each copy back to check it against its original.
    pub verify_copies: bool,
    /// Ask before moving to the Recycle Bin (permanent deletes always ask).
    pub confirm_delete: bool,
}

/// Comparing the two panes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompareSettings {
    pub subfolders: bool,
    pub contents: bool,
}

/// The app itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppSettings {
    /// Updates download in the background and install on quitting Glint or after a start with Windows (Settings →
    /// About); off, Glint only says a new version is out.
    pub auto_update: bool,
    /// Subtle tactile cues on Precision Touchpads (zoom detents, boundary bumps, File Basket snaps, checksum match).
    pub haptics: bool,
    /// What XYplorer's `tag.dat` gains comes into Glint when Glint starts or comes to the front.
    /// Off until chosen.
    pub follow_xyplorer: bool,
}

/// What the text search skips until the user says otherwise: build output and dependencies, binary formats, lock files.
fn default_exclusions() -> Vec<String> {
    [
        // Folders
        "node_modules",
        ".git",
        "dist",
        "build",
        "bin",
        "obj",
        ".vs",
        ".idea",
        "__pycache__",
        ".cache",
        "vendor",
        "packages",
        ".nuget",
        "coverage",
        // Binary/Executable files
        "*.exe",
        "*.dll",
        "*.so",
        "*.dylib",
        "*.pdb",
        "*.lib",
        "*.a",
        "*.o",
        // Images
        "*.png",
        "*.jpg",
        "*.jpeg",
        "*.gif",
        "*.ico",
        "*.svg",
        "*.webp",
        "*.bmp",
        // Archives
        "*.zip",
        "*.rar",
        "*.7z",
        "*.tar",
        "*.gz",
        // Other binary formats
        "*.pdf",
        "*.woff",
        "*.woff2",
        "*.ttf",
        "*.eot",
        // Lock files
        "package-lock.json",
        "yarn.lock",
        "pnpm-lock.yaml",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect()
}

impl Default for Settings {
    fn default() -> Self {
        let strings = |items: &[&str]| items.iter().map(|s| (*s).to_string()).collect::<Vec<String>>();
        Settings {
            theme: Theme::System,
            backdrop: Backdrop::Mica,
            accent: Accent::Glint,
            font_size: FontSize::Medium,
            default_search_path: String::new(),
            max_results: Some(10000),
            editor_path: String::new(),
            exclusions: default_exclusions(),
            max_history_items: 1000,
            start_folder: StartFolder::Home,
            show_hidden: false,
            folders_first: true,
            group_by: GroupBy::None,
            list_columns: vec![ColumnId::Modified, ColumnId::Type, ColumnId::Size],
            gallery_folders: Vec::new(),
            tile_size: TileSize::Medium,
            sort: Sort {
                key: SortKey::Name,
                desc: false,
            },
            find_respect_ignore: false,
            find_max_results: Some(50000),
            find_exclusions: strings(&["node_modules", ".git"]),
            quick_shortcut: Some("Ctrl+Alt+F".to_string()),
            columns: ColumnWidths::default(),
            preview_width: None,
            dual_split: None,
            growth_days: 7,
            labels: default_labels(),
            sidebar_folded: Vec::new(),
            text_search: TextSearchSettings {
                show_line_numbers: true,
                confirm_before_replace: true,
                save_search_history: true,
            },
            preview: PreviewSettings {
                show_preview_pane: true,
                list_thumbnails: true,
                auto_open_preview: true,
            },
            folder: FolderSettings {
                per_folder_views: true,
                show_readme: true,
                readme_open: false,
            },
            startup: StartupSettings {
                restore_tabs: true,
                keep_in_tray: false,
                start_with_windows: false,
            },
            sidebar: SidebarSettings {
                folder_tree: true,
                tree_follows: false,
                sidebar_tiles: true,
            },
            file_ops: FileOpSettings {
                copy_queue: false,
                verify_copies: true,
                confirm_delete: false,
            },
            compare: CompareSettings {
                subfolders: false,
                contents: false,
            },
            app: AppSettings {
                auto_update: true,
                haptics: true,
                follow_xyplorer: false,
            },
        }
    }
}

impl Serialize for Settings {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct as _;
        let mut out = serializer.serialize_struct("Settings", 50)?;
        out.serialize_field("theme", &self.theme)?;
        out.serialize_field("backdrop", &self.backdrop)?;
        out.serialize_field("accent", &self.accent)?;
        out.serialize_field("fontSize", &self.font_size)?;
        out.serialize_field("showLineNumbers", &self.text_search.show_line_numbers)?;
        out.serialize_field("defaultSearchPath", &self.default_search_path)?;
        out.serialize_field("maxResults", &self.max_results)?;
        out.serialize_field("autoOpenPreview", &self.preview.auto_open_preview)?;
        out.serialize_field("confirmBeforeReplace", &self.text_search.confirm_before_replace)?;
        out.serialize_field("editorPath", &self.editor_path)?;
        out.serialize_field("exclusions", &self.exclusions)?;
        out.serialize_field("saveSearchHistory", &self.text_search.save_search_history)?;
        out.serialize_field("maxHistoryItems", &self.max_history_items)?;
        out.serialize_field("startFolder", &self.start_folder)?;
        out.serialize_field("restoreTabs", &self.startup.restore_tabs)?;
        out.serialize_field("showHidden", &self.show_hidden)?;
        out.serialize_field("foldersFirst", &self.folders_first)?;
        out.serialize_field("groupBy", &self.group_by)?;
        out.serialize_field("showPreviewPane", &self.preview.show_preview_pane)?;
        out.serialize_field("folderTree", &self.sidebar.folder_tree)?;
        out.serialize_field("treeFollows", &self.sidebar.tree_follows)?;
        out.serialize_field("perFolderViews", &self.folder.per_folder_views)?;
        out.serialize_field("listColumns", &self.list_columns)?;
        out.serialize_field("galleryFolders", &self.gallery_folders)?;
        out.serialize_field("copyQueue", &self.file_ops.copy_queue)?;
        out.serialize_field("verifyCopies", &self.file_ops.verify_copies)?;
        out.serialize_field("listThumbnails", &self.preview.list_thumbnails)?;
        out.serialize_field("tileSize", &self.tile_size)?;
        out.serialize_field("confirmDelete", &self.file_ops.confirm_delete)?;
        out.serialize_field("sort", &self.sort)?;
        out.serialize_field("findRespectIgnore", &self.find_respect_ignore)?;
        out.serialize_field("findMaxResults", &self.find_max_results)?;
        out.serialize_field("findExclusions", &self.find_exclusions)?;
        out.serialize_field("quickShortcut", &self.quick_shortcut)?;
        out.serialize_field("keepInTray", &self.startup.keep_in_tray)?;
        out.serialize_field("startWithWindows", &self.startup.start_with_windows)?;
        out.serialize_field("compareSubfolders", &self.compare.subfolders)?;
        out.serialize_field("compareContents", &self.compare.contents)?;
        out.serialize_field("columns", &self.columns)?;
        out.serialize_field("previewWidth", &self.preview_width)?;
        out.serialize_field("dualSplit", &self.dual_split)?;
        out.serialize_field("growthDays", &self.growth_days)?;
        out.serialize_field("showReadme", &self.folder.show_readme)?;
        out.serialize_field("readmeOpen", &self.folder.readme_open)?;
        out.serialize_field("autoUpdate", &self.app.auto_update)?;
        out.serialize_field("haptics", &self.app.haptics)?;
        out.serialize_field("labels", &self.labels)?;
        out.serialize_field("followXyplorer", &self.app.follow_xyplorer)?;
        out.serialize_field("sidebarTiles", &self.sidebar.sidebar_tiles)?;
        out.serialize_field("sidebarFolded", &self.sidebar_folded)?;
        out.end()
    }
}

/// A connection to a Windows share (remote/smb.rs in glint-core): no password, which Windows Credential Manager keeps.
/// `id` is made from the first name it's given, and kept through renames.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RemoteConnection {
    pub id: String,
    pub name: String,
    /// The share's path (`\\nas\photos`, or a folder in it), where its folders start.
    pub endpoint: String,
    /// The user name to sign in with: "" for this account, or what Windows keeps for the server.
    pub user: String,
}

/// The kind a saved connection says it is: a Windows share's. Older versions had other kinds too (S3, WebDAV, SFTP
/// and rclone's clouds, gone after 0.18; a paired PC's folders, gone in 0.12) and read the kind to tell them apart.
const SHARE: &str = "smb";

impl Serialize for RemoteConnection {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct as _;
        let mut out = serializer.serialize_struct("RemoteConnection", 5)?;
        out.serialize_field("id", &self.id)?;
        out.serialize_field("name", &self.name)?;
        out.serialize_field("kind", SHARE)?;
        out.serialize_field("endpoint", &self.endpoint)?;
        out.serialize_field("user", &self.user)?;
        out.end()
    }
}

/// A folder's own view, as last set there: its columns, its sort, list or grid, and when (the least lately
/// set are forgotten first).
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct FolderView {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<ColumnId>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort: Option<Sort>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<ViewMode>,
    /// Unix milliseconds.
    pub at: i64,
}

/// A change to a folder's view: fields that are `None` are left as they are (`Omit<Partial<FolderView>, 'at'>`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FolderViewPatch {
    pub columns: Option<Vec<ColumnId>>,
    pub sort: Option<Sort>,
    pub view: Option<ViewMode>,
}

/// A name search kept in the sidebar: what was typed, and the folder it searches (`THIS_PC`: every drive).
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SavedSearch {
    pub query: String,
    pub folder: String,
}

/// Everything the app keeps between runs. The fields are in the order they are saved in.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub query: String,
    pub path: String,
    pub history: Vec<HistoryItem>,
    pub options: SearchOptions,
    pub settings: Settings,
    pub mode: Mode,
    pub pinned: Vec<String>,
    /// The names pinned places were given in the sidebar ("nShare" for `\\192.168.1.6\share`), by their path as it
    /// is in `pinned`; the rest go by their own. Not written while empty.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pin_names: BTreeMap<String, String>,
    pub saved_searches: Vec<SavedSearch>,
    pub remotes: Vec<RemoteConnection>,
    pub last_folder: Option<String>,
    pub session: Option<Session>,
    /// Layouts kept under a name, in the order they were first saved. Not written while empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub workspaces: Vec<Workspace>,
    /// Folders opened, for ranking in the command palette.
    pub visits: OrderedMap<Visit>,
    /// Each folder's own view, by its path in lower case.
    pub folder_views: OrderedMap<FolderView>,
    /// The tags used lately, most recent first. Not written while empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent_tags: Vec<String>,
    /// The notices already shown, by key, and the value each was shown for. Not written while empty.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub notices: BTreeMap<String, String>,
}

impl Default for AppState {
    fn default() -> Self {
        AppState {
            query: String::new(),
            path: String::new(),
            history: Vec::new(),
            options: SearchOptions::default(),
            settings: Settings::default(),
            mode: Mode::Files,
            pinned: Vec::new(),
            pin_names: BTreeMap::new(),
            saved_searches: Vec::new(),
            remotes: Vec::new(),
            last_folder: None,
            session: None,
            workspaces: Vec::new(),
            visits: OrderedMap::new(),
            folder_views: OrderedMap::new(),
            recent_tags: Vec::new(),
            notices: BTreeMap::new(),
        }
    }
}

/// Reads a saved object field by field, so one value this version does not understand (an unknown enum
/// value from a newer Glint, a field of the wrong type) costs only that field, which keeps its default,
/// and not the whole file. Missing fields keep their defaults too, and anything that isn't an object gives
/// the type's default. Each line is the JSON name and the Rust field it is read into.
macro_rules! lenient_deserialize {
    ($ty:ty { $($json:literal => $($field:ident).+),* $(,)? }) => {
        impl<'de> Deserialize<'de> for $ty {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let value = serde_json::Value::deserialize(deserializer)?;
                let mut out = <$ty>::default();
                if let serde_json::Value::Object(mut map) = value {
                    $(
                        if let Some(raw) = map.remove($json) {
                            if let Ok(parsed) = serde_json::from_value(raw) {
                                out.$($field).+ = parsed;
                            }
                        }
                    )*
                }
                Ok(out)
            }
        }
    };
}

lenient_deserialize!(HistoryItem { "query" => query, "path" => path, "timestamp" => timestamp });
lenient_deserialize!(SearchOptions {
    "caseSensitive" => matching.case_sensitive,
    "wholeWord" => matching.whole_word,
    "regex" => matching.regex,
    "documents" => documents,
    "ocr" => ocr,
});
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
lenient_deserialize!(ColumnWidths {
    "date" => date,
    "type" => r#type,
    "size" => size,
    "taken" => taken,
    "dimensions" => dimensions,
    "duration" => duration,
    "artist" => artist,
    "album" => album,
    "label" => label,
    "tags" => tags,
    "comment" => comment,
});
lenient_deserialize!(Settings {
    "theme" => theme,
    "backdrop" => backdrop,
    "accent" => accent,
    "fontSize" => font_size,
    "showLineNumbers" => text_search.show_line_numbers,
    "defaultSearchPath" => default_search_path,
    "maxResults" => max_results,
    "autoOpenPreview" => preview.auto_open_preview,
    "confirmBeforeReplace" => text_search.confirm_before_replace,
    "editorPath" => editor_path,
    "exclusions" => exclusions,
    "saveSearchHistory" => text_search.save_search_history,
    "maxHistoryItems" => max_history_items,
    "startFolder" => start_folder,
    "restoreTabs" => startup.restore_tabs,
    "showHidden" => show_hidden,
    "foldersFirst" => folders_first,
    "groupBy" => group_by,
    "showPreviewPane" => preview.show_preview_pane,
    "folderTree" => sidebar.folder_tree,
    "treeFollows" => sidebar.tree_follows,
    "perFolderViews" => folder.per_folder_views,
    "listColumns" => list_columns,
    "galleryFolders" => gallery_folders,
    "copyQueue" => file_ops.copy_queue,
    "verifyCopies" => file_ops.verify_copies,
    "listThumbnails" => preview.list_thumbnails,
    "tileSize" => tile_size,
    "confirmDelete" => file_ops.confirm_delete,
    "sort" => sort,
    "findRespectIgnore" => find_respect_ignore,
    "findMaxResults" => find_max_results,
    "findExclusions" => find_exclusions,
    "quickShortcut" => quick_shortcut,
    "keepInTray" => startup.keep_in_tray,
    "startWithWindows" => startup.start_with_windows,
    "compareSubfolders" => compare.subfolders,
    "compareContents" => compare.contents,
    "columns" => columns,
    "previewWidth" => preview_width,
    "dualSplit" => dual_split,
    "growthDays" => growth_days,
    "showReadme" => folder.show_readme,
    "readmeOpen" => folder.readme_open,
    "autoUpdate" => app.auto_update,
    "haptics" => app.haptics,
    "labels" => labels,
    "followXyplorer" => app.follow_xyplorer,
    "sidebarTiles" => sidebar.sidebar_tiles,
    "sidebarFolded" => sidebar_folded,
});
impl<'de> Deserialize<'de> for RemoteConnection {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let mut out = RemoteConnection::default();
        // A connection of another kind loads as nothing, which `parse_persisted` drops.
        if value.get("kind").and_then(serde_json::Value::as_str) != Some(SHARE) {
            return Ok(out);
        }
        if let serde_json::Value::Object(mut map) = value {
            macro_rules! field {
                ($($json:literal => $field:ident),*) => {$(
                    if let Some(raw) = map.remove($json) {
                        if let Ok(parsed) = serde_json::from_value(raw) {
                            out.$field = parsed;
                        }
                    }
                )*};
            }
            field!("id" => id, "name" => name, "endpoint" => endpoint, "user" => user);
        }
        Ok(out)
    }
}
lenient_deserialize!(FolderView { "columns" => columns, "sort" => sort, "view" => view, "at" => at });
lenient_deserialize!(SavedSearch { "query" => query, "folder" => folder });
lenient_deserialize!(AppState {
    "query" => query,
    "path" => path,
    "history" => history,
    "options" => options,
    "settings" => settings,
    "mode" => mode,
    "pinned" => pinned,
    "pinNames" => pin_names,
    "savedSearches" => saved_searches,
    "remotes" => remotes,
    "lastFolder" => last_folder,
    "session" => session,
    "workspaces" => workspaces,
    "visits" => visits,
    "folderViews" => folder_views,
    "recentTags" => recent_tags,
    "notices" => notices,
});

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
        .retain(|path, name| !name.trim().is_empty() && pinned.iter().any(|p| p == path));
    Some(state)
}

impl AppState {
    /// Whether `value` (a version, say) is new for the notice `key`, and remembers it: a notice shown once per
    /// value. `"offer-instant-search"` with `"1"` is once ever.
    pub fn first_notice(&mut self, key: &str, value: &str) -> bool {
        if self.notices.get(key).is_some_and(|seen| seen == value) {
            return false;
        }
        self.notices.insert(key.to_string(), value.to_string());
        true
    }

    /// Remembers a search at the top, once: an older one with the same text and folder moves up. Kept
    /// only if `settings.save_search_history`; `now` is Unix milliseconds.
    pub fn add_to_history(&mut self, query: &str, path: &str, now: i64) {
        if !self.settings.text_search.save_search_history {
            return;
        }
        let mut history = vec![HistoryItem {
            query: query.to_string(),
            path: path.to_string(),
            timestamp: now,
        }];
        history.extend(
            self.history
                .iter()
                .filter(|h| h.query != query || h.path != path)
                .cloned(),
        );
        // Never let a bad value wipe history: at least 10 are kept.
        let keep = (self.settings.max_history_items as usize).max(10);
        history.truncate(keep);
        self.history = history;
    }

    /// Forgets one search (a recent search's × button, or Delete on it).
    pub fn remove_from_history(&mut self, query: &str, path: &str) {
        self.history.retain(|h| h.query != query || h.path != path);
    }

    /// Sets one of the search switches.
    pub fn set_option(&mut self, key: SearchOptionKey, value: bool) {
        let o = &mut self.options;
        match key {
            SearchOptionKey::CaseSensitive => o.matching.case_sensitive = value,
            SearchOptionKey::WholeWord => o.matching.whole_word = value,
            SearchOptionKey::Regex => o.matching.regex = value,
            SearchOptionKey::Documents => o.documents = value,
            SearchOptionKey::Ocr => o.ocr = value,
        }
    }

    /// Pins a folder, or unpins it if it's pinned (and forgets the name it was given in the sidebar).
    pub fn toggle_pin(&mut self, path: &str) {
        if self.pinned.iter().any(|p| p == path) {
            self.pinned.retain(|p| p != path);
            self.pin_names.remove(path);
        } else {
            self.pinned.push(path.to_string());
        }
    }

    /// The name a pinned place was given in the sidebar, if it was given one.
    pub fn pin_name(&self, path: &str) -> Option<&str> {
        self.pin_names.get(path).map(String::as_str)
    }

    /// Gives a pinned place a name of its own in the sidebar: its words with single spaces between, at most
    /// [`LONGEST_PIN_NAME`] characters. A name with nothing in it gives the place back its own. `false` for a path
    /// that isn't pinned.
    pub fn name_pin(&mut self, path: &str, name: &str) -> bool {
        if !self.pinned.iter().any(|p| p == path) {
            return false;
        }
        let name = clean_pin_name(name);
        if name.is_empty() {
            self.pin_names.remove(path);
        } else {
            self.pin_names.insert(path.to_string(), name);
        }
        true
    }

    /// The workspace with this id.
    #[must_use]
    pub fn workspace(&self, id: &str) -> Option<&Workspace> {
        self.workspaces.iter().find(|w| w.id == id && !w.id.is_empty())
    }

    /// Keeps `layout` (its id and name are ignored) under `name`. A name another workspace has, in any case,
    /// replaces that workspace's layout and keeps its place, id and the name as it is now typed. Returns the id,
    /// or `None` for a name with nothing in it, a layout without a tab, or a new name when [`MOST_WORKSPACES`]
    /// are kept already.
    pub fn save_workspace(&mut self, name: &str, mut layout: Workspace) -> Option<String> {
        let name = clean_workspace_name(name);
        if name.is_empty() || layout.session.panes.iter().all(|p| p.paths.is_empty()) {
            return None;
        }
        layout.name.clone_from(&name);
        // What an older or hand-edited file left without an id or a name is not a workspace.
        self.workspaces.retain(|w| !w.id.is_empty() && !w.name.is_empty());
        let lower = name.to_lowercase();
        if let Some(kept) = self.workspaces.iter_mut().find(|w| w.name.to_lowercase() == lower) {
            layout.id.clone_from(&kept.id);
            *kept = layout;
            return Some(kept.id.clone());
        }
        if self.workspaces.len() >= MOST_WORKSPACES {
            return None;
        }
        let next = self
            .workspaces
            .iter()
            .filter_map(|w| w.id.strip_prefix("ws-").and_then(|n| n.parse::<u64>().ok()))
            .max()
            .map_or(1, |n| n + 1);
        layout.id = format!("ws-{next}");
        let id = layout.id.clone();
        self.workspaces.push(layout);
        Some(id)
    }

    /// Gives a workspace another name. `false` if there is no such workspace, the name has nothing in it, or
    /// another workspace has it (in any case); the workspace's own name may change case.
    pub fn rename_workspace(&mut self, id: &str, name: &str) -> bool {
        let name = clean_workspace_name(name);
        let lower = name.to_lowercase();
        if name.is_empty() || self.workspace(id).is_none() {
            return false;
        }
        if self
            .workspaces
            .iter()
            .any(|w| w.id != id && w.name.to_lowercase() == lower)
        {
            return false;
        }
        match self.workspaces.iter_mut().find(|w| w.id == id) {
            Some(w) => {
                w.name = name;
                true
            }
            None => false,
        }
    }

    /// Forgets a workspace. `false` if there was none with this id.
    pub fn delete_workspace(&mut self, id: &str) -> bool {
        let before = self.workspaces.len();
        self.workspaces.retain(|w| w.id != id);
        self.workspaces.len() != before
    }

    /// Keeps the search in the sidebar, or takes it out if it's there. The folder compares ignoring case.
    pub fn toggle_saved_search(&mut self, search: SavedSearch) {
        let folder = search.folder.to_lowercase();
        let same = |s: &SavedSearch| s.query == search.query && s.folder.to_lowercase() == folder;
        if self.saved_searches.iter().any(same) {
            self.saved_searches.retain(|s| !same(s));
        } else {
            self.saved_searches.push(search);
        }
    }

    /// Adds a connection, or changes the one with its id.
    pub fn save_remote(&mut self, remote: RemoteConnection) {
        match self.remotes.iter_mut().find(|r| r.id == remote.id) {
            Some(slot) => *slot = remote,
            None => self.remotes.push(remote),
        }
    }

    /// Removes a connection.
    pub fn remove_remote(&mut self, id: &str) {
        self.remotes.retain(|r| r.id != id);
    }

    /// Changes a folder's own view (`None` for none: it's like other folders of its kind again). Past
    /// [`MAX_FOLDER_VIEWS`], the least lately set are forgotten. `now` is Unix milliseconds.
    pub fn set_folder_view(&mut self, path: &str, view: Option<FolderViewPatch>, now: i64) {
        let key = path.to_lowercase();
        match view {
            None => {
                self.folder_views.remove(&key);
            }
            Some(change) => {
                let mut next = self.folder_views.get(&key).cloned().unwrap_or_default();
                if change.columns.is_some() {
                    next.columns = change.columns;
                }
                if change.sort.is_some() {
                    next.sort = change.sort;
                }
                if change.view.is_some() {
                    next.view = change.view;
                }
                next.at = now;
                self.folder_views.insert(key, next);
            }
        }
        let len = self.folder_views.len();
        if len > MAX_FOLDER_VIEWS {
            let mut keys: Vec<(String, i64)> = self.folder_views.iter().map(|(k, v)| (k.to_string(), v.at)).collect();
            keys.sort_by_key(|(_, at)| *at); // a stable sort
            for (old, _) in keys.into_iter().take(len - MAX_FOLDER_VIEWS) {
                self.folder_views.remove(&old);
            }
        }
    }

    /// Counts a visit to a folder. Past [`MAX_VISITS`], the least used are forgotten, as zoxide ages its
    /// database. `now` is Unix milliseconds.
    pub fn record_visit(&mut self, path: &str, now: i64) {
        let count = self.visits.get(path).map_or(0, |v| v.count).saturating_add(1);
        self.visits.insert(path.to_string(), Visit { count, last: now });
        let len = self.visits.len();
        if len > MAX_VISITS {
            let mut ranked: Vec<(String, f64)> = self
                .visits
                .iter()
                .map(|(k, v)| (k.to_string(), frecency(v, now)))
                .collect();
            ranked.sort_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
            for (old, _) in ranked.into_iter().take(len - MAX_VISITS) {
                self.visits.remove(&old);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const HOUR: i64 = 3_600_000;

    const DEFAULT_EXCLUSIONS: &str = concat!(
        r#"["node_modules",".git","dist","build","bin","obj",".vs",".idea","#,
        r#""__pycache__",".cache","vendor","packages",".nuget","coverage","#,
        r#""*.exe","*.dll","*.so","*.dylib","*.pdb","*.lib","*.a","*.o","#,
        r#""*.png","*.jpg","*.jpeg","*.gif","*.ico","*.svg","*.webp","*.bmp","#,
        r#""*.zip","*.rar","*.7z","*.tar","*.gz","#,
        r#""*.pdf","*.woff","*.woff2","*.ttf","*.eot","#,
        r#""package-lock.json","yarn.lock","pnpm-lock.yaml"]"#
    );

    /// The initial state as it is saved, written out by hand.
    fn expected_default_json() -> String {
        let settings = format!(
            concat!(
                r#"{{"theme":"system","backdrop":"mica","accent":"glint","fontSize":"medium","#,
                r#""showLineNumbers":true,"defaultSearchPath":"","maxResults":10000,"autoOpenPreview":true,"#,
                r#""confirmBeforeReplace":true,"editorPath":"","exclusions":{},"saveSearchHistory":true,"#,
                r#""maxHistoryItems":1000,"startFolder":"home","restoreTabs":true,"showHidden":false,"#,
                r#""foldersFirst":true,"groupBy":"none","showPreviewPane":true,"folderTree":true,"#,
                r#""treeFollows":false,"perFolderViews":true,"listColumns":["modified","type","size"],"#,
                r#""galleryFolders":[],"copyQueue":false,"verifyCopies":true,"listThumbnails":true,"#,
                r#""tileSize":"medium","confirmDelete":false,"sort":{{"key":"name","desc":false}},"#,
                r#""findRespectIgnore":false,"findMaxResults":50000,"findExclusions":["node_modules",".git"],"#,
                r#""quickShortcut":"Ctrl+Alt+F","keepInTray":false,"startWithWindows":false,"#,
                r#""compareSubfolders":false,"compareContents":false,"columns":{{}},"previewWidth":null,"#,
                r#""dualSplit":null,"growthDays":7,"showReadme":true,"readmeOpen":false,"#,
                r#""autoUpdate":true,"haptics":true,"#,
                r#""labels":[{{"name":"Red","color":15680580}},{{"name":"Orange","color":16347926}},"#,
                r#"{{"name":"Yellow","color":15381256}},{{"name":"Green","color":2278750}},"#,
                r#"{{"name":"Blue","color":3900150}},{{"name":"Purple","color":11032055}},"#,
                r#"{{"name":"Gray","color":10265519}}],"followXyplorer":false,"sidebarTiles":true,"sidebarFolded":[]}}"#
            ),
            DEFAULT_EXCLUSIONS
        );
        format!(
            concat!(
                r#"{{"state":{{"query":"","path":"","history":[],"#,
                r#""options":{{"caseSensitive":false,"wholeWord":false,"regex":false,"#,
                r#""documents":false,"ocr":false}},"settings":{},"mode":"files","pinned":[],"#,
                r#""savedSearches":[],"remotes":[],"lastFolder":null,"session":null,"visits":{{}},"#,
                r#""folderViews":{{}}}},"version":0}}"#
            ),
            settings
        )
    }

    #[test]
    fn default_state_serializes_to_what_the_old_app_saved() {
        let json = persisted_json(&AppState::default()).unwrap();
        assert_eq!(json, expected_default_json());
    }

    #[test]
    fn default_settings_values() {
        let s = Settings::default();
        assert_eq!(s.theme, Theme::System);
        assert_eq!(s.max_results, Some(10000));
        assert_eq!(s.max_history_items, 1000);
        assert_eq!(s.exclusions.len(), 14 + 8 + 8 + 5 + 5 + 3);
        assert_eq!(s.quick_shortcut.as_deref(), Some("Ctrl+Alt+F"));
        assert_eq!(
            s.sort,
            Sort {
                key: SortKey::Name,
                desc: false
            }
        );
        assert_eq!(s.tile_size, TileSize::Medium);
        assert_eq!(s.find_max_results, Some(50000));
        assert_eq!(s.growth_days, 7);
    }

    #[test]
    fn notices_and_recent_tags_are_saved_and_loaded() {
        let mut state = AppState::default();
        assert!(state.first_notice("offer-instant-search", "1"));
        assert!(state.first_notice("service-update-notice", "0.9.5"));
        state.recent_tags = vec!["Work".into(), "Blue".into()];
        let json = persisted_json(&state).unwrap();
        assert!(json.contains(r#""recentTags":["Work","Blue"]"#), "{json}");
        assert!(
            json.contains(r#""notices":{"offer-instant-search":"1","service-update-notice":"0.9.5"}"#),
            "{json}"
        );
        let mut back = load_persisted(&json);
        assert_eq!(back, state);
        // Once ever, and once per value.
        assert!(!back.first_notice("offer-instant-search", "1"));
        assert!(!back.first_notice("service-update-notice", "0.9.5"));
        assert!(back.first_notice("service-update-notice", "0.9.6"));
        assert!(!back.first_notice("service-update-notice", "0.9.6"));
        // A wrong-typed value costs only that field.
        let odd = load_persisted(r#"{"state":{"recentTags":5,"notices":{"a":"b"}},"version":0}"#);
        assert_eq!(odd.recent_tags, Vec::<String>::new());
        assert_eq!(odd.notices.get("a").map(String::as_str), Some("b"));
    }

    #[test]
    fn saved_default_state_loads_back_equal() {
        let json = persisted_json(&AppState::default()).unwrap();
        assert_eq!(load_persisted(&json), AppState::default());
    }

    #[test]
    fn persisted_json_missing_fields_gets_defaults() {
        // An older file: few settings, no savedSearches, remotes, folderViews or newer options.
        let text = r#"{"state":{"query":"abc","history":[{"query":"q","path":"C:\\","timestamp":5}],
            "options":{"regex":true},"settings":{"theme":"dark","showHidden":true,"maxResults":null},
            "pinned":["C:\\a"]},"version":0}"#;
        let s = load_persisted(text);
        assert_eq!(s.query, "abc");
        assert_eq!(
            s.history,
            vec![HistoryItem {
                query: "q".into(),
                path: "C:\\".into(),
                timestamp: 5
            }]
        );
        assert!(s.options.matching.regex && !s.options.documents);
        assert_eq!(s.settings.theme, Theme::Dark);
        assert!(s.settings.show_hidden);
        assert_eq!(s.settings.max_results, None);
        assert_eq!(s.settings.max_history_items, 1000);
        assert_eq!(s.settings.exclusions, Settings::default().exclusions);
        assert_eq!(s.settings.quick_shortcut.as_deref(), Some("Ctrl+Alt+F"));
        assert_eq!(s.pinned, vec!["C:\\a".to_string()]);
        assert!(s.saved_searches.is_empty() && s.visits.is_empty());
        assert_eq!(s.mode, Mode::Files);
    }

    #[test]
    fn persisted_json_with_a_state_of_nothing_or_another_version_is_the_defaults() {
        assert_eq!(load_persisted(r#"{"version":0}"#), AppState::default());
        assert_eq!(
            load_persisted(r#"{"state":{"query":"x"},"version":1}"#),
            AppState::default()
        );
        assert_eq!(load_persisted(r#"{"state":{"query":"x"}}"#), AppState::default());
        assert_eq!(load_persisted("not json"), AppState::default());
        assert_eq!(load_persisted(""), AppState::default());
        assert!(parse_persisted(r#"{"state":{"query":"x"},"version":0}"#).is_some_and(|s| s.query == "x"));
        for text in [
            r#"{"version":0}"#,
            r#"{"state":{"query":"x"},"version":1}"#,
            r#"{"state":{"query":"x"}}"#,
            r#"{"state":null,"version":0}"#,
            "not json",
            "",
        ] {
            assert!(parse_persisted(text).is_none(), "{text}");
        }
    }

    #[test]
    fn optional_fields_round_trip_and_stay_out_when_unset() {
        let mut state = AppState::default();
        state.settings.columns.size = Some(120.5);
        state.settings.start_folder = StartFolder::ThisPc;
        state.session = Some(Session {
            dual: true,
            active_pane: 1,
            panes: vec![SessionPane {
                paths: vec!["C:\\".into()],
                active: 0,
                views: None,
            }],
        });
        let json = persisted_json(&state).unwrap();
        assert!(json.contains(r#""columns":{"size":120.5}"#) && json.contains(r#""startFolder":"thispc""#));
        assert!(json.contains(r#""session":{"dual":true,"activePane":1,"panes":[{"paths":["C:\\"],"active":0}]}"#));
        assert_eq!(load_persisted(&json), state);
    }

    #[test]
    fn history_moves_repeats_up_and_keeps_at_least_ten() {
        let mut s = AppState::default();
        s.add_to_history("a", "C:\\", 1);
        s.add_to_history("b", "C:\\", 2);
        s.add_to_history("a", "C:\\", 3);
        let order: Vec<_> = s.history.iter().map(|h| (h.query.as_str(), h.timestamp)).collect();
        assert_eq!(order, vec![("a", 3), ("b", 2)]);
        s.remove_from_history("b", "C:\\");
        assert_eq!(s.history.len(), 1);
        s.settings.max_history_items = 0;
        for i in 0..30 {
            s.add_to_history(&format!("q{i}"), "", i);
        }
        assert_eq!(s.history.len(), 10);
        assert_eq!(s.history[0].query, "q29");
        s.settings.text_search.save_search_history = false;
        s.add_to_history("never", "", 99);
        assert_eq!(s.history.len(), 10);
        assert_eq!(s.history[0].query, "q29");
    }

    #[test]
    fn search_options_switch_on_and_off() {
        let mut s = AppState::default();
        s.set_option(SearchOptionKey::Documents, true);
        assert!(s.options.documents);
        s.set_option(SearchOptionKey::Documents, false);
        assert!(!s.options.documents);
        s.set_option(SearchOptionKey::Regex, true);
        assert!(s.options.matching.regex);
    }

    #[test]
    fn a_windows_shares_connection_is_saved_as_older_versions_read_it() {
        let share = RemoteConnection {
            id: "nshare".into(),
            name: "nShare".into(),
            endpoint: "\\\\192.168.1.6\\share".into(),
            user: "ali".into(),
        };
        let text = serde_json::to_string(&share).expect("json");
        assert!(text.contains(r#""kind":"smb""#), "{text}");
        let back: RemoteConnection = serde_json::from_str(&text).expect("read back");
        assert_eq!(back, share);
    }

    #[test]
    fn a_pinned_share_takes_a_name_of_its_own_which_is_kept_and_goes_with_its_pin() {
        let share = "\\\\192.168.1.6\\share";
        let mut s = AppState::default();
        // Only a pinned place has a name in the sidebar.
        assert!(!s.name_pin(share, "nShare"));
        assert!(s.pin_names.is_empty());
        s.toggle_pin(share);
        s.toggle_pin("D:\\Work");
        assert!(s.name_pin(share, "  my   NAS\tshare "));
        assert_eq!(s.pin_name(share), Some("my NAS share"));
        assert!(s.name_pin(share, "nShare"));
        assert_eq!(s.pin_name(share), Some("nShare"));
        assert_eq!(s.pin_name("D:\\Work"), None);
        // A long name is cut; nothing at all gives the share back its own.
        assert!(s.name_pin("D:\\Work", &"x".repeat(LONGEST_PIN_NAME + 9)));
        assert_eq!(
            s.pin_name("D:\\Work").map(|n| n.chars().count()),
            Some(LONGEST_PIN_NAME)
        );
        assert!(s.name_pin("D:\\Work", "   "));
        assert_eq!(s.pin_name("D:\\Work"), None);

        // Kept between runs, as "pinNames"; a state without any is written as before.
        let text = persisted_json(&s).expect("json");
        assert!(
            text.contains(r#""pinNames":{"\\\\192.168.1.6\\share":"nShare"}"#),
            "{text}"
        );
        assert!(!persisted_json(&AppState::default()).expect("json").contains("pinNames"));
        let back = load_persisted(&text);
        assert_eq!(back.pin_name(share), Some("nShare"));
        assert_eq!(back.pinned, s.pinned);

        // A name for a place no longer pinned (a file another version saved), or an empty one, is dropped.
        let stale = r#"{"state":{"pinned":["D:\\Work"],
            "pinNames":{"D:\\Work":"  ","\\\\gone\\share":"Gone","D:\\Other":"x"}},"version":0}"#;
        assert!(load_persisted(stale).pin_names.is_empty());

        // Unpinning forgets the name: pinned again, the share goes by its own.
        s.toggle_pin(share);
        assert_eq!(s.pin_name(share), None);
        s.toggle_pin(share);
        assert_eq!(s.pin_name(share), None);
    }

    #[test]
    fn pins_saved_searches_and_remotes_toggle_and_replace() {
        let mut s = AppState::default();
        s.toggle_pin("C:\\a");
        s.toggle_pin("C:\\b");
        s.toggle_pin("C:\\a");
        assert_eq!(s.pinned, vec!["C:\\b".to_string()]);
        let search = SavedSearch {
            query: "x".into(),
            folder: "C:\\Docs".into(),
        };
        s.toggle_saved_search(search);
        s.toggle_saved_search(SavedSearch {
            query: "x".into(),
            folder: "c:\\docs".into(),
        });
        assert_eq!(s.saved_searches, []);
        s.toggle_saved_search(SavedSearch {
            query: "x".into(),
            folder: "C:\\Docs".into(),
        });
        s.toggle_saved_search(SavedSearch {
            query: "y".into(),
            folder: "C:\\Docs".into(),
        });
        assert_eq!(s.saved_searches.len(), 2);
        s.save_remote(RemoteConnection {
            id: "a".into(),
            name: "one".into(),
            ..Default::default()
        });
        s.save_remote(RemoteConnection {
            id: "b".into(),
            ..Default::default()
        });
        s.save_remote(RemoteConnection {
            id: "a".into(),
            name: "renamed".into(),
            ..Default::default()
        });
        assert_eq!(s.remotes.len(), 2);
        assert_eq!(s.remotes[0].name, "renamed");
        s.remove_remote("a");
        assert_eq!(s.remotes.len(), 1);
    }

    #[test]
    fn folder_views_merge_by_lower_case_path_and_forget_the_oldest() {
        let mut s = AppState::default();
        let grid = FolderViewPatch {
            view: Some(ViewMode::Grid),
            ..Default::default()
        };
        s.set_folder_view("C:\\Photos", Some(grid), 10);
        let sort = Sort {
            key: SortKey::Size,
            desc: true,
        };
        s.set_folder_view(
            "c:\\PHOTOS",
            Some(FolderViewPatch {
                sort: Some(sort),
                ..Default::default()
            }),
            20,
        );
        assert_eq!(s.folder_views.len(), 1);
        let v = s.folder_views.get("c:\\photos").unwrap();
        assert_eq!((v.view, v.sort, v.at), (Some(ViewMode::Grid), Some(sort), 20));
        s.set_folder_view("C:\\photos", None, 30);
        assert!(s.folder_views.is_empty());
        for i in 0..(MAX_FOLDER_VIEWS + 3) {
            s.set_folder_view(
                &format!("C:\\f{i}"),
                Some(FolderViewPatch::default()),
                i64::try_from(i).unwrap_or(i64::MAX),
            );
        }
        assert_eq!(s.folder_views.len(), MAX_FOLDER_VIEWS);
        assert!(!s.folder_views.contains_key("c:\\f0") && !s.folder_views.contains_key("c:\\f2"));
        assert!(s.folder_views.contains_key("c:\\f3"));
    }

    #[test]
    fn visits_count_and_forget_the_least_used() {
        let mut s = AppState::default();
        s.record_visit("C:\\a", 1000);
        s.record_visit("C:\\a", 2000);
        assert_eq!(s.visits.get("C:\\a"), Some(&Visit { count: 2, last: 2000 }));
        for i in 0..(MAX_VISITS + 2) {
            s.record_visit(&format!("C:\\d{i}"), 3000);
        }
        assert_eq!(s.visits.len(), MAX_VISITS);
        // The twice-visited folder outranks the once-visited ones; ties go to the earliest added.
        assert!(s.visits.contains_key("C:\\a"));
        assert!(!s.visits.contains_key("C:\\d0") && !s.visits.contains_key("C:\\d2"));
        assert!(s.visits.contains_key("C:\\d3"));
    }

    #[test]
    fn frecency_weights_by_age() {
        let v = Visit { count: 2, last: 0 };
        assert_eq!(frecency(&v, 0), 8.0);
        assert_eq!(frecency(&v, HOUR), 4.0);
        assert_eq!(frecency(&v, 24 * HOUR), 1.0);
        assert_eq!(frecency(&v, 7 * 24 * HOUR), 0.5);
    }

    #[test]
    fn unknown_enum_values_and_wrong_types_cost_only_their_field() {
        let text = r#"{"state":{"query":"keep","pinned":["C:/a"],
            "settings":{"tileSize":"gigantic","theme":"dark","language":"fr","groupBy":"git","maxHistoryItems":"many",
                "listColumns":["modified","bogus"],"showHidden":true,"sort":{"key":"name","desc":true}},
            "mode":"video",
            "visits":{"C:/a":{"count":3},"C:/b":{"last":9},"C:/c":{"count":2,"last":7}}},"version":0}"#;
        let s = load_persisted(text);
        let d = Settings::default();
        assert_eq!(s.query, "keep");
        assert_eq!(s.pinned, vec!["C:/a".to_string()]);
        assert_eq!(s.settings.tile_size, TileSize::Medium);
        // Group by Git, until 0.18.
        assert_eq!(s.settings.group_by, GroupBy::None);
        assert_eq!(s.settings.max_history_items, d.max_history_items);
        assert_eq!(s.settings.list_columns, d.list_columns);
        assert_eq!(s.settings.theme, Theme::Dark);
        assert!(s.settings.show_hidden);
        assert!(s.settings.sort.desc);
        assert_eq!(s.mode, Mode::Files);
        // A visit missing 'last' (or 'count') loads, and the entries around it are untouched.
        assert_eq!(s.visits.get("C:/a"), Some(&Visit { count: 3, last: 0 }));
        assert_eq!(s.visits.get("C:/b"), Some(&Visit { count: 0, last: 9 }));
        assert_eq!(s.visits.get("C:/c"), Some(&Visit { count: 2, last: 7 }));
        assert_eq!(s.visits.keys().collect::<Vec<_>>(), vec!["C:/a", "C:/b", "C:/c"]);
    }

    #[test]
    fn wrong_shaped_parts_load_as_defaults() {
        let text = r#"{"state":{"settings":"oops","options":[1],"history":[{"query":"q","timestamp":"x"}],
            "session":{"dual":true,"panes":[{"paths":["C:\\"],"views":["list","tiles"]}]},
            "remotes":[{"id":"r","kind":"smb","user":22}]},"version":0}"#;
        let s = load_persisted(text);
        assert_eq!(s.settings, Settings::default());
        assert_eq!(s.options, SearchOptions::default());
        assert_eq!(s.history.len(), 1);
        assert_eq!((s.history[0].query.as_str(), s.history[0].timestamp), ("q", 0));
        let session = s.session.unwrap();
        assert!(session.dual);
        assert_eq!(session.panes[0].paths, vec!["C:\\".to_string()]);
        assert_eq!(session.panes[0].views, None);
        assert_eq!((s.remotes[0].id.as_str(), s.remotes[0].user.as_str()), ("r", ""));
    }

    #[test]
    fn a_state_saved_with_what_0_12_removed_loads() {
        // 0.11 saved the documents search's By meaning, and remotes of paired PCs.
        let text = r#"{"state":{"options":{"documents":true,"ocr":true,"meaning":true,"regex":true},
            "settings":{"theme":"dark"},"pinned":["C:\\Work"],
            "remotes":[{"id":"laptop","name":"Laptop","kind":"device","host":"abc123"}]},"version":0}"#;
        let s = load_persisted(text);
        assert!(s.options.documents && s.options.ocr && s.options.matching.regex);
        assert_eq!(s.settings.theme, Theme::Dark);
        assert_eq!(s.pinned, vec!["C:\\Work".to_string()]);
        assert_eq!(s.remotes, []);
    }

    #[test]
    fn connections_of_kinds_glint_no_longer_has_go() {
        let text = r#"{"state":{"remotes":[
            {"id":"laptop","name":"Laptop","kind":"device","host":"abc123"},
            {"id":"box","name":"Box","kind":"sftp","host":"nas.local"},
            {"id":"bucket","kind":"s3","bucket":"photos"},
            {"id":"dav","kind":"webdav","endpoint":"https://nas/dav/"},
            {"id":"drive","kind":"rclone","rclone":"gdrive"},
            {"id":"nas","name":"NAS","kind":"smb","endpoint":"\\\\nas\\photos","viaRclone":true}]},"version":0}"#;
        let s = load_persisted(text);
        // A share once opened through rclone is a share like any.
        assert_eq!(
            s.remotes,
            [RemoteConnection {
                id: "nas".into(),
                name: "NAS".into(),
                endpoint: "\\\\nas\\photos".into(),
                user: String::new(),
            }]
        );
    }

    #[test]
    fn ordered_map_keeps_first_added_order_through_json() {
        let text = r#"{"z":{"count":1,"last":1},"a":{"count":2,"last":2}}"#;
        let m: OrderedMap<Visit> = serde_json::from_str(text).unwrap();
        assert_eq!(m.keys().collect::<Vec<_>>(), vec!["z", "a"]);
        assert_eq!(serde_json::to_string(&m).unwrap(), text);
    }

    // ---- Named workspaces --------------------------------------------------------------------------------

    fn layout(paths: &[&str], dual_split: Option<f64>) -> Workspace {
        Workspace {
            session: Session {
                dual: paths.len() > 1,
                active_pane: 0,
                panes: paths
                    .iter()
                    .map(|p| SessionPane {
                        paths: vec![(*p).to_string()],
                        active: 0,
                        views: Some(vec![ViewMode::Grid]),
                    })
                    .collect(),
            },
            dual_split,
            scrolls: vec![vec![Some(TabScroll {
                key: "dir:C:\\a".into(),
                top: 120.5,
            })]],
            ..Default::default()
        }
    }

    #[test]
    fn a_workspace_is_saved_under_a_name_and_the_same_name_replaces_it_in_place() {
        let mut s = AppState::default();
        let work = s.save_workspace("  Work  ", layout(&["C:\\a"], None)).unwrap();
        let photos = s
            .save_workspace("تقارير الصور", layout(&["C:\\p", "C:\\q"], Some(0.3)))
            .unwrap();
        assert_ne!(work, photos);
        assert_eq!(
            s.workspaces.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(),
            ["Work", "تقارير الصور"]
        );
        // Saved again, in any case: the layout is replaced where it was, with the id it had.
        let again = s.save_workspace("WORK", layout(&["C:\\b"], Some(0.6))).unwrap();
        assert_eq!(again, work);
        assert_eq!(s.workspaces.len(), 2);
        let w = s.workspace(&work).unwrap();
        assert_eq!((w.name.as_str(), w.dual_split), ("WORK", Some(0.6)));
        assert_eq!(w.session.panes[0].paths, ["C:\\b"]);
        // Nothing to keep: no name, or no tab.
        assert!(s.save_workspace("   ", layout(&["C:\\a"], None)).is_none());
        assert!(s.save_workspace("Empty", Workspace::default()).is_none());
        assert_eq!(s.workspaces.len(), 2);
    }

    #[test]
    fn ids_are_not_reused_after_a_delete_and_there_is_a_most() {
        let mut s = AppState::default();
        let a = s.save_workspace("a", layout(&["C:\\a"], None)).unwrap();
        let b = s.save_workspace("b", layout(&["C:\\a"], None)).unwrap();
        assert!(s.delete_workspace(&a));
        assert!(!s.delete_workspace(&a));
        let c = s.save_workspace("c", layout(&["C:\\a"], None)).unwrap();
        assert!(c != a && c != b, "{a} {b} {c}");
        for n in s.workspaces.len()..MOST_WORKSPACES {
            assert!(s.save_workspace(&format!("w{n}"), layout(&["C:\\a"], None)).is_some());
        }
        assert!(s.save_workspace("one too many", layout(&["C:\\a"], None)).is_none());
        // An existing one can still be saved over when the list is full.
        assert!(s.save_workspace("b", layout(&["C:\\z"], None)).is_some());
    }

    #[test]
    fn a_workspace_is_renamed_unless_the_name_is_empty_or_taken() {
        let mut s = AppState::default();
        let work = s.save_workspace("Work", layout(&["C:\\a"], None)).unwrap();
        let home = s.save_workspace("Home", layout(&["C:\\h"], None)).unwrap();
        assert!(s.rename_workspace(&work, "  Office   work "));
        assert_eq!(s.workspace(&work).unwrap().name, "Office work");
        assert!(
            !s.rename_workspace(&work, "home"),
            "another workspace has it, in any case"
        );
        assert!(!s.rename_workspace(&work, "  "));
        assert!(!s.rename_workspace("ws-99", "Anything"));
        // Its own name in another case is a rename, not a clash.
        assert!(s.rename_workspace(&home, "HOME"));
        assert_eq!(s.workspace(&home).unwrap().name, "HOME");
        let long = "x".repeat(200);
        assert!(s.rename_workspace(&home, &long));
        assert_eq!(s.workspace(&home).unwrap().name.chars().count(), LONGEST_WORKSPACE_NAME);
    }

    #[test]
    fn workspaces_survive_a_save_and_a_load_with_their_split_views_and_scrolls() {
        let mut s = AppState::default();
        let id = s
            .save_workspace("Photos", layout(&["C:\\p", "C:\\q"], Some(0.35)))
            .unwrap();
        let loaded = load_persisted(&persisted_json(&s).unwrap());
        assert_eq!(loaded.workspaces, s.workspaces);
        let w = loaded.workspace(&id).unwrap();
        assert!(w.session.dual);
        assert_eq!(w.session.panes[1].views, Some(vec![ViewMode::Grid]));
        assert_eq!(w.dual_split, Some(0.35));
        assert_eq!(
            w.scrolls[0][0],
            Some(TabScroll {
                key: "dir:C:\\a".into(),
                top: 120.5
            })
        );
        // The JSON names are camelCase, like the rest of the file.
        assert!(persisted_json(&s).unwrap().contains(r#""dualSplit":0.35"#));
    }

    #[test]
    fn a_state_saved_before_workspaces_loads_and_saves_without_them() {
        let text = r#"{"state":{"pinned":["C:\\Work"],"session":{"dual":false,"panes":[{"paths":["C:\\"],"active":0}]}},"version":0}"#;
        let s = load_persisted(text);
        assert_eq!(s.workspaces, []);
        assert_eq!(s.pinned, ["C:\\Work"]);
        assert!(s.session.is_some());
        // Nothing is written for none, so an older Glint reading the file sees what it always saw.
        assert!(!persisted_json(&s).unwrap().contains("workspaces"));
    }

    #[test]
    fn a_damaged_workspace_costs_only_itself() {
        let text = r#"{"state":{"pinned":["C:\\Work"],"workspaces":[
            {"id":"ws-1","name":"Good","session":{"dual":false,"activePane":0,"panes":[{"paths":["C:\\a"],"active":0,"views":["grid"]}]}},
            {"id":"ws-2","name":"Odd","session":{"dual":"yes","panes":7},"dualSplit":"wide","scrolls":"none"},
            "not an object",
            {"name":"No id"}]},"version":0}"#;
        let s = load_persisted(text);
        assert_eq!(s.pinned, ["C:\\Work"]);
        let kept: Vec<_> = s.workspaces.iter().map(|w| w.name.as_str()).collect();
        assert!(kept.contains(&"Good") && kept.contains(&"Odd"), "{kept:?}");
        assert!(s.workspaces.iter().all(|w| !w.id.is_empty() && !w.name.is_empty()));
        assert_eq!(s.workspace("ws-1").unwrap().session.panes[0].paths, ["C:\\a"]);
        // A field it can't read keeps its default.
        let odd = s.workspace("ws-2").unwrap();
        assert_eq!(
            (odd.dual_split, odd.scrolls.len(), odd.session.panes.len()),
            (None, 0, 0)
        );
        // And a workspace in the list that isn't a real one is not offered a second time as a new id.
        let mut s = s;
        let next = s.save_workspace("New", layout(&["C:\\n"], None)).unwrap();
        assert_eq!(next, "ws-3");
    }

    #[test]
    fn workspace_names_are_single_spaced_and_not_too_long() {
        assert_eq!(clean_workspace_name("  a \t b\n c  "), "a b c");
        assert_eq!(clean_workspace_name(""), "");
        assert_eq!(
            clean_workspace_name(&"é".repeat(100)).chars().count(),
            LONGEST_WORKSPACE_NAME
        );
    }
}
