//! Tests of the menus: what each holds (read off the data, in order, with its conditions), and headless-window tests of
//! opening one at a point, the keyboard, choosing, submenus, Windows' own menu and the Arabic interface.

use super::*;
use crate::components::disk_usage;
use crate::components::preview::is_covered;
use crate::components::sidebar::pins::MOST_AT_ONCE;
use crate::explorer::fake::{FakeDisk, file, folder, path_with_unit};
use crate::explorer::{self, NavOptions, NoAccess};
use crate::t;
use crate::{actions, testing};
use glint_core::shellmenu::Subject;
use glint_model::entries::{RawEntry, attr, with_details};
use glint_model::location::Place;
use glint_model::marks::{Marks, default_labels};
use glint_model::paths::{KnownId, RECYCLE_BIN};
use glint_model::sidebar::{SidebarPart, SidebarSection};
use glint_model::store::{AppState, PinKind};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{Modifiers, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

/// A menu as one line per node: items by label, submenus as `label>`, the strip as `[a|b]`, the labels' dots as
/// `(Red|Blue)`, a line as `-`.
pub(super) fn labels(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .map(|node| match node {
            Node::Item(e) => e.label.to_string(),
            Node::Menu { label, .. } => format!("{label}>"),
            Node::Heading(h) => format!("# {h}"),
            Node::Separator => "-".into(),
            Node::Head(head) => format!("<{}>", head.title),
            Node::Strip(entries) => format!(
                "[{}]",
                entries
                    .iter()
                    .map(|e| e.label.to_string())
                    .collect::<Vec<_>>()
                    .join("|")
            ),
            Node::Swatches(entries) => format!(
                "({})",
                entries
                    .iter()
                    .map(|e| e.label.to_string())
                    .collect::<Vec<_>>()
                    .join("|")
            ),
        })
        .collect()
}

/// The row with this label, anywhere in the menu (the strip and submenus included).
pub(super) fn find<'a>(nodes: &'a [Node], label: &str) -> Option<&'a Entry> {
    nodes.iter().find_map(|node| match node {
        Node::Item(e) if e.label == label => Some(e),
        Node::Strip(entries) | Node::Swatches(entries) => entries.iter().find(|e| e.label == label),
        Node::Menu { items, .. } => find(items, label),
        _ => None,
    })
}

/// The items of the submenu called `label`, at any depth (More holds most of them).
pub(super) fn submenu<'a>(nodes: &'a [Node], label: &str) -> &'a [Node] {
    fn deep<'a>(nodes: &'a [Node], label: &str) -> Option<&'a [Node]> {
        nodes.iter().find_map(|node| match node {
            Node::Menu { label: l, items, .. } if l == label => Some(items.as_slice()),
            Node::Menu { items, .. } => deep(items, label),
            _ => None,
        })
    }
    deep(nodes, label).unwrap_or_else(|| panic!("no submenu {label:?} in {:?}", labels(nodes)))
}

/// Whether a submenu called `label` is anywhere in `nodes`.
pub(super) fn has_submenu(nodes: &[Node], label: &str) -> bool {
    nodes
        .iter()
        .any(|node| matches!(node, Node::Menu { label: l, items, .. } if l == label || has_submenu(items, label)))
}

/// Asserts that `wanted` appear in `got` in that order (other lines may lie between).
pub(super) fn in_order(got: &[String], wanted: &[&str]) {
    let mut at = 0;
    for want in wanted {
        match got[at..].iter().position(|g| g == want) {
            Some(found) => at += found + 1,
            None => panic!("{want:?} is missing or out of order in {got:?}"),
        }
    }
}

pub(super) fn text(name: &str) -> FileEntry {
    file("C:\\x", name, 100, 0)
}

pub(super) fn with_attrs(mut entry: FileEntry, attrs: u32) -> FileEntry {
    entry.attrs |= attrs;
    entry
}

pub(super) fn english() -> std::sync::MutexGuard<'static, ()> {
    let guard = testing::lock();
    testing::set_rtl(false);
    guard
}

pub(super) fn ctx() -> ItemCtx {
    ItemCtx {
        folder: "C:\\x".into(),
        ..ItemCtx::default()
    }
}

pub(super) fn an_archive() -> glint_model::entries::InArchive {
    glint_model::entries::InArchive {
        path: Location::from_path("C:\\x\\pack.zip"),
        outer: "C:\\x\\pack.zip".into(),
        format: "zip",
        entries: 3,
        cached: true,
        read_ms: 0.,
    }
}

