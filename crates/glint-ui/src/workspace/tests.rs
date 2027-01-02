//! Tests of the main window.
#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]

use super::chrome::{MarkItem, bar_start_width, dragged_preview_width};
use super::commands::unblock_failure;
use super::{SIDEBAR, SIDEBAR_START, Workspace};
use crate::components::command_bar::compare_pair;
use crate::components::copy_queue::CopyQueue;
use crate::components::disk_usage;
use crate::components::file_grid::{FileGrid, FileGridEvent};
use crate::components::hop;
use crate::components::menus::{MenuEvent, Node};
use crate::components::palette;
use crate::components::preview;
use crate::components::settings::tests::{click, go_to};
use crate::components::shown::{Shown, choose_view, shown_in};
use crate::components::sidebar::SidebarEvent;
use crate::components::status_bar::index::{self, IndexError, IndexModel, IndexState, shared_model};
use crate::components::time_machine::{self, TimeMachineEvent};
use crate::dialogs::plugin::market;
use crate::dialogs::versions;
use crate::explorer::{self, Explorer, ExplorerEvent, JobKind, OpNotice};
use crate::kit::prelude::*;
use crate::platform::dragdrop::{DragEnd, DropEffect};
use crate::platform::pickers::{self, PickerError};
use crate::platform::secondary;
use crate::{a11y_tests, actions, aware, core_bridge, state, t, theme};
use glint_model::aware::Clip;
use glint_model::entries::{FileEntry, Sort, SortKey};
use glint_model::location::{Location, Place};
use glint_model::paths::{GALLERY, into_text};
use glint_model::sidebar::{SidebarPart, SidebarSection};
use glint_model::store::{AppState, FolderViewPatch, SavedSearch, Session, SessionPane, ViewMode};

use crate::explorer::fake::{FakeDisk, file, file_at, folder, path_with_unit};
use crate::testing::{self, Board, Scratch, bounds_of, on_letter, role_of};
use async_channel::RecvError;
use gpui_kit::test::{TestEventExt as _, TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext, WindowVisibility};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, PoisonError};

fn open(cx: &mut TestAppContext, rtl: bool) -> VisualTestContext {
    open_workspace(cx, rtl).0
}

/// A folder name long enough that two of them, one in the other, don't fit the address field.
const DEEP: &str = "a folder with a name that goes on for quite a while, 2026 edition";

fn open_workspace(cx: &mut TestAppContext, rtl: bool) -> (VisualTestContext, Entity<Workspace>) {
    open_workspace_on(cx, rtl, |_| ())
}

/// [`open_workspace`], with the disk prepared further before the explorer reads it.
fn open_workspace_on(
    cx: &mut TestAppContext,
    rtl: bool,
    prepare: impl FnOnce(&FakeDisk),
) -> (VisualTestContext, Entity<Workspace>) {
    let disk = FakeDisk::new();
    prepare(&disk);
    disk.folder(
        "C:\\Work",
        vec![
            folder("C:\\Work", "src"),
            file("C:\\Work", "notes.txt", 120, 0),
            file("C:\\Work", "todo.txt", 80, 0),
        ],
    );
    disk.folder(
        "C:\\Work\\src",
        vec![folder("C:\\Work\\src", DEEP), file("C:\\Work\\src", "main.rs", 10, 0)],
    );
    // Folders with long names, one in the other: a path longer than the bar.
    let deep = format!("C:\\Work\\src\\{DEEP}");
    disk.folder(&deep, vec![folder(&deep, DEEP)]);
    disk.folder(&format!("{deep}\\{DEEP}"), Vec::new());
    disk.archive_folder(
        "C:\\Work\\pack.zip",
        "C:\\Work\\pack.zip",
        vec![file("C:\\Work\\pack.zip", "inner.txt", 5, 0)],
    );
    cx.update(|cx| {
        testing::init(cx);
        explorer::init_with(cx, disk.source());
    });
    // After init, which starts every test in English.
    testing::set_rtl(rtl);
    let (mut visual, workspace) = testing::open_window(cx, |window, cx| cx.new(|cx| Workspace::new(window, cx)));
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.init_explorer(
                vec![explorer::LaunchTarget {
                    path: Location::from_path("C:\\Work"),
                    select: None,
                }],
                cx,
            )
            .detach();
        });
    });
    visual.run_until_parked();
    (visual, workspace)
}

#[gpui_kit::test]
fn the_window_holds_the_views_and_the_marks_menu_opens_the_shortcuts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    assert_eq!(role_of(&mut visual, "Address bar"), Some(Role::Group));
    assert_eq!(role_of(&mut visual, "Commands"), Some(Role::Toolbar));
    assert_eq!(role_of(&mut visual, "Places"), Some(Role::Navigation));
    assert_eq!(role_of(&mut visual, "Files"), Some(Role::ListBox));
    assert_eq!(role_of(&mut visual, "Status bar"), Some(Role::Status));
    for icon_only in [
        "Back (Alt+Left)",
        "Forward (Alt+Right)",
        "Up (Alt+Up)",
        "New tab",
        "Glint: settings and more",
    ] {
        assert_eq!(role_of(&mut visual, icon_only), Some(Role::Button), "{icon_only}");
    }
    // The folder opened at start is in the list.
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find_by_label("notes.txt").is_some(),
            "the list shows the folder's files"
        );
    });
    // English reads left to right: the sidebar before the files.
    assert!(bounds_of(&mut visual, "sidebar").origin.x < bounds_of(&mut visual, "content").origin.x);

    // The rail holds the tabs over the places, and the dock is the foot of the sheet, under the files.
    let (tabs, places) = (bounds_of(&mut visual, "tablist-0"), bounds_of(&mut visual, "places"));
    assert!(tabs.origin.y + tabs.size.height <= places.origin.y + px(1.));
    let (dock, sheet) = (bounds_of(&mut visual, "dock"), bounds_of(&mut visual, "content"));
    assert!(dock.origin.y > sheet.origin.y && dock.origin.x >= sheet.origin.x);
    let island = bounds_of(&mut visual, "command-bar");
    assert!(island.origin.y >= dock.origin.y && island.origin.x > dock.origin.x);

    // The mark opens the app's menu; the shortcut sheet is in it.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("glint-mark", cx);
    });
    visual.run_until_parked();
    for item in ["Settings", "Command palette", "Keyboard shortcuts", "New window"] {
        // The sidebar has a button for Settings too.
        let is_there = visual.update(|window, cx| {
            window.render_frame(cx);
            let named = window.find_all_by_label(item);
            named.iter().any(|named| named.role() == Some(Role::MenuItem))
        });
        assert!(is_there, "{item} is in the mark's menu");
    }
    let item = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("Keyboard shortcuts").bounds().center()
    });
    visual.simulate_click(item, Modifiers::default());
    visual.run_until_parked();
    visual.update(|window, cx| assert!(window.has_active_dialog(cx)));
}

/// The open copy queue lists what didn't go itself.
#[gpui_kit::test]
fn a_notice_says_what_didnt_copy_only_while_the_copy_queue_is_closed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let say = |visual: &mut VisualTestContext, event: ExplorerEvent| {
        visual.update(|_, cx| explorer::explorer(cx).update(cx, |_, cx| cx.emit(event)));
        visual.run_until_parked();
        visual.update(|window, cx| window.notifications(cx).len())
    };
    let failed = || {
        ExplorerEvent::Operation(OpNotice::QueueErrors {
            kind: JobKind::Copy,
            not_done: 1,
            marks_left: 0,
            detail: "notes.txt: In use".into(),
        })
    };
    let before = say(&mut visual, ExplorerEvent::QueueOpened);
    assert_eq!(say(&mut visual, failed()), before);
    // The gallery has the whole window, and the queue isn't in it.
    visual.dispatch_action(actions::OpenThemes);
    settle(&mut visual);
    assert_eq!(say(&mut visual, failed()), before + 1);
    visual.dispatch_action(actions::OpenThemes);
    settle(&mut visual);
    assert_eq!(say(&mut visual, failed()), before + 1);
    let queue = workspace.read_with(&visual, |workspace, _| workspace.queue.clone());
    queue.update(&mut visual, CopyQueue::hide);
    assert_eq!(say(&mut visual, failed()), before + 2);
}

#[gpui_kit::test]
fn the_about_cards_shortcuts_row_opens_the_sheet(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    // Settings reads the saved state and changes it.
    visual.update(|_, cx| crate::persistence::init_with(cx, AppState::default()));
    visual.update(|window, cx| {
        workspace.update(cx, |_, cx| Workspace::open_settings_at(Some("about"), window, cx));
    });
    settle(&mut visual);
    visual.update(|window, cx| assert!(window.has_active_dialog(cx), "Settings is up"));
    go_to(&mut visual, "about");
    click(&mut visual, "settings-button-about-shortcuts");
    settle(&mut visual);
    // Settings went first, and what is up now is the shortcuts sheet itself.
    assert_eq!(role_of(&mut visual, "Keyboard shortcuts"), Some(Role::Group));
    assert_eq!(
        role_of(&mut visual, "Ctrl+Shift+R: Rename several, with find and replace"),
        Some(Role::Group)
    );
    assert_eq!(
        role_of(&mut visual, "F2: Rename (several selected: all at once)"),
        Some(Role::Group)
    );
}

#[test]
fn each_row_of_the_marks_menu_hands_back_its_own_item() {
    let picked: Vec<Option<MarkItem>> = Workspace::mark_nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Item(entry) => Some(entry.run.picked::<MarkItem>().copied()),
            _ => None,
        })
        .collect();
    assert_eq!(
        picked,
        [
            Some(MarkItem::Settings),
            Some(MarkItem::Themes),
            Some(MarkItem::Plugins),
            Some(MarkItem::Studio),
            Some(MarkItem::Palette),
            Some(MarkItem::Shortcuts),
            Some(MarkItem::NewWindow)
        ]
    );
}

#[gpui_kit::test]
fn a_long_path_gives_way_to_the_window_and_never_pushes_its_buttons_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let (mut visual, _) = open_workspace(cx, rtl);
        let deep = format!("C:\\Work\\src\\{DEEP}\\{DEEP}");
        visual.update(|_, cx| {
            explorer::explorer(cx).update(cx, |e, cx| {
                e.navigate(Location::from_path(deep), explorer::NavOptions::default(), cx);
            });
        });
        visual.simulate_resize(size(px(900.), px(640.)));
        for _ in 0..6 {
            visual.update(TestWindowExt::render_frame);
            visual.run_until_parked();
        }
        let width = visual.update(|window, _| window.viewport_size().width);
        let (bar, mark) = (
            bounds_of(&mut visual, "address-bar"),
            bounds_of(&mut visual, "glint-mark"),
        );
        // The bar and the mark are inside the window, with room left for the window's own three buttons.
        assert!(
            bar.origin.x >= px(0.) && bar.right() <= width - px(100.),
            "rtl {rtl}: {bar:?} in {width:?}"
        );
        assert!(
            mark.origin.x >= px(0.) && mark.right() <= width,
            "rtl {rtl}: {mark:?} in {width:?}"
        );
        // And the field still has room to show where you are.
        let field = bounds_of(&mut visual, "address-omni");
        assert!(field.size.width > px(300.), "rtl {rtl}: {field:?}");
        testing::set_rtl(false);
    }
}

#[test]
fn the_bars_start_reaches_the_rails_edge_and_gives_way_in_a_narrow_window() {
    // As far as the rail's edge, from the bar's padding at the left, or from the window's buttons in Arabic.
    let ends = super::TITLE_BAR_ENDS;
    assert_eq!(bar_start_width(1240., 240., 16., false, ends).round(), 228.);
    assert_eq!(bar_start_width(1240., 240., 16., true, ends).round(), 138.);
    assert_eq!(bar_start_width(1240., 420., 16., false, ends).round(), 408.);
    // Narrower, the address has its room first, and the start no less than its least.
    assert_eq!(bar_start_width(900., 240., 16., false, ends).round(), 146.);
    assert_eq!(bar_start_width(720., 240., 16., false, ends).round(), 104.);
    assert_eq!(bar_start_width(520., 240., 16., false, ends).round(), 104.);
    assert_eq!(bar_start_width(1240., 160., 16., true, ends).round(), 104.);
    // The window of a program's dialog has two buttons at that end.
    assert_eq!(bar_start_width(1240., 240., 16., true, (12., 2. * 34.)).round(), 172.);
}

/// Issue 24: in a window of any size there is empty room beside the mark to move it by.
#[gpui_kit::test]
fn the_bar_has_room_beside_the_mark_at_every_size_of_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let (mut visual, _) = open_workspace(cx, rtl);
        for (width, height) in [(520., 360.), (900., 640.), (1240., 780.), (2400., 1300.)] {
            visual.simulate_resize(size(px(width), px(height)));
            settle(&mut visual);
            let (mark, address) = (
                bounds_of(&mut visual, "glint-mark"),
                bounds_of(&mut visual, "address-bar"),
            );
            let room = if rtl {
                mark.left() - address.right()
            } else {
                address.left() - mark.right()
            };
            assert!(
                room >= px(60.),
                "rtl {rtl}, {width} wide: {room:?} between {mark:?} and {address:?}"
            );
            // The field still has the greater part of a narrow window's bar.
            let field = bounds_of(&mut visual, "address-omni");
            assert!(field.size.width >= px(200.), "rtl {rtl}, {width} wide: {field:?}");
        }
        testing::set_rtl(false);
    }
}

#[gpui_kit::test]
fn the_windows_light_is_the_color_of_the_place_shown_and_turns_when_the_place_changes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // C:\Work is this PC's Documents.
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| {
        disk.set_known(vec![explorer::KnownFolder {
            id: explorer::KnownId::Documents,
            name: "Documents",
            path: "C:\\Work".into(),
        }]);
    });
    let go = |visual: &mut VisualTestContext, path: &str| {
        let location = Location::parse(path);
        visual.update(|_, cx| {
            explorer::explorer(cx).update(cx, |e, cx| e.navigate(location, explorer::NavOptions::default(), cx));
        });
        for _ in 0..3 {
            visual.update(TestWindowExt::render_frame);
            visual.run_until_parked();
        }
    };
    let (documents, accent) = visual.update(|_, cx| {
        (
            theme::place_light(theme::Place::Known(explorer::KnownId::Documents), cx),
            theme::tokens(cx).primary,
        )
    });
    let tone = |visual: &mut VisualTestContext| visual.update(|_, cx| workspace.update(cx, |w, cx| w.place_tone(cx)));
    let light_of = |visual: &mut VisualTestContext, tone: Hsla| {
        visual.update(|_, cx| {
            crate::art::Light::of(theme::glow(cx), theme::glow_colors(cx), tone, theme::tokens(cx), false)
        })
    };
    go(&mut visual, "C:\\Work");
    assert_eq!(tone(&mut visual), documents);
    let light = workspace.read_with(&visual, |workspace, _| workspace.light);
    assert!(light.now.is_some());
    assert_eq!(light.now, light_of(&mut visual, documents));
    let turns = light.turn;
    // A folder in Documents is lit as Documents is.
    go(&mut visual, "C:\\Work\\src");
    assert_eq!(tone(&mut visual), documents);
    assert_eq!(workspace.read_with(&visual, |workspace, _| workspace.light.turn), turns);
    // This PC has the accent: the light turns to it from Documents' blue.
    go(&mut visual, glint_model::paths::THIS_PC);
    assert_eq!(tone(&mut visual), accent);
    let light = workspace.read_with(&visual, |workspace, _| workspace.light);
    assert_eq!(
        (light.now, light.from, light.turn),
        (
            light_of(&mut visual, accent),
            light_of(&mut visual, documents),
            turns + 1
        )
    );
    // While the theme turns the accent is another in every frame: the light goes straight for the last of them.
    let (now, last) = visual.update(|_, cx| {
        use glint_model::store::Theme;
        cx.set_reduce_motion(false);
        let other = if theme::tokens(cx).dark {
            Theme::Light
        } else {
            Theme::Dark
        };
        state::update(cx, |settings| settings.theme = other);
        let looks = theme::Looks::from(state::settings(cx));
        theme::set_looks(cx, looks);
        theme::apply(cx);
        (theme::tokens(cx).primary, theme::settled(cx).primary)
    });
    assert!(now == accent && last != accent);
    assert_eq!(tone(&mut visual), last);
}

/// The main window is drawn before it is shown, when it has no folder yet: its light does not turn from that frame's.
#[gpui_kit::test]
fn the_light_of_a_window_that_nobody_sees_turns_to_another_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // C:\Work is this PC's Documents.
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| {
        disk.set_known(vec![explorer::KnownFolder {
            id: explorer::KnownId::Documents,
            name: "Documents",
            path: "C:\\Work".into(),
        }]);
    });
    let go = |visual: &mut VisualTestContext, path: &str| {
        let location = Location::parse(path);
        visual.update(|_, cx| {
            explorer::explorer(cx).update(cx, |e, cx| e.navigate(location, explorer::NavOptions::default(), cx));
        });
        for _ in 0..3 {
            visual.update(TestWindowExt::render_frame);
            visual.run_until_parked();
        }
    };
    let light = |visual: &VisualTestContext| workspace.read_with(visual, |workspace, _| workspace.light);
    go(&mut visual, "C:\\Work");
    let (documents, turns) = (light(&visual).now, light(&visual).turn);
    visual.simulate_visibility_change(WindowVisibility::Hidden);
    visual.run_until_parked();
    go(&mut visual, glint_model::paths::THIS_PC);
    let unseen = light(&visual);
    assert!(unseen.now.is_some() && unseen.now != documents);
    assert_eq!((unseen.from, unseen.turn), (None, turns));
    // Shown with that light, it turns from it as ever.
    visual.simulate_visibility_change(WindowVisibility::Visible);
    visual.run_until_parked();
    go(&mut visual, glint_model::paths::THIS_PC);
    assert_eq!(light(&visual).turn, turns);
    go(&mut visual, "C:\\Work");
    let seen = light(&visual);
    assert_eq!((seen.now, seen.from, seen.turn), (documents, unseen.now, turns + 1));
}

#[gpui_kit::test]
fn the_sheet_is_headed_by_the_folder_and_not_by_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx, false);
    let head = bounds_of(&mut visual, "pane-head-title");
    let (sheet, dock) = (bounds_of(&mut visual, "content"), bounds_of(&mut visual, "dock"));
    // The name is at the top of the sheet, over the files, clear of the dock.
    assert!(
        head.top() >= sheet.top() && head.bottom() < dock.top(),
        "{head:?} in {sheet:?}"
    );
    assert!(head.top() - sheet.top() < px(40.), "{head:?} in {sheet:?}");
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate(Location::Place(Place::ThisPc), explorer::NavOptions::default(), cx);
        });
    });
    visual.run_until_parked();
    let found = visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find("pane-head-title").is_some()
    });
    assert!(!found, "This PC has its own headings");
}

/// A window on This PC with two photos tagged "city" on C:, and what the searches of a tag and of a label are
/// answered with by hand.
struct PhotoSearches {
    visual: VisualTestContext,
    workspace: Entity<Workspace>,
    tagged: async_channel::Sender<explorer::Found>,
    labelled: async_channel::Sender<explorer::Found>,
}

impl PhotoSearches {
    fn open(cx: &mut TestAppContext) -> Self {
        use crate::components::sidebar::{label_search, tag_search};
        // The photos tagged "city" are answered by the index as they would be; the rest are searched on the disk.
        let mut tagged = None;
        let mut labelled = None;
        let (visual, workspace) = open_workspace_on(cx, false, |disk| {
            disk.set_drives(vec![explorer::Drive {
                path: "C:\\".into(),
                label: String::new(),
                kind: explorer::DriveKind::Fixed,
                fs: "NTFS".into(),
                total: 1000,
                free: 400,
            }]);
            disk.folder(
                "C:\\Photos",
                vec![
                    file("C:\\Photos", "city-hall.jpg", 10, 0),
                    file("C:\\Photos", "city-night.png", 20, 0),
                    file("C:\\Photos", "park.jpg", 30, 0),
                ],
            );
            tagged = Some(disk.live_find(&tag_search("city").query));
            labelled = Some(disk.live_find(&label_search("Red").query));
        });
        PhotoSearches {
            visual,
            workspace,
            tagged: tagged.expect("a live search"),
            labelled: labelled.expect("a live search"),
        }
    }

    fn draw(&mut self) {
        for _ in 0..3 {
            self.visual.update(TestWindowExt::render_frame);
            self.visual.run_until_parked();
        }
    }

    fn answer(live: &async_channel::Sender<explorer::Found>, names: &[&str]) {
        let entries = names.iter().map(|name| file("C:\\Photos", name, 10, 0)).collect();
        live.try_send(explorer::Found::Started {
            engine: explorer::FindEngine::Index,
        })
        .expect("open");
        live.try_send(explorer::Found::Entries(entries)).expect("open");
        live.try_send(explorer::Found::Finished {
            count: names.len(),
            elapsed: 18.,
            limited: false,
            fuzzy: false,
        })
        .expect("open");
    }

    fn press(&mut self, search: SavedSearch) {
        let sidebar = self
            .workspace
            .read_with(&self.visual, |workspace, _| workspace.sidebar.clone());
        sidebar.update(&mut self.visual, |_, cx| cx.emit(SidebarEvent::RunSavedSearch(search)));
    }

    /// What the pane shows: which view, whether the This PC page is drawn, and which of `names` have a row.
    fn shows(&mut self, names: &[&str]) -> (Option<Shown>, bool, Vec<String>) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let rows: Vec<String> = names
                .iter()
                .filter(|name| window.try_find_by_label(name).is_some())
                .map(|name| (*name).to_string())
                .collect();
            (shown_in(0, cx), window.try_find("this-pc").is_some(), rows)
        })
    }

    fn on_this_pc_searching(&mut self) -> (bool, Option<String>) {
        self.visual.update(|_, cx| {
            let explorer = explorer::explorer(cx);
            let tab = explorer.read(cx).active_tab().expect("a tab");
            (tab.is_this_pc(), tab.find.as_ref().map(|find| find.query.clone()))
        })
    }
}

