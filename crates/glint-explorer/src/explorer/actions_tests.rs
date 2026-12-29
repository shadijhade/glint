//! Headless tests of the menu actions: opening with an app, a new window, showing items, Recent,
//! the wallpaper, rotating, cloud pins, scripts and remotes on demand. They run on the fake disk
//! behind the same `Source` the app uses for glint-core, with Arabic names where a name is shown.

use super::fake::*;
use super::*;
use crate::testing;
use glint_model::location::{Location, Place};
use gpui_kit::{Entity, TestAppContext};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub(super) struct Harness {
    pub explorer: Entity<Explorer>,
    pub disk: FakeDisk,
    pub events: Rc<RefCell<Vec<ExplorerEvent>>>,
}

/// An Arabic folder, an Arabic file and an Arabic script, so every name that is shown is also shown right to left.
const REPORTS: &str = "C:\\a\\تقارير";
const REPORT: &str = "C:\\a\\تقرير.pdf";

pub(super) fn harness(cx: &mut TestAppContext) -> Harness {
    let (explorer, disk, events) = explorer_on_disk(cx);
    fixture(&disk);
    Harness { explorer, disk, events }
}

/// `C:\a` holds folders (one with an Arabic name) and files; the folders hold files, so they have sizes.
fn fixture(disk: &FakeDisk) {
    disk.folder("C:\\", vec![folder("C:\\", "a"), folder("C:\\", "b")]);
    disk.folder(
        "C:\\a",
        vec![
            folder("C:\\a", "sub"),
            folder("C:\\a", "big"),
            folder("C:\\a", "تقارير"),
            file("C:\\a", "one.txt", 10, 10),
            file("C:\\a", "تقرير.pdf", 20, 20),
            file("C:\\a", "pic.jpg", 30, 30),
            file("C:\\a", "أرشيف.zip", 40, 40),
        ],
    );
    disk.folder(
        "C:\\a\\sub",
        vec![file("C:\\a\\sub", "deep.txt", 100, 1), folder("C:\\a\\sub", "inner")],
    );
    disk.folder("C:\\a\\sub\\inner", vec![file("C:\\a\\sub\\inner", "x.bin", 50, 1)]);
    disk.folder("C:\\a\\big", vec![file("C:\\a\\big", "y.bin", 5000, 1)]);
    disk.folder(REPORTS, vec![file(REPORTS, "z.txt", 7, 1)]);
    disk.folder("C:\\b", vec![file("C:\\b", "b1.txt", 1, 1)]);
    disk.folder("C:\\Scripts", vec![]);
}

impl ExplorerRig for Harness {
    fn explorer(&self) -> &Entity<Explorer> {
        &self.explorer
    }
}

impl GoSettles for Harness {}

impl EventRig for Harness {
    fn event_log(&self) -> &Rc<RefCell<Vec<ExplorerEvent>>> {
        &self.events
    }
}

impl Harness {
    /// What the menu actions told the person, in order.
    pub(super) fn said(&self) -> Vec<ActionNotice> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                ExplorerEvent::Action(n) => Some(n),
                _ => None,
            })
            .collect()
    }

    pub(super) fn requests(&self) -> Vec<Request> {
        self.events()
            .into_iter()
            .filter_map(|e| match e {
                ExplorerEvent::Request(r) => Some(r),
                _ => None,
            })
            .collect()
    }

    /// How many times a folder was listed from the disk.
    pub(super) fn listed(&self, path: &str) -> usize {
        self.disk.listed().iter().filter(|p| p.as_str() == path).count()
    }
}

#[gpui_kit::test]
fn a_file_on_disk_opens_with_its_app_and_a_shortcut_to_a_folder_opens_that_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.disk.on_open(REPORT, None);
    h.task(cx, |e, cx| e.open_on_disk(Path::new(REPORT), &OpenHow::Default, cx));
    assert_eq!(h.path(cx), "C:\\a", "the file's app opened it, the tab stayed");
    assert_eq!(h.notices(), []);

    h.disk.on_open("C:\\a\\one.txt", Some("C:\\b"));
    h.task(cx, |e, cx| {
        e.open_on_disk(Path::new("C:\\a\\one.txt"), &OpenHow::Default, cx)
    });
    assert_eq!(h.path(cx), "C:\\b");
}

