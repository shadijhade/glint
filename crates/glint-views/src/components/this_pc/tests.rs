//! Headless tests of This PC: what it draws, what a click and a key do to the explorer, and the Arabic layout.
//! They run on a fake disk behind the explorer's `Source`, so nothing touches the real drives.
#![expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]

use super::*;
use crate::drops::dispatch;
use crate::explorer::fake::{FakeDisk, file, folder, path_with_unit};
use crate::explorer::{Explorer, FileOp, KnownFolder, KnownId};
use crate::platform::dragdrop::{Answer, DropAnswers, DropEffect, DropEvent};
use crate::state;
use crate::testing::{self, has, index, role_of};
use glint_model::format::format_size;
use glint_model::location::Location;
use glint_model::paths::THIS_PC;
use glint_model::store::{AppState, StartFolder};
use gpui_kit::test::{ClickOptions, TestQueryExt as _, TestWindowExt};
use gpui_kit::{ElementId, Entity, MouseButton, TestAppContext, VisualTestContext};
use std::cell::RefCell;
use std::path::PathBuf;

const HOME: &str = "C:\\Users\\me";
const DOWNLOADS: &str = "C:\\Users\\me\\Downloads";

fn drive(path: &str, label: &str, kind: DriveKind, fs: &str, total: u64, free: u64) -> Drive {
    Drive {
        path: path.into(),
        label: label.into(),
        kind,
        fs: fs.into(),
        total,
        free,
    }
}

/// C: named "Windows" with 300 of 500 used, D: with no size (not ready), E: an empty USB drive of 32.
fn standard_drives() -> Vec<Drive> {
    vec![
        drive("C:\\", "Windows", DriveKind::Fixed, "NTFS", 500, 200),
        drive("D:\\", "", DriveKind::Fixed, "", 0, 0),
        drive("E:\\", "", DriveKind::Removable, "FAT32", 32, 8),
    ]
}

/// The explorer on a fake disk with Home and Downloads, opened on This PC in pane 0. The view is the window's
/// content. `rtl` sets Arabic before anything is drawn.
fn setup(
    cx: &mut TestAppContext,
    drives: Vec<Drive>,
    rtl: bool,
) -> (VisualTestContext, Entity<ThisPc>, Entity<Explorer>, FakeDisk) {
    setup_with_index(cx, drives, rtl, None)
}

/// [`setup`] with instant search answering from `index` (the card reads it); without one the service can't be reached.
fn setup_with_index(
    cx: &mut TestAppContext,
    drives: Vec<Drive>,
    rtl: bool,
    index: Option<Source>,
) -> (VisualTestContext, Entity<ThisPc>, Entity<Explorer>, FakeDisk) {
    let known = vec![
        known_folder(KnownId::Home, "Home", HOME),
        known_folder(KnownId::Downloads, "Downloads", DOWNLOADS),
    ];
    setup_with_folders(cx, known, drives, rtl, index)
}

fn known_folder(id: KnownId, name: &'static str, path: &str) -> KnownFolder {
    KnownFolder {
        id,
        name,
        path: path.into(),
    }
}

/// [`setup_with_index`] with these known folders.
fn setup_with_folders(
    cx: &mut TestAppContext,
    known: Vec<KnownFolder>,
    drives: Vec<Drive>,
    rtl: bool,
    index: Option<Source>,
) -> (VisualTestContext, Entity<ThisPc>, Entity<Explorer>, FakeDisk) {
    cx.update(testing::init);
    if let Some(source) = index {
        cx.update(|cx| index::init_with(cx, source));
    }
    // Start-up shows This PC, not Home (the default start folder).
    cx.update(|cx| state::update(cx, |settings| settings.start_folder = StartFolder::ThisPc));
    testing::set_rtl(rtl);
    let disk = FakeDisk::new();
    disk.folder(HOME, vec![]);
    disk.folder(DOWNLOADS, vec![file(DOWNLOADS, "report.pdf", 10, 1)]);
    disk.folder("C:\\", vec![]);
    disk.folder("E:\\", vec![]);
    disk.set_known(known);
    disk.set_drives(drives);
    cx.update(|cx| crate::explorer::init_with(cx, disk.source()));
    let explorer = cx.update(|cx| crate::explorer::explorer(cx));
    let (mut visual, view) = testing::open_window(cx, |window, cx| cx.new(|cx| ThisPc::new(0, window, cx)));
    visual.update(|_, cx| explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx).detach()));
    settle(&mut visual);
    (visual, view, explorer, disk)
}

/// Lets the fake disk's answers and the explorer's tasks run until nothing is left.
fn settle(visual: &mut VisualTestContext) {
    for _ in 0..20 {
        visual.run_until_parked();
    }
}

/// Completes a frame, so queries and key presses see what is drawn now.
fn frame(visual: &mut VisualTestContext) {
    visual.update(TestWindowExt::render_frame);
}

fn click(visual: &mut VisualTestContext, id: impl Into<ElementId>) {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    settle(visual);
}

fn press(visual: &mut VisualTestContext, key: &str) {
    visual.update(|window, cx| {
        window.render_frame(cx);
        window.press(key, cx);
    });
    settle(visual);
}

/// The tab key's job: the first tile takes the focus.
fn focus_first_tile(visual: &mut VisualTestContext) {
    frame(visual);
    visual.update(Window::focus_next);
}

/// Navigates the explorer's pane 0 to `target`, and lets the listing arrive.
fn navigate(visual: &mut VisualTestContext, explorer: &Entity<Explorer>, target: &str) {
    visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            e.navigate(Location::parse(target), NavOptions::default(), cx);
        });
    });
    settle(visual);
}

