//! Tests of the sections that are settings and little else: switches that depend on each other, the shortcut
//! field, the pattern lists, text boxes and pickers, History, the Arabic interface.

use super::tests::*;
use super::*;
use crate::explorer::fake::path_with_unit;
use crate::kit::prelude::{WindowExt as _, point, size};
use crate::platform::pickers::PickerError;
use crate::testing;
use async_channel::RecvError;
use glint_model::i18n::{Language, speaking};
use glint_model::location::Location;
use glint_model::store::{NewTabAt, StartFolder};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::Arc;

#[gpui_kit::test]
fn a_dependent_switch_is_disabled_until_what_it_needs_is_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "files");
    // The tree follows the folder shown only while the sidebar shows folders.
    reveal(&mut visual, &view, "settings-switch-tree-follows");
    click(&mut visual, "settings-switch-folder-tree");
    assert!(!settings(&mut visual).sidebar.folder_tree);
    click(&mut visual, "settings-switch-tree-follows");
    assert!(
        !settings(&mut visual).sidebar.tree_follows,
        "a disabled switch changes nothing"
    );
    click(&mut visual, "settings-label-tree-follows");
    assert!(!settings(&mut visual).sidebar.tree_follows, "nor does its label");
    click(&mut visual, "settings-switch-folder-tree");
    click(&mut visual, "settings-switch-tree-follows");
    assert!(
        settings(&mut visual).sidebar.tree_follows,
        "it works once the tree is back"
    );
    // A click on a folder of the tree only shows what is in it until somebody wants more of it.
    assert!(!settings(&mut visual).tree.click_opens);
    click(&mut visual, "settings-switch-tree-click-opens");
    assert!(settings(&mut visual).tree.click_opens);
    // Start with Windows and hiding the icon need the tray, and show off without it.
    go_to(&mut visual, "quick-search");
    click(&mut visual, "settings-switch-hide-tray-icon");
    assert!(!settings(&mut visual).tray.hide_icon);
    click(&mut visual, "settings-switch-start-with-windows");
    assert!(!settings(&mut visual).startup.start_with_windows);
    click(&mut visual, "settings-switch-keep-in-tray");
    assert!(settings(&mut visual).startup.keep_in_tray);
    click(&mut visual, "settings-switch-hide-tray-icon");
    assert!(settings(&mut visual).tray.hide_icon);
    click(&mut visual, "settings-switch-start-with-windows");
    assert!(settings(&mut visual).startup.start_with_windows);
    // Turning the tray off turns it off with Windows, as far as anyone can see.
    visual.update(|_, cx| state::update(cx, |s| s.startup.start_with_windows = true));
}

/// A sidebar that expands on hover has no tiles and no preview in it. What the settings for those were is kept for a sidebar
/// that stays open.
#[gpui_kit::test]
fn the_sidebar_expands_on_hover_by_a_switch_and_what_that_overrules_waits(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "files");
    let (switch, tiles) = (
        "settings-switch-sidebar-opens-on-hover",
        "settings-switch-sidebar-tiles",
    );
    reveal(&mut visual, &view, switch);
    let before = settings(&mut visual);
    assert!(!before.rail.opens_on_hover, "it is off until it is asked for");
    assert_eq!(disabled(&mut visual, tiles), Some(false));
    assert!(files::where_the_preview_is(&before).contains("under the folders"));
    click(&mut visual, switch);
    let after = settings(&mut visual);
    assert!(after.rail.opens_on_hover);
    assert_eq!(disabled(&mut visual, tiles), Some(true));
    assert!(files::where_the_preview_is(&after).contains("Beside the files"));
    assert_eq!(
        (after.sidebar.sidebar_tiles, after.preview_place),
        (before.sidebar.sidebar_tiles, before.preview_place)
    );
    click(&mut visual, switch);
    assert_eq!(settings(&mut visual), before);
}

/// A portable copy goes from one PC to the next: it is told that Start with Windows is this one's.
#[gpui_kit::test]
fn a_portable_copy_starts_with_windows_on_the_pc_where_that_is_turned_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    visual.update(|_, cx| state::update(cx, |s| s.startup.keep_in_tray = true));
    go_to(&mut visual, "quick-search");
    let row = testing::by_id(&mut visual, "settings-row-start-with-windows");
    let hint = row.description().unwrap_or_default();
    assert!(hint.contains("this PC"), "{hint}");
    click(&mut visual, "settings-switch-start-with-windows");
    assert!(settings(&mut visual).startup.start_with_windows);
}

/// A portable copy's tools are in its own folder, never winget's.
#[test]
fn a_portable_copy_promises_no_tools_from_winget() {
    assert!(tools::where_from().contains("winget"));
    let _pretended = glint_core::portable::testing::as_portable(r"E:\Glint");
    let tools = tools::where_from();
    assert!(tools.contains("in this Glint's own folder") && !tools.contains("winget"));
}

/// The sidebar is edited where it stands, which Settings would cover.
#[gpui_kit::test]
fn the_sidebars_row_closes_settings_and_asks_for_the_edit(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    let asked = std::rc::Rc::new(std::cell::Cell::new(false));
    let hears = asked.clone();
    visual.update(|_, cx| {
        cx.on_action(move |_: &crate::actions::EditSidebar, _| hears.set(true));
    });
    go_to(&mut visual, "files");
    click(&mut visual, "settings-button-edit-sidebar");
    assert!(asked.get());
    testing::settle_notifications(&mut visual);
    assert!(!has(&mut visual, "Settings sections"), "the dialog has closed");
}