#[gpui_kit::test]
fn the_editor_and_the_app_picker_open_a_file_and_say_why_when_they_cannot(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.task(cx, |e, cx| {
        e.open_on_disk(Path::new(REPORT), &OpenHow::Editor("C:\\Code\\code.exe".into()), cx)
    });
    h.task(cx, |e, cx| e.open_on_disk(Path::new(REPORT), &OpenHow::Picker, cx));
    assert_eq!(
        h.disk.opened(),
        [
            (PathBuf::from(REPORT), OpenHow::Editor("C:\\Code\\code.exe".into())),
            (PathBuf::from(REPORT), OpenHow::Picker),
        ]
    );
    assert_eq!(h.said(), []);

    h.disk.fail_open_next("The editor isn't there");
    h.task(cx, |e, cx| {
        e.open_on_disk(Path::new(REPORT), &OpenHow::Editor("C:\\gone.exe".into()), cx)
    });
    h.disk.fail_open_next("No picker");
    h.task(cx, |e, cx| e.open_on_disk(Path::new(REPORT), &OpenHow::Picker, cx));
    assert_eq!(
        h.said(),
        [
            ActionNotice::Failed {
                what: ActionFailure::OpenFile,
                message: "The editor isn't there".into()
            },
            ActionNotice::Failed {
                what: ActionFailure::AppPicker,
                message: "No picker".into()
            },
        ]
    );
}

#[gpui_kit::test]
fn open_in_new_window_asks_for_a_window_on_a_folder_and_a_place_that_is_not_one_gets_home(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let reports = Location::from_path(REPORTS);
    h.run(cx, |e, cx| e.open_in_new_window(Some(&reports), cx));
    // Ctrl+N: the folder shown.
    h.run(cx, |e, cx| e.open_in_new_window(None, cx));
    // The Recycle Bin and This PC are not folders a window opens on.
    let bin = Location::Place(Place::RecycleBin);
    h.run(cx, |e, cx| e.open_in_new_window(Some(&bin), cx));
    let home = h.read(cx, Explorer::home_folder);
    assert_eq!(
        h.requests(),
        [
            Request::NewWindow { folder: reports },
            Request::NewWindow {
                folder: Location::from_path("C:\\a")
            },
            Request::NewWindow { folder: home },
        ]
    );
}

#[gpui_kit::test]
fn open_file_location_opens_the_folder_the_item_is_in_with_it_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\b"));
    assert!(h.task(cx, |e, cx| e.reveal_in_app(Path::new(REPORT), cx)));
    assert_eq!(h.path(cx), "C:\\a");
    assert_eq!(
        h.read(cx, |e| e.active_tab().map(|t| t.selection.to_vec())),
        Some(vec![REPORT.into()])
    );
}

#[gpui_kit::test]
fn a_name_with_an_unpaired_surrogate_is_opened_and_shown_by_its_exact_path(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let odd = path_with_unit("C:\\b\\", 0xD800, ".txt");
    h.disk.folder("C:\\b", vec![file_at(&odd, 1, 1)]);
    h.disk.on_open(&odd, None);
    h.task(cx, |e, cx| e.open_on_disk(&odd, &OpenHow::Default, cx));
    assert_eq!(h.notices(), [], "its app was asked for it by its exact path");
    h.task(cx, |e, cx| e.open_on_disk(&odd, &OpenHow::Picker, cx));
    assert_eq!(h.disk.opened(), [(odd.clone(), OpenHow::Picker)]);
    h.task(cx, |e, cx| e.reveal_in_file_explorer(vec![odd.clone()], cx));
    assert_eq!(h.disk.revealed(), [vec![odd.clone()]]);
    assert!(h.task(cx, |e, cx| e.reveal_in_app(&odd, cx)));
    assert_eq!(h.path(cx), "C:\\b");
    assert_eq!(
        h.read(cx, |e| e.active_tab().map(|t| t.selection.to_vec())),
        Some(vec![odd])
    );
}

#[gpui_kit::test]
fn show_in_file_explorer_hands_over_the_items_and_says_when_it_could_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.task(cx, |e, cx| {
        e.reveal_in_file_explorer(vec![PathBuf::from(REPORT), PathBuf::from("C:\\b\\b1.txt")], cx)
    });
    assert_eq!(
        h.disk.revealed(),
        [vec![PathBuf::from(REPORT), PathBuf::from("C:\\b\\b1.txt")]]
    );
    h.disk.fail_action("reveal", "Windows doesn't know the folder");
    h.task(cx, |e, cx| e.reveal_in_file_explorer(vec!["C:\\gone\\x".into()], cx));
    assert_eq!(
        h.said(),
        [ActionNotice::Failed {
            what: ActionFailure::FileExplorer,
            message: "Windows doesn't know the folder".into()
        }]
    );
}

