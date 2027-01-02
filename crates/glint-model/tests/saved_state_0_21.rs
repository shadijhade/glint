//! Saved state as 0.21.0 writes it. `fixtures/saved_state_0_21_0.json` holds a place of each kind in every field
//! that keeps one, and no field at its default, so a field that stops loading shows.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

use glint_model::columns::ColumnId;
use glint_model::entries::{FoldersAt, Sort, SortKey};
use glint_model::grid::TileSize;
use glint_model::groups::GroupBy;
use glint_model::marks::Label;
use glint_model::menu_rows::MenuRows;
use glint_model::rank::Visit;
use glint_model::shortcuts::Shortcuts;
use glint_model::store::{
    Accent, AppSettings, AppState, ArchiveSettings, Backdrop, CleanupSettings, CloudSettings, ColumnWidths,
    CompareSettings, DragSettings, DriveTileSettings, FileOpSettings, FolderSettings, FolderView, FontSize,
    ForGoodSettings, GridSettings, HiddenSettings, HistoryItem, InstantSettings, InterfaceSize, ListSettings,
    MarkSettings, MatchOptions, Mode, NamingSettings, OrderedMap, PanesSettings, PinnedSettings, PreviewPlace,
    PreviewSettings, PropertiesSettings, QuickLookSettings, RailSettings, RecentSettings, RemoteConnection,
    RightClickSettings, RowHeights, SavedSearch, SearchOptions, Session, SessionPane, Settings, SidebarSettings,
    StartFolder, StartupSettings, StatusSettings, StripSettings, TabScroll, TabSettings, TextSearchSettings,
    TextSettings, TextWeight, Theme, ThisPcSettings, ThumbnailSettings, TitleBarSettings, TransferSettings,
    TraySettings, TreeSettings, VideoSettings, ViewMode, WindowsIcons, Workspace, parse_persisted, persisted_json,
};
use glint_model::{Location, Place};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

const SAVED: &str = include_str!("fixtures/saved_state_0_21_0.json");

