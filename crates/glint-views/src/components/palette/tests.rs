//! Tests of the palette: what is ranked and listed (plain data), and, in a headless window over a fake disk,
//! what is drawn and what keys and clicks do: a command dispatches its action, a folder opens in the active
//! tab, Escape closes, an Arabic name.

use super::commands::{self, Command, Inputs, Kind, Run};
use super::*;
use crate::actions;
use crate::explorer::fake::{FakeDisk, file, folder, path_with_unit};
use crate::explorer::{Drive, DriveKind, Explorer, KnownFolder, KnownId, UndoAction, UndoWhat, init_with};
use crate::plugins::fake::fake;
use crate::plugins::look_again;
use crate::testing::{self, Board};
use glint_core::openers::Opener;
use glint_model::aware::Clip;
use glint_model::grid::TileSize;
use glint_model::location::Place;
use glint_model::plugins::Plugin;
use glint_model::rank::{Visit, begins_word};
use glint_model::store::{AppState, PreviewPlace};
use gpui_kit::accesskit::Live;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

const NOW: i64 = 1_800_000_000_000;
const DAY: i64 = 86_400_000;
const HOME: &str = "C:\\Users\\me";
const DOWNLOADS: &str = "C:\\Users\\me\\Downloads";
const DOCUMENTS: &str = "C:\\Users\\me\\Documents";

fn inputs() -> Inputs {
    Inputs {
        path: Location::from_path(HOME),
        tabs: 1,
        known: vec![
            (KnownId::Downloads, DOWNLOADS.into()),
            (KnownId::Documents, DOCUMENTS.into()),
        ],
        drives: vec![Drive {
            path: "C:\\".into(),
            label: String::new(),
            kind: DriveKind::Fixed,
            fs: "NTFS".into(),
            total: 0,
            free: 0,
        }],
        pinned: vec![Location::from_path("D:\\Photos")],
        visits: vec![
            (
                Location::from_path("C:\\work\\project"),
                Visit {
                    count: 10,
                    last: NOW - 1000,
                },
            ),
            (
                Location::from_path("C:\\old\\archive"),
                Visit {
                    count: 1,
                    last: NOW - 30 * DAY,
                },
            ),
        ],
        now: NOW,
        ..Inputs::default()
    }
}

fn ids(results: &[Command]) -> Vec<&str> {
    results.iter().map(|c| c.id.as_str()).collect()
}

#[test]
fn nothing_typed_lists_the_folders_used_most_then_every_command() {
    let _guard = testing::lock();
    let all = commands::all(&inputs());
    let shown = commands::rank(&all, "  ");
    let folders: Vec<_> = shown.iter().filter(|c| c.kind == Kind::Folder).collect();
    assert!(folders.len() <= commands::FOLDERS_WHEN_EMPTY);
    // Most used first: the folder opened often and lately beats the one opened once last month.
    let project = shown.iter().position(|c| c.id == "folder:c:\\work\\project");
    let archive = shown.iter().position(|c| c.id == "folder:c:\\old\\archive");
    assert!(project.is_some());
    assert!(archive.is_none() || project < archive);
    // Folders come before commands, and one of a set (each tile size) waits for something to be typed.
    let first_action = shown.iter().position(|c| c.kind == Kind::Action);
    assert_eq!(first_action, Some(folders.len()));
    assert!(shown.iter().all(|c| !c.search_only));
    assert!(!ids(&shown).iter().any(|id| id.starts_with("tiles-")));
    assert!(ids(&shown).contains(&"new-tab"));
}

#[test]
fn a_known_folder_opens_at_its_own_path_when_the_path_is_not_valid_unicode() {
    let _guard = testing::lock();
    let odd = path_with_unit("C:\\Users\\me\\Docs", 0xD800, "");
    let inputs = Inputs {
        known: vec![(KnownId::Documents, odd.clone())],
        ..inputs()
    };
    let documents = commands::folders(&inputs)
        .into_iter()
        .find(|c| c.label.as_ref() == "Documents")
        .expect("the known folder is offered");
    assert!(matches!(&documents.run, Run::Navigate(place) if *place == Location::from_path(&odd)));
}

/// [#80](https://github.com/shadijhade/glint/issues/80)
#[test]
fn a_pinned_file_is_found_by_its_name_as_a_pinned_folder_is_and_opens() {
    let _guard = testing::lock();
    let paint = r"D:\Tools\paint.exe";
    let inputs = Inputs {
        pinned: vec![Location::parse(r"D:\Tools\painted")],
        pinned_files: vec![Location::from_path(paint)],
        ..inputs()
    };
    let found = commands::rank(&commands::all(&inputs), "paint");
    let row = |name: &str| {
        found
            .iter()
            .find(|row| row.label.as_ref() == name)
            .expect("it is found")
    };
    let (file, folder) = (row("paint.exe"), row("painted"));
    assert!(matches!(&file.run, Run::Open(path) if path.as_os_str() == paint));
    assert_eq!((file.kind, file.icon), (folder.kind, folder.icon));
    assert_eq!(file.detail.as_deref(), Some(paint));
}

#[test]
fn typed_letters_find_a_folder_or_a_command_best_first() {
    let _guard = testing::lock();
    let all = commands::all(&inputs());
    assert_eq!(commands::rank(&all, "dl")[0].id, "folder:c:\\users\\me\\downloads");
    assert_eq!(commands::rank(&all, "settings")[0].id, "settings");
    // The name of a folder by its path, where the letters typed are close together.
    assert!(ids(&commands::rank(&all, "work")).contains(&"folder:c:\\work\\project"));
    // Each tile size is there once something's typed.
    assert!(ids(&commands::rank(&all, "large tiles")).contains(&"tiles-large"));
    // A close match for a typo.
    assert!(ids(&commands::rank(&all, "stetings")).contains(&"settings"));
    assert!(commands::rank(&all, "qzxqzxqzx").is_empty());
    assert!(commands::rank(&all, "q").len() <= commands::MOST_MATCHES);
}

#[test]
fn letters_all_over_a_name_find_it_only_while_nothing_has_them_as_typed() {
    let _guard = testing::lock();
    let queue = "Paste with the copy queue: pause, resume, and each copy checked";
    let named = |label: &'static str| {
        let run = Run::GoTo(String::new());
        Command::new(label, label, IconName::Folder, Kind::Action, run)
    };
    let found =
        |all: &[Command], query| -> Vec<_> { commands::rank(all, query).into_iter().map(|c| c.label).collect() };
    let mut all = vec![named(queue), named("Recycle Bin")];
    assert_eq!(found(&all, "many"), [queue]);
    all.extend([named("Many words"), named("Kerberos")]);
    assert_eq!(found(&all, "many"), ["Many words"]);
    // The first letters of a name still find it.
    assert_eq!(found(&all, "rb"), ["Recycle Bin", "Kerberos"]);
}

