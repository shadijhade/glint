//! Headless tests of the tabs (a list in the rail, one tab under the other), on a fake disk behind the explorer.

use super::draw::drop_marker;
use super::*;
use crate::components::file_grid::labeled_in;
use crate::components::menus::MenuViewEvent;
use crate::components::mosaic::{MosaicEvent, MosaicHand, TileIsland, TileZone, mosaic};
use crate::components::row_facts::fake::{MarksBackend, Media};
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{NavOptions, tags};
use crate::platform::dragdrop::Answer;
use crate::testing::{self, bounds_of as bounds, card};
use glint_model::location::Location;
use glint_model::marks::Marks;
use glint_model::mosaic::Spot;
use glint_model::paths::into_text;
use gpui_kit::test::{ClickOptions, TestEventExt as _, TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};

/// A fake disk with a few folders, one of them with an Arabic name.
fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\",
        vec![folder("C:\\", "a"), folder("C:\\", "b"), folder("C:\\", "تقارير")],
    );
    disk.folder("C:\\a", vec![file("C:\\a", "one.txt", 1, 1)]);
    disk.folder("C:\\b", vec![file("C:\\b", "two.txt", 1, 1)]);
    disk.folder("C:\\تقارير", vec![file("C:\\تقارير", "ملف.txt", 1, 1)]);
    disk
}

/// An app whose marks are read without core: only these paths have any.
fn init(cx: &mut App, marks: &[(&str, Marks)]) -> Arc<MarksBackend> {
    testing::init(cx);
    let backend = MarksBackend::with(marks);
    tags::init_with(cx, backend.clone());
    row_facts::init_with(cx, Media::with(vec![]));
    backend
}

/// The strip in a window over an explorer on the fake disk, in English or Arabic.
fn open(cx: &mut TestAppContext, rtl: bool) -> (VisualTestContext, Entity<TabStrip>) {
    let (visual, strip, _) = open_on_disk(cx, rtl);
    (visual, strip)
}

/// The same, with the fake disk, to see what was done to it.
fn open_on_disk(cx: &mut TestAppContext, rtl: bool) -> (VisualTestContext, Entity<TabStrip>, FakeDisk) {
    cx.update(|cx| init(cx, &[]));
    let disk = disk();
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    testing::set_rtl(rtl);
    let (visual, strip) = testing::open_window(cx, |window, cx| cx.new(|cx| TabStrip::new(window, cx)));
    (visual, strip, disk)
}

fn ex(cx: &mut VisualTestContext) -> Entity<Explorer> {
    cx.update(|_, cx| explorer::explorer(cx))
}

/// Runs `f` on the explorer and lets what it started finish.
fn act(cx: &mut VisualTestContext, f: impl FnOnce(&mut Explorer, &mut Context<Explorer>)) {
    let explorer = ex(cx);
    explorer.update(cx, f);
    cx.run_until_parked();
}

/// The names of pane `pane`'s tabs, in order.
fn names(cx: &mut VisualTestContext, pane: usize) -> Vec<String> {
    let explorer = ex(cx);
    cx.update(|_, cx| {
        let e = explorer.read(cx);
        e.panes()[pane].tabs.iter().map(|&id| name_of(e, e.tab(id))).collect()
    })
}

/// The ids of pane `pane`'s tabs, in order.
fn order(cx: &mut VisualTestContext, pane: usize) -> Vec<u32> {
    let explorer = ex(cx);
    cx.update(|_, cx| explorer.read(cx).panes()[pane].tabs.iter().map(|id| id.0).collect())
}

fn active(cx: &mut VisualTestContext) -> TabId {
    let explorer = ex(cx);
    cx.update(|_, cx| explorer.read(cx).active_tab_id())
}

/// Role, selected state and bounds of the element with this label, from a fresh frame.
fn snapshot(cx: &mut VisualTestContext, label: &str) -> Option<(Option<Role>, Option<bool>, Bounds<Pixels>)> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .try_find_by_label(label)
            .map(|e| (e.role(), e.selected(), e.bounds()))
    })
}

fn click(cx: &mut VisualTestContext, id: &'static str) {
    testing::click(cx, id);
}

fn middle_click(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click_with_options(id, ClickOptions::new().with_button(MouseButton::Middle), cx);
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn draws_the_tabs_named_with_roles_and_marks_the_shown_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    assert_eq!(names(&mut cx, 0), ["This PC", "a", "b"]);
    let (role, selected, _) = snapshot(&mut cx, "b").unwrap();
    assert_eq!((role, selected), (Some(Role::Tab), Some(true)));
    assert_eq!(snapshot(&mut cx, "a").unwrap().1, Some(false));
    assert_eq!(snapshot(&mut cx, "This PC").unwrap().1, Some(false));
    assert_eq!(snapshot(&mut cx, "Tabs").unwrap().0, Some(Role::TabList));
    assert_eq!(snapshot(&mut cx, "New tab").unwrap().0, Some(Role::Button));
    // Every tab has a close button with a name; the pane menu button is for dual-pane view only.
    assert_eq!(snapshot(&mut cx, "Close a").unwrap().0, Some(Role::Button));
    assert!(snapshot(&mut cx, "Pane menu").is_none());
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_tab_on_a_folder_with_a_label_has_its_color_and_follows_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let red = Marks {
        label: Some("Red".into()),
        ..Marks::default()
    };
    let backend = cx.update(|cx| {
        let backend = init(cx, &[("C:\\a", red)]);
        explorer::init_with(cx, disk().source());
        backend
    });
    testing::set_rtl(false);
    let (mut cx, _strip) = testing::open_window(cx, |window, cx| cx.new(|cx| TabStrip::new(window, cx)));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    let is_red = |cx: &mut VisualTestContext| testing::has_id(cx, labeled_in(theme::label_tone(0x00ef_4444)));
    testing::settle(&mut cx, "a red folder", is_red);
    // Also while another tab is in front.
    act(&mut cx, |e, cx| e.select_tab(1, cx));
    testing::settle(&mut cx, "a red folder behind", is_red);
    cx.update(|_, cx| backend.change("c:\\a", Marks::default(), cx));
    testing::settle(&mut cx, "an ordinary folder", |cx| !is_red(cx));
}

/// Issue #140.
#[gpui_kit::test]
fn a_tab_on_a_folder_has_the_icon_that_was_given_in_windows_before_the_color_of_its_label(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let red = testing::marks(Some("Red"), &[], None);
    cx.update(|cx| init(cx, &[("C:\\a", red)]));
    let disk = disk();
    testing::give_icon(&disk, "C:\\a");
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    testing::set_rtl(false);
    let (mut cx, _strip) = testing::open_window(cx, |window, cx| cx.new(|cx| TabStrip::new(window, cx)));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    testing::settle(&mut cx, "its icon", testing::has_given_icon);
    // Also while another tab is in front.
    act(&mut cx, |e, cx| e.select_tab(1, cx));
    testing::settle(&mut cx, "its icon behind", testing::has_given_icon);
    disk.give_icon("C:\\a", None);
    act(&mut cx, Explorer::look_again);
    let is_red = |cx: &mut VisualTestContext| testing::has_id(cx, labeled_in(theme::label_tone(0x00ef_4444)));
    testing::settle(&mut cx, "a red folder", is_red);
    assert!(!testing::has_given_icon(&mut cx));
}

/// Bug: a tab that showed an archive, and the head over its files, had a folder's picture.
#[gpui_kit::test]
fn a_tab_on_an_archive_has_an_archives_picture_and_one_on_a_folder_in_it_a_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    let explorer = ex(&mut cx);
    let glyph = |cx: &mut VisualTestContext, path: &str| {
        let place = Location::parse(path);
        explorer.read_with(cx, |e, _| glyph_at(e, &place))
    };
    assert_eq!(glyph(&mut cx, "C:\\a\\Pack.ZIP"), Glyph::Archive);
    assert_eq!(glyph(&mut cx, "C:\\a\\pack.zip\\"), Glyph::Archive);
    assert_eq!(glyph(&mut cx, "C:\\a\\pack.zip\\docs"), Glyph::Folder);
    assert_eq!(glyph(&mut cx, "C:\\a"), Glyph::Folder);
}

#[gpui_kit::test]
fn a_tab_on_a_phone_has_a_phones_picture_and_one_on_a_folder_in_it_a_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    let glyph = |cx: &mut VisualTestContext, path: &str| {
        let place = Location::parse(path);
        ex(cx).read_with(cx, |e, _| glyph_at(e, &place))
    };
    let phone = glyph(&mut cx, r"shell:Devices\Pixel 8");
    let kind = DriveKind::Device;
    assert!(
        matches!(phone, Glyph::Drive { kind: shown, letter: None, .. } if shown == kind),
        "{phone:?}"
    );
    assert_eq!(glyph(&mut cx, r"shell:Devices\Pixel 8\Storage\DCIM"), Glyph::Folder);
}