/// Settings that came after 0.21.0, which the file doesn't have, and what Glint writes for each of them now.
const NEWER: [(&str, &str); 3] = [
    ("windowsPreviewers", r#","windowsPreviewers":true"#),
    ("previewDetailsOpen", r#","previewDetailsOpen":false"#),
    ("previewLabelsOpen", r#","previewLabelsOpen":false"#),
];

/// The fields of the saved state, in the order they are written.
const STATE_FIELDS: [&str; 17] = [
    "query",
    "path",
    "history",
    "options",
    "settings",
    "mode",
    "pinned",
    "pinNames",
    "savedSearches",
    "remotes",
    "lastFolder",
    "session",
    "workspaces",
    "visits",
    "folderViews",
    "recentTags",
    "notices",
];

/// The settings that hold a file's path rather than a place, read through `glint_model::path_json`.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FilePaths {
    #[serde(with = "glint_model::path_json")]
    editor_path: PathBuf,
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn locations(items: &[&str]) -> Vec<Location> {
    items.iter().map(|item| Location::parse(item)).collect()
}

fn ordered<V>(entries: Vec<(&str, V)>) -> OrderedMap<V> {
    let mut map = OrderedMap::new();
    for (key, value) in entries {
        map.insert(key.to_string(), value);
    }
    map
}

/// What the fixture holds.
#[expect(
    clippy::too_many_lines,
    reason = "every field of the state, each with a value of its own"
)]
fn expected() -> AppState {
    AppState {
        pinned_sets: Vec::new(),
        query: "invoice".to_string(),
        path: Location::parse(r"D:\Projects"),
        history: vec![
            HistoryItem {
                query: "invoice".to_string(),
                path: Location::parse(r"D:\Projects"),
                timestamp: 1_765_100_000_000,
            },
            HistoryItem {
                query: "*.raw".to_string(),
                path: Location::parse(r"\\nas\photos\2024"),
                timestamp: 1_765_000_000_000,
            },
            HistoryItem {
                query: "notes".to_string(),
                path: Location::parse(""),
                timestamp: 1_764_900_000_000,
            },
        ],
        options: SearchOptions {
            matching: MatchOptions {
                case_sensitive: true,
                whole_word: true,
                regex: true,
            },
            documents: true,
            ocr: true,
        },
        settings: Settings {
            // Newer than the file.
            language: None,
            theme: Theme::Dark,
            backdrop: Backdrop::Solid,
            accent: Accent::Windows,
            font_size: FontSize::Large,
            text_weight: TextWeight::default(),
            font: String::new(),
            head_font: String::new(),
            code_font: String::new(),
            number_font: String::new(),
            interface_size: InterfaceSize::default(),
            wallpaper: glint_model::wallpaper::WallpaperSettings::default(),
            style: glint_model::style::Style::default(),
            themes: Vec::new(),
            max_results: Some(2500),
            editor_path: PathBuf::from(r"C:\Program Files\Notepad++\notepad++.exe"),
            exclusions: strings(&["node_modules", "target"]),
            max_history_items: 200,
            start_folder: StartFolder::Last,
            picked_start_folder: PathBuf::new(),
            show_hidden: true,
            folders_at: FoldersAt::Among,
            group_by: GroupBy::Kind,
            list_columns: vec![ColumnId::Size, ColumnId::Modified, ColumnId::Label],
            gallery_folders: vec![PathBuf::from(r"D:\Camera"), PathBuf::from(r"\\nas\photos")],
            // Newer than the file.
            view: ViewMode::default(),
            tile_size: TileSize::Large,
            sort: Sort {
                key: SortKey::Modified,
                desc: true,
            },
            find_respect_ignore: true,
            find_max_results: Some(1000),
            find_exclusions: strings(&[".git"]),
            // Newer than the file.
            instant: InstantSettings::default(),
            quick_shortcut: Some("Ctrl+Shift+Space".to_string()),
            // Newer than the file.
            shortcuts: Shortcuts::default(),
            columns: ColumnWidths {
                date: Some(140.0),
                size: Some(90.5),
                ..ColumnWidths::default()
            },
            preview_width: Some(360.0),
            preview_place: PreviewPlace::default(),
            preview_height: None,
            sidebar_width: None,
            dual_split: Some(0.4),
            growth_days: 30,
            labels: vec![
                Label {
                    name: "Urgent".to_string(),
                    color: 0x00ef_4444,
                    was: strings(&["Red"]),
                },
                Label {
                    name: "Done".to_string(),
                    color: 0x0022_c55e,
                    was: Vec::new(),
                },
            ],
            sidebar_folded: strings(&["Tags"]),
            sidebar_hidden: Vec::new(),
            sidebar_order: Vec::new(),
            sidebar_foot_order: Vec::new(),
            quick_renames: strings(&["{name}_old"]),
            quick_folders: strings(&["{now:yyyy}"]),
            // 0.21.0 had none, and they aren't written while there are none.
            custom_commands: Vec::new(),
            menu_rows: MenuRows::default(),
            text_search: TextSearchSettings {
                show_line_numbers: false,
                save_search_history: false,
            },
            preview: PreviewSettings {
                show_preview_pane: false,
                list_thumbnails: false,
                // Newer than the file.
                windows_previewers: true,
            },
            // Newer than the file.
            strip: StripSettings {
                details_open: false,
                labels_open: false,
            },
            marks: MarkSettings::default(),
            grid: GridSettings {
                folder_pictures: true,
                names: true,
                wide_folders: false,
                pictures_in_front: false,
                zoom_keeps_view: false,
            },
            thumbnails: ThumbnailSettings::default(),
            list: ListSettings::default(),
            naming: NamingSettings {
                hides_extensions: false,
                new_archives: true,
                slow_click: true,
            },
            archives: ArchiveSettings::default(),
            quick_look: QuickLookSettings {
                plays: true,
                own_window: false,
            },
            // Newer than the file.
            properties: PropertiesSettings { own_window: true },
            right_click: RightClickSettings::default(),
            videos: VideoSettings::default(),
            texts: TextSettings::default(),
            panes: PanesSettings::default(),
            tabs: TabSettings::default(),
            this_pc: ThisPcSettings { folders: true },
            drag: DragSettings { opens_folders: true },
            recent: RecentSettings { keeps: true },
            folder: FolderSettings {
                per_folder_views: false,
                show_readme: false,
                readme_open: true,
            },
            startup: StartupSettings {
                restore_tabs: false,
                keep_in_tray: true,
                start_with_windows: true,
            },
            // Newer than the file.
            tray: TraySettings::default(),
            file_dialogs: glint_model::file_dialog::FileDialogSettings::default(),
            sidebar: SidebarSettings {
                folder_tree: false,
                tree_follows: true,
                sidebar_tiles: false,
            },
            // Newer than the file.
            tree: TreeSettings::default(),
            clouds: CloudSettings::default(),
            rail: RailSettings::default(),
            hides: HiddenSettings::default(),
            status: StatusSettings::default(),
            title_bar: TitleBarSettings::default(),
            windows_icons: WindowsIcons::default(),
            pinned: PinnedSettings::default(),
            drive_tiles: DriveTileSettings::default(),
            row_heights: RowHeights::default(),
            transfers: TransferSettings {
                fast: true,
                own_progress: true,
                others_progress: false,
            },
            file_ops: FileOpSettings {
                copy_queue: true,
                verify_copies: false,
                confirm_delete: true,
            },
            // Newer than the file.
            for_good: ForGoodSettings { confirm: true },
            // Newer than the file.
            cleanup: CleanupSettings::default(),
            compare: CompareSettings {
                subfolders: true,
                contents: true,
            },
            app: AppSettings {
                auto_update: false,
                haptics: false,
                follow_xyplorer: true,
            },
        },
        mode: Mode::Text,
        pinned: locations(&[
            r"D:\Projects",
            r"\\192.168.1.6\share",
            "shell:Recent",
            r"C:\Users\me\Downloads\photos.zip",
        ]),
        pin_names: BTreeMap::from([
            (r"D:\Projects".to_string(), "Work".to_string()),
            (r"\\192.168.1.6\share".to_string(), "nShare".to_string()),
        ]),
        quick_pins: BTreeSet::new(),
        pinned_files: Vec::new(),
        saved_searches: vec![
            SavedSearch {
                query: "*.pdf".to_string(),
                folder: Location::parse(r"D:\Projects"),
            },
            SavedSearch {
                query: "invoice".to_string(),
                folder: Location::parse(""),
            },
        ],
        remotes: vec![RemoteConnection {
            id: "nas-photos".to_string(),
            name: "NAS photos".to_string(),
            endpoint: r"\\nas\photos".to_string(),
            user: "me".to_string(),
        }],
        last_folder: Some(Location::parse(r"D:\Projects\glint")),
        session: Some(Session {
            dual: true,
            active_pane: 1,
            mosaic: None,
            panes: vec![
                SessionPane {
                    paths: locations(&[r"C:\Users\me\Downloads\photos.zip\2024\summer", "", "shell:Recent"]),
                    active: 2,
                    views: Some(vec![ViewMode::Grid, ViewMode::List, ViewMode::Columns]),
                    tiles: None,
                    sets: None,
                },
                SessionPane {
                    paths: locations(&["shell:RecycleBinFolder", r"\\nas\photos\2024", r"D:\Projects"]),
                    active: 1,
                    views: Some(vec![ViewMode::List, ViewMode::Grid, ViewMode::List]),
                    tiles: None,
                    sets: None,
                },
            ],
            closed: Vec::new(),
        }),
        workspaces: vec![Workspace {
            id: "ws-1".to_string(),
            name: "Photos".to_string(),
            session: Session {
                dual: true,
                active_pane: 1,
                mosaic: None,
                panes: vec![
                    SessionPane {
                        paths: locations(&["shell:Gallery", r"\\wsl.localhost\Ubuntu\home\me"]),
                        active: 1,
                        views: Some(vec![ViewMode::Grid, ViewMode::List]),
                        tiles: None,
                        sets: None,
                    },
                    SessionPane {
                        paths: locations(&[r"\\nas\photos\2024", r"D:\Camera\backup.7z"]),
                        active: 1,
                        views: Some(vec![ViewMode::Grid, ViewMode::Grid]),
                        tiles: None,
                        sets: None,
                    },
                ],
                closed: Vec::new(),
            },
            dual_split: Some(0.6),
            scrolls: vec![
                vec![
                    Some(TabScroll {
                        key: "dir:shell:Gallery".to_string(),
                        top: 1234.5,
                    }),
                    None,
                ],
                vec![
                    None,
                    Some(TabScroll {
                        key: r"dir:D:\Camera\backup.7z".to_string(),
                        top: 480.0,
                    }),
                ],
            ],
        }],
        visits: ordered(vec![
            (
                r"D:\Projects",
                Visit {
                    count: 42,
                    last: 1_765_100_000_000,
                },
            ),
            (
                r"C:\Users\me\Downloads\photos.zip\2024\summer",
                Visit {
                    count: 3,
                    last: 1_765_050_000_000,
                },
            ),
            (
                r"\\wsl.localhost\Ubuntu\home\me",
                Visit {
                    count: 5,
                    last: 1_764_950_000_000,
                },
            ),
            (
                r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy7\Users\me",
                Visit {
                    count: 1,
                    last: 1_764_800_000_000,
                },
            ),
        ]),
        folder_views: ordered(vec![
            (
                r"d:\projects",
                FolderView {
                    columns: Some(vec![ColumnId::Size, ColumnId::Modified]),
                    sort: Some(Sort {
                        key: SortKey::Size,
                        desc: true,
                    }),
                    folders_at: None,
                    group_by: None,
                    view: Some(ViewMode::List),
                    at: 1_765_100_000_000,
                },
            ),
            (
                r"c:\users\me\downloads\photos.zip\2024\summer",
                FolderView {
                    columns: None,
                    sort: None,
                    folders_at: None,
                    group_by: None,
                    view: Some(ViewMode::Grid),
                    at: 1_765_050_000_000,
                },
            ),
            (
                "shell:recent",
                FolderView {
                    columns: Some(vec![ColumnId::Modified]),
                    sort: Some(Sort {
                        key: SortKey::Modified,
                        desc: true,
                    }),
                    folders_at: None,
                    group_by: None,
                    view: None,
                    at: 1_764_990_000_000,
                },
            ),
        ]),
        recent_tags: strings(&["receipts", "2024"]),
        notices: BTreeMap::from([
            ("offer-instant-search".to_string(), "1".to_string()),
            ("whats-new".to_string(), "0.21.0".to_string()),
        ]),
        // Newer than the file.
        file_dialogs: glint_model::file_dialog::DialogMemory::default(),
        allowed_plugins: BTreeMap::new(),
        plugin_widths: BTreeMap::new(),
        theme_memory: glint_model::store::ThemeMemory::default(),
    }
}

/// The `state` object of the file Glint writes for `state`.
fn state_json(state: &AppState) -> Value {
    let text = persisted_json(state).expect("a state is JSON");
    let mut file: Value = serde_json::from_str(&text).expect("the file is JSON");
    file["state"].take()
}

fn items(list: &Value) -> std::slice::Iter<'_, Value> {
    list.as_array().expect("a list").iter()
}

