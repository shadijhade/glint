//! Tests of the plugins' commands in the menus: which files a command is for, when a plugin's are a menu of their own,
//! and what choosing one asks of the window.

use super::tests::{ALPHA, DOCS, at, ctx, disk, english, labels, open, submenu, text, with_attrs};
use super::*;
use crate::explorer::fake::folder;
use crate::testing;
use glint_model::custom::{CustomCommand, Target};
use glint_model::entries::attr;
use glint_model::location::Place;
use glint_model::plugins::Plugin;
use gpui_kit::TestAppContext;
use std::sync::Arc;

fn plugin(id: &str, manifest: &str) -> Plugin {
    Plugin::read(id, manifest).unwrap_or_else(|fault| panic!("{id}: {fault:?}"))
}

/// A plugin with a command for some pictures, one for everything and one for empty space, and a plugin with one command
/// for text files.
fn plugins() -> Vec<Plugin> {
    let pictures = r#"{"name": "Picture tools", "commands": [
        {"label": "Halve", "run": "halve.exe {paths}", "types": ["png", "jpg"], "icon": "wrench"},
        {"label": "Sort", "run": "sort.exe {paths}"},
        {"label": "Album here", "run": "album.exe {folder}", "scope": "folders"}
    ]}"#;
    let words =
        r#"{"name": "Words", "commands": [{"label": "Count words", "run": "count.exe {path}", "types": ["txt"]}]}"#;
    vec![plugin("picture-tools", pictures), plugin("words", words)]
}

fn data() -> MenuData {
    MenuData {
        custom: vec![CustomCommand {
            id: "mine".into(),
            label: "Mine".into(),
            program: "tool.exe".into(),
            ..CustomCommand::default()
        }],
        plugins: plugins(),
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
    words.data.plugins = plugins().split_off(1);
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
    let menus = ui.menus.clone();
    ui.visual.update(|_, cx| {
        menus.update(cx, |host, _| {
            host.sources.plugins = Arc::new(|| Box::pin(async { Ok(plugins()) }));
        });
    });
    // The menu that was open while they were read doesn't change under the pointer: the next one has them.
    ui.open_menu(Some(ALPHA), Some(at(200., 10.)), false);
    ui.press("escape");
    testing::settle(&mut ui.visual, "the plugins", |cx| {
        !menus.read_with(cx, |host, _| host.data.plugins.is_empty())
    });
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
