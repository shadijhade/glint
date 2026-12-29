//! Headless tests of `moved.rs`: what Glint renames or moves takes the tabs, pins and the rest along, there and back.

use super::actions_tests::{Harness, harness};
use super::errors::UndoError;
use super::fake::*;
use super::tab::ScrollMemo;
use super::*;
use crate::{persistence, testing};
use glint_core::index::Elsewhere;
use glint_core::queue::{JobKind, JobState, JobView, Made};
use glint_model::location::{Location, Moves};
use glint_model::store::{AppState, SavedSearch, ViewMode};
use gpui_kit::TestAppContext;
use std::path::{Path, PathBuf};

const A: &str = "C:\\a";

fn at(text: &str) -> Location {
    Location::parse(text)
}

/// Pins of `C:\a\sub`, the folder in it and one that is only called alike, with what else is saved of them.
fn saved() -> AppState {
    let sub = "C:\\a\\sub";
    let mut app = AppState {
        pinned: [sub, "C:\\a\\sub\\inner", "C:\\a\\sub2"].map(at).to_vec(),
        saved_searches: vec![SavedSearch {
            query: "x".into(),
            folder: at(sub),
        }],
        ..AppState::default()
    };
    app.pin_names.insert(sub.into(), "Mine".into());
    app.quick_pins.insert(sub.into());
    app
}

/// Where each tab is, with the folders in its Back; then the closed tabs.
fn places(h: &Harness, cx: &TestAppContext) -> Vec<Vec<String>> {
    h.read(cx, |e| {
        let text = |location: &Location| location.text().into_owned();
        let mut tabs: Vec<_> = e.tabs.values().collect();
        tabs.sort_by_key(|tab| tab.id);
        let shown = tabs.iter().map(|tab| {
            let back = tab.back.iter().map(|visit| text(&visit.location));
            std::iter::once(text(&tab.location)).chain(back).collect()
        });
        let closed = e.closed_tabs.iter().flat_map(|closed| &closed.folders);
        shown
            .chain([closed.map(|folder| text(&folder.location)).collect()])
            .collect()
    })
}

/// Back asks the disk for what it brings back, which isn't there under the name it had.
#[gpui_kit::test]
fn results_left_behind_have_the_new_name_of_what_was_renamed_since(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, A));
    h.task(cx, |e, cx| e.run_find("deep", &Wider::default(), cx));
    let deep = Path::new("C:\\a\\sub\\deep.txt");
    h.run(cx, |e, cx| e.select_only(Some(deep), cx));
    assert!(h.go(cx, "C:\\a\\sub"));
    h.run(cx, |e, cx| e.begin_rename(Some(deep), cx));
    assert!(h.task(cx, |e, cx| e.commit_rename("deeper.txt", cx)));
    assert!(h.task(cx, Explorer::go_back));
    cx.run_until_parked();
    assert_eq!(h.names(cx), ["deeper.txt"]);
    assert_eq!(h.selected(cx), ["deeper.txt"]);
}

