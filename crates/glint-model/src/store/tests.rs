use super::*;
use crate::custom::CustomCommand;
use crate::entries::{FoldersAt, SortKey};
use crate::grid::TileSize;
use crate::groups::GroupBy;
use crate::i18n::Language;
use crate::menu_rows::RowMenu;
use crate::paths::KnownId;
use crate::style::{BarAt, HeadSize};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

const HOUR: i64 = 3_600_000;

/// The place `text` names.
fn place(text: &str) -> Location {
    Location::parse(text)
}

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
            r#"{{"theme":"system","backdrop":"solid","accent":"glint","fontSize":"medium","#,
            r#""showLineNumbers":true,"maxResults":10000,"#,
            r#""editorPath":"","exclusions":{},"saveSearchHistory":true,"#,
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
            r#"{{"name":"Gray","color":10265519}}],"followXyplorer":false,"sidebarTiles":true,"sidebarFolded":[],"#,
            r#""quickRenames":["{{now:yyyyMMdd}}_{{name}}","{{now:yyyyMMdd_HHmm}}_{{name}}","{{name}}_{{now:yyyyMMdd}}"],"#,
            r#""quickFolders":["{{now:yyyy-MM-dd}}","{{now:yyyyMMdd_HHmm}}"],"windowsPreviewers":true,"#,
            r#""previewDetailsOpen":false,"previewLabelsOpen":false}}"#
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
    assert_eq!(s.custom_commands, []);
}

/// A list of commands Glint can't read, from a newer version or a file edited by hand, costs the commands it can't read
/// and no other setting.
#[test]
fn the_persons_commands_are_kept_and_a_damaged_one_costs_only_itself() {
    let mut state = AppState::default();
    state.settings.custom_commands = vec![CustomCommand {
        id: "cmd-1".into(),
        label: "فتح هنا".into(),
        program: "wt.exe".into(),
        args: vec!["-d".into(), "{folder}".into()],
        ..CustomCommand::default()
    }];
    let json = persisted_json(&state).unwrap();
    assert!(
        json.contains(r#""customCommands":[{"id":"cmd-1","label":"فتح هنا","program":"wt.exe""#),
        "{json}"
    );
    assert_eq!(load_persisted(&json), state);
    let damaged = r#"{"state":{"settings":{"theme":"dark","customCommands":[{"label":5,"program":"a.exe"},
        {"label":"Kept","program":"a.exe"}]}},"version":0}"#;
    let settings = load_persisted(damaged).settings;
    assert_eq!(settings.theme, Theme::Dark);
    let labels: Vec<&str> = settings.custom_commands.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["Kept"]);
    let no_list = r#"{"state":{"settings":{"theme":"dark","customCommands":"x"}},"version":0}"#;
    assert_eq!(load_persisted(no_list).settings.custom_commands, []);
}