/// The listing says what is an archive. By its name alone the folder "old.zip" was one, and an archive in another wasn't.
#[gpui_kit::test]
fn a_tab_has_the_picture_of_what_it_turned_out_to_show(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _, disk) = open_on_disk(cx, false);
    let inner = "C:\\a\\pack.zip\\inner.zip";
    disk.folder("C:\\a\\old.zip", vec![]);
    disk.archive_folder(inner, "C:\\a\\pack.zip", vec![]);
    disk.archive_folder("C:\\a\\data.bin", "C:\\a\\data.bin", vec![]);
    for (path, shows) in [
        ("C:\\a\\old.zip", Glyph::Folder),
        (inner, Glyph::Archive),
        ("C:\\a\\data.bin", Glyph::Archive),
    ] {
        let place = Location::parse(path);
        act(&mut cx, |e, cx| e.navigate(place, NavOptions::default(), cx));
        let glyph = ex(&mut cx).read_with(&cx, |e, _| glyph_of(e, e.active_tab()));
        assert_eq!(glyph, shows, "{path}");
    }
}

#[gpui_kit::test]
fn clicking_shows_a_tab_the_x_and_a_middle_click_close_it_and_plus_adds_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    click(&mut cx, "tab-1");
    assert_eq!(active(&mut cx), TabId(1));
    click(&mut cx, "tab-2");
    assert_eq!(active(&mut cx), TabId(2));

    // The × closes the tab, and the one beside it takes its place.
    click(&mut cx, "tab-close-2");
    assert_eq!(names(&mut cx, 0), ["This PC", "b"]);
    assert_eq!(active(&mut cx), TabId(3));

    // A middle-click closes too.
    middle_click(&mut cx, "tab-1");
    assert_eq!(names(&mut cx, 0), ["b"]);

    // The last tab has no ×, and a middle-click leaves it.
    assert!(snapshot(&mut cx, "Close b").is_none());
    middle_click(&mut cx, "tab-3");
    assert_eq!(names(&mut cx, 0), ["b"]);

    // + opens a new tab on the open folder.
    click(&mut cx, "new-tab-0");
    assert_eq!(names(&mut cx, 0), ["b", "b"]);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_tab_menus_items(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.right_click("tab-2", cx);
    });
    cx.run_until_parked();
    for item in [
        "Duplicate tab",
        "Open side by side",
        "Close tab",
        "Close other tabs",
        "Reopen closed tab",
    ] {
        assert!(snapshot(&mut cx, item).is_some(), "{item} is in the menu");
    }
    // Moving to the other pane is for two panes.
    assert!(snapshot(&mut cx, "Move to the other pane").is_none());
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn dragging_a_tab_reorders_the_strip(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    // The last tab, dropped on the first one's upper half, goes first.
    let first = bounds(&mut cx, "tab-1");
    let last = bounds(&mut cx, "tab-3");
    let from = last.center();
    let to = point(first.center().x, first.origin.y + px(4.));
    cx.update(|window, cx| window.drag(from, to, cx));
    cx.run_until_parked();
    assert_eq!(order(&mut cx, 0), [3, 1, 2]);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_panes_only_tab_has_no_place_marked_among_the_other_panes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, strip) = open(cx, false);
    act(&mut cx, Explorer::toggle_dual);
    let marked = |cx: &mut VisualTestContext| {
        let from = bounds(cx, "tab-1").center();
        let to = bounds(cx, "tablist-1").center();
        cx.update(|window, cx| {
            window.pointer_down(from, MouseButton::Left, cx);
            for at in [from + point(px(12.), px(0.)), to] {
                window.pointer_move(at, Some(MouseButton::Left), cx);
            }
        });
        let slot = strip.read_with(cx, |strip, _| strip.slot);
        cx.update(|window, cx| window.pointer_up(to, MouseButton::Left, cx));
        cx.run_until_parked();
        slot.map(|slot| slot.list)
    };
    assert_eq!(marked(&mut cx), None);
    assert_eq!((order(&mut cx, 0).len(), order(&mut cx, 1).len()), (1, 1));
    act(&mut cx, |e, cx| {
        e.focus_list(0, cx);
        e.new_tab(None, cx);
    });
    assert_eq!(marked(&mut cx), Some(1));
    assert_eq!((order(&mut cx, 0).len(), order(&mut cx, 1).len()), (1, 2));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn dual_pane_view_has_a_strip_for_each_pane_and_a_pane_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, Explorer::toggle_dual);
    assert_eq!(snapshot(&mut cx, "Left pane tabs").unwrap().0, Some(Role::TabList));
    assert_eq!(snapshot(&mut cx, "Right pane tabs").unwrap().0, Some(Role::TabList));
    assert!(snapshot(&mut cx, "Tabs").is_none());

    // A tab dragged into the other pane's strip moves there.
    let from = bounds(&mut cx, "tab-2").center();
    let to = bounds(&mut cx, "tablist-1").center();
    cx.update(|window, cx| window.drag(from, to, cx));
    cx.run_until_parked();
    assert_eq!(names(&mut cx, 0).len() + names(&mut cx, 1).len(), 3);
    assert_ne!(names(&mut cx, 0).len(), 2, "a tab left the left pane");

    // The pane button opens the pane's menu.
    click(&mut cx, "pane-menu-0");
    for item in ["Swap panes", "Close this pane"] {
        assert!(snapshot(&mut cx, item).is_some(), "{item} is in the pane menu");
    }
    // What can't apply is left out, not greyed: the panes are even already, and this one shows This PC.
    for item in ["Even out the panes", "Show this folder in the other pane"] {
        assert!(snapshot(&mut cx, item).is_none(), "{item} has nothing to do here");
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_keyboard_moves_between_tabs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, strip) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    cx.update(TestWindowExt::render_frame);
    let handle = strip.read_with(&cx, |s, _| s.focus[&TabId(3)].clone());
    cx.update(|window, cx| window.focus(&handle, cx));
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.press("left", cx);
    });
    cx.run_until_parked();
    assert_eq!(active(&mut cx), TabId(2));
    cx.update(|window, cx| window.press("home", cx));
    cx.run_until_parked();
    assert_eq!(active(&mut cx), TabId(1));
    // The list runs downward: Down and Up are the next and the one before.
    cx.update(|window, cx| window.press("down", cx));
    cx.run_until_parked();
    assert_eq!(active(&mut cx), TabId(2));
    cx.update(|window, cx| window.press("down", cx));
    cx.run_until_parked();
    assert_eq!(active(&mut cx), TabId(3));
    cx.update(|window, cx| window.press("up", cx));
    cx.run_until_parked();
    assert_eq!(active(&mut cx), TabId(2));
    testing::set_rtl(false);
}

/// The rows of a menu with the keys they show, those without one left out.
fn with_keys(nodes: &[Node]) -> Vec<(String, String)> {
    let rows = nodes.iter().filter_map(|node| match node {
        Node::Item(row) => Some((row.label.to_string(), row.hint.as_ref()?.to_string())),
        _ => None,
    });
    rows.collect()
}

#[gpui_kit::test]
fn a_menu_shows_the_keys_of_what_they_do_there_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| {
        e.navigate(Location::parse("C:\\a"), NavOptions::default(), cx);
    });
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    let keys = |cx: &mut VisualTestContext, rows: fn(&Explorer) -> Vec<Node>| {
        let explorer = ex(cx);
        with_keys(&cx.read(|cx| rows(explorer.read(cx))))
    };
    let key_of = |rows: &[(String, String)], label: &str| {
        let row = rows.iter().find(|(name, _)| name == label);
        row.map(|(_, key)| key.clone())
    };
    // The key is for the folder in front, so the menu of another tab doesn't show it.
    let shown = Some("Ctrl+Shift+O".to_owned());
    let front = keys(&mut cx, |e| tab_menu(e, TabId(2)));
    assert_eq!(key_of(&front, "Open side by side"), shown);
    let behind = keys(&mut cx, |e| tab_menu(e, TabId(1)));
    assert_eq!(key_of(&behind, "Open side by side"), None);

    // And for the pane the keyboard is in.
    act(&mut cx, Explorer::toggle_dual);
    let in_use = keys(&mut cx, |e| pane_menu(e, 1));
    assert_eq!(key_of(&in_use, "Show this folder in the other pane"), shown);
    assert_eq!(key_of(&in_use, "Swap panes").as_deref(), Some("Ctrl+Shift+U"));
    let other = keys(&mut cx, |e| pane_menu(e, 0));
    assert_eq!(key_of(&other, "Show this folder in the other pane"), None);
    assert_eq!(key_of(&other, "Swap panes").as_deref(), Some("Ctrl+Shift+U"));
    testing::set_rtl(false);
}