#[gpui_kit::test]
fn remove_from_recent_says_so_and_reads_the_folder_again_even_when_it_fails(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let before = h.listed("C:\\a");
    let paths = vec![REPORT.to_string(), "C:\\a\\one.txt".to_string()];
    h.task(cx, |e, cx| e.forget_recent(paths.clone(), cx));
    assert_eq!(h.disk.forgotten(), std::slice::from_ref(&paths));
    assert_eq!(h.said(), [ActionNotice::TookOutOfRecent { paths }]);
    assert_eq!(h.listed("C:\\a"), before + 1, "the list is read again");

    h.disk.fail_action("forget_recent", "Recent is locked");
    h.task(cx, |e, cx| e.forget_recent(vec![REPORT.into()], cx));
    assert_eq!(
        h.said()[1],
        ActionNotice::Failed {
            what: ActionFailure::Recent,
            message: "Recent is locked".into()
        }
    );
    assert_eq!(h.listed("C:\\a"), before + 2);
}

#[gpui_kit::test]
fn the_source_is_told_whether_recent_files_are_kept_at_the_start_and_when_settings_change_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.folder("shell:Recent", vec![]);
    assert!(h.go(cx, "shell:Recent"));
    let before = h.listed("shell:Recent");
    assert_eq!(h.disk.recent_kept(), [true], "kept unless Settings says otherwise");
    cx.update(|cx| crate::state::update(cx, |s| s.max_history_items = 500));
    cx.run_until_parked();
    assert_eq!(h.disk.recent_kept(), [true], "another setting says nothing about it");
    assert_eq!(h.listed("shell:Recent"), before);
    // Recent on screen is read again each time: it lists something else now.
    cx.update(|cx| crate::state::update(cx, |s| s.recent.keeps = false));
    cx.run_until_parked();
    assert_eq!(h.listed("shell:Recent"), before + 1);
    cx.update(|cx| crate::state::update(cx, |s| s.recent.keeps = true));
    cx.run_until_parked();
    assert_eq!(h.disk.recent_kept(), [true, false, true]);
    assert_eq!(h.listed("shell:Recent"), before + 2);
}

/// Nothing watches Recent: beside the folder that a file is opened from, it is read again each time, whether the file
/// was opened with its app, an editor or a picked app.
#[gpui_kit::test]
fn recent_in_the_other_pane_is_read_again_when_a_file_was_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.folder("shell:Recent", vec![file("C:\\a", "one.txt", 10, 10)]);
    assert!(h.go(cx, "shell:Recent"));
    h.run(cx, Explorer::toggle_dual);
    assert!(h.go(cx, "C:\\a"));
    let shown: Vec<String> = h.read(cx, |e| {
        let tabs = e.visible_tabs().into_iter().filter_map(|id| e.tab(id));
        tabs.map(|tab| tab.location.text().into_owned()).collect()
    });
    assert_eq!(shown, ["shell:Recent", "C:\\a"]);
    let before = h.listed("shell:Recent");
    h.disk.on_open(REPORT, None);
    h.task(cx, |e, cx| e.open_on_disk(Path::new(REPORT), &OpenHow::Default, cx));
    assert_eq!(h.listed("shell:Recent"), before + 1);
    h.task(cx, |e, cx| {
        e.open_on_disk(Path::new(REPORT), &OpenHow::Editor("C:\\Code\\code.exe".into()), cx)
    });
    h.task(cx, |e, cx| e.open_on_disk(Path::new(REPORT), &OpenHow::Picker, cx));
    assert_eq!(h.listed("shell:Recent"), before + 3);
    // What didn't open isn't in it.
    h.disk.fail_open_next("The editor isn't there");
    h.task(cx, |e, cx| {
        e.open_on_disk(Path::new(REPORT), &OpenHow::Editor("C:\\gone.exe".into()), cx)
    });
    assert_eq!(h.listed("shell:Recent"), before + 3);
}

/// A file that is opened from Recent is its first from then on. Its row stays where it was clicked until somebody is
/// back at the window, as its app is in front of it by then.
#[gpui_kit::test]
fn recent_keeps_its_order_while_files_are_opened_from_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.folder("shell:Recent", vec![file("C:\\a", "one.txt", 10, 10)]);
    assert!(h.go(cx, "shell:Recent"));
    let before = h.listed("shell:Recent");
    h.disk.on_open(REPORT, None);
    h.task(cx, |e, cx| e.open_on_disk(Path::new(REPORT), &OpenHow::Default, cx));
    h.task(cx, |e, cx| e.open_on_disk(Path::new(REPORT), &OpenHow::Picker, cx));
    assert_eq!(h.listed("shell:Recent"), before);
    h.run(cx, Explorer::look_again);
    assert_eq!(h.listed("shell:Recent"), before + 1);
}