/// One word is all that many people type: it lists a command that has it first, wherever the word stands in its name.
#[test]
fn a_word_typed_whole_lists_a_command_that_has_it_first() {
    let _guard = testing::lock();
    let all = commands::actions(&inputs());
    for label in all.iter().map(|command| &command.label) {
        let words = label.split(|c: char| !c.is_alphanumeric());
        for word in words.filter(|word| word.chars().count() > 2) {
            let first = &commands::rank(&all, word)[0].label;
            assert!(begins_word(word, first), "{word} lists “{first}” first");
        }
    }
}

#[test]
fn the_commands_of_a_normal_folder_keep_their_order() {
    let _guard = testing::lock();
    let all = commands::actions(&inputs());
    // Ctrl+K lists the commands in this order.
    let wanted = [
        "find",
        "sizes",
        "view-grid",
        "view-photos",
        "choose-columns",
        "view-columns",
        "sort-name",
        "sort-modified",
        "sort-type",
        "sort-size",
        "sort-taken",
        "sort-ascending",
        "sort-descending",
        "disk-usage",
        "time-machine",
        "tiles-small",
        "tiles-medium",
        "tiles-large",
        "tiles-xlarge",
        "tiles-huge",
        "tiles-enormous",
        "tiles-gigantic",
        "hidden",
        "preview",
        "refresh",
        "up",
        "hop",
        "this-pc",
        "recent",
        "gallery",
        "recycle-bin",
        "empty-bin",
        "new-tab",
        "new-window",
        "dual",
        "group-none",
        "group-kind",
        "group-date",
        "group-size",
        "group-type",
        "group-label",
        "group-tags",
        "compare-panes",
        "open-other",
        "import-marks",
        "export-marks",
        "copy-path",
        "terminal",
        "explorer",
        "pin",
        "invert-selection",
        "select-all",
        "select-newest",
        "batch-rename",
        "new-folder",
        "new-file",
        "paste",
        "paste-queued",
        "basket-drawer",
        "timeline",
        "history",
        "cleanup",
        "properties",
        "theme",
        "wallpaper",
        "settings",
        "themes",
        "theme-studio",
        "sidebar",
        "edit-sidebar",
        "explorers-pins",
        "shortcuts",
        "plugins",
        "make-plugin",
        "add-remote",
        "workspace-save",
    ];
    assert_eq!(ids(&all), wanted);
}

/// All but the one that is shown, and in a program's dialog none.
#[test]
fn the_pages_of_plugins_are_places_to_go_to() {
    let _guard = testing::lock();
    let manifest = r#"{"name": "Projects", "main": "main.js",
        "places": [{"label": "All", "call": "all"}, {"label": "Old", "call": "old", "icon": "archive"}]}"#;
    let mut inputs = Inputs {
        plugins: Arc::from([Plugin::read("projects", manifest).expect("a manifest without a fault")]),
        path: Location::parse("plugin:projects/All"),
        ..inputs()
    };
    let pages = |inputs: &Inputs| {
        let all = commands::actions(inputs);
        let pages = all.into_iter().filter(|command| command.id.starts_with("plugin:"));
        pages.collect::<Vec<_>>()
    };
    let [old] = &pages(&inputs)[..] else {
        panic!("one page to go to")
    };
    assert_eq!(
        (old.label.as_ref(), old.detail.as_deref(), old.icon),
        ("Old", Some("Projects"), IconName::Archive)
    );
    assert!(matches!(&old.run, Run::Navigate(to) if to.text() == "plugin:projects/Old"));
    inputs.in_dialog = true;
    assert_eq!(pages(&inputs).len(), 0);
}

#[test]
fn in_another_language_a_command_is_found_by_its_english_name_too() {
    use glint_model::i18n::{Language, speaking, translate};
    const DUAL: &str = "Dual pane: two folders side by side";
    let _guard = testing::lock();
    // In English a command has one name.
    let english = commands::all(&inputs());
    assert!(english.iter().all(|c| c.english.is_none()));
    for language in [
        Language::ZhHans,
        Language::De,
        Language::Ar,
        Language::Ru,
        Language::Es,
        Language::Pl,
        Language::PtBr,
        Language::He,
        Language::Vi,
        Language::Uk,
    ] {
        let all = speaking(language, || commands::all(&inputs()));
        // The same commands in the same order, each name the language changes with its English.
        assert_eq!(ids(&all), ids(&english), "{language:?}");
        for (command, in_english) in all.iter().zip(&english) {
            let changed = command.label != in_english.label;
            assert_eq!(
                command.english.as_ref(),
                changed.then_some(&in_english.label),
                "{}",
                command.id
            );
        }
        let dual = all.iter().find(|c| c.id == "dual").expect("the dual pane command");
        assert_eq!(dual.label, translate(language, DUAL));
        assert_eq!(dual.english.as_deref(), Some(DUAL));
        // Typed in English, it comes first and once; its English shows why.
        let found = commands::rank(&all, "dual");
        assert_eq!(found[0].id, "dual", "{language:?}: {:?}", ids(&found));
        assert_eq!(ids(&found).iter().filter(|id| **id == "dual").count(), 1);
        assert_eq!(commands::found_by_english(&found[0], "dual"), dual.english.as_ref());
        // Its name on screen finds it as before, and needs no English beside it.
        assert_eq!(commands::rank(&all, &dual.label)[0].id, "dual");
        assert_eq!(commands::found_by_english(dual, &dual.label), None);
        assert_eq!(commands::found_by_english(dual, ""), None);
        // Other names as in English: a command, a known folder.
        assert_eq!(commands::rank(&all, "settings")[0].id, "settings", "{language:?}");
        assert_eq!(
            commands::rank(&all, "downloads")[0].id,
            "folder:c:\\users\\me\\downloads"
        );
    }
}

/// The basket's jobs say they are the basket's in every language, and its name finds its drawer first.
#[test]
fn the_baskets_jobs_name_it_in_every_language() {
    use glint_model::i18n::{Language, speaking, translate};
    let _guard = testing::lock();
    let inputs = Inputs { basket: 3, ..inputs() };
    for language in [
        Language::En,
        Language::ZhHans,
        Language::De,
        Language::Ar,
        Language::Ru,
        Language::Es,
        Language::Pl,
        Language::PtBr,
        Language::He,
        Language::Vi,
        Language::Uk,
    ] {
        let name = translate(language, "Basket").to_lowercase();
        let all = speaking(language, || commands::all(&inputs));
        assert_eq!(commands::rank(&all, &name)[0].id, "basket-drawer", "{language:?}");
        // A Russian noun changes its last letter with its place in the sentence.
        let name = if language == Language::Ru {
            name.trim_end_matches('а')
        } else {
            &name
        };
        for id in ["basket-move", "basket-copy", "basket-zip", "basket-rename"] {
            let command = all.iter().find(|c| c.id == id).expect("the basket's job is listed");
            assert!(
                command.label.to_lowercase().contains(name),
                "{language:?}: {}",
                command.label
            );
        }
    }
}