/// "Open the other pane's folder here" is about the pane whose menu it is in, with more panes than two as well.
#[gpui_kit::test]
fn the_other_panes_folder_opens_in_the_pane_whose_menu_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, strip) = open(cx, false);
    act(&mut cx, |e, cx| {
        e.navigate(Location::parse("C:\\a"), NavOptions::default(), cx);
    });
    act(&mut cx, |e, cx| {
        e.tile_folder(Location::parse("C:\\b"), &Spot::Edge(Side::End), cx);
    });
    act(&mut cx, Explorer::toggle_dual);
    let panes = cx.update(|_, cx| explorer::explorer(cx).read(cx).mosaic().panes());
    let [first, second, last] = panes[..] else {
        panic!("three panes: {panes:?}")
    };
    // The keyboard was in the last one, then in the second, and is in the first.
    act(&mut cx, |e, cx| {
        for pane in [last, second, first] {
            e.focus_pane(pane, cx);
        }
        e.navigate(Location::parse("C:\\تقارير"), NavOptions::default(), cx);
    });
    cx.update(|_, cx| strip.update(cx, |strip, cx| strip.chose(TabAction::OtherHere(last), cx)));
    cx.run_until_parked();
    let shown = cx.update(|_, cx| {
        let e = explorer::explorer(cx).read(cx);
        [first, second, last].map(|pane| e.pane_tab(pane).map(|tab| tab.location.text().into_owned()))
    });
    let shown = shown.map(Option::unwrap_or_default);
    assert_eq!((shown[0].as_str(), shown[2].as_str()), ("C:\\تقارير", "C:\\تقارير"));
    assert_ne!(shown[1], "C:\\تقارير");
    testing::set_rtl(false);
}

/// Opens tabs on `a` and `b` after the first, and gives the keyboard to the one with `id`.
fn keyboard_on_tab(cx: &mut VisualTestContext, strip: &Entity<TabStrip>, id: TabId) -> FocusHandle {
    act(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    cx.update(TestWindowExt::render_frame);
    let tab = strip.read_with(cx, |s, _| s.focus[&id].clone());
    cx.update(|window, cx| window.focus(&tab, cx));
    tab
}

#[gpui_kit::test]
fn the_menu_key_on_a_tab_opens_its_menu_and_escape_goes_back_to_the_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, strip) = open(cx, false);
    let tab = keyboard_on_tab(&mut cx, &strip, TabId(2));
    for key in ["menu", "shift-f10"] {
        testing::press(&mut cx, key);
        assert!(testing::has(&mut cx, "Close other tabs"), "{key}");
        testing::press(&mut cx, "escape");
        assert!(!testing::has(&mut cx, "Close other tabs"), "{key}");
        assert!(cx.update(|window, _| tab.is_focused(window)), "{key}");
    }
    testing::set_rtl(false);
}

/// Enter and Space on a tab show it, and on its × they close it.
#[gpui_kit::test]
fn a_tabs_close_button_works_from_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, strip) = open(cx, false);
    let tab = keyboard_on_tab(&mut cx, &strip, TabId(2));
    testing::press(&mut cx, "enter");
    assert_eq!(active(&mut cx), TabId(2));
    assert!(cx.update(|window, _| tab.is_focused(window)));
    testing::press(&mut cx, "tab");
    testing::press(&mut cx, "enter");
    assert_eq!(names(&mut cx, 0), ["This PC", "b"]);
    let tab = strip.read_with(&cx, |s, _| s.focus[&TabId(3)].clone());
    cx.update(|window, cx| window.focus(&tab, cx));
    testing::press(&mut cx, "tab");
    testing::press(&mut cx, "space");
    assert_eq!(names(&mut cx, 0), ["This PC"]);
    testing::set_rtl(false);
}

/// How far the name of tab `id` is from the end of its tab, and how far its × reaches from there.
fn at_the_end(cx: &mut VisualTestContext, id: u32) -> (Pixels, Pixels) {
    testing::frame_after(cx, Duration::ZERO);
    let mut bounds = |part: &str| {
        let id = SharedString::from(format!("tab-{part}{id}"));
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.find(id).bounds()
        })
    };
    let (tab, name, close) = (bounds(""), bounds("name-"), bounds("close-"));
    if i18n::is_rtl() {
        (name.left() - tab.left(), close.right() - tab.left())
    } else {
        (tab.right() - name.right(), tab.right() - close.left())
    }
}

/// Tabs that are set as print is say the number of their place before their name, whichever way one reads, and tabs of
/// any other shape say none.
#[gpui_kit::test]
fn tabs_that_are_set_as_print_is_have_the_number_of_their_place_before_their_name(cx: &mut TestAppContext) {
    use glint_model::style::TabShape;

    let _guard = testing::lock();
    for rtl in [false, true] {
        let (mut cx, _) = open(cx, rtl);
        act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
        let part = |part: &str, id: u32| SharedString::from(format!("tab-{part}-{id}"));
        for &shape in TabShape::ALL {
            testing::restyle(&mut cx, |style| style.tab_shape = shape);
            for id in [1, 2] {
                let numbered = testing::has_id(&mut cx, part("number", id));
                assert_eq!(numbered, shape == TabShape::Editorial, "{shape:?}, tab {id}, rtl {rtl}");
            }
        }
        testing::restyle(&mut cx, |style| style.tab_shape = TabShape::Editorial);
        for id in [1, 2] {
            let number = testing::by_id(&mut cx, part("number", id)).bounds();
            let name = testing::by_id(&mut cx, part("name", id)).bounds();
            let before = if rtl {
                number.left() >= name.right() - px(0.5)
            } else {
                number.right() <= name.left() + px(0.5)
            };
            assert!(before, "tab {id}, rtl {rtl}: {number:?} before {name:?}");
            assert!(number.size.width > px(4.), "{number:?}");
        }
        testing::restyle(&mut cx, |style| style.tab_shape = TabShape::default());
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_x_of_a_tab_and_the_new_tab_button_come_with_the_keyboard_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    for button in ["tab-close-1", "tab-close-2", "new-tab-0"] {
        testing::assert_comes_with_tab(&mut cx, button, |cx| testing::by_id(cx, button));
    }
}

#[gpui_kit::test]
fn a_name_has_the_room_of_its_x_until_that_is_in_sight(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let (mut cx, strip) = open(cx, rtl);
        act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
        act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
        let whole = |cx: &mut VisualTestContext, id: u32| {
            let (name, close) = at_the_end(cx, id);
            assert!(name < close - px(1.) || name > close, "{name} beside {close}");
            name < close
        };
        hover(&mut cx, "new-tab-0");
        assert!(whole(&mut cx, 1) && whole(&mut cx, 2));
        assert!(!whole(&mut cx, 3), "the tab shown has its × at any time");
        // The pointer comes to a tab, and goes on to the next.
        hover(&mut cx, "tab-2");
        assert!(!whole(&mut cx, 2) && whole(&mut cx, 1));
        hover(&mut cx, "tab-1");
        assert!(!whole(&mut cx, 1) && whole(&mut cx, 2));
        hover(&mut cx, "new-tab-0");
        assert!(whole(&mut cx, 1) && whole(&mut cx, 2));
        // And the keyboard to its ×.
        let close = strip.read_with(&cx, |strip, _| strip.close_focus[&TabId(2)].clone());
        cx.update(|window, cx| window.focus(&close, cx));
        assert!(!whole(&mut cx, 2) && whole(&mut cx, 1));
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_tab_that_comes_under_a_still_pointer_has_its_x_beside_its_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut cx = open_scrolled(cx);
    // The list goes back by two tabs under the pointer.
    wheel(&mut cx, "tab-5", 3.);
    let at = cx.update(|window, _| window.mouse_position());
    let under = (1..10_u32).find(|id| {
        let id = SharedString::from(format!("tab-{id}"));
        cx.update(|window, _| window.find(id).bounds().contains(&at))
    });
    let under = under.expect("a tab is under the pointer");
    assert_ne!(under, 5);
    let ends = |cx: &mut VisualTestContext, id: u32| {
        let (name, close) = at_the_end(cx, id);
        name > close
    };
    // One frame for what is under the pointer, and one for the name.
    testing::frames(&mut cx);
    assert!(ends(&mut cx, under));
    assert!(
        !ends(&mut cx, 5),
        "the tab that the pointer was on has all its room again"
    );
}

/// A finger points at nothing before it is down.
#[gpui_kit::test]
fn a_finger_where_no_x_is_in_sight_yet_presses_the_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, strip) = open(cx, false);
    for folder in ["C:\\a", "C:\\b", "C:\\a", "C:\\b"] {
        act(&mut cx, |e, cx| e.new_tab(Some(Location::parse(folder)), cx));
    }
    let close = bounds(&mut cx, "tab-close-2").center();
    strip.update(&mut cx, |strip, _| strip.by_hand = || true);
    testing::press_at(&mut cx, close, 1);
    assert_eq!(active(&mut cx), TabId(2));
    assert_eq!(names(&mut cx, 0), ["This PC", "a", "b", "a", "b"]);
    // Now the × is there.
    cx.update(TestWindowExt::render_frame);
    testing::press_at(&mut cx, close, 1);
    assert_eq!(names(&mut cx, 0), ["This PC", "b", "a", "b"]);
    // A screen reader's press comes without the pointer too, and is one on the ×.
    strip.update(&mut cx, |strip, _| strip.by_hand = || false);
    let close = bounds(&mut cx, "tab-close-4").center();
    testing::press_at(&mut cx, close, 1);
    assert_eq!(names(&mut cx, 0), ["This PC", "b", "b"]);
}