fn keys(map: &Value) -> impl Iterator<Item = &str> {
    map.as_object().expect("a map").keys().map(String::as_str)
}

fn text(value: &Value) -> &str {
    value.as_str().expect("a place is text")
}

/// The places the saved state holds as values: the search's folder and each earlier search's, the pins, the saved
/// searches' folders, the shares, the last folder, every tab of the session and of each workspace, the folders a
/// workspace's tab scroll positions are for, and the gallery's folders.
fn places(state: &Value) -> Vec<&str> {
    let mut places = vec![text(&state["path"]), text(&state["lastFolder"])];
    places.extend(items(&state["history"]).map(|item| text(&item["path"])));
    places.extend(items(&state["pinned"]).map(text));
    places.extend(items(&state["savedSearches"]).map(|search| text(&search["folder"])));
    places.extend(items(&state["remotes"]).map(|remote| text(&remote["endpoint"])));
    let workspaces = items(&state["workspaces"]);
    for session in std::iter::once(&state["session"]).chain(workspaces.clone().map(|w| &w["session"])) {
        for pane in items(&session["panes"]) {
            places.extend(items(&pane["paths"]).map(text));
        }
    }
    for scroll in workspaces.flat_map(|w| items(&w["scrolls"])).flat_map(items) {
        if !scroll.is_null() {
            places.push(text(&scroll["key"]).strip_prefix("dir:").expect("a folder's scroll"));
        }
    }
    places.extend(items(&state["settings"]["galleryFolders"]).map(text));
    places
}