#[gpui_kit::test]
fn a_tag_label_or_saved_search_of_every_drive_shows_its_results_and_not_the_this_pc_page(cx: &mut TestAppContext) {
    use crate::components::sidebar::{label_search, tag_search};
    let _guard = testing::lock();
    let mut rig = PhotoSearches::open(cx);

    // A press on a tag's chip searches every drive from This PC, and the pane lists what has the tag.
    rig.press(tag_search("city"));
    rig.visual.run_until_parked();
    PhotoSearches::answer(&rig.tagged, &["city-hall.jpg", "city-night.png"]);
    rig.draw();
    assert_eq!(rig.on_this_pc_searching(), (true, Some("tag:\"city\"".into())));
    assert_eq!(
        rig.shows(&["city-hall.jpg", "city-night.png", "park.jpg"]),
        (
            Some(Shown::List),
            false,
            vec!["city-hall.jpg".into(), "city-night.png".into()]
        )
    );
    let list = rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find("file-list-box").and_then(|list| list.role())
    });
    assert_eq!(list, Some(Role::ListBox));

    // Leaving the search shows the This PC page again.
    rig.visual.update(|_, cx| Workspace::explorer(cx, Explorer::clear_find));
    rig.draw();
    assert_eq!(rig.on_this_pc_searching(), (true, None));
    assert_eq!(rig.shows(&["city-hall.jpg"]), (Some(Shown::ThisPc), true, Vec::new()));

    // A label's dot does the same.
    rig.press(label_search("Red"));
    rig.visual.run_until_parked();
    PhotoSearches::answer(&rig.labelled, &["park.jpg"]);
    rig.draw();
    assert_eq!(
        rig.shows(&["city-hall.jpg", "park.jpg"]),
        (Some(Shown::List), false, vec!["park.jpg".into()])
    );

    // So does a saved search of every drive, and a search typed at This PC.
    rig.press(SavedSearch {
        query: "todo".into(),
        folder: Location::Place(Place::ThisPc),
    });
    rig.draw();
    assert_eq!(rig.on_this_pc_searching(), (true, Some("todo".into())));
    assert_eq!(
        rig.shows(&["todo.txt", "notes.txt"]),
        (Some(Shown::List), false, vec!["todo.txt".into()])
    );
    // As the address bar does: it filters as it's typed, and Enter searches.
    rig.visual.update(|_, cx| {
        Workspace::explorer(cx, |e, cx| {
            e.set_filter("notes", None, cx);
            e.run_find("notes", &explorer::Wider::default(), cx).detach();
        });
    });
    rig.draw();
    assert_eq!(rig.on_this_pc_searching(), (true, Some("notes".into())));
    assert_eq!(
        rig.shows(&["todo.txt", "notes.txt"]),
        (Some(Shown::List), false, vec!["notes.txt".into()])
    );
}

#[gpui_kit::test]
fn a_pane_is_cued_into_a_folder_out_of_it_and_over_to_somewhere_else(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| {
        disk.folder("D:\\Else", Vec::new());
    });
    // The pane's last cue, once a frame has been drawn of what the explorer holds now.
    let cue = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.render_frame(cx);
            let cue = workspace.read(cx).panes[0].stage.cue.as_ref();
            cue.map_or((0, "none"), |cue| (cue.serial, cue.plan.name()))
        })
    };
    let go = |visual: &mut VisualTestContext, path: &str| {
        let location = Location::parse(path);
        visual
            .update(|_, cx| Workspace::explorer(cx, |e, cx| e.navigate(location, explorer::NavOptions::default(), cx)));
    };
    let (start, _) = cue(&mut visual);
    // Into a folder whose row the list drew: from the row.
    go(&mut visual, "C:\\Work\\src");
    assert_eq!(cue(&mut visual), (start + 1, "dive"));
    // The same frame again cues nothing more.
    assert_eq!(cue(&mut visual), (start + 1, "dive"));
    // Up: out, onto the row of the folder left.
    visual.update(|_, cx| Workspace::explorer(cx, |e, cx| e.go_up(cx).detach()));
    assert_eq!(cue(&mut visual), (start + 2, "rise"));
    // Somewhere that is neither in the folder nor above it: over to it.
    go(&mut visual, "D:\\Else");
    assert_eq!(cue(&mut visual), (start + 3, "swap"));
    // Into a folder two steps down, whose own row was never on screen: from the row of the step toward it.
    go(&mut visual, "C:\\Work");
    assert_eq!(cue(&mut visual), (start + 4, "swap"));
    go(&mut visual, &format!("C:\\Work\\src\\{DEEP}"));
    assert_eq!(cue(&mut visual), (start + 5, "dive"));
    // The same place laid out another way: its items go from the list's rows to the grid's tiles.
    visual.update(|_, cx| choose_view(ViewMode::Grid, cx));
    assert_eq!(cue(&mut visual), (start + 6, "morph"));
    // And back: the list's rows from the grid's tiles.
    visual.update(|_, cx| choose_view(ViewMode::List, cx));
    assert_eq!(cue(&mut visual), (start + 7, "morph"));
    // The zoom with nowhere to go: the view gives.
    visual.update(|window, cx| workspace.update(cx, |workspace, cx| workspace.bump(0, true, window, cx)));
    assert_eq!(cue(&mut visual), (start + 8, "bump"));
}

/// In columns the folders stand side by side: into one or out of it they move on one, and the views step that
/// way (mirrored in Arabic). Another folder of the same column, and the same folder as columns, are drawn
/// where they are.
#[gpui_kit::test]
fn columns_step_the_way_the_folders_went(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let (mut visual, workspace) = open_workspace_on(cx, rtl, |disk| {
            disk.folder("C:\\Work\\docs", Vec::new());
            disk.folder("D:\\Else", Vec::new());
        });
        // The pane's last cue: its name, and the way it steps when it is a sidestep.
        let cue = |visual: &mut VisualTestContext| {
            visual.run_until_parked();
            visual.update(|window, cx| {
                window.render_frame(cx);
                let cue = workspace.read(cx).panes[0].stage.cue.as_ref().expect("a cue");
                let to_the_left = match cue.plan {
                    crate::stage::Plan::Sidestep { to_the_left } => Some(to_the_left),
                    _ => None,
                };
                (cue.plan.name(), to_the_left)
            })
        };
        let go = |visual: &mut VisualTestContext, path: &str| {
            let location = Location::parse(path);
            visual.update(|_, cx| {
                Workspace::explorer(cx, |e, cx| e.navigate(location, explorer::NavOptions::default(), cx));
            });
        };
        // The same folder as columns: its head stays, and nothing steps.
        visual.update(|_, cx| choose_view(ViewMode::Columns, cx));
        assert_eq!(cue(&mut visual), ("twin", None), "rtl {rtl}");
        // Into a folder: the columns move on one toward the start.
        go(&mut visual, "C:\\Work\\src");
        assert_eq!(cue(&mut visual), ("sidestep", Some(!rtl)), "rtl {rtl}");
        // Another folder of the same column.
        go(&mut visual, "C:\\Work\\docs");
        assert_eq!(cue(&mut visual), ("twin", None), "rtl {rtl}");
        // Out again: the other way.
        visual.update(|_, cx| Workspace::explorer(cx, |e, cx| e.go_up(cx).detach()));
        assert_eq!(cue(&mut visual), ("sidestep", Some(rtl)), "rtl {rtl}");
        // Somewhere else is somewhere else, in columns too.
        go(&mut visual, "D:\\Else");
        assert_eq!(cue(&mut visual), ("swap", None), "rtl {rtl}");
        // And the list again, in the same folder.
        visual.update(|_, cx| choose_view(ViewMode::List, cx));
        assert_eq!(cue(&mut visual), ("twin", None), "rtl {rtl}");
        testing::set_rtl(false);
    }
}

/// A tab opened on the folder shown draws the same rows where the other drew them. Were it to arrive as a view
/// of somewhere else does, the one growing as it leaves, every name would be drawn twice a little apart.
#[gpui_kit::test]
fn a_tab_on_the_folder_shown_takes_the_others_place_without_a_step(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| {
        disk.folder("D:\\Else", Vec::new());
    });
    let cue = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.render_frame(cx);
            let cue = workspace.read(cx).panes[0].stage.cue.as_ref();
            cue.map_or((0, "none"), |cue| (cue.serial, cue.plan.name()))
        })
    };
    let tab = |visual: &mut VisualTestContext, path: Option<&str>| {
        let location = path.map(Location::parse);
        visual.update(|_, cx| Workspace::explorer(cx, |e, cx| e.new_tab(location, cx)));
    };
    let (start, _) = cue(&mut visual);
    tab(&mut visual, None);
    assert_eq!(cue(&mut visual), (start + 1, "twin"));
    // A tab on another folder is somewhere else, and so is the way back from it.
    tab(&mut visual, Some("D:\\Else"));
    assert_eq!(cue(&mut visual), (start + 2, "swap"));
    visual.update(|_, cx| Workspace::explorer(cx, |e, cx| e.close_tab(None, cx)));
    assert_eq!(cue(&mut visual), (start + 3, "swap"));
    // The same folder as tiles is not the same picture.
    visual.update(|_, cx| choose_view(ViewMode::Grid, cx));
    assert_eq!(cue(&mut visual), (start + 4, "morph"));
    visual.update(|_, cx| Workspace::explorer(cx, |e, cx| e.cycle_tab(-1, cx)));
    assert_eq!(cue(&mut visual), (start + 5, "swap"));
}

/// The grid lets go of what it drew as soon as it is out of sight, which is before the list's first frame:
/// where its tiles were is taken first, so the list knows what the grid showed.
#[gpui_kit::test]
fn the_list_that_takes_the_grids_place_shows_first_what_the_grid_did(cx: &mut TestAppContext) {
    use gpui_kit::InputEvent as _;
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| {
        let files = (0..400).map(|at| file("D:\\Many", &format!("{at:03}.txt"), 10, 0));
        disk.folder("D:\\Many", files.collect());
    });
    let frame = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(TestWindowExt::render_frame);
    };
    // What the pane's grid, or its list, shows first.
    let first = |visual: &mut VisualTestContext, grid: bool| {
        let anchor = visual.update(|window, cx| {
            let views = workspace.read(cx).views(0)?;
            if grid {
                views.grid.read(cx).anchor_at(None)
            } else {
                views.list.read(cx).anchor_at(None, window)
            }
        });
        anchor.map(|(path, _)| path)
    };
    let many = Location::parse("D:\\Many");
    visual.update(|_, cx| Workspace::explorer(cx, |e, cx| e.navigate(many, explorer::NavOptions::default(), cx)));
    frame(&mut visual);
    visual.update(|_, cx| choose_view(ViewMode::Grid, cx));
    frame(&mut visual);
    // The grid, scrolled well down.
    visual.update(|window, cx| {
        let turn = ScrollEvent {
            position: window.find("file-grid-body").bounds().center(),
            delta: ScrollDelta::Lines(point(0., -40.)),
            ..Default::default()
        };
        window.dispatch_event(turn.to_platform_input(), cx);
    });
    frame(&mut visual);
    let shown = first(&mut visual, true).expect("the grid's first tile");
    assert_ne!(shown, PathBuf::from("D:\\Many\\000.txt"), "the grid is scrolled");
    visual.update(|_, cx| choose_view(ViewMode::List, cx));
    frame(&mut visual);
    frame(&mut visual);
    assert_eq!(first(&mut visual, false), Some(shown));
}

/// Scrolled only as far as it takes to see it, a month's first photo would be the last one in view.
#[gpui_kit::test]
fn a_month_chosen_beside_the_gallery_is_brought_to_the_top_of_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let noon = |month: i64| glint_model::calendar::days_from_civil(2026, month, 15) * 86_400_000 + 12 * 3_600_000;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| {
        let photos = [(5, 100), (4, 3), (3, 3), (2, 100)]
            .into_iter()
            .flat_map(|(month, count)| {
                (0..count).map(move |at| file("C:\\Pics", &format!("{month}-{at:02}.jpg"), 10, noon(month)))
            });
        disk.folder(GALLERY, photos.collect());
    });
    visual.simulate_resize(size(px(1400.), px(700.)));
    let gallery = Location::parse(GALLERY);
    visual.update(|_, cx| Workspace::explorer(cx, |e, cx| e.navigate(gallery, explorer::NavOptions::default(), cx)));
    settle(&mut visual);
    let by_date = Sort {
        key: SortKey::Modified,
        desc: true,
    };
    for view in [ViewMode::List, ViewMode::Grid] {
        visual.update(|_, cx| {
            choose_view(view, cx);
            Workspace::explorer(cx, |e, cx| e.set_sort(by_date, cx));
        });
        // The months are May to February: down, up again, and down to one that is in view already.
        for (month, starts) in [(2usize, "3-"), (1, "4-"), (3, "2-")] {
            settle(&mut visual);
            visual.update(|window, cx| {
                window.render_frame(cx);
                window.click(("gallery-month", month), cx);
            });
            settle(&mut visual);
            visual.update(TestWindowExt::render_frame);
            visual.update(|window, cx| {
                window.render_frame(cx);
                let first = explorer::explorer(cx).read(cx).selected_paths();
                let name = first[0].file_name().expect("a name").to_string_lossy().into_owned();
                assert!(name.starts_with(starts), "{name}");
                if view == ViewMode::Grid {
                    // The tile among the files: the preview of the photo has its name too.
                    let (tile, body) = (
                        window.within("file-grid-body").find_by_label(&name).bounds(),
                        window.find("file-grid-body").bounds(),
                    );
                    let down = tile.top() - body.top();
                    assert!(down >= px(-1.) && down < tile.size.height, "{name} is {down:?} down");
                } else {
                    let views = workspace.read(cx).views(0).expect("the pane's views");
                    let shown = views.list.read(cx).anchor_at(None, window);
                    assert_eq!(shown.map(|(path, _)| path).as_ref(), first.first());
                }
            });
        }
    }
}

#[gpui_kit::test]
fn the_zoom_goes_from_the_list_to_the_grids_tiles_and_back_and_the_folder_stays(cx: &mut TestAppContext) {
    use glint_model::grid::TileSize;
    use gpui_kit::InputEvent as _;
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    // What the pane shows, the tiles' size and the folder, once a frame has been drawn.
    let state = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.render_frame(cx);
            let explorer = explorer::explorer(cx).read(cx);
            let path = explorer.current_location().text().into_owned();
            (shown_in(0, cx), explorer.tile_size(None, cx), path)
        })
    };
    // The wheel turned with Ctrl held over the middle of what `id` names: three lines is a notch.
    let zoom = |visual: &mut VisualTestContext, over: (&'static str, usize), lines: f32| {
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.render_frame(cx);
            let position = window.find(over).bounds().center();
            let turn = ScrollEvent {
                position,
                delta: ScrollDelta::Lines(point(0., lines)),
                modifiers: Modifiers::control(),
                ..Default::default()
            };
            window.dispatch_event(turn.to_platform_input(), cx);
        });
    };
    visual.update(|_, cx| state::update(cx, |settings| settings.tile_size = TileSize::Large));
    let (shown, _, folder) = state(&mut visual);
    assert_eq!(shown, Some(Shown::List));
    // A notch in over a folder's row: the same folder as tiles, at their smallest (not the folder's inside).
    zoom(&mut visual, ("file-row", 0), 3.);
    assert_eq!(state(&mut visual), (Some(Shown::Grid), TileSize::Small, folder.clone()));
    let cue = visual.update(|_, cx| {
        workspace.read(cx).panes[0]
            .stage
            .cue
            .as_ref()
            .map(|cue| cue.plan.name())
    });
    assert_eq!(cue, Some("morph"));
    // On in: bigger tiles. In this window the next size comes to the same tiles as the smallest.
    zoom(&mut visual, ("file-grid-tile", 0), 3.);
    assert_eq!(
        state(&mut visual),
        (Some(Shown::Grid), TileSize::Medium, folder.clone())
    );
    // Back out: the smallest tiles, then the list again, in the folder it began in.
    let smallest = TileSize::SmallPlus;
    zoom(&mut visual, ("file-grid-tile", 0), -3.);
    assert_eq!(state(&mut visual), (Some(Shown::Grid), smallest, folder.clone()));
    zoom(&mut visual, ("file-grid-tile", 0), -3.);
    assert_eq!(state(&mut visual), (Some(Shown::List), smallest, folder.clone()));
    // The list is as far out as it goes.
    zoom(&mut visual, ("file-row", 0), -3.);
    assert_eq!(state(&mut visual), (Some(Shown::List), smallest, folder));
    // Out of photos it comes to the list too, and from there back to them.
    let view = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab().map(|tab| tab.view))
    };
    visual.update(|_, cx| choose_view(ViewMode::Photos, cx));
    zoom(&mut visual, ("file-grid-tile", 0), -3.);
    assert_eq!(view(&mut visual), Some(ViewMode::List));
    zoom(&mut visual, ("file-row", 0), 3.);
    assert_eq!(view(&mut visual), Some(ViewMode::Photos));
    // In another folder it goes to the grid, as ever.
    zoom(&mut visual, ("file-grid-tile", 0), -3.);
    visual.update(|_, cx| {
        let src = Location::parse("C:\\Work\\src");
        Workspace::explorer(cx, |e, cx| e.navigate(src, explorer::NavOptions::default(), cx));
    });
    zoom(&mut visual, ("file-row", 0), 3.);
    assert_eq!(view(&mut visual), Some(ViewMode::Grid));
}

/// Issue #119: the list goes on down while the places under it leave room, and none of them is cut off for it.
#[gpui_kit::test]
fn the_sidebars_tabs_take_the_room_that_its_places_leave(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    // How many tabs are in sight, the room under the last of the places in tabs, and how high one is.
    let seen = |visual: &mut VisualTestContext| {
        for _ in 0..3 {
            testing::frame_after(visual, std::time::Duration::from_secs(1));
        }
        let (tabs, one) = (bounds_of(visual, "tablist-0"), bounds_of(visual, "tab-1"));
        let rows = (tabs.size.height / one.size.height).round();
        let left = visual.update(|_, cx| workspace.read(cx).sidebar.read(cx).room_left());
        let high = one.size.height;
        (rows, left.expect("there are places") / high, high)
    };
    for _ in 0..19 {
        visual
            .update(|_, cx| Workspace::explorer(cx, |e, cx| e.new_tab(Some(Location::from_path("C:\\Work\\src")), cx)));
        visual.run_until_parked();
    }
    let all = px(2000.);
    visual.simulate_resize(size(px(1000.), all));
    let (rows, left, one) = seen(&mut visual);
    assert_eq!(rows, 20., "all of them");
    assert!(left > 1., "{left}");
    // Down to the places in a lower window, where less than one more has room (#189). The places are the real ones, with as
    // many drives as the PC has: it is lower by what is left under them and by some tabs.
    visual.simulate_resize(size(px(1000.), all - one * (left + 6.5)));
    let (rows, left, _) = seen(&mut visual);
    assert!(rows > 8. && rows < 20., "{rows}");
    assert!((0. ..1.1).contains(&left), "{left} with {rows}");
    // The tab shown, the last one, is in sight still.
    let (tabs, last) = (bounds_of(&mut visual, "tablist-0"), bounds_of(&mut visual, "tab-20"));
    assert_eq!(last.bottom(), tabs.bottom());
    // The places are cut off anyway in a low window: eight tabs, as they had there before.
    visual.simulate_resize(size(px(1000.), px(600.)));
    let (rows, left, _) = seen(&mut visual);
    assert_eq!(rows, 8.);
    assert!(left < 0., "{left}");
    // Who hides all the places has the whole sidebar for the tabs.
    visual.update(|_, cx| {
        state::update(cx, |settings| {
            let sections = SidebarSection::ALL.map(SidebarPart::Section);
            for part in sections
                .into_iter()
                .chain([SidebarPart::AddConnection, SidebarPart::Workspaces])
            {
                part.set_hidden(&mut settings.sidebar_hidden, true);
            }
        });
    });
    let (rows, left, _) = seen(&mut visual);
    assert!(rows > 8. && rows < 20., "{rows}");
    assert!((0. ..1.1).contains(&left), "{left} with {rows}");
    // Nothing is empty there now. The sidebar's menu, which shows the places again, is at the head of the tabs.
    let head = bounds_of(&mut visual, "tablist-0").origin + point(px(20.), px(-10.));
    visual.simulate_mouse_down(head, MouseButton::Right, Modifiers::none());
    visual.simulate_mouse_up(head, MouseButton::Right, Modifiers::none());
    testing::frame_after(&mut visual, std::time::Duration::from_secs(1));
    assert!(testing::has(&mut visual, "Edit sidebar"));
    testing::press(&mut visual, "escape");
    assert!(!testing::has(&mut visual, "Edit sidebar"));
    visual.update(|_, cx| state::update(cx, |settings| settings.sidebar_hidden.clear()));
    visual.simulate_resize(size(px(1000.), px(2000.)));
    assert_eq!(seen(&mut visual).0, 20.);
    // The preview under the places is as tall with many tabs as with a few, also where it is as tall as it may be.
    visual.simulate_resize(size(px(1000.), px(2400.)));
    visual.update(|window, cx| {
        state::update(cx, |settings| settings.preview_height = Some(5000.));
        window.dispatch_action(Box::new(actions::MovePreview), cx);
    });
    let (rows, ..) = seen(&mut visual);
    assert!(rows > 8. && rows < 20., "{rows}");
    let many = bounds_of(&mut visual, "preview-pane").size.height;
    visual.update(|_, cx| {
        Workspace::explorer(cx, |e, cx| {
            for tab in e.panes()[0].tabs.clone().into_iter().skip(8) {
                e.close_tab(Some(tab), cx);
            }
        });
    });
    assert_eq!(seen(&mut visual).0, 8.);
    assert_eq!(bounds_of(&mut visual, "preview-pane").size.height, many);
}

/// However low the window is, the foot of the sidebar is in it and nothing lies over that: the tabs scroll sooner, and
/// some of the places are in sight under them.
#[gpui_kit::test]
fn a_low_window_has_tabs_places_and_the_foot_in_its_sidebar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    settle(&mut visual);
    for pane in [0, 1] {
        for _ in 0..9 {
            visual.update(|_, cx| {
                Workspace::explorer(cx, |e, cx| {
                    e.focus_list(pane, cx);
                    e.new_tab(Some(Location::from_path("C:\\Work\\src")), cx);
                });
            });
            visual.run_until_parked();
        }
    }
    // How tall the window is, and how many tabs each pane shows and rows of places there are at least. The last is as
    // low as it goes.
    for (high, most, places) in [
        (1000., 8., 3.),
        (780., 6., 3.),
        (650., 4., 3.),
        (500., 2., 3.),
        (360., 1., 0.5),
    ] {
        visual.simulate_resize(size(px(1000.), px(high)));
        for _ in 0..3 {
            testing::frame_after(&mut visual, std::time::Duration::from_secs(1));
        }
        let (foot, settings) = (
            bounds_of(&mut visual, "sidebar-plugins"),
            bounds_of(&mut visual, "sidebar-settings"),
        );
        assert!(settings.bottom() <= px(high), "{settings:?} in {high}");
        let head = bounds_of(&mut visual, "workspaces");
        let list = visual.read(|cx| workspace.read(cx).sidebar.read(cx).list_bounds());
        let row = bounds_of(&mut visual, "tab-1").size.height;
        assert!(
            head.bottom() <= list.top() && list.bottom() <= foot.top() + px(1.),
            "{list:?} in {high}"
        );
        assert!(list.size.height >= row * places, "{list:?} in {high}");
        for (pane, id) in ["tablist-0", "tablist-1"].into_iter().enumerate() {
            let tabs = bounds_of(&mut visual, id);
            assert_eq!((tabs.size.height / row).round(), most, "{id} in {high}");
            // The tab that the pane shows is in sight.
            let shown = visual.read(|cx| explorer::explorer(cx).read(cx).pane_tab(pane).map(|tab| tab.id));
            let shown = SharedString::from(format!("tab-{}", shown.expect("the pane has a tab").0));
            let shown = visual.update(|window, _| window.find(shown).bounds());
            assert!(tabs.contains(&shown.center()), "{shown:?} in {tabs:?}, {high}");
        }
    }
}

