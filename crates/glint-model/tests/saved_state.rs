//! The state file's format, as earlier versions wrote it. `fixtures/saved_state.json` has every switch of the
//! search options and the settings flipped from its default, so a switch that moved or lost its name shows.

// A test panics when it fails. clippy.toml's check-private-items, there so that private unsafe functions document
// their safety, also makes missing_panics_doc ask every test function for a section saying so.
#![cfg_attr(test, allow(clippy::missing_panics_doc, reason = "a test panics when it fails"))]

use glint_model::store::{parse_persisted, persisted_json};

const SAVED: &str = include_str!("fixtures/saved_state.json");

/// Settings the fixture has that Glint no longer keeps. A file with them still loads, and they aren't written again.
const RETIRED: [&str; 3] = [
    r#""defaultSearchPath":"","#,
    r#""autoOpenPreview":false,"#,
    r#""confirmBeforeReplace":false,"#,
];

#[test]
fn a_saved_state_loads_and_saves_as_the_same_text_less_retired_settings() {
    let state = parse_persisted(SAVED).expect("the fixture is a saved state");
    let mut expected = SAVED.to_string();
    for setting in RETIRED {
        assert!(expected.contains(setting), "the fixture has {setting}");
        expected = expected.replacen(setting, "", 1);
    }
    // Mica was the default, and every file said so.
    let (mica, solid) = (r#""backdrop":"mica""#, r#""backdrop":"solid""#);
    assert!(expected.contains(mica));
    expected = expected.replacen(mica, solid, 1);
    assert_eq!(persisted_json(&state).unwrap(), expected);
}

#[test]
fn the_switches_of_the_fixture_are_all_read() {
    let state = parse_persisted(SAVED).unwrap();
    let flipped = persisted_json(&state).unwrap();
    for name in [
        "caseSensitive",
        "wholeWord",
        "regex",
        "documents",
        "ocr",
        "showLineNumbers",
        "saveSearchHistory",
        "restoreTabs",
        "showHidden",
        "foldersFirst",
        "showPreviewPane",
        "folderTree",
        "treeFollows",
        "perFolderViews",
        "copyQueue",
        "verifyCopies",
        "listThumbnails",
        "confirmDelete",
        "findRespectIgnore",
        "keepInTray",
        "startWithWindows",
        "compareSubfolders",
        "compareContents",
        "showReadme",
        "readmeOpen",
        "autoUpdate",
        "haptics",
        "followXyplorer",
        "sidebarTiles",
        "windowsPreviewers",
        "previewDetailsOpen",
        "previewLabelsOpen",
    ] {
        let default = persisted_json(&glint_model::store::AppState::default()).unwrap();
        let value = |text: &str| text.contains(&format!("\"{name}\":true"));
        assert_ne!(value(&flipped), value(&default), "{name}");
    }
}
