//! Tests of the quick names' rows: "Rename as" in the item menu, and the quick folders in New.

use super::tests::{english, find, labels, submenu, text};
use super::*;
use crate::dialogs::batch_rename::Item;
use crate::dialogs::batch_rename::quick::{folder_name, preview};
use crate::explorer::fake::{file, folder};

/// 2024-02-29 12:34:56.789 UTC.
const NOW: i64 = 1_709_210_096_789;

fn quick_ctx() -> ItemCtx {
    let mut c = tests::ctx();
    c.data.quick_renames = vec!["{now:yyyyMMdd}_{name}".into(), "{name} {n}".into()];
    c.data.now = NOW;
    c
}

fn day() -> String {
    preview(&Item::from_path("C:\\x\\a"), "{now:yyyyMMdd}", NOW).unwrap_or_default()
}

#[test]
fn many_items_get_rename_as_beside_rename_each_row_named_by_the_first_ones_new_name() {
    let _guard = english();
    let chosen = [text("a.txt"), text("b.txt")];
    let menu = item_menu(&chosen, &quick_ctx());
    let top = labels(&menu);
    let rename = top
        .iter()
        .position(|l| l == "Rename 2 items…")
        .expect("Rename 2 items…");
    assert_eq!(top.get(rename + 1).map(String::as_str), Some("Rename as>"));
    assert_eq!(
        labels(submenu(&menu, "Rename as")),
        [
            format!("{}_a.txt", day()),
            "a 1.txt".into(),
            "-".into(),
            "Edit quick renames…".into()
        ]
    );
    let row = find(&menu, &format!("{}_a.txt", day())).expect("the first pattern's row");
    assert_eq!(
        row.run,
        Run::Ask(MenuEvent::RenameAs {
            items: chosen.iter().map(Item::from_entry).collect(),
            pattern: "{now:yyyyMMdd}_{name}".into(),
            now: NOW,
        })
    );
    let edit = find(&menu, "Edit quick renames…").expect("the way to Settings");
    assert_eq!(edit.run, Run::Ask(MenuEvent::EditQuickNames));
}

/// The row says what the item will be called, so the event must rename that very item: a folder as a folder (no
/// extension to keep), a file by its own date, whether or not the folder on screen lists it.
#[test]
fn rename_as_carries_the_items_its_rows_were_named_by() {
    let _guard = english();
    let mut c = quick_ctx();
    c.data.quick_renames = vec!["{name}_{date:yyyyMMdd}".into()];
    let changed = 1_700_000_000_000;
    for entry in [folder("C:\\x", "v1.2"), file("C:\\x", "v1.2", 100, changed)] {
        let menu = item_menu(std::slice::from_ref(&entry), &c);
        let rows = submenu(submenu(&menu, "More"), "Rename as");
        let Some(Node::Item(row)) = rows.first() else {
            panic!("the pattern's row: {:?}", labels(rows));
        };
        let Run::Ask(MenuEvent::RenameAs { items, pattern, now }) = &row.run else {
            panic!("a rename: {:?}", row.run);
        };
        assert_eq!(items[..], [Item::from_entry(&entry)]);
        assert_eq!((items[0].dir, items[0].modified), (entry.dir, entry.modified));
        assert_eq!(preview(&items[0], pattern, *now).as_deref(), Some(row.label.as_ref()));
    }
    // And the two differ: the folder keeps its whole name, the file its extension.
    let named = |entry: &FileEntry| {
        let menu = item_menu(std::slice::from_ref(entry), &c);
        labels(submenu(submenu(&menu, "More"), "Rename as"))[0].clone()
    };
    assert!(named(&folder("C:\\x", "v1.2")).starts_with("v1.2_"));
    assert!(named(&file("C:\\x", "v1.2", 100, changed)).starts_with("v1_"));
}

#[test]
fn one_items_rename_as_is_under_more_and_none_without_patterns() {
    let _guard = english();
    let menu = item_menu(&[text("a.txt")], &quick_ctx());
    assert!(
        !labels(&menu).contains(&"Rename as>".to_string()),
        "not at the top: {:?}",
        labels(&menu)
    );
    assert!(labels(submenu(&menu, "More")).contains(&"Rename as>".to_string()));
    // A pattern that reads inside the files is named by itself: a menu doesn't wait for the files.
    let mut c = quick_ctx();
    c.data.quick_renames = vec!["{taken:yyyyMMdd} {name}".into()];
    let menu = item_menu(&[text("a.txt")], &c);
    assert_eq!(labels(submenu(&menu, "Rename as"))[0], "{taken:yyyyMMdd} {name}");

    let none = item_menu(&[text("a.txt"), text("b.txt")], &tests::ctx());
    assert!(find(&none, "Edit quick renames…").is_none());
}

#[test]
fn quick_folders_lead_new_named_as_made_now_and_leave_out_what_cant_be_a_name() {
    let _guard = english();
    let templates: Vec<String> = ["{now:yyyy-MM-dd}", "{now:HH:mm}", "{date:yyyy-MM-dd}", "Backup"]
        .map(String::from)
        .to_vec();
    let rows = quick::folder_rows(&templates, "C:\\x", NOW);
    let day = folder_name("{now:yyyy-MM-dd}", "C:\\x", NOW).expect("a name");
    // `{date}` is the folder's own date, now, so it names the same folder as the first and is left out.
    assert_eq!(
        labels(&rows),
        [day.clone(), "Backup".into(), "Edit quick folders…".into()]
    );
    assert_eq!(
        find(&rows, &day).map(|e| &e.run),
        Some(&Run::Ask(MenuEvent::NewFolderNamed { name: day.clone() }))
    );
    assert_eq!(labels(&quick::folder_rows(&[], "C:\\x", NOW)), Vec::<String>::new());

    // The folder's New starts with them.
    let folder = FolderCtx {
        view: Some(FolderView::default()),
        data: MenuData {
            quick_folders: templates,
            now: NOW,
            ..MenuData::default()
        },
        ..FolderCtx::default()
    };
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &folder);
    assert_eq!(
        labels(submenu(&menu, "New"))[..4],
        [day, "Backup".into(), "Edit quick folders…".into(), "-".into()]
    );
}