/// A folded section's title stays under the pointer: the tabs come down over the room it left once the pointer has gone.
#[gpui_kit::test]
fn the_sidebars_places_stay_where_they_are_under_the_pointer_that_folds_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx, false);
    for _ in 0..19 {
        visual.update(|_, cx| {
            Workspace::explorer(cx, |e, cx| e.new_tab(Some(Location::from_path("C:\\Work\\src")), cx));
        });
        visual.run_until_parked();
    }
    visual.simulate_resize(size(px(1000.), px(900.)));
    let tall = |visual: &mut VisualTestContext| {
        for _ in 0..3 {
            testing::frame_after(visual, std::time::Duration::from_secs(1));
        }
        bounds_of(visual, "tablist-0").size.height
    };
    let arrow = |visual: &mut VisualTestContext, label: &str| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find_by_label(label).map(|arrow| arrow.bounds().center())
        })
    };
    let before = tall(&mut visual);
    let at = arrow(&mut visual, "Fold Quick access").expect("the section has its arrow");
    visual.simulate_mouse_move(at, None, Modifiers::default());
    visual.simulate_click(at, Modifiers::default());
    assert_eq!(tall(&mut visual), before);
    assert_eq!(
        arrow(&mut visual, "Show Quick access"),
        Some(at),
        "it can be opened again at once"
    );
    let files = bounds_of(&mut visual, "content").center();
    visual.simulate_mouse_move(files, None, Modifiers::default());
    let after = tall(&mut visual);
    assert!(after > before, "{after} after {before}");
}

/// The preview pane at the foot of the sidebar, under its places, where it stays from folder to folder.
#[gpui_kit::test]
fn the_preview_moves_to_the_foot_of_the_sidebar_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let (mut visual, _workspace) = open_workspace(cx, rtl);
        let bounds = |visual: &mut VisualTestContext, id: &'static str| {
            visual.run_until_parked();
            bounds_of(visual, id)
        };
        let act = |visual: &mut VisualTestContext, action: &dyn Action| {
            visual.update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
        };
        let beside = bounds(&mut visual, "preview-pane");
        let (rail, files) = (bounds(&mut visual, "sidebar"), bounds(&mut visual, "content"));
        assert!(files.contains(&beside.center()), "beside the files at first");
        act(&mut visual, &actions::MovePreview);
        let below = bounds(&mut visual, "preview-pane");
        assert!(
            rail.contains(&below.origin) && rail.contains(&below.bottom_right()),
            "{below:?} in {rail:?}"
        );
        let tall = below.size.height;
        assert!(
            tall >= px(preview::MIN_HEIGHT - 20.) && tall < rail.size.height * 0.5,
            "{tall:?}"
        );
        // This PC has nothing to preview. The pane stays, so that the places don't move.
        visual.update(|_, cx| {
            Workspace::explorer(cx, |e, cx| {
                e.navigate(
                    Location::parse(glint_model::paths::THIS_PC),
                    explorer::NavOptions::default(),
                    cx,
                );
            });
        });
        assert_eq!(bounds(&mut visual, "preview-pane").size.height, tall);
        // Hidden and shown again it is where it was; moved back it is beside the files, where This PC has none.
        act(&mut visual, &actions::TogglePreview);
        act(&mut visual, &actions::TogglePreview);
        assert_eq!(bounds(&mut visual, "preview-pane").size.height, tall);
        act(&mut visual, &actions::MovePreview);
        visual.run_until_parked();
        let shown = visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find("preview-pane").is_some()
        });
        assert!(!shown);
    }
}

/// Issue #61.
#[gpui_kit::test]
fn settings_are_at_the_sidebars_foot_and_a_press_opens_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let (mut visual, _workspace) = open_workspace(cx, rtl);
        visual.update(|_, cx| state::update(cx, |s| s.rail.compact_footer = true));
        settle(&mut visual);
        let (rail, plugins, themes, button) = (
            bounds_of(&mut visual, "sidebar"),
            bounds_of(&mut visual, "sidebar-plugins"),
            bounds_of(&mut visual, "sidebar-themes"),
            bounds_of(&mut visual, "sidebar-settings"),
        );
        // Three icons side by side, as wide as one another, the first where reading starts.
        let (first, last) = if rtl { (button, plugins) } else { (plugins, button) };
        let beside = |one: Bounds<Pixels>, next: Bounds<Pixels>| {
            (one.top() - next.top()).abs() < px(1.)
                && (one.size.width - next.size.width).abs() < px(1.)
                && one.right() <= next.left()
        };
        assert!(
            rail.contains(&first.origin)
                && beside(first, themes)
                && beside(themes, last)
                && rail.bottom() - button.bottom() < button.size.height,
            "{plugins:?} / {themes:?} / {button:?} in {rail:?}"
        );
        // The line over them is the one that the places end with, and isn't a second one under it.
        let places = bounds_of(&mut visual, "places");
        assert!(
            (button.top() - places.bottom() - px(6.)).abs() < px(0.5),
            "{button:?} under {places:?}"
        );
        // It stays there as the preview pane comes over it.
        visual.update(|window, cx| window.dispatch_action(Box::new(actions::MovePreview), cx));
        visual.run_until_parked();
        assert_eq!(bounds_of(&mut visual, "sidebar-settings"), button);
        assert!(bounds_of(&mut visual, "preview-pane").bottom() <= plugins.top());
        // With their names, as they come, they are one over another.
        visual.update(|_, cx| state::update(cx, |s| s.rail.compact_footer = false));
        settle(&mut visual);
        let (plugins, themes, button) = (
            bounds_of(&mut visual, "sidebar-plugins"),
            bounds_of(&mut visual, "sidebar-themes"),
            bounds_of(&mut visual, "sidebar-settings"),
        );
        assert!(plugins.bottom() <= themes.top() && themes.bottom() <= button.top());
        // Reordering puts Settings above Plugins.
        visual.update(|_, cx| {
            state::update(cx, |s| {
                s.sidebar_foot_order = ["foot:settings", "foot:plugins", "foot:themes"]
                    .map(String::from)
                    .to_vec();
            });
        });
        settle(&mut visual);
        assert!(
            bounds_of(&mut visual, "sidebar-settings").bottom() <= bounds_of(&mut visual, "sidebar-plugins").top()
                && bounds_of(&mut visual, "sidebar-plugins").bottom() <= bounds_of(&mut visual, "sidebar-themes").top()
        );
        // Hiding Themes removes only Themes; hiding all three removes all three.
        visual.update(|_, cx| state::update(cx, |s| s.sidebar_hidden = vec!["foot:themes".to_string()]));
        settle(&mut visual);
        assert!(testing::has_id(&mut visual, "sidebar-plugins"));
        assert!(!testing::has_id(&mut visual, "sidebar-themes"));
        assert!(testing::has_id(&mut visual, "sidebar-settings"));
        visual.update(|_, cx| {
            state::update(cx, |s| {
                s.sidebar_hidden = ["foot:plugins", "foot:themes", "foot:settings"]
                    .map(String::from)
                    .to_vec();
            });
        });
        settle(&mut visual);
        for gone in ["sidebar-plugins", "sidebar-themes", "sidebar-settings"] {
            assert!(!testing::has_id(&mut visual, gone), "{gone} should be hidden");
        }
        // Reset back to default for the click tests below.
        visual.update(|_, cx| {
            state::update(cx, |s| {
                s.sidebar_hidden.clear();
                s.sidebar_foot_order.clear();
            });
        });
        settle(&mut visual);
        // Clicking Themes opens the theme gallery; Back returns to the workspace.
        testing::click(&mut visual, "sidebar-themes");
        settle(&mut visual);
        assert!(testing::has_id(&mut visual, "theme-gallery"));
        testing::click(&mut visual, "gallery-back");
        settle(&mut visual);
        assert!(!testing::has_id(&mut visual, "theme-gallery"));
        testing::click(&mut visual, "sidebar-settings");
        settle(&mut visual);
        visual.update(|window, cx| assert!(window.has_active_dialog(cx)));
        // The files had the keyboard, and have it again.
        visual.update(WindowExt::close_all_dialogs);
        settle(&mut visual);
        testing::press(&mut visual, "down");
        assert_eq!(place_shown(&mut visual).2, Some(PathBuf::from("C:\\Work\\src")));
    }
}

#[test]
fn the_preview_in_the_sidebar_leaves_the_places_their_room() {
    let height = |saved, sidebar| preview::pane_height(saved, sidebar, 16.);
    assert_eq!(height(None, 800.), 336., "42% of it");
    assert_eq!(height(None, 2000.), 384., "24 rem and no more");
    assert_eq!(height(Some(500.), 800.), 500., "as dragged");
    assert_eq!(height(Some(50.), 800.), preview::MIN_HEIGHT);
    // In a low window the places keep their share of it.
    assert_eq!(height(Some(900.), 500.), 350.);
    assert_eq!(height(None, 200.), 140.);
    // Where they leave it too little, the pane isn't there.
    assert!(preview::has_room_in_sidebar(160., 16.));
    assert!(!preview::has_room_in_sidebar(159., 16.));
}

/// The preview pane at the foot of a low window's sidebar lies over nothing either, and goes where it has too little
/// room.
#[gpui_kit::test]
fn a_low_window_has_the_preview_in_its_sidebar_while_there_is_room(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    visual.update(|window, cx| {
        explorer::explorer(cx).update(cx, Explorer::toggle_dual);
        window.dispatch_action(actions::MovePreview.boxed_clone(), cx);
    });
    settle(&mut visual);
    for _ in 0..19 {
        visual.update(|_, cx| {
            Workspace::explorer(cx, |e, cx| {
                e.new_tab(Some(Location::from_path("C:\\Work\\src")), cx);
            });
        });
        visual.run_until_parked();
    }
    // Down to the least height of a window and up again: whether it is there goes by the height alone.
    let heights = [(1000., true), (650., true), (520., true), (440., false), (360., false)];
    let back = heights.into_iter().rev().skip(1);
    for (high, is_there) in heights.into_iter().chain(back) {
        visual.simulate_resize(size(px(1000.), px(high)));
        for _ in 0..4 {
            testing::frame_after(&mut visual, std::time::Duration::from_secs(1));
        }
        let foot = bounds_of(&mut visual, "sidebar-plugins");
        assert!(
            bounds_of(&mut visual, "sidebar-settings").bottom() <= px(high),
            "{high}"
        );
        let head = bounds_of(&mut visual, "workspaces");
        let list = visual.read(|cx| workspace.read(cx).sidebar.read(cx).list_bounds());
        assert!(
            head.bottom() <= list.top() && list.bottom() <= foot.top() + px(1.),
            "{list:?} in {high}"
        );
        let shown = visual.update(|window, _| window.try_find("sidebar-preview").is_some());
        assert_eq!(shown, is_there, "{high}");
        if shown {
            let card = bounds_of(&mut visual, "sidebar-preview");
            assert!(card.size.height >= px(100.), "{card:?} in {high}");
            assert!(
                list.bottom() <= card.top() && card.bottom() <= foot.top(),
                "{card:?} in {high}"
            );
        }
    }
}

#[test]
fn a_dragged_preview_width_is_saved_but_never_under_the_least() {
    assert_eq!(dragged_preview_width(480.), 480.);
    assert_eq!(dragged_preview_width(100.), f64::from(preview::MIN_WIDTH));
}

#[test]
fn an_unblock_that_failed_says_on_which_files() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let denied = || "Access is denied.".to_string();
    let words = |title: &'static str| Some((SharedString::from(title), denied()));
    assert_eq!(unblock_failure(&[]), None);
    assert_eq!(
        unblock_failure(&[(r"C:\Downloads\setup.zip", denied())]),
        words("Couldn't unblock “setup.zip”")
    );
    let both = [
        (r"C:\Downloads\a.pdf", denied()),
        (r"C:\Downloads\b.pdf", "The disk is full.".to_string()),
    ];
    assert_eq!(
        unblock_failure(&both),
        words("Couldn't unblock 2 files"),
        "the first reason"
    );
}

#[gpui_kit::test]
fn opening_many_files_asks_first_and_opens_them_on_yes(cx: &mut TestAppContext) {
    use crate::explorer::Notice;
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    // No app is set up to open anything, so each file opened shows up as a notice naming it.
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let log = opened.clone();
    let _watch = visual.update(|_, cx| {
        cx.subscribe(&explorer::explorer(cx), move |_, event: &ExplorerEvent, _| {
            if let ExplorerEvent::Notice(Notice::CouldNotOpenFile { path, .. }) = event {
                log.borrow_mut().push(path.clone());
            }
        })
    });
    let files: Vec<FileEntry> = (0..12).map(|i| file("C:\\Work", &format!("f{i}.txt"), 1, 0)).collect();
    let paths: Vec<String> = files.iter().map(|file| into_text(file.path.clone())).collect();
    let request = explorer::Request::OpenMany { files };
    visual.update(|window, cx| workspace.update(cx, |workspace, cx| workspace.on_request(request, window, cx)));
    visual.run_until_parked();
    // Asked, nothing opened yet.
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        assert!(window.try_find_by_label("Open 12 files").is_some());
        assert!(window.try_find_by_label("Open files").is_some());
    });
    assert!(opened.borrow().is_empty());
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click("confirm-ok", cx);
    });
    visual.run_until_parked();
    assert_eq!(*opened.borrow(), paths);
}

#[gpui_kit::test]
fn opening_many_folders_in_tabs_asks_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace_on(cx, false, |disk| {
        let folders = (0..12).map(|i| folder("C:\\Many", &format!("d{i:02}"))).collect();
        disk.folder("C:\\Many", folders);
    });
    let explorer = visual.update(|_, cx| explorer::explorer(cx));
    let going = explorer.update(&mut visual, |e, cx| {
        e.navigate_task(Location::from_path("C:\\Many"), explorer::NavOptions::default(), cx)
    });
    visual.foreground_executor().block_test(going);
    visual.run_until_parked();
    let tabs = |visual: &VisualTestContext| explorer.read_with(visual, |e, _| e.tabs().count());
    let before = tabs(&visual);
    visual.dispatch_action(actions::SelectAll);
    visual.dispatch_action(actions::OpenInNewTab);
    visual.run_until_parked();
    assert_eq!(tabs(&visual), before, "asked first");
    visual.update(|window, cx| {
        window.render_frame(cx);
        let question = window.find("confirm");
        assert_eq!(question.description(), Some("Open 12 items in new tabs?"));
        window.click("confirm-ok", cx);
    });
    visual.run_until_parked();
    assert_eq!(tabs(&visual), before + 12);
}

/// The grid of the first pane, with the folder shown as tiles.
fn grid_of(visual: &mut VisualTestContext, workspace: &Entity<Workspace>) -> Entity<FileGrid> {
    visual.dispatch_action(actions::GridView);
    visual.run_until_parked();
    workspace
        .read_with(visual, |workspace, _| {
            workspace.views(0).map(|views| views.grid.clone())
        })
        .expect("the first pane has its views")
}

#[gpui_kit::test]
fn a_drag_out_of_the_grid_that_fails_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let grid = grid_of(&mut visual, &workspace);
    let notices = |visual: &mut VisualTestContext| visual.update(|window, cx| window.notifications(cx).len());
    assert_eq!(notices(&mut visual), 0);
    // A test window has no HWND, so core knows no window to drag from and the drag fails before it starts.
    visual.update(|_, cx| {
        grid.update(cx, |_, cx| {
            cx.emit(FileGridEvent::DragStart {
                paths: vec![PathBuf::from("C:\\Work\\notes.txt")],
                from_archive: false,
            });
        });
    });
    testing::settle(&mut visual, "the failure is told", |visual| notices(visual) == 1);
}

#[gpui_kit::test]
fn a_drag_out_of_the_grid_reads_its_own_tab_again_once_the_tiles_may_have_moved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the disk is prepared");
    let grid = grid_of(&mut visual, &workspace);
    let dragged_from = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id());
    // Hovering another tab during the drag brings it to the front.
    visual.dispatch_action(actions::NewTab);
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate(
                Location::from_path("C:\\Work\\src"),
                explorer::NavOptions::default(),
                cx,
            );
        });
    });
    visual.run_until_parked();
    let mut read_after = |ended| {
        let before = disk.listed().len();
        visual.update(|window, cx| Workspace::grid_drag_ended(&grid, dragged_from, Ok(ended), window, cx));
        visual.run_until_parked();
        disk.listed().split_off(before)
    };
    // A move into a folder on the same drive comes back as no effect.
    assert_eq!(read_after(DragEnd::Dropped(DropEffect::None)), ["C:\\Work"]);
    assert_eq!(read_after(DragEnd::Dropped(DropEffect::Move)), ["C:\\Work"]);
    assert_eq!(read_after(DragEnd::Dropped(DropEffect::Copy)), Vec::<String>::new());
    assert_eq!(read_after(DragEnd::Released), Vec::<String>::new());
}

#[test]
fn a_file_checked_against_its_sums_file_is_said_in_the_interfaces_language() {
    use glint_core::file_lego::SingleCheckResult;
    use glint_model::aware::Algo;
    use glint_model::i18n::{Language, speaking};
    let said = |matched| {
        Workspace::checksum_said(
            "setup.exe",
            SingleCheckResult {
                matched,
                algo: Algo::Sha256,
            },
        )
    };
    // The pseudo-language brackets every text it translates.
    let pseudo = speaking(Language::Pseudo, || said(true));
    assert!(pseudo.starts_with('[') && pseudo.contains("setup.exe"), "{pseudo}");
    assert_eq!(
        speaking(Language::En, || [said(true), said(false)]),
        [
            "setup.exe matches its SHA-256 checksum",
            "setup.exe doesn't match its SHA-256 checksum"
        ]
    );
}

#[gpui_kit::test]
fn opening_and_showing_a_name_with_an_unpaired_surrogate_reach_the_disk_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the disk is prepared");
    let odd = path_with_unit("C:\\Work\\", 0xD800, ".txt");
    let editor = explorer::OpenHow::Editor("C:\\Tools\\Code.exe".into());
    let events = [
        MenuEvent::OpenWithEditor {
            path: odd.clone(),
            editor: "C:\\Tools\\Code.exe".into(),
            extract_first: false,
        },
        MenuEvent::RevealInFileExplorer {
            paths: [odd.clone()].into(),
        },
    ];
    for event in &events {
        visual.update(|window, cx| workspace.update(cx, |_, cx| Workspace::menu_command(event, window, cx)));
    }
    visual.run_until_parked();
    assert_eq!(disk.opened(), [(odd.clone(), editor)]);
    assert_eq!(disk.revealed(), [vec![odd]]);
}

#[gpui_kit::test]
fn deleting_a_row_named_with_an_unpaired_surrogate_reaches_the_disk_by_its_exact_path(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the disk is prepared");
    let odd = path_with_unit("C:\\Work\\", 0xDC00, ".txt");
    disk.folder(
        "C:\\Work",
        vec![file("C:\\Work", "notes.txt", 120, 0), file_at(&odd, 1, 0)],
    );
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.reload(None, cx).detach()));
    settle(&mut visual);
    visual.update(|window, cx| {
        explorer::explorer(cx).update(cx, |e, cx| e.select_only(Some(&odd), cx));
        workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
        window.render_frame(cx);
        window.press("delete", cx);
    });
    settle(&mut visual);
    let ops = disk.ops();
    assert!(
        matches!(
            &ops[..],
            [explorer::FileOp::Delete { paths, how: explorer::Deleting::ToRecycleBin, .. }] if *paths == [odd.clone()]
        ),
        "the row's own path went to the Recycle Bin: {ops:?}"
    );
}

#[gpui_kit::test]
fn delete_sends_the_selection_to_the_recycle_bin_and_shift_delete_deletes_it_for_good(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the disk is prepared");
    for (name, keys) in [("notes.txt", "delete"), ("todo.txt", "shift-delete")] {
        let path = PathBuf::from(format!("C:\\Work\\{name}"));
        visual.update(|window, cx| {
            explorer::explorer(cx).update(cx, |e, cx| e.select_only(Some(&path), cx));
            workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
            window.render_frame(cx);
            window.press(keys, cx);
        });
        settle(&mut visual);
    }
    let how: Vec<explorer::Deleting> = disk
        .ops()
        .iter()
        .filter_map(|op| match op {
            explorer::FileOp::Delete { how, .. } => Some(*how),
            _ => None,
        })
        .collect();
    assert_eq!(
        how,
        [explorer::Deleting::ToRecycleBin, explorer::Deleting::ForGood],
        "Delete went to the Recycle Bin and Shift+Delete for good"
    );
}

/// A search can find a folder and what is in it, which goes with the folder.
#[gpui_kit::test]
fn deleting_a_folder_among_results_selects_an_item_that_was_not_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the disk is prepared");
    for (at, deleted, next) in [
        ("C:\\Work\\src", &["3 x"][..], "5 x"),
        ("C:\\Work\\more", &["3 x", "5 x"], "1 x"),
    ] {
        let within = format!("{at}\\3 x");
        disk.folder(at, ["1 x", "3 x", "5 x"].map(|name| folder(at, name)).into());
        disk.folder(&within, ["2 x", "4 x"].map(|name| folder(&within, name)).into());
        visual.update(|_, cx| {
            explorer::explorer(cx).update(cx, |e, cx| {
                e.navigate(Location::from_path(at), explorer::NavOptions::default(), cx);
            });
        });
        settle(&mut visual);
        visual.update(|_, cx| {
            explorer::explorer(cx).update(cx, |e, cx| e.run_find("x", &explorer::Wider::default(), cx).detach());
        });
        settle(&mut visual);
        visual.update(|window, cx| {
            explorer::explorer(cx).update(cx, |e, cx| {
                let found = e.active_tab().expect("a tab").rows.iter();
                assert!(
                    found
                        .map(|row| row.name.as_str())
                        .eq(["1 x", "2 x", "3 x", "4 x", "5 x"])
                );
                e.select_only(None, cx);
                for name in deleted {
                    e.toggle_selected(&Path::new(at).join(name), cx);
                }
            });
            workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
            window.render_frame(cx);
            window.press("delete", cx);
        });
        settle(&mut visual);
        let selected = visual.update(|_, cx| explorer::explorer(cx).read(cx).selected_paths());
        assert_eq!(selected, [Path::new(at).join(next)]);
    }
}