#[gpui_kit::test]
fn clearing_the_recent_files_gives_what_the_list_held_which_undo_puts_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.disk.folder("shell:Recent", vec![]);
    assert!(h.go(cx, "shell:Recent"));
    h.disk.hold_recent(b"one\ntwo\n");
    let before = h.listed("shell:Recent");
    let counting = h.read(cx, Explorer::count_recent);
    assert_eq!(cx.foreground_executor().block_test(counting), 2);
    let held = h.task(cx, Explorer::clear_recent).unwrap();
    assert_eq!(held, b"one\ntwo\n");
    assert_eq!(h.disk.recent_held(), b"");
    assert_eq!(h.listed("shell:Recent"), before + 1, "Recent is read again");
    // A file was opened since: it stays beside what is put back.
    h.disk.hold_recent(b"three\n");
    h.task(cx, |e, cx| e.restore_recent(held, cx)).unwrap();
    assert_eq!(h.disk.recent_held(), b"three\none\ntwo\n");
    assert_eq!(h.listed("shell:Recent"), before + 2);

    h.disk.fail_action("clear_recent", "The list is in use");
    let failed = h.task(cx, Explorer::clear_recent).unwrap_err();
    assert_eq!(failed.to_string(), "The list is in use");
    assert_eq!(h.disk.recent_held(), b"three\none\ntwo\n", "nothing was cleared");
    h.disk.fail_action("restore_recent", "The disk is full");
    let failed = h
        .task(cx, |e, cx| e.restore_recent(b"four\n".to_vec(), cx))
        .unwrap_err();
    assert_eq!(failed.to_string(), "The disk is full");
    assert_eq!(h.disk.recent_held(), b"three\none\ntwo\n");
}

#[gpui_kit::test]
fn rename_items_in_this_folder_opens_the_batch_rename_with_every_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    h.run(cx, Explorer::batch_rename_folder);
    let wanted: Vec<String> = h.names(cx).iter().map(|n| format!("C:\\a\\{n}")).collect();
    assert_eq!(wanted.len(), 7);
    assert!(
        h.events().contains(&ExplorerEvent::BatchRename(wanted)),
        "every row of the folder, in the order shown"
    );
}

#[gpui_kit::test]
fn rename_items_in_this_folder_says_when_the_folder_is_read_only(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let outer = "C:\\a\\أرشيف.zip";
    h.disk
        .archive_folder(outer, outer, vec![file(outer, "inner.txt", 1, 1)]);
    assert!(h.go(cx, outer));
    h.run(cx, Explorer::batch_rename_folder);
    assert_eq!(h.notices(), [Notice::ReadOnly]);
    assert!(!h.events().iter().any(|e| matches!(e, ExplorerEvent::BatchRename(_))));
}

#[gpui_kit::test]
fn a_picture_becomes_the_desktop_background_or_the_reason_it_could_not_is_told(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    h.task(cx, |e, cx| e.set_wallpaper(Path::new("C:\\a\\صورة.png"), cx));
    assert_eq!(h.disk.wallpapers(), [PathBuf::from("C:\\a\\صورة.png")]);
    h.disk.fail_action("wallpaper", "Windows refused");
    h.task(cx, |e, cx| e.set_wallpaper(Path::new("C:\\a\\pic.jpg"), cx));
    assert_eq!(
        h.said(),
        [
            ActionNotice::WallpaperSet {
                path: "C:\\a\\صورة.png".into()
            },
            ActionNotice::Failed {
                what: ActionFailure::Wallpaper,
                message: "Windows refused".into()
            },
        ]
    );
}

#[gpui_kit::test]
fn rotating_turns_each_picture_says_nothing_when_all_turned_and_reads_the_folder_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let before = h.listed("C:\\a");
    h.task(cx, |e, cx| {
        let paths = vec!["C:\\a\\pic.jpg".into(), "C:\\a\\two.png".into()];
        e.rotate_pictures(paths, QuarterTurn::Clockwise, cx)
    });
    h.task(cx, |e, cx| {
        e.rotate_pictures(vec!["C:\\a\\pic.jpg".into()], QuarterTurn::Counterclockwise, cx)
    });
    assert_eq!(
        h.disk.rotated(),
        [
            (PathBuf::from("C:\\a\\pic.jpg"), QuarterTurn::Clockwise),
            (PathBuf::from("C:\\a\\two.png"), QuarterTurn::Clockwise),
            (PathBuf::from("C:\\a\\pic.jpg"), QuarterTurn::Counterclockwise),
        ]
    );
    assert_eq!(h.said(), []);
    assert_eq!(h.listed("C:\\a"), before + 2);
}

