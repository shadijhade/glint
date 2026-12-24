//! The list of folders that what is selected goes to.

use super::commands::{OtherTab, OtherTabIs, Sending};
use super::*;
use crate::explorer::{JobKind, TabId};
use std::path::PathBuf;

const README: &str = "C:\\Users\\me\\readme.txt";

#[test]
fn only_folders_that_can_take_the_items_are_offered() {
    let _guard = testing::lock();
    let project = "C:\\work\\project";
    let zip = Location::parse("C:\\old\\files.zip\\in");
    let visit = Visit { count: 1, last: NOW };
    let mut inputs = Inputs {
        other_pane: Some(Location::from_path("E:\\pane")),
        other_tabs: vec![OtherTab {
            id: TabId(2),
            name: "tab".into(),
            place: Location::from_path("E:\\tab"),
            is_folder: true,
            is: OtherTabIs::Open,
        }],
        selected: vec![project.into(), "C:\\work\\a.txt".into()],
        ..inputs()
    };
    inputs.selection.chosen = true;
    for inside in [
        Location::from_path("C:\\work\\project\\src"),
        Location::from_path("C:\\work"),
        zip,
    ] {
        inputs.visits.push((inside, visit));
    }
    let offered = |inputs: &Inputs| {
        let sending = Sending::of(inputs).expect("something is selected");
        let mut found = sending.results(&sending.folders(inputs), "");
        found.sort_by(|a, b| a.id.cmp(&b.id));
        let found = found.into_iter().map(|row| row.id.replace("folder:", ""));
        (sending.kind, found.collect::<Vec<_>>())
    };
    let everywhere_else = [
        "c:\\",
        "c:\\old\\archive",
        "c:\\users\\me\\documents",
        "c:\\users\\me\\downloads",
        "d:\\photos",
        "e:\\pane",
        "e:\\tab",
    ];
    assert_eq!(
        offered(&inputs),
        (JobKind::Move, everywhere_else.map(Into::into).into())
    );
    // A folder that some of them are in takes the others.
    inputs.selected.push("D:\\x.txt".into());
    let (_, folders) = offered(&inputs);
    assert!(folders.contains(&"c:\\work".into()) && !folders.contains(&"c:\\work\\project\\src".into()));
    // Out of an archive things are only copied, and nothing goes out of the Recycle Bin or a program's dialog.
    inputs.listing.in_archive = true;
    assert_eq!(offered(&inputs).0, JobKind::Copy);
    inputs.in_dialog = true;
    assert!(Sending::of(&inputs).is_none());
    inputs.in_dialog = false;
    inputs.path = Location::Place(Place::RecycleBin);
    assert!(Sending::of(&inputs).is_none());
}

/// A path that starts from no folder would be looked for where Glint runs, not in the folder on screen.
#[test]
fn a_typed_path_is_offered_when_it_is_a_whole_one() {
    let _guard = testing::lock();
    let mut inputs = inputs();
    inputs.selected = vec![README.into()];
    inputs.selection.chosen = true;
    let sending = Sending::of(&inputs).expect("something is selected");
    let typed = |text: &str| sending.results(&[], text).first().map(|row| row.label.to_string());
    for path in ["D:\\new", "d:/new", "d:", "\\\\nas\\share", "~", "%APPDATA%\\x"] {
        assert_eq!(typed(path).as_deref(), Some(path));
    }
    assert_eq!(typed("\"D:\\my files\"").as_deref(), Some("D:\\my files"));
    for path in ["..\\", "../up", ".\\sub", "d:sub", "C:\\Users\\me", "C:\\a.zip"] {
        assert_eq!(typed(path), None, "{path}");
    }
}

impl World {
    /// A window with readme.txt selected, and its disk.
    fn with_readme(cx: &mut TestAppContext) -> World {
        let mut w = world(cx);
        let explorer = w.explorer.clone();
        explorer.update(&mut w.cx, |e, cx| e.select_only(Some(&PathBuf::from(README)), cx));
        w
    }

    /// Whether the folder shown has readme.txt.
    fn has_readme(&mut self) -> bool {
        self.explorer.read_with(&self.cx, |e, _| {
            let rows = e.active_tab().map(|tab| tab.rows.clone()).unwrap_or_default();
            rows.iter().any(|row| row.name == "readme.txt")
        })
    }
}

#[gpui_kit::test]
fn the_command_turns_the_list_into_folders_and_enter_moves_there_while_the_tab_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::with_readme(cx);
    w.open();
    w.type_text("move or copy to a");
    assert_eq!(w.results()[0], "Move or copy to a folder");
    w.press("enter");
    assert!(w.is_open());
    assert_eq!(w.role_of("Move 1 item to…"), Some(Role::TextInput));
    assert!(w.has("Enter moves them, Ctrl+Enter copies them"));
    let all = w.palette().read_with(&w.cx, |p, _| p.results.clone());
    assert!(!all.is_empty() && all.iter().all(|row| row.kind == Kind::Folder));
    w.type_text("doc");
    assert_eq!(w.results(), ["Documents"]);
    w.press("enter");
    assert!(!w.is_open());
    w.settle(|w| !w.has_readme());
    assert_eq!(w.path(), HOME);
    assert!(w.explorer.read_with(&w.cx, |e, _| e.next_undo().is_some()));
}

#[gpui_kit::test]
fn ctrl_enter_copies_to_a_typed_path_and_escape_leaves_everything(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = World::with_readme(cx);
    w.cx.update(send_selection);
    w.cx.run_until_parked();
    w.press("escape");
    assert!(!w.is_open());
    w.cx.update(send_selection);
    w.cx.run_until_parked();
    w.type_text(DOCUMENTS);
    assert_eq!(w.results()[0], DOCUMENTS);
    w.press("ctrl-enter");
    w.settle(|w| w.explorer.read_with(&w.cx, |e, _| e.next_undo().is_some()));
    assert!(w.has_readme(), "it is still here");
    w.explorer.clone().update(&mut w.cx, |e, cx| {
        e.navigate(Location::from_path(DOCUMENTS), NavOptions::default(), cx);
    });
    w.settle(|w| w.path() == DOCUMENTS);
    w.settle(World::has_readme);
}

#[gpui_kit::test]
fn with_nothing_selected_there_is_nothing_to_send(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.cx.update(send_selection);
    w.cx.run_until_parked();
    assert!(!w.is_open());
}