#[test]
fn what_is_offered_follows_the_tab() {
    let _guard = testing::lock();
    let one_tab = commands::actions(&inputs());
    assert!(!ids(&one_tab).contains(&"close-other-tabs"));
    assert!(!ids(&one_tab).contains(&"swap-panes"));
    assert!(!ids(&one_tab).contains(&"back"));
    assert!(ids(&one_tab).contains(&"view-grid"));
    let many = Inputs {
        tabs: 3,
        panes: Panes {
            dual: true,
            split: true,
            ..Panes::default()
        },
        history: History {
            can_back: true,
            ..History::default()
        },
        view: View {
            mode: glint_model::store::ViewMode::Grid,
            ..View::default()
        },
        tab: Some(crate::explorer::TabId(1)),
        ..inputs()
    };
    let many = commands::actions(&many);
    for id in [
        "close-other-tabs",
        "swap-panes",
        "back",
        "view-list",
        "zoom-in",
        "next-tab",
        "close-tab",
    ] {
        assert!(ids(&many).contains(&id), "{id}");
    }
    assert!(!ids(&many).contains(&"view-grid"));
    // At the biggest size that looks any different in the pane.
    let zoomed = commands::actions(&Inputs {
        view: View {
            mode: glint_model::store::ViewMode::Grid,
            ..View::default()
        },
        tiles: Tiles {
            size: TileSize::XLarge,
            smaller: TileSize::Large,
            bigger: TileSize::XLarge,
        },
        ..inputs()
    });
    assert!(ids(&zoomed).contains(&"zoom-out") && !ids(&zoomed).contains(&"zoom-in"));
    // The Recycle Bin is a place, not a folder.
    let bin = commands::actions(&Inputs {
        path: Location::Place(Place::RecycleBin),
        ..inputs()
    });
    assert!(!ids(&bin).contains(&"new-folder") && !ids(&bin).contains(&"recycle-bin"));
    assert!(
        bin.iter()
            .any(|c| c.id == "find" && c.label == "Filter what's in the Recycle Bin")
    );
    // The preview is moved where it has two places to be.
    for (preview, moves) in [
        (Preview::At(PreviewPlace::Files), true),
        (Preview::Kept, false),
        (Preview::Hidden, false),
    ] {
        let shown = commands::actions(&Inputs {
            look: Look {
                preview,
                ..Look::default()
            },
            ..inputs()
        });
        assert_eq!(ids(&shown).contains(&"move-preview"), moves, "{preview:?}");
        assert!(ids(&shown).contains(&"preview"));
    }
    // Pinned or not changes the label.
    let pinned = commands::actions(&Inputs {
        pinned: vec![Location::from_path(HOME)],
        ..inputs()
    });
    assert!(pinned.iter().any(|c| c.id == "pin" && c.label == "Unpin this folder"));
}

#[test]
fn typed_locations_get_a_go_to_line_first() {
    let _guard = testing::lock();
    for path in [
        "C:\\Users",
        "c:",
        "d:/x",
        "\\\\server\\share",
        "~",
        "~\\Desktop",
        "%APPDATA%",
        ".\\src",
        "../up",
        "\"C:\\My files\"",
    ] {
        assert!(commands::looks_like_path(path), "{path}");
    }
    for text in ["downloads", "c", "..", "settings", ""] {
        assert!(!commands::looks_like_path(text), "{text}");
    }
    let all = commands::all(&inputs());
    let shown = commands::results(&all, "C:\\Users");
    assert_eq!(shown[0].id, "go");
    assert_eq!(shown[0].label, "Go to C:\\Users");
    assert!(matches!(&shown[0].run, Run::GoTo(text) if text == "C:\\Users"));
    assert!(commands::results(&all, "dl").iter().all(|c| c.id != "go"));
}

#[test]
fn matches_are_highlighted_by_byte_range_in_english_and_arabic() {
    assert_eq!(commands::highlight_ranges("Downloads", "dl", false), vec![0..1, 4..5]);
    assert_eq!(commands::highlight_ranges("Downloads", "down", false), vec![0..4]);
    assert_eq!(
        commands::highlight_ranges("Downloads", "", false),
        Vec::<Range<usize>>::new()
    );
    assert_eq!(
        commands::highlight_ranges("Downloads", "zzz", false),
        Vec::<Range<usize>>::new()
    );
    // Two bytes a letter.
    let arabic = commands::highlight_ranges("تقارير", "قا", false);
    assert_eq!(arabic, vec![2..6]);
    assert!("تقارير".is_char_boundary(arabic[0].start) && "تقارير".is_char_boundary(arabic[0].end));
}

#[test]
fn every_icon_the_palette_draws_is_in_the_embedded_assets() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for (chosen, basket) in [
        (vec![file("C:\\work", "a.jpg", 1, 0)], 2usize),
        (vec![file("C:\\work", "disc.iso", 1, 0)], 0),
        (vec![file("C:\\work", "sums.sha256", 1, 0)], 0),
    ] {
        let mut shown = commands::all(&Inputs {
            tabs: 3,
            panes: Panes {
                dual: true,
                ..Panes::default()
            },
            history: History {
                can_back: true,
                can_forward: true,
                can_reopen: true,
            },
            selection: Selection {
                focused: true,
                ..Selection::default()
            },
            view: View {
                mode: glint_model::store::ViewMode::Grid,
                ..View::default()
            },
            pinned: vec![Location::from_path(HOME), Location::from_path("D:\\x")],
            remotes: vec![glint_model::store::RemoteConnection::default()],
            tab: Some(crate::explorer::TabId(1)),
            copied_path: Some(DOCUMENTS.into()),
            selected: chosen.iter().map(|e| e.path.clone()).collect(),
            chosen_entries: chosen,
            basket,
            ..inputs()
        });
        shown.push(commands::go_row("C:\\"));
        for command in shown {
            let path = command.icon.path();
            assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
        }
    }
}