#[gpui_kit::test]
fn a_renamed_folder_takes_its_tabs_pins_and_view_along_and_back_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    cx.update(|cx| persistence::init_with(cx, saved()));
    let kept = persistence_of(cx);
    // One pane deep in it, with a tab there that is closed and one that isn't in front.
    assert!(h.go(cx, "C:\\a\\sub") && h.go(cx, "C:\\a\\sub\\inner"));
    h.run(cx, |e, cx| {
        let id = e.active_tab_id();
        e.update_tab(id, |tab| {
            tab.scroll = Some(ScrollMemo {
                key: "dir:C:\\a\\sub\\inner:grid".into(),
                top: 40.0,
            });
        });
        e.set_view(ViewMode::Grid, Some(id), cx);
        e.new_tab(Some(at("C:\\a\\sub")), cx);
    });
    h.run(cx, |e, cx| {
        e.close_tab(None, cx);
        e.open_in_new_tab(at("c:\\A\\SUB\\inner"), cx);
        e.toggle_dual(cx);
    });
    assert!(h.go(cx, A));
    let before = places(&h, cx);
    let visits = |h: &Harness, cx: &TestAppContext| -> Vec<Location> {
        h.read(cx, |e| e.memory().visits().map(|(folder, _)| folder).collect())
    };
    let visited = visits(&h, cx);

    h.run(cx, |e, cx| e.begin_rename(Some("C:\\a\\sub".as_ref()), cx));
    assert!(h.task(cx, |e, cx| e.commit_rename("new", cx)));
    let there: Vec<Vec<String>> = before
        .iter()
        .map(|tab| {
            let there = tab.iter().map(|path| path.replace("C:\\a\\sub", "C:\\a\\new"));
            there.map(|path| path.replace("c:\\A\\SUB", "C:\\a\\new")).collect()
        })
        .collect();
    assert_ne!(there, before);
    assert_eq!(places(&h, cx), there);
    assert_eq!(h.notices(), [], "nobody is told that a folder is gone");
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    assert_eq!(
        (h.path(cx), h.names(cx)),
        ("C:\\a\\new\\inner".into(), vec!["x.bin".into()])
    );
    let item = h.read(cx, |e| e.active_tab().unwrap().rows.iter().next().unwrap().path.clone());
    assert_eq!(item, Path::new("C:\\a\\new\\inner\\x.bin"), "it is read where it is");
    let scrolled = h.read(cx, |e| e.active_tab().unwrap().scroll.clone().unwrap().key);
    assert_eq!(scrolled, "dir:C:\\a\\new\\inner:grid");
    cx.update(|cx| {
        let app = persistence::app(cx).unwrap();
        assert_eq!(app.pinned, ["C:\\a\\new", "C:\\a\\new\\inner", "C:\\a\\sub2"].map(at));
        assert_eq!(app.pin_names["C:\\a\\new"], "Mine");
        assert!(app.quick_pins.contains("C:\\a\\new"));
        assert_eq!(app.saved_searches[0].folder, at("C:\\a\\new"));
    });
    assert!(visits(&h, cx).contains(&at("C:\\a\\new\\inner")));
    assert!(!visits(&h, cx).contains(&at("C:\\a\\sub\\inner")));

    h.task(cx, |e, cx| e.undo(None, cx));
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    assert_eq!(
        (h.path(cx), h.names(cx)),
        ("C:\\a\\sub\\inner".into(), vec!["x.bin".into()])
    );
    assert_eq!(h.notices(), []);
    assert_eq!(persistence_of(cx), kept);
    assert_eq!(visits(&h, cx), visited);
}

/// The pins and saved searches as they are saved.
fn persistence_of(cx: &mut TestAppContext) -> AppState {
    cx.update(|cx| {
        let app = persistence::app(cx).unwrap();
        AppState {
            pinned: app.pinned.clone(),
            pin_names: app.pin_names.clone(),
            quick_pins: app.quick_pins.clone(),
            saved_searches: app.saved_searches.clone(),
            ..AppState::default()
        }
    })
}

