//! Tests of the commands a person added to the menus: which menus have which, where their rows are and what choosing
//! one asks of the window.

use super::tests::{ALPHA, DOCS, at, ctx, disk, english, find, in_order, labels, open, text, with_attrs};
use super::*;
use crate::explorer::NoAccess;
use crate::explorer::fake::{file_at, folder, path_with_unit};
use crate::{state, testing};
use glint_model::custom::{CustomCommand, Kinds, Scope, Target};
use glint_model::entries::attr;
use glint_model::location::Place;
use gpui_kit::TestAppContext;
use std::sync::Arc;

/// A command whose label, and id, is `label`.
fn command(label: &str, scope: Scope, kinds: Kinds) -> CustomCommand {
    CustomCommand {
        id: label.into(),
        label: label.into(),
        program: "tool.exe".into(),
        scope,
        kinds,
        ..CustomCommand::default()
    }
}

/// A command for each of the menus and each kind of item, and one that is turned off.
fn commands() -> Vec<CustomCommand> {
    vec![
        command("Everywhere", Scope::Both, Kinds::Any),
        command("On files", Scope::Items, Kinds::Files),
        command("On folders", Scope::Items, Kinds::Folders),
        command("On items", Scope::Items, Kinds::Any),
        command("In the folder", Scope::Folders, Kinds::Files),
        CustomCommand {
            enabled: false,
            ..command("Off", Scope::Both, Kinds::Any)
        },
    ]
}

fn data() -> MenuData {
    MenuData {
        custom: commands(),
        ..MenuData::default()
    }
}

/// The facts of an item menu where the person has [`commands`].
fn item_ctx() -> ItemCtx {
    ItemCtx { data: data(), ..ctx() }
}

/// The same for the menu of a folder that is open in a pane.
fn folder_ctx(view: FolderView) -> FolderCtx {
    FolderCtx {
        view: Some(view),
        data: data(),
        ..FolderCtx::default()
    }
}