/// A strip with ten tabs, two more than its list shows: This PC, three on a, six on b. The last one is the tab shown,
/// so the list is at its end and the first two are out of sight over its top edge.
fn open_scrolled(cx: &mut TestAppContext) -> VisualTestContext {
    let (mut cx, _) = open(cx, false);
    for folder in ["C:\\a"; 3].into_iter().chain(["C:\\b"; 6]) {
        act(&mut cx, |e, cx| e.new_tab(Some(Location::parse(folder)), cx));
    }
    cx
}

/// Turns the wheel by `lines` with the pointer on the tab `id`: three are a notch, and up is positive.
fn wheel(cx: &mut VisualTestContext, id: &'static str, lines: f32) {
    cx.update(|window, cx| window.scroll(id, ScrollDelta::Lines(point(0., lines)), cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_wheel_over_a_tab_scrolls_a_list_with_more_tabs_than_it_shows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut cx = open_scrolled(cx);
    let list = bounds(&mut cx, "tablist-0");
    assert!(
        bounds(&mut cx, "tab-1").bottom() < list.top(),
        "the first tab is out of sight"
    );
    wheel(&mut cx, "tab-5", 3.);
    assert_eq!(bounds(&mut cx, "tab-1").top(), list.top(), "a notch up brings it back");
    wheel(&mut cx, "tab-5", -3.);
    assert_eq!(
        bounds(&mut cx, "tab-10").bottom(),
        list.bottom(),
        "and a notch down the last one"
    );
}

#[gpui_kit::test]
fn the_tab_in_use_is_in_sight_when_the_window_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    cx.update(|cx| {
        init(cx, &[]);
        explorer::init_with(cx, disk().source());
        explorer::explorer(cx).update(cx, |e, cx| {
            for _ in 0..12 {
                e.new_tab(Some(Location::parse("C:\\b")), cx);
            }
        });
    });
    let (mut cx, _strip) = testing::open_window(cx, |window, cx| cx.new(|cx| TabStrip::new(window, cx)));
    let list = bounds(&mut cx, "tablist-0");
    assert!(bounds(&mut cx, "tab-1").bottom() < list.top());
    assert_eq!(bounds(&mut cx, "tab-13").bottom(), list.bottom());
}

#[gpui_kit::test]
fn a_list_that_scrolls_keeps_its_tabs_beside_the_scrollbar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut cx = open_scrolled(cx);
    // Half of the scrollbar is in the room at the sidebar's side.
    let lane = cx.update(|_, cx| draw::beside_scrollbar(cx));
    assert_eq!(lane, base::Scrollbar::width() / 2.);
    let (list, tab) = (bounds(&mut cx, "tablist-0"), bounds(&mut cx, "tab-10"));
    assert_eq!((tab.left(), tab.right()), (list.left(), list.right() - lane));
    // It is at the left in Arabic.
    testing::mirror(&mut cx, true);
    let (list, tab) = (bounds(&mut cx, "tablist-0"), bounds(&mut cx, "tab-10"));
    assert_eq!((tab.left(), tab.right()), (list.left() + lane, list.right()));
    testing::mirror(&mut cx, false);
    // With two fewer there is no scrollbar, and the tabs have the whole width again.
    act(&mut cx, |e, cx| e.close_tab(Some(TabId(9)), cx));
    act(&mut cx, |e, cx| e.close_tab(Some(TabId(8)), cx));
    let (list, tab) = (bounds(&mut cx, "tablist-0"), bounds(&mut cx, "tab-10"));
    assert_eq!((tab.left(), tab.right()), (list.left(), list.right()));
}

#[gpui_kit::test]
fn a_tab_dragged_in_a_scrolled_list_lands_where_the_pointer_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut cx = open_scrolled(cx);
    let from = bounds(&mut cx, "tab-10").center();
    let sixth = bounds(&mut cx, "tab-6");
    let to = point(sixth.center().x, sixth.top() + px(4.));
    cx.update(|window, cx| window.drag(from, to, cx));
    cx.run_until_parked();
    assert_eq!(order(&mut cx, 0), [1, 2, 3, 4, 5, 10, 6, 7, 8, 9]);
}

#[gpui_kit::test]
fn arabic_lists_the_tabs_downward_too_and_names_an_arabic_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, true);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\تقارير")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    // The first tab is at the top, the next under it, as in English.
    let first = bounds(&mut cx, "tab-1");
    let second = bounds(&mut cx, "tab-2");
    let third = bounds(&mut cx, "tab-3");
    assert!(first.origin.y < second.origin.y && second.origin.y < third.origin.y);
    assert_eq!(first.origin.x, second.origin.x);
    // The Arabic name is the tab's accessible name, unmarked.
    let (role, selected, _) = snapshot(&mut cx, "تقارير").unwrap();
    assert_eq!((role, selected), (Some(Role::Tab), Some(false)));
    assert_eq!(snapshot(&mut cx, "Close تقارير").unwrap().0, Some(Role::Button));
    // Dropping on the upper half of the first tab puts a tab before it.
    let from = third.center();
    let to = point(first.center().x, first.origin.y + px(4.));
    cx.update(|window, cx| window.drag(from, to, cx));
    cx.run_until_parked();
    assert_eq!(order(&mut cx, 0), [3, 1, 2]);
    testing::set_rtl(false);
}

#[test]
fn the_gap_a_tab_would_take_is_before_the_first_tab_whose_middle_is_below_the_pointer() {
    let tab = |y: f32| Bounds {
        origin: point(px(8.), px(y)),
        size: size(px(200.), px(30.)),
    };
    let tabs = [tab(0.), tab(30.), tab(60.)];
    assert_eq!(slot_at(px(4.), &tabs), 0);
    assert_eq!(slot_at(px(20.), &tabs), 1, "past the first tab's middle");
    assert_eq!(slot_at(px(50.), &tabs), 2);
    assert_eq!(slot_at(px(80.), &tabs), 3, "below the last one's middle: at the end");
    assert_eq!(slot_at(px(10.), &[]), 0);
}

#[test]
fn a_dragged_tab_marks_the_tab_at_its_slot_and_the_last_one_past_the_end() {
    let slot = |list, index| Some(Slot { list, index });
    assert!(drop_marker(slot(0, 1), 0, 1, 3) == Some(Edge::Start));
    assert!(drop_marker(slot(0, 1), 0, 0, 3).is_none());
    assert!(drop_marker(slot(0, 3), 0, 2, 3) == Some(Edge::End));
    assert!(drop_marker(slot(0, 3), 0, 1, 3).is_none());
    assert!(drop_marker(slot(1, 1), 0, 1, 3).is_none(), "a slot of the other pane");
    assert!(drop_marker(None, 0, 1, 3).is_none());
}

use crate::drops;
use crate::explorer::FileOp;
use crate::platform::dragdrop::{DropAnswers, DropEffect, DropEvent};
use std::time::Duration;

/// The middle of the element with this id, from a fresh frame.
fn middle(cx: &mut VisualTestContext, id: &'static str) -> (f32, f32) {
    let b = bounds(cx, id);
    (
        f32::from(b.origin.x + b.size.width / 2.),
        f32::from(b.origin.y + b.size.height / 2.),
    )
}