#[gpui_kit::test]
fn what_left_with_the_copy_queue_is_followed_and_what_is_only_called_alike_is_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a\\sub\\inner"));
    h.run(cx, Explorer::toggle_dual);
    h.disk
        .folder("C:\\a\\sub2", vec![file("C:\\a\\sub2", "other.txt", 1, 1)]);
    assert!(h.go(cx, "C:\\a\\sub2"));
    let says = |cx: &mut TestAppContext, state, made, went| {
        let job = JobView {
            id: 8,
            kind: JobKind::Move,
            sources: ["C:\\a\\sub".to_owned()].into(),
            dest: "C:\\b".into(),
            state,
            made,
            went,
            ..JobView::default()
        };
        cx.update(|cx| crate::core_bridge::emit(cx, crate::core_bridge::CoreEvent::CopyQueue(vec![job])));
        cx.run_until_parked();
    };
    says(cx, JobState::Copying, Vec::new(), Vec::new());
    h.disk.folder("C:\\b\\sub", vec![folder("C:\\b\\sub", "inner")]);
    h.disk
        .folder("C:\\b\\sub\\inner", vec![file("C:\\b\\sub\\inner", "x.bin", 50, 1)]);
    let made = Made {
        from: "C:\\a\\sub".into(),
        to: "C:\\b\\sub".into(),
    };
    // A file in it couldn't go.
    says(cx, JobState::Done, vec![made.clone()], Vec::new());
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    assert_eq!(h.path(cx), "C:\\a\\sub\\inner");
    h.run(cx, |e, cx| e.focus_pane(1, cx));
    says(cx, JobState::Copying, Vec::new(), Vec::new());
    // It went, and the job waits for an answer about the next item. Its folders are looked at again meanwhile.
    says(cx, JobState::Asking, Vec::new(), vec![made.clone()]);
    h.disk.remove("C:\\a\\sub\\inner");
    let stale = crate::core_bridge::CoreEvent::DirStale("c:\\a\\sub\\inner".into());
    cx.update(|cx| crate::core_bridge::emit(cx, stale));
    cx.run_until_parked();
    says(cx, JobState::Done, vec![made], Vec::new());
    assert_eq!(h.path(cx), "C:\\a\\sub2");
    h.run(cx, |e, cx| e.focus_pane(0, cx));
    assert_eq!(
        (h.path(cx), h.names(cx)),
        ("C:\\b\\sub\\inner".into(), vec!["x.bin".into()])
    );
}

/// Of a folder that goes into one of its name, Windows tells what was in it and not the folder.
#[gpui_kit::test]
fn a_folder_that_became_one_with_another_is_followed_once_nothing_is_left_of_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    cx.update(|cx| persistence::init_with(cx, saved()));
    h.disk.folder("C:\\b", vec![folder("C:\\b", "sub")]);
    h.disk.folder("C:\\b\\sub", vec![file("C:\\b\\sub", "old.txt", 1, 1)]);
    assert!(h.go(cx, "C:\\a\\sub"));
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, A));
    let mut goes = |in_use: &str| {
        h.disk.set_in_use(in_use);
        // What is in it goes with it, also when it was asked for too.
        let op = FileOp::Move {
            sources: vec!["C:\\a\\sub".into(), "C:\\a\\sub\\inner".into()],
            dest: "C:\\b".into(),
        };
        h.task(cx, |_, cx| Explorer::file_op(op, cx))
            .expect("the fake disk moves it");
        cx.run_until_parked();
        let pinned = cx.update(|cx| persistence::app(cx).unwrap().pinned[0].text().into_owned());
        let tab = h.read(cx, |e| e.pane_tab(0).unwrap().location.text().into_owned());
        (tab, pinned, h.names(cx).contains(&"sub".into()))
    };
    let (there, here) = ("C:\\b\\sub".to_owned(), "C:\\a\\sub".to_owned());
    // A file that is in use stays, and the folder with it.
    assert_eq!(goes("C:\\a\\sub\\deep.txt"), (here.clone(), here, true));
    assert_eq!(goes(""), (there.clone(), there, false));
    assert_eq!(h.notices(), [], "nobody is told that a folder is gone");
}