/// The path the pane's tab shows now.
fn path(visual: &mut VisualTestContext, explorer: &Entity<Explorer>) -> String {
    explorer.read_with(&*visual, |e, _| {
        e.pane_tab(0)
            .map(|t| t.location.text().into_owned())
            .unwrap_or_default()
    })
}

/// Every event the view raises from now on.
fn record(visual: &mut VisualTestContext, view: &Entity<ThisPc>) -> Rc<RefCell<Vec<ThisPcEvent>>> {
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    visual.update(|_, cx| {
        cx.subscribe(view, move |_, event: &ThisPcEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    events
}

#[gpui_kit::test]
fn folders_and_drives_are_named_buttons_and_the_totals_add_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, _explorer, _disk) = setup(cx, standard_drives(), false);
    assert_eq!(role_of(&mut visual, "This PC"), Some(Role::Group));
    assert_eq!(role_of(&mut visual, "Folders"), Some(Role::Group));
    assert_eq!(role_of(&mut visual, "Home"), Some(Role::Button));
    assert_eq!(role_of(&mut visual, "Downloads"), Some(Role::Button));
    assert_eq!(role_of(&mut visual, "Windows (C:)"), Some(Role::Button));
    // A drive with no label is called by its kind.
    assert_eq!(role_of(&mut visual, "Local Disk (D:)"), Some(Role::Button));
    assert_eq!(role_of(&mut visual, "USB Drive (E:)"), Some(Role::Button));
    // The totals count only drives with a size: 500 + 32 of capacity, 200 + 8 free, 324 used (61%).
    let line = format!(
        "Total: {} used of {}, {} free, 61%",
        format_size(324),
        format_size(532),
        format_size(208)
    );
    assert_eq!(role_of(&mut visual, &line), Some(Role::Group));
    assert_eq!(role_of(&mut visual, "Devices and drives"), Some(Role::Group));
}

#[gpui_kit::test]
fn a_phone_is_a_tile_that_opens_and_says_what_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let phone = r"shell:Devices\Pixel 8";
    let drives = vec![
        drive("C:\\", "", DriveKind::Fixed, "NTFS", 500, 200),
        drive(phone, "Pixel 8", DriveKind::Device, "", 0, 0),
    ];
    let (mut visual, view, explorer, disk) = setup(cx, drives, false);
    disk.folder(phone, vec![folder(phone, "Storage")]);
    assert_eq!(role_of(&mut visual, "Pixel 8"), Some(Role::Button));
    view.read_with(&visual, |view, _| {
        let tile = view.drives.last().expect("the phone is the last one");
        assert_eq!(tile.subtitle, "Portable device");
    });
    click(&mut visual, ("this-pc-drive", 3usize));
    assert_eq!(path(&mut visual, &explorer), phone);
}

#[gpui_kit::test]
fn a_drives_bar_has_the_themes_color_for_it_and_is_red_on_one_nearly_full(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let drives = vec![
        drive("C:\\", "", DriveKind::Fixed, "NTFS", 500, 200),
        drive("E:\\", "", DriveKind::Fixed, "NTFS", 500, 10),
    ];
    let (mut visual, ..) = setup(cx, drives, false);
    let (accent, red) = visual.update(|_, cx| {
        let t = theme::tokens(cx);
        (t.primary, t.destructive)
    });
    // The two folders come before the drives.
    let fills = |visual: &mut VisualTestContext| [2usize, 3].map(|ix| testing::fills_in(visual, ("this-pc-drive", ix)));
    let [roomy, full] = fills(&mut visual);
    assert!(roomy.contains(&accent) && full.contains(&red), "{roomy:?} {full:?}");
    let own = testing::color_drive_bars(&mut visual);
    let [roomy, full] = fills(&mut visual);
    assert!(roomy.contains(&own) && !roomy.contains(&accent), "{roomy:?}");
    assert!(full.contains(&red) && !full.contains(&own), "{full:?}");
}

#[gpui_kit::test]
fn a_click_on_a_folder_or_a_drive_opens_it_in_this_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, explorer, _disk) = setup(cx, standard_drives(), false);
    click(&mut visual, ("this-pc-folder", 1usize));
    assert_eq!(path(&mut visual, &explorer), DOWNLOADS);
    navigate(&mut visual, &explorer, THIS_PC);
    assert_eq!(path(&mut visual, &explorer), THIS_PC);
    // C: is the third tile: after the two folders.
    click(&mut visual, ("this-pc-drive", 2usize));
    assert_eq!(path(&mut visual, &explorer), "C:\\");
}

#[gpui_kit::test]
fn a_middle_click_opens_the_folder_in_a_new_tab_and_stays_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, explorer, _disk) = setup(cx, standard_drives(), false);
    frame(&mut visual);
    visual.update(|window, cx| {
        window.click_with_options(
            ("this-pc-folder", 0usize),
            ClickOptions::default().with_button(MouseButton::Middle),
            cx,
        );
    });
    settle(&mut visual);
    explorer.read_with(&visual, |e, _| {
        let tabs = &e.panes()[0].tabs;
        assert_eq!(tabs.len(), 2, "one new tab beside This PC");
        assert_eq!(e.tab(tabs[1]).map(|t| &t.location), Some(&Location::parse(HOME)));
        assert_eq!(
            e.tab(tabs[0]).map(|t| t.location.text()).as_deref(),
            Some(THIS_PC),
            "This PC stays where it was"
        );
    });
}