#[test]
fn a_pick_is_read_back_as_the_value_it_was_made_of_and_by_no_other_type() {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Mine {
        One,
        Two(u32),
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Theirs {
        One,
    }
    let run = Run::pick(Mine::Two(7));
    assert_eq!(run.picked::<Mine>(), Some(&Mine::Two(7)));
    // Another part's type reads nothing, even one with the same names; nor does a run that is no pick.
    assert_eq!(run.picked::<Theirs>(), None);
    assert_eq!(Run::pick(Theirs::One).picked::<Mine>(), None);
    assert_eq!(Run::Nothing.picked::<Mine>(), None);
    assert_eq!(Run::Command(Command::Copy).picked::<Mine>(), None);
    // Two picks are the same run when they hold equal values of one type.
    assert_eq!(run, Run::pick(Mine::Two(7)));
    assert_ne!(run, Run::pick(Mine::Two(8)));
    assert_ne!(Run::pick(Mine::One), Run::pick(Theirs::One));
    assert_eq!(run.key().as_deref(), Some("pick:Picked(Two(7))"));
}

#[test]
fn a_file_gets_its_items_in_order() {
    let _guard = english();
    let menu = item_menu(&[text("alpha.txt")], &ctx());
    assert_eq!(
        labels(&menu),
        [
            "[Cut|Copy|Rename|Copy path|Share…|Pin to sidebar|Delete]",
            "Open",
            "Open with…",
            "Quick Look",
            "-",
            "Move or copy to>",
            "Compress to>",
            "More>",
            "-",
            "Properties",
            "Show more options",
        ]
    );
    // The keys are the ones the bindings table gives, shown beside the commands.
    assert_eq!(find(&menu, "Cut").and_then(|e| e.hint.as_deref()), Some("Ctrl+X"));
    assert_eq!(find(&menu, "Rename").and_then(|e| e.hint.as_deref()), Some("F2"));
    assert_eq!(find(&menu, "Delete").and_then(|e| e.hint.as_deref()), Some("Del"));
    assert_eq!(find(&menu, "Open").and_then(|e| e.hint.as_deref()), Some("Enter"));
    assert_eq!(find(&menu, "Quick Look").and_then(|e| e.hint.as_deref()), Some("Space"));
    assert_eq!(
        find(&menu, "Properties").and_then(|e| e.hint.as_deref()),
        Some("Alt+Enter")
    );
    // This one opens beside the menu, as a submenu does: an arrow ends its row.
    let more = find(&menu, "Show more options").expect("the row");
    assert_eq!(more.hint, None);
    let alpha = Subject::chosen([PathBuf::from("C:\\x\\alpha.txt")].into());
    assert_eq!(more.windows_menu(), Some(&alpha));
    assert_eq!(find(&menu, "Delete").map(|e| e.danger), Some(true));
    assert_eq!(labels(submenu(&menu, "Inspect & check")), ["File X-Ray"]);
    assert_eq!(
        labels(submenu(&menu, "Compress to")),
        [
            "Zip file",
            "7z file",
            "tar.zst file",
            "-",
            "With a password…",
            "-",
            "Delete the originals afterwards",
        ]
    );
    assert_eq!(
        labels(submenu(&menu, "More")),
        [
            "Show in File Explorer",
            "Previous versions…",
            "Copy path with forward slashes",
            "-",
            "Marks>",
            "Rename items in this folder…",
            "Put in a new folder",
            "-",
            "Inspect & check>",
        ]
    );
}

#[test]
fn a_folder_can_be_pasted_into_pinned_opened_beside_and_in_a_terminal() {
    let _guard = english();
    let docs = folder("C:\\x", "docs");
    let menu = item_menu(std::slice::from_ref(&docs), &ctx());
    let all = labels(&menu);
    assert_eq!(
        all[0],
        "[Cut|Copy|Paste into folder|Rename|Copy path|Pin to sidebar|Delete]"
    );
    in_order(
        &all,
        &[
            "Open",
            "Open in new tab",
            "Open side by side",
            "Open in Terminal",
            "Move or copy to>",
            "Compress to>",
            "More>",
            "Properties",
        ],
    );
    let more = labels(submenu(&menu, "More"));
    in_order(
        &more,
        &[
            "Quick Look",
            "Open in new window",
            "Show in File Explorer",
            "Search here",
            "Disk usage",
            "Inspect & check>",
        ],
    );
    let folder = Location::from_path("C:\\x\\docs");
    assert_eq!(
        find(&menu, "Disk usage").map(|e| e.run.clone()),
        Some(Run::Ask(MenuEvent::DiskUsage { folder }))
    );
    assert_eq!(
        find(&menu, "Open in new tab").and_then(|e| e.hint.as_deref()),
        Some("Ctrl+Enter")
    );
    assert_eq!(
        find(&menu, "Open in new window").map(|e| e.hint.as_deref()),
        Some(None),
        "Ctrl+N opens one on the folder shown"
    );
    // A folder is not run, and a terminal and folder tools are its own.
    assert!(find(&menu, "Open with…").is_none());
    assert!(find(&menu, "File X-Ray").is_none());
    assert!(find(&menu, "Recent changes").is_some());
    // Pinned folders offer to be unpinned, in the accent color.
    let pinned = ItemCtx {
        pinned: vec![Location::from_path(docs.path.clone())],
        ..ctx()
    };
    let menu = item_menu(&[docs], &pinned);
    let pin = find(&menu, "Unpin from sidebar").expect("an unpin button");
    assert!(pin.active);
    assert!(find(&menu, "Pin to sidebar").is_none());
}

/// [#80](https://github.com/shadijhade/glint/issues/80)
#[test]
fn files_are_pinned_with_folders_and_unpinned_once_all_of_them_are_pinned() {
    let _guard = english();
    let items = [folder("C:\\x", "docs"), text("paint.exe")];
    let [docs, paint] = [&items[0], &items[1]].map(|item| Location::from_path(item.path.clone()));
    let all = vec![(docs.clone(), PinKind::Folder), (paint.clone(), PinKind::File)];
    let menu = |pinned: Vec<Location>| item_menu(&items, &ItemCtx { pinned, ..ctx() });
    // With one of them pinned, the other still can be.
    let row = |menu: &[Node], name: &str| find(menu, name).map(|row| (row.run.clone(), row.active));
    let pins = |pin| {
        Run::Do(Task::PinItems {
            items: all.clone(),
            pin,
        })
    };
    assert_eq!(
        row(&menu(vec![docs.clone()]), "Pin to sidebar"),
        Some((pins(true), false))
    );
    assert_eq!(
        row(&menu(vec![docs, paint]), "Unpin from sidebar"),
        Some((pins(false), true))
    );
    // A whole folder of files isn't pinned in one go.
    let many = vec![text("notes.txt"); MOST_AT_ONCE + 1];
    assert!(find(&item_menu(&many, &ctx()), "Pin to sidebar").is_none());
    assert!(find(&item_menu(&many[1..], &ctx()), "Pin to sidebar").is_some());
    // What is in an archive is no file that the sidebar can open.
    let mut inside = text("notes.txt");
    inside.attrs |= attr::IN_ARCHIVE;
    assert!(find(&item_menu(&[inside], &ctx()), "Pin to sidebar").is_none());
}

#[test]
fn several_items_get_plural_labels_and_only_what_works_on_many() {
    let _guard = english();
    let docs = folder("C:\\x", "docs");
    let more = folder("C:\\x", "more");
    let menu = item_menu(&[docs, more], &ctx());
    let all = labels(&menu);
    assert_eq!(
        all[0],
        "[Cut|Copy|Paste into each selected folder|Rename 2 items…|Copy paths|Pin to sidebar|Delete]"
    );
    assert!(all.contains(&"Open 2 folders in new tabs".to_string()), "{all:?}");
    assert!(find(&menu, "Quick Look").is_none());
    // Windows has one sheet for all of them.
    let properties = find(&menu, "Properties").map(|e| (e.run.clone(), e.hint.clone()));
    assert_eq!(
        properties,
        Some((Run::Command(Command::Properties), Some("Alt+Enter".into())))
    );
    assert!(find(&menu, "Rename items in this folder…").is_none());
    assert_eq!(
        find(&menu, "Rename 2 items…").map(|e| (e.run.clone(), e.hint.clone())),
        Some((Run::Command(Command::BatchRename), Some("F2".into())))
    );
    // Two files can be compared; Windows' own menu still has them when they share a folder.
    let menu = item_menu(&[text("alpha.txt"), text("beta.md")], &ctx());
    assert!(find(&menu, "Open 2 items").is_some());
    let compare = find(&menu, "Compare “alpha.txt” and “beta.md”").expect("compare two files");
    assert_eq!(compare.hint.as_deref(), Some("Ctrl+M"));
    assert!(find(&menu, "Show more options").is_some());
    // …but not when they are in different folders.
    let elsewhere = file("C:\\y", "gamma.txt", 1, 0);
    let menu = item_menu(&[text("alpha.txt"), elsewhere], &ctx());
    assert!(find(&menu, "Show more options").is_none());
}

#[test]
fn a_compare_label_keeps_an_arabic_name_whole() {
    let _guard = english();
    let menu = item_menu(&[text("تقرير الربع 1.txt"), text("b.txt")], &ctx());
    assert!(find(&menu, "Compare “تقرير الربع 1.txt” and “b.txt”").is_some());
}

#[test]
fn files_get_the_tools_that_read_them() {
    let _guard = english();
    let picture = item_menu(&[text("a.jpg")], &ctx());
    for want in ["Set as desktop background", "Rotate right", "Rotate left"] {
        assert!(find(&picture, want).is_some(), "{want}");
    }
    let age = item_menu(&[text("a.txt.age")], &ctx());
    assert!(
        find(&age, "Decrypt…").is_none() && find(&age, "Encrypt…").is_none(),
        "an .age file is an unknown type again"
    );
    let program = item_menu(&[text("setup.exe")], &ctx());
    assert!(find(&program, "Run as administrator").is_some());
    let disk_image = item_menu(&[text("os.iso")], &ctx());
    assert!(find(&disk_image, "Mount").is_some());
    let docx = item_menu(&[text("report.docx")], &ctx());
    assert!(find(&docx, "Open as archive").is_some() && find(&docx, "Extract here").is_some());
    let zip = item_menu(&[text("pack.zip")], &ctx());
    for want in ["Open with its app", "Extract here", "Open in new tab"] {
        assert!(find(&zip, want).is_some(), "{want}");
    }
    assert!(
        find(&zip, "Open as archive").is_none(),
        "a zip opens like a folder already"
    );
}

#[test]
fn editors_come_from_what_was_read() {
    let _guard = english();
    let mut c = ctx();
    c.editor_path = "C:\\Tools\\Code.exe".into();
    c.editor_name = "Code".into();
    c.data.openers = vec![glint_core::openers::Opener {
        id: "vscode",
        name: "VS Code",
        terminal: false,
        path: "C:\\Code.exe".into(),
    }];
    let menu = item_menu(&[text("alpha.txt")], &c);
    assert!(find(&menu, "Open with Code").is_some());
    assert_eq!(labels(submenu(&menu, "Open in")), ["VS Code"]);
    // With no editor found there is no "Open in" at all.
    assert!(find(&item_menu(&[text("alpha.txt")], &ctx()), "Open in").is_none());
}

/// The labels' dots of a menu, if it has them.
fn dots(menu: &[Node]) -> Vec<Entry> {
    menu.iter()
        .find_map(|node| match node {
            Node::Swatches(entries) => Some(entries.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// A menu context that knows the seven labels, and marks read for some items.
fn marked_ctx(marks: &[(&str, Marks)]) -> ItemCtx {
    let mut c = ctx();
    c.data.labels = default_labels();
    for (path, m) in marks {
        c.data.marks.insert(path.to_string(), m.clone());
    }
    c
}

fn labelled(name: &str) -> Marks {
    Marks {
        label: Some(name.into()),
        ..Marks::default()
    }
}

fn tagged(tag: &str) -> Marks {
    Marks {
        tags: vec![tag.into()],
        ..Marks::default()
    }
}

#[test]
fn an_items_menu_has_the_row_of_dots_right_after_the_strip_seven_labels_and_no_label() {
    let _guard = english();
    let menu = item_menu(&[text("alpha.txt")], &marked_ctx(&[]));
    assert!(matches!(menu[0], Node::Strip(_)));
    assert!(matches!(menu[1], Node::Swatches(_)), "{:?}", labels(&menu));
    let names: Vec<String> = dots(&menu).iter().map(|e| e.label.to_string()).collect();
    assert_eq!(
        names,
        ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray", "No label"]
    );
    assert_eq!(dots(&menu)[0].tone, Some(0x00ef_4444));
    assert_eq!(dots(&menu)[7].tone, None);
    // A menu for items that can't be marked has no dots (nor the Marks submenu).
    let mut inside = marked_ctx(&[]);
    inside.archive = Some(an_archive());
    let archived = item_menu(&[with_attrs(text("a.txt"), attr::IN_ARCHIVE)], &inside);
    assert_eq!(dots(&archived), Vec::<Entry>::new());
    assert!(find(&archived, "Marks").is_none());
}

#[test]
fn a_dot_is_checked_when_every_item_has_the_label_and_not_when_one_lacks_it_or_is_not_read() {
    let _guard = english();
    let red = |menu: &[Node]| dots(menu).iter().find(|e| e.label == "Red").and_then(|e| e.check);
    let both = [text("alpha.txt"), text("beta.md")];
    let c = marked_ctx(&[
        ("c:\\x\\alpha.txt", labelled("Red")),
        ("c:\\x\\beta.md", labelled("Red")),
    ]);
    assert_eq!(red(&item_menu(&both, &c)), Some(true));
    // One of them lacks it.
    let c = marked_ctx(&[
        ("c:\\x\\alpha.txt", labelled("Red")),
        ("c:\\x\\beta.md", labelled("Blue")),
    ]);
    assert_eq!(red(&item_menu(&both, &c)), Some(false));
    // A 0.16 file tagged red is shown with the label Red.
    let c = marked_ctx(&[("c:\\x\\alpha.txt", tagged("red"))]);
    assert_eq!(red(&item_menu(&[text("alpha.txt")], &c)), Some(true));
    // An item not read yet checks nothing.
    assert_eq!(red(&item_menu(&[text("alpha.txt")], &marked_ctx(&[]))), Some(false));
}

#[test]
fn pressing_a_dot_asks_for_that_label_with_the_menus_paths_and_no_label_asks_for_none() {
    let _guard = english();
    let c = marked_ctx(&[]);
    let menu = item_menu(&[text("alpha.txt"), text("beta.md")], &c);
    let paths = vec!["C:\\x\\alpha.txt".to_string(), "C:\\x\\beta.md".to_string()];
    let dots = dots(&menu);
    assert_eq!(
        dots[4].run,
        Run::Ask(MenuEvent::SetLabel {
            paths: paths.clone().into(),
            label: Some("Blue".into())
        })
    );
    assert_eq!(
        dots[7].run,
        Run::Ask(MenuEvent::SetLabel {
            paths: paths.into(),
            label: None
        })
    );
}

#[test]
fn more_has_marks_with_its_five_rows_each_asking_its_event() {
    let _guard = english();
    let c = marked_ctx(&[("c:\\x\\alpha.txt", labelled("Red"))]);
    let both = [text("alpha.txt"), text("beta.md")];
    let menu = item_menu(&both, &c);
    let marks = submenu(&menu, "Marks");
    assert_eq!(
        labels(marks),
        ["Tags…", "Comment…", "-", "Copy marks", "Paste marks", "Clear marks"]
    );
    let paths = vec!["C:\\x\\alpha.txt".to_string(), "C:\\x\\beta.md".to_string()];
    let run = |label: &str| find(marks, label).map(|e| (e.run.clone(), e.disabled));
    assert_eq!(
        run("Tags…"),
        Some((
            Run::Ask(MenuEvent::EditTags {
                paths: paths.clone().into()
            }),
            false
        ))
    );
    assert_eq!(
        run("Comment…"),
        Some((
            Run::Ask(MenuEvent::EditComment {
                paths: paths.clone().into()
            }),
            false
        ))
    );
    // Copy marks names the first item the menu was opened on.
    assert_eq!(
        run("Copy marks"),
        Some((Run::Ask(MenuEvent::CopyMarks { path: paths[0].clone() }), false))
    );
    assert_eq!(
        run("Paste marks"),
        Some((
            Run::Ask(MenuEvent::PasteMarks {
                paths: paths.clone().into()
            }),
            false
        ))
    );
    assert_eq!(
        run("Clear marks"),
        Some((Run::Ask(MenuEvent::ClearMarks { paths: paths.into() }), false))
    );
    assert!(find(&menu, "Tags").is_none(), "the seven color rows are gone");
}

#[test]
fn copy_and_clear_marks_are_greyed_out_and_say_why_when_nothing_is_known_to_be_marked() {
    let _guard = english();
    let menu = item_menu(
        &[text("alpha.txt")],
        &marked_ctx(&[("c:\\x\\alpha.txt", Marks::default())]),
    );
    let marks = submenu(&menu, "Marks");
    for name in ["Copy marks", "Clear marks"] {
        let row = find(marks, name).expect(name);
        assert!(row.disabled, "{name}");
        assert!(row.why_not.is_some(), "{name}");
    }
    assert_eq!(find(marks, "Paste marks").map(|e| e.disabled), Some(false));
    // Any known mark, a comment alone included, turns them on.
    let comment = Marks {
        comment: Some("x".into()),
        ..Marks::default()
    };
    let menu = item_menu(&[text("alpha.txt")], &marked_ctx(&[("c:\\x\\alpha.txt", comment)]));
    assert_eq!(
        find(submenu(&menu, "Marks"), "Clear marks").map(|e| e.disabled),
        Some(false)
    );
}

#[test]
fn in_the_other_pane_items_copy_move_and_compare() {
    let _guard = english();
    let mut c = ctx();
    c.split = true;
    c.reads_first = true;
    c.other_folder = Some("Docs".into());
    c.other_selected = vec![file("C:\\y", "alpha.txt", 1, 0)];
    c.other_listing = Some((
        "C:\\y".into(),
        vec![file("C:\\y", "alpha.txt", 1, 0), file("C:\\y", "beta.md", 1, 0)].into(),
    ));
    let menu = item_menu(&[text("alpha.txt")], &c);
    let all = labels(&menu);
    in_order(
        &all,
        &[
            "Copy to “Docs” in the other pane",
            "Move to “Docs” in the other pane",
            "Compare with “alpha.txt” in the other pane",
        ],
    );
    assert_eq!(
        find(&menu, "Copy to “Docs” in the other pane").map(|e| e.disabled),
        Some(false)
    );
    // The left pane's file is the left side of the comparison; the right pane's, the right.
    let compare = find(&menu, "Compare with “alpha.txt” in the other pane").expect("compare");
    assert_eq!(
        compare.run,
        Run::Ask(MenuEvent::Compare {
            left: "C:\\x\\alpha.txt".into(),
            right: "C:\\y\\alpha.txt".into()
        })
    );
    c.reads_first = false;
    let menu = item_menu(&[text("alpha.txt")], &c);
    assert!(matches!(
        &find(&menu, "Compare with “alpha.txt” in the other pane").map(|e| e.run.clone()),
        Some(Run::Ask(MenuEvent::Compare { left, .. })) if left == "C:\\y\\alpha.txt"
    ));
    // With nothing to copy into, the commands are greyed out and keep their plain words.
    let mut none = ctx();
    none.split = true;
    let menu = item_menu(&[text("alpha.txt")], &none);
    assert_eq!(find(&menu, "Copy to the other pane").map(|e| e.disabled), Some(true));
    assert_eq!(find(&menu, "Move to the other pane").map(|e| e.disabled), Some(true));
    // Opening a folder there is "in the other pane" when two panes are shown, "side by side" when not.
    let menu = item_menu(&[folder("C:\\x", "docs")], &c);
    assert!(find(&menu, "Open in the other pane").is_some() && find(&menu, "Open side by side").is_none());
    // A file with a namesake in the other pane compares with it, and Ctrl+M is its key when it is the only way.
    let mut namesake = ctx();
    namesake.split = true;
    namesake.other_listing = Some(("C:\\y".into(), vec![file("C:\\y", "alpha.txt", 1, 0)].into()));
    let menu = item_menu(&[text("alpha.txt")], &namesake);
    assert_eq!(
        find(&menu, "Compare with “alpha.txt” in the other pane").and_then(|e| e.hint.as_deref()),
        Some("Ctrl+M")
    );
}

#[test]
fn inside_an_archive_changes_are_greyed_out_and_a_note_says_why() {
    let _guard = english();
    let inside = with_attrs(text("a.txt"), attr::IN_ARCHIVE);
    let mut c = ctx();
    c.archive = Some(an_archive());
    let menu = item_menu(&[inside], &c);
    let all = labels(&menu);
    assert_eq!(all.last().map(String::as_str), Some("Read-only: inside an archive"));
    assert_eq!(find(&menu, "Cut").map(|e| e.disabled), Some(true));
    assert_eq!(
        find(&menu, "Delete").map(|e| (e.disabled, e.danger)),
        Some((true, false))
    );
    assert_eq!(find(&menu, "Rename").map(|e| e.disabled), Some(true));
    assert_eq!(
        find(&menu, "Copy").map(|e| e.disabled),
        Some(false),
        "copying out still works"
    );
    assert!(find(&menu, "Show the archive in File Explorer").is_some());
    for gone in [
        "Properties",
        "Show more options",
        "Show in File Explorer",
        "Marks",
        "Compress to",
    ] {
        assert!(
            find(&menu, gone).is_none() && !all.contains(&format!("{gone}>")),
            "{gone}"
        );
    }
    assert_eq!(
        find(&menu, "Read-only: inside an archive").map(|e| e.disabled),
        Some(true)
    );
}

#[test]
fn an_archive_that_takes_files_offers_paste_and_nothing_else_that_changes_it() {
    let _guard = english();
    let only_added = "Files can only be added here";
    let is_on = |menu: &[Node], label: &str| find(menu, label).map(|e| !e.disabled);
    let why = |menu: &[Node], label: &str| find(menu, label).and_then(|e| e.why_not.clone());

    let inner = with_attrs(folder("C:\\x\\pack.zip", "2024"), attr::IN_ARCHIVE);
    let mut c = ctx();
    c.archive = Some(an_archive());
    c.adds_files = true;
    let menu = item_menu(&[inner], &c);
    assert_eq!(is_on(&menu, "Paste into folder"), Some(true));
    for fixed in ["Cut", "Rename", "Delete"] {
        assert_eq!(is_on(&menu, fixed), Some(false), "{fixed}");
        assert_eq!(why(&menu, fixed).as_deref(), Some(only_added), "{fixed}");
    }
    assert_eq!(labels(&menu).last().map(String::as_str), Some(only_added));

    let mut c = shown_folder();
    if let Some(view) = &mut c.view {
        view.archive = Some(an_archive());
    }
    c.adds_files = true;
    let menu = folder_menu(&Location::from_path("C:\\x\\pack.zip"), true, &c);
    assert_eq!(is_on(&menu, "Paste"), Some(true));
    assert_eq!(is_on(&menu, "New folder"), Some(false));
    assert_eq!(why(&menu, "New folder").as_deref(), Some(only_added));
    assert_eq!(labels(&menu).last().map(String::as_str), Some(only_added));
}

#[test]
fn compress_to_shows_what_settings_say_of_the_originals_and_with_two_panes_of_the_place() {
    let _guard = english();
    let mut c = ctx();
    c.archives.deletes_originals = true;
    let rows = ["Delete the originals afterwards", "Save it in the other pane"];
    let ticks = |c: &ItemCtx| {
        let menu = item_menu(&[text("alpha.txt")], c);
        rows.map(|row| find(submenu(&menu, "Compress to"), row).and_then(|entry| entry.check))
    };
    assert_eq!(ticks(&c), [Some(true), None]);
    c.split = true;
    assert_eq!(ticks(&c), [Some(true), Some(false)]);

    // The place is greyed out while the other pane has none for it.
    let why = |c: &ItemCtx| {
        let menu = item_menu(&[text("alpha.txt")], c);
        find(submenu(&menu, "Compress to"), "Save it in the other pane").map(|e| (e.disabled, e.why_not.clone()))
    };
    let first = "Open a folder in the other pane first";
    assert_eq!(why(&c), Some((true, Some(first.into()))));
    c.other_holds_archive = true;
    assert_eq!(why(&c), Some((false, None)));
}

#[test]
fn in_a_folder_windows_keeps_closed_only_folders_open_and_a_note_says_so() {
    let _guard = english();
    let listed = with_attrs(text("a.txt"), attr::CLOSED);
    let menu = item_menu(&[listed], &ctx());
    assert_eq!(
        labels(&menu).last().map(String::as_str),
        Some("Read-only: Windows keeps this folder closed")
    );
    assert!(find(&menu, "Open with…").is_none() && find(&menu, "Show more options").is_none());
    assert_eq!(find(&menu, "Cut").map(|e| e.disabled), Some(true));
}

/// Why what would change `\\nas`'s shared folders is greyed out.
const ON_NAS: &str = "Shared folders are added, renamed and removed on nas itself";

#[test]
fn a_share_opens_and_copies_and_only_its_server_changes_it() {
    let _guard = english();
    let mut c = ItemCtx {
        folder: "\\\\nas".into(),
        split: true,
        other_folder: Some("b".into()),
        ..ItemCtx::default()
    };
    c.data.labels = default_labels();
    let menu = item_menu(&[folder("\\\\nas", "photos")], &c);
    for off in [
        "Cut",
        "Rename",
        "Delete",
        "Move to “b” in the other pane",
        "Put in a new folder",
    ] {
        let row = find(&menu, off).map(|e| (e.disabled, e.why_not.as_deref()));
        assert_eq!(row, Some((true, Some(ON_NAS))), "{off}");
    }
    for on in [
        "Open",
        "Open in new tab",
        "Open in Terminal",
        "Copy",
        "Paste into folder",
        "Copy to “b” in the other pane",
        "Search here",
        "Disk usage",
        "Properties",
    ] {
        assert_eq!(find(&menu, on).map(|e| e.disabled), Some(false), "{on}");
    }
    // Moving it to a folder that is chosen is off too, and copying it there isn't.
    let send_to = submenu(&menu, "Move or copy to").iter().filter_map(|node| match node {
        Node::Item(choose) => Some(choose.disabled),
        _ => None,
    });
    assert_eq!(send_to.collect::<Vec<_>>(), [false, true, false]);
    // There is no folder over it that could keep its marks.
    assert!(!has_submenu(&menu, "Marks") && !menu.iter().any(|node| matches!(node, Node::Swatches(_))));
    assert!(!has_submenu(&menu, "Compress to") && find(&menu, "Rename items in this folder…").is_none());
    assert_eq!(labels(&menu).last().map(String::as_str), Some("Shared by nas"));

    // What is in a share changes as anywhere else.
    let menu = item_menu(&[folder("\\\\nas\\photos", "2024")], &c);
    assert_eq!(find(&menu, "Delete").map(|e| e.disabled), Some(false));
    assert!(has_submenu(&menu, "Marks") && find(&menu, "Shared by nas").is_none());
}

#[test]
fn a_servers_list_of_shares_takes_nothing_new_and_says_why() {
    let _guard = english();
    let nas = Location::from_path("\\\\nas");
    let menu = folder_menu(&nas, true, &shown_folder());
    for off in ["Paste", "New folder"] {
        let row = find(&menu, off).map(|e| (e.disabled, e.why_not.as_deref()));
        assert_eq!(row, Some((true, Some(ON_NAS))), "{off}");
    }
    // Windows has no properties for a server.
    for gone in [
        "Folder sizes",
        "Disk usage",
        "Open in Terminal",
        "Search here",
        "Properties",
    ] {
        assert!(find(&menu, gone).is_none(), "{gone}");
    }
    assert_eq!(find(&menu, "Select all").map(|e| e.disabled), Some(false));
    assert_eq!(labels(&menu).last().map(String::as_str), Some("Shared by nas"));

    // In the sidebar it can be a connection's top, whose rows it has like a share's.
    let c = FolderCtx {
        remote: Some(Connection {
            id: "nas".into(),
            name: "My NAS".into(),
        }),
        ..FolderCtx::default()
    };
    let menu = folder_menu(&nas, false, &c);
    assert!(find(&menu, "Edit the connection…").is_some());
    assert_eq!(find(&menu, "Paste into folder").map(|e| e.disabled), Some(true));
}

/// The storage of the phone the tests are about, and what every item on it has.
const ON_PHONE: &str = r"shell:Devices\Pixel 8\Storage";

fn on_phone(entry: FileEntry) -> FileEntry {
    with_attrs(entry, attr::ON_DEVICE)
}

/// Windows' shell alone reaches what is on a phone: it copies, renames and deletes there, and no tool finds it by its path.
#[test]
fn what_is_on_a_phone_is_handled_like_any_file_and_no_tool_is_offered_for_it() {
    let _guard = english();
    let mut c = ItemCtx {
        folder: ON_PHONE.into(),
        ..ItemCtx::default()
    };
    c.data.labels = default_labels();
    let photo = on_phone(file(ON_PHONE, "a.jpg", 100, 0));
    let menu = item_menu(std::slice::from_ref(&photo), &c);
    assert_eq!(
        labels(&menu),
        [
            "[Cut|Copy|Rename|Copy path|Delete]",
            "Open",
            "Open with…",
            "Quick Look",
            "-",
            "Move or copy to>",
            "Show in File Explorer",
            "-",
            "Properties",
            "Show more options",
        ]
    );
    assert!(
        ["Cut", "Rename", "Delete"]
            .iter()
            .all(|row| find(&menu, row).is_some_and(|row| !row.disabled))
    );
}

#[test]
fn a_phones_storages_open_and_copy_and_are_its_own() {
    let _guard = english();
    let phone = r"shell:Devices\Pixel 8";
    let c = ItemCtx {
        folder: phone.into(),
        ..ItemCtx::default()
    };
    let menu = item_menu(&[on_phone(folder(phone, "Storage"))], &c);
    let why = "Only what is inside the storages of Pixel 8 can be changed";
    for off in ["Cut", "Rename", "Delete"] {
        let row = find(&menu, off).map(|e| (e.disabled, e.why_not.as_deref()));
        assert_eq!(row, Some((true, Some(why))), "{off}");
    }
    for on in ["Open", "Open in new tab", "Copy", "Paste into folder", "Properties"] {
        assert_eq!(find(&menu, on).map(|e| e.disabled), Some(false), "{on}");
    }
    assert_eq!(labels(&menu).last().map(String::as_str), Some("Storages of Pixel 8"));

    let menu = folder_menu(&Location::parse(phone), true, &shown_folder());
    for off in ["Paste", "New folder"] {
        let row = find(&menu, off).map(|e| (e.disabled, e.why_not.as_deref()));
        assert_eq!(row, Some((true, Some(why))), "{off}");
    }
    assert_eq!(labels(&menu).last().map(String::as_str), Some("Storages of Pixel 8"));

    // In a storage there is all that a folder takes but what an app makes, and no tool for it.
    let menu = folder_menu(&Location::parse(ON_PHONE), true, &shown_folder());
    for on in ["Paste", "New folder", "Properties"] {
        assert_eq!(find(&menu, on).map(|e| e.disabled), Some(false), "{on}");
    }
    assert_eq!(
        labels(&menu),
        [
            "[Paste|Undo|Copy path|Pin to sidebar|Refresh]",
            "New folder",
            "Select all",
            "-",
            "View>",
            "Sort by>",
            "Group by>",
            "-",
            "Clean up…",
            "-",
            "Open in File Explorer",
            "-",
            "Properties",
        ]
    );
    let row = find(&menu, "Clean up…").map(|e| (e.disabled, e.why_not.as_deref()));
    assert_eq!(row, Some((true, Some("Clean up works on folders on a disk"))));
}

#[test]
fn in_the_recycle_bin_items_go_back_or_for_good() {
    let _guard = english();
    let mut gone = with_details(
        RawEntry {
            name: "a.txt".into(),
            attrs: attr::RECYCLED,
            origin: Some("C:\\Users\\me".into()),
            ..Default::default()
        },
        "$Recycle.Bin",
    );
    gone.path = "$Recycle.Bin\\a.txt".into();
    let menu = item_menu(std::slice::from_ref(&gone), &ctx());
    assert_eq!(
        labels(&menu),
        [
            "Restore",
            "Quick Look",
            "Open the folder it was deleted from",
            "-",
            "Copy original path",
            "-",
            "Delete for good",
        ]
    );
    assert_eq!(
        find(&menu, "Delete for good").map(|e| (e.danger, e.hint.clone())),
        Some((true, Some("Del".into())))
    );
    assert_eq!(
        find(&menu, "Copy original path").map(|e| e.run.clone()),
        Some(Run::Do(Task::CopyText {
            text: "C:\\Users\\me\\a.txt".into(),
            paths: 1
        }))
    );
    let mut other = gone.clone();
    other.name = "b.txt".into();
    other.path = "$Recycle.Bin\\b.txt".into();
    let menu = item_menu(&[gone, other], &ctx());
    assert_eq!(
        labels(&menu),
        ["Restore 2 items", "-", "Copy original paths", "-", "Delete for good"]
    );
}

/// Restoring several items from the Recycle Bin counts them in the forms the interface's language has for a count,
/// such as Arabic's for two. The items' menu counts them so, and so does the folder's when a search leaves some shown.
#[test]
fn restoring_several_items_counts_them_in_the_languages_forms() {
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};
    let _guard = english();
    let gone = |name: &str| {
        let mut entry = with_details(
            RawEntry {
                name: name.into(),
                attrs: attr::RECYCLED,
                origin: Some("C:\\Users\\me".into()),
                ..Default::default()
            },
            "$Recycle.Bin",
        );
        entry.path = format!("$Recycle.Bin\\{name}").into();
        entry
    };
    let (items_menu, folder_menu, two) = speaking(Language::Ar, || {
        let menu = item_menu(&[gone("a.txt"), gone("b.txt")], &ctx());
        let first = labels(&menu).into_iter().next().unwrap_or_default();
        (first, opening::restore_label(2, 5).to_string(), plural(2, "item"))
    });
    assert!(items_menu.contains(&two), "{items_menu}");
    assert!(folder_menu.contains(&two), "{folder_menu}");
    assert_eq!(opening::restore_label(5, 5), "Restore all items");
}

#[test]
fn a_menu_has_no_stray_lines_whatever_the_items() {
    let _guard = english();
    let samples = [
        vec![text("a.txt")],
        vec![folder("C:\\x", "docs")],
        vec![text("a.mp4"), text("b.mp3")],
        vec![with_attrs(text("a.txt"), attr::IN_ARCHIVE)],
        vec![with_attrs(text("a.txt"), attr::CLOSED)],
    ];
    for targets in samples {
        let menu = item_menu(&targets, &ctx());
        let all = labels(&menu);
        assert_ne!(all.first().map(String::as_str), Some("-"), "{all:?}");
        assert_ne!(all.last().map(String::as_str), Some("-"), "{all:?}");
        assert!(!all.windows(2).any(|w| w[0] == "-" && w[1] == "-"), "{all:?}");
        for node in &menu {
            if let Node::Menu { items, .. } = node {
                assert_ne!(items.as_slice(), []);
                let inner = labels(items);
                assert_ne!(inner.first().map(String::as_str), Some("-"), "{inner:?}");
                assert_ne!(inner.last().map(String::as_str), Some("-"), "{inner:?}");
            }
        }
    }
}

#[test]
fn windows_own_menu_fits_files_on_disk_in_one_folder() {
    assert!(shell_menu_fits(&[text("a.txt"), text("b.txt")]));
    assert!(!shell_menu_fits(&[]));
    assert!(!shell_menu_fits(&[text("a.txt"), file("C:\\y", "b.txt", 1, 0)]));
    assert!(!shell_menu_fits(&[with_attrs(text("a.txt"), attr::IN_ARCHIVE)]));
    assert!(!shell_menu_fits(&[with_attrs(text("a.txt"), attr::CLOSED)]));
    assert!(!shell_menu_fits(&[with_attrs(text("a.txt"), attr::RECYCLED)]));
}

fn shown_folder() -> FolderCtx {
    FolderCtx {
        view: Some(FolderView::default()),
        ..FolderCtx::default()
    }
}

#[test]
fn windows_own_menu_is_offered_for_every_folder_that_windows_reads() {
    let _guard = english();
    let offered = |path: &str, current: bool, ctx: &FolderCtx| {
        let menu = folder_menu(&Location::parse(path), current, ctx);
        find(&menu, "Show more options").and_then(|e| e.windows_menu().cloned())
    };
    let docs = PathBuf::from("C:\\x\\docs");
    assert_eq!(
        offered("C:\\x\\docs", true, &shown_folder()),
        Some(Subject::space(docs.clone())),
        "the folder shown has it for its empty space"
    );
    let elsewhere = FolderCtx::default();
    assert_eq!(
        offered("C:\\x\\docs", false, &elsewhere),
        Some(Subject::place(docs)),
        "one in the sidebar is an item"
    );
    let drive = Some(Subject::place(PathBuf::from("C:\\")));
    assert_eq!(offered("C:\\", false, &elsewhere), drive);
    let closed = FolderCtx {
        view: Some(FolderView {
            no_access: Some(NoAccess::default()),
            ..FolderView::default()
        }),
        ..FolderCtx::default()
    };
    assert_eq!(offered("C:\\x\\docs", true, &closed), None);
    for place in ["\\\\nas", ON_PHONE, "shell:Recent", "C:\\x\\pack.zip\\inner"] {
        assert_eq!(offered(place, true, &shown_folder()), None, "{place}");
    }
}

#[test]
fn paste_as_link_is_offered_only_while_files_are_on_the_clipboard() {
    let _guard = english();
    let without = folder_menu(&Location::from_path("C:\\x"), true, &shown_folder());
    assert!(find(&without, "Paste as link").is_none());
    let with = FolderCtx {
        files_on_clipboard: true,
        ..shown_folder()
    };
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &with);
    let entry = find(&menu, "Paste as link").expect("Paste as link is in the folder menu");
    assert!(!entry.disabled);
    // A folder that is not the one shown gets it too, aimed at that folder.
    let other = folder_menu(&Location::from_path("C:\\x\\docs"), false, &with);
    assert!(find(&other, "Paste as link").is_some());
    // In a search's results nothing can be made.
    let finding = FolderCtx {
        files_on_clipboard: true,
        view: Some(FolderView {
            find: true,
            ..FolderView::default()
        }),
        ..FolderCtx::default()
    };
    assert_eq!(
        find(
            &folder_menu(&Location::from_path("C:\\x"), true, &finding),
            "Paste as link"
        )
        .map(|e| e.disabled),
        Some(true)
    );
}

#[test]
fn the_folder_shown_has_paste_undo_new_and_the_folders_tools() {
    let _guard = english();
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &shown_folder());
    assert_eq!(
        labels(&menu),
        [
            "[Paste|Undo|Copy path|Pin to sidebar|Refresh]",
            "New folder",
            "New>",
            "Select all",
            "-",
            "View>",
            "Sort by>",
            "Group by>",
            "-",
            "Open in Terminal",
            "Search here",
            "Folder sizes",
            "Clean up…",
            "-",
            "More>",
            "-",
            "Properties",
            "Show more options",
        ]
    );
    assert_eq!(
        find(&menu, "Disk usage").map(|e| e.run.clone()),
        Some(Run::Command(Command::DiskUsage))
    );
    assert_eq!(
        labels(submenu(&menu, "More")),
        [
            "Open in File Explorer",
            "-",
            "Paste with the copy queue",
            "-",
            "Disk usage",
            "Time Machine scrubber",
            "Moved and deleted here",
            "Previous versions of this folder",
            "-",
            "Inspect & check>",
        ]
    );
    assert_eq!(find(&menu, "Paste").and_then(|e| e.hint.as_deref()), Some("Ctrl+V"));
    assert_eq!(find(&menu, "Refresh").and_then(|e| e.hint.as_deref()), Some("F5"));
    assert_eq!(
        find(&menu, "New folder").and_then(|e| e.hint.as_deref()),
        Some("Ctrl+Shift+N")
    );
    assert_eq!(
        find(&menu, "Select all").and_then(|e| e.hint.as_deref()),
        Some("Ctrl+A")
    );
    assert_eq!(
        find(&menu, "Properties").and_then(|e| e.hint.as_deref()),
        Some("Alt+Enter")
    );
    // Nothing to undo: greyed out, plain. Something: it says what it takes back.
    assert_eq!(find(&menu, "Undo").map(|e| e.disabled), Some(true));
    let mut with_undo = shown_folder();
    with_undo.data.undo = Some(explorer::UndoWhat::Copy(2));
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &with_undo);
    assert_eq!(find(&menu, "Undo the copy of 2 items").map(|e| e.disabled), Some(false));
    assert_eq!(labels(submenu(&menu, "Inspect & check")), ["Recent changes"]);
    // Redo is there only while there is something to do again, and says what.
    with_undo.data.redo = Some(explorer::UndoWhat::Move(3));
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &with_undo);
    assert_eq!(
        labels(&menu)[0],
        "[Paste|Undo the copy of 2 items|Redo · Moved 3 items|Copy path|Pin to sidebar|Refresh]"
    );
    let redo = find(&menu, "Redo · Moved 3 items").map(|e| (e.disabled, e.hint.as_deref()));
    assert_eq!(redo, Some((false, Some("Ctrl+Y"))));
    let of_another = folder_menu(&Location::from_path("C:\\y"), false, &with_undo);
    assert!(find(&of_another, "Redo · Moved 3 items").is_none());
}