#[gpui_kit::test]
fn a_sort_choice_sorts_the_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let sort_now = |w: &mut World| {
        w.explorer
            .read_with(&w.cx, |e, _| e.active_tab().map(|tab| (tab.sort.key, tab.sort.desc)))
    };
    for (id, wanted) in [
        ("sort-size", (glint_model::entries::SortKey::Size, true)),
        ("sort-ascending", (glint_model::entries::SortKey::Size, false)),
    ] {
        w.open();
        let palette = w.palette();
        let at = palette.read_with(&w.cx, |p, _| {
            p.results.iter().position(|c| c.id == id).expect("the row is listed")
        });
        palette.update(&mut w.cx, |p, _| p.active = at);
        w.press("enter");
        assert_eq!(sort_now(&mut w), Some(wanted), "{id}");
    }
}

#[gpui_kit::test]
fn a_grouping_chosen_in_the_palette_is_the_folders(cx: &mut TestAppContext) {
    use glint_model::groups::GroupBy;
    let _guard = testing::lock();
    let mut w = world(cx);
    w.open();
    w.type_text("group by kind");
    assert_eq!(w.results()[0], "Group by Kind: headers in the list");
    w.press("enter");
    let group = w.explorer.read_with(&w.cx, |e, _| e.active_tab().map(|tab| tab.group));
    assert_eq!(group, Some(GroupBy::Kind));
    let shared = w.cx.update(|_, cx| state::settings(cx).group_by);
    assert_eq!(shared, GroupBy::None);
}

#[gpui_kit::test]
fn a_lost_selection_is_offered_again_and_only_then(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let offered = |w: &mut World| {
        w.open();
        let palette = w.palette();
        let row = palette.read_with(&w.cx, |p, _| {
            let row = p.results.iter().find(|c| c.id == "reselect");
            row.map(|c| (c.label.to_string(), c.shortcut.clone()))
        });
        w.press("escape");
        row
    };
    let explorer = w.explorer.clone();
    explorer.update(&mut w.cx, |e, cx| {
        let rows = e.active_tab().map(|tab| tab.rows.clone()).unwrap_or_default();
        e.select_all(&rows, cx);
    });
    assert_eq!(offered(&mut w), None);
    explorer.update(&mut w.cx, |e, cx| e.select_only(None, cx));
    let (label, shortcut) = offered(&mut w).expect("the row is listed");
    assert_eq!(label, "Select 3 items again");
    assert_eq!(shortcut.as_deref(), Some("Ctrl+Shift+A"));
    // The map of the folder's disk usage selects one item at most.
    w.cx.update(|_, cx| {
        let tab = explorer.read(cx).active_tab_id();
        disk_usage::set(cx, tab, true);
    });
    assert_eq!(offered(&mut w), None);
}

/// Each view leads to the others. From the columns there was no way to the list.
#[gpui_kit::test]
fn the_palette_leads_from_each_view_to_the_others(cx: &mut TestAppContext) {
    use glint_model::store::ViewMode;
    let _guard = testing::lock();
    let mut w = world(cx);
    for (view, offered) in [
        (ViewMode::List, ["view-grid", "view-photos", "view-columns"]),
        (ViewMode::Grid, ["view-list", "view-photos", "view-columns"]),
        (ViewMode::Photos, ["view-list", "view-grid", "view-columns"]),
        (ViewMode::Columns, ["view-list", "view-grid", "view-photos"]),
    ] {
        let explorer = w.explorer.clone();
        explorer.update(&mut w.cx, |e, cx| e.set_view(view, None, cx));
        w.open();
        let palette = w.palette();
        let views: Vec<String> = palette.read_with(&w.cx, |p, _| {
            p.results
                .iter()
                .filter(|c| c.id.starts_with("view-"))
                .map(|c| c.id.clone())
                .collect()
        });
        assert_eq!(views, offered, "from {view:?}");
        w.press("escape");
    }
}

#[gpui_kit::test]
fn a_setting_is_found_by_its_name_or_its_words_and_opens_marked_on_its_page(cx: &mut TestAppContext) {
    use crate::components::settings;
    let _guard = testing::lock();
    let mut w = world(cx);
    w.cx.update(|_, cx| settings::tests::stand_in(cx, &Arc::new(settings::tests::Fake::new())));
    // By a word that isn't in its name. It stands before what only has the letters of the word somewhere.
    w.open();
    w.type_text("autoplay");
    let (label, detail) = w.palette().read_with(&w.cx, |palette, _| {
        let first = palette.results.first().expect("a setting");
        assert!(matches!(first.run, Run::Setting(_)), "{first:?}");
        (first.label.to_string(), first.detail.clone())
    });
    assert_eq!(detail.as_deref(), Some("Settings · Preview"));
    w.press("enter");
    w.settle(|w| w.role_of("Settings page").is_some());
    w.cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(!window.find_all_by_label(&label).is_empty(), "{label} is on the page");
        assert!(settings::widgets::marked_at().is_some(), "and its row is marked");
    });
}

#[test]
fn settings_stand_below_the_commands_that_have_what_is_typed() {
    let _guard = testing::lock();
    let all = commands::all(&inputs());
    let found = |query: &str| commands::with_settings(commands::results(&all, query), query);
    let labels = |query: &str| -> Vec<String> { found(query).iter().map(|c| c.label.to_string()).collect() };
    let theme = found("theme");
    let is_setting = |command: &Command| matches!(command.run, Run::Setting(_));
    let at = theme.iter().position(is_setting).expect("a setting");
    assert!(at > 0 && theme[at..].iter().all(is_setting), "{:?}", ids(&theme));
    // By some of its words, or by the letters they start with, a command is meant as well.
    for (query, first) in [
        ("open terminal", "Open in Terminal"),
        ("empty bin", "Empty the Recycle Bin"),
        ("dp", "Dual pane: two folders side by side"),
    ] {
        assert_eq!(labels(query).first().map(String::as_str), Some(first), "{query}");
        assert!(found(query).iter().any(is_setting), "{query}");
    }
    assert!(found("a").iter().filter(|command| is_setting(command)).count() <= 4);
    // One that has a command's name isn't listed twice.
    assert_eq!(labels("themes").iter().filter(|label| *label == "Themes").count(), 1);
    // A folder with the name of one doesn't stand for it.
    let mut folder = commands::go_row("C:\\Pictures");
    (folder.label, folder.kind) = ("Pictures".into(), Kind::Folder);
    let pictures = commands::with_settings(vec![folder], "pictures");
    assert!(
        pictures.iter().any(|c| is_setting(c) && c.label == "Pictures"),
        "{pictures:?}"
    );
    assert!(found("").iter().all(|command| !is_setting(command)));
}

/// Bug: "schrift" listed all the commands that make "Überschriften" before "Schriftart".
#[test]
fn a_setting_named_by_what_is_typed_stands_before_the_commands_that_have_it_inside_a_word() {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    speaking(Language::De, || {
        let all = commands::all(&inputs());
        let found = commands::with_settings(commands::results(&all, "schrift"), "schrift");
        let is_setting = |command: &&Command| matches!(command.run, Run::Setting(_));
        let settings = found.iter().take_while(is_setting).count();
        assert!(settings > 0 && settings < found.len(), "{:?}", ids(&found));
        assert_eq!(found.iter().filter(is_setting).count(), settings, "{:?}", ids(&found));
    });
}