fn drag_event(cx: &mut VisualTestContext, answers: &DropAnswers, event: DropEvent) {
    cx.update(|window, cx| drops::dispatch(event, answers, window, cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn files_held_over_a_hidden_tab_open_it_after_a_moment_and_a_drop_goes_into_its_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _, disk) = open_on_disk(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    assert_eq!(active(&mut cx), TabId(3));
    let answers = DropAnswers::default();
    let files = vec![PathBuf::from("C:\\a\\one.txt")];
    let (x, y) = middle(&mut cx, "tab-2");
    drag_event(
        &mut cx,
        &answers,
        DropEvent::Enter {
            paths: files.clone(),
            x,
            y,
        },
    );
    drag_event(&mut cx, &answers, DropEvent::Over { x, y });
    match answers.get() {
        Answer::Accept(under) => assert_eq!(under.name, "a"),
        other => panic!("the tab under the pointer should take the drop, got {other:?}"),
    }
    assert_eq!(active(&mut cx), TabId(3), "not yet");
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.run_until_parked();
    assert_eq!(active(&mut cx), TabId(2), "the tab opened under the held files");

    // Dropped on the tab for B (now hidden): the files are copied into its folder.
    let (x, y) = middle(&mut cx, "tab-3");
    drag_event(&mut cx, &answers, DropEvent::Over { x, y });
    drag_event(
        &mut cx,
        &answers,
        DropEvent::Drop {
            paths: files.clone(),
            x,
            y,
            drag: testing::drag_for(DropEffect::Copy),
        },
    );
    assert!(
        disk.ops().iter().any(|op| matches!(op, FileOp::Copy { sources, dest }
            if sources == &files && dest == "C:\\b")),
        "the files were copied into B, got {:?}",
        disk.ops()
    );
}

#[gpui_kit::test]
fn files_dropped_on_the_tab_of_a_zip_are_added_to_the_folder_that_it_shows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _, disk) = open_on_disk(cx, false);
    let zip = r"C:\b\pack.zip";
    disk.archive_folder(r"C:\b\pack.zip\2024", zip, vec![]);
    disk.archive_folder(r"C:\b\old.rar", r"C:\b\old.rar", vec![]);
    for place in [r"C:\b\pack.zip\2024", r"C:\b\old.rar", r"C:\a"] {
        act(&mut cx, |e, cx| e.new_tab(Some(Location::parse(place)), cx));
    }
    let answers = DropAnswers::default();
    let paths = vec![PathBuf::from(r"C:\a\one.txt")];
    for (tab, takes) in [("tab-3", false), ("tab-2", true)] {
        let (x, y) = middle(&mut cx, tab);
        let enter = DropEvent::Enter {
            paths: paths.clone(),
            x,
            y,
        };
        drag_event(&mut cx, &answers, enter);
        drag_event(&mut cx, &answers, DropEvent::Over { x, y });
        let accepts = matches!(answers.get(), Answer::Accept(under) if under.copy == "Add to %1");
        assert_eq!(accepts, takes, "{tab}");
        let drag = testing::drag_for(DropEffect::Copy);
        let paths = paths.clone();
        drag_event(&mut cx, &answers, DropEvent::Drop { paths, x, y, drag });
    }
    let added = disk.additions();
    let added: Vec<_> = added
        .iter()
        .map(|(add, _)| (&add.archive, add.folder.as_str()))
        .collect();
    assert_eq!(added, [(&PathBuf::from(zip), "2024")]);
}

#[gpui_kit::test]
fn files_dropped_on_a_tab_with_an_arabic_folder_move_there_with_the_move_effect_in_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _, disk) = open_on_disk(cx, true);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\تقارير")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    let answers = DropAnswers::default();
    let files = vec![PathBuf::from("C:\\a\\one.txt")];
    let (x, y) = middle(&mut cx, "tab-2");
    drag_event(
        &mut cx,
        &answers,
        DropEvent::Enter {
            paths: files.clone(),
            x,
            y,
        },
    );
    drag_event(&mut cx, &answers, DropEvent::Over { x, y });
    assert!(matches!(answers.get(), Answer::Accept(under) if under.name == "تقارير"));
    drag_event(
        &mut cx,
        &answers,
        DropEvent::Drop {
            paths: files,
            x,
            y,
            drag: testing::drag_for(DropEffect::Move),
        },
    );
    assert!(
        disk.ops()
            .iter()
            .any(|op| matches!(op, FileOp::Move { dest, .. } if dest == "C:\\تقارير")),
        "moved into the Arabic folder, got {:?}",
        disk.ops()
    );
}

#[gpui_kit::test]
fn the_first_tab_of_this_pc_refuses_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    let answers = DropAnswers::default();
    let (x, y) = middle(&mut cx, "tab-1");
    drag_event(
        &mut cx,
        &answers,
        DropEvent::Enter {
            paths: vec!["C:\\a\\one.txt".into()],
            x,
            y,
        },
    );
    drag_event(&mut cx, &answers, DropEvent::Over { x, y });
    assert_eq!(answers.get(), Answer::Refuse);
}

#[gpui_kit::test]
fn files_held_where_a_tab_is_scrolled_out_of_sight_leave_it_shut(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut cx = open_scrolled(cx);
    let answers = DropAnswers::default();
    // Over the list's top edge, on the header: the second tab is there, unseen.
    let (x, y) = middle(&mut cx, "tab-2");
    let paths = vec!["C:\\a\\one.txt".into()];
    drag_event(&mut cx, &answers, DropEvent::Enter { paths, x, y });
    drag_event(&mut cx, &answers, DropEvent::Over { x, y });
    assert_eq!(answers.get(), Answer::Refuse);
    rest(&mut cx, 500);
    assert_eq!(active(&mut cx), TabId(10), "the tab shown stays");
}

/// The strip beside the panes, 700 by 600 px, with what takes what is dragged over them, as the window has them.
struct OverFiles {
    strip: Entity<TabStrip>,
    hand: MosaicHand,
}

/// The heads of the panes, by their numbers.
const HEADS: [&str; 4] = ["head-0", "head-1", "head-2", "head-3"];

impl Render for OverFiles {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let laid_out = explorer::explorer(cx).read(cx).mosaic().clone();
        let mut panes = mosaic(&self.hand, &laid_out, |event, _, cx| {
            if let MosaicEvent::Rearranged(mosaic) = event {
                explorer::explorer(cx).update(cx, |e, cx| e.set_mosaic(mosaic, cx));
            }
        });
        for pane in laid_out.panes() {
            let head = div().id(HEADS[pane]).w_full().h(px(40.));
            panes = panes.pane(
                pane,
                div()
                    .size_full()
                    .child(self.hand.grip(pane, "Pane", head).test_support()),
            );
        }
        let files = div()
            .relative()
            .w(px(700.))
            .h(px(600.))
            .child(panes)
            .child(TileZone::new(&self.hand))
            .child(TileIsland::new(&self.hand));
        row_start()
            .size_full()
            .items_start()
            .child(TabStrip::takes_panes(&self.strip, div().id("rail").w(px(240.)).h_full()).child(self.strip.clone()))
            .child(files)
    }
}

/// The strip and the panes, with tabs on `folders` after the first one on This PC, which is in front.
fn over_files(cx: &mut TestAppContext, folders: &[&str]) -> VisualTestContext {
    cx.update(|cx| init(cx, &[]));
    let disk = disk();
    disk.folder(&into_text(std::env::temp_dir()), Vec::new());
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    let (mut cx, _) = testing::open_window(cx, |window, cx| {
        let strip = cx.new(|cx| TabStrip::new(window, cx));
        cx.new(|_| OverFiles {
            strip,
            hand: MosaicHand::default(),
        })
    });
    for folder in folders {
        act(&mut cx, |e, cx| e.new_tab(Some(Location::parse(folder)), cx));
    }
    act(&mut cx, |e, cx| e.select_tab(1, cx));
    cx
}

/// Every tab of the list as its row has it.
fn listed(cx: &mut VisualTestContext) -> Vec<String> {
    let explorer = ex(cx);
    cx.update(|_, cx| {
        let e = explorer.read(cx);
        let tabs = &e.panes()[e.lists()[0]].tabs;
        tabs.iter().map(|&id| tab_data(e, id, cx).name.to_string()).collect()
    })
}

/// The panes on screen in reading order, each by its folder's name.
fn tiled(cx: &mut VisualTestContext) -> Vec<String> {
    let explorer = ex(cx);
    cx.update(|_, cx| {
        let e = explorer.read(cx);
        let panes = e.mosaic().panes().into_iter();
        panes.map(|pane| name_of(e, e.pane_tab(pane))).collect()
    })
}

/// Drags what is at `from` to `to` and lets go of it there.
fn drag(cx: &mut VisualTestContext, from: (f32, f32), to: (f32, f32)) {
    let (from, to) = (point(px(from.0), px(from.1)), point(px(to.0), px(to.1)));
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.pointer_down(from, MouseButton::Left, cx);
    });
    cx.run_until_parked();
    for at in [from + point(px(12.), px(0.)), to, to] {
        cx.update(|window, cx| {
            window.pointer_move(at, Some(MouseButton::Left), cx);
            window.render_frame(cx);
        });
        cx.run_until_parked();
    }
    cx.update(|window, cx| window.pointer_up(to, MouseButton::Left, cx));
    cx.run_until_parked();
}