#[gpui_kit::test]
fn the_row_of_file_explorers_pins_closes_settings_and_asks_for_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let asked = std::rc::Rc::new(std::cell::Cell::new(false));
    let hears = asked.clone();
    visual.update(|_, cx| {
        cx.on_action(move |_: &crate::actions::AddExplorersPins, _| hears.set(true));
    });
    go_to(&mut visual, "files");
    reveal(&mut visual, &view, "settings-button-explorers-pins");
    click(&mut visual, "settings-button-explorers-pins");
    assert!(asked.get());
    testing::settle_notifications(&mut visual);
    assert!(!has(&mut visual, "Settings sections"), "the dialog has closed");
}

#[gpui_kit::test]
fn the_interfaces_size_is_the_windows_at_once_and_settings_can_still_set_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    go_to(&mut visual, "appearance");
    let seen = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            (window.scale_factor(), window.viewport_size())
        })
    };
    let (scale, room) = seen(&mut visual);
    click(&mut visual, "settings-choice-interface-size-4");
    assert_eq!(settings(&mut visual).interface_size.percent(), 200);
    assert_eq!(seen(&mut visual), (scale * 2., room.map(|side| side / 2.)));
    click(&mut visual, "settings-choice-interface-size-0");
    assert_eq!(settings(&mut visual).interface_size.percent(), 100);
    assert_eq!(seen(&mut visual), (scale, room));
}

#[gpui_kit::test]
fn a_choice_too_long_for_its_row_takes_another_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    visual.simulate_resize(size(px(520.), px(600.)));
    go_to(&mut visual, "files");
    reveal(&mut visual, &view, "settings-choice-tile-size");
    let (row, choice, options) = visual.update(|window, cx| {
        window.render_frame(cx);
        let options: Vec<_> = (0..glint_model::grid::TILE_SIZES.len())
            .map(|i| window.find(format!("settings-choice-tile-size-{i}")).bounds())
            .collect();
        (
            window.find("settings-row-Tile size in the grid").bounds(),
            window.find("settings-choice-tile-size").bounds(),
            options,
        )
    });
    assert!(
        choice.left() >= row.left() && choice.right() <= row.right(),
        "{choice:?} in {row:?}"
    );
    for option in &options {
        assert!(
            option.left() >= choice.left() && option.right() <= choice.right() && option.bottom() <= choice.bottom(),
            "{option:?} in {choice:?}"
        );
    }
    let (first, last) = (options[0], options[options.len() - 1]);
    assert!(last.top() >= first.bottom(), "the sizes don't fit on one line here");
}

#[gpui_kit::test]
fn the_quick_search_shortcut_is_checked_with_the_trays_own_parser(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "quick-search");
    assert_eq!(settings(&mut visual).quick_shortcut.as_deref(), Some("Ctrl+Alt+F"));
    // The presets are choices: Off, then the three.
    click(&mut visual, "settings-choice-quick-shortcut-2");
    assert_eq!(settings(&mut visual).quick_shortcut.as_deref(), Some("Ctrl+Alt+Space"));
    click(&mut visual, "settings-choice-quick-shortcut-0");
    assert_eq!(settings(&mut visual).quick_shortcut, None);

    let shortcut_box = visual.update(|_, cx| view.read(cx).shortcut_box.clone());
    // Something the tray couldn't register is refused, in the tray's words, and the setting stays.
    type_into(&mut visual, &shortcut_box, "banana");
    click(&mut visual, "settings-button-quick-shortcut-set");
    assert_eq!(
        role_of(&mut visual, "“banana” isn't a shortcut Glint knows"),
        Some(Role::Alert)
    );
    assert_eq!(settings(&mut visual).quick_shortcut, None);
    // A key alone would be swallowed everywhere: refused too.
    type_into(&mut visual, &shortcut_box, "F");
    click(&mut visual, "settings-button-quick-shortcut-set");
    assert!(has(&mut visual, "“F” isn't a shortcut Glint knows"));
    // Typing again clears the complaint.
    type_into(&mut visual, &shortcut_box, "ctrl + shift + k");
    assert!(!has(&mut visual, "“F” isn't a shortcut Glint knows"));
    // A good one is written the usual way, becomes the chosen option, and the box empties.
    click(&mut visual, "settings-button-quick-shortcut-set");
    assert_eq!(settings(&mut visual).quick_shortcut.as_deref(), Some("Ctrl+Shift+K"));
    let chosen = visual.update(|window, cx| {
        window.render_frame(cx);
        // Off, the three presets, then the shortcut set otherwise.
        window.find("settings-choice-quick-shortcut-4").checked()
    });
    assert_eq!(chosen, Some(true));
    assert_eq!(visual.update(|_, cx| shortcut_box.read(cx).value().to_string()), "");
    // Another app holding the shortcut is said under the label, only while it's the one chosen.
    visual.update(|_, cx| view.update(cx, |view, cx| view.set_quick_taken(Some("Ctrl+Shift+K".into()), cx)));
    visual.run_until_parked();
    assert_eq!(
        role_of(
            &mut visual,
            "Another app already uses Ctrl+Shift+K, so it doesn't open quick search: pick another"
        ),
        None,
        "the hint is a description of the choice, not an element of its own"
    );
    let description = visual.update(|window, cx| {
        window.render_frame(cx);
        window
            .find("settings-choice-quick-shortcut")
            .label()
            .map(str::to_string)
    });
    assert_eq!(description.as_deref(), Some("Keyboard shortcut"));
}