#[gpui_kit::test]
fn the_menu_puts_its_items_in_a_new_folder_and_takes_everything_out_of_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the disk is prepared");
    let mut choose = |event: MenuEvent| {
        visual.update(|window, cx| workspace.update(cx, |_, cx| Workspace::menu_command(&event, window, cx)));
        settle(&mut visual);
    };
    let items = [file("C:\\Work", "notes.txt", 120, 0)].into();
    choose(MenuEvent::PutInNewFolder { items });
    assert_eq!(disk.names("C:\\Work\\notes"), ["notes.txt"]);
    let folder = folder("C:\\Work", "notes");
    choose(MenuEvent::TakeOut { folder });
    assert_eq!(disk.names("C:\\Work"), ["src", "notes.txt", "todo.txt"]);
}

#[gpui_kit::test]
fn unblock_takes_the_mark_off_and_has_the_previews_asked_for_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let dir = Scratch::new("unblock");
    let file = dir.join("report.doc");
    std::fs::write(&file, b"report").expect("the file is written");
    let mut mark = file.clone().into_os_string();
    mark.push(":Zone.Identifier");
    std::fs::write(&mark, "[ZoneTransfer]\r\nZoneId=3\r\n").expect("the mark is written");
    assert_eq!(glint_core::xray::zone_of(&file).unwrap(), Some(3));
    let told = std::rc::Rc::new(std::cell::RefCell::new(Vec::<Vec<PathBuf>>::new()));
    let log = told.clone();
    let _watch = visual.update(|_, cx| {
        let unblocks = preview::shell::unblocks(cx);
        cx.subscribe(&unblocks, move |_, event: &preview::shell::Unblocked, _| {
            log.borrow_mut().push(event.paths.clone());
        })
    });
    let event = MenuEvent::Unblock {
        paths: [file.clone()].into(),
    };
    visual.update(|window, cx| workspace.update(cx, |_, cx| Workspace::menu_command(&event, window, cx)));
    testing::settle(&mut visual, "the previews are told", |_| !told.borrow().is_empty());
    assert_eq!(*told.borrow(), [vec![file.clone()]]);
    assert_eq!(glint_core::xray::zone_of(&file).unwrap(), None, "the mark is gone");
}

/// Two names with one text: the disk's has a lone surrogate, the other a real U+FFFD. Unblock must act
/// on the file whose path it was given, not on the one its text names.
#[gpui_kit::test]
fn unblock_takes_the_mark_off_the_file_with_a_lone_surrogate_and_not_its_twin(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let dir = Scratch::new("unblock-surrogate");
    let odd = dir.join(path_with_unit("a", 0xD800, ".doc"));
    let twin = dir.join("a\u{FFFD}.doc");
    for file in [&odd, &twin] {
        std::fs::write(file, b"report").expect("the file is written");
        let mut mark = file.as_os_str().to_owned();
        mark.push(":Zone.Identifier");
        std::fs::write(&mark, "[ZoneTransfer]\r\nZoneId=3\r\n").expect("the mark is written");
    }
    assert_eq!(glint_core::xray::zone_of(&odd).unwrap(), Some(3));
    assert_eq!(glint_core::xray::zone_of(&twin).unwrap(), Some(3));
    let event = MenuEvent::Unblock {
        paths: [odd.clone()].into(),
    };
    visual.update(|window, cx| workspace.update(cx, |_, cx| Workspace::menu_command(&event, window, cx)));
    testing::settle(&mut visual, "the mark is off the unblocked file", |_| {
        matches!(glint_core::xray::zone_of(&odd), Ok(None))
    });
    assert_eq!(
        glint_core::xray::zone_of(&odd).unwrap(),
        None,
        "the file given lost its mark"
    );
    assert_eq!(
        glint_core::xray::zone_of(&twin).unwrap(),
        Some(3),
        "its twin keeps its mark"
    );
}

#[gpui_kit::test]
fn an_unblock_whose_window_closes_before_it_ends_still_has_the_previews_asked_for_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let dir = Scratch::new("unblock-closed");
    let file = dir.join("report.doc");
    std::fs::write(&file, b"report").expect("the file is written");
    let mut mark = file.clone().into_os_string();
    mark.push(":Zone.Identifier");
    std::fs::write(&mark, "[ZoneTransfer]\r\nZoneId=3\r\n").expect("the mark is written");
    let told = std::rc::Rc::new(std::cell::RefCell::new(Vec::<Vec<PathBuf>>::new()));
    let log = told.clone();
    let _watch = visual.update(|_, cx| {
        let unblocks = preview::shell::unblocks(cx);
        cx.subscribe(&unblocks, move |_, event: &preview::shell::Unblocked, _| {
            log.borrow_mut().push(event.paths.clone());
        })
    });
    let event = MenuEvent::Unblock {
        paths: [file.clone()].into(),
    };
    // The window goes before the unblock's task first runs, so it is gone when the marks are off.
    visual.update(|window, cx| {
        workspace.update(cx, |_, cx| Workspace::menu_command(&event, window, cx));
        window.remove_window();
    });
    testing::until(
        cx,
        "the previews are told",
        |cx| cx.run_until_parked(),
        |_| !told.borrow().is_empty(),
    );
    assert_eq!(*told.borrow(), [vec![file.clone()]]);
    assert_eq!(glint_core::xray::zone_of(&file).unwrap(), None, "the mark is gone");
}

/// Makes the preview's OCR read `text` in every picture.
fn reads_in_pictures(visual: &mut VisualTestContext, text: &'static str) {
    visual.update(|_, cx| {
        let mut sources = preview::sources::Sources::core(cx);
        sources.ocr = std::rc::Rc::new(move |_| Box::pin(async move { Ok(on_letter(text)) }));
        preview::sources::init_with(cx, sources);
    });
}

#[gpui_kit::test]
fn copy_the_text_in_a_picture_puts_its_lines_on_the_clipboard_or_says_why_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    reads_in_pictures(&mut visual, "Invoice 42\nTotal 9.99");
    let event = MenuEvent::CopyTextIn {
        path: "C:\\Work\\scan.png".to_string(),
    };
    visual.update(|window, cx| workspace.update(cx, |_, cx| Workspace::menu_command(&event, window, cx)));
    visual.run_until_parked();
    assert_eq!(
        testing::clipboard_text(&mut visual).as_deref(),
        Some("Invoice 42\r\nTotal 9.99")
    );
    assert!(!testing::take_down_not_copied(&mut visual));
    // With the clipboard held by another program, nothing is copied and a notice says so.
    let _held = testing::held_clipboard(&mut visual, "before");
    visual.update(|window, cx| workspace.update(cx, |_, cx| Workspace::menu_command(&event, window, cx)));
    visual.run_until_parked();
    assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some("before"));
    assert!(testing::take_down_not_copied(&mut visual));
}

/// Bug: the error of the folder picker that "Choose a folder…" opens was dropped, so it seemed to do nothing.
#[gpui_kit::test]
fn choosing_where_items_go_says_why_the_picker_failed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    pickers::fake::answer_with(vec![Err(PickerError::Unanswered(RecvError))]);
    let event = MenuEvent::ChooseSendTo {
        paths: [PathBuf::from("C:\\Work\\scan.png")].into(),
        kind: JobKind::Move,
    };
    visual.update(|window, cx| workspace.update(cx, |_, cx| Workspace::menu_command(&event, window, cx)));
    visual.run_until_parked();
    assert_eq!(pickers::fake::asked().len(), 1);
    assert_eq!(testing::notices(&mut visual), 1);
}

#[gpui_kit::test]
fn rotate_right_and_left_reach_the_disk_as_the_turns_they_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the window's disk");
    let picture = PathBuf::from("C:\\Work\\scan.png");
    for turn in [
        explorer::QuarterTurn::Clockwise,
        explorer::QuarterTurn::Counterclockwise,
    ] {
        let event = MenuEvent::Rotate {
            paths: [picture.clone()].into(),
            turn,
        };
        visual.update(|window, cx| workspace.update(cx, |_, cx| Workspace::menu_command(&event, window, cx)));
        visual.run_until_parked();
    }
    assert_eq!(
        disk.rotated(),
        [
            (picture.clone(), explorer::QuarterTurn::Clockwise),
            (picture, explorer::QuarterTurn::Counterclockwise),
        ]
    );
}

#[gpui_kit::test]
fn the_text_in_a_picture_reaches_the_clipboard_after_its_window_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    reads_in_pictures(&mut visual, "Invoice 42");
    visual.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_string("before".to_string())));
    let event = MenuEvent::CopyTextIn {
        path: "C:\\Work\\scan.png".to_string(),
    };
    // The window goes before the read's task first runs, so it is gone when the text is read.
    visual.update(|window, cx| {
        workspace.update(cx, |_, cx| Workspace::menu_command(&event, window, cx));
        window.remove_window();
    });
    cx.run_until_parked();
    assert_eq!(
        cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()))
            .as_deref(),
        Some("Invoice 42")
    );
}

#[gpui_kit::test]
fn the_window_actions_reach_the_explorer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    let tabs =
        |visual: &mut VisualTestContext| visual.update(|_, cx| explorer::explorer(cx).read(cx).panes()[0].tabs.len());
    assert_eq!(tabs(&mut visual), 1);
    visual.dispatch_action(actions::NewTab);
    visual.run_until_parked();
    assert_eq!(tabs(&mut visual), 2, "Ctrl+T opens a tab");
    visual.dispatch_action(actions::GridView);
    visual.run_until_parked();
    let view = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab().map(|t| t.view));
    assert_eq!(
        view,
        Some(ViewMode::Grid),
        "the grid view action switches the tab's view"
    );
}

#[gpui_kit::test]
fn disk_usage_shows_the_map_in_the_pane_and_the_list_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    let shown = |visual: &mut VisualTestContext| visual.update(|_, cx| shown_in(0, cx));
    assert_eq!(shown(&mut visual), Some(Shown::List));
    visual.dispatch_action(actions::DiskUsage);
    visual.run_until_parked();
    assert_eq!(shown(&mut visual), Some(Shown::DiskUsage), "the pane draws the map");
    // The list view action goes back to the list.
    visual.dispatch_action(actions::ListView);
    visual.run_until_parked();
    assert_eq!(shown(&mut visual), Some(Shown::List));
    let tab = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id());
    assert!(!visual.update(|_, cx| disk_usage::shows(cx, tab)));
}

/// Bug: with Glint in the tray, the password of an archive stayed in memory for days.
#[gpui_kit::test]
fn a_window_put_away_keeps_no_password(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the fake disk");
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::password_given));
    workspace.update(&mut visual, |workspace, cx| workspace.put_away(cx));
    let every_one = (Vec::new(), std::time::Duration::ZERO);
    assert_eq!(disk.forgettings(), [every_one], "whatever is on screen");
}

#[gpui_kit::test]
fn a_window_put_away_measures_no_folder_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the fake disk");
    let _gate = disk.hold_sizes();
    let tab = visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.calc_sizes(cx);
            e.active_tab_id()
        })
    });
    workspace.update(&mut visual, |workspace, cx| workspace.put_away(cx));
    assert_eq!(disk.sizes_stopped(), [tab.to_string()]);
}

/// A server's list of shares is no folder to measure: up from a share's map is the list, which no key turns into a map.
#[gpui_kit::test]
fn a_servers_list_of_shares_is_never_drawn_as_a_map(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (nas, films) = (r"\\nas", r"\\nas\films");
    let (mut visual, _workspace) = open_workspace_on(cx, false, |disk| {
        disk.folder(nas, vec![folder(nas, "films")]);
        disk.folder(films, vec![file(films, "a.mkv", 10, 0)]);
    });
    visual.update(|_, cx| {
        Workspace::explorer(cx, |e, cx| {
            e.navigate(Location::from_path(films), explorer::NavOptions::default(), cx);
        });
    });
    settle(&mut visual);
    visual.dispatch_action(actions::DiskUsage);
    settle(&mut visual);
    assert_eq!(place_shown(&mut visual).1, Some(Shown::DiskUsage));
    visual.dispatch_action(actions::Up);
    settle(&mut visual);
    let listed = |visual: &mut VisualTestContext| {
        let (path, shown, _) = place_shown(visual);
        path == nas && shown == Some(Shown::List)
    };
    assert!(listed(&mut visual), "the list of what the server shares");
    visual.dispatch_action(actions::DiskUsage);
    settle(&mut visual);
    assert!(listed(&mut visual), "Disk usage");
    visual.dispatch_action(actions::ToggleTimeMachine);
    settle(&mut visual);
    assert!(listed(&mut visual), "Time Machine");
}

#[gpui_kit::test]
fn toggle_time_machine_shows_scrubber_and_list_view_returns_to_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    let shown = |visual: &mut VisualTestContext| visual.update(|_, cx| shown_in(0, cx));
    assert_eq!(shown(&mut visual), Some(Shown::List));
    visual.dispatch_action(actions::ToggleTimeMachine);
    visual.run_until_parked();
    assert_eq!(shown(&mut visual), Some(Shown::TimeMachine));
    visual.dispatch_action(actions::ListView);
    visual.run_until_parked();
    assert_eq!(shown(&mut visual), Some(Shown::List));
    let tab = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id());
    assert!(!visual.update(|_, cx| time_machine::shows(cx, tab)));
}

/// Another program opens a folder whose tab shows its map, or Time Machine.
#[gpui_kit::test]
fn a_folder_opened_from_outside_has_its_files_on_screen_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace_on(cx, false, |_| {});
    let shown = |visual: &mut VisualTestContext| visual.update(|_, cx| shown_in(0, cx));
    let uncover = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| workspace.update(cx, |workspace, cx| workspace.uncover_files(window, cx)));
        visual.run_until_parked();
    };
    visual.dispatch_action(actions::DiskUsage);
    visual.run_until_parked();
    assert_eq!(shown(&mut visual), Some(Shown::DiskUsage));
    uncover(&mut visual);
    assert_eq!(shown(&mut visual), Some(Shown::List));
    visual.dispatch_action(actions::ToggleTimeMachine);
    visual.run_until_parked();
    assert_eq!(shown(&mut visual), Some(Shown::TimeMachine));
    uncover(&mut visual);
    assert_eq!(shown(&mut visual), Some(Shown::List));
}

/// A dialog's button that goes away when it is pressed leaves the keyboard in the dialog, so that Escape closes it.
#[gpui_kit::test]
fn escape_closes_a_dialog_whose_button_went_with_its_press(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    let version = glint_core::versions::Version {
        path: r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy1\Work\todo.txt".to_string(),
        root: r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy1\".to_string(),
        created: 1,
        exact: true,
        dir: false,
        size: 1,
        modified: 1,
        gone: false,
    };
    let source = versions::Source {
        previous: Arc::new(move |_| {
            let found = vec![version.clone()];
            Box::pin(async { Ok(found) })
        }),
        restore: Arc::new(|_, _, _| Box::pin(std::future::pending())),
        version_copy: Arc::new(|_| Box::pin(std::future::pending())),
        open_item: Arc::new(|_| Box::pin(std::future::pending())),
    };
    let path = r"C:\Work\todo.txt".to_string();
    visual.update(|window, cx| versions::open_with(window, cx, path, source, |_, _, _| {}));
    testing::settle(&mut visual, "the version", |cx| {
        testing::has_id(cx, ("versions-restore", 0usize))
    });
    let restore = |visual: &mut VisualTestContext| {
        testing::press(visual, "tab");
        testing::by_id(visual, ("versions-restore", 0usize)).focused() == Some(true)
    };
    assert!((0..10).any(|_| restore(&mut visual)), "Tab reaches Restore");
    testing::press(&mut visual, "enter");
    assert!(!testing::has_id(&mut visual, ("versions-restore", 0usize)));
    testing::press(&mut visual, "escape");
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
}

/// What Time Machine restored beside what's there goes again with Ctrl+Z.
#[gpui_kit::test]
fn an_item_restored_in_time_machine_is_taken_back_with_ctrl_z(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    let restored = TimeMachineEvent::Restored {
        folder: "C:\\Work".to_string(),
        path: "C:\\Work\\todo.txt".to_string(),
    };
    visual.update(|window, cx| Workspace::on_time_machine_event(&restored, window, cx));
    let explorer = visual.update(|_, cx| explorer::explorer(cx));
    let undo = visual.update(|_, cx| explorer.update(cx, |e, cx| e.undo(None, cx)));
    visual.foreground_executor().block_test(undo);
    visual.run_until_parked();
    visual.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("todo.txt").is_none());
        assert!(window.try_find_by_label("notes.txt").is_some());
    });
}

/// How many items are selected in the tab shown.
fn count_selected(visual: &mut VisualTestContext) -> usize {
    visual.update(|_, cx| {
        let explorer = explorer::explorer(cx).read(cx);
        explorer.active_tab().map_or(0, |tab| tab.selection.len())
    })
}

#[gpui_kit::test]
fn a_selection_lost_to_escape_comes_back_with_a_key(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (view, shown) in [(ViewMode::List, Shown::List), (ViewMode::Grid, Shown::Grid)] {
        let (mut visual, _workspace, _disk) = window_on_notes(cx, view, shown);
        testing::press(&mut visual, "ctrl-a");
        let all = count_selected(&mut visual);
        assert!(all > 1, "{view:?}");
        for (key, left) in [("escape", 0), ("ctrl-shift-a", all), ("ctrl-shift-a", 0)] {
            testing::press(&mut visual, key);
            assert_eq!(count_selected(&mut visual), left, "{view:?}: {key}");
        }
    }
}

/// Delete once the box has closed would take what the key selected behind it.
#[gpui_kit::test]
fn a_lost_selection_doesnt_come_back_while_a_name_is_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (view, shown) in [(ViewMode::List, Shown::List), (ViewMode::Grid, Shown::Grid)] {
        let (mut visual, _workspace, _disk) = window_on_notes(cx, view, shown);
        for key in ["ctrl-a", "escape"] {
            testing::press(&mut visual, key);
        }
        visual.update(|_, cx| {
            Workspace::explorer(cx, |e, cx| e.select_only(Some(Path::new(r"C:\Work\notes.txt")), cx));
        });
        testing::press(&mut visual, "f2");
        wait_for_the_rename_box(&mut visual);
        testing::press(&mut visual, "ctrl-shift-a");
        assert_eq!(count_selected(&mut visual), 1, "{view:?}");
    }
}

/// An item too small for a block of its own would be selected there unseen.
#[gpui_kit::test]
fn no_key_selects_several_items_on_the_map(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace, _disk) = window_on_notes(cx, ViewMode::List, Shown::List);
    for key in ["ctrl-a", "escape"] {
        testing::press(&mut visual, key);
    }
    visual.dispatch_action(actions::DiskUsage);
    settle(&mut visual);
    assert_eq!(place_shown(&mut visual).1, Some(Shown::DiskUsage));
    visual.update(|window, cx| {
        window.render_frame(cx);
        workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
    });
    for key in ["ctrl-a", "ctrl-shift-a"] {
        testing::press(&mut visual, key);
        assert_eq!(count_selected(&mut visual), 0, "{key}");
    }
}

#[gpui_kit::test]
fn ctrl_m_pairs_the_two_files_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    let pair = |visual: &mut VisualTestContext| {
        let pair = visual.update(|_, cx| compare_pair(explorer::explorer(cx).read(cx)));
        pair.map(|pair| (pair.left, pair.right))
    };
    assert_eq!(pair(&mut visual), None, "nothing selected");
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| e.select_only(Some(Path::new("C:\\Work\\notes.txt")), cx));
    });
    assert_eq!(pair(&mut visual), None, "one file and one pane");
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            if let Some(rows) = e.active_tab().map(|t| t.rows.clone()) {
                e.select_all(&rows, cx);
            }
        });
    });
    // A folder and two files: three chosen, not a pair.
    assert_eq!(pair(&mut visual), None, "three items aren't a pair");
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.select_only(Some(Path::new("C:\\Work\\notes.txt")), cx);
            e.toggle_selected(Path::new("C:\\Work\\todo.txt"), cx);
        });
    });
    assert_eq!(
        pair(&mut visual),
        Some(("C:\\Work\\notes.txt".to_string(), "C:\\Work\\todo.txt".to_string())),
        "the two files, in the rows' order"
    );
}

/// The keys bound to `action` where the keyboard is in the window, written as GPUI parses them ("ctrl-l").
fn keys_for(visual: &mut VisualTestContext, workspace: &Entity<Workspace>, action: &dyn Action) -> Vec<String> {
    visual.update(|window, cx| {
        let focus = workspace.read(cx).focus.clone();
        window
            .bindings_for_action_in(action, &focus)
            .iter()
            .map(|binding| {
                binding
                    .keystrokes()
                    .iter()
                    .map(|keystroke| keystroke.unparse(OperatingSystem::Windows))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    })
}

/// Bug: only a right-click on its heading led to the list's columns. Ctrl+K's command opens the same menu, whichever part
/// of the window has the keyboard, and gives the keyboard back.
#[gpui_kit::test]
fn the_lists_columns_are_chosen_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    visual.update(|_, cx| choose_view(ViewMode::List, cx));
    settle(&mut visual);
    visual.update(|window, cx| workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx)));
    settle(&mut visual);
    let keyboard = visual.update(|window, cx| window.focused(cx));
    assert!(!testing::has(&mut visual, "Dimensions"));
    visual.dispatch_action(actions::ChooseColumns);
    settle(&mut visual);
    let ticked = |visual: &mut VisualTestContext| {
        let column = testing::element(visual, "Dimensions").expect("the menu of the columns");
        column.checked()
    };
    assert_eq!(ticked(&mut visual), Some(false));
    testing::click_label(&mut visual, "Dimensions");
    settle(&mut visual);
    assert_eq!(visual.update(|window, cx| window.focused(cx)), keyboard);
    visual.dispatch_action(actions::ChooseColumns);
    settle(&mut visual);
    assert_eq!(ticked(&mut visual), Some(true));
    testing::press(&mut visual, "escape");
    assert!(!testing::has(&mut visual, "Dimensions"));
    assert_eq!(visual.update(|window, cx| window.focused(cx)), keyboard);
}

/// Puts the keyboard in the window, as a click on it would.
fn focus_window(visual: &mut VisualTestContext, workspace: &Entity<Workspace>) {
    visual.update(|window, cx| {
        window.render_frame(cx);
        workspace.update(cx, |workspace, cx| window.focus(&workspace.focus, cx));
        window.render_frame(cx);
    });
}