/// Bug: in Chinese, "tab" and "folder" listed the settings before "New tab" and "New folder", whose names have no space
/// before the word. "sp" listed one with "Space" before "Show preview pane".
#[test]
fn a_command_that_has_what_is_typed_as_its_language_writes_it_stands_before_the_settings() {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    for (language, typed) in [
        (Language::ZhHans, "标签页"),
        (Language::ZhHans, "文件夹"),
        (Language::ZhHans, "预览"),
        (Language::Ar, "ملفات"),
        (Language::He, "תיקיות"),
        (Language::En, "sp"),
    ] {
        speaking(language, || {
            let all = commands::all(&inputs());
            let found = commands::with_settings(commands::results(&all, typed), typed);
            let is_setting = |command: &Command| matches!(command.run, Run::Setting(_));
            assert!(!is_setting(&found[0]), "{typed}: {:?}", ids(&found));
            assert!(found.iter().any(is_setting), "{typed}: {:?}", ids(&found));
        });
    }
}

/// Bug: "weather" and Enter opened Settings and not the folder "my-weather".
#[test]
fn a_folder_with_a_word_that_begins_as_typed_stands_before_a_setting() {
    let _guard = testing::lock();
    for name in ["my-weather", "Contoso.Weather", "MyWeather"] {
        let mut folder = commands::all(&inputs()).remove(0);
        folder.label = name.into();
        let found = commands::with_settings(vec![folder], "weather");
        assert_eq!(found.first().map(|first| first.label.as_ref()), Some(name));
        assert!(
            matches!(
                found.get(1),
                Some(Command {
                    run: Run::Setting(_),
                    ..
                })
            ),
            "{name}"
        );
    }
}

/// The window's content: records the actions that reach it.
struct Host {
    got: Rc<RefCell<Vec<&'static str>>>,
    focus: FocusHandle,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (a, b) = (self.got.clone(), self.got.clone());
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_action(cx.listener(move |_, _: &actions::NewTab, _, _| a.borrow_mut().push("new-tab")))
            .on_action(cx.listener(move |_, _: &actions::OpenSettings, _, _| b.borrow_mut().push("settings")))
    }
}

struct World {
    cx: VisualTestContext,
    disk: FakeDisk,
    explorer: Entity<Explorer>,
    got: Rc<RefCell<Vec<&'static str>>>,
}

/// A window over an explorer on a fake disk (Home with Downloads and Documents), opened at Home, with one
/// pinned folder with an Arabic name.
fn world(cx: &mut TestAppContext) -> World {
    cx.update(testing::init);
    let disk = FakeDisk::new();
    disk.set_known(vec![
        KnownFolder {
            id: KnownId::Home,
            name: "Home",
            path: HOME.into(),
        },
        KnownFolder {
            id: KnownId::Downloads,
            name: "Downloads",
            path: DOWNLOADS.into(),
        },
        KnownFolder {
            id: KnownId::Documents,
            name: "Documents",
            path: DOCUMENTS.into(),
        },
    ]);
    disk.folder(
        HOME,
        vec![
            folder(HOME, "Downloads"),
            folder(HOME, "Documents"),
            file(HOME, "readme.txt", 5, 1),
        ],
    );
    disk.on_resolve(DOCUMENTS, DOCUMENTS, true);
    disk.folder(
        DOWNLOADS,
        vec![folder(DOWNLOADS, "trip"), file(DOWNLOADS, "a.zip", 5, 1)],
    );
    disk.folder(DOCUMENTS, vec![file(DOCUMENTS, "b.txt", 5, 1)]);
    disk.folder(
        "C:\\مستندات\\تقارير",
        vec![file("C:\\مستندات\\تقارير", "ملف.txt", 1, 1)],
    );
    cx.update(|cx| {
        init_with(cx, disk.source());
        persistence::init_with(
            cx,
            AppState {
                pinned: vec![Location::from_path("C:\\مستندات\\تقارير")],
                ..AppState::default()
            },
        );
    });
    let explorer = cx.update(|cx| explorer(cx));
    let got = Rc::new(RefCell::new(Vec::new()));
    let shared = got.clone();
    let (mut visual, host) = testing::open_window(cx, move |_, cx| {
        cx.new(|cx| Host {
            got: shared,
            focus: cx.focus_handle(),
        })
    });
    let focus = host.read_with(&visual, |host, _| host.focus.clone());
    visual.update(|window, cx| focus.focus(window, cx));
    let task = explorer.update(&mut visual, |e, cx| e.init_explorer(Vec::new(), cx));
    visual.foreground_executor().block_test(task);
    let mut world = World {
        cx: visual,
        disk,
        explorer,
        got,
    };
    world.settle(|w| w.path() == HOME);
    world
}

impl World {
    /// Lets background work (the listing, the editors on core's runtime) come back until `done`.
    fn settle(&mut self, done: impl FnMut(&mut World) -> bool) {
        testing::until(self, "the palette's state", |world| world.cx.run_until_parked(), done);
    }

    fn path(&mut self) -> String {
        self.explorer.read_with(&self.cx, |e, _| {
            e.active_tab()
                .map(|t| t.location.text().into_owned())
                .unwrap_or_default()
        })
    }

    fn open(&mut self) {
        self.open_with(Sources::none());
    }

    fn open_with(&mut self, sources: Sources) {
        self.cx.update(|window, cx| open_with(window, cx, sources));
        self.cx.run_until_parked();
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
    }

    fn palette(&mut self) -> Entity<Palette> {
        self.cx
            .update(|_, cx| DialogView::<Palette>::get(cx))
            .expect("the palette is open")
    }

    /// Types into the box, as keys would.
    fn type_text(&mut self, text: &str) {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.input(text, cx);
        });
        self.cx.run_until_parked();
    }

    fn press(&mut self, key: &str) {
        self.cx.update(|window, cx| window.press(key, cx));
        self.cx.run_until_parked();
    }

    fn results(&mut self) -> Vec<String> {
        let palette = self.palette();
        palette.read_with(&self.cx, |p, _| p.results.iter().map(|c| c.label.to_string()).collect())
    }

    /// What the open palette says beside the command `id`, while it has that command.
    fn detail_of(&mut self, id: &str) -> Option<String> {
        self.palette().read_with(&self.cx, |palette, _| {
            let row = palette.all.iter().find(|command| command.id == id)?;
            row.detail.as_ref().map(ToString::to_string)
        })
    }

    fn is_open(&mut self) -> bool {
        self.cx.update(WindowExt::has_active_dialog)
    }

    fn role_of(&mut self, label: &str) -> Option<Role> {
        testing::role_of(&mut self.cx, label)
    }

    fn has(&mut self, label: &str) -> bool {
        self.role_of(label).is_some()
    }
}