/// Bug: files dragged over the window had "Open side by side" over half the list too, though only a tab opens there.
#[gpui_kit::test]
fn the_zone_over_the_panes_shows_for_a_dragged_tab_and_not_for_dragged_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut cx = over_files(cx, &["C:\\a"]);
    let shown = |cx: &mut VisualTestContext| testing::has(cx, "Open side by side");
    let (x, y) = middle(&mut cx, "tab-2");
    let at = point(px(x), px(y));
    let files_come = |cx: &mut VisualTestContext| {
        let paths = vec!["C:\\b\\two.txt".into()];
        drag_event(cx, &DropAnswers::default(), DropEvent::Enter { paths, x, y });
        cx.run_until_parked();
        assert!(cx.update(|_, cx| cx.has_active_drag()));
    };
    files_come(&mut cx);
    assert!(!shown(&mut cx), "files open nothing beside the pane");
    drag_event(&mut cx, &DropAnswers::default(), DropEvent::Leave);

    cx.update(|window, cx| {
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_move(at + point(px(20.), px(0.)), Some(MouseButton::Left), cx);
    });
    assert!(shown(&mut cx), "a tab does");
    cx.update(|window, cx| window.pointer_up(at, MouseButton::Left, cx));
    cx.run_until_parked();
    assert!(!shown(&mut cx));
    // The tab dragged before says nothing about the files dragged now.
    files_come(&mut cx);
    assert!(!shown(&mut cx));
}

#[gpui_kit::test]
fn a_tab_is_tiled_where_it_is_let_go_of_over_the_panes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut cx = over_files(cx, &["C:\\a", "C:\\b"]);
    // The press shows the tab, and the drag brings back the one that was there: it is tiled with that.
    let from = middle(&mut cx, "tab-2");
    drag(&mut cx, from, (240. + 690., 300.));
    assert_eq!(tiled(&mut cx), ["This PC", "a"]);
    assert_eq!(listed(&mut cx), ["This PC and a", "b"]);
    let from = middle(&mut cx, "tab-3");
    drag(&mut cx, from, (240. + 500., 560.));
    assert_eq!(tiled(&mut cx), ["This PC", "a", "b"]);
    let below = ex(&mut cx).read_with(&cx, |e, _| {
        let panes = e.mosaic().panes();
        e.mosaic().along(panes[2])
    });
    assert_eq!(below, None, "under a, not along the window");
    // One list, one row: a group, whose × closes all of it.
    assert_eq!(listed(&mut cx), ["This PC, a and b"]);
    let id = active_group(&mut cx);
    assert!(!testing::has(&mut cx, "Close This PC, a and b"), "the last tab stays");
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\")), cx));
    act(&mut cx, |e, cx| e.close_tab(Some(id), cx));
    assert_eq!(listed(&mut cx).len(), 1);
}

/// The tab that stands for the group in front.
fn active_group(cx: &mut VisualTestContext) -> TabId {
    ex(cx).read_with(cx, |e, _| {
        let lead = e.lead_of(e.active_tab_id());
        assert!(e.set_of(lead).is_some());
        lead
    })
}

#[gpui_kit::test]
fn a_pane_carried_to_the_list_has_a_tab_of_its_own_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut cx = over_files(cx, &["C:\\a", "C:\\b"]);
    act(&mut cx, |e, cx| {
        e.tile_folder(Location::parse("C:\\تقارير"), &Spot::Edge(Side::End), cx);
    });
    assert_eq!(listed(&mut cx)[1..], ["a", "b"]);
    let end = ex(&mut cx).read_with(&cx, |e, _| e.active_pane());
    let from = middle(&mut cx, HEADS[end]);
    // Between the two other tabs.
    let (x, y) = middle(&mut cx, "tab-2");
    drag(&mut cx, from, (x, y + 10.));
    assert_eq!(listed(&mut cx), ["This PC", "a", "تقارير", "b"]);
    assert_eq!(tiled(&mut cx), ["This PC"]);
}

#[gpui_kit::test]
fn folders_dragged_over_the_panes_open_beside_them_on_the_island(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut cx = over_files(cx, &["C:\\b"]);
    // Whether something is a folder is asked of the real disk.
    let real = std::env::temp_dir();
    let answers = DropAnswers::default();
    let hold = |cx: &mut VisualTestContext, x: f32, y: f32| {
        drag_event(cx, &answers, DropEvent::Over { x, y });
        cx.run_until_parked();
    };
    let paths = vec![real.clone()];
    let enter = DropEvent::Enter {
        paths: paths.clone(),
        x: 600.,
        y: 500.,
    };
    drag_event(&mut cx, &answers, enter);
    testing::settle(&mut cx, "the island", |cx| testing::has_id(cx, "tile-island"));
    assert_eq!(answers.get(), Answer::Refuse, "the panes of this test take no files");
    let island = bounds(&mut cx, "tile-island");
    let (x, y) = (f32::from(island.center().x), f32::from(island.center().y));
    hold(&mut cx, x, y);
    assert!(
        matches!(answers.get(), Answer::Accept(under) if under.copy == "Open side by side" && under.name.is_empty())
    );
    // It has unfolded into the panes in small: at their start, the folder goes to the start.
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.run_until_parked();
    let open = bounds(&mut cx, "tile-island");
    assert!(open.size.height > island.size.height * 2., "{open:?} after {island:?}");
    let (x, y) = (f32::from(open.left()) + 20., f32::from(open.center().y));
    hold(&mut cx, x, y);
    let drag = testing::plain_drag();
    drag_event(&mut cx, &answers, DropEvent::Drop { paths, x, y, drag });
    cx.run_until_parked();
    let name = Location::from_path(&real).text().into_owned();
    let name = glint_model::paths::base_name(name.trim_end_matches('\\')).to_string();
    assert_eq!(tiled(&mut cx), [name, "This PC".into()]);
    assert!(!testing::has_id(&mut cx, "tile-island"));
}

#[gpui_kit::test]
fn the_new_tab_button_is_in_the_lists_header_over_the_tabs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    let first = bounds(&mut cx, "tab-1");
    let last = bounds(&mut cx, "tab-2");
    let plus = snapshot(&mut cx, "New tab").unwrap().2;
    assert!(
        plus.origin.y + plus.size.height <= first.origin.y,
        "the + is over the tabs, where it stays as they come and go"
    );
    assert!(plus.origin.x > first.center().x, "at the header's end edge");
    // The tabs are rows of the rail: as wide as each other, one under the other.
    assert_eq!(first.size.width, last.size.width);
    assert!(last.origin.y >= first.origin.y + first.size.height);
}

#[gpui_kit::test]
fn a_double_click_on_the_lists_heading_makes_a_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    // In a line with the +, over the start of the tabs.
    let line = snapshot(&mut cx, "New tab").unwrap().2.center().y;
    let heading = point(bounds(&mut cx, "tab-1").left() + px(20.), line);
    testing::second_click_at(&mut cx, heading);
    assert_eq!(names(&mut cx, 0), ["This PC"], "the heading had one click");
    for count in 1..=2 {
        testing::press_at(&mut cx, heading, count);
    }
    assert_eq!(names(&mut cx, 0).len(), 2);
}

use crate::platform::secondary::{self, Spawn};
use std::sync::{Arc, Mutex, PoisonError};

/// Windows started by the test's spawner (answering `answer`), in order.
fn record_windows(cx: &mut VisualTestContext, answer: Result<(), std::io::ErrorKind>) -> Arc<Mutex<Vec<Spawn>>> {
    let spawned = Arc::new(Mutex::new(Vec::new()));
    let seen = spawned.clone();
    cx.update(|_, cx| {
        secondary::use_spawner(
            cx,
            Arc::new(move |spawn: &Spawn| {
                seen.lock().unwrap_or_else(PoisonError::into_inner).push(spawn.clone());
                answer.map_err(std::io::Error::from)
            }),
        );
    });
    spawned
}

fn started(spawned: &Arc<Mutex<Vec<Spawn>>>) -> Vec<secondary::SecondaryWindow> {
    spawned
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter_map(|spawn| secondary::parse(spawn.args.clone()).ok().flatten())
        .collect()
}

/// Lets the drop finish: the window it starts is started on the test's executor (the spawner is the test's), so
/// once nothing is left to run, it has been started or refused.
fn settle(cx: &mut VisualTestContext) {
    cx.run_until_parked();
}

#[test]
fn a_release_is_a_tear_off_beyond_the_edge_or_well_away_from_the_drag() {
    assert_eq!(tear_off_for(false, px(0.)), TearOff::Now);
    assert_eq!(tear_off_for(false, px(500.)), TearOff::Now);
    assert_eq!(tear_off_for(true, px(90.)), TearOff::No, "90 is not more than 90");
    assert_eq!(tear_off_for(true, px(91.)), TearOff::IfNotTaken);
    assert_eq!(tear_off_for(true, px(4.)), TearOff::No);
}