#[gpui_kit::test]
fn explorer_tsx_keys_beyond_the_shortcut_sheet_are_bound_in_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    focus_window(&mut visual, &workspace);
    let has = |keys: &[String], wanted: &[&str]| wanted.iter().all(|key| keys.iter().any(|k| k == key));
    // Ctrl+E and F3 find, Alt+D and F4 type a path, Ctrl+R refreshes: next to Ctrl+F, Ctrl+L and F5.
    assert!(has(
        &keys_for(&mut visual, &workspace, &actions::SearchHere),
        &["ctrl-f", "ctrl-e", "f3"]
    ));
    assert!(has(
        &keys_for(&mut visual, &workspace, &actions::FocusAddress),
        &["ctrl-l", "alt-d", "f4"]
    ));
    assert!(has(
        &keys_for(&mut visual, &workspace, &actions::Refresh),
        &["f5", "ctrl-r"]
    ));
    // Ctrl+Shift+9 for columns and Ctrl+Shift+1 for photos; the grid zooms on Ctrl++ and Ctrl+_ as well as Ctrl+= and
    // Ctrl+-.
    assert!(has(
        &keys_for(&mut visual, &workspace, &actions::ColumnsView),
        &["ctrl-shift-9"]
    ));
    assert!(has(
        &keys_for(&mut visual, &workspace, &actions::PhotosView),
        &["ctrl-shift-1"]
    ));
    assert!(has(
        &keys_for(&mut visual, &workspace, &actions::GridLarger),
        &["ctrl-=", "ctrl-shift-=", "ctrl-+"]
    ));
    assert!(has(
        &keys_for(&mut visual, &workspace, &actions::GridSmaller),
        &["ctrl--", "ctrl-shift--"]
    ));
}

#[gpui_kit::test]
fn the_keys_do_what_they_are_bound_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    focus_window(&mut visual, &workspace);
    for (keys, wanted) in [("ctrl-shift-9", ViewMode::Columns), ("ctrl-shift-1", ViewMode::Photos)] {
        visual.update(|window, cx| window.press(keys, cx));
        visual.run_until_parked();
        let view = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab().map(|t| t.view));
        assert_eq!(view, Some(wanted), "{keys}");
    }
    // F4 opens the address for typing.
    let editing = |visual: &mut VisualTestContext, workspace: &Entity<Workspace>| {
        visual.update(|_, cx| workspace.read(cx).address.read(cx).is_editing())
    };
    assert!(!editing(&mut visual, &workspace));
    visual.update(|window, cx| window.press("f4", cx));
    visual.run_until_parked();
    assert!(editing(&mut visual, &workspace), "F4 types a path");
}

/// Windows repeats a key that is held. The repeats neither close Quick Look nor open it again, whether the Space opened it
/// or is there to close it.
#[gpui_kit::test]
fn quick_look_is_there_while_space_is_held_and_stays_after_a_tap(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace, _disk) = window_on_notes(cx, ViewMode::List, Shown::List);
    let is_open = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(WindowExt::has_active_dialog)
    };
    // Presses Space and holds it for so many repeats, and says whether Quick Look was open at the press and at each.
    let press = |visual: &mut VisualTestContext, repeats: usize| -> Vec<bool> {
        let down = |nth: usize| {
            visual.update(|window, cx| window.key_down("space", nth > 0, cx));
            let open = is_open(visual);
            visual.executor().advance_clock(std::time::Duration::from_millis(200));
            open
        };
        (0..=repeats).map(down).collect()
    };
    let open_once_let_go = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| window.key_up("space", cx));
        is_open(visual)
    };
    assert_eq!(press(&mut visual, 4), [true; 5]);
    assert!(
        !open_once_let_go(&mut visual),
        "held, it is there only while Space is down"
    );
    // A slow tap, in which the key repeats once.
    assert_eq!(press(&mut visual, 1), [true; 2]);
    assert!(open_once_let_go(&mut visual), "a tap leaves it open");
    assert_eq!(press(&mut visual, 4), [true; 5]);
    assert!(!open_once_let_go(&mut visual), "the next Space closes it, held or not");
}

/// A question about the item is asked over Quick Look, which has the keyboard again after the answer. One notice at a time
/// says what was deleted there.
#[gpui_kit::test]
fn files_are_deleted_one_after_another_in_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace, disk) = window_on_notes(cx, ViewMode::List, Shown::List);
    let shows = |visual: &mut VisualTestContext, name: &str| {
        let label = format!("Quick Look: {name}");
        testing::settle(visual, &label, |visual| testing::has(visual, &label));
    };
    let notices = |visual: &mut VisualTestContext| visual.update(|window, cx| window.notifications(cx).len());
    testing::press(&mut visual, "space");
    // notes.txt is of 120 bytes, and todo.txt of 80.
    disk.set_bin_limit(100);
    for (answer, then) in [("confirm-cancel", "notes.txt"), ("confirm-ok", "todo.txt")] {
        testing::press(&mut visual, "delete");
        testing::click(&mut visual, answer);
        shows(&mut visual, then);
    }
    assert_eq!((disk.bin_names(), notices(&mut visual)), (Vec::new(), 0));
    testing::press(&mut visual, "delete");
    shows(&mut visual, "src");
    assert_eq!(notices(&mut visual), 1);
    testing::press(&mut visual, "delete");
    assert!(!visual.update(WindowExt::has_active_dialog));
    assert_eq!(disk.bin_names(), ["src", "todo.txt"]);
    assert_eq!(notices(&mut visual), 1, "the newer one took the older one's place");
}

#[gpui_kit::test]
fn ctrl_shift_l_goes_to_the_copied_path_from_the_files_and_from_the_address(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| {
        disk.on_resolve("C:\\Work", "C:\\Work", true);
        disk.on_resolve("C:\\Work\\src", "C:\\Work\\src", true);
    });
    let board = Board::default();
    visual.update(|_, cx| aware::init_with(cx, board.sources()));
    let path = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| explorer::explorer(cx).read(cx).current_location().text().into_owned())
    };
    focus_window(&mut visual, &workspace);
    board.put(Clip::Path("C:\\Work\\src".into()));
    testing::press(&mut visual, "ctrl-shift-l");
    assert_eq!(path(&mut visual), "C:\\Work\\src");
    testing::press(&mut visual, "ctrl-l");
    board.put(Clip::Path("C:\\Work".into()));
    testing::press(&mut visual, "ctrl-shift-l");
    assert_eq!(path(&mut visual), "C:\\Work");
}

#[gpui_kit::test]
fn the_docks_button_goes_to_the_copied_path(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace_on(cx, false, |disk| disk.on_resolve("C:\\Work", "C:\\Work", true));
    // Wide enough for the button: a narrower dock has it in a menu.
    visual.simulate_resize(size(px(2400.), px(800.)));
    let board = Board::default();
    board.put(Clip::Path("C:\\Work".into()));
    visual.update(|_, cx| {
        aware::init_with(cx, board.sources());
        aware::shared(cx).update(cx, aware::Aware::look_at_clipboard);
    });
    settle(&mut visual);
    let explorer = visual.update(|_, cx| explorer::explorer(cx));
    explorer.update(&mut visual, |e, cx| {
        e.navigate(
            Location::from_path("C:\\Work\\src"),
            explorer::NavOptions::default(),
            cx,
        );
    });
    settle(&mut visual);
    testing::click_label(&mut visual, "Go to copied path");
    settle(&mut visual);
    let path = explorer.read_with(&visual, |e, _| e.current_location().text().into_owned());
    assert_eq!(path, "C:\\Work");
}

#[gpui_kit::test]
fn the_mouses_side_buttons_walk_the_history(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx, false);
    let path = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| explorer::explorer(cx).read(cx).current_location().text().into_owned())
    };
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate(
                Location::from_path("C:\\Work\\src"),
                explorer::NavOptions::default(),
                cx,
            );
        });
    });
    settle(&mut visual);
    assert_eq!(path(&mut visual), "C:\\Work\\src");
    let over_the_files = bounds_of(&mut visual, "content").center();
    // Mouse 4 goes back, Mouse 5 forward.
    visual.update(|window, cx| window.pointer_up(over_the_files, MouseButton::Navigate(NavigationDirection::Back), cx));
    settle(&mut visual);
    assert_eq!(path(&mut visual), "C:\\Work");
    visual.update(|window, cx| {
        window.pointer_up(over_the_files, MouseButton::Navigate(NavigationDirection::Forward), cx);
    });
    settle(&mut visual);
    assert_eq!(path(&mut visual), "C:\\Work\\src");
}

#[gpui_kit::test]
fn backspace_and_the_side_buttons_bring_back_the_search_a_folder_was_opened_from(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let shown = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            let explorer = explorer::explorer(cx);
            let tab = explorer.read(cx).active_tab().expect("a tab");
            (
                tab.location.text().into_owned(),
                tab.find.as_ref().map(|find| find.query.clone()),
            )
        })
    };
    // A search in C:\Work, and a folder opened from its results.
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.set_filter("src", None, cx);
            e.run_find("src", &explorer::Wider::default(), cx).detach();
        });
    });
    settle(&mut visual);
    assert_eq!(shown(&mut visual), ("C:\\Work".into(), Some("src".into())));
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate(
                Location::from_path("C:\\Work\\src"),
                explorer::NavOptions::default(),
                cx,
            );
        });
    });
    settle(&mut visual);
    assert_eq!(shown(&mut visual), ("C:\\Work\\src".into(), None));
    // Backspace in the list: the results again, the folder opened from them selected.
    visual.update(|window, cx| {
        window.render_frame(cx);
        workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
        window.render_frame(cx);
        window.press("backspace", cx);
    });
    settle(&mut visual);
    assert_eq!(shown(&mut visual), ("C:\\Work".into(), Some("src".into())));
    let focused = visual.update(|_, cx| {
        let explorer = explorer::explorer(cx);

        explorer
            .read(cx)
            .active_tab()
            .and_then(|t| t.selection.focus().map(Path::to_path_buf))
    });
    assert_eq!(focused.as_deref(), Some(Path::new("C:\\Work\\src")));
    assert_eq!(role_of(&mut visual, "Back to Work (Alt+Left)"), Some(Role::Button));
    assert_eq!(role_of(&mut visual, "Forward to src (Alt+Right)"), Some(Role::Button));
    // Mouse 4: the folder the search began in. Mouse 5: the results once more.
    let over_the_files = bounds_of(&mut visual, "content").center();
    // A real side button presses before it lets go (the press is what wakes the pointer after typing).
    let side = |visual: &mut VisualTestContext, button: NavigationDirection| {
        visual.update(|window, cx| {
            window.pointer_down(over_the_files, MouseButton::Navigate(button), cx);
            window.pointer_up(over_the_files, MouseButton::Navigate(button), cx);
        });
    };
    side(&mut visual, NavigationDirection::Back);
    settle(&mut visual);
    assert_eq!(shown(&mut visual), ("C:\\Work".into(), None));
    assert_eq!(
        role_of(&mut visual, "Forward to the results for “src” (Alt+Right)"),
        Some(Role::Button)
    );
    side(&mut visual, NavigationDirection::Forward);
    settle(&mut visual);
    assert_eq!(shown(&mut visual), ("C:\\Work".into(), Some("src".into())));
    // Backspace in the list with nothing to go back to: up.
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\Work\\src")), cx));
    });
    settle(&mut visual);
    visual.update(|window, cx| {
        window.render_frame(cx);
        workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
        window.render_frame(cx);
        window.press("backspace", cx);
    });
    settle(&mut visual);
    assert_eq!(shown(&mut visual).0, "C:\\Work");
}

/// The folder the active tab shows, what its pane draws, and the item the keyboard is on.
fn place_shown(visual: &mut VisualTestContext) -> (String, Option<Shown>, Option<PathBuf>) {
    visual.update(|_, cx| {
        let explorer = explorer::explorer(cx).read(cx);
        let focus = explorer.active_tab().and_then(|tab| tab.selection.focus());
        let path = explorer.current_location().text().into_owned();
        (path, shown_in(0, cx), focus.map(Path::to_path_buf))
    })
}

#[gpui_kit::test]
fn ctrl_backspace_in_the_files_goes_up_a_folder_a_press_until_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| {
        disk.folder("C:\\", vec![folder("C:\\", "Work")]);
    });
    // C:\Work opens as a grid and the folders around it as lists.
    let mut saved = AppState::default();
    for (path, view) in [
        ("C:\\", ViewMode::List),
        ("C:\\Work", ViewMode::Grid),
        ("C:\\Work\\src", ViewMode::List),
    ] {
        let own = FolderViewPatch {
            view: Some(view),
            ..FolderViewPatch::default()
        };
        saved.set_folder_view(&Location::parse(path), Some(own), 1);
    }
    visual.update(|_, cx| {
        Workspace::explorer(cx, |e, cx| {
            e.set_memory(explorer::Memory::from_app_state(saved), cx);
            e.navigate(
                Location::from_path("C:\\Work\\src"),
                explorer::NavOptions::default(),
                cx,
            );
        });
    });
    settle(&mut visual);
    visual.update(|window, cx| {
        window.render_frame(cx);
        workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
    });
    // The keyboard is put in the files once: it goes along from one view to the next.
    for (above, drawn, left) in [
        ("C:\\Work", Shown::Grid, Some("C:\\Work\\src")),
        ("C:\\", Shown::List, Some("C:\\Work")),
        ("", Shown::ThisPc, None),
        ("", Shown::ThisPc, None),
    ] {
        testing::press(&mut visual, "ctrl-backspace");
        assert_eq!(
            place_shown(&mut visual),
            (above.into(), Some(drawn), left.map(PathBuf::from))
        );
    }
}

/// `C:\\Downloads` is a place in the sidebar, and what it holds is told by the disk.
fn window_with_downloads(cx: &mut TestAppContext) -> (VisualTestContext, FakeDisk) {
    let mut kept = None;
    let (visual, _workspace) = open_workspace_on(cx, false, |disk| {
        disk.folder("C:\\", vec![folder("C:\\", "Downloads"), folder("C:\\", "Work")]);
        disk.folder("C:\\Downloads", Vec::new());
        disk.set_known(vec![explorer::KnownFolder {
            id: explorer::KnownId::Downloads,
            name: "Downloads",
            path: "C:\\Downloads".into(),
        }]);
        kept = Some(disk.clone());
    });
    (visual, kept.expect("the window's disk"))
}

#[gpui_kit::test]
fn after_a_click_in_the_sidebar_the_keys_act_on_the_folder_it_opened(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, disk) = window_with_downloads(cx);
    disk.set_clipboard(&["C:\\Work\\notes.txt"], explorer::ClipboardMode::Copy);
    testing::click_label(&mut visual, "Downloads");
    settle(&mut visual);
    assert_eq!(place_shown(&mut visual).0, "C:\\Downloads");
    for (key, there) in [
        ("ctrl-v", &["notes.txt"][..]),
        ("ctrl-z", &[]),
        ("ctrl-y", &["notes.txt"]),
    ] {
        testing::press(&mut visual, key);
        settle(&mut visual);
        assert_eq!(disk.names("C:\\Downloads"), there, "{key}");
    }
    // The test's window isn't a real one that Properties could lie over, and a notice says that they couldn't be shown.
    let notices = |visual: &mut VisualTestContext| visual.update(|window, cx| window.notifications(cx).len());
    let before = notices(&mut visual);
    testing::press(&mut visual, "alt-enter");
    settle(&mut visual);
    assert_eq!(notices(&mut visual), before + 1);
    testing::press(&mut visual, "backspace");
    settle(&mut visual);
    assert_eq!(place_shown(&mut visual).0, "C:\\Work");
}

/// #173: with the keyboard outside the files, Ctrl+V did nothing.
#[gpui_kit::test]
fn ctrl_v_pastes_into_the_folder_shown_wherever_the_keyboard_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| {
        disk.folder("C:\\Other", vec![file("C:\\Other", "new.txt", 1, 0)]);
        kept = Some(disk.clone());
    });
    let disk = kept.expect("the window's disk");
    disk.set_clipboard(&["C:\\Other\\new.txt"], explorer::ClipboardMode::Copy);
    let before = disk.names("C:\\Work").len();
    let paste = |visual: &mut VisualTestContext| {
        testing::press(visual, "ctrl-v");
        settle(visual);
        disk.names("C:\\Work").len() - before
    };
    let to_the_window = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            let keyboard = workspace.read(cx).focus.clone();
            window.focus(&keyboard, cx);
        });
        settle(visual);
    };
    to_the_window(&mut visual);
    assert_eq!(paste(&mut visual), 1);

    // A text box has the key for itself.
    testing::press(&mut visual, "ctrl-l");
    assert_eq!(paste(&mut visual), 1);
    testing::press(&mut visual, "escape");

    // Not under a dialog, nor with the map in the files' place.
    to_the_window(&mut visual);
    visual.update(crate::dialogs::shortcuts::open);
    settle(&mut visual);
    assert_eq!(paste(&mut visual), 1);
    testing::press(&mut visual, "escape");
    visual.dispatch_action(actions::DiskUsage);
    to_the_window(&mut visual);
    assert_eq!(paste(&mut visual), 1);
}

/// The preview of a text is drawn by what a text box is made of, which has a Ctrl+V of its own.
#[gpui_kit::test]
fn ctrl_v_in_the_preview_of_a_text_pastes_into_the_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let files = a11y_tests::Files::new("paste");
    let (mut visual, workspace, disk) = a11y_tests::open_workspace_on(cx, &files, false);
    a11y_tests::select(&mut visual, &workspace, &files, &["notes.txt"]);
    disk.folder("C:\\Other", vec![file("C:\\Other", "new.txt", 1, 0)]);
    disk.set_clipboard(&["C:\\Other\\new.txt"], explorer::ClipboardMode::Copy);

    let text = bounds_of(&mut visual, "text-preview").center();
    testing::press_at(&mut visual, text, 1);
    let has_the_keyboard = visual.update(|window, _| window.context_stack().iter().any(|part| part.contains("Input")));
    assert!(has_the_keyboard);
    testing::press(&mut visual, "ctrl-v");
    settle(&mut visual);
    assert!(disk.names(&files.path()).contains(&"new.txt".to_string()));
}

#[gpui_kit::test]
fn this_pc_has_the_keyboard_without_a_click(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _disk) = window_with_downloads(cx);
    let this_pc = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            Workspace::explorer(cx, |e, cx| {
                e.navigate(Location::Place(Place::ThisPc), explorer::NavOptions::default(), cx);
            });
        });
        settle(visual);
        assert_eq!(place_shown(visual).1, Some(Shown::ThisPc));
    };
    this_pc(&mut visual);
    testing::press(&mut visual, "backspace");
    assert_eq!(place_shown(&mut visual).0, "C:\\Work");
    this_pc(&mut visual);
    testing::press(&mut visual, "down");
    testing::press(&mut visual, "enter");
    assert_eq!(place_shown(&mut visual).0, "C:\\Downloads");
}

#[gpui_kit::test]
fn ctrl_backspace_on_the_map_goes_up_to_the_map_of_the_folder_above(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    visual.update(|_, cx| {
        Workspace::explorer(cx, |e, cx| {
            e.navigate(
                Location::from_path("C:\\Work\\src"),
                explorer::NavOptions::default(),
                cx,
            );
        });
    });
    settle(&mut visual);
    visual.dispatch_action(actions::DiskUsage);
    settle(&mut visual);
    visual.update(|window, cx| {
        window.render_frame(cx);
        workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
    });
    testing::press(&mut visual, "ctrl-backspace");
    let (path, drawn, _) = place_shown(&mut visual);
    assert_eq!((path.as_str(), drawn), ("C:\\Work", Some(Shown::DiskUsage)));
}

/// What the text box named `name` holds, when it is on screen.
fn typed(visual: &mut VisualTestContext, name: &str) -> Option<String> {
    testing::element(visual, name).and_then(|field| field.value().map(str::to_string))
}

/// Ctrl+Backspace deletes a word wherever text is typed, and goes nowhere from there: not even with nothing left to
/// delete.
#[gpui_kit::test]
fn ctrl_backspace_in_a_text_box_deletes_a_word_and_never_goes_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    // The rename box, in the list and in the grid.
    for view in [ViewMode::List, ViewMode::Grid] {
        visual.update(|window, cx| {
            choose_view(view, cx);
            window.render_frame(cx);
            workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
            Workspace::explorer(cx, |e, cx| e.begin_rename(Some(Path::new("C:\\Work\\notes.txt")), cx));
        });
        for _ in 0..2 {
            settle(&mut visual);
            visual.update(TestWindowExt::render_frame);
        }
        // "notes" is selected: typing replaces it.
        visual.update(|window, cx| window.input("two words", cx));
        for left in ["two .txt", ".txt", ".txt"] {
            testing::press(&mut visual, "ctrl-backspace");
            assert_eq!(typed(&mut visual, "New name").as_deref(), Some(left), "{view:?}");
        }
        assert_eq!(place_shown(&mut visual).0, "C:\\Work", "{view:?}");
        testing::press(&mut visual, "escape");
    }
    // The address, and the search box.
    visual.dispatch_action(actions::FocusAddress);
    settle(&mut visual);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.input("two words", cx);
    });
    for left in ["two ", "", ""] {
        testing::press(&mut visual, "ctrl-backspace");
        assert_eq!(typed(&mut visual, "Address").as_deref(), Some(left));
    }
    testing::press(&mut visual, "escape");
    visual.dispatch_action(actions::SearchHere);
    settle(&mut visual);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.input("two words", cx);
    });
    for left in ["two ", "", ""] {
        testing::press(&mut visual, "ctrl-backspace");
        let filter = visual.update(|_, cx| {
            explorer::explorer(cx)
                .read(cx)
                .active_tab()
                .map(|tab| tab.filter.clone())
        });
        assert_eq!(filter.as_deref(), Some(left));
    }
    assert_eq!(place_shown(&mut visual).0, "C:\\Work");
}

/// With nothing left to delete a text box passes Backspace on, and in the files that key goes back a folder, or up.
#[gpui_kit::test]
fn backspace_in_an_emptied_rename_box_leaves_the_box_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (view, shown) in [(ViewMode::List, Shown::List), (ViewMode::Grid, Shown::Grid)] {
        let (mut visual, _workspace, disk) = window_on_notes(cx, view, shown);
        // The folder above, for a Backspace that goes up.
        disk.folder("C:\\", vec![folder("C:\\", "Work")]);
        testing::press(&mut visual, "f2");
        wait_for_the_rename_box(&mut visual);
        for key in ["ctrl-a", "backspace", "backspace"] {
            testing::press(&mut visual, key);
        }
        assert_eq!(typed(&mut visual, "New name").as_deref(), Some(""), "{view:?}");
        assert_eq!(place_shown(&mut visual).0, "C:\\Work", "{view:?}");
    }
}