#[gpui_kit::test]
fn patterns_are_added_trimmed_once_and_taken_out_with_their_cross(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "find-files-by-name");
    let editor = visual.update(|_, cx| view.read(cx).find_exclusions.clone());
    assert_eq!(settings(&mut visual).find_exclusions, ["node_modules", ".git"]);
    let input = visual.update(|_, cx| editor.read(cx).input().clone());
    type_into(&mut visual, &input, "  *.tmp ");
    click(&mut visual, "settings-button-find-exclusions-add");
    assert_eq!(settings(&mut visual).find_exclusions, ["node_modules", ".git", "*.tmp"]);
    // The box empties, and the same pattern isn't added twice.
    assert_eq!(visual.update(|_, cx| editor.read(cx).typed(cx)), "");
    let input = visual.update(|_, cx| editor.read(cx).input().clone());
    type_into(&mut visual, &input, "*.tmp");
    click(&mut visual, "settings-button-find-exclusions-add");
    assert_eq!(settings(&mut visual).find_exclusions.len(), 3);
    // Each chip has a named cross.
    let cross = visual.update(|window, cx| {
        window.render_frame(cx);
        window
            .find("settings-chip-find-exclusions-0")
            .label()
            .map(str::to_string)
    });
    assert_eq!(cross.as_deref(), Some("Stop excluding node_modules"));
    click(&mut visual, "settings-chip-find-exclusions-0");
    assert_eq!(settings(&mut visual).find_exclusions, [".git", "*.tmp"]);
    // A name in Arabic goes in and comes out the same.
    let input = visual.update(|_, cx| editor.read(cx).input().clone());
    type_into(&mut visual, &input, "مجلد_قديم");
    click(&mut visual, "settings-button-find-exclusions-add");
    assert!(settings(&mut visual).find_exclusions.contains(&"مجلد_قديم".to_string()));
    assert!(has(&mut visual, "Stop excluding مجلد_قديم"));
}

/// Issues #142 and #145, and the second click on a name.
#[gpui_kit::test]
fn when_a_name_opens_and_where_a_new_tab_goes_can_be_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    let chosen = |visual: &mut VisualTestContext| {
        let s = settings(visual);
        (s.naming.slow_click, s.naming.new_archives, s.tabs.new_in_front)
    };
    assert_eq!(chosen(&mut visual), (true, true, false));
    go_to(&mut visual, "renaming");
    click(&mut visual, "settings-switch-slow-click-renames");
    click(&mut visual, "settings-switch-name-new-archives");
    go_to(&mut visual, "tabs");
    click(&mut visual, "settings-switch-new-tabs-in-front");
    assert_eq!(chosen(&mut visual), (false, false, true));
}

/// Issue #148.
#[gpui_kit::test]
fn originals_can_go_once_they_are_archived_and_archives_be_made_in_the_other_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    let chosen = |visual: &mut VisualTestContext| {
        let archives = settings(visual).archives;
        (archives.deletes_originals, archives.in_other_pane)
    };
    assert_eq!(chosen(&mut visual), (false, false));
    go_to(&mut visual, "copying");
    click(&mut visual, "settings-switch-archives-delete-originals");
    assert_eq!(chosen(&mut visual), (true, false));
    click(&mut visual, "settings-switch-archives-in-other-pane");
    assert_eq!(chosen(&mut visual), (true, true));
}

/// Issue #233.
#[gpui_kit::test]
fn an_archive_opens_with_its_app_once_that_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "archives");
    for (answer, in_their_app) in [("Opens it with its app", true), ("Opens it like a folder", false)] {
        testing::click_label(&mut visual, answer);
        assert_eq!(settings(&mut visual).archives.in_their_app, in_their_app);
    }
}

/// Issue #155.
#[gpui_kit::test]
fn videos_can_begin_with_their_covers(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    assert!(!settings(&mut visual).videos.covers);
    go_to(&mut visual, "preview");
    click(&mut visual, "settings-switch-video-covers");
    assert!(settings(&mut visual).videos.covers);
}

/// Issue #154.
#[gpui_kit::test]
fn what_a_new_tab_opens_can_be_chosen_and_its_folder_picked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    let chosen = |visual: &mut VisualTestContext| {
        let tabs = settings(visual).tabs;
        (tabs.opens_at, tabs.folder)
    };
    let (pick, folder) = ("settings-button-new-tab-folder", Path::new("D:\\العمل"));
    go_to(&mut visual, "tabs");
    assert_eq!(chosen(&mut visual).0, NewTabAt::Here);
    click(&mut visual, "settings-choice-new-tabs-open-3");
    assert_eq!(chosen(&mut visual).0, NewTabAt::ThisPc);
    assert_eq!(
        label_of(&mut visual, pick),
        None,
        "the folder is asked for only where one is opened"
    );
    click(&mut visual, "settings-choice-new-tabs-open-4");
    assert_eq!(chosen(&mut visual), (NewTabAt::Picked, PathBuf::new()));
    // Cancel picks none.
    for answer in [None, Some(r"D:\العمل".to_string())] {
        lock(&fake.picks).push_back(answer);
        click(&mut visual, pick);
        settle(&mut visual, |_| lock(&fake.picks).is_empty());
        visual.run_until_parked();
    }
    assert_eq!(chosen(&mut visual), (NewTabAt::Picked, folder.to_path_buf()));
    // The next pick starts there.
    lock(&fake.picks).push_back(None);
    click(&mut visual, pick);
    settle(&mut visual, |_| lock(&fake.picks).is_empty());
    assert_eq!(
        fake.calls().last().map(String::as_str),
        Some(r"pick_folder A folder for new tabs from D:\العمل")
    );
    assert_eq!(chosen(&mut visual), (NewTabAt::Picked, folder.to_path_buf()));
}