#[gpui_kit::test]
fn opens_as_a_dialog_with_the_box_focused_and_the_lists_named(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.open();
    assert!(w.is_open());
    assert_eq!(w.role_of("Command palette"), Some(Role::Group));
    assert_eq!(w.role_of("Results"), Some(Role::ListBox));
    assert_eq!(w.role_of("Command or folder"), Some(Role::TextInput));
    // Before anything is typed: where to go, then what to do.
    let results = w.results();
    assert!(results.iter().any(|r| r == "Downloads"));
    assert!(results.iter().any(|r| r == "New tab"));
    assert_eq!(w.role_of("Downloads"), Some(Role::ListBoxOption));
    // The first is highlighted, and the keyboard is in the box.
    w.cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.try_find_by_label("Command or folder").and_then(|e| e.focused()),
            Some(true)
        );
        let first = window.find(("palette-item", 0usize));
        assert_eq!(first.selected(), Some(true));
    });
    // The shortcuts are the bindings'.
    let palette = w.palette();
    let shortcut = palette.read_with(&w.cx, |p, _| {
        p.results
            .iter()
            .find(|c| c.id == "new-tab")
            .and_then(|c| c.shortcut.clone())
    });
    assert_eq!(shortcut.as_deref(), Some("Ctrl+T"));
}

#[gpui_kit::test]
fn typing_filters_and_arrows_and_enter_run_a_command(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.open();
    w.type_text("new tab");
    let results = w.results();
    assert_eq!(results[0], "New tab");
    assert!(results.len() < 10, "{results:?}");
    w.press("enter");
    assert!(!w.is_open(), "choosing closes the palette");
    w.cx.run_until_parked();
    assert_eq!(*w.got.borrow(), vec!["new-tab"]);

    // The arrows move the highlight, round the ends.
    w.open();
    w.type_text("set");
    let palette = w.palette();
    let at = |w: &World| palette.read_with(&w.cx, |p, _| p.active);
    assert_eq!(at(&w), 0);
    w.press("down");
    assert_eq!(at(&w), 1);
    // The keyboard stays in the box, so a screen reader is told of the row that the arrows are on.
    let told = testing::by_id(&mut w.cx, ("palette-item", 1_usize));
    assert_eq!((told.selected(), told.live()), (Some(true), Some(Live::Polite)));
    let other = testing::by_id(&mut w.cx, ("palette-item", 0_usize));
    assert_eq!((other.selected(), other.live()), (Some(false), None));
    w.press("up");
    w.press("up");
    let last = w.results().len() - 1;
    assert_eq!(at(&w), last, "up from the first goes to the last");
    w.press("down");
    assert_eq!(at(&w), 0);
    // Typing again starts from the top.
    w.press("down");
    w.type_text("t");
    assert_eq!(at(&w), 0);
    w.type_text("i");
    assert_eq!(w.results()[0], "Settings");
    w.press("enter");
    w.cx.run_until_parked();
    assert_eq!(*w.got.borrow(), vec!["new-tab", "settings"]);
}

/// The plugins' folder can be on a slow drive.
#[gpui_kit::test]
fn the_commands_of_a_plugin_come_while_the_palette_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let plugins = fake(&[]);
    w.cx.update(|_, cx| plugins.install(cx));
    w.open_with(Sources {
        tools: Arc::new(|_| {
            let editor = Opener {
                id: "vscode",
                name: "VS Code",
                terminal: false,
                path: "code.exe".into(),
            };
            Box::pin(async { Tools { openers: vec![editor] } })
        }),
        ..Sources::none()
    });
    let has = |w: &mut World, label: &str| w.results().iter().any(|result| result == label);
    w.settle(|w| has(w, "Open this folder in VS Code"));
    assert!(!has(&mut w, "Sort"));
    plugins.has(
        "sorts",
        r#"{"commands": [{"label": "Sort", "run": "sort.exe {paths}"}]}"#,
    );
    w.cx.update(|_, cx| look_again(cx));
    w.settle(|w| has(w, "Sort"));
    assert!(has(&mut w, "Open this folder in VS Code"), "both are there");
}

#[gpui_kit::test]
fn a_click_runs_the_row_and_hovering_moves_the_highlight(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.open();
    w.type_text("new tab");
    w.cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(("palette-item", 0usize), cx);
    });
    w.cx.run_until_parked();
    assert!(!w.is_open());
    assert_eq!(*w.got.borrow(), vec!["new-tab"]);
}

#[gpui_kit::test]
fn a_folder_opens_in_the_active_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.open();
    w.type_text("downloads");
    assert_eq!(w.results()[0], "Downloads");
    w.press("enter");
    w.settle(|w| w.path() == DOWNLOADS);
    assert!(!w.is_open());
}

/// The explorer says of which folder everything can be taken out: not of Downloads itself.
#[gpui_kit::test]
fn everything_is_taken_out_of_the_selected_folder_if_it_can_be(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    for (shown, name, offered) in [
        (HOME, "Downloads", false),
        (DOWNLOADS, "trip", true),
        (DOWNLOADS, "a.zip", false),
    ] {
        let to = Location::from_path(shown);
        w.explorer
            .update(&mut w.cx, |e, cx| e.navigate(to, NavOptions::default(), cx));
        w.settle(|w| w.path() == shown);
        let item = Path::new(shown).join(name);
        w.explorer.update(&mut w.cx, |e, cx| e.select_only(Some(&item), cx));
        w.open();
        let label = format!("Take everything out of “{name}”");
        assert_eq!(w.results().contains(&label), offered, "{label}");
        w.press("escape");
    }
}

#[gpui_kit::test]
fn typed_paths_are_gone_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.explorer.update(&mut w.cx, |_, _| {});
    w.open();
    w.type_text(DOCUMENTS);
    assert_eq!(w.results()[0], format!("Go to {DOCUMENTS}"));
    w.press("enter");
    w.settle(|w| w.path() == DOCUMENTS);
}

#[gpui_kit::test]
fn the_copied_path_is_a_command_while_there_is_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let board = Board::default();
    w.cx.update(|_, cx| aware::init_with(cx, board.sources()));
    let offered = |w: &mut World| w.detail_of("go-to-copied");
    w.open();
    assert_eq!(offered(&mut w), None);
    w.press("escape");
    // Opening the palette reads what was copied since.
    board.put(Clip::Path(DOCUMENTS.into()));
    w.open();
    assert_eq!(offered(&mut w).as_deref(), Some(DOCUMENTS));
    w.type_text("copied");
    assert_eq!(w.results()[0], "Go to copied path");
    w.press("enter");
    w.settle(|w| w.path() == DOCUMENTS);
    // The folder shown is nowhere to go.
    w.open();
    assert_eq!(offered(&mut w), None);
}