#[gpui_kit::test]
fn properties_open_windows_dialog_on_disk_and_point_at_the_preview_pane_inside_an_archive(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx, false);
    let said = |visual: &mut VisualTestContext| visual.update(|window, cx| window.notifications(cx).len());
    // On disk Windows' own dialog opens. The test window has no host window to own it, so the one notice is
    // that failure, and none points at the preview pane.
    visual.dispatch_action(actions::Properties);
    settle(&mut visual);
    assert_eq!(said(&mut visual), 1);
    // It is of the folder shown, or of everything selected.
    let paths = |visual: &mut VisualTestContext| visual.update(|_, cx| Workspace::with_properties(cx));
    assert_eq!(paths(&mut visual), [PathBuf::from("C:\\Work")]);
    let all = visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            let rows = e.active_tab().map(|tab| tab.rows.clone()).unwrap_or_default();
            e.select_all(&rows, cx);
            e.selected_paths()
        })
    });
    assert!(all.len() > 1, "{all:?}");
    assert_eq!(paths(&mut visual), all);
    // Inside an archive: File Explorer has none, the preview pane has the details.
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate(
                Location::from_path("C:\\Work\\pack.zip"),
                explorer::NavOptions::default(),
                cx,
            );
        });
    });
    settle(&mut visual);
    visual.dispatch_action(actions::Properties);
    settle(&mut visual);
    assert_eq!(said(&mut visual), 2, "a notice points at the preview pane");
}

#[gpui_kit::test]
fn copy_path_with_nothing_selected_copies_the_folders_own_path(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx, false);
    visual.dispatch_action(actions::CopyPath);
    settle(&mut visual);
    let copied = visual.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("C:\\Work"));
    // With items selected, theirs.
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| e.select_only(Some(Path::new("C:\\Work\\notes.txt")), cx));
    });
    visual.dispatch_action(actions::CopyPath);
    settle(&mut visual);
    let copied = visual.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("C:\\Work\\notes.txt"));
    // With the clipboard held by another program, nothing is copied and a notice says so.
    let _held = testing::held_clipboard(&mut visual, "before");
    visual.dispatch_action(actions::CopyPath);
    settle(&mut visual);
    assert_eq!(testing::clipboard_text(&mut visual).as_deref(), Some("before"));
    assert!(testing::take_down_not_copied(&mut visual));
}

#[gpui_kit::test]
fn arabic_mirrors_the_window_and_still_names_everything(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, true);
    // The sidebar goes to the other side.
    assert!(bounds_of(&mut visual, "sidebar").origin.x > bounds_of(&mut visual, "content").origin.x);
    // Named in the interface's language.
    assert_eq!(role_of(&mut visual, &t!("Files")), Some(Role::ListBox));
    assert_eq!(role_of(&mut visual, &t!("Places")), Some(Role::Navigation));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_sidebars_edge_drags_its_width_within_its_limits_and_the_sheet_takes_the_rest(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    let sidebar = bounds_of(&mut visual, "sidebar");
    assert_eq!(sidebar.size.width, SIDEBAR_START);
    // The sheet starts where the sidebar ends: nothing between them.
    assert_eq!(bounds_of(&mut visual, "content").left(), sidebar.right());
    let edge = point(sidebar.right(), sidebar.center().y);
    visual.update(|window, cx| {
        window.pointer_down(edge, MouseButton::Left, cx);
        window.pointer_move(point(edge.x + px(60.), edge.y), Some(MouseButton::Left), cx);
    });
    let dragged = bounds_of(&mut visual, "sidebar");
    assert_eq!(dragged.size.width, SIDEBAR_START + px(60.));
    assert_eq!(bounds_of(&mut visual, "content").left(), dragged.right());
    // Never past its limits, however far the pointer goes (to the far side of the files here); letting go ends
    // the drag.
    let far = point(bounds_of(&mut visual, "content").right() - px(10.), edge.y);
    assert!(
        far.x - edge.x > SIDEBAR.end - SIDEBAR_START,
        "the test window is too narrow to tell"
    );
    visual.update(|window, cx| {
        window.pointer_move(far, Some(MouseButton::Left), cx);
        window.pointer_up(far, MouseButton::Left, cx);
        window.pointer_move(point(px(20.), edge.y), None, cx);
    });
    let widest = bounds_of(&mut visual, "sidebar");
    assert_eq!(widest.size.width, SIDEBAR.end);
    // A double-click on it puts it back, when both clicks were on it.
    let edge = point(widest.right(), edge.y);
    testing::second_click_at(&mut visual, edge);
    assert_eq!(bounds_of(&mut visual, "sidebar").size.width, SIDEBAR.end);
    for count in 1..=2 {
        testing::press_at(&mut visual, edge, count);
    }
    assert_eq!(bounds_of(&mut visual, "sidebar").size.width, SIDEBAR_START);
}

/// Bug: the sidebar was 240 px wide again at the next start.
#[gpui_kit::test]
fn the_sidebars_width_is_kept_for_the_next_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    let kept = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            let next = cx.new(|cx| Workspace::new(window, cx));
            (state::settings(cx).sidebar_width, next.read(cx).sidebar_width)
        })
    };
    let edge = bounds_of(&mut visual, "sidebar").right_center();
    // A click alone keeps nothing.
    visual.update(|window, cx| window.drag(edge, edge, cx));
    assert_eq!(kept(&mut visual), (None, SIDEBAR_START));
    let to = edge + point(px(60.), px(0.));
    visual.update(|window, cx| window.drag(edge, to, cx));
    assert_eq!(kept(&mut visual), (Some(300.), px(300.)));
    for count in 1..=2 {
        testing::press_at(&mut visual, to, count);
    }
    assert_eq!(kept(&mut visual), (None, SIDEBAR_START));
    // A settings file that somebody wrote a width in that no sidebar has.
    visual.update(|_, cx| state::update(cx, |settings| settings.sidebar_width = Some(9000.)));
    assert_eq!(kept(&mut visual).1, SIDEBAR.end);
}

#[gpui_kit::test]
fn in_arabic_the_sidebars_edge_is_its_left_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, true);
    let sidebar = bounds_of(&mut visual, "sidebar");
    // The sheet ends where the sidebar starts, and begins at the window's own edge.
    assert_eq!(bounds_of(&mut visual, "content").right(), sidebar.left());
    assert_eq!(bounds_of(&mut visual, "content").left(), px(0.));
    let edge = point(sidebar.left(), sidebar.center().y);
    visual.update(|window, cx| {
        window.pointer_down(edge, MouseButton::Left, cx);
        window.pointer_move(point(edge.x - px(40.), edge.y), Some(MouseButton::Left), cx);
        window.pointer_up(point(edge.x - px(40.), edge.y), MouseButton::Left, cx);
    });
    assert_eq!(bounds_of(&mut visual, "sidebar").size.width, SIDEBAR_START + px(40.));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_sheet_is_part_of_the_window_and_runs_to_its_end_and_bottom_edges(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    let window = visual.update(|window, _| window.viewport_size());
    let (sheet, sidebar) = (bounds_of(&mut visual, "content"), bounds_of(&mut visual, "sidebar"));
    // No gap round it (a card standing off the frame showed the window's light as strips cut by the frame):
    // it starts under the bar beside the rail, and ends where the window does.
    assert_eq!(sheet.top(), sidebar.top());
    assert_eq!(sheet.left(), sidebar.right());
    assert_eq!((sheet.right(), sheet.bottom()), (window.width, window.height));
    // The dock is its last strip, at the window's bottom edge; the rail keeps a little air under its last row.
    let dock = bounds_of(&mut visual, "dock");
    assert_eq!((dock.bottom(), dock.right()), (window.height, window.width));
    assert_eq!(sidebar.bottom(), window.height);
}

/// The windows the app's spawner was asked for, parsed.
fn record_windows(visual: &mut VisualTestContext) -> Arc<std::sync::Mutex<Vec<secondary::Spawn>>> {
    let spawned = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = spawned.clone();
    visual.update(|_, cx| {
        secondary::use_spawner(
            cx,
            Arc::new(move |spawn: &secondary::Spawn| {
                seen.lock().unwrap_or_else(PoisonError::into_inner).push(spawn.clone());
                Ok(())
            }),
        );
    });
    spawned
}

/// Lets the window's ask finish: the window it starts is started on the test's executor (the spawner is the
/// test's), so once nothing is left to run, it has been started.
fn settle(visual: &mut VisualTestContext) {
    visual.run_until_parked();
}

#[gpui_kit::test]
fn new_window_starts_another_glint_on_the_folder_shown_or_the_one_asked_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    let spawned = record_windows(&mut visual);
    // Ctrl+N: the folder shown.
    visual.dispatch_action(actions::NewWindow);
    settle(&mut visual);
    // "Open in new window" on a folder, from the menus and the palette.
    let src = Location::from_path("C:\\Work\\src");
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.open_in_new_window(Some(&src), cx)));
    settle(&mut visual);
    let windows: Vec<_> = spawned
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .map(|spawn| (spawn.exe.clone(), secondary::parse(spawn.args.clone())))
        .collect();
    assert_eq!(windows.len(), 2);
    for (exe, _) in &windows {
        assert_eq!(*exe, std::env::current_exe().expect("this program"));
    }
    let folders: Vec<_> = windows
        .iter()
        .filter_map(|(_, parsed)| parsed.clone().ok().flatten())
        .map(|w| w.folder)
        .collect();
    assert_eq!(folders, [Location::from_path("C:\\Work"), src]);
    // The key is Ctrl+N.
    assert!(
        actions::BINDINGS
            .iter()
            .any(|b| b.keys == "ctrl-n" && b.context == "Workspace" && (b.action)().name() == "glint::NewWindow")
    );
}

#[gpui_kit::test]
fn a_menu_command_chosen_in_the_palette_reaches_the_workspace_through_the_menus_host(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    let spawned = record_windows(&mut visual);
    visual.update(|window, cx| palette::open_with(window, cx, palette::Sources::none()));
    settle(&mut visual);
    // Enter on "New window", a menu's command, tells it to the menus' host, and the workspace opens the window.
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.input("new window", cx);
    });
    settle(&mut visual);
    visual.update(|window, cx| window.press("enter", cx));
    settle(&mut visual);
    let folders: Vec<_> = spawned
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter_map(|spawn| secondary::parse(spawn.args.clone()).ok().flatten())
        .map(|w| w.folder)
        .collect();
    assert_eq!(folders, [Location::from_path("C:\\Work")]);
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "the palette closed"));
}

#[gpui_kit::test]
fn a_files_path_is_copied_and_the_file_deleted_from_the_palette(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, _) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the disk is prepared");
    let notes = PathBuf::from("C:\\Work\\notes.txt");
    for command in ["copy path", "delete"] {
        visual.update(|window, cx| {
            explorer::explorer(cx).update(cx, |e, cx| e.select_only(Some(&notes), cx));
            palette::open_with(window, cx, palette::Sources::none());
        });
        settle(&mut visual);
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.input(command, cx);
        });
        settle(&mut visual);
        visual.update(|window, cx| window.press("enter", cx));
        settle(&mut visual);
    }
    let copied = visual.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("C:\\Work\\notes.txt"));
    let deleted: Vec<_> = disk
        .ops()
        .into_iter()
        .filter_map(|op| match op {
            explorer::FileOp::Delete { paths, how, .. } => Some((paths, how)),
            _ => None,
        })
        .collect();
    assert_eq!(deleted, [(vec![notes], explorer::Deleting::ToRecycleBin)]);
}

/// Bug: Ctrl+K from the box that a name or a path is typed in took the box away, and "Delete", "Copy" and "Cut" were then
/// told to nothing.
#[gpui_kit::test]
fn a_command_of_the_palette_opened_from_a_text_box_reaches_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, _) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the disk is prepared");
    let deleted = || {
        disk.ops()
            .iter()
            .filter(|op| matches!(op, explorer::FileOp::Delete { .. }))
            .count()
    };
    for (at, (name, opens_a_box)) in [("notes.txt", "f2"), ("todo.txt", "ctrl-l")].into_iter().enumerate() {
        testing::click_label(&mut visual, name);
        settle(&mut visual);
        for key in [opens_a_box, "ctrl-k"] {
            visual.update(|window, cx| window.press(key, cx));
            settle(&mut visual);
        }
        visual.update(|window, cx| {
            window.render_frame(cx);
            window.input("delete", cx);
        });
        settle(&mut visual);
        visual.update(|window, cx| window.press("enter", cx));
        settle(&mut visual);
        assert_eq!(deleted(), at + 1, "after {opens_a_box}");
    }
}

#[gpui_kit::test]
fn a_command_of_the_palette_opened_from_the_mark_reaches_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    // Glint's mark, "Command palette", and one of its commands. The menu under the mark had the keyboard, and once it
    // was gone nothing had it, so the command was told to no view at all.
    click(&mut visual, "glint-mark");
    settle(&mut visual);
    testing::click_label(&mut visual, "Command palette");
    settle(&mut visual);
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.input("keyboard shortcuts", cx);
    });
    settle(&mut visual);
    visual.update(|window, cx| window.press("enter", cx));
    settle(&mut visual);
    assert_eq!(role_of(&mut visual, "Keyboard shortcuts"), Some(Role::Group));
}

#[gpui_kit::test]
fn a_new_window_opens_on_a_folder_whose_name_is_not_valid_unicode_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let odd = Location::from_path(path_with_unit("C:\\Work\\a", 0xD800, ""));
    // The fake files its folders by their paths as text.
    let mut visual = open_workspace_on(cx, false, |disk| {
        disk.folder("C:\\Work\\a\u{FFFD}", vec![]);
    })
    .0;
    let spawned = record_windows(&mut visual);
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| e.navigate(odd.clone(), explorer::NavOptions::default(), cx));
    });
    settle(&mut visual);
    // Ctrl+N on the folder shown, and "Open in new window" on it.
    visual.dispatch_action(actions::NewWindow);
    settle(&mut visual);
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.open_in_new_window(Some(&odd), cx)));
    settle(&mut visual);
    let folders: Vec<_> = spawned
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter_map(|spawn| secondary::parse(spawn.args.clone()).ok().flatten())
        .map(|w| w.folder)
        .collect();
    assert_eq!(folders, [odd.clone(), odd]);
}

#[gpui_kit::test]
fn settings_in_a_secondary_window_go_to_the_main_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = asked.clone();
    visual.update(|_, cx| {
        secondary::use_main_ask(
            cx,
            Arc::new(move |section: Option<String>| {
                seen.lock().unwrap_or_else(PoisonError::into_inner).push(section);
                true
            }),
        );
    });
    let secondary_window = secondary::as_secondary(secondary::window_on("C:\\Work"));
    // Ctrl+, in the secondary window: asked of the main one, and no Settings dialog here.
    visual.dispatch_action(actions::OpenSettings);
    settle(&mut visual);
    assert_eq!(asked.lock().unwrap_or_else(PoisonError::into_inner).as_slice(), [None]);
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
    // The main window opens a section it was asked for.
    drop(secondary_window);
    visual.update(|window, cx| {
        workspace.update(cx, |_, cx| {
            Workspace::open_settings_at(Some("about"), window, cx);
        });
    });
    settle(&mut visual);
    visual.update(|window, cx| assert!(window.has_active_dialog(cx), "Settings opened here"));
    assert_eq!(
        asked.lock().unwrap_or_else(PoisonError::into_inner).len(),
        1,
        "and nothing was asked"
    );
}

#[gpui_kit::test]
fn the_dialogs_about_plugins_open_in_the_main_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = asked.clone();
    visual.update(|_, cx| {
        market::offline::init(cx);
        secondary::use_main_ask(
            cx,
            Arc::new(move |section: Option<String>| {
                seen.lock().unwrap_or_else(PoisonError::into_inner).push(section);
                true
            }),
        );
    });
    let actions: [(Box<dyn Action>, &str, &'static str); 2] = [
        (Box::new(actions::OpenPlugins), market::SECTION, "market"),
        (Box::new(actions::MakePlugin), market::MAKE_SECTION, "make-plugin"),
    ];
    for (action, section, dialog) in actions {
        let secondary_window = secondary::as_secondary(secondary::window_on("C:\\Work"));
        visual.update(|window, cx| window.dispatch_action(action, cx));
        settle(&mut visual);
        let asked = std::mem::take(&mut *asked.lock().unwrap_or_else(PoisonError::into_inner));
        assert_eq!(asked, [Some(section.to_owned())]);
        visual.update(|window, cx| assert!(!window.has_active_dialog(cx)));
        // What was asked for opens in the main window, and is no part of Settings.
        drop(secondary_window);
        visual.update(|window, cx| {
            workspace.update(cx, |_, cx| {
                Workspace::open_settings_at(asked[0].as_deref(), window, cx);
            });
        });
        settle(&mut visual);
        assert!(testing::has_id(&mut visual, dialog));
        visual.update(WindowExt::close_all_dialogs);
        settle(&mut visual);
    }
}

/// What the status bar was told each of its ends has, and what the island's last drawing leaves them.
fn told_and_left(visual: &mut VisualTestContext, workspace: &Entity<Workspace>) -> (f32, f32, f32) {
    for _ in 0..8 {
        visual.update(TestWindowExt::render_frame);
        visual.run_until_parked();
    }
    workspace.read_with(visual, |workspace, cx| {
        let rem = f32::from(theme::rem_size(cx));
        let (dock, island) = workspace.command_bar.read(cx).widths(rem);
        let left = ((dock - island) / 2. - rem * 1.5).max(1.);
        (workspace.status.read(cx).ends().get().each, left, island)
    })
}

#[gpui_kit::test]
fn the_docks_ends_are_told_again_when_the_island_alone_changes_width(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let (told, left, island) = told_and_left(&mut visual, &workspace);
    assert!(island > 0., "the island was drawn");
    assert_eq!(told, left, "each end has what the island leaves");
    // Only the island changes (it may take the whole dock, and unfolds): nothing else asks the window to draw.
    let bar = workspace.read_with(&visual, |workspace, _| workspace.command_bar.clone());
    visual.update(|_, cx| bar.update(cx, |bar, cx| bar.set_side_room(0., cx)));
    let (told, left, now) = told_and_left(&mut visual, &workspace);
    assert_ne!(now, island, "the island is another width");
    assert_eq!(told, left, "the ends were told the new room");
}

/// Issue #193: whoever has the notices in the status bar has room for one there beside the toolbar in a window of an
/// ordinary width, and nobody else's toolbar gives up its words for it.
#[gpui_kit::test]
fn the_toolbar_leaves_room_for_a_notice_where_they_are_in_the_status_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    visual.simulate_resize(size(px(1040.), px(700.)));
    let (_, _, before) = told_and_left(&mut visual, &workspace);
    visual.update(|_, cx| state::update(cx, |s| s.status.notices = true));
    let (told, left, island) = told_and_left(&mut visual, &workspace);
    assert_eq!(told, left);
    let rem = visual.update(|_, cx| f32::from(theme::rem_size(cx)));
    assert!(
        told >= rem * 10.,
        "{told} of {rem}, the toolbar {before} and then {island}"
    );
    visual.update(|_, cx| state::update(cx, |s| s.status.notices = false));
    assert_eq!(told_and_left(&mut visual, &workspace).2, before);
}

/// Two panes to hop in: the first shows C:\Work and has the keyboard, the second C:\Work\src.
struct Hopping {
    visual: VisualTestContext,
    workspace: Entity<Workspace>,
}

impl Hopping {
    fn new(cx: &mut TestAppContext) -> Self {
        let (mut visual, workspace) = open_workspace(cx, false);
        focus_window(&mut visual, &workspace);
        visual.update(|_, cx| {
            explorer::explorer(cx).update(cx, |e, cx| {
                e.toggle_dual(cx);
                e.focus_pane(1, cx);
                e.navigate(
                    Location::from_path("C:\\Work\\src"),
                    explorer::NavOptions::default(),
                    cx,
                );
            });
        });
        settle(&mut visual);
        visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.focus_pane(0, cx)));
        settle(&mut visual);
        focus_window(&mut visual, &workspace);
        Self { visual, workspace }
    }

    /// The pane with the keyboard, and what is selected in each.
    fn shown(&mut self) -> (usize, [Vec<PathBuf>; 2]) {
        self.visual.update(|_, cx| {
            let e = explorer::explorer(cx).read(cx);
            let selected = |pane| e.pane_tab(pane).map(|tab| tab.selection.to_vec()).unwrap_or_default();
            (e.active_pane(), [selected(0), selected(1)])
        })
    }

    /// The frame after this one has the targets frozen (the app's next-frame step, done by hand).
    fn freeze(&mut self) {
        let workspace = self.workspace.clone();
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let hop = workspace.read(cx).hop.clone();
            hop.update(cx, |hop, cx| hop.freeze(window, cx));
            window.render_frame(cx);
        });
    }

    fn press(&mut self, key: &str) {
        self.visual.update(|window, cx| window.press(key, cx));
        self.visual.run_until_parked();
    }

    /// The letters of the row called `name`.
    fn letters_of(&mut self, name: &str) -> String {
        let offered = hop::offered(&mut self.visual);
        let row = offered.iter().find(|(_, kind, n)| *kind == hop::Kind::Row && n == name);
        row.map_or_else(|| panic!("{name} is offered: {offered:?}"), |(hint, ..)| hint.clone())
    }
}

#[gpui_kit::test]
fn hop_mode_jumps_to_a_row_of_the_second_pane_a_place_and_a_tab_with_their_hints(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut h = Hopping::new(cx);
    assert_eq!(h.shown().0, 0);
    h.press("alt-j");
    h.freeze();
    let offered = hop::offered(&mut h.visual);
    for kind in [hop::Kind::Tab, hop::Kind::Crumb, hop::Kind::Place] {
        assert!(
            offered.iter().any(|(_, k, _)| *k == kind),
            "{kind:?} is offered: {offered:?}"
        );
    }
    // The hint's letters, then the keyboard is in the second pane with the file selected.
    for key in h.letters_of("main.rs").chars() {
        h.press(&key.to_string());
    }
    let (active, [first, second]) = h.shown();
    assert_eq!(active, 1, "the second pane has the keyboard");
    assert_eq!(
        second,
        [PathBuf::from("C:\\Work\\src\\main.rs")],
        "the file is selected there"
    );
    assert!(first.is_empty(), "the first pane's selection is as it was");
    assert!(!hop::active(), "the mode ended");
}

#[gpui_kit::test]
fn with_shift_hop_mode_selects_items_in_either_pane_until_escape(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut h = Hopping::new(cx);
    h.press("alt-j");
    h.freeze();
    let deep = h.letters_of(DEEP);
    // Twice takes one out again. The last is in the first pane, and has the keyboard go there.
    for name in [DEEP, "main.rs", "main.rs", "main.rs", "notes.txt"] {
        for key in h.letters_of(name).chars() {
            h.press(&format!("shift-{key}"));
        }
        h.freeze();
        assert!(hop::active(), "{name}");
        assert_eq!(h.shown().0, usize::from(name != "notes.txt"), "{name}");
        assert_eq!(h.letters_of(DEEP), deep, "the letters stay where they are");
    }
    h.press("escape");
    assert!(!hop::active());
    let (active, [first, second]) = h.shown();
    assert_eq!(active, 0);
    assert_eq!(first, [PathBuf::from("C:\\Work\\notes.txt")]);
    assert_eq!(
        second,
        [DEEP, "main.rs"].map(|name| Path::new("C:\\Work\\src").join(name))
    );
}