#[gpui_kit::test]
fn a_right_click_asks_for_the_menu_of_the_tile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, explorer, _disk) = setup(cx, standard_drives(), false);
    let events = record(&mut visual, &view);
    frame(&mut visual);
    visual.update(|window, cx| window.right_click(("this-pc-folder", 0usize), cx));
    settle(&mut visual);
    let raised = events.borrow();
    assert!(
        matches!(raised.as_slice(), [ThisPcEvent::ContextMenu { path, .. }] if path.text() == HOME),
        "the folder's menu was asked for"
    );
    // The menu doesn't open the folder.
    assert_eq!(path(&mut visual, &explorer), THIS_PC);
}

#[gpui_kit::test]
fn the_menu_key_asks_for_the_menu_of_the_tile_the_keyboard_is_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, explorer, _disk) = setup(cx, standard_drives(), false);
    let events = record(&mut visual, &view);
    focus_first_tile(&mut visual);
    press(&mut visual, "shift-f10");
    press(&mut visual, "end");
    press(&mut visual, "menu");
    let tile = visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(("this-pc-folder", 0usize)).bounds()
    });
    let raised = events.borrow();
    let menus = raised.iter().map(|event| match event {
        ThisPcEvent::ContextMenu {
            path,
            position,
            shift: false,
        } => (path.text().into_owned(), *position),
        other => panic!("{other:?}"),
    });
    let (paths, places): (Vec<String>, Vec<Point<Pixels>>) = menus.unzip();
    assert_eq!(paths, [HOME, "E:\\"]);
    assert_eq!(places[0], tile.bottom_left(), "under the tile");
    assert_eq!(path(&mut visual, &explorer), THIS_PC);
}

#[gpui_kit::test]
fn the_drive_actions_say_which_drive_they_are_for_and_leave_it_closed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, explorer, _disk) = setup(cx, standard_drives(), false);
    let events = record(&mut visual, &view);
    // The drives follow the two folders, so C: is the drive at index 2.
    click(&mut visual, ("this-pc-recent", 2usize));
    assert_eq!(
        path(&mut visual, &explorer),
        THIS_PC,
        "the actions don't open the drive"
    );
    let raised = events.borrow();
    assert!(
        matches!(
            raised.as_slice(),
            [ThisPcEvent::RecentChanges { path }] if path == "C:\\"
        ),
        "the action raised its event: {raised:?}"
    );
}

#[gpui_kit::test]
fn map_disk_usage_opens_the_drive_and_asks_for_the_map(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, explorer, _disk) = setup(cx, standard_drives(), false);
    let events = record(&mut visual, &view);
    click(&mut visual, ("this-pc-map", 2usize));
    assert_eq!(path(&mut visual, &explorer), "C:\\");
    let tab = explorer.read_with(&visual, |e, _| e.pane_tab_id(0));
    let raised = events.borrow();
    assert!(
        matches!(raised.as_slice(), [ThisPcEvent::DiskUsage { tab: shown }] if *shown == tab),
        "the usage map was asked for on the drive's tab"
    );
}

#[gpui_kit::test]
fn the_first_tab_stop_is_the_first_folder_and_arrows_move_between_tiles(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, explorer, _disk) = setup(cx, standard_drives(), false);
    focus_first_tile(&mut visual);
    // Right moves to Downloads, and Enter opens the tile with the focus.
    press(&mut visual, "right");
    press(&mut visual, "enter");
    assert_eq!(path(&mut visual, &explorer), DOWNLOADS);
}

#[gpui_kit::test]
fn with_the_keyboard_on_no_tile_an_arrow_goes_to_the_first_and_end_to_the_last(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, explorer, _disk) = setup(cx, standard_drives(), false);
    let page =
        |visual: &mut VisualTestContext| visual.update(|window, cx| view.update(cx, |page, cx| page.focus(window, cx)));
    let tile = |visual: &mut VisualTestContext| visual.update(|window, cx| view.read(cx).focused_tile(window));
    page(&mut visual);
    press(&mut visual, "enter");
    assert_eq!((path(&mut visual, &explorer).as_str(), tile(&mut visual)), ("", None));
    press(&mut visual, "end");
    assert_eq!(tile(&mut visual), Some(4));
    page(&mut visual);
    press(&mut visual, "down");
    assert_eq!(tile(&mut visual), Some(0));
    press(&mut visual, "enter");
    assert_eq!(path(&mut visual, &explorer), HOME);
}

#[gpui_kit::test]
fn down_from_the_folders_lands_in_the_drives_and_space_opens_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, explorer, _disk) = setup(cx, standard_drives(), false);
    focus_first_tile(&mut visual);
    // Both folders fit in one row, so Down from Home goes to the first drive, C:.
    press(&mut visual, "down");
    press(&mut visual, "space");
    assert_eq!(path(&mut visual, &explorer), "C:\\");
}

/// Issue #94.
#[gpui_kit::test]
fn the_names_go_under_the_pictures_where_that_puts_all_folders_on_one_line(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let known: Vec<KnownFolder> = [
        (KnownId::Home, "Home"),
        (KnownId::Desktop, "Desktop"),
        (KnownId::Documents, "Documents"),
        (KnownId::Downloads, "Downloads"),
        (KnownId::Pictures, "Pictures"),
        (KnownId::Music, "Music"),
        (KnownId::Videos, "Videos"),
    ]
    .map(|(id, name)| known_folder(id, name, &format!("{HOME}\\{name}")))
    .into();
    let folders = known.len();
    let (mut visual, view, explorer, _disk) = setup_with_folders(cx, known, standard_drives(), false, None);
    // The cards' lines, and the height of a card, in a window of this width.
    let mut laid_out = |width: f32| {
        visual.simulate_resize(size(px(width), px(800.)));
        // The first frame measures the row, and the next is drawn for it.
        frame(&mut visual);
        settle(&mut visual);
        frame(&mut visual);
        let cards = view.read_with(&visual, |view, _| view.folder_bounds.borrow().clone());
        let mut lines: Vec<Pixels> = cards.iter().map(Bounds::top).collect();
        lines.dedup();
        assert_eq!(cards.len(), folders);
        (lines.len(), cards[0].size.height)
    };
    let (lines, beside) = laid_out(1400.);
    assert_eq!(lines, 1);
    let (lines, under) = laid_out(900.);
    assert_eq!(lines, 1);
    assert!(under > beside, "the name is under the picture: {under} and {beside}");
    assert_eq!(
        laid_out(600.),
        (3, beside),
        "too narrow for one line, they stand as ever"
    );
    // The arrows go by the lines as they are drawn: down from the first folder of the one line is the first drive.
    laid_out(900.);
    focus_first_tile(&mut visual);
    press(&mut visual, "down");
    press(&mut visual, "enter");
    assert_eq!(path(&mut visual, &explorer), "C:\\");
}