#[test]
fn new_lists_a_text_document_then_the_kinds_windows_has() {
    let _guard = english();
    let mut c = shown_folder();
    c.data.new_kinds = vec![glint_core::newmenu::NewKind {
        ext: ".docx".into(),
        name: "Microsoft Word Document".into(),
        icon: None,
        by_app: true,
    }];
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &c);
    assert_eq!(
        labels(submenu(&menu, "New")),
        ["Text document", "-", "Microsoft Word Document"]
    );
    assert_eq!(
        find(&menu, "Microsoft Word Document").map(|e| e.run.clone()),
        Some(Run::Ask(MenuEvent::NewOfKind { ext: ".docx".into() }))
    );
}

#[test]
fn a_place_or_tile_opens_pastes_into_and_pins_but_has_no_new_or_select_all() {
    let _guard = english();
    let menu = folder_menu(&Location::from_path("C:\\x\\docs"), false, &FolderCtx::default());
    let all = labels(&menu);
    assert_eq!(all[0], "[Paste into folder|Copy path|Pin to sidebar]");
    in_order(
        &all,
        &[
            "Open",
            "Open in new tab",
            "Open in Terminal",
            "Search here",
            "Disk usage",
            "More>",
            "Properties",
        ],
    );
    let folder = Location::from_path("C:\\x\\docs");
    assert_eq!(
        find(&menu, "Disk usage").map(|e| e.run.clone()),
        Some(Run::Ask(MenuEvent::DiskUsage { folder }))
    );
    for gone in [
        "New folder",
        "Select all",
        "Folder sizes",
        "Paste with the copy queue",
        "New>",
    ] {
        assert!(!all.contains(&gone.to_string()), "{gone}");
    }
    assert_eq!(find(&menu, "Properties").and_then(|e| e.hint.clone()), None);
    assert!(
        matches!(find(&menu, "Paste into folder").map(|e| &e.run), Some(Run::Ask(MenuEvent::PasteInto { folder })) if folder == "C:\\x\\docs")
    );
    // Pinned: the strip says unpin.
    let pinned = FolderCtx {
        pinned: vec![Location::from_path("C:\\x\\docs")],
        ..FolderCtx::default()
    };
    let menu = folder_menu(&Location::from_path("C:\\x\\docs"), false, &pinned);
    assert_eq!(find(&menu, "Unpin from sidebar").map(|e| e.active), Some(true));
}