#[gpui_kit::test]
fn dual_split_setting_wires_pane_proportions_and_mark_menu_lists_shortcuts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _) = open_workspace(cx, false);
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, Explorer::toggle_dual);
    });
    settle(&mut visual);
    visual.update(|_, cx| state::update(cx, |s| s.dual_split = Some(0.3)));
    settle(&mut visual);
    let (left, right) = visual.update(|window, cx| {
        window.render_frame(cx);
        (
            window.find(("pane", 0usize)).bounds(),
            window.find(("pane", 1usize)).bounds(),
        )
    });
    assert!(
        left.size.width + px(40.) < right.size.width,
        "left pane respects 0.3 split: left={:?}, right={:?}",
        left.size.width,
        right.size.width
    );
    visual.update(|_, cx| state::update(cx, |s| s.dual_split = None));
    settle(&mut visual);

    let (left_eq, right_eq) = visual.update(|window, cx| {
        window.render_frame(cx);
        (
            window.find(("pane", 0usize)).bounds(),
            window.find(("pane", 1usize)).bounds(),
        )
    });
    assert!(
        (f32::from(left_eq.size.width) - f32::from(right_eq.size.width)).abs() < 24.,
        "clearing dual_split restores even panes: left={:?}, right={:?}",
        left_eq.size.width,
        right_eq.size.width
    );

    let nodes = Workspace::mark_nodes();
    let hints: Vec<(&str, Option<String>)> = nodes
        .iter()
        .filter_map(|node| match node {
            Node::Item(entry) => Some((entry.label.as_ref(), entry.hint.as_ref().map(ToString::to_string))),
            _ => None,
        })
        .collect();
    assert!(
        hints.iter().any(|(label, hint)| *label == "Settings" && hint.is_some()),
        "Settings row carries shortcut hint: {hints:?}"
    );
    assert!(
        hints
            .iter()
            .any(|(label, hint)| *label == "Command palette" && hint.is_some()),
        "Command palette row carries shortcut hint: {hints:?}"
    );
    assert!(
        hints
            .iter()
            .any(|(label, hint)| *label == "New window" && hint.is_some()),
        "New window row carries shortcut hint: {hints:?}"
    );
}

/// The window on `C:\Work` with notes.txt selected and the keyboard in the pane, which shows `view`; and its disk.
/// The window keeps each pane's list and grid both, so these tests are where a rename box opened in the view out of
/// sight would take the keyboard from the one on screen.
fn window_on_notes(
    cx: &mut TestAppContext,
    view: ViewMode,
    shown: Shown,
) -> (VisualTestContext, Entity<Workspace>, FakeDisk) {
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the window's disk");
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.set_view(view, None, cx);
            e.set_selection([r"C:\Work\notes.txt"], None, None, cx);
        });
    });
    visual.run_until_parked();
    assert_eq!(visual.update(|_, cx| shown_in(0, cx)), Some(shown));
    // The keyboard in the pane's files, as a click on them puts it.
    visual.update(|window, cx| {
        window.render_frame(cx);
        workspace.update(cx, |workspace, cx| workspace.focus_files(window, cx));
        window.render_frame(cx);
    });
    (visual, workspace, disk)
}

/// Whether what has the keyboard is in the key context `context`.
fn keys_reach(visual: &mut VisualTestContext, context: &str) -> bool {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.context_stack().iter().any(|inside| inside.contains(context))
    })
}

/// Waits for the keyboard to be in a rename box on screen: a box out of sight isn't on the keys' way.
fn wait_for_the_rename_box(visual: &mut VisualTestContext) {
    testing::settle(visual, "the keyboard in the rename box on screen", |visual| {
        keys_reach(visual, "RenameBox")
    });
}

/// Types "gamma" over the selected part of notes.txt's name, presses Enter, and waits for the file to take it.
fn type_gamma_and_wait_for_the_rename(visual: &mut VisualTestContext, disk: &FakeDisk) {
    visual.update(|window, cx| window.input("gamma", cx));
    visual.update(|window, cx| window.press("enter", cx));
    testing::settle(visual, "notes.txt renamed to gamma.txt", |_| {
        disk.names(r"C:\Work").iter().any(|name| name == "gamma.txt")
    });
}

#[gpui_kit::test]
fn f2_in_the_list_renames_the_file_to_what_is_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace, disk) = window_on_notes(cx, ViewMode::List, Shown::List);
    visual.update(|window, cx| window.press("f2", cx));
    wait_for_the_rename_box(&mut visual);
    type_gamma_and_wait_for_the_rename(&mut visual, &disk);
}

#[gpui_kit::test]
fn f2_in_the_columns_view_renames_the_file_to_what_is_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace, disk) = window_on_notes(cx, ViewMode::Columns, Shown::Columns);
    visual.update(|window, cx| window.press("f2", cx));
    wait_for_the_rename_box(&mut visual);
    type_gamma_and_wait_for_the_rename(&mut visual, &disk);
}

#[gpui_kit::test]
fn f2_in_the_grid_renames_the_file_to_what_is_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace, disk) = window_on_notes(cx, ViewMode::Grid, Shown::Grid);
    visual.update(|window, cx| window.press("f2", cx));
    wait_for_the_rename_box(&mut visual);
    type_gamma_and_wait_for_the_rename(&mut visual, &disk);
}

#[gpui_kit::test]
fn a_rename_is_taken_back_and_done_again_with_either_key_of_redo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace, disk) = window_on_notes(cx, ViewMode::List, Shown::List);
    visual.update(|window, cx| window.press("f2", cx));
    wait_for_the_rename_box(&mut visual);
    type_gamma_and_wait_for_the_rename(&mut visual, &disk);
    testing::settle(&mut visual, "the keyboard back in the list", |visual| {
        keys_reach(visual, "FileList") && !keys_reach(visual, "RenameBox")
    });
    for (key, name) in [
        ("ctrl-z", "notes.txt"),
        ("ctrl-y", "gamma.txt"),
        ("ctrl-z", "notes.txt"),
        ("ctrl-shift-z", "gamma.txt"),
    ] {
        visual.update(|window, cx| window.press(key, cx));
        // The row in the list: the preview of the file has its name too.
        let listed = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| {
                window.render_frame(cx);
                window.within("file-list-area").try_find_by_label(name).is_some()
            })
        };
        testing::settle(&mut visual, key, |visual| {
            disk.names(r"C:\Work").iter().any(|there| there == name) && listed(visual)
        });
    }
}

/// The Undo of an earlier rename takes the item away from under the box that is open on it: the box closes, and the
/// files have the keyboard.
#[gpui_kit::test]
fn the_files_have_the_keyboard_once_the_item_in_the_rename_box_is_gone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for (view, shown) in [(ViewMode::List, Shown::List), (ViewMode::Grid, Shown::Grid)] {
        let (mut visual, _workspace, disk) = window_on_notes(cx, view, shown);
        visual.update(|window, cx| window.press("f2", cx));
        wait_for_the_rename_box(&mut visual);
        type_gamma_and_wait_for_the_rename(&mut visual, &disk);
        settle(&mut visual);
        visual.update(|window, cx| window.press("f2", cx));
        wait_for_the_rename_box(&mut visual);
        visual.update(|window, cx| window.click("undo", cx));
        testing::settle(&mut visual, "notes.txt with its name again", |_| {
            disk.exists(r"C:\Work\notes.txt")
        });
        settle(&mut visual);
        visual.update(|window, cx| window.press("end", cx));
        settle(&mut visual);
        let selected = visual.update(|_, cx| explorer::explorer(cx).read(cx).selected_paths());
        assert_eq!(selected, [PathBuf::from(r"C:\Work\todo.txt")], "{view:?}");
    }
}

/// Ctrl+Shift+N in the list: the new folder's name is typed in the list's box, not the hidden grid's.
#[gpui_kit::test]
fn a_new_folder_in_the_list_takes_the_name_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace, disk) = window_on_notes(cx, ViewMode::List, Shown::List);
    visual.update(|window, cx| window.press("ctrl-shift-n", cx));
    wait_for_the_rename_box(&mut visual);
    visual.update(|window, cx| window.input("gamma", cx));
    visual.update(|window, cx| window.press("enter", cx));
    testing::settle(&mut visual, "the new folder named gamma", |_| {
        disk.names(r"C:\Work").iter().any(|name| name == "gamma")
    });
}

/// F7: the selection is in a new folder, and its name is typed over the one it was given. Until then F7 is off.
#[gpui_kit::test]
fn f7_puts_the_file_in_a_new_folder_that_takes_the_name_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace, disk) = window_on_notes(cx, ViewMode::List, Shown::List);
    visual.update(|window, cx| window.press("f7", cx));
    wait_for_the_rename_box(&mut visual);
    assert_eq!(disk.names(r"C:\Work\notes"), ["notes.txt"]);
    visual.update(|window, cx| window.press("f7", cx));
    visual.update(|window, cx| window.input("gamma", cx));
    visual.update(|window, cx| window.press("enter", cx));
    testing::settle(&mut visual, "the new folder named gamma", |_| {
        disk.names(r"C:\Work").iter().any(|name| name == "gamma")
    });
    assert_eq!(disk.names(r"C:\Work\gamma"), ["notes.txt"]);
}

/// Tab goes from the files of one pane to those of the other and back, in the list and in the grid
/// ([#131](https://github.com/shadijhade/glint/issues/131)). With one pane it goes on to the next control.
#[gpui_kit::test]
fn tab_goes_from_the_files_to_the_other_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace, _disk) = window_on_notes(cx, ViewMode::List, Shown::List);
    let active = |visual: &VisualTestContext| visual.read(|cx| explorer::explorer(cx).read(cx).active_pane());
    testing::press(&mut visual, "tab");
    assert!(!keys_reach(&mut visual, "FileList"), "one pane: on to the next control");
    testing::press(&mut visual, "shift-tab");

    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    settle(&mut visual);
    for view in [ViewMode::List, ViewMode::Grid] {
        visual.update(|_, cx| {
            explorer::explorer(cx).update(cx, |e, cx| {
                for pane in [0, 1] {
                    let tab = e.pane_tab(pane).map(|tab| tab.id);
                    e.set_view(view, tab, cx);
                }
            });
        });
        testing::press(&mut visual, "f6");
        let first = active(&visual);
        assert!(keys_reach(&mut visual, "FileList"), "{view:?}");
        testing::press(&mut visual, "tab");
        assert_eq!(active(&visual), 1 - first, "{view:?}");
        assert!(
            keys_reach(&mut visual, "FileList"),
            "{view:?}: its files have the keyboard"
        );
        testing::press(&mut visual, "tab");
        assert_eq!(active(&visual), first, "{view:?}");
        // The way out to the controls, and from one of them Tab leaves the panes alone.
        testing::press(&mut visual, "shift-tab");
        assert_eq!(active(&visual), first, "{view:?}");
        assert!(!keys_reach(&mut visual, "FileList"), "{view:?}");
        testing::press(&mut visual, "tab");
        assert_eq!(active(&visual), first, "{view:?}");
    }
}

/// Bug: the empty search box closed under Tab, so the files got the keyboard and nobody came to the sidebar.
#[gpui_kit::test]
fn tab_goes_from_the_empty_search_box_to_the_sidebar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace, _disk) = window_on_notes(cx, ViewMode::List, Shown::List);
    // Only in the window in front does the box hear that the keyboard comes and goes.
    visual.update(|window, _| window.activate_window());
    testing::press(&mut visual, "ctrl-f");
    assert!(keys_reach(&mut visual, "AddressFind"));
    let is_past = (0..5).any(|_| {
        testing::press(&mut visual, "tab");
        !keys_reach(&mut visual, "AddressFind")
    });
    assert!(is_past);
    assert!(testing::by_id(&mut visual, "new-tab-0").has_keyboard());
}

/// Tab in the list's rename box: the name is taken and the next item's is edited, in the list's box again.
#[gpui_kit::test]
fn tab_in_the_lists_rename_box_goes_on_to_the_next_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace, disk) = window_on_notes(cx, ViewMode::List, Shown::List);
    visual.update(|window, cx| window.press("f2", cx));
    wait_for_the_rename_box(&mut visual);
    visual.update(|window, cx| window.input("gamma", cx));
    visual.update(|window, cx| window.press("tab", cx));
    testing::settle(&mut visual, "notes.txt renamed to gamma.txt", |_| {
        disk.names(r"C:\Work").iter().any(|name| name == "gamma.txt")
    });
    wait_for_the_rename_box(&mut visual);
    visual.update(|window, cx| window.input("delta", cx));
    visual.update(|window, cx| window.press("enter", cx));
    testing::settle(&mut visual, "the next item renamed to delta", |_| {
        disk.names(r"C:\Work").iter().any(|name| name.starts_with("delta"))
    });
}

/// The view changes while a name is being edited: the view now on screen opens its box on the item and takes the
/// keyboard, and the rename carries on there.
#[gpui_kit::test]
fn a_rename_carries_on_in_the_view_the_pane_changes_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace, disk) = window_on_notes(cx, ViewMode::List, Shown::List);
    visual.update(|window, cx| window.press("f2", cx));
    wait_for_the_rename_box(&mut visual);
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.set_view(ViewMode::Grid, None, cx)));
    assert_eq!(visual.update(|_, cx| shown_in(0, cx)), Some(Shown::Grid));
    wait_for_the_rename_box(&mut visual);
    type_gamma_and_wait_for_the_rename(&mut visual, &disk);
}

/// Time Machine takes the pane's place while a name is being edited: the keyboard goes with it. Time Machine put
/// away with the keyboard elsewhere, the list on screen again opens its box once more, and the rename carries on.
#[gpui_kit::test]
fn a_rename_waits_while_time_machine_has_the_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace, disk) = window_on_notes(cx, ViewMode::List, Shown::List);
    visual.update(|window, cx| window.press("f2", cx));
    wait_for_the_rename_box(&mut visual);
    visual.dispatch_action(actions::ToggleTimeMachine);
    visual.run_until_parked();
    assert_eq!(visual.update(|_, cx| shown_in(0, cx)), Some(Shown::TimeMachine));
    testing::settle(&mut visual, "the keyboard in Time Machine", |visual| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            workspace
                .read(cx)
                .views(0)
                .is_some_and(|views| views.time_machine.read(cx).focus_handle().contains_focused(window, cx))
        })
    });
    // Nothing the explorer says comes with Time Machine going: the list sees it go itself.
    focus_window(&mut visual, &workspace);
    let tab = visual.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id());
    visual.update(|_, cx| time_machine::set(cx, tab, false));
    assert_eq!(visual.update(|_, cx| shown_in(0, cx)), Some(Shown::List));
    wait_for_the_rename_box(&mut visual);
    type_gamma_and_wait_for_the_rename(&mut visual, &disk);
}

/// Hiding the preview takes away the view that had the keyboard. With nothing having it, no key would do anything.
#[gpui_kit::test]
fn the_files_have_the_keyboard_once_the_preview_that_had_it_is_hidden(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("preview-keyboard");
    std::fs::write(dir.join("notes.txt"), "text").expect("the file is written");
    let folder = dir.to_string_lossy().into_owned();
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| {
        disk.folder(&folder, vec![file(&folder, "notes.txt", 4, 1)]);
    });
    visual.update(|_, cx| {
        preview::frame::chosen(cx).update(cx, |chosen, _| chosen.view = Some(preview::choose::View::Hex));
        if !state::settings(cx).preview.show_preview_pane {
            preview::toggle_pane(cx);
        }
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate(Location::from_path(folder.clone()), explorer::NavOptions::default(), cx);
        });
    });
    visual.run_until_parked();
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.select_only(Some(&dir.join("notes.txt")), cx)));
    testing::settle(&mut visual, "the bytes are shown", |visual| {
        testing::has(visual, "Bytes")
    });
    click(&mut visual, "hex-bytes");
    let on_the_files = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            workspace.read(cx).view_focused(0, shown_in(0, cx), window, cx)
        })
    };
    assert!(!on_the_files(&mut visual), "the click gave the preview the keyboard");
    visual.update(|_, cx| preview::toggle_pane(cx));
    visual.run_until_parked();
    assert!(on_the_files(&mut visual));
}

/// The window gives its files the keyboard before the folder it starts on is there, while it is still on This PC. That
/// folder is the first change it hears of: a PC's drives answer later, so here they are held back.
#[gpui_kit::test]
fn the_files_have_the_keyboard_once_the_folder_the_window_starts_on_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut gate = None;
    let (mut visual, _workspace) = open_workspace_on(cx, false, |disk| gate = Some(disk.hold_drives()));
    testing::press(&mut visual, "down");
    assert_eq!(place_shown(&mut visual).2, Some(PathBuf::from("C:\\Work\\src")));
}

/// Bug: minimized or in the tray, Glint read a folder again and again for as long as a download went on in it.
#[gpui_kit::test]
fn a_folder_that_changes_while_nobody_sees_the_window_is_read_once_it_shows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, _workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the disk");
    let before = disk.listed().len();
    disk.folder("C:\\Work", vec![file("C:\\Work", "download.zip", 10, 0)]);
    visual.simulate_visibility_change(WindowVisibility::Hidden);
    for _ in 0..3 {
        visual.update(|_, cx| core_bridge::emit(cx, core_bridge::CoreEvent::DirChanged("C:\\Work".into())));
        visual.run_until_parked();
        visual.executor().advance_clock(std::time::Duration::from_secs(3));
    }
    assert_eq!(disk.listed().len(), before);
    visual.simulate_visibility_change(WindowVisibility::Visible);
    visual.run_until_parked();
    assert_eq!(disk.listed().len(), before + 1);
    assert!(testing::has(&mut visual, "download.zip"));
    // In sight again, it is read as it changes.
    visual.update(|_, cx| core_bridge::emit(cx, core_bridge::CoreEvent::DirChanged("C:\\Work".into())));
    visual.run_until_parked();
    assert_eq!(disk.listed().len(), before + 2);
}

#[gpui_kit::test]
fn the_folder_on_screen_is_looked_at_again_when_the_window_is_back_in_front(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, _workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the disk");
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    let looks = disk.looks();
    visual.deactivate_window();
    assert_eq!(disk.looks(), looks, "nobody is there to see it");
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    assert_eq!(disk.looks(), looks + 1);
    assert_eq!(disk.watched(), [PathBuf::from("C:\\Work")]);
}

/// Another Glint may have turned instant search on meanwhile.
#[gpui_kit::test]
fn the_service_is_asked_again_when_the_window_is_back_in_front(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let source = index::Source {
        status: Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(testing::index(IndexState::Off, Vec::new())) })
        }),
        enable: Arc::new(|| Box::pin(async { Err(IndexError::Cancelled) })),
    };
    visual.update(|window, cx| {
        window.activate_window();
        index::init_with(cx, source);
        shared_model(cx).update(cx, IndexModel::refresh);
    });
    testing::settle(&mut visual, "the service's answer", |visual| {
        visual.update(|_, cx| shared_model(cx).read(cx).info().is_some())
    });
    let before = asked.load(Ordering::SeqCst);
    visual.deactivate_window();
    visual.executor().advance_clock(std::time::Duration::from_secs(30));
    visual.run_until_parked();
    assert_eq!(asked.load(Ordering::SeqCst), before, "nobody is there to see it");
    visual.update(|window, _| window.activate_window());
    visual.run_until_parked();
    assert_eq!(asked.load(Ordering::SeqCst), before + 1);
}

/// Dual view moves the keyboard to the second pane before that pane's views are made.
#[gpui_kit::test]
fn the_second_panes_files_have_the_keyboard_once_dual_view_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    settle(&mut visual);
    testing::press(&mut visual, "down");
    assert_eq!(place_shown(&mut visual).2, Some(PathBuf::from("C:\\Work\\src")));
}

/// Two panes, on C:\Work and on C:\Work\src, with the second one in use.
fn second_pane_in_use() -> Session {
    let on = |path: &str| SessionPane {
        paths: vec![Location::from_path(path)],
        ..SessionPane::default()
    };
    Session {
        dual: true,
        active_pane: 1,
        panes: vec![on("C:\\Work"), on("C:\\Work\\src")],
        ..Session::default()
    }
}

/// Bug: the keyboard stayed in the first pane, though the second one was the one in use.
#[gpui_kit::test]
fn the_second_panes_files_have_the_keyboard_once_a_workspace_or_a_comparison_puts_it_to_use(cx: &mut TestAppContext) {
    type PutToUse = fn(&mut Explorer, &mut Context<Explorer>);
    let _guard = testing::lock();
    let workspace: PutToUse = |e, cx| {
        let kept = glint_model::store::Workspace {
            session: second_pane_in_use(),
            ..glint_model::store::Workspace::default()
        };
        assert!(e.apply_workspace(&kept, cx));
    };
    let comparison: PutToUse = |e, cx| {
        e.toggle_dual(cx);
        e.focus_pane(0, cx);
        let [now, then] = ["C:\\Work", "C:\\Work\\src"].map(Location::from_path);
        e.compare_with_version(now, then, cx).detach();
    };
    for (way, put_to_use) in [("workspace", workspace), ("comparison", comparison)] {
        let mut visual = open(cx, false);
        visual.update(|_, cx| Workspace::explorer(cx, put_to_use));
        settle(&mut visual);
        testing::press(&mut visual, "down");
        let first = PathBuf::from("C:\\Work\\src").join(DEEP);
        assert_eq!(place_shown(&mut visual).2, Some(first), "{way}");
    }
}