/// Issue #188.
#[gpui_kit::test]
fn glint_can_start_in_a_folder_of_ones_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    let pick = "settings-button-start-folder";
    // What the row says of the folder.
    let said = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            let row = window.find_by_label("Folder on start");
            row.description().map(str::to_string)
        })
    };
    go_to(&mut visual, "files");
    assert_eq!(label_of(&mut visual, pick), None);
    click(&mut visual, "settings-choice-start-folder-4");
    assert_eq!(said(&mut visual).as_deref(), Some("None yet, so Home opens"));
    lock(&fake.picks).push_back(Some(r"D:\العمل".to_string()));
    click(&mut visual, pick);
    settle(&mut visual, |_| lock(&fake.picks).is_empty());
    visual.run_until_parked();
    let now = settings(&mut visual);
    assert_eq!(now.start_folder, StartFolder::Picked);
    assert_eq!(now.picked_start_folder, Path::new(r"D:\العمل"));
    assert_eq!(said(&mut visual).as_deref(), Some(r"D:\العمل"));
}

/// Issue #117.
#[gpui_kit::test]
fn the_types_with_windows_icons_are_there_with_their_switch_and_can_be_typed_in_one_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "file-icons");
    let every_type = "None: every type has Windows' icon.";
    assert!(!settings(&mut visual).windows_icons.on && !has(&mut visual, every_type));
    click(&mut visual, "settings-switch-windows-icons");
    assert!(settings(&mut visual).windows_icons.on && has(&mut visual, every_type));
    let editor = visual.update(|_, cx| view.read(cx).icon_types.clone());
    let input = visual.update(|_, cx| editor.read(cx).input().clone());
    type_into(&mut visual, &input, " .DOCX, *.xlsx; zip docx ");
    click(&mut visual, "settings-button-icon-types-add");
    assert_eq!(settings(&mut visual).windows_icons.types, ["docx", "xlsx", "zip"]);
    assert!(has(&mut visual, "Remove xlsx"));
    click(&mut visual, "settings-chip-icon-types-1");
    assert_eq!(settings(&mut visual).windows_icons.types, ["docx", "zip"]);
    // Folders have a switch of their own.
    assert!(!settings(&mut visual).windows_icons.folders);
    click(&mut visual, "settings-switch-windows-folder-icons");
    assert!(settings(&mut visual).windows_icons.folders);
    // They are kept while the switch is off.
    click(&mut visual, "settings-switch-windows-icons");
    assert!(!has(&mut visual, "Remove zip"));
    assert_eq!(settings(&mut visual).windows_icons.types, ["docx", "zip"]);
}

#[gpui_kit::test]
fn the_text_search_presets_toggle_their_patterns_and_remove_all_empties_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    go_to(&mut visual, "text-search-skips");
    // The defaults have some archives (5 of 8), so pressing Archives adds the rest...
    click(&mut visual, "settings-preset-archives");
    let skipped = settings(&mut visual).exclusions;
    for item in ["*.zip", "*.rar", "*.7z", "*.tar", "*.gz", "*.bz2", "*.xz", "*.iso"] {
        assert!(skipped.contains(&item.to_string()), "{item}");
    }
    // ...and pressing it again takes all eight out, and only them.
    click(&mut visual, "settings-preset-archives");
    let skipped = settings(&mut visual).exclusions;
    assert!(!skipped.contains(&"*.zip".to_string()) && skipped.contains(&"*.png".to_string()));
    click(&mut visual, "settings-button-exclusions-remove-all");
    assert_eq!(settings(&mut visual).exclusions, Vec::<String>::new());
    assert!(has(&mut visual, "Nothing is excluded."));
    // Bug: "*.pdf", which is in no preset, and what a person had typed were gone for good. Undo is in the button's place,
    // so the keyboard is on it.
    assert_eq!(role_of(&mut visual, "Undo"), Some(Role::Button));
    click(&mut visual, "settings-button-exclusions-remove-all");
    assert_eq!(settings(&mut visual).exclusions, skipped);
    // It is of the last step: what is put in an emptied list isn't taken out by it.
    click(&mut visual, "settings-button-exclusions-remove-all");
    click(&mut visual, "settings-preset-archives");
    assert_eq!(role_of(&mut visual, "Undo"), None);
    assert_eq!(role_of(&mut visual, "Remove all"), Some(Role::Button));
    // Bug: once those were out again, Undo was back, and put in what had been taken out long before.
    click(&mut visual, "settings-preset-archives");
    assert_eq!(settings(&mut visual).exclusions, Vec::<String>::new());
    assert_eq!(role_of(&mut visual, "Undo"), None);

    // Bug: the second click of a double-click on Undo emptied the list again.
    visual.update(|_, cx| state::update(cx, |s| s.exclusions = vec!["*.bak".into()]));
    click(&mut visual, "settings-button-exclusions-remove-all");
    assert_eq!(settings(&mut visual).exclusions, Vec::<String>::new());
    let button = testing::by_id(&mut visual, "settings-button-exclusions-remove-all");
    for clicks in 1..=2 {
        testing::press_at(&mut visual, button.bounds().center(), clicks);
    }
    assert_eq!(settings(&mut visual).exclusions, ["*.bak"]);
}