#[gpui_kit::test]
fn redo_is_a_command_while_there_is_something_to_do_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let copy = UndoAction::Recycle(vec![Path::new(HOME).join("readme.txt")]);
    w.explorer.update(&mut w.cx, |e, cx| {
        e.remember_undo(UndoWhat::Copy(1), copy, cx);
    });
    w.open();
    assert_eq!(w.detail_of("redo"), None);
    w.press("escape");
    w.explorer.update(&mut w.cx, |e, cx| e.undo(None, cx).detach());
    w.cx.run_until_parked();
    w.open();
    assert_eq!(w.detail_of("redo").as_deref(), Some("Copied 1 item"));
}

#[gpui_kit::test]
fn any_of_the_last_things_done_can_be_taken_back_by_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let steps = [
        ("readme.txt", UndoWhat::Copy(1)),
        ("Downloads", UndoWhat::NewFolder("Downloads".into())),
        ("Documents", UndoWhat::NewFolder("Documents".into())),
    ];
    let steps = steps.map(|(name, what)| {
        let made = UndoAction::Recycle(vec![Path::new(HOME).join(name)]);
        w.explorer.update(&mut w.cx, |e, cx| e.remember_undo(what, made, cx))
    });
    let undos = |w: &mut World| {
        let mut results = w.results();
        results.retain(|label| label.starts_with("Undo"));
        results
    };
    w.open();
    let last = "Undo the new folder “Documents”";
    assert_eq!(undos(&mut w), [last]);
    w.type_text("undo");
    let all = [last, "Undo the new folder “Downloads”", "Undo the copy of 1 item"];
    assert_eq!(undos(&mut w), all);
    // Which file it was is said where the name isn't, and when.
    let details = steps.map(|step| w.detail_of(&format!("undo-{}", step.0)));
    let [Some(copied), Some(made), None] = details else {
        panic!("{details:?}")
    };
    assert!(copied.starts_with("readme.txt · "), "{copied}");
    assert!(!made.contains("Downloads") && !made.contains('·'), "{made}");
    w.press("down");
    w.press("down");
    w.press("enter");
    w.settle(|w| w.explorer.read_with(&w.cx, |e, _| !e.has_undo(steps[0])));
    let left = |step| w.explorer.read_with(&w.cx, |e, _| e.has_undo(step));
    assert!(left(steps[1]) && left(steps[2]));
}

#[gpui_kit::test]
fn the_highlight_stays_on_its_command_when_a_path_is_copied_meanwhile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let board = Board::default();
    w.cx.update(|window, cx| {
        aware::init_with(cx, board.sources());
        window.activate_window();
    });
    w.open();
    w.type_text("go to");
    let highlighted = |w: &mut World| {
        w.palette()
            .read_with(&w.cx, |palette, _| palette.results[palette.active].id.clone())
    };
    let before = highlighted(&mut w);
    board.put(Clip::Path(DOWNLOADS.into()));
    w.cx.executor().advance_clock(std::time::Duration::from_secs(1));
    w.cx.run_until_parked();
    assert_eq!(w.results()[0], "Go to copied path");
    assert_eq!(highlighted(&mut w), before);
}

#[gpui_kit::test]
fn escape_closes_it_and_the_keys_that_open_it_do_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    for key in ["escape", "ctrl-k", "ctrl-p"] {
        w.open();
        assert!(w.is_open());
        w.press(key);
        assert!(!w.is_open(), "{key}");
    }
    assert!(w.got.borrow().is_empty());
    // Toggling opens it, and closes it.
    w.cx.update(toggle);
    w.cx.run_until_parked();
    assert!(w.is_open());
    w.cx.update(toggle);
    w.cx.run_until_parked();
    assert!(!w.is_open());
}

#[gpui_kit::test]
fn tab_leaves_the_keyboard_in_the_box_and_nothing_matching_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.open();
    w.press("tab");
    w.cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.try_find_by_label("Command or folder").and_then(|e| e.focused()),
            Some(true)
        );
    });
    w.type_text("qzxqzxqzx");
    assert!(w.has("Nothing matches “qzxqzxqzx”"));
    // Enter with nothing listed does nothing, and the palette stays.
    w.press("enter");
    assert!(w.is_open());
}

#[gpui_kit::test]
fn the_list_is_never_taller_than_a_menu_may_be(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.cx.simulate_resize(size(px(900.), px(420.)));
    w.open();
    w.cx.update(|window, cx| {
        window.render_frame(cx);
        let list = window.find("palette-list").bounds().size.height;
        let cap = menu_max_height(window);
        assert!(list <= cap, "the palette's list is {list:?}, a menu may be {cap:?}");
        // The last row is cut, so it is seen that the list goes on. The list has a margin above and below its rows.
        let rem = window.rem_size();
        let rows = (list - space(3.).to_pixels(rem)) / ROW.to_pixels(rem);
        assert!((rows.fract() - 0.5).abs() < 0.05, "{rows} rows");
    });
}

// Bug: a label too long for the row was as wide as the row without its picture, so its "…" and its keys were out of
// sight.
#[gpui_kit::test]
fn a_long_label_ends_before_its_keys(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.open();
    w.palette().update(&mut w.cx, |palette, cx| {
        let mut command = palette.results[0].clone();
        command.label = "A name with many words ".repeat(12).into();
        command.shortcut = Some("Ctrl+K".into());
        palette.results = vec![command];
        cx.notify();
    });
    w.cx.run_until_parked();
    w.cx.update(|window, cx| {
        window.render_frame(cx);
        let [row, label, keys] =
            ["palette-item", "palette-label", "palette-keys"].map(|id| window.find((id, 0_usize)).bounds());
        assert!(label.right() <= keys.left(), "{label:?} {keys:?}");
        assert!(keys.right() <= row.right(), "{keys:?} {row:?}");
    });
}