#[gpui_kit::test]
fn a_tab_dropped_beyond_the_window_opens_its_folder_in_a_window_there_and_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    let spawned = record_windows(&mut cx, Ok(()));
    let from = bounds(&mut cx, "tab-2").center();
    let to = point(px(-60.), px(-30.));
    cx.update(|window, cx| window.drag(from, to, cx));
    settle(&mut cx);
    // The window's corner is up and left of the drop, in screen pixels.
    let (drop, scale) = cx.update(|window, _| (secondary::screen_point(window, to), window.scale_factor()));
    let windows = started(&spawned);
    assert_eq!(windows.len(), 1, "one new window");
    assert_eq!(windows[0].folder, Location::parse("C:\\a"), "the dragged tab's folder");
    assert_eq!(windows[0].at, Some(secondary::corner_for_drop(drop, scale)));
    assert_eq!(windows[0].main, Some(std::process::id()));
    assert_eq!(
        names(&mut cx, 0).len(),
        2,
        "the tab went with its folder: {:?}",
        names(&mut cx, 0)
    );
    assert!(!names(&mut cx, 0).contains(&"a".to_string()));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_last_tab_is_torn_off_but_stays_and_a_window_that_cannot_start_keeps_its_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    // One tab left, on a real folder (the fake disk has no home folder to give This PC's tab).
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.close_tab(Some(TabId(1)), cx));
    assert_eq!(names(&mut cx, 0), ["a"]);
    let spawned = record_windows(&mut cx, Ok(()));
    let from = bounds(&mut cx, "tab-2").center();
    cx.update(|window, cx| window.drag(from, point(px(2000.), px(-40.)), cx));
    settle(&mut cx);
    assert_eq!(started(&spawned).len(), 1, "a window opens on the only tab's folder");
    assert_eq!(names(&mut cx, 0).len(), 1, "but the last tab stays");

    // A second tab, and a window that Windows will not start: the tab stays too, and the person is told.
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    let failing = record_windows(&mut cx, Err(std::io::ErrorKind::PermissionDenied));
    let from = bounds(&mut cx, "tab-3").center();
    cx.update(|window, cx| window.drag(from, point(px(-80.), px(300.)), cx));
    settle(&mut cx);
    assert_eq!(failing.lock().unwrap_or_else(PoisonError::into_inner).len(), 1);
    assert_eq!(names(&mut cx, 0).len(), 2);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_group_dragged_out_of_the_window_stays_whole(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut cx = over_files(cx, &["C:\\a", "C:\\b"]);
    act(&mut cx, |e, cx| {
        e.activate_tab(TabId(2), cx);
        e.tile_folder(Location::parse("C:\\تقارير"), &Spot::Edge(Side::End), cx);
    });
    let tabs = listed(&mut cx);
    let spawned = record_windows(&mut cx, Ok(()));
    let from = middle(&mut cx, "tab-2");
    drag(&mut cx, from, (-60., -30.));
    settle(&mut cx);
    assert_eq!(started(&spawned).len(), 1);
    assert_eq!(listed(&mut cx), tabs);
    act(&mut cx, |e, cx| e.activate_tab(TabId(2), cx));
    assert_eq!(tiled(&mut cx), ["a", "تقارير"]);
}

#[gpui_kit::test]
fn a_tab_dropped_in_the_strip_only_moves(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    let spawned = record_windows(&mut cx, Ok(()));
    let first = bounds(&mut cx, "tab-1");
    let from = bounds(&mut cx, "tab-3").center();
    let to = point(first.center().x, first.origin.y + px(4.));
    cx.update(|window, cx| window.drag(from, to, cx));
    settle(&mut cx);
    assert_eq!(order(&mut cx, 0), [3, 1, 2]);
    assert!(
        started(&spawned).is_empty(),
        "no window for a tab put back in the strip"
    );
    testing::set_rtl(false);
}

fn rest(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.run_until_parked();
}

fn hover(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| window.hover(id, cx));
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_pointer_resting_on_a_background_tab_shows_what_its_folder_holds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    assert_eq!(active(&mut cx), TabId(3));
    hover(&mut cx, "tab-2");
    rest(&mut cx, 300);
    assert!(card(&mut cx).is_none(), "not before the pointer has rested a moment");
    rest(&mut cx, 150);
    let (role, label) = card(&mut cx).expect("the tab's card");
    assert_eq!(role, Some(Role::Tooltip));
    // Name, path, and what is in it, from the tab's own listing.
    assert!(label.starts_with("a, C:\\a, 1 file"), "{label}");
    // It took nothing: the same tab is shown, and the pointer going away closes it.
    assert_eq!(active(&mut cx), TabId(3));
    hover(&mut cx, "new-tab-0");
    rest(&mut cx, 200);
    assert!(card(&mut cx).is_none(), "gone with the pointer");
}

#[gpui_kit::test]
fn the_tab_shown_and_places_that_are_no_folder_have_no_card(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    // The tab shown (a) keeps its tooltip; This PC (tab-1) is no folder.
    hover(&mut cx, "tab-2");
    rest(&mut cx, 600);
    assert!(card(&mut cx).is_none(), "the tab shown says its path in the tooltip");
    hover(&mut cx, "tab-1");
    rest(&mut cx, 600);
    assert!(card(&mut cx).is_none(), "This PC has no folder to peek into");
}

#[gpui_kit::test]
fn a_press_or_escape_closes_the_tabs_card(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    hover(&mut cx, "tab-2");
    rest(&mut cx, 450);
    assert!(card(&mut cx).is_some());
    cx.update(|window, cx| window.press("escape", cx));
    cx.run_until_parked();
    assert!(card(&mut cx).is_none(), "Escape closes it");
    // Moved off and on again, it comes back; clicking the tab shows the tab and closes the card.
    hover(&mut cx, "new-tab-0");
    hover(&mut cx, "tab-2");
    rest(&mut cx, 450);
    assert!(card(&mut cx).is_some());
    click(&mut cx, "tab-2");
    assert_eq!(active(&mut cx), TabId(2));
    assert!(card(&mut cx).is_none(), "the press closed it");
    rest(&mut cx, 1_000);
    assert!(card(&mut cx).is_none(), "and the tab, now shown, has none");
}

#[gpui_kit::test]
fn a_tabs_card_goes_when_the_wheel_moves_another_tab_under_the_pointer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut cx = open_scrolled(cx);
    hover(&mut cx, "tab-5");
    rest(&mut cx, 450);
    let (_, label) = card(&mut cx).expect("the tab's card");
    assert!(label.starts_with("b, "), "{label}");
    // A notch up moves the list two tabs: a tab on a comes under the pointer.
    wheel(&mut cx, "tab-5", 3.);
    assert!(card(&mut cx).is_none(), "its tab has moved away");
    rest(&mut cx, 450);
    let (_, label) = card(&mut cx).expect("the card of the tab now under the pointer");
    assert!(label.starts_with("a, "), "{label}");
}

#[gpui_kit::test]
fn an_arabic_folders_card_hangs_toward_the_start_edge_in_arabic(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, true);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\تقارير")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    hover(&mut cx, "tab-2");
    rest(&mut cx, 450);
    let (_, label) = card(&mut cx).expect("the card");
    assert!(label.starts_with("تقارير, C:\\تقارير, 1 file"), "{label}");
    let (bounds, pointer) = cx.update(|window, cx| {
        window.render_frame(cx);
        (window.find("peek-card").bounds(), window.mouse_position())
    });
    assert!(
        bounds.right() <= pointer.x,
        "{bounds:?} against the pointer at {pointer:?}"
    );
    testing::set_rtl(false);
}

