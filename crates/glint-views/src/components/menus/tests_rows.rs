//! Tests of the menus' rows as Settings want them: hidden ones, another order, and what is left of the lines and headings.
//! That each menu comes in the order that Settings show is asked of every menu a test makes (`Made::stands_as_usual`).

use super::event::MenuEvent;
use super::folder::{self, folder_menu};
use super::item::{self, item_menu};
use super::spec::{Node, Run};
use super::tests::{an_archive, ctx, english, find, has_submenu, labels, submenu, text, with_attrs};
use super::{FolderCtx, FolderView, ItemCtx, MenuData};
use crate::explorer::fake::{file, folder};
use glint_model::entries::{FileEntry, attr};
use glint_model::location::Location;
use glint_model::menu_rows::{MenuRow, MenuRows, RowMenu, Slot};

/// A choice that hides `codes` in `menu`.
fn hiding(menu: RowMenu, codes: &[&str]) -> MenuData {
    let mut rows = MenuRows::default();
    for code in codes {
        rows.of_mut(menu).set_hidden(code, true);
    }
    MenuData {
        rows,
        ..MenuData::default()
    }
}

fn item_ctx(data: MenuData) -> ItemCtx {
    ItemCtx { data, ..ctx() }
}

fn folder_ctx(data: MenuData) -> FolderCtx {
    FolderCtx {
        view: Some(FolderView::default()),
        data,
        ..FolderCtx::default()
    }
}

/// The names of all that `menu` can hide.
fn all_of(menu: RowMenu) -> Vec<&'static str> {
    let rows = menu.usual().iter().filter_map(|slot| match slot {
        Slot::Row(row, _) => Some(row.code()),
        _ => None,
    });
    rows.collect()
}

/// Asserts that no line of `menu` stands at an end or beside another, and that a row is under each heading.
fn has_no_stray_lines(menu: &[Node], what: &str) {
    let is_line = |node: Option<&Node>| matches!(node, None | Some(Node::Separator | Node::Heading(_)));
    for (at, node) in menu.iter().enumerate() {
        let before = at.checked_sub(1).and_then(|at| menu.get(at));
        let stray = match node {
            Node::Separator => is_line(before) || is_line(menu.get(at + 1)),
            Node::Heading(_) => is_line(menu.get(at + 1)),
            Node::Menu { items, .. } => {
                has_no_stray_lines(items, what);
                false
            }
            _ => false,
        };
        assert!(!stray, "{what}: {:?}", labels(menu));
    }
}

fn picture() -> FileEntry {
    file("C:\\x", "photo.png", 100, 0)
}

#[test]
fn a_hidden_row_is_gone_from_its_menu_and_from_no_other() {
    let _guard = english();
    let data = hiding(RowMenu::Files, &["compress", "marks", "buttons"]);
    let menu = item_menu(&[text("a.txt")], &item_ctx(data.clone()));
    assert!(!has_submenu(&menu, "Compress to") && !has_submenu(&menu, "Marks"));
    assert!(!matches!(menu[0], Node::Strip(_)), "{:?}", labels(&menu));
    assert!(has_submenu(&menu, "More") && find(&menu, "Open").is_some());
    let docs = item_menu(&[folder("C:\\x", "docs")], &item_ctx(data));
    assert!(has_submenu(&docs, "Compress to") && has_submenu(&docs, "Marks"));
}

#[test]
fn a_file_among_folders_has_the_menu_of_files() {
    let _guard = english();
    let both = [folder("C:\\x", "docs"), text("a.txt")];
    let menu = item_menu(&both, &item_ctx(hiding(RowMenu::Files, &["sendTo"])));
    assert!(!has_submenu(&menu, "Move or copy to"));
    let menu = item_menu(&both, &item_ctx(hiding(RowMenu::Folders, &["sendTo"])));
    assert!(has_submenu(&menu, "Move or copy to"));
}

#[test]
fn whatever_is_hidden_no_line_or_heading_stands_alone() {
    let _guard = english();
    for hidden in all_of(RowMenu::Files) {
        let data = hiding(RowMenu::Files, &[hidden]);
        has_no_stray_lines(&item_menu(&[picture()], &item_ctx(data)), hidden);
    }
    for hidden in all_of(RowMenu::Space) {
        let ctx = folder_ctx(hiding(RowMenu::Space, &[hidden]));
        has_no_stray_lines(&folder_menu(&Location::from_path("C:\\x"), true, &ctx), hidden);
    }
    // All but one, one after the other.
    for kept in all_of(RowMenu::Files) {
        let hidden: Vec<&str> = all_of(RowMenu::Files).into_iter().filter(|row| *row != kept).collect();
        let data = hiding(RowMenu::Files, &hidden);
        has_no_stray_lines(&item_menu(&[picture()], &item_ctx(data)), kept);
    }
    let pictures = ["rotateRight", "rotateLeft", "desktop", "textInPicture"];
    let menu = item_menu(&[picture()], &item_ctx(hiding(RowMenu::Files, &pictures)));
    assert!(
        !menu.iter().any(|node| matches!(node, Node::Heading(_))),
        "{:?}",
        labels(&menu)
    );
}