/// `map` with its keys in order.
fn sorted<V: Clone>(map: &OrderedMap<V>) -> OrderedMap<V> {
    let mut entries: Vec<(&str, &V)> = map.iter().collect();
    entries.sort_by_key(|&(key, _)| key);
    entries.into_iter().fold(OrderedMap::new(), |mut sorted, (key, value)| {
        sorted.insert(key.to_string(), value.clone());
        sorted
    })
}

#[test]
fn the_saved_state_loads_with_every_field_as_saved() {
    let mut loaded = parse_persisted(SAVED).expect("the fixture is a saved state");
    let mut expected = expected();
    // A map loads in the file's order only with serde_json's preserve_order feature, which other crates of the
    // workspace turn on and a build of glint-model alone doesn't, so the maps are compared in key order.
    for state in [&mut loaded, &mut expected] {
        state.visits = sorted(&state.visits);
        state.folder_views = sorted(&state.folder_views);
    }
    assert_eq!(loaded, expected);
}

#[test]
fn the_saved_state_is_the_text_glint_writes_less_newer_settings() {
    let mut written = persisted_json(&expected()).unwrap();
    for (name, newer) in NEWER {
        assert!(written.contains(newer), "{name}");
        written = written.replacen(newer, "", 1);
    }
    assert_eq!(written, SAVED);
}