/// Opens a tab's menu by a right-click on `id`'s tab.
fn right_click_tab(cx: &mut VisualTestContext, id: &'static str) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.right_click(id, cx);
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn the_tab_menu_is_a_menu_view_that_keeps_tooltips_away_and_does_its_rows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, strip) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    assert!(!cx.update(|_, cx| menu::is_open(cx)), "no menu yet");
    right_click_tab(&mut cx, "tab-2");
    // A MenuView with the tab's rows: what can't apply is not there (no other pane to move to).
    let labels = strip.read_with(&cx, |s, cx| {
        s.popup
            .as_ref()
            .map(|p| {
                p.view()
                    .read(cx)
                    .nodes()
                    .iter()
                    .filter_map(|n| match n {
                        Node::Item(entry) => Some(entry.label.to_string()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    });
    assert_eq!(
        labels,
        [
            "Duplicate tab",
            "Open side by side",
            "Close tab",
            "Close other tabs",
            "Reopen closed tab"
        ]
    );
    // While it is up, the tabs and places under it show no tooltip.
    assert!(cx.update(|_, cx| menu::is_open(cx)));
    // Choosing "Close other tabs" runs it on the tab the menu was opened for, and closes the menu.
    let (view, run) = strip.read_with(&cx, |s, cx| {
        let view = s.popup.as_ref().map(|p| p.view().clone()).expect("the menu is open");
        let run = view
            .read(cx)
            .nodes()
            .iter()
            .find_map(|n| match n {
                Node::Item(entry) if entry.label.as_ref() == "Close other tabs" => Some(entry.run.clone()),
                _ => None,
            })
            .expect("a row that closes the other tabs");
        (view, run)
    });
    assert_eq!(run.picked::<TabAction>(), Some(&TabAction::CloseOthers(TabId(2))));
    cx.update(|_, cx| view.update(cx, |_, cx| cx.emit(MenuViewEvent::Chose(run))));
    // The test's hold on the menu would keep it counted as open.
    drop(view);
    cx.run_until_parked();
    assert_eq!(names(&mut cx, 0), ["a"]);
    assert!(
        strip.read_with(&cx, |s, _| s.popup.is_none()),
        "choosing closes the menu"
    );
    // Escape closes a menu without choosing.
    right_click_tab(&mut cx, "tab-2");
    assert!(strip.read_with(&cx, |s, _| s.popup.is_some()));
    cx.update(|window, cx| window.press("escape", cx));
    cx.run_until_parked();
    assert!(strip.read_with(&cx, |s, _| s.popup.is_none()));
    assert!(
        !cx.update(|_, cx| menu::is_open(cx)),
        "the menu is gone: tooltips are back"
    );
    testing::set_rtl(false);
}

/// How tall pane 0's strip is: its header and its list of tabs.
fn strip_height(cx: &mut VisualTestContext) -> f32 {
    f32::from(bounds(cx, "tab-strip-0").size.height)
}

#[gpui_kit::test]
fn a_second_panes_list_unfolds_under_the_first_and_gives_up_its_room_as_it_goes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    let whole = |cx: &mut VisualTestContext| f32::from(bounds(cx, "tab-strip").size.height);
    // With motion reduced it is simply there, and simply gone.
    let one = whole(&mut cx);
    act(&mut cx, Explorer::toggle_dual);
    let two = whole(&mut cx);
    let part = bounds(&mut cx, "tab-strip-1");
    assert!(two > one + 40., "{one} -> {two}");
    act(&mut cx, Explorer::toggle_dual);
    assert!((whole(&mut cx) - one).abs() < 0.5);

    // It comes: the strip has little more than its room at first, and all of it in the end. The list is
    // where it will be from the start, cut at the strip's end.
    cx.update(|_, cx| cx.set_reduce_motion(false));
    act(&mut cx, Explorer::toggle_dual);
    let opening = whole(&mut cx);
    assert!(
        opening > one - 0.5 && opening < one + (two - one) * 0.5,
        "{opening} of {one} to {two}"
    );
    assert_eq!(bounds(&mut cx, "tab-strip-1"), part);
    rest(&mut cx, 400);
    assert!((whole(&mut cx) - two).abs() < 0.5);
    // It goes: its room is given up on the way.
    act(&mut cx, Explorer::toggle_dual);
    let closing = whole(&mut cx);
    assert!(
        closing < two + 0.5 && closing > one + (two - one) * 0.5,
        "{closing} of {two} to {one}"
    );
    rest(&mut cx, 400);
    assert!((whole(&mut cx) - one).abs() < 0.5);
}

#[gpui_kit::test]
fn the_list_gives_up_a_closed_tabs_room_and_takes_a_new_ones_as_its_tabs_get_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, _) = open(cx, false);
    for folder in ["C:\\a", "C:\\b", "C:\\a"] {
        act(&mut cx, |e, cx| e.new_tab(Some(Location::parse(folder)), cx));
    }
    let row = f32::from(bounds(&mut cx, "tab-1").size.height);
    let four = strip_height(&mut cx);
    cx.update(|_, cx| cx.set_reduce_motion(false));

    // A tab closes: the tabs under it are on their way up, and the list still has most of its room.
    act(&mut cx, |e, cx| e.close_tab(Some(TabId(2)), cx));
    assert_eq!(order(&mut cx, 0), [1, 3, 4]);
    let closing = strip_height(&mut cx);
    assert!(closing > four - row * 0.5 && closing < four, "{closing} of {four}");
    rest(&mut cx, 400);
    assert!((strip_height(&mut cx) - (four - row)).abs() < 0.5);

    // A tab opens over two others: they are on their way down, and the list is shown as far as they are.
    act(&mut cx, |e, cx| e.activate_tab(TabId(1), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    assert_eq!(order(&mut cx, 0), [1, 5, 3, 4]);
    let opening = strip_height(&mut cx);
    assert!(
        opening < four - row * 0.5 && opening > four - row,
        "{opening} of {four}"
    );
    // The new tab is cut where the one it took the place of still is, and under the cut it is whole: its ×
    // is where it will be.
    let (tab, close) = (bounds(&mut cx, "tab-5"), bounds(&mut cx, "tab-close-5"));
    assert!(
        (f32::from(close.center().y) - f32::from(tab.center().y)).abs() < 1.,
        "{close:?} in {tab:?}"
    );
    rest(&mut cx, 400);
    assert!((strip_height(&mut cx) - four).abs() < 0.5);

    // With motion reduced, the room is given up at once.
    cx.update(|_, cx| cx.set_reduce_motion(true));
    act(&mut cx, |e, cx| e.close_tab(Some(TabId(5)), cx));
    assert!((strip_height(&mut cx) - (four - row)).abs() < 0.5);
    testing::set_rtl(false);
}

/// Has the strip be in a sidebar that is that far open, from its strip of icons (0) to all of it (1).
fn opens(cx: &mut VisualTestContext, strip: &Entity<TabStrip>, open: f32) {
    let whole = cx.update(|window, _| window.viewport_size().width);
    let least = slim::STRIP.to_pixels(px(16.));
    strip.update(cx, |strip, cx| {
        strip.slim().set(Some(slim::Slim {
            whole,
            now: least + (whole - least) * open,
            open,
            at_start: true,
        }));
        cx.notify();
    });
}

/// In a list that scrolls too, the × is in its tab and not under the scrollbar.
#[gpui_kit::test]
fn in_a_sidebar_open_on_hover_the_x_is_as_far_from_the_end_of_its_tab_in_any_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let (mut cx, strip) = open(cx, rtl);
        let from_end = |cx: &mut VisualTestContext, tab: &'static str, close: &'static str| {
            let (tab, close) = (bounds(cx, tab), bounds(cx, close));
            if rtl {
                close.left() - tab.left()
            } else {
                tab.right() - close.right()
            }
        };
        for _ in 0..7 {
            act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
        }
        opens(&mut cx, &strip, 1.);
        let whole = from_end(&mut cx, "tab-8", "tab-close-8");
        act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
        assert_eq!(from_end(&mut cx, "tab-9", "tab-close-9"), whole);
    }
    testing::set_rtl(false);
}

/// The tabs are as wide as the sidebar is at that moment, and in the strip a tab is its icon: a click shows it, and the
/// pointer has no × to press by mistake.
#[gpui_kit::test]
fn in_the_strip_of_icons_a_tab_is_shown_by_a_click_and_has_nothing_else_to_press(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut cx, strip) = open(cx, false);
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\a")), cx));
    act(&mut cx, |e, cx| e.new_tab(Some(Location::parse("C:\\b")), cx));
    opens(&mut cx, &strip, 1.);
    let open = (bounds(&mut cx, "tab-1"), bounds(&mut cx, "tab-2"));
    let seen = |cx: &mut VisualTestContext, tab: &'static str, label: &str| {
        hover(cx, tab);
        testing::element(cx, label).is_some_and(|button| button.visible())
    };
    assert!(seen(&mut cx, "tab-2", "Close a") && seen(&mut cx, "tab-2", "New tab"));

    opens(&mut cx, &strip, 0.);
    let strip_of = (bounds(&mut cx, "tab-1"), bounds(&mut cx, "tab-2"));
    assert_eq!((open.0.top(), open.1.top()), (strip_of.0.top(), strip_of.1.top()));
    assert_eq!(open.1.size.height, strip_of.1.size.height);
    assert!(!seen(&mut cx, "tab-2", "Close a") && !seen(&mut cx, "tab-2", "New tab"));
    // It is the same tab, by the name of its folder.
    assert_eq!(snapshot(&mut cx, "a").unwrap().0, Some(Role::Tab));
    click(&mut cx, "tab-2");
    assert_eq!(active(&mut cx), TabId(2));
    middle_click(&mut cx, "tab-2");
    assert_eq!(names(&mut cx, 0), ["This PC", "b"]);
}