#[test]
fn a_windows_shares_connection_is_edited_and_removed_from_its_tops_menu_and_needs_no_pin() {
    let _guard = english();
    let share = Location::from_path("\\\\192.168.1.6\\share");
    let connected = FolderCtx {
        remote: Some(Connection {
            id: "nshare".into(),
            name: "nShare".into(),
        }),
        ..FolderCtx::default()
    };
    // The place in the rail: a folder's menu, read and write, with the connection's two rows.
    let menu = folder_menu(&share, false, &connected);
    let all = labels(&menu);
    assert_eq!(
        all[0], "[Paste into folder|Copy path]",
        "no pin: it is in the sidebar already"
    );
    in_order(
        &all,
        &[
            "Open",
            "Open in new tab",
            "Edit the connection…",
            "Remove the connection…",
            "Open in Terminal",
        ],
    );
    assert_eq!(
        find(&menu, "Edit the connection…").map(|e| e.run.clone()),
        Some(Run::Ask(MenuEvent::EditConnection { id: "nshare".into() }))
    );
    assert_eq!(
        find(&menu, "Remove the connection…").map(|e| e.run.clone()),
        Some(Run::Ask(MenuEvent::RemoveConnection { id: "nshare".into() }))
    );
    assert!(
        find(&menu, "Read-only: on a remote connection").is_none(),
        "it isn't read-only"
    );
    // Any other folder on the share, or one without a connection: neither row.
    let plain = folder_menu(&share, false, &FolderCtx::default());
    assert!(find(&plain, "Edit the connection…").is_none() && find(&plain, "Pin to sidebar").is_some());
}