#[gpui_kit::test]
fn end_goes_to_the_last_tile_and_enter_opens_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, explorer, _disk) = setup(cx, standard_drives(), false);
    focus_first_tile(&mut visual);
    press(&mut visual, "end");
    press(&mut visual, "enter");
    assert_eq!(path(&mut visual, &explorer), "E:\\", "the last tile is the USB drive");
}

#[gpui_kit::test]
fn home_goes_back_to_the_first_tile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, explorer, _disk) = setup(cx, standard_drives(), false);
    focus_first_tile(&mut visual);
    press(&mut visual, "end");
    press(&mut visual, "home");
    press(&mut visual, "enter");
    assert_eq!(path(&mut visual, &explorer), HOME);
}

#[gpui_kit::test]
fn a_removable_drive_without_a_size_still_offers_eject(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let drives = vec![drive("E:\\", "", DriveKind::Removable, "", 0, 0)];
    let (mut visual, _view, _explorer, _disk) = setup(cx, drives, false);
    assert_eq!(role_of(&mut visual, "Safely eject USB Drive (E:)"), Some(Role::Button));
    assert!(!has(&mut visual, "Map disk usage"), "no size, no map");
}

#[gpui_kit::test]
fn a_usb_hard_disk_offers_eject_and_names_every_drive_that_goes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let drives = vec![
        drive("C:\\", "", DriveKind::Fixed, "NTFS", 0, 0),
        drive("E:\\", "Photos", DriveKind::External(2), "NTFS", 0, 0),
        drive("F:\\", "Films", DriveKind::External(2), "NTFS", 0, 0),
    ];
    let (mut visual, _view, _explorer, _disk) = setup(cx, drives, false);
    for name in ["Photos (E:) and Films (F:)", "Films (F:) and Photos (E:)"] {
        assert_eq!(
            role_of(&mut visual, &format!("Safely eject {name}")),
            Some(Role::Button)
        );
    }
    assert!(!has(&mut visual, "Safely eject Local Disk (C:)"));
}

#[gpui_kit::test]
fn a_fixed_drive_without_a_size_has_no_actions(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let drives = vec![drive("D:\\", "", DriveKind::Fixed, "", 0, 0)];
    let (mut visual, _view, _explorer, _disk) = setup(cx, drives, false);
    assert_eq!(role_of(&mut visual, "Local Disk (D:)"), Some(Role::Button));
    assert!(!has(&mut visual, "Safely eject Local Disk (D:)"));
    assert!(!has(&mut visual, "Recent changes"));
}

#[gpui_kit::test]
fn this_pc_draws_nothing_while_the_pane_shows_a_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, explorer, _disk) = setup(cx, standard_drives(), false);
    assert!(has(&mut visual, "Folders"));
    navigate(&mut visual, &explorer, DOWNLOADS);
    assert!(!has(&mut visual, "Folders"));
    assert!(!has(&mut visual, "Windows (C:)"));
}

/// Issue #113.
#[gpui_kit::test]
fn without_the_folders_there_are_the_drives_and_the_keys_go_by_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, explorer, _disk) = setup(cx, standard_drives(), false);
    let show = |visual: &mut VisualTestContext, folders: bool| {
        visual.update(|_, cx| state::update(cx, |s| s.this_pc.folders = folders));
        settle(visual);
    };
    show(&mut visual, false);
    assert!(!has(&mut visual, "Folders") && !has(&mut visual, "Home"));
    focus_first_tile(&mut visual);
    press(&mut visual, "enter");
    assert_eq!(path(&mut visual, &explorer), "C:\\");
    navigate(&mut visual, &explorer, THIS_PC);
    show(&mut visual, true);
    assert!(has(&mut visual, "Folders") && has(&mut visual, "Home"));
}

#[gpui_kit::test]
fn an_arabic_drive_name_is_drawn_and_the_arrows_mirror(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let drives = vec![
        drive("C:\\", "قرص النظام", DriveKind::Fixed, "NTFS", 500, 200),
        drive("E:\\", "", DriveKind::Removable, "FAT32", 32, 8),
    ];
    let (mut visual, _view, explorer, _disk) = setup(cx, drives, true);
    assert_eq!(role_of(&mut visual, "قرص النظام (C:)"), Some(Role::Button));
    focus_first_tile(&mut visual);
    // In Arabic the arrow that points to the left moves forward through the tiles.
    press(&mut visual, "left");
    press(&mut visual, "enter");
    assert_eq!(path(&mut visual, &explorer), DOWNLOADS);
    testing::set_rtl(false);
}