/// What another program moved is found where instant search says, wherever its old place is opened, and going there puts
/// its pins right.
#[gpui_kit::test]
fn a_folder_that_another_program_moved_is_found_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    cx.update(|cx| persistence::init_with(cx, saved()));
    let (was, now) = ("C:\\a\\sub", "C:\\b\\there");
    assert!(h.go(cx, was) && h.go(cx, "C:\\b"));
    h.disk.folder(A, vec![file(A, "one.txt", 1, 1)]);
    h.disk.remove(was);
    h.disk.folder("C:\\b", vec![folder("C:\\b", "there")]);
    h.disk.folder(now, vec![folder(now, "inner")]);
    h.disk.folder("C:\\b\\there\\inner", vec![]);
    h.disk.on_resolve("C:\\b\\there\\inner", "C:\\b\\there\\inner", true);
    let tab = h.read(cx, Explorer::active_tab_id);
    let found = |path: &str, now: Option<&str>| Notice::Elsewhere {
        path: path.into(),
        tab,
        elsewhere: Elsewhere {
            item: was.into(),
            now: now.map(PathBuf::from),
        },
    };

    // Nobody knows where it is.
    let told = |h: &Harness| h.notices().last().cloned();
    assert!(!h.go(cx, was));
    cx.run_until_parked();
    assert!(matches!(told(&h), Some(Notice::CannotOpen { .. })));

    h.disk.set_elsewhere(was, Some(now));
    // A pin of it, Back, a tab that is open in it, and a path that somebody types.
    assert!(!h.go(cx, was));
    cx.run_until_parked();
    assert_eq!(told(&h), Some(found(was, Some(now))));
    h.task(cx, Explorer::go_back);
    cx.run_until_parked();
    assert_eq!(told(&h), Some(found(was, Some(now))));
    let inner = "C:\\a\\sub\\inner";
    assert!(!h.task(cx, |e, cx| e.go_to(inner, cx)));
    cx.run_until_parked();
    assert_eq!(told(&h), Some(found(inner, Some(now))));

    let elsewhere = Elsewhere {
        item: was.into(),
        now: Some(now.into()),
    };
    // It opens where it wasn't found, and not in the pane that the keyboard is in now.
    h.run(cx, Explorer::toggle_dual);
    assert!(h.task(cx, |e, cx| e.go_after(tab, inner, &elsewhere, cx)));
    assert_eq!(h.read(cx, Explorer::active_tab_id), tab);
    assert_eq!(h.path(cx), "C:\\b\\there\\inner");
    let pinned = cx.update(|cx| persistence::app(cx).unwrap().pinned.clone());
    assert_eq!(pinned, [now, "C:\\b\\there\\inner", "C:\\a\\sub2"].map(at));

    // In the Recycle Bin it isn't opened, and its pins stay.
    let binned = Elsewhere { now: None, ..elsewhere };
    assert!(h.task(cx, |e, cx| e.go_after(tab, now, &binned, cx)));
    assert_eq!(h.path(cx), "shell:RecycleBinFolder");
    assert_eq!(cx.update(|cx| persistence::app(cx).unwrap().pinned.clone()), pinned);
}

/// With Undo the folder is there again, and so are its pins and tabs. Where the other one was known as well, nobody can tell
/// which of them is whose.
#[gpui_kit::test]
fn undo_takes_back_what_went_along_with_a_folder_that_became_one_with_another(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    cx.update(|cx| persistence::init_with(cx, saved()));
    let (here, there) = ("C:\\a\\sub", "C:\\b\\sub");
    h.disk.folder("C:\\b", vec![folder("C:\\b", "sub")]);
    h.disk.folder(there, vec![file(there, "old.txt", 1, 1)]);
    for was_known in [false, true] {
        if was_known {
            cx.update(|cx| persistence::update_app(cx, |app| app.pinned.push(at(there))));
        }
        assert!(h.go(cx, here));
        let op = FileOp::Move {
            sources: vec![here.into()],
            dest: "C:\\b".into(),
        };
        h.task(cx, |_, cx| Explorer::file_op(op, cx))
            .expect("the fake disk moves it");
        let places = |cx: &mut TestAppContext| {
            cx.run_until_parked();
            let pinned = cx.update(|cx| persistence::app(cx).unwrap().pinned[0].text().into_owned());
            [pinned, h.path(cx)]
        };
        assert_eq!(places(cx), [there, there]);
        h.task(cx, |e, cx| e.undo(None, cx));
        let then = if was_known { there } else { here };
        assert_eq!(places(cx), [then, then], "known: {was_known}");
    }
}