#[test]
fn a_pinned_places_menu_renames_it_in_the_sidebar_and_no_other_menu_does() {
    let _guard = english();
    let share = Location::from_path("\\\\192.168.1.6\\share");
    let pinned = FolderCtx {
        pinned: vec![share.clone()],
        ..FolderCtx::default()
    };
    // The place's menu (in the rail): right after Open and Open in new tab.
    let menu = folder_menu(&share, false, &pinned);
    let all = labels(&menu);
    in_order(
        &all,
        &["Open", "Open in new tab", "Rename in sidebar…", "Open in Terminal"],
    );
    assert_eq!(
        find(&menu, "Rename in sidebar…").map(|e| e.run.clone()),
        Some(Run::Do(Task::NamePin(share.clone())))
    );
    // Not pinned, or the folder open in a pane (its empty space): nothing to name in the sidebar.
    assert!(find(&folder_menu(&share, false, &FolderCtx::default()), "Rename in sidebar…").is_none());
    let mut open = shown_folder();
    open.pinned = vec![share.clone()];
    assert!(find(&folder_menu(&share, true, &open), "Rename in sidebar…").is_none());
}

#[test]
fn a_pinned_place_takes_the_place_of_the_one_above_or_below_it_in_the_sidebar() {
    let _guard = english();
    let [docs, work] = [DOCS, "D:\\Work"].map(Location::from_path);
    let on = |above: Option<&Location>, below: Option<&Location>| FolderCtx {
        pinned: vec![docs.clone(), work.clone()],
        seat: SidebarSeat {
            above: above.cloned(),
            below: below.cloned(),
            ..SidebarSeat::default()
        },
        ..FolderCtx::default()
    };
    let moves = |c: &FolderCtx| {
        let menu = folder_menu(&docs, false, c);
        ["Move up in sidebar", "Move down in sidebar"].map(|row| find(&menu, row).map(|e| e.run.clone()))
    };
    let put = |target: &Location| {
        let (place, target) = (docs.clone(), target.clone());
        Some(Run::Do(Task::MovePin { place, target }))
    };
    assert_eq!(moves(&on(Some(&work), None)), [put(&work), None]);
    assert_eq!(moves(&on(None, Some(&work))), [None, put(&work)]);
    assert_eq!(moves(&on(None, None)), [None, None], "nothing to change places with");
}

#[test]
fn a_pinned_places_menu_puts_it_in_another_section_of_the_sidebar() {
    let _guard = english();
    let docs = Location::from_path(DOCS);
    let rows = ["Move to Quick access", "Move to Pinned", "Move to Network"];
    let on = |elsewhere: Option<SidebarSection>| {
        let menu = folder_menu(
            &docs,
            false,
            &FolderCtx {
                seat: SidebarSeat {
                    elsewhere,
                    ..SidebarSeat::default()
                },
                ..FolderCtx::default()
            },
        );
        rows.map(|row| find(&menu, row).map(|e| e.run.clone()))
    };
    let sections = [
        SidebarSection::QuickAccess,
        SidebarSection::Pinned,
        SidebarSection::Network,
    ];
    for (at, section) in sections.into_iter().enumerate() {
        let mut only = [None, None, None];
        let place = docs.clone();
        only[at] = Some(Run::Do(Task::PutPin { place, section }));
        assert_eq!(on(Some(section)), only);
    }
    assert_eq!(on(None), [None, None, None], "it isn't pinned");
}

#[test]
fn a_place_glint_put_in_the_sidebar_is_hidden_from_its_own_menu_there() {
    let _guard = english();
    let on = |part: SidebarPart| FolderCtx {
        seat: SidebarSeat {
            part: Some(part),
            ..SidebarSeat::default()
        },
        ..FolderCtx::default()
    };
    let music = SidebarPart::Known(KnownId::Music);
    for (place, part) in [
        (Location::from_path("C:\\Users\\me\\Music"), music),
        (Location::parse(RECYCLE_BIN), SidebarPart::RecycleBin),
        (Location::parse("shell:Recent"), SidebarPart::Recent),
    ] {
        let menu = folder_menu(&place, false, &on(part.clone()));
        assert_eq!(
            find(&menu, "Hide from sidebar").map(|e| e.run.clone()),
            Some(Run::Do(Task::HideInSidebar(part))),
            "{place:?}"
        );
        // The same folder anywhere else (a tile of This PC, a pinned folder) has nothing to hide.
        assert!(find(&folder_menu(&place, false, &FolderCtx::default()), "Hide from sidebar").is_none());
    }
}

#[test]
fn a_folder_whose_path_is_not_valid_unicode_goes_to_the_terminal_and_file_explorer_as_it_is() {
    let _guard = english();
    let odd = Location::from_path(path_with_unit("C:\\x\\a", 0xD800, ""));
    let menu = folder_menu(&odd, false, &FolderCtx::default());
    assert_eq!(
        find(&menu, "Open in Terminal").map(|e| e.run.clone()),
        Some(Run::Do(Task::OpenTerminal(odd.clone())))
    );
    assert_eq!(
        find(&menu, "Open in File Explorer").map(|e| e.run.clone()),
        Some(Run::Do(Task::OpenInFileExplorer(odd)))
    );
}

#[test]
fn a_folder_whose_path_is_not_valid_unicode_is_pasted_into_and_shown_at_that_path() {
    let _guard = english();
    let path = path_with_unit("C:\\x\\a", 0xD800, "");
    let odd = Location::from_path(path.clone());
    let run = |menu: &[Node], label: &str| find(menu, label).map(|e| e.run.clone());
    let clipboard = FolderCtx {
        files_on_clipboard: true,
        ..FolderCtx::default()
    };
    let other = folder_menu(&odd, false, &clipboard);
    assert_eq!(
        run(&other, "Paste into folder"),
        Some(Run::Ask(MenuEvent::PasteInto { folder: path.clone() }))
    );
    assert_eq!(
        run(&other, "Paste as link"),
        Some(Run::Ask(MenuEvent::PasteAsLink { folder: path.clone() }))
    );
    assert_eq!(
        run(&other, "Properties"),
        Some(Run::Do(Task::ShowProperties(path.clone())))
    );
    let shown = folder_menu(&odd, true, &shown_folder());
    assert_eq!(
        run(&shown, "Paste with the copy queue"),
        Some(Run::Ask(MenuEvent::PasteQueued { folder: path }))
    );
}

#[test]
fn a_folder_windows_keeps_closed_leads_with_get_access_and_greys_out_changes() {
    let _guard = english();
    let mut c = shown_folder();
    if let Some(view) = &mut c.view {
        view.no_access = Some(NoAccess::default());
    }
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &c);
    let all = labels(&menu);
    assert_eq!(all[1], "Get access");
    assert_eq!(all[2], "-");
    assert_eq!(find(&menu, "Paste").map(|e| e.disabled), Some(true));
    assert_eq!(find(&menu, "New folder").map(|e| e.disabled), Some(true));
    assert_eq!(
        find(&menu, "Select all").map(|e| e.disabled),
        Some(true),
        "nothing was listed"
    );
    for tool in ["Folder sizes", "Disk usage"] {
        let row = find(&menu, tool).map(|e| (e.disabled, e.why_not.as_deref()));
        assert_eq!(row, Some((true, Some("Windows keeps this folder closed"))), "{tool}");
    }
    assert!(find(&menu, "Search here").is_none() && find(&menu, "Open in Terminal").is_none());
    assert!(
        !has_submenu(&menu, "Inspect & check"),
        "nothing to inspect in a folder that can't be read"
    );
    // Windows refused outright (even administrators): no Get access to offer.
    if let Some(view) = &mut c.view {
        view.no_access = Some(NoAccess {
            refused: true,
            ..NoAccess::default()
        });
    }
    assert!(find(&folder_menu(&Location::from_path("C:\\x"), true, &c), "Get access").is_none());
    // The index listed it: select all works, and the menu ends with why nothing opens.
    if let Some(view) = &mut c.view {
        view.no_access = Some(NoAccess::default());
        view.from_index = true;
    }
    let menu = folder_menu(&Location::from_path("C:\\x"), true, &c);
    for on in ["Select all", "Folder sizes", "Disk usage"] {
        assert_eq!(find(&menu, on).map(|e| e.disabled), Some(false), "{on}");
    }
    assert_eq!(
        labels(&menu).last().map(String::as_str),
        Some("Read-only: Windows keeps this folder closed")
    );
}

/// The way to a folder's map is in its menu, and so is the way back: on the map, for its folder in the sidebar, and in an
/// archive that was opened from the map.
#[test]
fn the_menu_of_a_folder_shown_as_a_map_leads_back_to_its_files() {
    let _guard = english();
    let mut archive = shown_folder();
    if let Some(view) = &mut archive.view {
        view.archive = Some(an_archive());
    }
    for (path, current, c) in [
        ("C:\\x", true, shown_folder()),
        ("C:\\x", false, FolderCtx::default()),
        ("C:\\x\\pack.zip", true, archive),
    ] {
        let menu = folder_menu(&Location::from_path(path), current, &FolderCtx { mapped: true, ..c });
        let back = find(&menu, "Back to the file list").map(|e| (e.disabled, e.run.clone()));
        assert_eq!(
            back,
            Some((false, Run::Command(Command::DiskUsage))),
            "{path}, {current}"
        );
        assert!(find(&menu, "Disk usage").is_none(), "{path}, {current}");
    }
}

#[test]
fn in_an_archive_the_folder_menu_is_read_only() {
    let _guard = english();
    let mut c = shown_folder();
    if let Some(view) = &mut c.view {
        view.archive = Some(an_archive());
    }
    let menu = folder_menu(&Location::from_path("C:\\x\\pack.zip"), true, &c);
    let all = labels(&menu);
    assert_eq!(all.last().map(String::as_str), Some("Read-only: inside an archive"));
    assert_eq!(find(&menu, "Paste").map(|e| e.disabled), Some(true));
    assert_eq!(find(&menu, "New folder").map(|e| e.disabled), Some(true));
    assert!(find(&menu, "Show the archive in File Explorer").is_some());
    assert!(find(&menu, "Archive properties").is_some() && find(&menu, "Properties").is_none());
    for gone in ["Search here", "Open in Terminal", "Disk usage"] {
        assert!(find(&menu, gone).is_none(), "{gone}");
    }
    // A pinned folder inside an archive is read-only too, though only the path says so.
    let menu = folder_menu(
        &Location::from_path("C:\\x\\pack.zip\\inner"),
        false,
        &FolderCtx::default(),
    );
    assert_eq!(find(&menu, "Paste into folder").map(|e| e.disabled), Some(true));
    // Windows has properties for the archive's file, and none for what is in it.
    assert!(find(&menu, "Properties").is_none());
    let menu = folder_menu(&Location::from_path("C:\\x\\pack.zip"), false, &FolderCtx::default());
    assert!(find(&menu, "Properties").is_some());
}

#[test]
fn this_pc_and_the_recycle_bin_have_menus_of_their_own() {
    let _guard = english();
    let this_pc = Location::Place(Place::ThisPc);
    let menu = folder_menu(&this_pc, false, &FolderCtx::default());
    assert_eq!(labels(&menu), ["Open", "Open in new tab", "-", "Refresh"]);
    let menu = folder_menu(&this_pc, true, &FolderCtx::default());
    assert_eq!(labels(&menu), ["Refresh"]);
    assert_eq!(
        find(&menu, "Refresh").map(|e| e.run.clone()),
        Some(Run::Do(Task::RefreshDrives))
    );
    let bin = Location::Place(Place::RecycleBin);
    let mut c = shown_folder();
    if let Some(view) = &mut c.view {
        view.restore_shown = Some(("Restore all items".into(), vec!["a".into()]));
        view.can_reselect = Some(2);
    }
    let menu = folder_menu(&bin, true, &c);
    assert_eq!(
        labels(&menu),
        [
            "Restore all items",
            "Select all",
            "Select 2 items again",
            "Undo",
            "Refresh",
            "-",
            "Empty the Recycle Bin"
        ]
    );
    assert_eq!(find(&menu, "Empty the Recycle Bin").map(|e| e.danger), Some(true));
    c.data.redo = Some(explorer::UndoWhat::Restore(1));
    assert_eq!(
        labels(&folder_menu(&bin, true, &c))[3..5],
        ["Undo", "Redo · Restored 1 item"]
    );
    let mut elsewhere = FolderCtx::default();
    elsewhere.data.redo = c.data.redo;
    let menu = folder_menu(&bin, false, &elsewhere);
    assert_eq!(labels(&menu), ["Open", "Open in new tab", "-", "Empty the Recycle Bin"]);
}