/// Issue #140.
#[gpui_kit::test]
fn a_known_folder_has_the_icon_that_a_person_chose_for_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, explorer, disk) = setup(cx, standard_drives(), false);
    assert!(!testing::has_given_icon(&mut visual));
    testing::give_icon(&disk, DOWNLOADS);
    explorer.update(&mut visual, Explorer::look_again);
    testing::settle(&mut visual, "its icon", testing::has_given_icon);
}

#[gpui_kit::test]
fn a_known_folder_is_named_in_the_interface_language(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    cx.update(testing::init);
    testing::set_rtl(true);
    let disk = FakeDisk::new();
    disk.set_known(vec![KnownFolder {
        id: KnownId::Documents,
        name: "Documents",
        path: "C:\\Users\\me\\Documents".into(),
    }]);
    disk.set_drives(standard_drives());
    cx.update(|cx| crate::explorer::init_with(cx, disk.source()));
    let explorer = cx.update(|cx| crate::explorer::explorer(cx));
    speaking(Language::Ar, || {
        let (mut visual, _view) = testing::open_window(cx, |window, cx| cx.new(|cx| ThisPc::new(0, window, cx)));
        visual.update(|_, cx| explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx).detach()));
        settle(&mut visual);
        // The catalog has Documents in Arabic, so the tile says so.
        assert_eq!(role_of(&mut visual, "المستندات"), Some(Role::Button));
    });
    testing::set_rtl(false);
}

/// Where tile `index` (folders first) was painted last: its middle, in window pixels, as the drop target sees it.
fn tile_middle(visual: &mut VisualTestContext, view: &Entity<ThisPc>, index: usize) -> (f32, f32) {
    frame(visual);
    let center = view.read_with(&*visual, |v, _| {
        let known = v.known.len();
        let places = if index < known {
            v.folder_bounds.borrow().get(index).copied()
        } else {
            v.drive_bounds.borrow().get(index - known).copied()
        };
        places.map(|bounds| bounds.center())
    });
    let center = center.expect("the tile is painted");
    (f32::from(center.x), f32::from(center.y))
}

/// A drag of `paths` over the point (x, y), dropped there with `effect` if the tile takes it. Returns the answer
/// the tile gave while the drag was over the point.
fn drop_at(visual: &mut VisualTestContext, paths: &[&str], (x, y): (f32, f32), effect: DropEffect) -> Answer {
    let files: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
    let answers = DropAnswers::default();
    visual.update(|window, cx| {
        window.render_frame(cx);
        dispatch(
            DropEvent::Enter {
                paths: files.clone(),
                x,
                y,
            },
            &answers,
            window,
            cx,
        );
        dispatch(DropEvent::Over { x, y }, &answers, window, cx);
    });
    let answer = answers.get();
    // What the target sends for the drop: the drag has left where the tile refused it.
    let dropped = if matches!(answer, Answer::Accept(_)) {
        DropEvent::Drop {
            paths: files,
            x,
            y,
            drag: testing::drag_for(effect),
        }
    } else {
        DropEvent::Leave
    };
    visual.update(|window, cx| dispatch(dropped, &answers, window, cx));
    settle(visual);
    answer
}

#[gpui_kit::test]
fn files_dropped_on_a_folder_tile_are_copied_into_it_and_the_drag_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _explorer, disk) = setup(cx, standard_drives(), false);
    let downloads = tile_middle(&mut visual, &view, 1);
    let source = "C:\\Users\\me\\Desktop\\ملف.txt";
    match drop_at(&mut visual, &[source], downloads, DropEffect::Copy) {
        Answer::Accept(under) => {
            assert_eq!(under.name, "Downloads");
            assert_eq!(under.copy, "Copy to %1", "the words stand for the folder's name");
            assert_eq!(under.moves, "Move to %1");
        }
        other => panic!("the folder takes the drop, got {other:?}"),
    }
    let copied = disk.ops().iter().any(|op| {
        matches!(op, FileOp::Copy { sources, dest }
            if dest == Path::new(DOWNLOADS) && sources.len() == 1 && sources[0] == Path::new(source))
    });
    assert!(copied, "the file was copied into Downloads: {:?}", disk.ops());
}

/// Bug: the dragged picture named the folder under a dialog, where nothing can be dropped.
#[gpui_kit::test]
fn files_over_a_dialog_are_not_over_the_tile_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _explorer, _disk) = setup(cx, standard_drives(), false);
    let downloads = tile_middle(&mut visual, &view, 1);
    visual.update(|window, cx| window.open_dialog(cx, |dialog, _, _| dialog));
    let source = r"C:\Users\me\Desktop\ملف.txt";
    assert_eq!(
        drop_at(&mut visual, &[source], downloads, DropEffect::Copy),
        Answer::Refuse
    );
}