#[gpui_kit::test]
fn text_boxes_write_the_settings_as_they_are_typed_and_follow_a_change_from_elsewhere(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "search-text-ripgrep");
    let editor = visual.update(|_, cx| view.read(cx).editor_path.clone());
    type_into(&mut visual, &editor, "code");
    assert_eq!(settings(&mut visual).editor_path, Path::new("code"));
    // An editor found on this PC fills in its path (the terminal found with it is not offered).
    go_to(&mut visual, "search-text-ripgrep");
    assert!(has(&mut visual, "An editor found on this PC"));
    assert!(!has(&mut visual, "Windows Terminal"));
    click(&mut visual, "settings-choice-editor-picker-1");
    assert_eq!(settings(&mut visual).editor_path, Path::new("C:\\Code.exe"));
    assert_eq!(
        visual.update(|_, cx| editor.read(cx).value().to_string()),
        "C:\\Code.exe"
    );
    // And Windows' choice empties the box.
    click(&mut visual, "settings-choice-editor-picker-0");
    assert_eq!(settings(&mut visual).editor_path, Path::new(""));
    assert_eq!(visual.update(|_, cx| editor.read(cx).value().to_string()), "");
    // Changing a setting from elsewhere (Reset, an import) puts its text back in the box.
    visual.update(|_, cx| state::update(cx, |s| s.editor_path = "E:\\Else.exe".into()));
    visual.run_until_parked();
    assert_eq!(
        visual.update(|_, cx| editor.read(cx).value().to_string()),
        "E:\\Else.exe"
    );
}

#[gpui_kit::test]
fn browse_buttons_pick_a_folder_into_the_setting_and_cancel_changes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    // The gallery's folders: Cancel adds nothing; one is added once, each taken out with its cross.
    go_to(&mut visual, "files");
    reveal(&mut visual, &view, "settings-button-gallery-add");
    lock(&fake.picks).push_back(None);
    click(&mut visual, "settings-button-gallery-add");
    settle(&mut visual, |_| {
        fake.calls().iter().any(|c| c.starts_with("pick_folder"))
    });
    assert_eq!(settings(&mut visual).gallery_folders, Vec::<PathBuf>::new());
    lock(&fake.picks).push_back(Some("D:\\Photos".into()));
    click(&mut visual, "settings-button-gallery-add");
    settle(&mut visual, |cx| {
        settings(cx).gallery_folders == [Path::new("D:\\Photos")]
    });
    lock(&fake.picks).push_back(Some("d:\\photos\\".into()));
    click(&mut visual, "settings-button-gallery-add");
    settle(&mut visual, |_| lock(&fake.picks).is_empty());
    visual.run_until_parked();
    assert_eq!(
        settings(&mut visual).gallery_folders,
        [Path::new("D:\\Photos")],
        "the same folder isn't added twice"
    );
    assert_eq!(role_of(&mut visual, "D:\\Photos"), Some(Role::ListItem));
    assert_eq!(
        role_of(&mut visual, "Take D:\\Photos out of the gallery"),
        Some(Role::Button)
    );
    click(&mut visual, "settings-gallery-remove-0");
    assert_eq!(settings(&mut visual).gallery_folders, Vec::<PathBuf>::new());
}

/// Glint's dialog for other programs is off until it is turned on, and a program left to Windows' gets it again from
/// its row.
#[gpui_kit::test]
fn the_file_dialogs_switch_and_the_programs_that_keep_windows_dialogs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "file-dialogs");
    assert!(!settings(&mut visual).file_dialogs.on);
    click(&mut visual, "settings-switch-file-dialogs");
    assert!(settings(&mut visual).file_dialogs.on);
    assert!(!testing::has(&mut visual, "Programs that keep Windows' dialogs"));
    visual.update(|_, cx| {
        state::update(cx, |s| {
            s.file_dialogs.leave_to_windows("paint.exe");
            s.file_dialogs.leave_to_windows("msedge.exe");
        });
    });
    visual.run_until_parked();
    assert_eq!(role_of(&mut visual, "paint.exe"), Some(Role::ListItem));
    assert_eq!(
        role_of(&mut visual, "Use Glint's dialog in msedge.exe again"),
        Some(Role::Button)
    );
    click(&mut visual, "settings-left-to-windows-remove-0");
    assert_eq!(settings(&mut visual).file_dialogs.left_to_windows, ["msedge.exe"]);
}

/// Other programs' copies and deletes are Windows' to show until the switch is turned on, which leaves Glint's own as they
/// are.
#[gpui_kit::test]
fn the_switch_for_other_programs_copies_and_deletes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "others-operations");
    let switch = testing::by_id(&mut visual, "settings-switch-others-progress");
    let label = "Use Glint for other programs' copies and deletes";
    assert_eq!((switch.role(), switch.label()), (Some(Role::Switch), Some(label)));
    let before = settings(&mut visual).transfers;
    assert!(!before.others_progress && before.own_progress);
    click(&mut visual, "settings-switch-others-progress");
    let after = settings(&mut visual).transfers;
    assert!(after.others_progress && after.own_progress);
    assert!(!settings(&mut visual).file_dialogs.on);
}

#[gpui_kit::test]
fn the_switches_for_editing_texts_and_for_quick_looks_own_window(cx: &mut TestAppContext) {
    type Read = fn(&Settings) -> bool;
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    let switches: [(&str, &str, &str, Read); 2] = [
        (
            "preview",
            "settings-switch-preview-edits-text",
            "Edit text files in the preview",
            |s| s.texts.edited,
        ),
        (
            "quick-look",
            "settings-switch-quick-look-window",
            "Open Quick Look in its own window",
            |s| s.quick_look.own_window,
        ),
    ];
    for (section, id, label, is_on) in switches {
        go_to(&mut visual, section);
        let switch = testing::by_id(&mut visual, id);
        assert_eq!((switch.role(), switch.label()), (Some(Role::Switch), Some(label)));
        assert!(!is_on(&settings(&mut visual)), "{label}: off at first");
        click(&mut visual, id);
        assert!(is_on(&settings(&mut visual)), "{label}");
    }
}

#[gpui_kit::test]
fn the_switch_for_glints_own_properties(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "properties");
    let switch = testing::by_id(&mut visual, "settings-switch-own-properties");
    let label = "Show Properties in Glint's own window";
    assert_eq!((switch.role(), switch.label()), (Some(Role::Switch), Some(label)));
    assert!(settings(&mut visual).properties.own_window);
    click(&mut visual, "settings-switch-own-properties");
    assert!(!settings(&mut visual).properties.own_window);
}