/// The commands' rows in a menu, by label, and what each runs on.
fn custom_rows(nodes: &[Node]) -> Vec<(&str, &Arc<[Target]>)> {
    nodes
        .iter()
        .filter_map(|node| match node {
            Node::Item(entry) => match &entry.run {
                Run::Ask(MenuEvent::CustomCommand { id, targets }) => {
                    assert_eq!(entry.label.as_ref(), id, "each row asks for its own command");
                    Some((id.as_str(), targets))
                }
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn names(nodes: &[Node]) -> Vec<&str> {
    custom_rows(nodes).into_iter().map(|(name, _)| name).collect()
}

#[test]
fn each_menu_has_the_commands_for_it_in_the_persons_order() {
    let _guard = english();
    let (file, docs) = (text("a.txt"), folder("C:\\x", "docs"));
    let menu = |chosen: &[FileEntry]| item_menu(chosen, &item_ctx());
    assert_eq!(
        names(&menu(&[file.clone(), text("b.txt")])),
        ["Everywhere", "On files", "On items"]
    );
    assert_eq!(
        names(&menu(std::slice::from_ref(&docs))),
        ["Everywhere", "On folders", "On items"]
    );
    assert_eq!(
        names(&menu(&[file, docs])),
        ["Everywhere", "On items"],
        "one for files alone isn't for a file and a folder"
    );
    // The folder shown, and one that isn't: its place in the sidebar.
    let place = Location::from_path("C:\\x");
    for current in [true, false] {
        let menu = folder_menu(&place, current, &folder_ctx(FolderView::default()));
        assert_eq!(names(&menu), ["Everywhere", "In the folder"], "{current}");
    }
}

#[test]
fn the_commands_follow_the_rows_that_open_the_item_between_lines_of_their_own() {
    let _guard = english();
    let menu = item_menu(&[text("a.txt")], &item_ctx());
    let around = [
        "Quick Look",
        "-",
        "Everywhere",
        "On files",
        "On items",
        "-",
        "Move or copy to>",
    ];
    assert!(
        labels(&menu).windows(around.len()).any(|rows| rows == around),
        "{:?}",
        labels(&menu)
    );
    // A heading is a line itself.
    in_order(
        &labels(&item_menu(&[text("a.jpg")], &item_ctx())),
        &["-", "On items", "# Picture"],
    );
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &folder_ctx(FolderView::default()));
    let around = ["Open in Terminal", "Everywhere", "In the folder", "-", "Search here"];
    assert!(
        labels(&menu).windows(around.len()).any(|rows| rows == around),
        "{:?}",
        labels(&menu)
    );
}

#[test]
fn a_menu_none_of_the_commands_is_for_is_the_menu_without_commands() {
    let _guard = english();
    let mut only_folders = item_ctx();
    only_folders.data.custom = vec![command("On folders", Scope::Items, Kinds::Folders)];
    assert_eq!(
        labels(&item_menu(&[text("a.txt")], &only_folders)),
        labels(&item_menu(&[text("a.txt")], &ctx()))
    );
    let mut only_items = folder_ctx(FolderView::default());
    only_items.data.custom = vec![command("On items", Scope::Items, Kinds::Any)];
    let none = FolderCtx {
        data: MenuData::default(),
        ..only_items.clone()
    };
    let place = Location::from_path("C:\\x");
    assert_eq!(
        labels(&folder_menu(&place, true, &only_items)),
        labels(&folder_menu(&place, true, &none))
    );
}

#[test]
fn every_row_runs_on_all_the_items_by_their_exact_paths_and_shares_one_list_of_them() {
    let _guard = english();
    let odd = path_with_unit("C:\\x\\R&D ", 0xD800, ".txt");
    let menu = item_menu(&[file_at(&odd, 1, 0), folder("C:\\x", "docs")], &item_ctx());
    let rows = custom_rows(&menu);
    let wanted = [
        Target {
            path: odd,
            is_folder: false,
        },
        Target {
            path: DOCS.into(),
            is_folder: true,
        },
    ];
    let [(_, first), others @ ..] = rows.as_slice() else {
        panic!("no rows in {:?}", labels(&menu));
    };
    assert_eq!(***first, wanted);
    // A menu can be of a hundred thousand files.
    assert!(!others.is_empty() && others.iter().all(|(_, targets)| Arc::ptr_eq(targets, first)));

    let odd = path_with_unit("C:\\x\\", 0xDC00, "");
    let menu = folder_menu(&Location::from_path(&odd), false, &folder_ctx(FolderView::default()));
    let wanted = [Target {
        path: odd,
        is_folder: true,
    }];
    assert_eq!(*custom_rows(&menu)[0].1.as_ref(), wanted);
}

#[test]
fn nothing_that_another_program_cannot_reach_has_them() {
    let _guard = english();
    for attrs in [attr::IN_ARCHIVE, attr::CLOSED, attr::RECYCLED] {
        let menu = item_menu(&[with_attrs(text("a.txt"), attrs), text("b.txt")], &item_ctx());
        assert_eq!(names(&menu), Vec::<&str>::new(), "{attrs:x}");
    }
    let shut = FolderView {
        no_access: Some(NoAccess::default()),
        ..FolderView::default()
    };
    let in_archive = FolderView {
        archive: Some(tests::an_archive()),
        ..FolderView::default()
    };
    let folder = Location::from_path("C:\\x");
    for (place, view) in [
        (folder.clone(), shut),
        (folder, in_archive),
        (Location::Place(Place::ThisPc), FolderView::default()),
        (Location::Place(Place::RecycleBin), FolderView::default()),
        (Location::Place(Place::Recent), FolderView::default()),
        (Location::Place(Place::Gallery), FolderView::default()),
    ] {
        let menu = folder_menu(&place, true, &folder_ctx(view));
        assert_eq!(names(&menu), Vec::<&str>::new(), "{place:?}");
    }
}

#[test]
fn a_command_draws_the_icon_it_names_and_the_first_when_that_is_unknown() {
    let drawn = |icon: Option<&str>| {
        let command = CustomCommand {
            icon: icon.map(Into::into),
            ..CustomCommand::default()
        };
        custom::icon_of(&command).icon
    };
    assert_eq!(drawn(Some("wrench")), IconName::Wrench);
    for unknown in [None, Some(""), Some("Wrench"), Some("from a later version")] {
        assert_eq!(drawn(unknown), IconName::SquareTerminal, "{unknown:?}");
    }
    let mut keys: Vec<_> = custom::ICONS.iter().map(|icon| icon.key).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), custom::ICONS.len(), "each icon has a key of its own");
}

#[gpui_kit::test]
fn choosing_a_command_asks_the_window_to_run_it_on_what_the_menu_is_of(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.custom_commands = commands()));
    ui.select(&[ALPHA, DOCS]);
    ui.open_menu(Some(ALPHA), Some(at(200., 10.)), false);
    ui.click("On items");
    assert!(!ui.is_open());
    ui.open_background(at(200., 10.));
    ui.click("In the folder");
    let target = |path: &str, is_folder| Target {
        path: path.into(),
        is_folder,
    };
    assert_eq!(
        ui.events(),
        [
            // The rows' order, folders first.
            MenuEvent::CustomCommand {
                id: "On items".into(),
                targets: Arc::new([target(DOCS, true), target(ALPHA, false)]),
            },
            MenuEvent::CustomCommand {
                id: "In the folder".into(),
                targets: Arc::new([target("C:\\x", true)]),
            },
        ]
    );
    // Turned off in Settings, it is gone from the next menu.
    ui.visual.update(|_, cx| {
        state::update(cx, |settings| {
            for command in &mut settings.custom_commands {
                command.enabled = false;
            }
        });
    });
    ui.open_background(at(200., 10.));
    assert!(find(&ui.nodes(), "In the folder").is_none());
}