#[gpui_kit::test]
fn shift_on_a_drop_moves_the_files_and_the_words_are_arabic_in_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _explorer, disk) = setup(cx, standard_drives(), true);
    let downloads = tile_middle(&mut visual, &view, 1);
    let answer = drop_at(
        &mut visual,
        &["C:\\Users\\me\\Desktop\\ملف.txt"],
        downloads,
        DropEffect::Move,
    );
    assert!(
        matches!(&answer, Answer::Accept(under) if under.copy == "Copy to %1" && under.moves == "Move to %1"),
        "the words are in Arabic: {answer:?}"
    );
    assert!(
        disk.ops().iter().any(|op| matches!(op, FileOp::Move { .. })),
        "Shift moved the file: {:?}",
        disk.ops()
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_cd_drive_and_the_folder_the_files_are_in_refuse_a_drop(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let drives = vec![
        drive("C:\\", "Windows", DriveKind::Fixed, "NTFS", 500, 200),
        drive("D:\\", "", DriveKind::Cdrom, "", 0, 0),
    ];
    let (mut visual, view, _explorer, disk) = setup(cx, drives, false);
    // The drives follow the two folders: the disc is at index 3.
    let cd_tile = tile_middle(&mut visual, &view, 3);
    assert!(
        matches!(
            drop_at(
                &mut visual,
                &["C:\\Users\\me\\Desktop\\a.txt"],
                cd_tile,
                DropEffect::Copy
            ),
            Answer::Refuse
        ),
        "a disc is read-only"
    );
    let downloads = tile_middle(&mut visual, &view, 1);
    let already_there = format!("{DOWNLOADS}\\notes.txt");
    assert!(
        matches!(
            drop_at(&mut visual, &[already_there.as_str()], downloads, DropEffect::Copy),
            Answer::Refuse
        ),
        "the files are in that folder already"
    );
    assert!(disk.ops().is_empty(), "nothing was copied or moved: {:?}", disk.ops());
}

#[gpui_kit::test]
fn the_tile_under_the_files_lights_up_and_lets_go_when_they_leave(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, view, _explorer, _disk) = setup(cx, standard_drives(), false);
    let (x, y) = tile_middle(&mut visual, &view, 1);
    let answers = DropAnswers::default();
    let files = vec![PathBuf::from("C:\\Users\\me\\Desktop\\a.txt")];
    visual.update(|window, cx| {
        window.render_frame(cx);
        dispatch(
            DropEvent::Enter {
                paths: files.clone(),
                x,
                y,
            },
            &answers,
            window,
            cx,
        );
        dispatch(DropEvent::Over { x, y }, &answers, window, cx);
    });
    assert_eq!(
        view.read_with(&visual, |v, _| v.drop_over.get()),
        Some(1),
        "Downloads is lit"
    );
    // The pointer goes to the page's padding, where no tile is: the tile lets go.
    visual.update(|window, cx| {
        dispatch(DropEvent::Over { x: 5., y: 5. }, &answers, window, cx);
    });
    assert_eq!(view.read_with(&visual, |v, _| v.drop_over.get()), None);
}

#[gpui_kit::test]
fn ejecting_a_drive_goes_through_the_explorer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, _explorer, disk) = setup(cx, standard_drives(), false);
    // E: is the third drive, after the two folders: index 4.
    click(&mut visual, ("this-pc-eject", 4usize));
    assert_eq!(disk.ejected(), vec!["E:\\".to_string()]);
}

#[gpui_kit::test]
fn the_arrow_keys_scroll_the_page_to_bring_the_focused_tile_into_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let drives: Vec<Drive> = (b'C'..=b'Z')
        .map(|letter| {
            drive(
                &format!("{}:\\", letter as char),
                "",
                DriveKind::Fixed,
                "NTFS",
                500,
                200,
            )
        })
        .collect();
    let (mut visual, view, _explorer, _disk) = setup(cx, drives, false);
    assert_eq!(
        view.read_with(&visual, |v, _| v.scroll.offset().y),
        px(0.),
        "the page starts at the top"
    );
    focus_first_tile(&mut visual);
    press(&mut visual, "end");
    frame(&mut visual);
    let last = view
        .read_with(&visual, |v, _| v.drive_bounds.borrow().last().copied())
        .expect("the last drive is painted");
    let page = view.read_with(&visual, |v, _| v.scroll.bounds());
    assert!(
        view.read_with(&visual, |v, _| v.scroll.offset().y) < px(0.),
        "the page scrolled down"
    );
    assert!(
        last.top() >= page.top() && last.bottom() <= page.bottom(),
        "the last tile is wholly in view"
    );
}

use crate::components::status_bar::index::{Index, IndexError, IndexState, Source, Volume, VolumeState};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// An index source answering `status` (changeable through the returned handle), and turning on as `enable` says. As
/// with a real service, a turn-on that works is what it answers from then on.
fn fake_index(status: Index, enable: Result<Index, IndexError>) -> (Source, Arc<Mutex<Index>>, Arc<AtomicUsize>) {
    let shared = Arc::new(Mutex::new(status));
    let enables = Arc::new(AtomicUsize::new(0));
    let (read, turned, count) = (shared.clone(), shared.clone(), enables.clone());
    let source = Source {
        status: Arc::new(move || {
            let now = read.lock().map_or_else(|p| p.into_inner().clone(), |g| g.clone());
            Box::pin(async move { Ok(now) })
        }),
        enable: Arc::new(move || {
            count.fetch_add(1, Ordering::SeqCst);
            if let Ok(on) = &enable {
                *turned.lock().unwrap_or_else(PoisonError::into_inner) = on.clone();
            }
            let answer = enable.clone();
            Box::pin(async move { answer })
        }),
    };
    (source, shared, enables)
}

fn volume(name: &str, state: VolumeState, progress: u64, total: u64) -> Volume {
    Volume {
        drive: name.into(),
        state,
        progress,
        progress_total: total,
    }
}

fn card_setup(
    cx: &mut TestAppContext,
    status: Index,
    enable: Result<Index, IndexError>,
) -> (VisualTestContext, Arc<Mutex<Index>>, Arc<AtomicUsize>) {
    let (source, shared, enables) = fake_index(status, enable);
    let (visual, _view, _explorer, _disk) = setup_with_index(cx, standard_drives(), false, Some(source));
    (visual, shared, enables)
}

/// Lets core's threads answer until `done` holds.
fn wait_until(visual: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
    testing::until(visual, "the view's state", settle, done);
}

const OFFER: &str =
    "Turn on instant search to find files on every drive in milliseconds and see folder sizes as they open.";