#[gpui_kit::test]
fn the_switch_for_windows_menu_on_a_right_click(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "windows-menu");
    let switch = testing::by_id(&mut visual, "settings-switch-windows-menu-first");
    let label = "Open Windows' menu on a right-click";
    assert_eq!((switch.role(), switch.label()), (Some(Role::Switch), Some(label)));
    assert!(!settings(&mut visual).right_click.windows_first);
    click(&mut visual, "settings-switch-windows-menu-first");
    assert!(settings(&mut visual).right_click.windows_first);
}

#[gpui_kit::test]
fn the_switch_for_what_shift_adds_to_windows_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "windows-menu");
    let switch = testing::by_id(&mut visual, "settings-switch-windows-menu-extended");
    let label = "Always show what Shift adds";
    assert_eq!((switch.role(), switch.label()), (Some(Role::Switch), Some(label)));
    assert!(!settings(&mut visual).right_click.extended);
    click(&mut visual, "settings-switch-windows-menu-extended");
    assert!(settings(&mut visual).right_click.extended);
}

#[gpui_kit::test]
fn the_switch_for_menus_that_go_past_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_settings(cx, &Arc::new(Fake::new()), None);
    go_to(&mut visual, "menu-rows");
    let switch = testing::by_id(&mut visual, "settings-switch-menus-past-window");
    let label = "Menus may go past the window";
    assert_eq!((switch.role(), switch.label()), (Some(Role::Switch), Some(label)));
    assert!(!settings(&mut visual).right_click.past_window);
    click(&mut visual, "settings-switch-menus-past-window");
    assert!(settings(&mut visual).right_click.past_window);
}

/// Bug: the error of a picker that failed was dropped, so a Browse button seemed to do nothing.
#[gpui_kit::test]
fn a_browse_whose_picker_fails_says_why_and_changes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    go_to(&mut visual, "files");
    reveal(&mut visual, &view, "settings-button-gallery-add");
    *lock(&fake.fail_pick) = Some(PickerError::Unanswered(RecvError));
    click(&mut visual, "settings-button-gallery-add");
    assert_eq!(testing::notices(&mut visual), 1);
    assert_eq!(settings(&mut visual).gallery_folders, Vec::<PathBuf>::new());
}

#[gpui_kit::test]
fn a_folder_picked_for_the_gallery_is_told_from_one_whose_name_is_not_valid_unicode(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let odd = path_with_unit("D:\\Photos", 0xD800, "");
    visual.update(|_, cx| state::update(cx, |s| s.gallery_folders = vec![odd.clone()]));
    go_to(&mut visual, "files");
    reveal(&mut visual, &view, "settings-button-gallery-add");
    lock(&fake.picks).push_back(Some("D:\\Photos\u{FFFD}".into()));
    click(&mut visual, "settings-button-gallery-add");
    settle(&mut visual, |_| lock(&fake.picks).is_empty());
    visual.run_until_parked();
    assert_eq!(
        settings(&mut visual).gallery_folders,
        [odd, PathBuf::from("D:\\Photos\u{FFFD}")]
    );
}

#[gpui_kit::test]
fn history_counts_clear_and_come_back_with_undo(cx: &mut TestAppContext) {
    use glint_model::store::HistoryItem;
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    go_to(&mut visual, "history");
    assert!(has(&mut visual, "0 searches in the history"));
    assert_eq!(
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.find("settings-button-history-clear").disabled()
        }),
        Some(true)
    );
    visual.update(|_, cx| {
        persistence::update_app(cx, |app| {
            app.history.push(HistoryItem {
                query: "invoice".into(),
                path: Location::from_path("C:\\"),
                timestamp: 1,
            });
        });
    });
    visual.run_until_parked();
    assert!(has(&mut visual, "1 search in the history"));
    click(&mut visual, "settings-button-history-clear");
    assert!(has(&mut visual, "0 searches in the history"));
    assert_eq!(
        visual.update(|_, cx| persistence::app(cx).map(|a| a.history.len())),
        Some(0)
    );
    // The notice has Undo, which brings it back.
    assert!(has(&mut visual, "Undo"));
    press_notice(&mut visual, "settings-undo-clear");
    assert_eq!(
        visual.update(|_, cx| persistence::app(cx).map(|a| a.history.len())),
        Some(1)
    );
    visual.update(|window, cx| assert!(window.has_active_dialog(cx), "the dialog is still open"));
    // Max items.
    click(&mut visual, "settings-choice-max-history-items-1");
    assert_eq!(settings(&mut visual).max_history_items, 500);
}