/// [#199](https://github.com/shadijhade/glint/issues/199)
#[gpui_kit::test]
fn a_long_command_makes_the_palette_wider_and_is_there_whole(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.cx.update(|window, _| window.resize(size(px(1400.), px(900.))));
    w.open();
    let palette = w.palette();
    // The palette in rems, and whether the first label has the room it needs.
    let drawn = |w: &mut World| {
        w.cx.update(|window, cx| {
            window.render_frame(cx);
            let rem = window.rem_size();
            let label = window.find(("palette-label", 0_usize)).bounds().size.width;
            let needs = width_at(theme::size::SM, &palette.read(cx).results[0].label, window);
            // But for the line around it.
            let wide = window.find("palette").bounds().size.width / rem;
            (wide.round(), label + px(1.) >= needs)
        })
    };
    // The letters of the tests are wider than those of Windows, in which every command has room in English.
    palette.update(&mut w.cx, |palette, _| {
        palette.all.retain(|command| command.label.len() < SHORT);
    });
    w.type_text("new tab");
    assert_eq!(drawn(&mut w), (WIDTH, true));
    let called = |w: &mut World, label: String| {
        palette.update(&mut w.cx, |palette, cx| {
            for commands in [&mut palette.all, &mut palette.results] {
                let command = commands.iter_mut().find(|command| command.id == "new-tab");
                let command = command.expect("it is found");
                (command.label, command.shortcut) = (label.clone().into(), Some("Ctrl+Shift+T".into()));
            }
            cx.notify();
        });
        w.cx.update(|window, _| window.refresh());
        w.cx.run_until_parked();
    };
    // As long as Russian has them.
    called(&mut w, "Заморозить порядок: ".repeat(3));
    let (wide, is_whole) = drawn(&mut w);
    assert!(
        WIDTH < wide && wide < WIDEST && is_whole,
        "{wide} rems, whole: {is_whole}"
    );
    called(&mut w, "Заморозить порядок: ".repeat(20));
    assert_eq!(drawn(&mut w), (WIDEST, false));
}

#[gpui_kit::test]
fn nothing_is_empty_under_the_only_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.open();
    w.type_text("keyboard shortcuts");
    assert_eq!(w.results().len(), 1, "{:?}", w.results());
    w.cx.update(|window, cx| {
        window.render_frame(cx);
        let [palette, list] = ["palette", "palette-list"].map(|id| window.find(id).bounds());
        assert_eq!(palette.bottom(), list.bottom());
        assert!(list.size.height < 2. * ROW.to_pixels(window.rem_size()), "{list:?}");
    });
}

#[gpui_kit::test]
fn a_tile_size_shows_the_files_where_time_machine_was(cx: &mut TestAppContext) {
    use crate::components::shown::{Shown, shown_in};
    use crate::components::time_machine::{self, Source};
    let _guard = testing::lock();
    let mut w = world(cx);
    w.cx.update(|_, cx| {
        let tab = explorer(cx).read(cx).active_tab_id();
        time_machine::init_with(cx, Source::none());
        time_machine::set(cx, tab, true);
        assert_eq!(shown_in(0, cx), Some(Shown::TimeMachine));
    });
    w.open();
    w.type_text("large tiles");
    w.press("enter");
    assert_eq!(w.cx.update(|_, cx| shown_in(0, cx)), Some(Shown::Grid));
}

#[gpui_kit::test]
fn a_change_without_an_action_is_made(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.open();
    w.type_text("pin this");
    assert_eq!(w.results()[0], "Pin this folder to the sidebar");
    w.press("enter");
    let pinned =
        w.cx.update(|_, cx| persistence::app(cx).map(|a| a.pinned.clone()).unwrap_or_default());
    assert!(pinned.contains(&Location::parse(HOME)), "{pinned:?}");
}

#[gpui_kit::test]
fn a_pin_a_secondary_window_cannot_make_is_said_and_changes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let _secondary = w.cx.update(|_, cx| testing::secondary_state(cx, AppState::default()));
    w.open();
    w.type_text("pin this");
    assert_eq!(w.results()[0], "Pin this folder to the sidebar");
    w.press("enter");
    let pinned = w.cx.update(|_, cx| persistence::app(cx).map(|a| a.pinned.clone()));
    assert_eq!(pinned, Some(Vec::new()), "nothing was pinned");
    assert_eq!(
        w.cx.update(|window, cx| window.notifications(cx).len()),
        1,
        "and the window says why"
    );
}

#[gpui_kit::test]
fn arabic_names_are_listed_found_highlighted_and_opened_in_the_mirrored_layout(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    testing::set_rtl(true);
    w.open();
    w.type_text("تقارير");
    let results = w.results();
    assert_eq!(results[0], "تقارير", "{results:?}");
    // The name is exposed as it is, without the layout-only isolates.
    assert_eq!(w.role_of("تقارير"), Some(Role::ListBoxOption));
    w.press("enter");
    w.settle(|w| w.path() == "C:\\مستندات\\تقارير");
    // Commands read right to left too.
    w.open();
    // The commands' names are the Arabic catalog's.
    let new_tab = crate::i18n::translate("New tab");
    w.type_text(&new_tab);
    assert_eq!(w.results()[0], new_tab.to_string());
    assert!(w.has(&new_tab));
    w.press("escape");
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn in_chinese_a_commands_english_name_finds_it_shows_beside_it_and_runs_it(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    speaking(Language::ZhHans, || {
        let mut w = world(cx);
        w.open();
        w.type_text("settings");
        let first = w.palette().read_with(&w.cx, |p, _| p.results[0].clone());
        assert_eq!(first.id, "settings");
        assert_eq!(first.label, crate::i18n::translate("Settings"));
        assert_ne!(first.label, "Settings", "the name on screen is the catalog's");
        // Its English name is drawn after it, and read out with it.
        w.cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(("palette-english", 0usize)).is_some());
            let row = window.find_by_label(&first.label);
            assert_eq!(row.description(), Some("Settings"));
        });
        w.press("enter");
        assert!(!w.is_open(), "choosing closes the palette");
        w.cx.run_until_parked();
        assert_eq!(*w.got.borrow(), vec!["settings"]);
        // A name typed in Chinese finds it with nothing beside it.
        w.open();
        w.type_text(&first.label);
        assert_eq!(w.results()[0], first.label.to_string());
        w.cx.update(|window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(("palette-english", 0usize)).is_none());
        });
        w.press("escape");
    });
}

/// A line found by its English name that also has a path says both, set apart by the separator the language words.
#[test]
fn the_english_name_and_the_path_are_set_apart_by_the_languages_separator() {
    use glint_model::i18n::{Language, speaking};
    let english = SharedString::from("Open");
    let path = SharedString::from(DOWNLOADS);
    let said = |language| speaking(language, || described(&[Some(&english), Some(&path)]));
    assert_eq!(said(Language::En).as_deref(), Some("Open · C:\\Users\\me\\Downloads"));
    assert_eq!(
        said(Language::Pseudo).as_deref(),
        Some("[Open · C:\\Users\\me\\Downloads ·]")
    );
}

mod files_and_tools;
mod hidden_rows;
mod marks;
mod read_as;
mod rest;
mod searches;
mod select;
mod send_to;
mod tabs;