#[gpui_kit::test]
fn the_card_offers_turning_on_when_the_service_is_off_and_turning_on_calls_the_service(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (source, _shared, enables) = fake_index(
        index(IndexState::Off, vec![]),
        Ok(index(IndexState::On, vec![volume("C:", VolumeState::Ready, 0, 0)])),
    );
    let (mut visual, _view, _explorer, _disk) = setup_with_index(cx, standard_drives(), false, Some(source));
    wait_until(&mut visual, |cx| has(cx, OFFER));
    assert!(has(&mut visual, OFFER));
    assert_eq!(role_of(&mut visual, OFFER), Some(Role::Status));
    assert!(has(&mut visual, "Turn on instant search"));
    click(&mut visual, "this-pc-instant-search-button");
    // The service is asked off the UI thread.
    wait_until(&mut visual, |_| enables.load(Ordering::SeqCst) == 1);
    assert_eq!(enables.load(Ordering::SeqCst), 1);
    // The service's answer says every drive is read: the card goes.
    wait_until(&mut visual, |cx| !has(cx, OFFER));
    assert!(!has(&mut visual, OFFER));
}

/// Issue #94. What instant search does once it is on is still said here.
#[gpui_kit::test]
fn the_offer_is_closed_for_good_and_nothing_else_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (source, shared, _enables) = fake_index(index(IndexState::Off, vec![]), Err(IndexError::Cancelled));
    let (mut visual, view, _explorer, _disk) = setup_with_index(cx, standard_drives(), false, Some(source));
    visual.update(|_, cx| crate::persistence::init_with(cx, AppState::default()));
    wait_until(&mut visual, |cx| has(cx, OFFER));
    click(&mut visual, "this-pc-instant-search-close");
    assert!(!has(&mut visual, OFFER));
    let kept = visual.update(|_, cx| crate::persistence::app(cx).expect("the saved state").notices.clone());
    assert_eq!(kept.get(OFFER_CLOSED).map(String::as_str), Some("1"), "{kept:?}");
    *shared.lock().unwrap_or_else(PoisonError::into_inner) = index(IndexState::On, vec![]);
    view.update(&mut visual, |view, cx| view.index.update(cx, IndexModel::refresh));
    wait_until(&mut visual, |cx| has(cx, "Instant search is starting…"));
    assert!(!has(&mut visual, "Don't offer this again"));
}

#[gpui_kit::test]
fn an_offer_closed_in_an_earlier_run_stays_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (source, _shared, _enables) = fake_index(index(IndexState::Off, vec![]), Err(IndexError::Cancelled));
    let (mut visual, view, _explorer, _disk) = setup_with_index(cx, standard_drives(), false, Some(source));
    let mut saved = AppState::default();
    saved.first_notice(OFFER_CLOSED, "1");
    visual.update(|_, cx| crate::persistence::init_with(cx, saved));
    wait_until(&mut visual, |cx| {
        cx.update(|_, cx| view.read(cx).index.read(cx).info().is_some())
    });
    assert!(!has(&mut visual, OFFER));
}

/// As in a secondary window, which can't change what the saved state keeps.
#[gpui_kit::test]
fn an_offer_closed_where_nothing_is_saved_stays_away_as_long_as_the_window_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _shared, _enables) = card_setup(cx, index(IndexState::Off, vec![]), Err(IndexError::Cancelled));
    wait_until(&mut visual, |cx| has(cx, OFFER));
    click(&mut visual, "this-pc-instant-search-close");
    assert!(!has(&mut visual, OFFER));
}

#[gpui_kit::test]
fn a_stopped_service_gets_the_same_offer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _shared, _enables) =
        card_setup(cx, index(IndexState::Stopped, vec![]), Err(IndexError::Cancelled));
    wait_until(&mut visual, |cx| has(cx, OFFER));
    assert!(has(&mut visual, OFFER));
    // A declined approval says nothing and keeps the offer.
    click(&mut visual, "this-pc-instant-search-button");
    assert!(has(&mut visual, OFFER));
}

#[gpui_kit::test]
fn the_card_says_starting_then_reading_with_progress(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (source, shared, _enables) = fake_index(index(IndexState::On, vec![]), Ok(index(IndexState::On, vec![])));
    let (mut visual, view, _explorer, _disk) = setup_with_index(cx, standard_drives(), false, Some(source));
    wait_until(&mut visual, |cx| has(cx, "Instant search is starting…"));
    assert!(has(&mut visual, "Instant search is starting…"));
    assert!(!has(&mut visual, "Turn on instant search"), "no button while starting");
    *shared.lock().unwrap_or_else(PoisonError::into_inner) = index(
        IndexState::On,
        vec![
            volume("C:", VolumeState::Scanning, 25, 100),
            volume("D:", VolumeState::Scanning, 1, 0),
        ],
    );
    view.update(&mut visual, |view, cx| view.index.update(cx, IndexModel::refresh));
    wait_until(&mut visual, |cx| has(cx, "Indexing C: 25%… · Indexing D:…"));
    assert!(has(&mut visual, "Indexing C: 25%… · Indexing D:…"));
    assert!(!has(&mut visual, "Retry"));
    // Set apart by the separator the language words, which the pseudo-language marks.
    glint_model::i18n::speaking(glint_model::i18n::Language::Pseudo, || {
        visual.update(|window, _| window.refresh());
        let line = i18n::join(
            &[
                crate::t!("Indexing {volume} {percent}%…", volume = "C:", percent = 25),
                crate::t!("Indexing {volume}…", volume = "D:"),
            ],
            i18n::Separator::Dot,
        );
        assert!(has(&mut visual, &line), "{line}");
    });
}