#[gpui_kit::test]
fn a_mirrored_layout_and_arabic_names_carry_through(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    testing::set_rtl(true);
    visual.update(|_, cx| cx.refresh_windows());
    visual.run_until_parked();
    // Mirrored, the section list moves to the start edge (the right), and the page to its left.
    let (nav, body) = visual.update(|window, cx| {
        window.render_frame(cx);
        (
            window.find("settings-sections").bounds(),
            window.find("settings-body").bounds(),
        )
    });
    assert!(
        nav.origin.x > body.origin.x,
        "the names are on the right when mirrored: {nav:?} vs {body:?}"
    );
    // Arabic text goes through a list, a chip and the name of a button, untouched.
    go_to(&mut visual, "files");
    reveal(&mut visual, &view, "settings-button-gallery-add");
    lock(&fake.picks).push_back(Some("D:\\صور العائلة".into()));
    click(&mut visual, "settings-button-gallery-add");
    settle(&mut visual, |cx| {
        settings(cx).gallery_folders == [Path::new("D:\\صور العائلة")]
    });
    assert_eq!(role_of(&mut visual, "D:\\صور العائلة"), Some(Role::ListItem));
    go_to(&mut visual, "find-files-by-name");
    let editor = visual.update(|_, cx| view.read(cx).find_exclusions.clone());
    let input = visual.update(|_, cx| editor.read(cx).input().clone());
    type_into(&mut visual, &input, "ملفات_مؤقتة");
    click(&mut visual, "settings-button-find-exclusions-add");
    assert!(
        settings(&mut visual)
            .find_exclusions
            .contains(&"ملفات_مؤقتة".to_string())
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn opening_at_about_shows_its_page_and_marks_it_on_the_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, Some(ABOUT));
    frame(&mut visual);
    visual.run_until_parked();
    frame(&mut visual);
    assert_eq!(visual.update(|_, cx| view.read(cx).current_section_name()), "about");
    assert_eq!(
        role_of(&mut visual, "About"),
        Some(Role::Heading),
        "the page's header names it"
    );
    let marked = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find("settings-nav-about").selected()
    });
    assert_eq!(marked, Some(true));
    // A section that shares a page opens that page.
    visual.update(|_, cx| view.update(cx, |view, cx| view.scroll_to("text-search-skips", cx)));
    frame(&mut visual);
    assert_eq!(visual.update(|_, cx| view.read(cx).page()), Page::Find);
    // A second request while it's open doesn't stack another dialog on it.
    let again = visual.update(|window, cx| {
        let backend: Arc<dyn Backend> = fake.clone();
        open_with(window, cx, backend, false, Some("settings-appearance"))
    });
    assert_eq!(again.entity_id(), view.entity_id());
}

/// Bug: the list on the left stayed at its top, so that nothing there said which page was open. On the way up it ended just
/// below the name.
#[gpui_kit::test]
fn the_name_of_the_open_page_is_in_view_on_the_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_settings(cx, &Arc::new(Fake::new()), Some(ABOUT));
    let is_in_view = |visual: &mut VisualTestContext, id: &'static str| {
        testing::frame_after(visual, Duration::from_millis(20));
        frame(visual);
        let bounds = |id| testing::bounds_of(visual, id);
        let [list, name] = ["settings-sections", id].map(bounds);
        name.top() >= list.top() && name.bottom() <= list.bottom()
    };
    assert!(is_in_view(&mut visual, "settings-nav-about"));
    assert!(!is_in_view(&mut visual, "settings-nav-overview"), "the list scrolls");
    visual.update(|window, cx| view.update(cx, |view, cx| view.show_page(Page::Overview, window, cx)));
    assert!(is_in_view(&mut visual, "settings-nav-overview"));
}

#[gpui_kit::test]
fn the_overview_says_how_glint_is_set_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let said = |cx: &mut VisualTestContext, tile: &str| {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find(format!("settings-tile-{tile}"))
                .and_then(|e| e.description().map(str::to_string))
        })
    };
    settle(&mut visual, |cx| {
        said(cx, "instant-search").as_deref() == Some("Off: names are searched drive by drive")
    });
    assert_eq!(view.read_with(&visual, |v, _| v.page()), Page::Overview);
    // The button that brings up Windows' question says so first.
    let index = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find("settings-button-overview-index").bounds().center()
    });
    assert!(testing::has_a_tip(&mut visual, index));
    for tile in ["instant-search", "quick-search", "tools"] {
        assert!(
            visual.update(|window, cx| {
                window.render_frame(cx);
                window.try_find(format!("settings-tile-{tile}")).is_some()
            }),
            "the {tile} line"
        );
    }
    // Quick search is on its key only while no other app holds that.
    let on = Some("On Ctrl+Alt+F, while Glint is running");
    assert_eq!(said(&mut visual, "quick-search").as_deref(), on);
    visual.update(|_, cx| tell_quick_taken(Some("Ctrl+Alt+F".into()), cx));
    assert_eq!(
        said(&mut visual, "quick-search").as_deref(),
        Some("Needs your attention")
    );
    visual.update(|_, cx| tell_quick_taken(None, cx));
    assert_eq!(said(&mut visual, "quick-search").as_deref(), on);
    // In the tray Glint goes on running, and the key with it.
    visual.update(|_, cx| state::update(cx, |s| s.startup.keep_in_tray = true));
    assert_eq!(
        said(&mut visual, "quick-search").as_deref(),
        Some("On Ctrl+Alt+F, from any app")
    );
    // The theme is chosen here too.
    click(&mut visual, "settings-choice-overview-theme-1");
    assert_eq!(settings(&mut visual).theme, glint_model::store::Theme::Dark);
    // A line opens its page.
    click(&mut visual, "settings-tile-tools");
    assert_eq!(view.read_with(&visual, |v, _| v.page()), Page::Tools);
}

#[gpui_kit::test]
fn search_finds_a_setting_by_other_words_and_opens_its_page_with_the_row_marked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, view) = open_settings(cx, &fake, None);
    let search = visual.update(|_, cx| view.read(cx).search.clone());
    type_into(&mut visual, &search, "tray");
    assert_eq!(
        role_of(&mut visual, "Quick search › Keep running in the tray"),
        Some(Role::Button)
    );
    type_into(&mut visual, &search, "zzzz");
    assert!(has(&mut visual, "No setting matches “zzzz”"));
    type_into(&mut visual, &search, "dark mode");
    click(&mut visual, "settings-found-0");
    assert_eq!(view.read_with(&visual, |v, _| v.page()), Page::Appearance);
    assert!(
        visual.update(|_, cx| search.read(cx).value().is_empty()),
        "the search is put away"
    );
    assert!(has(&mut visual, "Theme"));
    // The list of what searches leave out.
    type_into(&mut visual, &search, "node_modules");
    click(&mut visual, "settings-found-0");
    assert_eq!(view.read_with(&visual, |v, _| v.page()), Page::Find);
    // Enter opens the first one found.
    type_into(&mut visual, &search, "start with");
    visual.update(|window, cx| window.press("enter", cx));
    visual.run_until_parked();
    assert_eq!(view.read_with(&visual, |v, _| v.page()), Page::Quick);
}