/// There is nothing to paste into it, to copy or to search.
#[test]
fn a_plugins_page_is_refreshed_in_its_tab_and_opened_or_hidden_from_the_sidebar() {
    let _guard = english();
    let page = Location::parse("plugin:programs/Programs");
    let menu = folder_menu(&page, true, &shown_folder());
    assert_eq!(labels(&menu), ["Refresh"]);
    assert_eq!(
        find(&menu, "Refresh").map(|e| e.run.clone()),
        Some(Run::Command(Command::Refresh))
    );
    let part = SidebarPart::Plugin(page.plugin_place().expect("a plugin's page"));
    let c = FolderCtx {
        seat: SidebarSeat {
            part: Some(part.clone()),
            ..SidebarSeat::default()
        },
        ..FolderCtx::default()
    };
    let menu = folder_menu(&page, false, &c);
    assert_eq!(labels(&menu), ["Open", "Open in new tab", "Hide from sidebar"]);
    assert_eq!(
        find(&menu, "Hide from sidebar").map(|e| e.run.clone()),
        Some(Run::Do(Task::HideInSidebar(part)))
    );
}

#[test]
fn every_icon_the_menus_draw_is_in_the_embedded_assets() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;

    fn icons(nodes: &[Node], into: &mut Vec<IconName>) {
        for node in nodes {
            match node {
                Node::Item(e) => into.extend(e.icon),
                Node::Strip(entries) => into.extend(entries.iter().filter_map(|e| e.icon)),
                Node::Menu { icon, items, .. } => {
                    if let Some(Glyph::Icon(icon)) = icon {
                        into.push(*icon);
                    }
                    icons(items, into);
                }
                _ => {}
            }
        }
    }
    let _guard = english();
    let mut c = ctx();
    c.split = true;
    c.other_folder = Some("Docs".into());
    c.editor_name = "Code".into();
    c.data.openers = vec![
        glint_core::openers::Opener {
            id: "vscode",
            name: "VS Code",
            terminal: false,
            path: String::new(),
        },
        glint_core::openers::Opener {
            id: "wt",
            name: "Windows Terminal",
            terminal: true,
            path: String::new(),
        },
    ];
    c.data.custom = custom::ICONS
        .iter()
        .map(|icon| glint_model::custom::CustomCommand {
            icon: Some(icon.key.into()),
            ..Default::default()
        })
        .collect();
    let mut found: Vec<IconName> = vec![
        IconName::Check,
        IconName::ChevronLeft,
        IconName::ChevronRight,
        IconName::ArrowLeft,
        IconName::ArrowRight,
    ];
    let cloud = with_attrs(text("a.jpg"), attr::CLOUD | attr::OFFLINE);
    for targets in [
        vec![text("a.pdf"), text("b.pdf")],
        vec![text("a.mp4"), text("b.mp3")],
        vec![text("a.jpg")],
        vec![text("a.csv"), text("b.csv")],
        vec![text("a.md"), text("c.typ"), text("d.docx"), text("e.txt.age")],
        vec![text("pack.zip")],
        vec![text("os.iso")],
        vec![folder("C:\\x", "docs")],
        vec![cloud],
        vec![with_attrs(text("a.txt"), attr::IN_ARCHIVE)],
        vec![with_attrs(text("a.txt"), attr::CLOSED)],
        vec![with_attrs(text("a.txt"), attr::RECYCLED)],
    ] {
        icons(&item_menu(&targets, &c), &mut found);
    }
    let mut folder_ctx = shown_folder();
    folder_ctx.data = c.data;
    folder_ctx.data.new_kinds = vec![glint_core::newmenu::NewKind {
        ext: ".x".into(),
        name: "x".into(),
        icon: None,
        by_app: false,
    }];
    folder_ctx.remote = Some(Connection {
        id: "r".into(),
        name: "r".into(),
    });
    for (path, current) in [
        ("C:\\x", true),
        ("C:\\x", false),
        (glint_model::paths::THIS_PC, false),
        (RECYCLE_BIN, true),
        ("C:\\x\\pack.zip", true),
    ] {
        icons(&folder_menu(&Location::parse(path), current, &folder_ctx), &mut found);
    }
    assert!(found.len() > 100);
    for name in found {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

/// The window: a list that has the keyboard and records the commands dispatched to it, and the host drawn
/// after it.
pub(super) struct Shell {
    menus: Entity<MenuHost>,
    list: FocusHandle,
    log: Rc<RefCell<Vec<&'static str>>>,
}

macro_rules! record {
    ($div:expr, $cx:expr, $($action:ident),* $(,)?) => {{
        let mut div = $div;
        $( div = div.on_action($cx.listener(|this: &mut Shell, _: &actions::$action, _, _| {
            this.log.borrow_mut().push(stringify!($action))
        })); )*
        div
    }};
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(record!(
                div()
                    .id("list")
                    .size_full()
                    .key_context("FileList")
                    .track_focus(&self.list),
                cx,
                Copy,
                Cut,
                Paste,
                Rename,
                BatchRename,
                Delete,
                DeletePermanently,
                OpenItem,
                QuickLook,
                CopyPath,
                Properties,
                Undo,
                Redo,
                SelectAll,
                Reselect,
                Refresh,
                NewFolder,
                OpenInNewTab,
                CompareFiles,
                DiskUsage,
            ))
            .child(self.menus.clone())
    }
}

pub(super) struct Ui {
    pub(super) visual: VisualTestContext,
    pub(super) menus: Entity<MenuHost>,
    pub(super) explorer: Entity<explorer::Explorer>,
    pub(super) shell: Entity<Shell>,
    pub(super) log: Rc<RefCell<Vec<&'static str>>>,
    pub(super) events: Rc<RefCell<Vec<MenuEvent>>>,
}

pub(super) fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\x",
        vec![
            folder("C:\\x", "docs"),
            file("C:\\x", "alpha.txt", 100, 0),
            file("C:\\x", "beta.md", 3000, 0),
            file("C:\\x", "pack.zip", 5000, 0),
            file("C:\\x", "تقرير الربع 1.pdf", 7000, 0),
        ],
    );
    disk.folder("C:\\x\\docs", vec![file("C:\\x\\docs", "inner.txt", 1, 0)]);
    disk
}

pub(super) fn open(cx: &mut TestAppContext, disk: &FakeDisk, path: &str) -> Ui {
    cx.update(testing::init);
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse(path), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    let (mut visual, shell) = testing::open_window(cx, move |window, cx| {
        let menus = cx.new(|cx| MenuHost::with_sources(Sources::empty(), cx));
        let list = cx.focus_handle();
        list.focus(window, cx);
        cx.new(|_| Shell { menus, list, log: sink })
    });
    let menus = shell.read_with(&visual, |shell, _| shell.menus.clone());
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    visual.update(|_, cx| {
        cx.subscribe(&menus, move |_, event: &MenuEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    visual.update(|window, _| window.activate_window());
    let mut ui = Ui {
        visual,
        menus,
        explorer,
        shell,
        log,
        events,
    };
    ui.frame();
    ui
}

impl Ui {
    pub(super) fn frame(&mut self) {
        self.visual.run_until_parked();
        self.visual.update(TestWindowExt::render_frame);
    }

    pub(super) fn select(&mut self, paths: &[&str]) {
        let explorer = self.explorer.clone();
        self.visual.update(|_, cx| {
            explorer.update(cx, |e, cx| {
                e.select_only(paths.first().map(Path::new), cx);
                for path in paths.iter().skip(1) {
                    e.toggle_selected(Path::new(path), cx);
                }
            });
        });
    }

    /// Asks for the list's menu the way the list's event does.
    pub(super) fn open_menu(&mut self, target: Option<&str>, at: Option<Point<Pixels>>, shift: bool) {
        let menus = self.menus.clone();
        self.visual.update(|window, cx| {
            menus.update(cx, |m, cx| {
                m.open_list_menu(0, target.map(Path::new), at, shift, window, cx);
            });
        });
        // A menu for one item may wait a breath for what is being found out about it.
        self.visual.executor().advance_clock(Duration::from_millis(60));
        self.frame();
    }

    pub(super) fn open_background(&mut self, at: Point<Pixels>) {
        self.ask_on_background(at, false);
    }

    /// A right-click on the empty part of the folder shown, with Shift held or not.
    fn ask_on_background(&mut self, at: Point<Pixels>, shift: bool) {
        let menus = self.menus.clone();
        self.visual.update(|window, cx| {
            menus.update(cx, |m, cx| m.open_background_menu(0, Some(at), shift, window, cx));
        });
        // The folder's menu may wait a breath for what is being found out about the folder.
        self.visual.executor().advance_clock(Duration::from_millis(60));
        self.frame();
    }

    pub(super) fn open_folder(&mut self, path: &str, at: Point<Pixels>) {
        let menus = self.menus.clone();
        self.visual.update(|window, cx| {
            menus.update(cx, |m, cx| m.open_folder_menu(&Location::parse(path), at, window, cx));
        });
        self.frame();
    }

    pub(super) fn is_open(&mut self) -> bool {
        self.menus.read_with(&self.visual, |m, _| m.is_open())
    }

    pub(super) fn view(&mut self) -> Entity<MenuView> {
        self.menus
            .read_with(&self.visual, |m, _| m.view().cloned())
            .expect("a menu is open")
    }

    pub(super) fn nodes(&mut self) -> Vec<Node> {
        let view = self.view();
        view.read_with(&self.visual, |v, _| v.nodes().to_vec())
    }

    pub(super) fn selected(&mut self) -> Option<String> {
        let view = self.view();
        view.read_with(&self.visual, |v, _| v.selected_label().map(|s| s.to_string()))
    }

    pub(super) fn depth(&mut self) -> usize {
        let view = self.view();
        view.read_with(&self.visual, |v, _| v.depth())
    }

    pub(super) fn press(&mut self, key: &str) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        });
        self.frame();
    }

    /// Clicks the row, submenu or strip button with this label.
    pub(super) fn click(&mut self, label: &str) {
        let nodes = self.nodes();
        // A flyout's rows are numbered from its column's own place (`view::LEVEL_STEP`).
        let level = {
            let view = self.view();
            view.read_with(&self.visual, |v, _| v.active_level())
        } * view::LEVEL_STEP;
        let id: ElementId = nodes
            .iter()
            .enumerate()
            .find_map(|(i, node)| match node {
                Node::Item(e) if e.label == label => Some(ElementId::from(("menu-row", level + i))),
                Node::Menu { label: l, .. } if l == label => Some(ElementId::from(("menu-row", level + i))),
                Node::Strip(entries) => entries
                    .iter()
                    .position(|e| e.label == label)
                    .map(|j| ElementId::from(("menu-strip-button", (level + i) * 32 + j))),
                _ => None,
            })
            .unwrap_or_else(|| panic!("no {label:?} in {:?}", labels(&nodes)));
        // A menu is capped (`kit::menu_max_height`) and scrolls: bring the row into view first.
        let index = nodes.iter().position(|node| match node {
            Node::Item(e) => e.label == label,
            Node::Menu { label: l, .. } => l == label,
            Node::Strip(entries) => entries.iter().any(|e| e.label == label),
            _ => false,
        });
        if let Some(index) = index {
            let (view, lv) = (self.view(), level / view::LEVEL_STEP);
            view.update(&mut self.visual, |v, _| v.reveal(lv, index));
            self.frame();
        }
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        self.frame();
    }

    pub(super) fn logged(&self) -> Vec<&'static str> {
        self.log.borrow().clone()
    }

    /// What the window was asked to do.
    pub(super) fn events(&self) -> Vec<MenuEvent> {
        self.events.borrow().clone()
    }

    pub(super) fn menu_bounds(&mut self, name: &str) -> Bounds<Pixels> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.find_by_label(name).bounds()
        })
    }

    pub(super) fn list_has_keyboard(&mut self) -> bool {
        let shell = self.shell.clone();
        self.visual.update(|window, cx| {
            let list = shell.read(cx).list.clone();
            list.is_focused(window)
        })
    }
}