#[test]
fn no_field_of_the_saved_state_has_its_default() {
    // A field that fails to load gets its default, which a field saved at its default would hide.
    let saved = state_json(&expected());
    let default = state_json(&AppState::default());
    let mut names: Vec<&str> = keys(&saved).collect();
    let mut fields = STATE_FIELDS;
    names.sort_unstable();
    fields.sort_unstable();
    assert_eq!(names, fields);
    for name in STATE_FIELDS {
        assert_ne!(saved.get(name), default.get(name), "{name}");
    }
    let older = |name: &&str| NEWER.iter().all(|(newer, _)| newer != name);
    // A solid window is the default since, and what the only other one of 0.21.0 is read as.
    for name in keys(&default["settings"])
        .filter(older)
        .filter(|name| *name != "backdrop")
    {
        assert_ne!(
            saved["settings"].get(name),
            default["settings"].get(name),
            "settings.{name}"
        );
    }
}

#[test]
fn the_session_has_a_tab_of_each_kind() {
    let state = expected();
    let session = state.session.expect("a session");
    let tabs: Vec<Location> = session.panes.iter().flat_map(|pane| &pane.paths).cloned().collect();
    assert!(tabs.iter().any(Location::in_archive_path));
    for place in [Place::ThisPc, Place::Recent, Place::RecycleBin] {
        assert!(tabs.contains(&Location::Place(place)), "{place:?}");
    }
    assert!(tabs.iter().any(|tab| tab.text().starts_with(r"\\nas\")));
    assert!(tabs.contains(&Location::Disk(PathBuf::from(r"D:\Projects"))));
}

#[test]
fn every_place_in_the_saved_state_reads_as_a_location_that_gives_it_back() {
    let file: Value = serde_json::from_str(SAVED).unwrap();
    let state = &file["state"];
    for place in places(state) {
        let location = Location::parse(place);
        assert_eq!(location.text(), place);
        assert_eq!(serde_json::to_value(&location).unwrap(), Value::from(place), "{place}");
        let read: Location = serde_json::from_value(Value::from(place)).unwrap();
        assert_eq!(read, location, "{place}");
    }
    for key in keys(&state["pinNames"]).chain(keys(&state["visits"])) {
        let location = Location::from_map_key(key);
        assert_eq!((location.text(), location.map_key()), (key.into(), key.into()));
    }
    let lower: Vec<String> = places(state)
        .into_iter()
        .map(|place| Location::parse(place).lower_key())
        .collect();
    for key in keys(&state["folderViews"]) {
        assert!(lower.iter().any(|lower_key| lower_key == key), "{key}");
        assert_eq!(Location::parse(key).lower_key(), key);
    }
}

#[test]
fn a_saved_file_path_reads_through_path_json() {
    let file: Value = serde_json::from_str(SAVED).unwrap();
    let settings = file["state"]["settings"].clone();
    let read: FilePaths = serde_json::from_value(settings.clone()).unwrap();
    assert_eq!(read.editor_path, PathBuf::from(text(&settings["editorPath"])));
    assert_eq!(
        serde_json::to_value(&read).unwrap()["editorPath"],
        settings["editorPath"]
    );
}