/// What search opens was marked by its English name, which no row has in another language, and the title of a section
/// and the button that adds a label never were: they stayed out of view.
#[gpui_kit::test]
fn search_brings_what_it_found_into_view_in_another_language(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    speaking(Language::De, || {
        let (mut visual, view) = open_settings(cx, &Arc::new(Fake::new()), None);
        // The name of a page is over it, and the app draws About.
        let rows = pages::SEARCH
            .iter()
            .filter(|found| found.page != Page::About && crate::i18n::translate(found.label) != found.page.name());
        for found in rows {
            visual.update(|window, cx| view.update(cx, |view, cx| view.open_found(found, window, cx)));
            // Drawn, scrolled to, and drawn there.
            for _ in 0..3 {
                frame(&mut visual);
                visual.run_until_parked();
            }
            let (page, row) = visual.update(|window, _| (window.find("settings-body").bounds(), widgets::marked_at()));
            assert!(
                row.is_some_and(|row| row.top() >= page.top() && row.top() < page.bottom()),
                "{}: {row:?} starts in {page:?}",
                found.label
            );
        }
    });
}

/// A switch with no entry is one search can't find: "Use Windows' previewers" and File Explorer's three had none.
#[gpui_kit::test]
fn search_finds_every_switch_that_settings_draws(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_settings(cx, &Arc::new(Fake::new()), None);
    let mut seen = 0;
    let mut missing = Vec::new();
    for page in Page::ALL {
        visual.update(|window, cx| view.update(cx, |view, cx| view.show_page(page, window, cx)));
        visual.run_until_parked();
        let switches: Vec<String> = visual.update(|window, cx| {
            window.render_frame(cx);
            let switches = window.find_all_by_role(Role::Switch);
            switches
                .iter()
                .filter_map(|switch| switch.label())
                .map(ToString::to_string)
                .collect()
        });
        seen += switches.len();
        for label in switches {
            if !pages::SEARCH
                .iter()
                .any(|found| found.page == page && found.label == label)
            {
                missing.push(format!("{label} ({page:?})"));
            }
        }
    }
    assert!(seen > 0, "a sweep that sees no switch proves nothing");
    assert!(missing.is_empty(), "no entry in SEARCH for {missing:#?}");
}

/// Settings draws itself again until what search opened is drawn, and went on for good when nothing on the page was.
#[gpui_kit::test]
fn settings_stops_looking_for_what_search_found_once_the_mark_is_gone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view) = open_settings(cx, &Arc::new(Fake::new()), None);
    let looks = |visual: &mut VisualTestContext| {
        frame(visual);
        visual.update(|_, cx| view.read(cx).reveal_mark)
    };
    let tools = pages::SEARCH.iter().find(|found| found.label == "Tools").unwrap();
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.open_found(tools, window, cx);
            view.marked_until = Some(Instant::now());
        });
    });
    assert!(looks(&mut visual), "no row is named as the page is");
    visual.executor().advance_clock(MARKED_FOR);
    visual.run_until_parked();
    assert!(!looks(&mut visual));
}

/// The mark on what search opened is whole until its last moment, and goes out over that.
#[test]
fn the_mark_on_what_search_opened_goes_out_over_its_last_moment() {
    let now = Instant::now();
    let until = Some(now + MARKED_FOR);
    let left = |after: Duration, still: bool| SettingsView::mark_left(until, now + after, still);
    assert_eq!(left(Duration::ZERO, false), 1.);
    assert_eq!(left(MARKED_FOR.saturating_sub(MARK_FADES), false), 1.);
    let midway = MARKED_FOR.saturating_sub(MARK_FADES / 2);
    let half = left(midway, false);
    assert!((half - 0.5).abs() < 0.01, "{half}");
    assert_eq!(left(MARKED_FOR, false), 0.);
    assert_eq!(left(MARKED_FOR + MARK_FADES, false), 0.);
    assert_eq!(left(midway, true), 1., "with motion reduced it is there, then gone");
    assert_eq!(SettingsView::mark_left(None, now, false), 1.);
}

/// A notice that came up while the Settings dialog was open was drawn under it, so its Undo could not be
/// pressed and a press where it was closed the dialog instead.
#[gpui_kit::test]
fn a_notices_undo_takes_its_press_over_an_open_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let fake = Arc::new(Fake::new());
    let (mut visual, _) = open_settings(cx, &fake, None);
    go_to(&mut visual, "labels");
    let before = settings(&mut visual).labels;
    click(&mut visual, "settings-button-label-down-0");
    assert_ne!(settings(&mut visual).labels, before, "the press moved the label");
    press_notice(&mut visual, "settings-undo-labels");
    assert_eq!(settings(&mut visual).labels, before, "Undo put the labels back");
    visual.update(|window, cx| assert!(window.has_active_dialog(cx), "the dialog is still open"));
    // Beside the notices the backdrop still takes the press, and closes the dialog.
    let beside = visual.update(|window, cx| {
        window.render_frame(cx);
        point(px(20.), window.find("settings-body").bounds().center().y)
    });
    testing::press_at(&mut visual, beside, 1);
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "the backdrop still takes a press"));
}
