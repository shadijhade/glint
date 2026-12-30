//! Tests of the plugins' commands in the menus: which files a command is for, when a plugin's are a menu of their own,
//! and what choosing one asks of the window.

use super::tests::{ALPHA, DOCS, Ui, at, ctx, disk, english, labels, open, submenu, text, with_attrs};
use super::*;
use crate::explorer::fake::folder;
use crate::plugins::fake::{Asked, Fake, fake};
use crate::plugins::look_again;
use crate::testing;
use glint_core::plugins::{Signs, signs};
use glint_model::custom::{CustomCommand, Target};
use glint_model::entries::attr;
use glint_model::location::Place;
use glint_model::plugins::Plugin;
use gpui_kit::TestAppContext;
use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn plugin(id: &str, manifest: &str) -> Plugin {
    Plugin::read(id, manifest).unwrap_or_else(|fault| panic!("{id}: {fault:?}"))
}

/// A plugin with a command for some pictures, one for everything and one for empty space, and a plugin with one command
/// for text files.
const PLUGINS: [(&str, &str); 2] = [
    (
        "picture-tools",
        r#"{"name": "Picture tools", "commands": [
            {"label": "Halve", "run": "halve.exe {paths}", "types": ["png", "jpg"], "icon": "wrench"},
            {"label": "Sort", "run": "sort.exe {paths}"},
            {"label": "Album here", "run": "album.exe {folder}", "scope": "folders"}
        ]}"#,
    ),
    (
        "words",
        r#"{"name": "Words", "commands": [{"label": "Count words", "run": "count.exe {path}", "types": ["txt"]}]}"#,
    ),
];

fn plugins() -> Vec<Plugin> {
    PLUGINS.map(|(id, manifest)| plugin(id, manifest)).into()
}

fn data() -> MenuData {
    MenuData {
        custom: vec![CustomCommand {
            id: "mine".into(),
            label: "Mine".into(),
            program: "tool.exe".into(),
            ..CustomCommand::default()
        }],
        plugins: plugins().into(),
        ..MenuData::default()
    }
}

fn item_ctx() -> ItemCtx {
    ItemCtx { data: data(), ..ctx() }
}

fn folder_ctx() -> FolderCtx {
    FolderCtx {
        view: Some(FolderView::default()),
        data: data(),
        ..FolderCtx::default()
    }
}

/// The rows from "Mine" to the next line.
fn section(menu: &[Node]) -> Vec<String> {
    let rows = labels(menu).into_iter().skip_while(|row| row != "Mine");
    rows.take_while(|row| row != "-" && !row.starts_with('#')).collect()
}

#[test]
fn a_plugins_icon_is_one_that_settings_offers_or_one_of_lucides() {
    assert_eq!(plugins::icon_named("wrench"), Some(IconName::Wrench));
    // Settings' own names go first: Lucide has another "code".
    assert_eq!(plugins::icon_named("code"), Some(IconName::CodeXml));
    assert_eq!(plugins::icon_named("file-pen"), Some(IconName::FilePen));
    assert_eq!(plugins::icon_named("no-such-icon"), None);
    // Lucide called it so once.
    assert_eq!(plugins::icon_named("trash-2"), Some(IconName::Trash));
}

/// The check of a plugin knows them from `signs.json`, and Glint from the crate that has them.
#[test]
fn each_sign_that_a_plugin_can_name_is_there() {
    // What GPUI Kit has beside Lucide's.
    const KITS: [&str; 12] = [
        "close",
        "dash",
        "github",
        "inspector",
        "resize-corner",
        "sort-ascending",
        "sort-descending",
        "star-fill",
        "window-close",
        "window-maximize",
        "window-minimize",
        "window-restore",
    ];
    let icons = IconName::ALL.iter().filter_map(|icon| {
        icon.path()
            .strip_prefix("icons/")?
            .strip_suffix(".svg")
            .map(str::to_owned)
    });
    let lucides: BTreeSet<String> = icons.filter(|name| !KITS.contains(&name.as_str())).collect();
    let Signs { names, before } = signs();
    let names: BTreeSet<String> = names.into_keys().collect();
    assert_eq!(names, lucides, "run `node scripts/signs.mjs`");
    for (older, name) in before {
        assert!(names.contains(&name) && !names.contains(&older), "{older}: {name}");
    }
}