/// Glint's list of recent files has a renamed file by the name it has now, and Recent on screen is read again.
#[gpui_kit::test]
fn the_recent_files_are_told_what_was_renamed_or_moved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.folder("shell:Recent", vec![file(A, "pic.jpg", 30, 30)]);
    assert!(h.go(cx, "shell:Recent"));
    let before = h.listed("shell:Recent");
    let moves = Moves::from_iter([("C:\\a\\pic.jpg", "C:\\a\\new.jpg")]);
    h.run(cx, |e, cx| e.take_along(&moves, cx));
    assert_eq!(h.disk.recent_followed(), std::slice::from_ref(&moves));
    assert_eq!(h.listed("shell:Recent"), before + 1);
    // Nothing moved, nothing to tell.
    h.run(cx, |e, cx| e.take_along(&Moves::default(), cx));
    assert_eq!(h.disk.recent_followed(), [moves]);
    assert_eq!(h.listed("shell:Recent"), before + 1);
}

/// Back selects what was selected, by the name it has now: in its folder, and where items of many folders are.
#[gpui_kit::test]
fn what_was_selected_before_is_followed_in_every_place(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.folder("shell:Gallery", vec![file(A, "pic.jpg", 30, 30)]);
    for (place, words) in [(A, None), ("C:\\", Some("pic")), ("shell:Gallery", None)] {
        assert!(h.go(cx, place));
        if let Some(words) = words {
            h.task(cx, |e, cx| e.run_find(words, &Wider::default(), cx));
        }
        h.run(cx, |e, cx| e.select_only(Some(Path::new("C:\\a\\pic.jpg")), cx));
    }
    assert!(h.go(cx, "C:\\b"));
    h.run(cx, |e, cx| {
        e.take_along(&Moves::from_iter([("C:\\a\\pic.jpg", "C:\\a\\new.jpg")]), cx);
    });
    let selected: Vec<_> = h.read(cx, |e| {
        let back = &e.active_tab().unwrap().back;
        let paths = back.iter().flat_map(|visit| visit.selection.iter());
        paths.map(Path::to_path_buf).collect()
    });
    // In the drive the folder that it came from was selected, before the search.
    let picture = Path::new("C:\\a\\new.jpg");
    assert_eq!(selected, [picture, Path::new(A), picture, picture]);
}

#[gpui_kit::test]
fn an_open_archive_is_watched_where_its_folder_is_now(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let zip = |place: &str| {
        let zip = format!("{place}\\pack.zip");
        h.disk.archive_folder(&zip, &zip, vec![folder(&zip, "docs")]);
        zip
    };
    assert!(h.go(cx, &zip("C:\\a\\sub")));
    assert_eq!(h.disk.watched(), [Path::new("C:\\a\\sub")]);
    let there = zip("C:\\a\\new");
    h.run(cx, |e, cx| {
        e.take_along(&Moves::from_iter([("C:\\a\\sub", "C:\\a\\new")]), cx);
    });
    assert_eq!((h.path(cx), h.notices()), (there, vec![]));
    assert_eq!(h.disk.watched(), [Path::new("C:\\a\\new")]);
}

#[gpui_kit::test]
fn a_batch_rename_and_its_undo_are_followed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let runner = cx.update(FakeUndoRunner::install);
    assert!(h.go(cx, "C:\\a\\sub"));
    // The two change names.
    let pair = |from: &str, to: &str| BatchPair {
        from: from.into(),
        to: to.into(),
    };
    let back = UndoAction::RenameBatch(vec![pair("C:\\a\\big", "C:\\a\\sub"), pair("C:\\a\\sub", "C:\\a\\big")]);
    h.run(cx, |e, cx| e.remember_undo(UndoWhat::BatchRename(2), back, cx));
    assert_eq!(h.path(cx), "C:\\a\\big");
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!((h.path(cx).as_str(), runner.renamed().len()), ("C:\\a\\sub", 1));

    // One that fails renamed nothing.
    let back = UndoAction::RenameBatch(vec![pair("C:\\a\\sub", "C:\\a\\big")]);
    *runner.fail.lock().unwrap() = Some(UndoError::WindowClosed);
    h.run(cx, |e, cx| e.remember_undo(UndoWhat::BatchRename(1), back, cx));
    h.task(cx, |e, cx| e.undo(None, cx));
    assert_eq!(h.path(cx), "C:\\a\\sub");
}