#[gpui_kit::test]
fn a_failed_drive_shows_retry_which_calls_the_service(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _shared, enables) = card_setup(
        cx,
        index(IndexState::On, vec![volume("D:", VolumeState::Error, 0, 0)]),
        Ok(index(IndexState::On, vec![volume("D:", VolumeState::Error, 0, 0)])),
    );
    wait_until(&mut visual, |cx| has(cx, "D: couldn't be indexed"));
    assert!(has(&mut visual, "D: couldn't be indexed"));
    assert!(has(&mut visual, "Retry"));
    click(&mut visual, "this-pc-instant-search-button");
    assert_eq!(enables.load(Ordering::SeqCst), 1);
}

#[gpui_kit::test]
fn no_card_when_all_is_well_when_unfixable_or_when_the_service_cannot_be_reached(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _s, _e) = card_setup(
        cx,
        index(IndexState::On, vec![volume("C:", VolumeState::Ready, 0, 0)]),
        Ok(index(IndexState::On, vec![])),
    );
    settle(&mut visual);
    assert!(!has(&mut visual, "Instant search is starting…"));
    assert!(visual.update(|window, _| window.try_find_by_label("Retry").is_none()));
    assert!(!has(&mut visual, OFFER));
}

#[gpui_kit::test]
fn another_accounts_service_gets_no_card(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _s, _e) = card_setup(
        cx,
        index(IndexState::NoAccess, vec![]),
        Ok(index(IndexState::On, vec![])),
    );
    settle(&mut visual);
    assert!(!has(&mut visual, OFFER));
}

#[gpui_kit::test]
fn the_card_is_not_drawn_without_an_index_source(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut visual, _view, _explorer, _disk) = setup(cx, standard_drives(), false);
    assert!(!has(&mut visual, OFFER));
}

#[gpui_kit::test]
fn a_tile_whose_path_is_not_valid_unicode_is_found_by_that_path(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(testing::init);
    cx.update(|cx| state::update(cx, |settings| settings.start_folder = StartFolder::ThisPc));
    let odd = path_with_unit("C:\\Users\\me\\Odd", 0xD800, "");
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![]);
    disk.set_known(vec![KnownFolder {
        id: KnownId::Documents,
        name: "Documents",
        path: odd.clone(),
    }]);
    disk.set_drives(standard_drives());
    cx.update(|cx| crate::explorer::init_with(cx, disk.source()));
    let explorer = cx.update(|cx| crate::explorer::explorer(cx));
    let (mut visual, view) = testing::open_window(cx, |window, cx| cx.new(|cx| ThisPc::new(0, window, cx)));
    visual.update(|_, cx| explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx).detach()));
    settle(&mut visual);
    frame(&mut visual);
    let spot = |visual: &mut VisualTestContext, path: &Path| visual.update(|_, cx| view.read(cx).spot_of(path));
    assert!(spot(&mut visual, &odd).is_some(), "the tile is found by its own path");
    // The same path with U+FFFD for the unpaired surrogate is another folder.
    let lossy = PathBuf::from(odd.to_string_lossy().into_owned());
    assert_eq!(spot(&mut visual, &lossy), None);
}

/// Instant search turned on from another view (the offer, the disk usage map, History) is seen here, and the card's
/// offer goes.
#[gpui_kit::test]
fn instant_search_turned_on_elsewhere_is_seen_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let on = index(IndexState::On, vec![volume("C:", VolumeState::Ready, 0, 0)]);
    let (mut visual, _shared, enables) = card_setup(cx, index(IndexState::Off, vec![]), Ok(on));
    wait_until(&mut visual, |cx| has(cx, OFFER));
    visual.update(|window, cx| index::turn_on(window, cx).detach());
    wait_until(&mut visual, |_| enables.load(Ordering::SeqCst) == 1);
    wait_until(&mut visual, |cx| !has(cx, OFFER));
}

/// Instant search turned off from another view (Settings) is seen here, and the offer comes back.
#[gpui_kit::test]
fn instant_search_turned_off_elsewhere_is_seen_here(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let on = index(IndexState::On, vec![volume("C:", VolumeState::Ready, 0, 0)]);
    let (mut visual, shared, _enables) = card_setup(cx, on.clone(), Ok(on));
    wait_until(&mut visual, |cx| {
        cx.update(|_, cx| shared_model(cx).read(cx).info().is_some())
    });
    assert!(!has(&mut visual, OFFER));
    let turned = visual.update(|_, cx| {
        shared_model(cx).update(cx, |model, cx| {
            model.turn_with(
                move || {
                    *shared.lock().unwrap_or_else(PoisonError::into_inner) = index(IndexState::Off, vec![]);
                    async {}
                },
                cx,
            )
        })
    });
    assert!(turned.is_some());
    wait_until(&mut visual, |cx| has(cx, OFFER));
}

/// A second press while the first turn waits for Windows' approval starts nothing.
#[gpui_kit::test]
fn a_second_turn_on_while_one_is_under_way_starts_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let on = index(IndexState::On, vec![volume("C:", VolumeState::Ready, 0, 0)]);
    let (mut visual, _shared, enables) = card_setup(cx, index(IndexState::Off, vec![]), Ok(on));
    wait_until(&mut visual, |cx| has(cx, OFFER));
    let (first, second) = visual.update(|window, cx| {
        let first = index::turn_on(window, cx);
        (first, index::turn_on(window, cx))
    });
    wait_until(&mut visual, |cx| !has(cx, OFFER));
    assert_eq!(enables.load(Ordering::SeqCst), 1);
    assert!(visual.foreground_executor().block_test(first));
    assert!(!visual.foreground_executor().block_test(second));
}