#[test]
fn a_plugins_arrow_points_the_other_way_where_one_reads_from_the_right() {
    let _guard = english();
    let both = [
        ("arrow-left", IconName::ArrowLeft, IconName::ArrowRight),
        ("chevron-right", IconName::ChevronRight, IconName::ChevronLeft),
        // "arrow-left-circle" is its older name.
        (
            "arrow-left-circle",
            IconName::CircleArrowLeft,
            IconName::CircleArrowRight,
        ),
        ("undo-2", IconName::Undo2, IconName::Undo2),
        // There is no other for this one.
        (
            "square-arrow-right-enter",
            IconName::SquareArrowRightEnter,
            IconName::SquareArrowRightEnter,
        ),
    ];
    for (name, from_left, from_right) in both {
        assert_eq!(plugins::icon_named(name), Some(from_left), "{name}");
        testing::set_rtl(true);
        assert_eq!(plugins::icon_named(name), Some(from_right), "{name}");
        testing::set_rtl(false);
    }
}

#[test]
fn a_plugins_rows_are_in_the_persons_language() {
    let _guard = english();
    let manifest = r#"{"name": "Werkzeuge", "commands": [
            {"label": "Halbieren", "run": "halve.exe {paths}"}, {"label": "Ordnen", "run": "sort.exe {paths}"}
        ], "words": {"en": {"Werkzeuge": "Tools", "Halbieren": "Halve"}}}"#;
    let mut ctx = item_ctx();
    ctx.data.plugins = Arc::new([plugin("tools", manifest)]);
    let menu = item_menu(&[text("a.png")], &ctx);
    assert_eq!(labels(submenu(&menu, "Tools")), ["Halve", "Ordnen"]);
}

/// Whether a command of a plugin is anywhere in `nodes`.
fn has_any(nodes: &[Node]) -> bool {
    nodes.iter().any(|node| match node {
        Node::Item(entry) => matches!(entry.run, Run::Ask(MenuEvent::PluginCommand { .. })),
        Node::Menu { items, .. } => has_any(items),
        _ => false,
    })
}

#[test]
fn a_plugins_one_command_is_a_row_and_several_are_a_menu_after_the_persons_own() {
    let _guard = english();
    let menu = |chosen: &[FileEntry]| item_menu(chosen, &item_ctx());
    let picture = menu(&[text("a.png"), text("B.JPG")]);
    assert_eq!(section(&picture), ["Mine", "Picture tools>"]);
    let icon = picture.iter().find_map(|node| match node {
        Node::Menu { label, icon, .. } if label == "Picture tools" => icon.clone(),
        _ => None,
    });
    assert_eq!(icon, Some(Glyph::Plugin("picture-tools".into())));
    assert_eq!(labels(submenu(&picture, "Picture tools")), ["Halve", "Sort"]);
    assert_eq!(section(&menu(&[text("a.txt")])), ["Mine", "Sort", "Count words"]);
    assert_eq!(
        section(&menu(&[text("a.png"), text("a.txt")])),
        ["Mine", "Sort"],
        "a command has to be for each of the files"
    );
    assert_eq!(
        section(&menu(&[text("a.png"), folder("C:\\x", "b.png")])),
        ["Mine", "Sort"],
        "and a folder has no type"
    );
    let here = folder_menu(&Location::from_path("C:\\x"), true, &folder_ctx());
    assert_eq!(section(&here), ["Mine", "Picture tools>"]);
    assert_eq!(labels(submenu(&here, "Picture tools")), ["Sort", "Album here"]);
}

#[test]
fn a_menu_no_plugin_has_a_command_for_is_the_menu_without_plugins() {
    let _guard = english();
    let mut words = ctx();
    words.data.plugins = plugins().split_off(1).into();
    for chosen in [text("a.png"), folder("C:\\x", "docs")] {
        assert_eq!(
            labels(&item_menu(std::slice::from_ref(&chosen), &words)),
            labels(&item_menu(std::slice::from_ref(&chosen), &ctx())),
            "{:?}",
            chosen.name
        );
    }
    let mut here = folder_ctx();
    here.data = MenuData {
        plugins: words.data.plugins,
        ..MenuData::default()
    };
    let none = FolderCtx {
        data: MenuData::default(),
        ..here.clone()
    };
    let place = Location::from_path("C:\\x");
    assert_eq!(
        labels(&folder_menu(&place, true, &here)),
        labels(&folder_menu(&place, true, &none))
    );
}