#[test]
fn more_takes_its_rows_with_it_and_a_single_one_takes_its_place() {
    let _guard = english();
    let menu = item_menu(&[text("a.txt")], &item_ctx(hiding(RowMenu::Files, &["more"])));
    assert!(!has_submenu(&menu, "More") && find(&menu, "Show in File Explorer").is_none());
    let more = all_of(RowMenu::Files)
        .into_iter()
        .skip_while(|row| *row != "windowsMenu")
        .skip(1);
    let all_but: Vec<&str> = more.filter(|row| *row != "marks").collect();
    let menu = item_menu(&[text("a.txt")], &item_ctx(hiding(RowMenu::Files, &all_but)));
    assert!(
        !has_submenu(&menu, "More") && has_submenu(&menu, "Marks"),
        "{:?}",
        labels(&menu)
    );
}

#[test]
fn a_menu_without_rows_leads_to_where_they_are_chosen() {
    let _guard = english();
    let all = all_of(RowMenu::Files);
    let menu = item_menu(&[text("a.txt")], &item_ctx(hiding(RowMenu::Files, &all)));
    assert_eq!(labels(&menu), ["Choose what this menu has…"]);
    let run = find(&menu, "Choose what this menu has…").map(|row| row.run.clone());
    assert_eq!(run, Some(Run::Ask(MenuEvent::EditMenuRows)));
    let all = all_of(RowMenu::Space);
    let menu = folder_menu(
        &Location::from_path("C:\\x"),
        true,
        &folder_ctx(hiding(RowMenu::Space, &all)),
    );
    assert_eq!(labels(&menu), ["Choose what this menu has…"]);
}

#[test]
fn a_moved_row_stands_where_it_was_put_and_the_rest_as_they_were() {
    let _guard = english();
    let mut data = MenuData::default();
    let layout = data.rows.of_mut(RowMenu::Files);
    let order = layout.whole(RowMenu::Files, &[]);
    let place = |code: &str| order.iter().position(|here| here == code).expect("a row");
    layout.move_to(RowMenu::Files, &[], place("properties"), place("open"));
    let layout = data.rows.of_mut(RowMenu::Files);
    let order = layout.whole(RowMenu::Files, &[]);
    let place = |code: &str| order.iter().position(|here| here == code).expect("a row");
    layout.move_to(RowMenu::Files, &[], place("compress"), place("marks"));
    let menu = item_menu(&[text("a.txt")], &item_ctx(data));
    assert_eq!(
        labels(&menu),
        [
            "[Cut|Copy|Rename|Copy path|Share…|Pin to sidebar|Delete]",
            "Properties",
            "Open",
            "Open with…",
            "Quick Look",
            "-",
            "Move or copy to>",
            "More>",
            "-",
            "Show more options",
        ]
    );
    let more = labels(submenu(&menu, "More"));
    let marks = more.iter().position(|row| row == "Marks>").expect("Marks");
    assert_eq!(
        more[marks - 1..=marks + 1],
        ["-", "Marks>", "Compress to>"].map(str::to_owned)
    );
}

#[test]
fn a_note_and_the_way_into_a_closed_folder_are_never_hidden() {
    let _guard = english();
    let inside = ItemCtx {
        archive: Some(an_archive()),
        data: hiding(RowMenu::Files, &all_of(RowMenu::Files)),
        ..ctx()
    };
    let menu = item_menu(&[with_attrs(text("a.txt"), attr::IN_ARCHIVE)], &inside);
    assert_eq!(labels(&menu).len(), 1, "{:?}", labels(&menu));
    assert!(labels(&menu)[0].starts_with("Read-only"), "{:?}", labels(&menu));
}

#[test]
fn hidden_rows_are_told_with_those_under_a_hidden_more() {
    let _guard = english();
    let data = hiding(RowMenu::Files, &["more", "openWith"]);
    let hidden = labels(&item::hidden_rows(&[text("a.txt")], &item_ctx(data)));
    assert!(
        hidden.contains(&"Open with…".to_owned()) && hidden.contains(&"Marks>".to_owned()),
        "{hidden:?}"
    );
    assert!(!hidden.contains(&"Open".to_owned()), "{hidden:?}");
    assert_eq!(item::hidden_rows(&[text("a.txt")], &ctx()), Vec::<Node>::new());
    let ctx = folder_ctx(hiding(RowMenu::Space, &[MenuRow::FolderSizes.code()]));
    let place = Location::from_path("C:\\x");
    assert_eq!(labels(&folder::hidden_rows(&place, true, &ctx)), ["Folder sizes"]);
    assert_eq!(folder::hidden_rows(&place, false, &ctx), Vec::<Node>::new());
}