#[gpui_kit::test]
fn pictures_that_would_not_turn_are_told_together_with_the_first_three_reasons(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let before = h.listed("C:\\a");
    let bad = ["C:\\a\\تقرير.jpg", "C:\\a\\b.png", "C:\\a\\c.bmp", "C:\\a\\d.tif"];
    for path in bad {
        h.disk.fail_rotating(path, "Not a picture");
    }
    let mut paths: Vec<PathBuf> = bad.iter().map(PathBuf::from).collect();
    paths.push("C:\\a\\pic.jpg".into());
    h.task(cx, |e, cx| e.rotate_pictures(paths, QuarterTurn::Clockwise, cx));
    assert_eq!(
        h.disk.rotated(),
        [(PathBuf::from("C:\\a\\pic.jpg"), QuarterTurn::Clockwise)],
        "the others went on"
    );
    assert_eq!(
        h.said(),
        [ActionNotice::RotateFailed {
            count: 4,
            detail: "تقرير.jpg: Not a picture\nb.png: Not a picture\nc.bmp: Not a picture".into()
        }]
    );
    assert_eq!(h.listed("C:\\a"), before + 1);
}

#[gpui_kit::test]
fn a_picture_named_with_an_unpaired_surrogate_is_set_turned_and_pinned_by_its_exact_path(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    let odd = path_with_unit("C:\\a\\pic", 0xDC00, ".jpg");
    h.task(cx, |e, cx| e.set_wallpaper(&odd, cx));
    assert_eq!(h.disk.wallpapers(), std::slice::from_ref(&odd));
    h.task(cx, |e, cx| {
        e.rotate_pictures(vec![odd.clone()], QuarterTurn::Clockwise, cx)
    });
    assert_eq!(h.disk.rotated(), [(odd.clone(), QuarterTurn::Clockwise)]);
    h.task(cx, |e, cx| e.cloud_pin(vec![odd.clone()], PinState::Keep, cx));
    assert_eq!(h.disk.pins(), [(vec![odd.clone()], PinState::Keep)]);
    let shown = glint_model::paths::into_text(&odd);
    assert_eq!(
        h.said(),
        [
            ActionNotice::WallpaperSet { path: shown.clone() },
            ActionNotice::CloudPinned {
                state: PinState::Keep,
                paths: vec![shown]
            },
        ],
        "only what is shown is text"
    );
}

#[gpui_kit::test]
fn cloud_pins_are_set_told_and_read_again_and_each_failure_has_its_own_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let h = harness(cx);
    assert!(h.go(cx, "C:\\a"));
    let before = h.listed("C:\\a");
    let paths = vec![PathBuf::from(REPORT)];
    h.task(cx, |e, cx| e.cloud_pin(paths.clone(), PinState::Keep, cx));
    h.task(cx, |e, cx| e.cloud_pin(paths.clone(), PinState::Free, cx));
    h.task(cx, |e, cx| e.cloud_pin(paths.clone(), PinState::Auto, cx));
    assert_eq!(
        h.disk.pins(),
        [
            (paths.clone(), PinState::Keep),
            (paths.clone(), PinState::Free),
            (paths.clone(), PinState::Auto)
        ]
    );
    assert_eq!(
        h.said(),
        [PinState::Keep, PinState::Free, PinState::Auto].map(|state| ActionNotice::CloudPinned {
            state,
            paths: vec![REPORT.to_string()]
        })
    );
    assert_eq!(h.listed("C:\\a"), before + 3);

    h.disk.fail_action("pin", "OneDrive isn't running");
    h.task(cx, |e, cx| e.cloud_pin(paths.clone(), PinState::Free, cx));
    h.disk.fail_action("pin", "OneDrive isn't running");
    h.task(cx, |e, cx| e.cloud_pin(paths.clone(), PinState::Keep, cx));
    let said = h.said();
    assert_eq!(
        said[3..],
        [
            ActionNotice::Failed {
                what: ActionFailure::FreeUpSpace,
                message: "OneDrive isn't running".into()
            },
            ActionNotice::Failed {
                what: ActionFailure::CloudKept,
                message: "OneDrive isn't running".into()
            },
        ]
    );
    assert_eq!(
        h.listed("C:\\a"),
        before + 3,
        "a failure changed nothing, so nothing is read again"
    );
}