pub(super) fn at(x: f32, y: f32) -> Point<Pixels> {
    point(px(x), px(y))
}

pub(super) const ALPHA: &str = "C:\\x\\alpha.txt";
pub(super) const DOCS: &str = "C:\\x\\docs";

#[gpui_kit::test]
fn a_right_click_opens_the_item_menu_at_the_pointer_and_escape_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.select(&[ALPHA]);
    ui.open_menu(Some(ALPHA), Some(at(200., 10.)), false);
    assert!(ui.is_open());
    assert_eq!(labels(&ui.nodes())[2], "Open", "the row of dots is under the strip");
    let bounds = ui.menu_bounds("Item menu");
    assert_eq!(bounds.origin.x, px(200.), "its start edge is at the pointer");
    // Every row is a named menu item for a screen reader.
    let named = ui
        .visual
        .update(|window, _| window.find_all_by_role(Role::MenuItem).len());
    assert!(named > 10, "{named}");
    assert_eq!(
        ui.visual.update(|window, _| window.find_all_by_role(Role::Menu).len()),
        1
    );
    assert!(is_covered(), "Windows' previewers are hidden while the menu is open");
    ui.press("escape");
    assert!(!ui.is_open());
    assert!(!is_covered());
    assert!(ui.list_has_keyboard(), "the keyboard goes back to the list");
    assert_eq!(ui.logged(), Vec::<&str>::new());
}

#[gpui_kit::test]
fn a_press_outside_the_menu_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.select(&[ALPHA]);
    ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    assert!(ui.is_open());
    ui.visual.simulate_click(at(950., 650.), Modifiers::default());
    ui.frame();
    assert!(!ui.is_open());
    assert!(ui.logged().is_empty(), "nothing was chosen");
}

#[gpui_kit::test]
fn the_menu_key_opens_the_selections_menu_and_the_arrows_enter_and_escape_work_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.select(&[ALPHA]);
    // The keyboard gives the item it is on and no point.
    ui.open_menu(Some(ALPHA), None, false);
    assert!(ui.is_open());
    assert_eq!(ui.selected().as_deref(), Some("Open"), "the first row past the strip");
    ui.press("down");
    assert_eq!(ui.selected().as_deref(), Some("Open with…"));
    ui.press("up");
    ui.press("up");
    assert_eq!(
        ui.selected().as_deref(),
        Some("No label"),
        "up goes into the row of dots, from its end"
    );
    ui.press("left");
    assert_eq!(ui.selected().as_deref(), Some("Gray"), "the arrows move along the dots");
    ui.press("home");
    for _ in 0..6 {
        ui.press("right");
    }
    assert_eq!(ui.selected().as_deref(), Some("Delete"), "the strip is before the dots");
    ui.press("left");
    assert_eq!(
        ui.selected().as_deref(),
        Some("Pin to sidebar"),
        "the arrows move along the strip"
    );
    ui.press("right");
    assert_eq!(ui.selected().as_deref(), Some("Delete"));
    ui.press("end");
    assert_eq!(ui.selected().as_deref(), Some("Show more options"));
    ui.press("home");
    assert_eq!(ui.selected().as_deref(), Some("Cut"));
    // The seven buttons of the strip, then the eight dots, then Open.
    for _ in 0..15 {
        ui.press("down");
    }
    assert_eq!(ui.selected().as_deref(), Some("Open"));
    ui.press("enter");
    assert!(!ui.is_open());
    assert_eq!(
        ui.logged(),
        ["OpenItem"],
        "the command goes to the list that had the keyboard"
    );
    assert!(ui.list_has_keyboard());
}

#[gpui_kit::test]
fn with_nothing_selected_the_keyboard_gets_the_folders_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.open_menu(None, None, false);
    assert_eq!(labels(&ui.nodes())[0], "[Paste|Undo|Copy path|Pin to sidebar|Refresh]");
    ui.press("escape");
    // A right-click on empty space clears the selection first, so it gets the same.
    ui.select(&[]);
    ui.open_menu(None, Some(at(300., 10.)), false);
    assert!(find(&ui.nodes(), "New folder").is_some());
}

#[gpui_kit::test]
fn a_menu_not_on_the_selected_item_is_for_that_item_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.select(&[ALPHA, "C:\\x\\beta.md"]);
    ui.open_menu(Some(DOCS), Some(at(100., 10.)), false);
    assert_eq!(
        labels(&ui.nodes())[0],
        "[Cut|Copy|Paste into folder|Rename|Copy path|Pin to sidebar|Delete]"
    );
    ui.press("escape");
    // On one of several selected, it is for all of them.
    ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    assert_eq!(
        labels(&ui.nodes())[0],
        "[Cut|Copy|Rename 2 items…|Copy paths|Share…|Pin to sidebar|Delete]"
    );
}

#[gpui_kit::test]
fn clicking_a_strip_button_dispatches_its_command_and_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.select(&[ALPHA]);
    ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    ui.click("Copy path");
    assert_eq!(ui.logged(), ["CopyPath"]);
    assert!(!ui.is_open());
    ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    ui.click("Delete");
    ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    ui.click("Rename");
    ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    ui.click("Cut");
    ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    ui.click("Copy");
    ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    ui.click("Properties");
    assert_eq!(
        ui.logged(),
        ["CopyPath", "Delete", "Rename", "Cut", "Copy", "Properties"]
    );
    assert!(
        ui.events().is_empty(),
        "file operations are the workspace's own commands, not events"
    );
}

#[gpui_kit::test]
fn a_submenu_opens_beside_the_menu_and_choosing_in_it_tells_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.select(&[ALPHA]);
    ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    // Down to the row from the keyboard, then in: the pointer isn't over the new menu's rows.
    for _ in 0..30 {
        if ui.selected().as_deref() == Some("Compress to") {
            break;
        }
        ui.press("down");
    }
    ui.press("right");
    assert_eq!(ui.depth(), 2);
    assert_eq!(labels(&ui.nodes())[0], "Zip file");
    assert_eq!(ui.selected().as_deref(), Some("Zip file"), "the flyout's first row");
    ui.press("down");
    assert_ne!(ui.selected().as_deref(), Some("Zip file"));
    ui.press("up");
    assert_eq!(ui.selected().as_deref(), Some("Zip file"));
    // The arrow toward the start goes back; toward the end goes in again.
    ui.press("left");
    assert_eq!(ui.depth(), 1);
    assert_eq!(ui.selected().as_deref(), Some("Compress to"));
    ui.press("right");
    assert_eq!(ui.depth(), 2);
    ui.press("backspace");
    assert_eq!(ui.depth(), 1);
    ui.click("Compress to");
    ui.click("7z file");
    assert!(!ui.is_open());
    assert_eq!(
        ui.events(),
        [MenuEvent::Compress {
            paths: [ALPHA.to_string()].into(),
            format: CompressFormat::SevenZ,
        }]
    );
}

#[gpui_kit::test]
fn a_row_that_turns_a_setting_on_or_off_ticks_and_the_menu_stays_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.select(&[ALPHA]);
    ui.open_menu(Some(ALPHA), Some(at(100., 10.)), false);
    let label = "Delete the originals afterwards";
    // What the row shows, and what Settings say.
    let now = |ui: &mut Ui| {
        let ticked = find(&ui.nodes(), label).and_then(|entry| entry.check);
        let set = ui
            .visual
            .update(|_, cx| crate::state::settings(cx).archives.deletes_originals);
        (ticked, set)
    };
    ui.click("Compress to");
    assert_eq!(now(&mut ui), (Some(false), false));
    ui.click(label);
    assert_eq!((ui.is_open(), ui.depth()), (true, 2));
    assert_eq!(now(&mut ui), (Some(true), true));
    // By the keyboard, on the row that has it.
    ui.press("up");
    ui.press("down");
    assert_eq!(ui.selected().as_deref(), Some(label));
    ui.press("enter");
    assert_eq!((ui.is_open(), ui.depth()), (true, 2));
    assert_eq!(now(&mut ui), (Some(false), false));
    // Found by its words, it works as well, and what is chosen next goes by it.
    ui.press("left");
    for letter in ["o", "r", "i", "g", "i", "n", "a", "l"] {
        ui.press(letter);
    }
    assert_eq!(ui.selected().as_deref(), Some(label));
    ui.press("enter");
    assert!(ui.is_open());
    let set = |ui: &mut Ui| {
        ui.visual
            .update(|_, cx| crate::state::settings(cx).archives.deletes_originals)
    };
    assert!(set(&mut ui));
    ui.press("escape");
    ui.click("Compress to");
    assert_eq!(now(&mut ui), (Some(true), true));
    ui.click("Zip file");
    assert!(!ui.is_open());
    assert_eq!(
        ui.events(),
        [MenuEvent::Compress {
            paths: [ALPHA.to_string()].into(),
            format: CompressFormat::Zip,
        }]
    );
}

#[gpui_kit::test]
fn open_in_new_tab_opens_a_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.select(&[DOCS]);
    let tabs = |ui: &mut Ui| ui.explorer.read_with(&ui.visual, |e, _| e.panes()[0].tabs.len());
    assert_eq!(tabs(&mut ui), 1);
    ui.open_menu(Some(DOCS), Some(at(100., 10.)), false);
    ui.click("Open in new tab");
    assert_eq!(tabs(&mut ui), 2, "a tab was opened");
    assert!(!ui.is_open());
}

#[gpui_kit::test]
fn disk_usage_is_the_same_command_both_ways_for_the_folder_shown_and_opens_any_other(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.open_background(at(100., 10.));
    ui.click("More");
    ui.click("Disk usage");
    let tab = ui.explorer.read_with(&ui.visual, |e, _| e.active_tab_id());
    ui.visual.update(|_, cx| disk_usage::set(cx, tab, true));
    ui.open_background(at(100., 10.));
    ui.click("More");
    ui.click("Back to the file list");
    // Its menu in the sidebar, or on the map's own bar.
    ui.open_folder("C:\\x", at(100., 10.));
    ui.click("Back to the file list");
    assert_eq!(ui.logged(), ["DiskUsage"; 3]);
    assert_eq!(ui.events(), []);
    // The map is of the folder shown, not of this one.
    ui.open_folder(DOCS, at(100., 10.));
    ui.click("Disk usage");
    let folder = Location::from_path(DOCS);
    assert_eq!(ui.events(), [MenuEvent::DiskUsage { folder }]);
}

#[gpui_kit::test]
fn open_side_by_side_tiles_the_folder_in_the_same_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.select(&[DOCS]);
    ui.open_menu(Some(DOCS), Some(at(100., 10.)), false);
    ui.click("Open side by side");
    ui.frame();
    let shown = ui
        .explorer
        .read_with(&ui.visual, |e, _| (e.on_screen().len(), e.lists().len()));
    assert_eq!(shown, (2, 1), "two panes, and one list of tabs");
}

#[gpui_kit::test]
fn a_folders_menu_from_a_tile_opens_it_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.open_folder(DOCS, at(100., 10.));
    assert_eq!(labels(&ui.nodes())[0], "[Paste into folder|Copy path|Pin to sidebar]");
    ui.click("Open");
    ui.frame();
    let path = ui.explorer.read_with(&ui.visual, |e, _| {
        e.active_tab().map(|t| t.location.text().into_owned())
    });
    assert_eq!(path.as_deref(), Some(DOCS));
}

#[gpui_kit::test]
fn the_folder_shown_offers_a_lost_selection_under_select_all(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    let again = "Select 3 items again";
    ui.select(&["C:\\x\\alpha.txt", "C:\\x\\beta.md", "C:\\x\\pack.zip"]);
    ui.open_background(at(100., 10.));
    assert!(find(&ui.nodes(), again).is_none(), "nothing was lost");
    ui.press("escape");
    ui.select(&[]);
    ui.open_background(at(100., 10.));
    let rows = labels(&ui.nodes());
    let all = rows.iter().position(|row| row == "Select all");
    assert_eq!(all.and_then(|all| rows.get(all + 1)).map(String::as_str), Some(again));
    ui.click(again);
    assert_eq!(ui.logged(), ["Reselect"]);
    // The map of the folder's disk usage selects one item at most.
    ui.visual.update(|_, cx| {
        let tab = explorer::explorer(cx).read(cx).active_tab_id();
        disk_usage::set(cx, tab, true);
    });
    ui.open_background(at(100., 10.));
    assert!(find(&ui.nodes(), again).is_none(), "over the map");
}