#[test]
fn what_is_hidden_from_the_sidebar_is_kept_and_stays_out_of_the_file_while_nothing_is() {
    use crate::sidebar::{SidebarPart, SidebarSection};
    let mut state = AppState::default();
    assert!(!persisted_json(&state).unwrap().contains("sidebarHidden"));
    SidebarPart::Known(KnownId::Music).set_hidden(&mut state.settings.sidebar_hidden, true);
    SidebarPart::Section(SidebarSection::Labels).set_hidden(&mut state.settings.sidebar_hidden, true);
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""sidebarHidden":["music","labels"]"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn a_pinned_place_takes_the_place_of_another_and_both_stay_pinned() {
    let [a, b, c] = ["C:\\a", "C:\\b", "C:\\c"].map(Location::from_path);
    let mut state = AppState {
        pinned: vec![a.clone(), b.clone(), c.clone()],
        ..AppState::default()
    };
    state.move_pin(&a, &c);
    assert_eq!(state.pinned, [b.clone(), c.clone(), a.clone()]);
    state.move_pin(&c, &b);
    assert_eq!(state.pinned, [c.clone(), b.clone(), a.clone()]);
    state.move_pin(&Location::from_path("C:\\d"), &b);
    assert_eq!(state.pinned, [c, b, a], "it isn't pinned");
}

#[test]
fn a_pinned_place_put_in_quick_access_is_kept_there_until_it_is_put_back_or_unpinned() {
    use crate::sidebar::SidebarSection::{Network, Pinned, QuickAccess};
    let [a, b, share] = ["C:\\a", "C:\\b", r"\\nas\photos"].map(Location::parse);
    let mut state = AppState::default();
    for place in [&a, &b, &share] {
        state.toggle_pin(place);
    }
    assert!(!persisted_json(&state).unwrap().contains("quickPins"));
    assert_eq!(
        [&a, &b, &share].map(|p| state.pin_section(p)),
        [Pinned, Pinned, Network]
    );

    // Last there, or before another one, wherever the two were in the list.
    state.put_pin(&a, QuickAccess, None);
    assert_eq!(state.pinned, [b.clone(), share.clone(), a.clone()]);
    state.put_pin(&share, QuickAccess, Some(&a));
    state.put_pin(&b, QuickAccess, Some(&a));
    assert_eq!(state.pinned, [share.clone(), b.clone(), a.clone()]);
    assert_eq!([&a, &b, &share].map(|p| state.pin_section(p)), [QuickAccess; 3]);
    let json = persisted_json(&state).unwrap();
    assert!(
        json.contains(r#""quickPins":["C:\\a","C:\\b","\\\\nas\\photos"]"#),
        "{json}"
    );
    assert_eq!(load_persisted(&json), state);

    // Out of there, each goes home, whichever section is named.
    state.put_pin(&share, Pinned, None);
    state.put_pin(&b, Pinned, None);
    assert_eq!([&share, &b].map(|p| state.pin_section(p)), [Network, Pinned]);

    // Unpinned, it is forgotten that it was there, and what isn't pinned is put nowhere.
    state.toggle_pin(&a);
    state.toggle_pin(&a);
    assert_eq!(state.pin_section(&a), Pinned);
    state.put_pin(&Location::parse("C:\\d"), QuickAccess, None);
    assert!(state.quick_pins.is_empty());
    let unpinned_since = r#"{"state":{"pinned":["D:\\Work"],"quickPins":["D:\\Work","D:\\Gone"]},"version":0}"#;
    assert_eq!(
        load_persisted(unpinned_since).quick_pins,
        [r"D:\Work".to_string()].into()
    );
}

#[test]
fn the_order_of_the_sidebar_is_kept_once_a_section_was_moved() {
    use crate::sidebar::SidebarSection;
    let mut state = AppState::default();
    assert!(!persisted_json(&state).unwrap().contains("sidebarOrder"));
    SidebarSection::Pinned.take_place_of(SidebarSection::QuickAccess, &mut state.settings.sidebar_order);
    let json = persisted_json(&state).unwrap();
    assert!(
        json.contains(r#""sidebarOrder":["pinned","quickAccess","thisPc","#),
        "{json}"
    );
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn the_language_is_windows_own_and_kept_once_one_was_chosen() {
    let mut state = AppState::default();
    assert_eq!(state.settings.language, None);
    assert!(!persisted_json(&state).unwrap().contains(r#""language""#));
    for language in Language::OFFERED {
        state.settings.language = Some(language);
        let json = persisted_json(&state).unwrap();
        assert!(json.contains(&format!(r#""language":"{}""#, language.code())), "{json}");
        assert_eq!(load_persisted(&json), state);
    }
}

#[test]
fn a_language_that_isnt_offered_reads_as_windows_own() {
    let read = |language: &str| {
        let json = format!(r#"{{"state":{{"settings":{{"language":{language},"theme":"dark"}}}},"version":0}}"#);
        let settings = load_persisted(&json).settings;
        assert_eq!(settings.theme, Theme::Dark, "the rest is read: {language}");
        settings.language
    };
    assert_eq!(read(r#""de""#), Some(Language::De));
    assert_eq!(read(r#""zh-cn""#), Some(Language::ZhHans));
    // What Glint wrote up to 0.12, what a later version may, and the language for testing.
    for none in ["null", r#""system""#, r#""fr""#, r#""qps-ploc""#, "7"] {
        assert_eq!(read(none), None, "{none}");
    }
}

#[test]
fn pictures_on_folders_stay_out_of_the_file_until_they_are_switched_off() {
    let mut state = AppState::default();
    assert!(state.settings.grid.folder_pictures);
    assert!(!persisted_json(&state).unwrap().contains("folderPictures"));
    state.settings.grid.folder_pictures = false;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""folderPictures":false"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn pictures_lie_on_a_folders_front_once_that_was_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.grid.pictures_in_front);
    assert!(!persisted_json(&state).unwrap().contains("folderPicturesInFront"));
    state.settings.grid.pictures_in_front = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""folderPicturesInFront":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn folders_as_wide_as_photos_are_off_and_kept_once_they_were_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.grid.wide_folders);
    assert!(!persisted_json(&state).unwrap().contains("wideFolders"));
    state.settings.grid.wide_folders = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""wideFolders":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn labels_and_tags_have_dots_and_stay_where_they_are_until_that_was_chosen() {
    let mut state = AppState::default();
    assert_eq!(state.settings.marks, MarkSettings::default());
    let json = persisted_json(&state).unwrap();
    assert!(!json.contains("markRibbons") && !json.contains("markDrag"), "{json}");
    state.settings.marks.ribbons = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""markRibbons":true"#), "{json}");
    assert!(!json.contains("markDrag"), "each for itself: {json}");
    assert_eq!(load_persisted(&json), state);
    state.settings.marks.drag = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""markRibbons":true,"markDrag":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn one_row_for_the_address_and_the_toolbar_is_off_and_kept_once_it_was_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.title_bar.one_row);
    assert!(!persisted_json(&state).unwrap().contains("oneRow"));
    state.settings.title_bar.one_row = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""oneRow":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn a_switch_for_light_and_dark_is_off_and_kept_once_it_was_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.title_bar.mode_switch);
    assert!(!persisted_json(&state).unwrap().contains("modeSwitch"));
    state.settings.title_bar.mode_switch = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""modeSwitch":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn fast_moves_and_glints_own_progress_stay_out_of_the_file_until_they_are_switched_off() {
    let mut state = AppState::default();
    let transfers = state.settings.transfers;
    assert!(transfers.fast && transfers.own_progress);
    let json = persisted_json(&state).unwrap();
    assert!(!json.contains("fastMoves") && !json.contains("ownProgress"), "{json}");
    state.settings.transfers.fast = false;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""fastMoves":false"#), "{json}");
    assert_eq!(load_persisted(&json), state);
    // That of other programs is off until it is switched on.
    assert!(!transfers.others_progress && !json.contains("othersProgress"), "{json}");
    state.settings.transfers.own_progress = false;
    state.settings.transfers.others_progress = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""ownProgress":false,"othersProgress":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn windows_menu_on_a_right_click_is_off_and_kept_once_it_was_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.right_click.windows_first);
    assert!(!persisted_json(&state).unwrap().contains("windowsMenuFirst"));
    state.settings.right_click.windows_first = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""windowsMenuFirst":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn what_shift_adds_to_windows_menu_waits_for_shift_until_it_is_always_wanted() {
    let mut state = AppState::default();
    assert!(!state.settings.right_click.extended);
    assert!(!persisted_json(&state).unwrap().contains("windowsMenuExtended"));
    state.settings.right_click.extended = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""windowsMenuExtended":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn glints_menus_stay_in_its_window_until_they_may_go_past_it() {
    let mut state = AppState::default();
    assert!(!state.settings.right_click.past_window);
    assert!(!persisted_json(&state).unwrap().contains("menusPastWindow"));
    state.settings.right_click.past_window = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""menusPastWindow":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn the_menus_rows_are_as_they_come_until_one_is_hidden_or_moved() {
    let mut state = AppState::default();
    assert!(!persisted_json(&state).unwrap().contains("menuRows"));
    let rows = &mut state.settings.menu_rows;
    rows.of_mut(RowMenu::Files).set_hidden("compress", true);
    rows.of_mut(RowMenu::Space).move_to(RowMenu::Space, &[], 2, 0);
    let json = persisted_json(&state).unwrap();
    assert!(
        json.contains(r#""menuRows":{"files":{"hidden":["compress"]}"#),
        "{json}"
    );
    assert_eq!(load_persisted(&json), state);
    // What can't be read leaves the menus as they come, and the other settings as they are.
    let damaged = r#"{"state":{"settings":{"showHidden":true,"menuRows":{"files":7}}},"version":0}"#;
    let read = load_persisted(damaged).settings;
    assert!(read.show_hidden && read.menu_rows == crate::menu_rows::MenuRows::default());
}

#[test]
fn a_double_click_that_goes_up_is_off_and_kept_once_it_was_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.list.double_click_up);
    assert!(!persisted_json(&state).unwrap().contains("doubleClickUp"));
    state.settings.list.double_click_up = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""doubleClickUp":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

/// [#235](https://github.com/shadijhade/glint/issues/235)
#[test]
fn how_high_rows_are_is_kept_as_steps_which_an_edited_file_cant_overdo() {
    let mut state = AppState::default();
    assert!(!persisted_json(&state).unwrap().contains("RowHeight"));
    state.settings.row_heights = RowHeights {
        files: Steps::new(5),
        places: Steps::new(-3),
        tabs: Steps::NONE,
    };
    let json = persisted_json(&state).unwrap();
    assert!(
        json.contains(r#""fileRowHeight":5"#) && json.contains(r#""placeRowHeight":-3"#),
        "{json}"
    );
    assert!(!json.contains("tabRowHeight"), "{json}");
    assert_eq!(load_persisted(&json), state);

    let edited = json.replace(r#""fileRowHeight":5"#, r#""fileRowHeight":9000"#);
    let edited = load_persisted(&edited.replace(r#""placeRowHeight":-3"#, r#""placeRowHeight":"low""#));
    let RowHeights { files, places, .. } = edited.settings.row_heights;
    assert_eq!((files.get(), places), (Steps::MOST, Steps::NONE));
    assert_eq!((Steps::new(-9).get(), Steps::new(2).rems()), (Steps::LEAST, 0.25));
}

/// [#219](https://github.com/shadijhade/glint/issues/219), [#231](https://github.com/shadijhade/glint/issues/231) and
/// [#232](https://github.com/shadijhade/glint/issues/232)
#[test]
fn what_drives_titles_and_the_wheel_do_is_kept_once_it_was_chosen() {
    let mut state = AppState::default();
    let json = persisted_json(&state).unwrap();
    for name in [
        "thisPcTiles",
        "networkTiles",
        "groupTitles",
        "holdOpens",
        "zoomKeepsView",
    ] {
        assert!(!json.contains(name), "{name} in {json}");
    }
    state.settings.drive_tiles = DriveTileSettings {
        this_pc: true,
        network: true,
    };
    state.settings.list.group_titles = GroupTitles::Band;
    state.settings.list.hold_opens = true;
    state.settings.grid.zoom_keeps_view = true;
    let json = persisted_json(&state).unwrap();
    for kept in [
        r#""thisPcTiles":true"#,
        r#""networkTiles":true"#,
        r#""groupTitles":"band""#,
        r#""holdOpens":true"#,
        r#""zoomKeepsView":true"#,
    ] {
        assert!(json.contains(kept), "{kept} in {json}");
    }
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn downloads_by_date_is_off_and_kept_once_it_was_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.list.group_downloads);
    assert!(!persisted_json(&state).unwrap().contains("groupDownloads"));
    state.settings.list.group_downloads = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""groupDownloads":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn columns_that_do_not_fit_are_left_out_until_they_are_kept() {
    let mut state = AppState::default();
    assert!(!state.settings.list.keep_columns);
    let json = persisted_json(&state).unwrap();
    assert!(!json.contains("keepColumns"), "{json}");
    // The names' width counts only in such a list.
    assert_eq!(state.settings.columns.name, None);
    state.settings.list.keep_columns = true;
    state.settings.columns.name = Some(240.);
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""keepColumns":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn everything_is_asked_only_once_it_was_chosen() {
    let mut state = AppState::default();
    assert!(!persisted_json(&state).unwrap().contains("askEverything"));
    state.settings.instant.everything = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""askEverything":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn sizes_on_disk_are_off_and_kept_with_their_column_once_they_were_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.list.on_disk);
    let json = persisted_json(&state).unwrap();
    assert!(!json.contains("sizeOnDisk") && !json.contains("ondisk"), "{json}");
    // Turned on twice it is there once, and turned off nothing is left of it.
    state.settings.say_on_disk(true);
    state.settings.say_on_disk(false);
    assert_eq!(state, AppState::default());
    state.settings.say_on_disk(true);
    state.settings.say_on_disk(true);
    state.settings.columns.on_disk = Some(120.0);
    state.settings.sort = Sort {
        key: SortKey::OnDisk,
        desc: true,
    };
    let json = persisted_json(&state).unwrap();
    for part in [
        r#""sizeOnDisk":true"#,
        r#""listColumns":["modified","type","size","ondisk"]"#,
        r#""columns":{"ondisk":120.0}"#,
        r#""sort":{"key":"ondisk","desc":true}"#,
    ] {
        assert!(json.contains(part), "{part} in {json}");
    }
    assert_eq!(load_persisted(&json), state);
}

/// [#211](https://github.com/shadijhade/glint/issues/211)
#[test]
fn folders_on_the_network_are_measured_by_themselves_only_once_that_was_chosen() {
    let mut state = AppState::default();
    assert!(!persisted_json(&state).unwrap().contains("networkFolderSizes"));
    state.settings.list.network_sizes = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""networkFolderSizes":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn thumbnails_are_without_their_types_icon_until_it_is_chosen_and_that_is_kept() {
    let mut state = AppState::default();
    assert!(!state.settings.thumbnails.type_icons);
    assert!(!persisted_json(&state).unwrap().contains("thumbnailTypeIcons"));
    state.settings.thumbnails.type_icons = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""thumbnailTypeIcons":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn extensions_are_shown_until_they_are_hidden_and_that_is_kept() {
    let mut state = AppState::default();
    assert!(!state.settings.naming.hides_extensions);
    assert!(!persisted_json(&state).unwrap().contains("hideExtensions"));
    state.settings.naming.hides_extensions = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""hideExtensions":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn a_name_that_opens_by_itself_is_on_and_kept_once_it_was_switched_off() {
    let mut state = AppState::default();
    let naming = state.settings.naming;
    assert!(naming.new_archives && naming.slow_click);
    let json = persisted_json(&state).unwrap();
    assert!(
        !json.contains("nameNewArchives") && !json.contains("slowClickRenames"),
        "{json}"
    );
    state.settings.naming.new_archives = false;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""nameNewArchives":false"#), "{json}");
    assert!(!json.contains("slowClickRenames"), "each for itself: {json}");
    assert_eq!(load_persisted(&json), state);
    state.settings.naming.slow_click = false;
    let json = persisted_json(&state).unwrap();
    let kept = r#""nameNewArchives":false,"slowClickRenames":false,"#;
    assert!(json.contains(kept), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn files_stay_beside_their_archive_until_it_was_chosen_otherwise() {
    let mut state = AppState::default();
    assert_eq!(state.settings.archives, ArchiveSettings::default());
    let json = persisted_json(&state).unwrap();
    assert!(!json.contains("archives"), "{json}");
    state.settings.archives.deletes_originals = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""archivesDeleteOriginals":true"#), "{json}");
    assert!(!json.contains("archivesInOtherPane"), "each for itself: {json}");
    assert_eq!(load_persisted(&json), state);
    state.settings.archives.in_other_pane = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""archivesInOtherPane":true"#), "{json}");
    assert!(!json.contains("archivesInTheirApp"), "they open like folders: {json}");
    assert_eq!(load_persisted(&json), state);
    state.settings.archives.in_their_app = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""archivesInTheirApp":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn a_new_tab_opens_behind_and_the_bar_says_the_times_until_that_was_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.tabs.new_in_front);
    assert_eq!(state.settings.status, StatusSettings::default());
    let json = persisted_json(&state).unwrap();
    assert!(
        !json.contains("newTabsInFront")
            && !json.contains("hideTimes")
            && !json.contains("hideStatusButtons")
            && !json.contains("statusDates")
            && !json.contains("statusCounts")
            && !json.contains("statusViewButtons")
            && !json.contains("noticesInStatusBar"),
        "{json}"
    );
    state.settings.tabs.new_in_front = true;
    state.settings.status = StatusSettings {
        hide_times: true,
        hide_buttons: true,
        dates: StatusDates {
            created: true,
            modified: true,
        },
        notices: true,
        counts: StatusCounts::Numbers,
        view_buttons: true,
    };
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""newTabsInFront":true"#), "{json}");
    let kept = r#""hideTimes":true,"hideStatusButtons":true,"statusDates":true,"statusCounts":"numbers","statusViewButtons":true,"noticesInStatusBar":true"#;
    assert!(json.contains(kept), "{json}");
    assert_eq!(load_persisted(&json), state);
}

/// [#209](https://github.com/shadijhade/glint/issues/209)
#[test]
fn a_date_that_the_bar_says_alone_is_kept_by_its_name() {
    let mut state = AppState::default();
    for (created, modified, kept) in [
        (true, false, r#""statusDates":"created""#),
        (false, true, r#""statusDates":"modified""#),
    ] {
        state.settings.status.dates = StatusDates { created, modified };
        let json = persisted_json(&state).unwrap();
        assert!(json.contains(kept), "{json}");
        assert_eq!(load_persisted(&json), state);
    }
}

#[test]
fn what_a_new_tab_opens_is_saved_once_it_was_chosen() {
    let mut state = AppState::default();
    assert_eq!(state.settings.tabs.opens_at, NewTabAt::Here);
    let json = persisted_json(&state).unwrap();
    assert!(
        !json.contains("newTabsOpen") && !json.contains("newTabFolder"),
        "{json}"
    );
    state.settings.tabs.opens_at = NewTabAt::ThisPc;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""newTabsOpen":"thispc""#), "{json}");
    assert!(!json.contains("newTabFolder"), "{json}");
    assert_eq!(load_persisted(&json), state);
    // The folder stays while another answer is chosen, whatever is in its name.
    state.settings.tabs.folder = PathBuf::from("D:\\العمل\\Projects");
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""newTabFolder":"D:\\العمل\\Projects""#), "{json}");
    assert_eq!(load_persisted(&json), state);
    // An answer of a later version is none.
    let later = json.replace("thispc", "gallery");
    assert_eq!(load_persisted(&later).settings.tabs.opens_at, NewTabAt::Here);
}

/// Issue #188.
#[test]
fn a_start_folder_of_ones_own_is_saved_once_it_was_picked() {
    let mut state = AppState::default();
    state.settings.start_folder = StartFolder::Picked;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""startFolder":"picked""#), "{json}");
    assert!(!json.contains("pickedStartFolder"), "{json}");
    assert_eq!(load_persisted(&json), state);
    state.settings.picked_start_folder = PathBuf::from("D:\\العمل");
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""pickedStartFolder":"D:\\العمل""#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn deleting_for_good_asks_and_is_saved_once_it_doesnt() {
    let mut state = AppState::default();
    assert!(state.settings.for_good.confirm);
    assert!(!persisted_json(&state).unwrap().contains("confirmDeleteForGood"));
    state.settings.for_good.confirm = false;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""confirmDeleteForGood":false"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn what_the_list_the_tiles_quick_look_properties_the_panes_and_this_pc_show_is_kept_once_it_was_chosen() {
    let mut state = AppState::default();
    let json = persisted_json(&state).unwrap();
    for key in [
        "tileNames",
        "listStripes",
        "quickLookPlays",
        "quickLookWindow",
        "ownProperties",
        "videoCovers",
        "textsEdited",
        "panePaths",
        "thisPcFolders",
        "dragOpensFolders",
        "keepRecent",
    ] {
        assert!(!json.contains(key), "{key} in {json}");
    }
    let settings = &mut state.settings;
    (settings.grid.names, settings.list.stripes) = (false, true);
    (settings.quick_look.plays, settings.videos.covers) = (false, true);
    (settings.quick_look.own_window, settings.texts.edited) = (true, true);
    settings.properties.own_window = false;
    (settings.panes.paths, settings.this_pc.folders) = (true, false);
    (settings.drag.opens_folders, settings.recent.keeps) = (false, false);
    let json = persisted_json(&state).unwrap();
    let kept = concat!(
        r#""tileNames":false,"listStripes":true,"quickLookPlays":false,"quickLookWindow":true,"ownProperties":false,"#,
        r#""videoCovers":true,"textsEdited":true,"panePaths":true,"thisPcFolders":false,"dragOpensFolders":false,"#,
        r#""keepRecent":false,"#
    );
    assert!(json.contains(kept), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn the_pins_are_a_list_and_kept_as_tiles_once_that_was_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.pinned.tiles);
    assert!(!persisted_json(&state).unwrap().contains("pinnedTiles"));
    state.settings.pinned.tiles = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""pinnedTiles":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn the_sidebars_cloud_drives_are_off_and_kept_once_they_were_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.clouds.in_sidebar);
    assert!(!persisted_json(&state).unwrap().contains("sidebarClouds"));
    state.settings.clouds.in_sidebar = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""sidebarClouds":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn a_click_that_opens_the_trees_folders_is_off_and_kept_once_it_was_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.tree.click_opens);
    assert!(!persisted_json(&state).unwrap().contains("treeClickOpens"));
    state.settings.tree.click_opens = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""treeClickOpens":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn a_sidebar_that_opens_on_hover_is_off_and_kept_once_it_was_chosen() {
    let mut state = AppState::default();
    assert!(!state.settings.rail.opens_on_hover);
    assert!(!persisted_json(&state).unwrap().contains("sidebarOpensOnHover"));
    state.settings.rail.opens_on_hover = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""sidebarOpensOnHover":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn a_file_from_before_has_a_solid_window_and_mica_stays_once_it_is_chosen() {
    let mut state = AppState::default();
    let solid = persisted_json(&state).unwrap();
    let before = solid.replacen(r#""backdrop":"solid""#, r#""backdrop":"mica""#, 1);
    assert_ne!(before, solid);
    assert_eq!(load_persisted(&before), state);
    state.settings.backdrop = Backdrop::Mica;
    assert_eq!(load_persisted(&persisted_json(&state).unwrap()), state);
}

#[test]
fn the_sidebars_foot_has_names_and_the_file_says_so_once_it_is_a_row_of_icons() {
    let mut state = AppState::default();
    assert!(!state.settings.rail.compact_footer);
    assert!(!persisted_json(&state).unwrap().contains("compactFooter"));
    state.settings.rail.compact_footer = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""compactFooter":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn what_is_hidden_of_the_window_is_kept_once_it_was_chosen_and_no_theme_changes_it() {
    let mut state = AppState::default();
    assert!(!persisted_json(&state).unwrap().contains("hide"));
    assert_eq!(state.settings.head().size, HeadSize::Regular);
    assert_eq!(state.settings.bar_at(), Some(BarAt::UnderFiles));
    state.settings.hides = HiddenSettings {
        head: true,
        column_heads: true,
        toolbar: true,
    };
    state.settings.style.head.size = HeadSize::Poster;
    assert_eq!(state.settings.head().size, HeadSize::Hidden);
    assert_eq!(state.settings.bar_at(), None);
    let json = persisted_json(&state).unwrap();
    let kept = r#""hideHead":true,"hideColumnHeads":true,"hideToolbar":true,"#;
    assert!(json.contains(kept), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn the_types_with_windows_icons_are_kept_once_they_were_chosen() {
    let mut state = AppState::default();
    let json = persisted_json(&state).unwrap();
    assert!(!json.contains("windowsIcon") && !json.contains("windowsFolderIcons"));
    let icons = &mut state.settings.windows_icons;
    assert!(!icons.has("docx"), "no type has one until they are switched on");
    icons.on = true;
    assert!(icons.has("docx") && icons.has("zip"));
    // Programs and shortcuts have icons of their own, and a name without an extension is of no type.
    for none in ["exe", "scr", "lnk", "url", ""] {
        assert!(!icons.has(none), "{none:?}");
    }
    let written = |text: &str| WindowsIcons::written(text).collect::<Vec<_>>();
    // With the commas of Arabic and Chinese too.
    assert_eq!(
        written("docx، xlsx；zip、rar，7z"),
        ["docx", "xlsx", "zip", "rar", "7z"]
    );
    icons.folders = true;
    icons.types = written(".docx, *.XLSX;zip  report.tar.gz,?,*.*, *");
    assert_eq!(icons.types, ["docx", "xlsx", "zip", "gz"]);
    assert!(icons.has("zip") && !icons.has("rar"));
    let json = persisted_json(&state).unwrap();
    let kept = r#""windowsFolderIcons":true,"windowsIcons":true,"windowsIconTypes":["docx","xlsx","zip","gz"],"#;
    assert!(json.contains(kept), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn hiding_the_tray_icon_is_kept_once_it_was_chosen() {
    let mut state = AppState::default();
    assert!(!persisted_json(&state).unwrap().contains("hideTrayIcon"));
    state.settings.tray.hide_icon = true;
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""hideTrayIcon":true"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn the_previews_place_and_height_are_kept_once_they_were_chosen() {
    let mut state = AppState::default();
    let json = persisted_json(&state).unwrap();
    assert!(!json.contains("previewPlace") && !json.contains("previewHeight"));
    (state.settings.preview_place, state.settings.preview_height) = (PreviewPlace::Sidebar, Some(312.5));
    let json = persisted_json(&state).unwrap();
    let kept = r#""previewWidth":null,"previewPlace":"sidebar","previewHeight":312.5,"#;
    assert!(json.contains(kept), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn the_sidebars_width_is_kept_once_it_was_dragged() {
    let mut state = AppState::default();
    assert!(!persisted_json(&state).unwrap().contains("sidebarWidth"));
    state.settings.sidebar_width = Some(300.);
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""sidebarWidth":300.0"#), "{json}");
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn what_text_is_written_in_is_kept_once_it_was_chosen() {
    let mut state = AppState::default();
    let json = persisted_json(&state).unwrap();
    assert!(!json.contains("textWeight") && !json.contains(r#""font""#) && !json.contains("codeFont"));
    let s = &mut state.settings;
    (s.font_size, s.text_weight) = (FontSize::ExtraLarge, TextWeight::Semibold);
    (s.font, s.head_font, s.code_font) = ("Georgia".into(), "Impact".into(), "Consolas".into());
    let json = persisted_json(&state).unwrap();
    let text = r#""fontSize":"extralarge","textWeight":"semibold","font":"Georgia","headFont":"Impact","codeFont":"Consolas","#;
    assert!(json.contains(text), "{json}");
    assert_eq!(load_persisted(&json), state);
    // Each weight is heavier than the one before it, and none is more than bold.
    let weights = [TextWeight::Regular, TextWeight::Semibold, TextWeight::Bold].map(TextWeight::raise);
    assert!(weights[0] == 0 && weights.is_sorted() && 400 + weights[2] <= 700);
}

#[test]
fn the_interfaces_size_is_kept_within_its_bounds_and_stays_out_of_the_file_at_100() {
    let mut state = AppState::default();
    assert!(!persisted_json(&state).unwrap().contains("interfaceSize"));
    state.settings.interface_size = InterfaceSize::from(150);
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""fontSize":"medium","interfaceSize":150,"#), "{json}");
    assert_eq!(load_persisted(&json), state);
    // A number no one can choose is the nearest one, and what is no size leaves the default.
    for (written, percent) in [("40", 100), ("130", 130), ("900", 200), ("-5", 100), ("\"200\"", 100)] {
        let edited = format!(r#"{{"state":{{"settings":{{"interfaceSize":{written}}}}},"version":0}}"#);
        let size = load_persisted(&edited).settings.interface_size;
        assert_eq!(size.percent(), percent, "{written}");
    }
    let offered = InterfaceSize::OFFERED.map(InterfaceSize::times);
    assert_eq!(offered, [1., 1.25, 1.5, 1.75, 2.]);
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
fn the_widths_of_plugins_dialogs_are_written_only_once_there_are_any() {
    let mut state = AppState::default();
    assert!(!persisted_json(&state).unwrap().contains("pluginWidths"));
    state.plugin_widths.insert("font-desk/Sort fonts".into(), 920.);
    let json = persisted_json(&state).unwrap();
    assert!(
        json.contains(r#""pluginWidths":{"font-desk/Sort fonts":920.0}"#),
        "{json}"
    );
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn allowed_plugins_are_written_only_once_there_are_any() {
    let mut state = AppState::default();
    assert!(!persisted_json(&state).unwrap().contains("allowedPlugins"));
    let agreed = Agreed {
        files: Some("a1".into()),
        may: BTreeSet::from(["read:chosen".into()]),
        in_making: false,
    };
    let made = Agreed {
        in_making: true,
        ..Agreed::default()
    };
    state.allowed_plugins.insert("mine".into(), made);
    state.allowed_plugins.insert("picture-tools".into(), agreed);
    let json = persisted_json(&state).unwrap();
    let kept = r#""allowedPlugins":{"mine":{"inMaking":true},"picture-tools":{"files":"a1","may":["read:chosen"]}}"#;
    assert!(json.contains(kept), "{json}");
    assert_eq!(load_persisted(&json), state);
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
            path: place("C:\\"),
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
    assert_eq!(s.pinned, [place("C:\\a")]);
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
        r#"{"state":[],"version":0}"#,
        r#"{"state":"x","version":0}"#,
        "not json",
        "",
    ] {
        assert!(parse_persisted(text).is_none(), "{text}");
    }
}

/// A key written twice, as a hand edit can leave it, gives its last value, as JavaScript reads it: such a file was
/// read as no saved state at all.
#[test]
fn a_saved_state_with_a_key_written_twice_reads_as_its_last_value() {
    let twice = r#"{"state":{"query":"old"},"version":0,"state":{"query":"new"},"version":0}"#;
    assert_eq!(parse_persisted(twice).map(|s| s.query), Some("new".to_owned()));
    let versions = r#"{"state":{"query":"x"},"version":3,"version":0}"#;
    assert_eq!(parse_persisted(versions).map(|s| s.query), Some("x".to_owned()));
    assert!(parse_persisted(r#"{"state":{"query":"x"},"version":0,"version":3}"#).is_none());
}

#[test]
fn optional_fields_round_trip_and_stay_out_when_unset() {
    let mut state = AppState::default();
    state.settings.columns.size = Some(120.5);
    state.settings.start_folder = StartFolder::ThisPc;
    state.session = Some(Session {
        dual: true,
        active_pane: 1,
        mosaic: None,
        panes: vec![SessionPane {
            paths: vec![place("C:\\")],
            active: 0,
            views: None,
            tiles: None,
            sets: None,
        }],
        closed: Vec::new(),
    });
    let json = persisted_json(&state).unwrap();
    assert!(json.contains(r#""columns":{"size":120.5}"#) && json.contains(r#""startFolder":"thispc""#));
    assert!(json.contains(r#""session":{"dual":true,"activePane":1,"panes":[{"paths":["C:\\"],"active":0}]}"#));
    assert_eq!(load_persisted(&json), state);
}

/// The tiles' sizes of zoomed tabs came after the file format too: they are written only once a tab has its own, and a
/// size this version doesn't know leaves every tab to follow Settings.
#[test]
fn a_tabs_own_tile_size_round_trips_and_stays_out_while_no_tab_has_one() {
    let pane = SessionPane {
        paths: vec![place("C:\\"), place("D:\\")],
        active: 0,
        views: Some(vec![ViewMode::Grid, ViewMode::Grid]),
        tiles: Some(vec![None, Some(TileSize::Huge)]),
        sets: None,
    };
    let json = serde_json::to_string(&pane).unwrap();
    assert!(json.contains(r#""tiles":[null,"huge"]"#), "{json}");
    let read: SessionPane = serde_json::from_str(&json).unwrap();
    assert_eq!(read, pane);
    assert_eq!([0, 1, 2].map(|i| read.tiles_of(i)), [None, Some(TileSize::Huge), None]);

    let newer: SessionPane = serde_json::from_str(&json.replace("huge", "colossal")).unwrap();
    assert_eq!((newer.paths.len(), newer.tiles), (2, None));
    let older: SessionPane = serde_json::from_str(r#"{"paths":["C:\\"],"active":0}"#).unwrap();
    assert_eq!(older.tiles_of(0), None);
}

/// Clean up's settings came after the file format: a file from before them loads with their defaults, and they are
/// written only once something differs, so that file stays as it was.
#[test]
fn clean_up_settings_load_as_defaults_and_stay_out_of_the_file_while_default() {
    let old = r#"{"state":{"settings":{"theme":"dark","showHidden":true},"pinned":["C:\\Work"]},"version":0}"#;
    let s = load_persisted(old);
    assert_eq!(s.settings.theme, Theme::Dark);
    assert!(s.settings.show_hidden);
    let cleanup = &s.settings.cleanup;
    assert_eq!(*cleanup, CleanupSettings::default());
    assert_eq!(cleanup.last_kind, None);
    assert_eq!(cleanup.keep, Vec::<String>::new());
    assert!(cleanup.confirm_before_recycle);
    assert_eq!(cleanup.big_at_least, None);
    assert!(cleanup.prefetch);
    assert!(
        !persisted_json(&AppState::default()).unwrap().contains("cleanup"),
        "nothing is written for the defaults"
    );
}

#[test]
fn clean_up_settings_round_trip() {
    let mut state = AppState::default();
    state.settings.cleanup = CleanupSettings {
        last_kind: Some("Big".into()),
        keep: vec![r"D:\Windows".into(), "node_modules".into()],
        confirm_before_recycle: false,
        big_at_least: Some(50 << 20),
        prefetch: false,
    };
    let json = persisted_json(&state).unwrap();
    assert!(
        json.contains(
            r#""cleanup":{"lastKind":"Big","keep":["D:\\Windows","node_modules"],"confirmBeforeRecycle":false,"bigAtLeast":52428800,"prefetch":false}"#
        ),
        "{json}"
    );
    assert_eq!(load_persisted(&json), state);
}

#[test]
fn clean_up_settings_that_do_not_read_fall_back_safely() {
    // The whole section of another shape: the defaults.
    for value in ["5", "\"big\"", "[]", "null"] {
        let text = format!(r#"{{"state":{{"settings":{{"cleanup":{value}}}}},"version":0}}"#);
        assert_eq!(
            load_persisted(&text).settings.cleanup,
            CleanupSettings::default(),
            "{value}"
        );
    }
    // Each field on its own: what reads is taken, what doesn't keeps its default.
    let s = load_persisted(
        r#"{"state":{"settings":{"cleanup":{"lastKind":7,"keep":["D:\\x",5],"confirmBeforeRecycle":"no",
                "bigAtLeast":-1,"prefetch":false}}},"version":0}"#,
    );
    assert_eq!(s.settings.cleanup.last_kind, None);
    assert!(s.settings.cleanup.keep.is_empty(), "one bad name costs the list");
    assert!(s.settings.cleanup.confirm_before_recycle);
    assert_eq!(s.settings.cleanup.big_at_least, None);
    assert!(!s.settings.cleanup.prefetch, "what reads is taken");
    let s = load_persisted(
        r#"{"state":{"settings":{"cleanup":{"lastKind":"Empty","bigAtLeast":18446744073709551615}}},"version":0}"#,
    );
    assert_eq!(s.settings.cleanup.last_kind.as_deref(), Some("Empty"));
    assert_eq!(s.settings.cleanup.big_at_least, Some(u64::MAX));
}

#[test]
fn history_moves_repeats_up_and_keeps_at_least_ten() {
    let mut s = AppState::default();
    let c = place("C:\\");
    s.add_to_history("a", &c, 1);
    s.add_to_history("b", &c, 2);
    s.add_to_history("a", &c, 3);
    let order: Vec<_> = s.history.iter().map(|h| (h.query.as_str(), h.timestamp)).collect();
    assert_eq!(order, vec![("a", 3), ("b", 2)]);
    s.remove_from_history("b", &c);
    assert_eq!(s.history.len(), 1);
    s.settings.max_history_items = 0;
    for i in 0..30 {
        s.add_to_history(&format!("q{i}"), &place(""), i);
    }
    assert_eq!(s.history.len(), 10);
    assert_eq!(s.history[0].query, "q29");
    s.settings.text_search.save_search_history = false;
    s.add_to_history("never", &place(""), 99);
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
    let share = &place("\\\\192.168.1.6\\share");
    let work = &place("D:\\Work");
    let mut s = AppState::default();
    // Only a pinned place has a name in the sidebar.
    assert!(!s.name_pin(share, "nShare"));
    assert!(s.pin_names.is_empty());
    s.toggle_pin(share);
    s.toggle_pin(work);
    assert!(s.name_pin(share, "  my   NAS\tshare "));
    assert_eq!(s.pin_name(share), Some("my NAS share"));
    assert!(s.name_pin(share, "nShare"));
    assert_eq!(s.pin_name(share), Some("nShare"));
    assert_eq!(s.pin_name(work), None);
    // A long name is cut; nothing at all gives the share back its own.
    assert!(s.name_pin(work, &"x".repeat(LONGEST_PIN_NAME + 9)));
    assert_eq!(s.pin_name(work).map(|n| n.chars().count()), Some(LONGEST_PIN_NAME));
    assert!(s.name_pin(work, "   "));
    assert_eq!(s.pin_name(work), None);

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
fn pins_that_come_together_are_added_once_each_and_go_together() {
    let mut s = AppState::default();
    let [work, photos, media] = ["D:\\Work", "D:\\Photos", r"\\nas\media"].map(place);
    s.toggle_pin(&work);
    // One that is pinned already is left as it is, also where its path is written another way, and so is a second one.
    let added = s.pin_new([photos.clone(), place("d:\\work"), media.clone(), place("D:\\PHOTOS")]);
    assert_eq!(added, [photos.clone(), media.clone()]);
    assert_eq!(s.pinned, [work.clone(), photos.clone(), media]);
    assert_eq!(s.pin_new([photos.clone()]), []);
    // One that was unpinned since isn't pinned again.
    s.toggle_pin(&photos);
    for place in &added {
        s.unpin(place);
    }
    assert_eq!(s.pinned, [work]);
}

#[test]
fn pins_saved_searches_and_remotes_toggle_and_replace() {
    let mut s = AppState::default();
    s.toggle_pin(&place("C:\\a"));
    s.toggle_pin(&place("C:\\b"));
    s.toggle_pin(&place("C:\\a"));
    assert_eq!(s.pinned, [place("C:\\b")]);
    let search = SavedSearch {
        query: "x".into(),
        folder: place("C:\\Docs"),
    };
    s.toggle_saved_search(search);
    s.toggle_saved_search(SavedSearch {
        query: "x".into(),
        folder: place("c:\\docs"),
    });
    assert_eq!(s.saved_searches, []);
    s.toggle_saved_search(SavedSearch {
        query: "x".into(),
        folder: place("C:\\Docs"),
    });
    s.toggle_saved_search(SavedSearch {
        query: "y".into(),
        folder: place("C:\\Docs"),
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
    s.set_folder_view(&place("C:\\Photos"), Some(grid), 10);
    let sort = Sort {
        key: SortKey::Size,
        desc: true,
    };
    s.set_folder_view(
        &place("c:\\PHOTOS"),
        Some(FolderViewPatch {
            sort: Some(sort),
            ..Default::default()
        }),
        20,
    );
    assert_eq!(s.folder_views.len(), 1);
    let v = s.folder_views.get("c:\\photos").unwrap();
    assert_eq!((v.view, v.sort, v.at), (Some(ViewMode::Grid), Some(sort), 20));
    assert_eq!(s.folder_view(&place("C:\\Photos")), Some(v));
    s.set_folder_view(&place("C:\\photos"), None, 30);
    assert!(s.folder_views.is_empty());
    for i in 0..(MAX_FOLDER_VIEWS + 3) {
        s.set_folder_view(
            &place(&format!("C:\\f{i}")),
            Some(FolderViewPatch::default()),
            i64::try_from(i).unwrap_or(i64::MAX),
        );
    }
    assert_eq!(s.folder_views.len(), MAX_FOLDER_VIEWS);
    assert!(!s.folder_views.contains_key("c:\\f0") && !s.folder_views.contains_key("c:\\f2"));
    assert!(s.folder_views.contains_key("c:\\f3"));
}

/// Nothing is a grouping a folder can have as much as any other, and is not the same as having none of its own.
#[test]
fn a_folders_grouping_is_kept_beside_its_sort_and_nothing_is_one_too() {
    let mut s = AppState::default();
    let set = |s: &mut AppState, group_by: GroupBy, at: i64| {
        let change = FolderViewPatch {
            group_by: Some(group_by),
            ..Default::default()
        };
        s.set_folder_view(&place("C:\\Downloads"), Some(change), at);
    };
    let sort = Sort {
        key: SortKey::Modified,
        desc: true,
    };
    set(&mut s, GroupBy::Date, 10);
    let sorted = FolderViewPatch {
        sort: Some(sort),
        ..Default::default()
    };
    s.set_folder_view(&place("C:\\Downloads"), Some(sorted), 20);
    let kept = |s: &AppState| s.folder_view(&place("c:\\downloads")).cloned().expect("a view");
    assert_eq!((kept(&s).group_by, kept(&s).sort), (Some(GroupBy::Date), Some(sort)));
    let read = |text: &str| serde_json::from_str::<FolderView>(text).expect("a view");
    let text = serde_json::to_string(&kept(&s)).expect("JSON");
    assert!(text.contains(r#""groupBy":"date""#), "{text}");
    assert_eq!(read(&text), kept(&s));
    set(&mut s, GroupBy::None, 30);
    let text = serde_json::to_string(&kept(&s)).expect("JSON");
    assert!(text.contains(r#""groupBy":"none""#), "{text}");
    assert_eq!(read(&text).group_by, Some(GroupBy::None));
    // A view from before there were any, and a grouping of a version after this one.
    assert_eq!(read(r#"{"view":"grid","at":5}"#).group_by, None);
    let newer = read(r#"{"view":"grid","groupBy":"project","at":5}"#);
    assert_eq!((newer.group_by, newer.view), (None, Some(ViewMode::Grid)));
}

#[test]
fn how_folders_open_is_said_only_when_it_is_no_list() {
    let text = |view| {
        let settings = Settings {
            view,
            ..Settings::default()
        };
        serde_json::to_string(&settings).expect("JSON")
    };
    assert!(!text(ViewMode::List).contains(r#""view""#));
    let photos = text(ViewMode::Photos);
    assert!(photos.contains(r#""view":"photos""#), "{photos}");
    let read: Settings = serde_json::from_str(&photos).expect("settings");
    assert_eq!(read.view, ViewMode::Photos);
    let newer: Settings = serde_json::from_str(r#"{"view":"globe","tileSize":"large"}"#).expect("settings");
    assert_eq!((newer.view, newer.tile_size), (ViewMode::List, TileSize::Large));
}

#[test]
fn only_changed_shortcuts_are_saved() {
    let text = |settings: &Settings| serde_json::to_string(settings).expect("JSON");
    assert!(!text(&Settings::default()).contains("shortcuts"));
    let read = |saved: &str| -> Settings { serde_json::from_str(saved).expect("settings") };
    let changed = read(r#"{"shortcuts":{"Up":[],"Back":["Alt+A","Backspace"]}}"#);
    let saved = text(&changed);
    assert!(
        saved.contains(r#""quickShortcut":"Ctrl+Alt+F","shortcuts":{"Back":["Alt+A","Backspace"],"Up":[]},"#),
        "{saved}"
    );
    assert_eq!(read(&saved), changed);
    // Other settings don't suffer from what isn't a list of them.
    let unread = read(r#"{"shortcuts":"Alt+A","tileSize":"large"}"#);
    assert!(unread.shortcuts.is_empty() && unread.tile_size == TileSize::Large);
}

/// Up to version 1.0 it was a switch, on for folders first and off for folders among the files.
#[test]
fn the_place_of_folders_is_saved_as_the_switch_it_was_and_files_first_beside_that() {
    let read = |saved: &str| {
        let mut settings = Settings {
            folders_at: FoldersAt::Among,
            ..Settings::default()
        };
        let map = serde_json::from_str(&format!(r#"{{"foldersFirst":{saved}}}"#)).expect("an object");
        let unread = settings.read_fields(map);
        (settings.folders_at, unread)
    };
    for (at, saved) in [
        (FoldersAt::First, "true"),
        (FoldersAt::Among, "false"),
        (FoldersAt::Last, r#""last""#),
    ] {
        assert_eq!(serde_json::to_string(&at).expect("JSON"), saved);
        assert_eq!(read(saved), (at, vec![]));
    }
    // What a later version may have, or an edited file, changes nothing.
    for unknown in [r#""middle""#, "1", "null", "{}"] {
        assert_eq!(read(unknown), (FoldersAt::Among, vec!["foldersFirst"]), "{unknown}");
    }
    // A folder keeps its own beside its sort, and one that has none says nothing of it.
    let mut s = AppState::default();
    let set = |s: &mut AppState, change: FolderViewPatch| s.set_folder_view(&place("C:\\Downloads"), Some(change), 10);
    let grid = Some(ViewMode::Grid);
    set(
        &mut s,
        FolderViewPatch {
            view: grid,
            ..Default::default()
        },
    );
    let text = |s: &AppState| serde_json::to_string(s.folder_view(&place("C:\\Downloads")).expect("a view"));
    assert_eq!(text(&s).expect("JSON"), r#"{"view":"grid","at":10}"#);
    let folders_at = Some(FoldersAt::Last);
    set(
        &mut s,
        FolderViewPatch {
            folders_at,
            ..Default::default()
        },
    );
    let text = text(&s).expect("JSON");
    assert_eq!(text, r#"{"foldersFirst":"last","view":"grid","at":10}"#);
    let kept: FolderView = serde_json::from_str(&text).expect("a view");
    assert_eq!((kept.folders_at, kept.view), (folders_at, grid));
}

#[test]
fn visits_count_and_forget_the_least_used() {
    let mut s = AppState::default();
    s.record_visit(&place("C:\\a"), 1000);
    s.record_visit(&place("C:\\a"), 2000);
    assert_eq!(s.visits.get("C:\\a"), Some(&Visit { count: 2, last: 2000 }));
    for i in 0..(MAX_VISITS + 2) {
        s.record_visit(&place(&format!("C:\\d{i}")), 3000);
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
            "settings":{"tileSize":"colossal","theme":"dark","language":"fr","groupBy":"git","maxHistoryItems":"many",
                "listColumns":["modified","bogus"],"showHidden":true,"sort":{"key":"name","desc":true}},
            "mode":"video",
            "visits":{"C:/a":{"count":3},"C:/b":{"last":9},"C:/c":{"count":2,"last":7}}},"version":0}"#;
    let s = load_persisted(text);
    let d = Settings::default();
    assert_eq!(s.query, "keep");
    assert_eq!(s.pinned, [place("C:/a")]);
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
    assert_eq!(session.panes[0].paths, [place("C:\\")]);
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
    assert_eq!(s.pinned, [place("C:\\Work")]);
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

fn layout(paths: &[&str], dual_split: Option<f64>) -> Workspace {
    Workspace {
        session: Session {
            dual: paths.len() > 1,
            active_pane: 0,
            mosaic: None,
            panes: paths
                .iter()
                .map(|p| SessionPane {
                    paths: vec![place(p)],
                    active: 0,
                    views: Some(vec![ViewMode::Grid]),
                    tiles: None,
                    sets: None,
                })
                .collect(),
            closed: Vec::new(),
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
    assert_eq!(w.session.panes[0].paths, [place("C:\\b")]);
    // Nothing to keep: no name, or no tab.
    assert_eq!(
        s.save_workspace("   ", layout(&["C:\\a"], None)),
        Err(WorkspaceNotSaved::NoName)
    );
    assert_eq!(
        s.save_workspace("Empty", Workspace::default()),
        Err(WorkspaceNotSaved::NoTabs)
    );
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
        assert!(s.save_workspace(&format!("w{n}"), layout(&["C:\\a"], None)).is_ok());
    }
    assert_eq!(
        s.save_workspace("one too many", layout(&["C:\\a"], None)),
        Err(WorkspaceNotSaved::TooMany)
    );
    // An existing one can still be saved over when the list is full.
    assert!(s.save_workspace("b", layout(&["C:\\z"], None)).is_ok());
}

#[test]
fn an_id_at_the_end_of_u64_does_not_wrap_into_one_in_use() {
    let mut s = AppState::default();
    for (id, name) in [("ws-0", "Zero"), ("ws-1", "One"), ("ws-18446744073709551615", "Odd")] {
        s.workspaces.push(Workspace {
            id: id.into(),
            name: name.into(),
            ..Workspace::default()
        });
    }
    let id = s.save_workspace("New", layout(&["C:\\n"], None)).unwrap();
    assert_eq!(
        s.workspaces.iter().filter(|w| w.id == id).count(),
        1,
        "{id} names one workspace"
    );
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
    assert_eq!(s.pinned, [place("C:\\Work")]);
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
    assert_eq!(s.pinned, [place("C:\\Work")]);
    let kept: Vec<_> = s.workspaces.iter().map(|w| w.name.as_str()).collect();
    assert!(kept.contains(&"Good") && kept.contains(&"Odd"), "{kept:?}");
    assert!(s.workspaces.iter().all(|w| !w.id.is_empty() && !w.name.is_empty()));
    assert_eq!(s.workspace("ws-1").unwrap().session.panes[0].paths, [place("C:\\a")]);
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

/// A path in `C:\` named `name` and an unpaired surrogate, which no valid Unicode text can hold.
fn not_unicode(name: &str) -> PathBuf {
    let mut units: Vec<u16> = format!("C:\\{name}").encode_utf16().collect();
    units.push(0xD800);
    PathBuf::from(OsString::from_wide(&units))
}

#[test]
fn paths_that_are_not_valid_unicode_are_saved_and_loaded_whole() {
    assert!(not_unicode("Work").to_str().is_none());
    let folder = Location::from_path(not_unicode("Work"));
    let other = Location::from_path(not_unicode("Other"));
    let mut s = AppState {
        path: folder.clone(),
        last_folder: Some(other.clone()),
        ..AppState::default()
    };
    s.toggle_pin(&folder);
    assert!(s.name_pin(&folder, "Work"));
    s.toggle_saved_search(SavedSearch {
        query: "report".into(),
        folder: folder.clone(),
    });
    s.add_to_history("report", &folder, HOUR);
    s.record_visit(&folder, HOUR);
    let grid = FolderViewPatch {
        view: Some(ViewMode::Grid),
        ..FolderViewPatch::default()
    };
    s.set_folder_view(&folder, Some(grid), HOUR);
    let session = Session {
        dual: false,
        active_pane: 0,
        mosaic: None,
        panes: vec![SessionPane {
            paths: vec![folder.clone(), other.clone()],
            active: 1,
            views: None,
            tiles: None,
            sets: None,
        }],
        closed: Vec::new(),
    };
    s.session = Some(session.clone());
    s.save_workspace(
        "Odd",
        Workspace {
            session,
            ..Workspace::default()
        },
    )
    .unwrap();
    s.settings.editor_path = not_unicode("Tools").join("edit.exe");
    s.settings.gallery_folders = vec![not_unicode("Pictures")];
    assert_eq!(
        (
            s.pinned.len(),
            s.saved_searches.len(),
            s.history.len(),
            s.visits.len(),
            s.folder_views.len(),
            s.workspaces.len()
        ),
        (1, 1, 1, 1, 1, 1)
    );

    let json = persisted_json(&s).unwrap();
    assert!(serde_json::from_str::<serde_json::Value>(&json).is_ok(), "{json}");
    let loaded = parse_persisted(&json).unwrap();
    assert_eq!(loaded, s);
    // The keys hold every unit too, so the pin's name, the visit and the view are found again.
    assert_eq!(loaded.pin_name(&folder), Some("Work"));
    assert!(loaded.visits.contains_key(&folder.map_key()));
    assert_eq!(loaded.folder_view(&folder).and_then(|v| v.view), Some(ViewMode::Grid));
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

#[test]
fn a_pinned_file_is_in_a_list_of_its_own_with_a_name_and_an_order_like_a_folders() {
    use crate::sidebar::SidebarSection::QuickAccess;
    let [work, paint, zip] =
        [r"D:\Work", r"D:\paint.exe", r"D:\old.zip"].map(|p| Location::from_path(PathBuf::from(p)));
    let mut state = AppState::default();
    assert!(!persisted_json(&state).expect("json").contains("pinnedFiles"));
    state.pin(&work, PinKind::Folder);
    for file in [&paint, &zip, &zip] {
        state.pin(file, PinKind::File);
    }
    // The archive is pinned once, whether as a file or as the folder it opens as.
    state.pin(&zip, PinKind::Folder);
    assert_eq!((state.pinned.len(), state.pinned_files.len()), (1, 2));
    state.move_pin(&zip, &work);
    assert_eq!(
        state.pinned_files,
        [paint.clone(), zip.clone()],
        "a folder makes no room for it"
    );
    state.move_pin(&zip, &paint);
    assert_eq!(state.pinned_files, [zip.clone(), paint.clone()]);
    assert!(state.name_pin(&paint, "Paint"));
    state.put_pin(&paint, QuickAccess, None);

    // All of it is there in the next run.
    let back = load_persisted(&persisted_json(&state).expect("json"));
    assert_eq!((&back.pinned, &back.pinned_files), (&state.pinned, &state.pinned_files));
    assert_eq!(
        (back.pin_name(&paint), back.pin_section(&paint)),
        (Some("Paint"), QuickAccess)
    );

    state.toggle_pin(&zip);
    state.unpin(&paint);
    assert!(state.pinned_files.is_empty() && state.pin_names.is_empty() && state.quick_pins.is_empty());
}