#[test]
fn nothing_that_another_program_cannot_reach_has_them() {
    let _guard = english();
    for attrs in [attr::IN_ARCHIVE, attr::CLOSED, attr::RECYCLED] {
        assert!(
            !has_any(&item_menu(&[with_attrs(text("a.txt"), attrs)], &item_ctx())),
            "{attrs:x}"
        );
    }
    for place in [Place::ThisPc, Place::RecycleBin, Place::Recent, Place::Gallery] {
        let menu = folder_menu(&Location::Place(place), true, &folder_ctx());
        assert!(!has_any(&menu), "{place:?}");
    }
    assert!(
        has_any(&item_menu(&[text("a.txt")], &item_ctx())),
        "the check finds one"
    );
}

/// A menu can be of a hundred thousand files.
#[test]
fn every_row_shares_one_list_of_the_items() {
    let _guard = english();
    let menu = item_menu(&[text("a.png"), text("b.png")], &item_ctx());
    let mut lists = Vec::new();
    for node in menu.iter().chain(submenu(&menu, "Picture tools")) {
        if let Node::Item(entry) = node
            && let Run::Ask(MenuEvent::CustomCommand { targets, .. } | MenuEvent::PluginCommand { targets, .. }) =
                &entry.run
        {
            lists.push(targets);
        }
    }
    let [first, others @ ..] = lists.as_slice() else {
        panic!("no commands in {:?}", labels(&menu));
    };
    assert_eq!((first.len(), others.len()), (2, 2));
    assert!(others.iter().all(|list| Arc::ptr_eq(list, first)));
}

#[gpui_kit::test]
fn choosing_a_plugins_command_asks_the_window_to_run_it_on_what_the_menu_is_of(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    let there = fake(&[]);
    ui.visual.update(|_, cx| there.install(cx));
    ui.visual.run_until_parked();
    for (id, manifest) in PLUGINS {
        there.has(id, manifest);
    }
    // The menu that is open while they are read doesn't change under the pointer: the next one has them.
    ui.open_menu(Some(ALPHA), Some(at(200., 10.)), false);
    ui.press("escape");
    ui.select(&[ALPHA, DOCS]);
    ui.open_menu(Some(ALPHA), Some(at(200., 10.)), false);
    ui.click("Sort");
    assert!(!ui.is_open());
    ui.open_background(at(200., 10.));
    ui.click("Picture tools");
    ui.press("down");
    ui.press("enter");
    assert!(!ui.is_open());
    let asked = |label: &str, targets: &[(&str, bool)]| MenuEvent::PluginCommand {
        plugin: "picture-tools".into(),
        label: label.into(),
        title: label.to_owned().into(),
        targets: targets
            .iter()
            .map(|&(path, is_folder)| Target {
                path: path.into(),
                is_folder,
            })
            .collect(),
    };
    assert_eq!(
        ui.events(),
        [
            // The rows' order, folders first.
            asked("Sort", &[(DOCS, true), (ALPHA, false)]),
            asked("Album here", &[("C:\\x", true)]),
        ]
    );
}

/// A plugin for repositories, whose one command is for several items, and one for whatever there is.
const FOR_REPOSITORIES: [(&str, &str); 2] = [
    (
        "git",
        r#"{"name": "Git", "main": "main.js", "commands": [
            {"label": "Commit", "call": "commit", "within": [".git"], "atLeast": 2}
        ]}"#,
    ),
    (
        "sort",
        r#"{"name": "Sort", "commands": [{"label": "Sort", "run": "sort.exe {paths}"}]}"#,
    ),
];

#[test]
fn a_command_for_what_lies_in_a_repository_is_there_only_in_one() {
    let _guard = english();
    let mut ctx = item_ctx();
    ctx.data.plugins = FOR_REPOSITORIES.map(|(id, manifest)| plugin(id, manifest)).into();
    let (one, two) = (vec![text("a.txt")], vec![text("a.txt"), text("b.txt")]);
    assert_eq!(section(&item_menu(&two, &ctx)), ["Mine", "Sort"]);
    ctx.data.around = HashSet::from([".git".to_owned()]);
    assert_eq!(section(&item_menu(&two, &ctx)), ["Mine", "Commit", "Sort"]);
    assert_eq!(
        section(&item_menu(&one, &ctx)),
        ["Mine", "Sort"],
        "it is for two at least"
    );
    let mut here = folder_ctx();
    here.data = ctx.data;
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &here);
    assert_eq!(section(&menu), ["Mine", "Sort"], "and a folder is one");
}