#[gpui_kit::test]
fn the_folder_shown_dispatches_new_folder_and_select_all_and_tells_the_window_the_rest(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.open_background(at(100., 10.));
    ui.click("New folder");
    ui.open_background(at(100., 10.));
    ui.click("Select all");
    ui.open_background(at(100., 10.));
    ui.click("Paste");
    assert_eq!(ui.logged(), ["NewFolder", "SelectAll", "Paste"]);
    ui.open_background(at(100., 10.));
    ui.click("Folder sizes");
    ui.open_background(at(100., 10.));
    ui.click("More");
    ui.click("Paste with the copy queue");
    ui.open_background(at(100., 10.));
    ui.click("Clean up…");
    assert_eq!(
        ui.events(),
        [
            MenuEvent::FolderSizes,
            MenuEvent::PasteQueued { folder: "C:\\x".into() },
            MenuEvent::Cleanup { folder: "C:\\x".into() },
        ]
    );
}

#[gpui_kit::test]
fn shift_right_click_shows_windows_own_menu_alone_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.select(&[ALPHA]);
    ui.open_menu(Some(ALPHA), Some(at(210., 40.)), true);
    assert!(!ui.is_open(), "no menu of ours");
    let calls = |ui: &mut Ui| ui.menus.read_with(&ui.visual, |m, _| m.shell_calls.take());
    let alpha = Subject::chosen([PathBuf::from(ALPHA)].into());
    assert_eq!(calls(&mut ui), [(alpha, at(210., 40.))]);
    // A zip on disk is an ordinary file for Windows.
    ui.select(&["C:\\x\\pack.zip"]);
    ui.open_menu(Some("C:\\x\\pack.zip"), Some(at(10., 10.)), true);
    assert!(!ui.is_open());
    assert_eq!(calls(&mut ui).len(), 1);
    // On empty space it is the folder's own: the grid keeps what is chosen, and in the list nothing is.
    let space = Subject::space(PathBuf::from("C:\\x"));
    ui.ask_on_background(at(20., 30.), true);
    assert!(!ui.is_open());
    assert_eq!(calls(&mut ui), [(space.clone(), at(20., 30.))]);
    ui.select(&[]);
    ui.open_menu(None, Some(at(30., 30.)), true);
    assert!(!ui.is_open());
    assert_eq!(calls(&mut ui), [(space, at(30., 30.))]);
    // In an archive Windows has none, and Glint's opens.
    disk.archive_folder("C:\\x\\pack.zip", "C:\\x\\pack.zip", vec![]);
    ui.explorer.clone().update(&mut ui.visual, |e, cx| {
        e.navigate(Location::parse("C:\\x\\pack.zip"), NavOptions::default(), cx);
    });
    ui.frame();
    ui.ask_on_background(at(20., 30.), true);
    assert_eq!(calls(&mut ui), []);
    assert!(ui.is_open());
}

#[gpui_kit::test]
fn windows_menu_comes_first_once_that_was_chosen_and_shift_brings_glints(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.visual
        .update(|_, cx| crate::state::update(cx, |s| s.right_click.windows_first = true));
    let calls = |ui: &mut Ui| ui.menus.read_with(&ui.visual, |m, _| m.shell_calls.take());
    ui.select(&[ALPHA]);
    ui.open_menu(Some(ALPHA), Some(at(210., 40.)), false);
    assert!(!ui.is_open(), "no menu of ours");
    let alpha = Subject::chosen([PathBuf::from(ALPHA)].into());
    assert_eq!(calls(&mut ui), [(alpha, at(210., 40.))]);
    // On empty space too, asked for by the grid and by the list.
    let space = Subject::space(PathBuf::from("C:\\x"));
    ui.ask_on_background(at(20., 30.), false);
    assert_eq!(calls(&mut ui), [(space.clone(), at(20., 30.))]);
    ui.select(&[]);
    ui.open_menu(None, Some(at(30., 30.)), false);
    assert!(!ui.is_open());
    assert_eq!(calls(&mut ui), [(space, at(30., 30.))]);
    // With Shift it is Glint's.
    ui.open_menu(None, Some(at(30., 30.)), true);
    assert!(ui.is_open());
    ui.press("escape");
    assert!(!ui.is_open());
    ui.select(&[ALPHA]);
    ui.open_menu(Some(ALPHA), Some(at(210., 40.)), true);
    assert!(ui.is_open());
    ui.press("escape");
    // In an archive Windows has none, and Glint's opens.
    disk.archive_folder("C:\\x\\pack.zip", "C:\\x\\pack.zip", vec![]);
    ui.explorer.clone().update(&mut ui.visual, |e, cx| {
        e.navigate(Location::parse("C:\\x\\pack.zip"), NavOptions::default(), cx);
    });
    ui.frame();
    ui.ask_on_background(at(20., 30.), false);
    assert!(ui.is_open());
    assert_eq!(calls(&mut ui), []);
}

#[gpui_kit::test]
fn a_menu_asks_the_window_for_what_it_cant_do_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.select(&["C:\\x\\pack.zip"]);
    ui.open_menu(Some("C:\\x\\pack.zip"), Some(at(100., 10.)), false);
    ui.click("Extract here");
    assert_eq!(
        ui.events(),
        [MenuEvent::ExtractHere {
            path: "C:\\x\\pack.zip".into()
        }]
    );
}

#[gpui_kit::test]
fn the_arabic_menu_opens_toward_the_start_and_mirrors_its_rows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut ui = open(cx, &disk(), "C:\\x");
    let pdf = "C:\\x\\تقرير الربع 1.pdf";
    ui.select(&[pdf]);
    // English: the start edge is at the pointer, Cut is before Delete along the strip.
    ui.open_menu(Some(pdf), Some(at(500., 10.)), false);
    let menu = ui.menu_bounds("Item menu");
    assert_eq!(menu.origin.x, px(500.));
    let (cut, delete) = ui.visual.update(|window, _| {
        (
            window.find_by_label("Cut").bounds().origin.x,
            window.find_by_label("Delete").bounds().origin.x,
        )
    });
    assert!(cut < delete);
    ui.press("escape");

    testing::set_rtl(true);
    ui.open_menu(Some(pdf), Some(at(500., 10.)), false);
    let menu = ui.menu_bounds("Item menu");
    // The Arabic menu's end edge meets the pointer: it opens toward the start.
    let right = menu.origin.x + menu.size.width;
    assert!((right - px(500.)).abs() < px(1.), "right edge at {right:?}");
    let (cut, delete) = ui.visual.update(|window, _| {
        (
            window.find_by_label(&t!("Cut")).bounds().origin.x,
            window.find_by_label(&t!("Delete")).bounds().origin.x,
        )
    });
    assert!(cut > delete, "in Arabic the strip starts at the right");
    // The rows are in Arabic, and keys work as they do in English: toward the end is Left.
    assert_eq!(ui.selected().as_deref(), Some("Open"));
    ui.press("down");
    assert_eq!(ui.selected().as_deref(), Some(t!("Open with…").as_ref()));
    ui.visual.update(|window, _| {
        assert!(window.try_find_by_label("Open").is_some());
    });
    // The submenu arrow mirrors: Right goes back, Left goes in.
    ui.click(&t!("Compress to"));
    assert_eq!(ui.depth(), 2);
    ui.press("right");
    assert_eq!(ui.depth(), 1);
    ui.press("left");
    assert_eq!(ui.depth(), 2);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_menu_taller_than_the_window_still_fits_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.select(&[ALPHA]);
    ui.open_menu(Some(ALPHA), Some(at(100., 600.)), false);
    let bounds = ui.menu_bounds("Item menu");
    assert!(
        bounds.origin.y >= px(0.) && bounds.origin.y + bounds.size.height <= px(700.) + px(1.),
        "{bounds:?}"
    );
}

/// The folder's own grouping is the one ticked, whatever the others have.
#[gpui_kit::test]
fn the_folder_menu_ticks_and_chooses_what_the_folder_is_grouped_by(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    let ticked = |ui: &mut Ui| {
        ui.open_background(at(100., 10.));
        submenu(&ui.nodes(), "Group by")
            .iter()
            .filter_map(|node| match node {
                Node::Item(entry) if entry.check == Some(true) => Some(entry.label.to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(ticked(&mut ui), ["Nothing"]);
    ui.click("Group by");
    ui.click("Size");
    assert_eq!(ticked(&mut ui), ["Size"]);
    let shared = ui.visual.update(|_, cx| crate::state::settings(cx).group_by);
    assert_eq!(shared, glint_model::groups::GroupBy::None);
}

#[gpui_kit::test]
fn the_folder_menus_undo_says_what_the_explorer_would_take_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    ui.open_background(at(100., 10.));
    assert_eq!(
        find(&ui.nodes(), "Undo").map(|e| e.disabled),
        Some(true),
        "nothing to take back yet"
    );
    ui.press("escape");
    let explorer = ui.explorer.clone();
    ui.visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            e.remember_undo(
                explorer::UndoWhat::Copy(2),
                explorer::UndoAction::Recycle(Vec::new()),
                cx,
            );
        });
    });
    ui.open_background(at(100., 10.));
    assert_eq!(
        find(&ui.nodes(), "Undo the copy of 2 items").map(|e| e.disabled),
        Some(false)
    );
    ui.click("Undo the copy of 2 items");
    assert_eq!(ui.logged(), ["Undo"], "Ctrl+Z's own command does it, with its notice");
}

#[gpui_kit::test]
fn the_folder_menus_redo_says_what_the_explorer_would_do_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    let explorer = ui.explorer.clone();
    ui.visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            let action = explorer::UndoAction::Rename {
                path: ALPHA.into(),
                name: "before.txt".into(),
            };
            e.remember_undo(explorer::UndoWhat::Rename("alpha.txt".into()), action, cx);
            e.undo(None, cx).detach();
        });
    });
    ui.visual.run_until_parked();
    ui.open_background(at(100., 10.));
    ui.click("Redo · Renamed to “alpha.txt”");
    assert_eq!(ui.logged(), ["Redo"], "Ctrl+Y's own command does it, with its notice");
}

#[gpui_kit::test]
fn copy_path_copies_or_says_it_could_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    let menus = ui.menus.clone();
    let copy = |ui: &mut Ui| {
        let copy = Task::CopyText {
            text: "C:\\x\\a.txt".into(),
            paths: 1,
        };
        ui.visual.update(|window, cx| {
            menus.update(cx, |host, cx| host.run(Run::Do(copy), 0, at(100., 10.), window, cx));
        });
        ui.frame();
    };
    copy(&mut ui);
    assert_eq!(testing::clipboard_text(&mut ui.visual).as_deref(), Some("C:\\x\\a.txt"));
    assert!(!testing::take_down_not_copied(&mut ui.visual), "copied");
    // With the clipboard held by another program, nothing is copied and a notice says so.
    let _held = testing::held_clipboard(&mut ui.visual, "before");
    copy(&mut ui);
    assert_eq!(testing::clipboard_text(&mut ui.visual).as_deref(), Some("before"));
    assert!(testing::take_down_not_copied(&mut ui.visual));
}

#[gpui_kit::test]
fn a_pin_a_secondary_window_cannot_make_is_said_and_changes_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    let _secondary = ui
        .visual
        .update(|_, cx| testing::secondary_state(cx, AppState::default()));
    let menus = ui.menus.clone();
    let docs = Location::from_path("C:\\x\\docs");
    ui.visual.update(|window, cx| {
        menus.update(cx, |host, cx| {
            host.run(Run::Do(Task::TogglePin(docs)), 0, at(100., 10.), window, cx);
        });
    });
    ui.frame();
    let pinned = ui
        .visual
        .update(|_, cx| crate::persistence::app(cx).map(|app| app.pinned.clone()));
    assert_eq!(pinned, Some(Vec::new()), "nothing was pinned");
    assert_eq!(
        ui.visual.update(|window, cx| window.notifications(cx).len()),
        1,
        "and the window says why"
    );
}

#[gpui_kit::test]
fn properties_without_a_window_to_own_them_say_so_from_every_caller(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &disk(), "C:\\x");
    assert_eq!(ui.visual.update(|window, cx| window.notifications(cx).len()), 0);
    ui.visual
        .update(|window, cx| show_properties(vec![PathBuf::from(ALPHA)], window, cx));
    assert_eq!(
        ui.visual.update(|window, cx| window.notifications(cx).len()),
        1,
        "the notice is shown, not only logged"
    );
}