/// The bar for one file selected in each pane comes with a click on a file, which has to stay under the pointer.
#[gpui_kit::test]
fn the_files_stay_where_they_are_as_the_bar_for_a_pair_comes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    settle(&mut visual);
    let select = |visual: &mut VisualTestContext, pane, name: &str| {
        let path = format!("C:\\Work\\{name}");
        visual.update(|_, cx| {
            explorer::explorer(cx).update(cx, |e, cx| {
                e.focus_pane(pane, cx);
                e.set_selection(vec![path], None, None, cx);
            });
        });
        settle(visual);
    };
    // Pane 0, its row of todo.txt, and the bar if there is one.
    let laid = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| {
            window.render_frame(cx);
            let pane = window.find(("pane", 0usize)).bounds();
            let rows = window.find_all_by_label("todo.txt");
            let row = rows
                .iter()
                .map(test::ElementSnapshot::bounds)
                .find(|row| pane.contains(&row.center()));
            let bar = window.try_find(("compare-pair-bar", 0usize)).map(|bar| bar.bounds());
            (pane, row.expect("the row"), bar)
        })
    };
    select(&mut visual, 1, "notes.txt");
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.focus_pane(0, cx)));
    settle(&mut visual);
    let (_, before, none) = laid(&mut visual);
    assert_eq!(none, None);
    select(&mut visual, 0, "todo.txt");
    let (pane, after, bar) = laid(&mut visual);
    assert_eq!(after, before);
    let bar = bar.expect("the bar");
    assert!(bar.top() > after.bottom(), "{bar:?} is under {after:?}");
    assert!(
        (bar.bottom() - pane.bottom()).abs() <= px(1.),
        "{bar:?} is at the foot of {pane:?}"
    );
}

/// The title of pane 0's README card, once it is read.
fn readme_title(workspace: &Entity<Workspace>, visual: &VisualTestContext) -> Option<String> {
    workspace.read_with(visual, |workspace, cx| {
        workspace.panes[0]
            .readme
            .as_ref()
            .and_then(|(_, card)| card.read(cx).title().map(ToString::to_string))
    })
}

#[gpui_kit::test]
fn a_readme_edited_in_place_is_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let dir = Scratch::new("readme-edited");
    let readme = dir.join("README.md");
    std::fs::write(&readme, "# Before\n").expect("the README is written");
    let folder = dir.to_string_lossy().into_owned();
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| {
        disk.folder(&folder, vec![file(&folder, "README.md", 10, 1)]);
        kept = Some(disk.clone());
    });
    let disk = kept.expect("the window's disk");
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            e.navigate(Location::from_path(folder.clone()), explorer::NavOptions::default(), cx);
        });
    });
    testing::until(
        &mut visual,
        "the README is read",
        |visual: &mut VisualTestContext| visual.run_until_parked(),
        |visual| readme_title(&workspace, visual).as_deref() == Some("Before"),
    );
    // Edited in place: the listing has the same name with a newer date.
    std::fs::write(&readme, "# After\n").expect("the edit is written");
    disk.folder(&folder, vec![file(&folder, "README.md", 10, 2)]);
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.reload(None, cx).detach()));
    testing::until(
        &mut visual,
        "the README is read again",
        |visual: &mut VisualTestContext| visual.run_until_parked(),
        |visual| readme_title(&workspace, visual).as_deref() == Some("After"),
    );
}

#[gpui_kit::test]
fn the_readme_card_follows_its_setting_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut kept = None;
    let (mut visual, workspace) = open_workspace_on(cx, false, |disk| kept = Some(disk.clone()));
    let disk = kept.expect("the window's disk");
    disk.folder("C:\\Work", vec![file("C:\\Work", "README.md", 10, 1)]);
    visual.update(|_, cx| explorer::explorer(cx).update(cx, |e, cx| e.reload(None, cx).detach()));
    settle(&mut visual);
    let has_card = |visual: &mut VisualTestContext| {
        workspace.read_with(visual, |workspace, _| workspace.panes[0].readme.is_some())
    };
    assert!(has_card(&mut visual), "the folder has a README");
    visual.update(|_, cx| state::update(cx, |settings| settings.folder.show_readme = false));
    settle(&mut visual);
    assert!(!has_card(&mut visual), "the card goes as the setting does");
    visual.update(|_, cx| state::update(cx, |settings| settings.folder.show_readme = true));
    settle(&mut visual);
    assert!(has_card(&mut visual), "and comes back");
}

#[gpui_kit::test]
fn properties_at_a_place_with_nothing_selected_asks_for_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let nas = r"\\nas";
    let (mut visual, _workspace) = open_workspace_on(cx, false, |disk| {
        disk.folder(nas, vec![folder(nas, "films")]);
    });
    let said = |visual: &mut VisualTestContext| visual.update(|window, cx| window.notifications(cx).len());
    // A place is no path to show the properties of, and Windows has none for a server on its own.
    for place in [Location::Place(Place::ThisPc), Location::from_path(nas)] {
        visual.update(|_, cx| {
            explorer::explorer(cx).update(cx, |e, cx| {
                e.navigate(place.clone(), explorer::NavOptions::default(), cx);
            });
        });
        settle(&mut visual);
        assert_eq!(place_shown(&mut visual).0, place.text());
        visual.dispatch_action(actions::Properties);
        settle(&mut visual);
        assert_eq!(said(&mut visual), 0, "{}", place.text());
    }
}

#[gpui_kit::test]
fn the_second_panes_views_are_let_go_when_dual_view_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    settle(&mut visual);
    assert!(
        workspace.read_with(&visual, |workspace, _| workspace.views(1).is_some()),
        "dual view made the second pane"
    );
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    settle(&mut visual);
    assert!(
        workspace.read_with(&visual, |workspace, _| workspace.views(1).is_none()),
        "closing dual view let the second pane go"
    );
}

/// A pane the person opens in a window that shows a folder arrives. What the window opens with, and what a
/// change of folder brings, is simply there.
#[gpui_kit::test]
fn a_pane_the_person_opens_arrives_and_what_the_window_opens_with_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let came = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(TestWindowExt::render_frame);
        workspace.read_with(visual, |w, _| {
            (
                w.panes.get(1).is_some_and(|pane| pane.came.is_some()),
                w.beside.preview_came,
            )
        })
    };
    let act = |visual: &mut VisualTestContext, action: &dyn Action| {
        visual.update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
    };
    let go = |visual: &mut VisualTestContext, to: &str| {
        let to = Location::parse(to);
        visual.update(|_, cx| {
            Workspace::explorer(cx, |e, cx| e.navigate(to, explorer::NavOptions::default(), cx));
        });
    };
    // The window opened with its preview pane.
    assert_eq!(came(&mut visual), (false, false));
    let beside = bounds_of(&mut visual, "preview-pane");
    // Hidden and asked for again, it comes, to where it was.
    act(&mut visual, &actions::TogglePreview);
    came(&mut visual);
    assert!(workspace.read_with(&visual, |w, _| w.preview.is_none()));
    act(&mut visual, &actions::TogglePreview);
    assert_eq!(came(&mut visual), (false, true));
    assert_eq!(bounds_of(&mut visual, "preview-pane"), beside);
    // This PC has none, and the one the next folder brings is there, where it was.
    go(&mut visual, glint_model::paths::THIS_PC);
    came(&mut visual);
    assert!(workspace.read_with(&visual, |w, _| w.preview.is_none()));
    go(&mut visual, "C:\\Work");
    assert_eq!(came(&mut visual), (false, false));
    assert_eq!(bounds_of(&mut visual, "preview-pane"), beside);
    // Asked for while This PC shows, it is not what the next folder is about.
    go(&mut visual, glint_model::paths::THIS_PC);
    came(&mut visual);
    act(&mut visual, &actions::TogglePreview);
    act(&mut visual, &actions::TogglePreview);
    go(&mut visual, "C:\\Work");
    assert_eq!(came(&mut visual), (false, false));
    // The second pane comes when dual view opens.
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    assert_eq!(came(&mut visual), (true, false));
}

/// However the window's width changes, the preview pane keeps the room it needs, and where there is none for it, it is away:
/// one that is asked for there comes once the window is wider.
#[gpui_kit::test]
fn the_preview_pane_keeps_a_width_of_use_and_is_away_in_a_narrow_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let wide = |visual: &mut VisualTestContext, wide: f32| {
        visual.simulate_resize(size(px(wide), px(700.)));
        for _ in 0..3 {
            visual.run_until_parked();
            visual.update(TestWindowExt::render_frame);
        }
        let shown = workspace.read_with(visual, |w, _| w.preview.is_some());
        shown.then(|| f32::from(bounds_of(visual, "preview-pane").size.width))
    };
    // Its edge is pulled 60 px toward the files: the width that is kept.
    let pulled = |visual: &mut VisualTestContext| {
        let edge = bounds_of(visual, "preview-pane").left_center();
        visual.update(|window, cx| window.drag(edge, edge - point(px(60.), px(0.)), cx));
        visual.run_until_parked();
        visual.update(|_, cx| state::settings(cx).preview_width)
    };
    let first = wide(&mut visual, 1400.).expect("there is room");
    let kept = pulled(&mut visual).expect("it is kept");
    let pane = wide(&mut visual, 1400.).expect("there is room");
    assert!((pane - first - 60.).abs() < 3., "{pane}, and {first} before");
    assert!((f64::from(pane) - kept).abs() < 3., "{pane}, and {kept} kept");
    let small = wide(&mut visual, 820.).expect("there is room");
    assert!((preview::MIN_WIDTH - 2. ..pane).contains(&small), "{small} of {pane}");
    // Narrower still, there is one width it can have, and pulling its edge neither moves nor keeps anything.
    let least = wide(&mut visual, 680.).expect("there is room");
    assert!(least < preview::MIN_WIDTH, "{least}");
    assert_eq!(pulled(&mut visual), Some(kept));
    assert_eq!(wide(&mut visual, 680.), Some(least));
    assert_eq!(wide(&mut visual, 560.), None);
    // Alt+P hides it, and asks for it again. The sidebar has room for it, and there is none when it comes from there.
    let told = |visual: &mut VisualTestContext, action: &dyn Action| {
        visual.update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
        visual.run_until_parked();
        testing::notices(visual)
    };
    assert_eq!(told(&mut visual, &actions::TogglePreview), 0);
    assert_eq!(
        told(&mut visual, &actions::TogglePreview),
        1,
        "the window is too narrow"
    );
    assert_eq!(wide(&mut visual, 560.), None);
    assert_eq!(told(&mut visual, &actions::MovePreview), 1);
    assert_eq!(told(&mut visual, &actions::MovePreview), 2, "it waits beside the files");
    let again = wide(&mut visual, 1400.).expect("there is room again");
    assert!((again - pane).abs() < 3., "{again}, and {pane} before");
}

/// The preview pane moved to its other place comes there as one that was asked for does, also in a window
/// that opened with it: the person asked for it there.
#[gpui_kit::test]
fn the_preview_pane_comes_to_the_place_it_is_moved_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let came = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(TestWindowExt::render_frame);
        workspace.read_with(visual, |w, _| w.beside.preview_came)
    };
    assert!(!came(&mut visual), "the window opened with its preview pane");
    let beside = bounds_of(&mut visual, "preview-pane");
    visual.update(|window, cx| window.dispatch_action(Box::new(actions::MovePreview), cx));
    assert!(came(&mut visual), "it comes to the sidebar's foot");
    assert!(visual.update(|window, _| window.try_find("sidebar-preview").is_some()));
    visual.update(|window, cx| window.dispatch_action(Box::new(actions::MovePreview), cx));
    assert!(came(&mut visual), "and back beside the files");
    assert!(visual.update(|window, _| window.try_find("sidebar-preview").is_none()));
    assert_eq!(bounds_of(&mut visual, "preview-pane"), beside);
    // A change of folder brings it back as it brings any: it is simply there.
    for to in [glint_model::paths::THIS_PC, "C:\\Work"] {
        let to = Location::parse(to);
        visual.update(|_, cx| {
            Workspace::explorer(cx, |e, cx| e.navigate(to, explorer::NavOptions::default(), cx));
        });
        came(&mut visual);
    }
    assert!(!came(&mut visual));
}

/// The preview pane at the sidebar's foot is painted on its way out for a moment, where it was: hidden, and
/// moved back beside the files.
#[gpui_kit::test]
fn the_preview_at_the_sidebars_foot_is_painted_on_its_way_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _workspace) = open_workspace(cx, false);
    let going = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(TestWindowExt::render_frame);
        visual.update(|_, cx| crate::kit::leaving(cx))
    };
    let act = |visual: &mut VisualTestContext, action: &dyn Action| {
        visual.update(|window, cx| window.dispatch_action(action.boxed_clone(), cx));
    };
    let a_moment = std::time::Duration::from_millis(400);
    visual.update(|_, cx| cx.set_reduce_motion(false));
    // Moved to the sidebar's foot: the pane beside the files is the one that goes.
    act(&mut visual, &actions::MovePreview);
    assert_eq!(going(&mut visual), 1);
    visual.executor().advance_clock(a_moment);
    assert_eq!(going(&mut visual), 0);
    assert!(visual.update(|window, _| window.try_find("sidebar-preview").is_some()));
    // Hidden there.
    act(&mut visual, &actions::TogglePreview);
    assert_eq!(going(&mut visual), 1);
    assert!(visual.update(|window, _| window.try_find("sidebar-preview").is_none()));
    visual.executor().advance_clock(a_moment);
    assert_eq!(going(&mut visual), 0);
    // Shown again, and moved back beside the files.
    act(&mut visual, &actions::TogglePreview);
    going(&mut visual);
    visual.executor().advance_clock(a_moment);
    assert_eq!(going(&mut visual), 0);
    act(&mut visual, &actions::MovePreview);
    assert_eq!(going(&mut visual), 1);
    visual.executor().advance_clock(a_moment);
    assert_eq!(going(&mut visual), 0);
}

/// The preview pane's coming and going leaves the panes where they are in the window's tree: nothing in them
/// arrives a second time. The line under a head, which grows to its width as the head arrives, is whole in the
/// first frame of the room the files have next.
#[gpui_kit::test]
fn nothing_in_the_panes_arrives_again_as_the_preview_pane_comes_and_goes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let (mut visual, workspace) = open_workspace(cx, rtl);
        let a_moment = std::time::Duration::from_millis(600);
        visual.update(|_, cx| cx.set_reduce_motion(false));
        // How wide the line under the head is in the next frame, and how wide its pane.
        let line = |visual: &mut VisualTestContext| {
            visual.run_until_parked();
            visual.update(|window, cx| {
                window.render_frame(cx);
                let line = window.find("pane-head-band").bounds().size.width;
                (
                    f32::from(line),
                    f32::from(window.find(("pane", 0usize)).bounds().size.width),
                )
            })
        };
        let settled = |visual: &mut VisualTestContext| {
            for _ in 0..3 {
                line(visual);
                visual.executor().advance_clock(a_moment);
            }
            line(visual)
        };
        let (whole, pane) = settled(&mut visual);
        assert!(whole > pane / 2., "the line is as wide as its head: {whole} of {pane}");
        for shown in [false, true] {
            visual.update(|window, cx| window.dispatch_action(actions::TogglePreview.boxed_clone(), cx));
            let first = line(&mut visual);
            assert_eq!(workspace.read_with(&visual, |w, _| w.preview.is_some()), shown);
            let then = settled(&mut visual);
            assert!(
                (first.1 - then.1).abs() < 0.5,
                "the files have their room at once: {first:?} {then:?}"
            );
            assert!(
                (first.0 - then.0).abs() < 0.5,
                "rtl {rtl}, shown {shown}: {first:?} {then:?}"
            );
            assert!(shown == ((then.1 - pane).abs() < 0.5), "{then:?} of {pane}");
        }
    }
}

/// A pane's head is made for the width its pane has in the same frame: low in a narrow pane, tall where there is
/// room. Read back from the frame before, it stayed tall for the first frame of panes the preview pane had just
/// made narrow, and the files under it moved up a frame later.
#[gpui_kit::test]
fn a_panes_head_is_made_for_the_width_its_pane_has_in_the_same_frame(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    // How tall and how wide the first pane's head is in the frame on screen, and how wide its pane. No other
    // frame is drawn to find out.
    let head = |visual: &mut VisualTestContext| {
        visual.update(|window, _| {
            let head = window.find(("pane-head", 0usize)).bounds().size;
            let pane = window.find(("pane", 0usize)).bounds().size.width;
            (f32::from(head.height), f32::from(head.width), f32::from(pane))
        })
    };
    let settled = |visual: &mut VisualTestContext| {
        for _ in 0..3 {
            visual.run_until_parked();
            visual.update(TestWindowExt::render_frame);
            visual.executor().advance_clock(std::time::Duration::from_millis(600));
        }
        head(visual)
    };
    settled(&mut visual);
    let mut tall = Vec::new();
    for _ in 0..3 {
        // The toggle draws one frame.
        visual.update(|window, cx| window.dispatch_action(actions::TogglePreview.boxed_clone(), cx));
        let first = head(&mut visual);
        let then = settled(&mut visual);
        let shown = workspace.read_with(&visual, |w, _| w.preview.is_some());
        assert!(
            (first.1 - first.2).abs() < 0.5,
            "the head is as wide as its pane: {first:?}"
        );
        assert!(
            (first.2 - then.2).abs() < 0.5,
            "the pane has its room at once: {first:?} {then:?}"
        );
        assert!(
            (first.0 - then.0).abs() < 0.5,
            "preview pane {shown}: {first:?} {then:?}"
        );
        tall.push(then.0);
    }
    assert!(
        (tall[0] - tall[1]).abs() > 4. && (tall[0] - tall[2]).abs() < 0.5,
        "the head is lower in the narrow panes: {tall:?}"
    );
}

/// The line over the pane the keyboard is in goes across when the keyboard changes panes: out of the one, into
/// the other. With one pane coming or going it stays with its pane, and with motion reduced it is simply there.
/// Panes that lie one above the other each draw it whole, the one left for as long as it takes to clear.
#[gpui_kit::test]
fn the_line_over_the_active_pane_goes_across_to_the_other(cx: &mut TestAppContext) {
    use glint_model::mosaic::{Side, Spot};
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    // How wide each pane draws the line; None for a pane that draws none.
    let lines = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(|window, cx| {
            window.render_frame(cx);
            [0usize, 1].map(|pane| {
                window
                    .try_find(("pane-active-line", pane))
                    .map(|line| f32::from(line.bounds().size.width))
            })
        })
    };
    let other = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::switch_pane));
    };
    let a_moment = std::time::Duration::from_millis(400);
    visual.update(|_, cx| cx.set_reduce_motion(false));
    assert_eq!(lines(&mut visual), [None, None], "one pane has no line");
    // The second pane opens with the keyboard in it: its line is there, whole, and came from nowhere.
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    let [None, Some(whole)] = lines(&mut visual) else {
        panic!("the second pane has the line");
    };
    assert!(whole > 100., "{whole}");
    assert_eq!(workspace.read_with(&visual, |w, _| w.active_line.left), None);
    // The keyboard goes to the first pane: both draw their part, and after a moment only the first has any.
    other(&mut visual);
    let [Some(coming), Some(going)] = lines(&mut visual) else {
        panic!("each pane draws its part of the line");
    };
    assert!(coming < whole && going <= whole, "{coming} {going} of {whole}");
    visual.executor().advance_clock(a_moment);
    let [Some(first), Some(second)] = lines(&mut visual) else {
        panic!("the line has arrived");
    };
    assert!(first > 100. && second < 0.5, "{first} {second}");
    // The second pane is carried under the first: the line has nowhere to run, and each draws it whole.
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            let mut stacked = e.mosaic().clone();
            assert!(stacked.move_to(1, &Spot::Edge(Side::Bottom)));
            e.set_mosaic(stacked, cx);
        });
    });
    for _ in 0..3 {
        lines(&mut visual);
        visual.executor().advance_clock(a_moment);
    }
    other(&mut visual);
    let [Some(left), Some(came)] = lines(&mut visual) else {
        panic!("each pane draws the line");
    };
    assert!(left > 100. && (left - came).abs() < 0.5, "{left} {came}");
    visual.executor().advance_clock(a_moment);
    visual.update(|_, cx| {
        explorer::explorer(cx).update(cx, |e, cx| {
            let mut beside = e.mosaic().clone();
            assert!(beside.move_to(1, &Spot::Edge(Side::End)));
            e.set_mosaic(beside, cx);
        });
    });
    for _ in 0..3 {
        lines(&mut visual);
        visual.executor().advance_clock(a_moment);
    }
    // With motion reduced it is over the pane the keyboard is in, and the other draws none.
    visual.update(|_, cx| cx.set_reduce_motion(true));
    other(&mut visual);
    other(&mut visual);
    let [None, Some(there)] = lines(&mut visual) else {
        panic!("only the second pane has the line");
    };
    assert!(there > 100., "{there}");
    // Closing the second pane takes the line with it.
    visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    assert_eq!(lines(&mut visual), [None, None]);
}

/// A pane that is no longer beside the files is painted on its way out for a moment, where it was. With motion
/// reduced it is gone.
#[gpui_kit::test]
fn a_pane_closed_beside_the_files_is_painted_on_its_way_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, workspace) = open_workspace(cx, false);
    let going = |visual: &mut VisualTestContext| {
        visual.run_until_parked();
        visual.update(TestWindowExt::render_frame);
        visual.update(|_, cx| crate::kit::leaving(cx))
    };
    let dual = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| explorer::explorer(cx).update(cx, Explorer::toggle_dual));
    };
    let preview = |visual: &mut VisualTestContext| {
        visual.update(|window, cx| window.dispatch_action(actions::TogglePreview.boxed_clone(), cx));
    };
    let a_moment = std::time::Duration::from_millis(400);
    visual.update(|_, cx| cx.set_reduce_motion(false));
    assert_eq!(going(&mut visual), 0);
    // The preview pane the window opened with is hidden.
    preview(&mut visual);
    assert_eq!(going(&mut visual), 1);
    assert!(workspace.read_with(&visual, |w, _| w.preview.is_none()));
    visual.executor().advance_clock(a_moment);
    assert_eq!(going(&mut visual), 0);
    // The second pane is opened, and closed.
    dual(&mut visual);
    going(&mut visual);
    visual.executor().advance_clock(a_moment);
    assert_eq!(going(&mut visual), 0);
    dual(&mut visual);
    assert_eq!(going(&mut visual), 1);
    visual.executor().advance_clock(a_moment);
    assert_eq!(going(&mut visual), 0);
    // With motion reduced neither is painted again.
    visual.update(|_, cx| cx.set_reduce_motion(true));
    preview(&mut visual);
    dual(&mut visual);
    going(&mut visual);
    preview(&mut visual);
    dual(&mut visual);
    assert_eq!(going(&mut visual), 0);
}

#[gpui_kit::test]
fn ctrl_shift_s_asks_which_folder_the_selection_goes_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut visual = open(cx, false);
    visual.update(|window, cx| window.press("ctrl-shift-s", cx));
    settle(&mut visual);
    visual.update(|window, cx| assert!(!window.has_active_dialog(cx), "nothing is selected"));
    visual.update(|_, cx| {
        let notes = PathBuf::from("C:\\Work\\notes.txt");
        explorer::explorer(cx).update(cx, |e, cx| e.select_only(Some(&notes), cx));
    });
    settle(&mut visual);
    visual.update(|window, cx| window.press("ctrl-shift-s", cx));
    settle(&mut visual);
    assert_eq!(role_of(&mut visual, "Move 1 item to…"), Some(Role::TextInput));
}