/// Answers what is asked about next: these names lie around the items. Gives the items and the names that were asked about.
fn lies_around(ui: &mut Ui, plugins: &Fake, names: &[&str]) -> (Vec<PathBuf>, Vec<String>) {
    let Some(Asked::Around(paths, asked, sends)) = plugins.next_list() else {
        panic!("nobody asks what lies around them")
    };
    // Once the menu is open nobody waits for it any more.
    sends.try_send(names.iter().map(|&name| name.to_owned()).collect()).ok();
    ui.visual.run_until_parked();
    ui.frame();
    (paths, asked)
}

/// The plugins' rows of the menu that is open.
fn rows_of_plugins(ui: &mut Ui) -> Vec<String> {
    let of_plugins = |node: &Node| matches!(node, Node::Item(entry) if matches!(entry.run, Run::Ask(MenuEvent::PluginCommand { .. })));
    let rows: Vec<Node> = ui.nodes().into_iter().filter(of_plugins).collect();
    labels(&rows)
}

#[gpui_kit::test]
fn a_menu_waits_a_moment_for_what_lies_around_its_items(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    let there = fake(&FOR_REPOSITORIES);
    ui.visual.update(|_, cx| there.install(cx));
    ui.visual.run_until_parked();
    ui.select(&[ALPHA, DOCS]);
    let menus = ui.menus.clone();
    let asks = |ui: &mut Ui, target: Option<&'static str>| {
        ui.visual.update(|window, cx| {
            menus.update(cx, |menus, cx| {
                let (at, target) = (Some(at(200., 10.)), target.map(Path::new));
                if target.is_some() {
                    menus.open_list_menu(0, target, at, false, window, cx);
                } else {
                    menus.open_background_menu(0, at, false, window, cx);
                }
            });
        });
        ui.visual.run_until_parked();
    };

    // It opens at the moment that all is known.
    asks(&mut ui, Some(ALPHA));
    assert!(!ui.is_open());
    let (paths, names) = lies_around(&mut ui, &there, &[".git"]);
    assert_eq!(
        (paths, names),
        (vec![DOCS.into(), ALPHA.into()], vec![".git".to_owned()])
    );
    assert_eq!(rows_of_plugins(&mut ui), ["Commit", "Sort"]);
    ui.press("escape");

    // What lay around the last items isn't around these.
    asks(&mut ui, Some(ALPHA));
    lies_around(&mut ui, &there, &[]);
    assert_eq!(rows_of_plugins(&mut ui), ["Sort"]);
    ui.press("escape");

    // A server that doesn't answer keeps no menu shut, and its rows stay where they are when it does.
    asks(&mut ui, Some(ALPHA));
    ui.visual.executor().advance_clock(LOOK_FIRST);
    ui.visual.run_until_parked();
    assert_eq!(rows_of_plugins(&mut ui), ["Sort"]);
    lies_around(&mut ui, &there, &[".git"]);
    assert_eq!(rows_of_plugins(&mut ui), ["Sort"]);
    ui.press("escape");

    // The folder's own menu, and that of another folder.
    there.has("git", &FOR_REPOSITORIES[0].1.replace(r#", "atLeast": 2"#, ""));
    ui.visual.update(|_, cx| look_again(cx));
    ui.visual.run_until_parked();
    asks(&mut ui, None);
    assert_eq!(lies_around(&mut ui, &there, &[".git"]).0, [PathBuf::from("C:\\x")]);
    assert_eq!(rows_of_plugins(&mut ui), ["Commit", "Sort"]);
    ui.press("escape");
    ui.open_folder(DOCS, at(200., 10.));
    assert!(!ui.is_open());
    assert_eq!(lies_around(&mut ui, &there, &[".git"]).0, [PathBuf::from(DOCS)]);
    assert_eq!(rows_of_plugins(&mut ui), ["Commit", "Sort"]);
    ui.press("escape");

    // Without such a command nothing is looked at, and a folder's menu is there at once.
    there.loses("git");
    ui.visual.update(|_, cx| look_again(cx));
    ui.visual.run_until_parked();
    ui.open_folder(DOCS, at(200., 10.));
    assert!(ui.is_open() && there.next_list().is_none());
}
