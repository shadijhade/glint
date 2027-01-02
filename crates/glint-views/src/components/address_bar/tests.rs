//! Headless tests of the address bar: a fake disk behind the explorer and behind the bar's own listings, the
//! real window, real clicks and keys.

use super::find::words_room;
use super::*;
use crate::components::cursor::menu_under;
use crate::components::shortened::width_at;
use crate::explorer::fake::{FakeDisk, file, folder, hidden, path_with_unit};
use crate::explorer::{Drive, DriveKind, ExplorerEvent, Notice};
use crate::testing::{self, Board};
use glint_kit::testing::passes_on;
use glint_model::aware::Clip;
use glint_model::entries::{RawEntry, with_details};
use glint_model::mosaic::{Arrangement, Side, Spot};
use glint_model::plugins::Plugin;
use glint_model::store::AppState;
use gpui_kit::accesskit::Live;
use gpui_kit::test::{TestEventExt as _, TestQueryExt as _, TestWindowExt};
use gpui_kit::{FileDropEvent, PlatformInput, TestAppContext, VisualTestContext};

/// The window's content: the bar in a box of a chosen width, so a narrow bar can be tried.
struct Host {
    bar: Entity<AddressBar>,
    width: Pixels,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(self.width).h(px(40.)).child(self.bar.clone())
    }
}

struct Rig {
    visual: VisualTestContext,
    host: Entity<Host>,
    bar: Entity<AddressBar>,
    explorer: Entity<Explorer>,
    disk: FakeDisk,
    board: Board,
    events: Rc<RefCell<Vec<AddressBarEvent>>>,
}

/// A fake PC: `C:\` with Users (me, other, a hidden folder, a file) and Documents under me.
fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.set_drives(vec![Drive {
        path: "C:\\".into(),
        label: String::new(),
        kind: DriveKind::Fixed,
        fs: "NTFS".into(),
        total: 1000,
        free: 400,
    }]);
    disk.folder("C:\\", vec![folder("C:\\", "Users"), folder("C:\\", "Windows")]);
    disk.folder(
        "C:\\Users",
        vec![
            folder("C:\\Users", "me"),
            folder("C:\\Users", "other"),
            hidden("C:\\Users", ".cache"),
            file("C:\\Users", "readme.txt", 1, 1),
            file("C:\\Users", "backup.zip", 1, 1),
        ],
    );
    disk.folder(
        "C:\\Users\\me",
        vec![
            folder("C:\\Users\\me", "Documents"),
            folder("C:\\Users\\me", "Downloads"),
        ],
    );
    disk.folder(
        "C:\\Users\\me\\Documents",
        vec![file("C:\\Users\\me\\Documents", "a.txt", 1, 1)],
    );
    disk.folder("C:\\Users\\me\\Downloads", vec![]);
    for archive in [r"C:\Users\backup.zip", r"C:\Users\old.rar"] {
        disk.archive_folder(archive, archive, vec![folder(archive, "docs")]);
        disk.archive_folder(&format!("{archive}\\docs"), archive, vec![]);
    }
    for place in ["shell:RecycleBinFolder", "shell:Recent", "shell:Gallery"] {
        disk.folder(place, vec![]);
    }
    disk.folder("C:\\Users\\other", vec![]);
    disk.folder("C:\\Windows", vec![]);
    disk.folder("D:\\", vec![]);
    disk
}

fn rig(cx: &mut TestAppContext, rtl: bool, width: f32, start: &str) -> Rig {
    rig_full(cx, rtl, width, start, None)
}

/// [`rig`], with a saved state that has these searches (query, folder) among the recent ones, newest first.
fn rig_with_history(cx: &mut TestAppContext, start: &str, history: &[(&str, &str)]) -> Rig {
    rig_full(cx, false, 900., start, Some(history))
}

fn rig_full(cx: &mut TestAppContext, rtl: bool, width: f32, start: &str, history: Option<&[(&str, &str)]>) -> Rig {
    cx.update(testing::init);
    if let Some(history) = history {
        let mut saved = AppState::default();
        // Oldest first, so the newest ends up on top.
        for (at, (query, folder)) in history.iter().rev().enumerate() {
            saved.add_to_history(query, &Location::parse(folder), i64::try_from(at).unwrap() + 1);
        }
        cx.update(|cx| crate::persistence::init_with(cx, saved));
    }
    // After init, which starts every test in English.
    testing::set_rtl(rtl);
    let disk = disk();
    let board = Board::default();
    cx.update(|cx| {
        explorer::init_with(cx, disk.source());
        aware::init_with(cx, board.sources());
    });
    let source = disk.source();
    let width = px(width);
    let (mut visual, host) = testing::open_window(cx, move |window, cx| {
        let bar = cx.new(|cx| AddressBar::with_source(source, window, cx));
        cx.new(|_| Host { bar, width })
    });
    // Focus events (and so blur, which closes the address box) only reach an active window.
    visual.update(|window, _| window.activate_window());
    let bar = host.read_with(&visual, |host, _| host.bar.clone());
    let explorer = visual.update(|_, cx| explorer::explorer(cx));
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    visual.update(|_, cx| {
        cx.subscribe(&bar, move |_, event: &AddressBarEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    let mut rig = Rig {
        visual,
        host,
        bar,
        explorer,
        disk,
        board,
        events,
    };
    rig.visual.update(|_, cx| {
        rig.explorer.update(cx, |e, cx| e.refresh_drives(cx).detach());
    });
    rig.go(start);
    rig
}

impl Rig {
    fn go(&mut self, path: &str) {
        let location = Location::parse(path);
        self.visual.update(|_, cx| {
            self.explorer
                .update(cx, |e, cx| e.navigate(location, NavOptions::default(), cx));
        });
        self.settle();
    }

    /// Lets the fake disk answer, the explorer notify and the bar redraw, twice (a measurement redraws once more).
    fn settle(&mut self) {
        for _ in 0..3 {
            self.visual.run_until_parked();
            self.visual.update(TestWindowExt::render_frame);
        }
        self.visual.run_until_parked();
        self.visual.update(TestWindowExt::render_frame);
    }

    /// Gives the bar another width. One frame is drawn for it before this returns, and no more.
    fn resize(&mut self, width: f32) {
        self.visual.update(|_, cx| {
            self.host.update(cx, |host, cx| {
                host.width = px(width);
                cx.notify();
            });
        });
    }

    /// The first crumb the frame on screen shows (it draws no other): those before it are in the "…". Every one
    /// from there on must be shown whole in the crumbs' row, the first of them where the row begins.
    fn first_crumb(&mut self, rtl: bool) -> usize {
        let n = self.bar.read_with(&self.visual, |bar, _| bar.seen.crumbs.len());
        let (row, shown) = self.visual.update(|window, _| {
            let row = window.find("address-crumbs").bounds();
            let shown: Vec<(usize, Bounds<Pixels>)> = (0..n)
                .filter_map(|i| window.try_find(("address-crumb", i)).map(|crumb| (i, crumb.bounds())))
                .collect();
            (row, shown)
        });
        let (first, at) = *shown.first().expect("a crumb on show");
        assert_eq!(
            shown.len(),
            n - first,
            "rtl {rtl}: every crumb from {first} on: {shown:?}"
        );
        for (i, crumb) in &shown {
            assert!(
                crumb.left() >= row.left() - px(0.5) && crumb.right() <= row.right() + px(0.5),
                "rtl {rtl}: crumb {i} is cut, {crumb:?} in {row:?}"
            );
        }
        let gap = if rtl {
            row.right() - at.right()
        } else {
            at.left() - row.left()
        };
        assert!(gap.abs() < px(0.5), "rtl {rtl}: {gap:?} before crumb {first}");
        first
    }

    fn path(&mut self) -> String {
        self.explorer
            .read_with(&self.visual, |e, _| e.current_location().text().into_owned())
    }

    fn element(&mut self, label: &str) -> Option<test::ElementSnapshot> {
        testing::element(&mut self.visual, label)
    }

    fn role(&mut self, label: &str) -> Option<Role> {
        testing::role_of(&mut self.visual, label)
    }

    fn has(&mut self, label: &str) -> bool {
        testing::has(&mut self.visual, label)
    }

    fn x(&mut self, label: &str) -> Pixels {
        self.element(label)
            .unwrap_or_else(|| panic!("no element labelled {label:?}"))
            .bounds()
            .origin
            .x
    }

    fn click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        self.settle();
    }

    fn press(&mut self, key: &str) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        });
        self.settle();
    }

    /// The menus of folders that `key` asks for as Tab goes through the bar, each folder with where its menu is to be.
    fn menus_by(&mut self, key: &str) -> Vec<(Location, Point<Pixels>)> {
        let bar = self.bar.read_with(&self.visual, |bar, _| bar.focus.clone());
        self.visual.update(|window, cx| window.focus(&bar, cx));
        let mut asked = Vec::new();
        // From Back to the copy button. The search box after it would open, and leave the path less room.
        for _ in 0..12 {
            self.press("tab");
            self.events.borrow_mut().clear();
            self.press(key);
            asked.extend(self.events().into_iter().filter_map(|event| match event {
                AddressBarEvent::FolderMenu { folder, at } => Some((folder, at)),
                _ => None,
            }));
            // Back has a menu of its own.
            if !self.roles(Role::Menu).is_empty() {
                self.press("escape");
            }
        }
        asked
    }

    /// [`Rig::press`], saying whether the bar left the key for the window.
    fn passes_on(&mut self, key: &str) -> bool {
        let passed = passes_on(&mut self.visual, key);
        self.settle();
        passed
    }

    fn type_text(&mut self, text: &str) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.input(text, cx);
        });
        self.settle();
    }

    fn focus_address(&mut self) {
        self.visual
            .update(|window, cx| self.bar.update(cx, |bar, cx| bar.focus(window, cx)));
        self.settle();
    }

    fn focus_search(&mut self) {
        self.visual
            .update(|window, cx| self.bar.update(cx, |bar, cx| bar.focus_search(window, cx)));
        self.settle();
    }

    fn address_text(&mut self) -> String {
        let edit = self.bar.read_with(&self.visual, |bar, _| bar.edit.clone());
        edit.read_with(&self.visual, |input, _| input.value().to_string())
    }

    fn filter(&mut self) -> String {
        self.explorer.read_with(&self.visual, |e, _| {
            e.active_tab().map(|t| t.filter.clone()).unwrap_or_default()
        })
    }

    fn events(&self) -> Vec<AddressBarEvent> {
        self.events.borrow().clone()
    }

    fn search(&self) -> Entity<InputState> {
        self.bar.read_with(&self.visual, |bar, _| bar.search.clone())
    }

    fn search_text(&self) -> String {
        self.search()
            .read_with(&self.visual, |input, _| input.value().to_string())
    }

    /// Whether the search box has the keyboard.
    fn in_search(&mut self) -> bool {
        let search = self.search();
        self.visual
            .update(|window, cx| search.read(cx).focus_handle(cx).is_focused(window))
    }

    /// Whether the empty search box's hints are on screen.
    fn hints(&mut self) -> bool {
        self.has("Search filters")
    }

    fn roles(&mut self, role: Role) -> Vec<String> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .find_all_by_role(role)
                .into_iter()
                .filter_map(|e| e.label().map(str::to_string))
                .collect()
        })
    }
}

#[gpui_kit::test]
fn the_path_is_crumbs_each_a_named_button_and_the_buttons_are_named(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me\\Documents");
    assert_eq!(rig.role("Address bar"), Some(Role::Group));
    // A drive is called by its name, the folders by theirs, and every one is a button.
    for crumb in ["This PC", "Local Disk (C:)", "Users", "me", "Documents"] {
        assert_eq!(rig.role(crumb), Some(Role::Button), "{crumb}");
    }
    for chevron in ["Drives and places", "Subfolders of Users", "Subfolders of Documents"] {
        assert_eq!(rig.role(chevron), Some(Role::Button), "{chevron}");
    }
    for control in [
        "Back (Alt+Left)",
        "Forward (Alt+Right)",
        "Up (Alt+Up)",
        "Refresh (F5)",
        "Type a path (Ctrl+L)",
        "Copy folder path",
    ] {
        assert_eq!(rig.role(control), Some(Role::Button), "{control}");
    }
    assert_eq!(rig.role("Folders"), Some(Role::List));
    // The leaf of the path is the last crumb: it comes after the ones above it, in reading order.
    assert!(rig.x("Users") < rig.x("me") && rig.x("me") < rig.x("Documents"));
    assert!(rig.x("This PC") < rig.x("Local Disk (C:)"));
    // The buttons, the field and the search box sit side by side inside the 900 px they were given.
    let (back, field, search) = rig.visual.update(|window, _| {
        (
            window.find("address-back").bounds(),
            window.find("address-field").bounds(),
            window.find("address-search").bounds(),
        )
    });
    assert!(back.right() <= field.left() && field.right() <= search.left());
    assert!(search.right() <= px(900.) + px(0.5));
    assert!(field.size.width > px(200.), "the field takes the room that is left");
}

#[gpui_kit::test]
fn the_path_on_a_phone_is_crumbs_that_begin_with_the_phone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let camera = r"shell:Devices\Pixel 8\Storage\DCIM";
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.disk.folder(camera, vec![]);
    rig.go(camera);
    for crumb in ["This PC", "Pixel 8", "Storage", "DCIM"] {
        assert_eq!(rig.role(crumb), Some(Role::Button), "{crumb}");
    }
    assert!(rig.x("This PC") < rig.x("Pixel 8") && rig.x("Storage") < rig.x("DCIM"));
}

#[gpui_kit::test]
fn a_click_on_a_crumb_goes_there_and_the_places_have_no_chevron(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me\\Documents");
    rig.click(("address-crumb", 1usize));
    assert_eq!(rig.path(), "C:\\Users");
    rig.click("address-this-pc");
    assert_eq!(rig.path(), "");
    // On This PC the button says its name, and there is nothing to go up to.
    assert!(rig.has("This PC"));
    assert_eq!(
        rig.visual.update(|window, _| window.find("address-up").disabled()),
        Some(true)
    );
    // The Recycle Bin is a place: one crumb, no chevron after it.
    rig.go("shell:RecycleBinFolder");
    assert_eq!(rig.role("Recycle Bin"), Some(Role::Button));
    assert!(!rig.has("Subfolders of Recycle Bin"));
}

/// A right click on a part of the path asks for the menu of that folder, where the pointer is, and goes nowhere. The keys
/// for a menu ask for it under the part that has the keyboard.
#[gpui_kit::test]
fn every_part_of_the_path_has_its_folders_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let mut rig = rig(cx, rtl, 900., "C:\\Users\\me\\Documents");
        // Two folders stay on show below the one that is open now.
        rig.click(("address-crumb", 1usize));
        let parts: [(ElementId, &str); 5] = [
            ("address-this-pc".into(), ""),
            (("address-crumb", 0usize).into(), "C:\\"),
            (("address-crumb", 1usize).into(), "C:\\Users"),
            (("address-below", 0usize).into(), "C:\\Users\\me"),
            (("address-below", 1usize).into(), "C:\\Users\\me\\Documents"),
        ];
        let mut under = Vec::new();
        for (id, folder) in parts {
            let shown = testing::by_id(&mut rig.visual, id.clone()).bounds();
            let at = shown.center();
            rig.events.borrow_mut().clear();
            rig.visual.update(|window, cx| {
                window.pointer_down(at, MouseButton::Right, cx);
                window.pointer_up(at, MouseButton::Right, cx);
            });
            rig.settle();
            let folder = Location::parse(folder);
            let asked = |at| {
                vec![AddressBarEvent::FolderMenu {
                    folder: folder.clone(),
                    at,
                }]
            };
            assert_eq!(rig.events(), asked(at), "rtl {rtl}: {id:?}");
            assert_eq!(rig.path(), "C:\\Users", "it stays where it is");
            under.push((folder, menu_under(shown)));
        }
        for key in ["menu", "shift-f10"] {
            let asked = rig.menus_by(key);
            let folders = |menus: &[(Location, Point<Pixels>)]| -> Vec<Location> {
                menus.iter().map(|(folder, _)| folder.clone()).collect()
            };
            assert_eq!(folders(&asked), folders(&under), "rtl {rtl}: {key}");
            for ((folder, at), (_, below)) in asked.iter().zip(&under) {
                let off = *at - *below;
                assert!(
                    off.x.abs() < px(24.) && off.y.abs() < px(1.),
                    "rtl {rtl}: {key} on {folder:?} at {at:?}, which ends at {below:?}"
                );
            }
        }
    }
}

#[gpui_kit::test]
fn back_forward_and_up_walk_the_tabs_history(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.go("C:\\Users\\me");
    // Nothing forward yet, so Forward is dimmed; Back is not.
    assert_eq!(
        rig.visual.update(|w, _| w.find("address-forward").disabled()),
        Some(true)
    );
    assert_ne!(rig.visual.update(|w, _| w.find("address-back").disabled()), Some(true));
    rig.click("address-back");
    assert_eq!(rig.path(), "C:\\Users");
    assert_ne!(
        rig.visual.update(|w, _| w.find("address-forward").disabled()),
        Some(true)
    );
    rig.click("address-forward");
    assert_eq!(rig.path(), "C:\\Users\\me");
    rig.click("address-up");
    assert_eq!(rig.path(), "C:\\Users");
    // Refresh reads the folder again.
    let before = rig.disk.listed().len();
    rig.click("address-refresh");
    assert!(rig.disk.listed().len() > before);
}

#[gpui_kit::test]
fn back_and_forward_say_where_they_go_and_right_click_lists_the_places(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\");
    rig.go("C:\\Users");
    // A search's results are a place too.
    rig.visual.update(|_, cx| {
        rig.explorer.update(cx, |e, cx| {
            e.set_filter("me", None, cx);
            e.run_find("me", &explorer::Wider::default(), cx).detach();
        });
    });
    rig.settle();
    rig.go("C:\\Users\\me\\Documents");
    // Back says where it goes: the results, by their words; Forward has nowhere to go.
    assert_eq!(rig.role("Back to the results for “me” (Alt+Left)"), Some(Role::Button));
    assert_eq!(rig.role("Forward (Alt+Right)"), Some(Role::Button));
    // Right-click on Back: the places it can go to, nearest first, a search by its words and where it searched.
    let at = rig
        .element("Back to the results for “me” (Alt+Left)")
        .expect("Back")
        .bounds()
        .center();
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.pointer_down(at, MouseButton::Right, cx);
        window.pointer_up(at, MouseButton::Right, cx);
    });
    rig.settle();
    assert_eq!(rig.role("Places to go back to"), Some(Role::Menu));
    assert_eq!(rig.roles(Role::MenuItem), ["“me”", "Users", "Local Disk (C:)"]);
    // Choosing the last goes straight there, the places between are Forward's.
    rig.click(("address-flyout-item", 2usize));
    assert_eq!(rig.path(), "C:\\");
    assert!(!rig.has("Places to go back to"), "the menu closed");
    assert_eq!(rig.role("Back (Alt+Left)"), Some(Role::Button));
    assert_eq!(rig.role("Forward to Users (Alt+Right)"), Some(Role::Button));
    let forward = rig.explorer.read_with(&rig.visual, |e, _| {
        e.active_tab()
            .map(|t| {
                t.forward
                    .iter()
                    .map(|v| {
                        v.search_query()
                            .map_or_else(|| v.location.text().into_owned(), str::to_owned)
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    });
    assert_eq!(forward, ["C:\\Users", "me", "C:\\Users\\me\\Documents"]);
    // Forward twice: the results, as they were left.
    rig.click("address-forward");
    rig.click("address-forward");
    let shown = rig.explorer.read_with(&rig.visual, |e, _| {
        e.active_tab().and_then(|t| t.find.as_ref().map(|f| f.query.clone()))
    });
    assert_eq!(shown.as_deref(), Some("me"));
    assert_eq!(rig.filter(), "me", "with their words in the box");
}

#[gpui_kit::test]
fn the_menu_key_on_back_lists_the_places(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\");
    rig.go("C:\\Users");
    rig.go("C:\\Users\\me");
    // Back is the bar's first button.
    let bar = rig.bar.read_with(&rig.visual, |bar, _| bar.focus.clone());
    rig.visual.update(|window, cx| window.focus(&bar, cx));
    rig.press("tab");
    let back = rig.visual.update(|window, cx| window.focused(cx));
    assert_ne!(back, Some(bar));
    for key in ["menu", "shift-f10"] {
        rig.press(key);
        assert_eq!(rig.roles(Role::Menu), ["Places to go back to"], "{key}");
        rig.press("escape");
        assert_eq!(rig.roles(Role::Menu), Vec::<String>::new());
        assert_eq!(rig.visual.update(|window, cx| window.focused(cx)), back);
    }
    rig.press("menu");
    rig.press("end");
    rig.press("enter");
    assert_eq!(rig.path(), "C:\\");
}

#[gpui_kit::test]
fn a_chevron_lists_the_subfolders_in_the_background_and_a_click_opens_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    // The menu after "Users" lists C:\Users: folders (and archives), not files or hidden items.
    rig.click(("address-chevron", 1usize));
    assert_eq!(rig.roles(Role::Menu), ["Subfolders of Users"]);
    assert_eq!(rig.roles(Role::MenuItem), ["me", "other", "backup.zip"]);
    rig.click(("address-flyout-item", 1usize));
    assert_eq!(rig.path(), "C:\\Users\\other");
    // The menu closed with the choice.
    assert_eq!(rig.roles(Role::MenuItem), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_second_click_on_a_chevron_closes_its_menu_and_a_third_opens_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    for open in [true, false, true] {
        rig.click(("address-chevron", 1usize));
        assert_eq!(!rig.roles(Role::Menu).is_empty(), open);
    }
    // Another one's menu comes in its place.
    rig.click("address-roots");
    assert_eq!(rig.roles(Role::Menu), ["Drives and places"]);
}

#[gpui_kit::test]
fn the_menu_after_this_pc_lists_drives_and_places_and_works_from_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    rig.click("address-roots");
    let items = rig.roles(Role::MenuItem);
    assert_eq!(&items[0], "Local Disk (C:)");
    for place in ["Recent", "Gallery", "Recycle Bin"] {
        assert!(items.iter().any(|i| i == place), "{place}");
    }
    // Down, Down, Enter: the second item. Home, the first.
    rig.press("down");
    rig.press("down");
    rig.press("enter");
    // The second item is the first place after the one drive (this PC has no known folders in the fake).
    assert_eq!(rig.path(), glint_model::paths::RECENT);
    // Escape closes a menu and gives the keyboard back.
    rig.click("address-roots");
    assert_ne!(rig.roles(Role::MenuItem), Vec::<String>::new());
    rig.press("escape");
    assert_eq!(rig.roles(Role::MenuItem), Vec::<String>::new());
}

/// `D:\Projects\2025\Acme\Invoices` open, with the same folders in 2026 and in part in 2024, on two disks, a stick and
/// a network drive.
fn projects(cx: &mut TestAppContext, rtl: bool) -> Rig {
    let mut rig = rig(cx, rtl, 900., "C:\\");
    let drive = |letter: char, kind: DriveKind| Drive {
        path: format!("{letter}:\\"),
        label: String::new(),
        kind,
        fs: "NTFS".into(),
        total: 1000,
        free: 400,
    };
    rig.disk.set_drives(vec![
        drive('C', DriveKind::Fixed),
        drive('D', DriveKind::Fixed),
        drive('E', DriveKind::Removable),
        drive('F', DriveKind::Fixed),
        drive('N', DriveKind::Network),
    ]);
    for root in ["D:", "E:", "F:", "N:"] {
        let mut path = format!("{root}\\");
        for name in ["Projects", "2025", "Acme", "Invoices"] {
            rig.disk.folder(&path, vec![folder(&path, name)]);
            path = format!("{}\\{name}", path.trim_end_matches('\\'));
        }
        rig.disk.folder(&path, vec![]);
    }
    let years = ["2024", "2025", "2026"].map(|year| folder("D:\\Projects", year));
    rig.disk.folder("D:\\Projects", years.to_vec());
    rig.disk
        .folder("D:\\Projects\\2024", vec![folder("D:\\Projects\\2024", "Acme")]);
    rig.disk.folder(
        "D:\\Projects\\2024\\Acme",
        vec![file("D:\\Projects\\2024\\Acme", "Invoices", 1, 1)],
    );
    rig.disk
        .folder("D:\\Projects\\2026", vec![folder("D:\\Projects\\2026", "Acme")]);
    rig.disk.folder(
        "D:\\Projects\\2026\\Acme",
        vec![folder("D:\\Projects\\2026\\Acme", "Invoices")],
    );
    rig.disk.folder("D:\\Projects\\2026\\Acme\\Invoices", vec![]);
    rig.visual.update(|_, cx| {
        rig.explorer.update(cx, |e, cx| e.refresh_drives(cx).detach());
    });
    rig.go("D:\\Projects\\2025\\Acme\\Invoices");
    rig
}

/// How wide `text` is in a menu.
fn width_of(rig: &mut Rig, text: &str) -> Pixels {
    rig.visual.update(|window, cx| {
        let size = theme::size::SM.to_pixels(theme::rem_size(cx));
        let run = window.text_style().to_run(text.len());
        let text = SharedString::from(text.to_string());
        window.text_system().shape_line(text, size, &[run], None).width
    })
}

impl Rig {
    /// The rows of the open menu, by their names, that lead to the same place in their folder.
    fn same_places(&mut self) -> Vec<String> {
        self.settle();
        let ends = self.roles(Role::Button).into_iter();
        ends.filter(|name| name.starts_with("Same place in")).collect()
    }
}

#[gpui_kit::test]
fn a_folder_with_the_same_folders_in_it_leads_to_the_same_place_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = projects(cx, false);
    let here = "D:\\Projects\\2025\\Acme\\Invoices";
    let there = "D:\\Projects\\2026\\Acme\\Invoices";
    // The menu after Projects: 2024 has a file of that name, and 2025 is where you are.
    rig.click(("address-chevron", 1usize));
    assert_eq!(rig.roles(Role::MenuItem), ["2024", "2025", "2026"]);
    assert_eq!(rig.same_places(), ["Same place in “2026” (Shift+Enter)"]);
    rig.click(("address-flyout-same", 2usize));
    assert_eq!(rig.path(), there);
    assert_eq!(rig.roles(Role::MenuItem), Vec::<String>::new());

    // The name opens the folder itself.
    rig.go(here);
    rig.click(("address-chevron", 1usize));
    rig.click(("address-flyout-item", 2usize));
    assert_eq!(rig.path(), "D:\\Projects\\2026");

    // The keyboard: nothing on a row without the end, and the menu stays.
    rig.go(here);
    rig.click(("address-chevron", 1usize));
    rig.press("down");
    rig.press("shift-enter");
    assert_eq!((rig.path().as_str(), rig.roles(Role::MenuItem).len()), (here, 3));
    rig.press("end");
    rig.press("shift-enter");
    assert_eq!(rig.path(), there);

    // The middle button: in a tab of its own, once.
    rig.go(here);
    rig.click(("address-chevron", 1usize));
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        let at = window.find(("address-flyout-same", 2usize)).bounds().center();
        window.pointer_down(at, MouseButton::Middle, cx);
        window.pointer_up(at, MouseButton::Middle, cx);
    });
    rig.settle();
    let mut tabs = rig.explorer.read_with(&rig.visual, |e, _| {
        e.tabs().map(|tab| tab.location.text().into_owned()).collect::<Vec<_>>()
    });
    tabs.sort();
    assert_eq!(
        (tabs, rig.path()),
        (vec![here.to_string(), there.to_string()], here.to_string())
    );

    // Nothing is left of the path after the folder that is open.
    rig.go("D:\\Projects\\2025");
    rig.click(("address-chevron", 1usize));
    assert_eq!(rig.same_places(), [""; 0]);
}

#[gpui_kit::test]
fn the_menu_of_drives_leads_to_the_same_place_on_another_disk_of_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = projects(cx, false);
    rig.click("address-roots");
    assert_eq!(rig.same_places(), ["Same place in “Local Disk (F:)” (Shift+Enter)"]);
    // The letter at the end of the drive's name stays in sight.
    let name = width_of(&mut rig, "Local Disk (F:)");
    let [row, end] = [("address-flyout-item", 3usize), ("address-flyout-same", 3)]
        .map(|id| rig.visual.update(|window, _| window.find(id).bounds()));
    let before_it = px(8. + 18. + 8.);
    assert!(end.left() - row.left() > before_it + name, "{row:?} {end:?} {name:?}");
    assert!(end.size.width > px(40.) && end.right() < row.right());
    rig.click(("address-flyout-same", 3usize));
    assert_eq!(rig.path(), "F:\\Projects\\2025\\Acme\\Invoices");
    // On a network drive nothing is asked of the folders beside.
    rig.disk.folder(
        "N:\\Projects",
        ["2025", "2026"].map(|year| folder("N:\\Projects", year)).to_vec(),
    );
    rig.disk
        .folder("N:\\Projects\\2026", vec![folder("N:\\Projects\\2026", "Acme")]);
    rig.go("N:\\Projects\\2025\\Acme");
    rig.click(("address-chevron", 1usize));
    assert_eq!(rig.roles(Role::MenuItem), ["2025", "2026"]);
    assert_eq!(rig.same_places(), [""; 0]);
}

#[gpui_kit::test]
fn the_same_places_come_in_without_moving_the_menu_and_not_into_another_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = projects(cx, true);
    let gate = rig.disk.hold_row("D:\\Projects\\2026\\Acme\\Invoices");
    rig.click(("address-chevron", 1usize));
    let row = |rig: &mut Rig| rig.element("2026").expect("the row").bounds();
    let before = row(&mut rig);
    assert_eq!(rig.same_places(), [""; 0], "not before the disk has said so");
    // Another menu is open by the time that the answer comes.
    rig.press("escape");
    rig.click(("address-chevron", 3usize));
    drop(gate);
    assert_eq!(rig.same_places(), [""; 0]);
    rig.press("escape");
    rig.click(("address-chevron", 1usize));
    assert_eq!(rig.same_places().len(), 1);
    assert_eq!(row(&mut rig), before);
    // From right to left, the end of a row is at its left.
    let end = rig
        .visual
        .update(|window, _| window.find(("address-flyout-same", 2usize)).bounds());
    assert!(end.left() - before.left() < px(20.) && end.right() < before.center().x);
    assert!(end.size.height < before.size.height);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_plugins_page_is_one_crumb_by_its_name_and_stands_among_the_places(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    let manifest = r#"{"name": "Package Tools", "description": "What is installed here", "main": "main.js",
        "places": [{"label": "Programs", "call": "programs"}], "words": {"en": {"Programs": "All programs"}}}"#;
    let plugins = Arc::from([Plugin::read("tools", manifest).expect("a manifest without a fault")]);
    rig.explorer
        .update(&mut rig.visual, |explorer, cx| explorer.set_plugins(&plugins, cx));
    rig.settle();
    rig.click("address-roots");
    let items = rig.roles(Role::MenuItem);
    let at = |name: &str| items.iter().position(|item| item == name);
    assert_eq!(at("All programs"), at("Recycle Bin").map(|at| at + 1));
    rig.press("escape");
    rig.go("plugin:tools/Programs");
    assert_eq!(rig.role("All programs"), Some(Role::Button));
    assert!(!rig.has("Subfolders of All programs"));
    // A search from there looks on every drive, and Up leads out of it.
    let searched = rig.bar.read_with(&rig.visual, |bar, _| bar.placeholder.clone());
    assert_eq!(searched, "Search This PC");
    rig.click("address-up");
    assert_eq!(rig.path(), "");
    // Typed, it is the text that leads to it.
    rig.go("plugin:tools/Programs");
    rig.focus_address();
    assert_eq!(rig.address_text(), "plugin:tools/Programs");
}

#[gpui_kit::test]
fn a_long_menu_has_a_filter_box_that_narrows_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    let many: Vec<_> = (0..20).map(|i| folder("C:\\Big", &format!("project {i:02}"))).collect();
    rig.disk.folder("C:\\Big", many);
    rig.disk
        .folder("C:\\", vec![folder("C:\\", "Big"), folder("C:\\", "Users")]);
    rig.go("C:\\Big");
    rig.click(("address-chevron", 1usize));
    assert_eq!(rig.role("Filter folders…"), Some(Role::TextInput));
    // The keyboard is in the filter box: typing narrows the list.
    rig.type_text("project 1");
    let items = rig.roles(Role::MenuItem);
    assert_eq!(items.len(), 10, "{items:?}");
    assert!(items.iter().all(|i| i.starts_with("project 1")));
    // It stays there, so a screen reader is told of the row that the arrows are on.
    rig.press("down");
    let told = rig.visual.update(|window, cx| {
        window.render_frame(cx);
        let rows = window.find_all_by_role(Role::MenuItem);
        let told = rows.iter().filter(|row| row.live() == Some(Live::Polite));
        told.map(|row| (row.label().map(str::to_owned), row.selected()))
            .collect::<Vec<_>>()
    });
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0].1, Some(true));
    rig.type_text("7");
    assert_eq!(rig.roles(Role::MenuItem), ["project 17"]);
    rig.type_text("zzz");
    assert!(rig.has("No matching folders"));
}

/// The keyboard goes to the files as after a path that was typed, or their keys would do nothing.
#[gpui_kit::test]
fn the_files_have_the_keyboard_once_a_folder_opened_from_the_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me\\Documents");
    let gone_to_files = |rig: &mut Rig| {
        let to_files = AddressBarEvent::FocusFiles { first: false };
        rig.events.take().contains(&to_files)
    };
    rig.click(("address-crumb", 2usize));
    assert_eq!((rig.path().as_str(), gone_to_files(&mut rig)), ("C:\\Users\\me", true));
    rig.click(("address-chevron", 1usize));
    rig.click(("address-flyout-item", 1usize));
    assert_eq!(
        (rig.path().as_str(), gone_to_files(&mut rig)),
        ("C:\\Users\\other", true)
    );
    rig.visual.update(|window, cx| {
        let back = window.find("address-back").bounds().center();
        window.pointer_down(back, MouseButton::Right, cx);
        window.pointer_up(back, MouseButton::Right, cx);
    });
    rig.settle();
    rig.click(("address-flyout-item", 0usize));
    assert_eq!((rig.path().as_str(), gone_to_files(&mut rig)), ("C:\\Users\\me", true));

    // Not out of the search box, when the folder was slow and somebody went on there.
    let gate = rig.disk.hold("C:\\Users");
    rig.click(("address-crumb", 1usize));
    rig.focus_search();
    drop(gate);
    rig.settle();
    assert_eq!((rig.path().as_str(), gone_to_files(&mut rig)), ("C:\\Users", false));
}

#[gpui_kit::test]
fn typing_a_path_offers_folders_and_tab_completes_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    rig.disk.on_resolve("C:\\Users\\other\\", "C:\\Users\\other", true);
    rig.disk.on_resolve("C:\\Users\\other", "C:\\Users\\other", true);
    // Ctrl+L: the whole path in the box, selected, the keyboard in it.
    rig.focus_address();
    assert!(rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
    assert_eq!(rig.address_text(), "C:\\Users\\me");
    assert_eq!(rig.role("Address"), Some(Role::TextInput));
    // Typing replaces the selection.
    rig.type_text("C:\\Users\\o");
    assert_eq!(rig.address_text(), "C:\\Users\\o");
    assert_eq!(rig.role("Path suggestions"), Some(Role::ListBox));
    assert_eq!(rig.roles(Role::ListBoxOption), ["other"]);
    // Tab takes it, a folder with a separator after it.
    rig.press("tab");
    assert_eq!(rig.address_text(), "C:\\Users\\other\\");
    // Enter opens what's typed, and the box closes.
    rig.press("enter");
    assert_eq!(rig.path(), "C:\\Users\\other");
    assert!(!rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
    assert!(rig.events().contains(&AddressBarEvent::FocusFiles { first: false }));
}

#[gpui_kit::test]
fn a_name_typed_without_its_folder_is_read_from_the_folder_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    let said: Rc<RefCell<Vec<String>>> = Rc::default();
    let sink = said.clone();
    rig.visual.update(|_, cx| {
        cx.subscribe(&rig.explorer, move |_, event: &ExplorerEvent, _| {
            if let ExplorerEvent::Notice(Notice::Message(message)) = event {
                sink.borrow_mut().push(message.clone());
            }
        })
        .detach();
    });
    rig.disk.on_resolve("C:\\Users\\me", "C:\\Users\\me", true);
    rig.disk.on_resolve("C:\\Users\\me\\..", "C:\\Users", true);
    rig.disk.on_resolve("C:\\Windows", "C:\\Windows", true);
    rig.disk.on_resolve("D:", "D:\\", true);
    for (typed, opens) in [
        ("me", "C:\\Users\\me"),
        ("..", "C:\\Users"),
        ("\\Windows", "C:\\Windows"),
        ("D:", "D:\\"),
    ] {
        rig.focus_address();
        rig.type_text(typed);
        rig.press("enter");
        assert_eq!(rig.path(), opens, "{typed}");
    }
    assert!(said.borrow().is_empty(), "{:?}", said.borrow());
    // What isn't there is named as it was typed, and the box stays for another try.
    rig.focus_address();
    rig.type_text("Acme");
    rig.press("enter");
    assert!(rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
    assert!(matches!(said.borrow().as_slice(), [message] if message.contains("“Acme”")));
}

#[gpui_kit::test]
fn a_web_address_opens_in_the_browser_only_when_it_is_typed_as_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_address();
    rig.type_text("example.com");
    rig.press("enter");
    assert_eq!(rig.visual.opened_url(), None);
    rig.press("escape");
    rig.focus_address();
    rig.type_text("HTTPS://example.com/a");
    rig.press("enter");
    assert_eq!(rig.visual.opened_url().as_deref(), Some("HTTPS://example.com/a"));
    assert!(!rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
    assert_eq!(rig.path(), "C:\\Users");
}

#[gpui_kit::test]
fn the_arrows_pick_a_suggestion_and_enter_opens_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    rig.focus_address();
    rig.type_text("C:\\Users\\me\\do");
    // Folders sorted as they came: Documents, Downloads.
    assert_eq!(rig.roles(Role::ListBoxOption), ["Documents", "Downloads"]);
    // Down goes to the first, Down again to the second, Up back; Down from the last wraps round.
    rig.press("down");
    rig.press("down");
    let told = |rig: &mut Rig, ix: usize| {
        let row = testing::by_id(&mut rig.visual, ("address-suggestion", ix));
        (row.selected(), row.live())
    };
    assert_eq!(told(&mut rig, 0), (Some(false), None));
    assert_eq!(told(&mut rig, 1), (Some(true), Some(Live::Polite)));
    rig.press("enter");
    assert_eq!(rig.path(), "C:\\Users\\me\\Downloads");
}

#[gpui_kit::test]
fn a_click_on_a_suggestion_opens_it_without_the_box_giving_up_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    rig.focus_address();
    rig.type_text("C:\\Users\\ot");
    rig.click(("address-suggestion", 0usize));
    assert_eq!(rig.path(), "C:\\Users\\other");
    assert!(!rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
}

/// Issue #184.
#[gpui_kit::test]
fn the_arrow_beside_the_box_opens_what_is_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    rig.disk.on_resolve("C:\\Users\\", "C:\\Users", true);
    assert!(!rig.has("Go to this address"), "there is nothing typed to go to");
    // What isn't there leaves the box open, with the keyboard in it.
    rig.focus_address();
    rig.type_text("Acme");
    rig.click("address-go");
    assert!(rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
    // Nor does a click on the arrow with another button close it.
    let arrow = testing::by_id(&mut rig.visual, "address-go").bounds().center();
    for button in [MouseButton::Right, MouseButton::Middle] {
        rig.visual.update(|window, cx| {
            window.pointer_down(arrow, button, cx);
            window.pointer_up(arrow, button, cx);
        });
        rig.settle();
        assert!(rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()), "{button:?}");
    }
    rig.type_text("!");
    assert_eq!(rig.address_text(), "Acme!");
    // It is the text that opens, not the suggestion that the pointer lit on its way.
    rig.press("escape");
    rig.focus_address();
    rig.type_text("C:\\Users\\");
    rig.press("down");
    let lit = testing::by_id(&mut rig.visual, ("address-suggestion", 0usize)).selected();
    assert_eq!(lit, Some(true));
    rig.click("address-go");
    assert_eq!(rig.path(), "C:\\Users");
    assert!(!rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
    assert!(rig.events().contains(&AddressBarEvent::FocusFiles { first: false }));
}

/// `C:\Users` with a folder whose name ends in an unpaired surrogate, beside `me` and `other`: the folder's path.
fn with_odd_folder(rig: &Rig) -> PathBuf {
    let odd = path_with_unit("C:\\Users\\a", 0xD800, "");
    let entry = with_details(
        RawEntry {
            name: odd.file_name().unwrap_or_default().to_os_string(),
            dir: true,
            ..Default::default()
        },
        Path::new("C:\\Users"),
    );
    rig.disk.folder(
        "C:\\Users",
        vec![entry, folder("C:\\Users", "me"), folder("C:\\Users", "other")],
    );
    // The fake files its folders by their paths as text.
    rig.disk.folder("C:\\Users\\a\u{FFFD}", vec![]);
    odd
}

/// Whether the folder shown is `folder`, every unit of it.
fn shows(rig: &mut Rig, folder: &Path) -> bool {
    rig.explorer
        .read_with(&rig.visual, |e, _| *e.current_location() == Location::from_path(folder))
}

#[gpui_kit::test]
fn a_folder_whose_name_is_not_valid_unicode_opens_from_a_crumbs_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    let odd = with_odd_folder(&rig);
    rig.click(("address-chevron", 1usize));
    assert_eq!(rig.roles(Role::MenuItem), ["a\u{FFFD}", "me", "other"]);
    rig.click(("address-flyout-item", 0usize));
    assert!(shows(&mut rig, &odd), "the menu opened the folder itself");
}

#[gpui_kit::test]
fn a_folder_whose_name_is_not_valid_unicode_opens_from_a_suggestion(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    let odd = with_odd_folder(&rig);
    rig.focus_address();
    rig.type_text("C:\\Users\\a");
    assert_eq!(
        rig.roles(Role::ListBoxOption).first().map(String::as_str),
        Some("a\u{FFFD}")
    );
    rig.click(("address-suggestion", 0usize));
    assert!(shows(&mut rig, &odd), "the suggestion opened the folder itself");
}

#[gpui_kit::test]
fn up_from_nothing_goes_to_the_last_suggestion_and_down_from_the_last_wraps(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    rig.focus_address();
    rig.type_text("C:\\Users\\me\\do");
    assert_eq!(rig.roles(Role::ListBoxOption), ["Documents", "Downloads"]);
    let selected = |rig: &mut Rig, ix: usize| {
        rig.visual
            .update(|window, _| window.find(("address-suggestion", ix)).selected())
    };
    rig.press("up");
    assert_eq!(selected(&mut rig, 1), Some(true));
    rig.press("down");
    assert_eq!(selected(&mut rig, 0), Some(true));
    // Typing again forgets the highlight.
    rig.type_text("w");
    assert_ne!(selected(&mut rig, 0), Some(true));
}

#[gpui_kit::test]
fn the_copied_path_is_offered_above_the_suggestions_until_something_is_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\other");
    rig.disk
        .on_resolve("C:\\Users\\readme.txt", "C:\\Users\\readme.txt", false);
    rig.board.put(Clip::Path("C:\\Users\\readme.txt".into()));
    rig.focus_address();
    assert_eq!(rig.roles(Role::ListBoxOption), ["Go to copied path", "other"]);
    let said = rig.visual.update(|window, _| {
        let row = window.find(("address-suggestion", 0usize));
        row.description().map(str::to_string)
    });
    assert_eq!(said.as_deref(), Some("C:\\Users\\readme.txt"));
    rig.type_text("C:\\Users\\o");
    assert_eq!(rig.roles(Role::ListBoxOption), ["other"]);
    rig.press("escape");
    // A click opens what the row says, whatever was copied since: a file's folder, with the file selected.
    rig.focus_address();
    rig.board.put(Clip::Path("C:\\Windows".into()));
    rig.click(("address-suggestion", 0usize));
    assert_eq!(rig.path(), "C:\\Users");
    let selected = rig.explorer.read_with(&rig.visual, |e, _| e.selected_paths());
    assert_eq!(selected, [Path::new("C:\\Users\\readme.txt")]);
    assert!(!rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
}

#[gpui_kit::test]
fn tab_completes_the_path_in_the_box_before_the_copied_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    rig.board.put(Clip::Path("C:\\Users\\other".into()));
    rig.focus_address();
    rig.press("tab");
    assert_eq!(rig.address_text(), "C:\\Users\\me\\");
    rig.press("escape");
    // Once the arrows are on the copied path, Tab takes it as it is: it may be a file's.
    rig.focus_address();
    rig.press("down");
    rig.press("tab");
    assert_eq!(rig.address_text(), "C:\\Users\\other");
}

#[gpui_kit::test]
fn the_highlight_stays_on_its_suggestion_when_a_path_is_copied_meanwhile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\other");
    rig.focus_address();
    rig.press("down");
    assert_eq!(rig.roles(Role::ListBoxOption), ["other"]);
    rig.board.put(Clip::Path("C:\\Windows".into()));
    rig.visual.executor().advance_clock(Duration::from_secs(1));
    rig.settle();
    assert_eq!(rig.roles(Role::ListBoxOption), ["Go to copied path", "other"]);
    let selected = |rig: &mut Rig, ix: usize| {
        rig.visual
            .update(|window, _| window.find(("address-suggestion", ix)).selected())
    };
    assert_eq!(selected(&mut rig, 0), Some(false));
    assert_eq!(selected(&mut rig, 1), Some(true));
}

#[gpui_kit::test]
fn the_key_for_the_copied_path_closes_the_box_only_when_there_is_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    rig.disk.on_resolve("C:\\Windows", "C:\\Windows", true);
    rig.focus_address();
    rig.visual.dispatch_action(actions::GoToCopied);
    rig.settle();
    assert!(rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
    rig.board.put(Clip::Path("C:\\Windows".into()));
    rig.visual.dispatch_action(actions::GoToCopied);
    rig.settle();
    assert_eq!(rig.path(), "C:\\Windows");
    assert!(!rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
}

#[gpui_kit::test]
fn a_name_typed_with_a_typo_is_still_offered(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    rig.focus_address();
    rig.type_text("C:\\Users\\me\\Dowloads");
    assert_eq!(rig.roles(Role::ListBoxOption), ["Downloads"]);
}

#[gpui_kit::test]
fn escape_gives_up_and_the_crumbs_come_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    // A click on the empty part of the bar types a path.
    rig.click("address-type");
    assert!(rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
    assert!(rig.explorer.read_with(&rig.visual, |e, _| e.editing_address));
    rig.press("escape");
    assert!(!rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
    assert!(!rig.explorer.read_with(&rig.visual, |e, _| e.editing_address));
    assert_eq!(rig.path(), "C:\\Users\\me", "nothing was opened");
    assert!(rig.has("Documents") || rig.has("me"), "the crumbs are back");
    assert!(rig.events().contains(&AddressBarEvent::FocusFiles { first: false }));
}

#[gpui_kit::test]
fn the_explorer_asking_for_a_path_opens_the_box_and_a_navigation_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    // Ctrl+L, F4 and Ctrl+D just set the explorer's flag: the bar follows.
    rig.visual.update(|_, cx| {
        rig.explorer.update(cx, |e, cx| {
            e.editing_address = true;
            cx.notify();
        });
    });
    rig.settle();
    assert!(rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
    // Anything that changes the folder ends it.
    rig.go("C:\\Users");
    assert!(!rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
}

#[gpui_kit::test]
fn the_search_box_filters_as_you_type_and_tells_the_find_part_the_rest(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    assert_eq!(rig.role("Search Users and its subfolders."), Some(Role::TextInput));
    rig.focus_search();
    rig.type_text("read");
    // The folder is filtered straight away, by the explorer.
    assert_eq!(rig.filter(), "read");
    let rows = rig.explorer.read_with(&rig.visual, |e, _| {
        e.active_tab()
            .map(|t| t.rows.iter().map(|r| r.name.clone()).collect::<Vec<_>>())
            .unwrap_or_default()
    });
    assert_eq!(rows, ["readme.txt"]);
    // After a pause the explorer is asked whether the index answers at once; here it doesn't (instant search
    // isn't known to be on), so nothing is searched.
    rig.visual.executor().advance_clock(Duration::from_millis(150));
    rig.settle();
    assert_eq!(rig.disk.finds(), Vec::<explorer::fake::FindCall>::new());
    // Enter searches the subfolders too.
    rig.press("enter");
    assert!(
        rig.events()
            .contains(&AddressBarEvent::RunFind { query: "read".into() })
    );
    // The clear button empties the filter and says so.
    assert_eq!(rig.role("Clear search"), Some(Role::Button));
    rig.click("address-search-clear");
    assert_eq!(rig.filter(), "");
    assert!(rig.events().contains(&AddressBarEvent::ClearFind));
}

#[gpui_kit::test]
fn a_filter_typed_on_a_chinese_keyboard_means_what_it_would_in_ascii_and_the_box_keeps_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_search();
    // The full-width colon and semicolon of a Chinese input method, after a filter's key.
    rig.type_text("ext：txt；md");
    assert_eq!(rig.filter(), "ext:txt;md", "the folder is filtered by what it means");
    assert_eq!(
        rig.search_text(),
        "ext：txt；md",
        "and the box still holds what was typed"
    );
    // Enter searches for what it means too.
    rig.press("enter");
    assert!(rig.events().contains(&AddressBarEvent::RunFind {
        query: "ext:txt;md".into()
    }));
    // A label by its color's Chinese name is the label called Red.
    rig.click("address-search-clear");
    rig.focus_search();
    rig.type_text("label：红色");
    assert_eq!(rig.filter(), "label:Red");
    assert_eq!(rig.search_text(), "label：红色");
}

#[gpui_kit::test]
fn escape_clears_the_search_and_the_next_one_is_the_windows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_search();
    rig.type_text("zip");
    assert!(!rig.passes_on("escape"));
    assert_eq!((rig.search_text(), rig.filter()), (String::new(), String::new()));
    assert_eq!(rig.events(), [AddressBarEvent::ClearFind]);
    assert!(rig.in_search(), "the box keeps the keyboard");
    assert!(rig.passes_on("escape"));
    assert_eq!(rig.events(), [AddressBarEvent::ClearFind], "there was nothing to clear");
}

/// Ctrl+F or F3 pressed by mistake: Escape undoes that, and only the next one is the window's (#44).
#[gpui_kit::test]
fn escape_in_a_box_nothing_was_typed_in_goes_back_to_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    let back = || AddressBarEvent::FocusFiles { first: false };
    rig.focus_search();
    assert!(rig.hints());
    assert!(!rig.passes_on("escape"));
    assert_eq!(rig.events(), [back()]);
    assert!(!rig.hints());

    // Something typed and deleted again is nothing typed.
    rig.focus_search();
    rig.type_text("z");
    rig.press("backspace");
    assert!(!rig.passes_on("escape"));
    assert_eq!(rig.events(), [back(), back()]);
}

#[gpui_kit::test]
fn escape_clears_results_shown_with_nothing_in_the_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    // Flat view: a search with nothing to match.
    rig.visual
        .update(|_, cx| rig.explorer.update(cx, |e, cx| e.toggle_flat_view(cx).detach()));
    rig.settle();
    assert_eq!(rig.filter(), "");
    rig.focus_search();
    assert!(!rig.passes_on("escape"));
    assert_eq!(rig.events(), [AddressBarEvent::ClearFind]);
}

#[gpui_kit::test]
fn erasing_what_narrowed_the_flat_view_keeps_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.visual
        .update(|_, cx| rig.explorer.update(cx, |e, cx| e.toggle_flat_view(cx).detach()));
    rig.settle();
    rig.focus_search();
    rig.type_text("zip");
    let shown = |rig: &Rig| {
        rig.explorer
            .read_with(&rig.visual, |e, _| e.active_tab().map(|tab| tab.rows.len()))
    };
    assert_eq!(shown(&rig), Some(1));
    for _ in 0..3 {
        rig.press("backspace");
    }
    assert_eq!(rig.search_text(), "");
    assert_eq!(rig.events(), []);
    assert_eq!(shown(&rig), Some(3), "every file below the folder");
}

#[gpui_kit::test]
fn escape_never_leaves_the_box_while_an_input_method_composes(cx: &mut TestAppContext) {
    use gpui_kit::EntityInputHandler as _;
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_search();
    let search = rig.search();
    rig.visual.update(|window, cx| {
        search.update(cx, |input, cx| {
            input.replace_and_mark_text_in_range(None, "にほん", None, window, cx);
        });
    });
    rig.settle();
    assert_eq!(rig.filter(), "", "nothing is searched for until it is accepted");
    assert!(!rig.passes_on("escape"));
    assert_eq!(rig.search_text(), "");
}

#[gpui_kit::test]
fn hints_that_escape_shut_open_again_only_when_the_box_is_asked_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    let clear = |rig: &mut Rig| {
        rig.type_text("zip");
        rig.press("escape");
        assert!(!rig.hints(), "they would be over the files that came back");
    };
    rig.focus_search();
    assert!(rig.hints());
    clear(&mut rig);
    // With no hints to step through, Down goes to the files.
    rig.press("down");
    assert!(rig.events().contains(&AddressBarEvent::FocusFiles { first: true }));

    // Another window in front and this one again, as after minimizing, is not asking.
    rig.visual.deactivate_window();
    rig.settle();
    rig.visual.update(|window, _| window.activate_window());
    rig.settle();
    assert!(rig.in_search());
    assert!(!rig.hints());

    // Ctrl+F is.
    rig.focus_search();
    assert!(rig.hints());
    // So is a click in the box,
    clear(&mut rig);
    rig.click("address-search");
    assert!(rig.hints());
    // typing,
    clear(&mut rig);
    rig.type_text("z");
    rig.press("backspace");
    assert!(rig.hints());
    // and coming back to it from elsewhere.
    clear(&mut rig);
    rig.focus_address();
    let search = rig.search();
    rig.visual
        .update(|window, cx| search.update(cx, |input, cx| input.focus(window, cx)));
    rig.settle();
    assert!(rig.hints());
}

/// Bug: with a long name the words ended in the middle of a letter, and where the word for "search" comes last the box
/// said only the name.
#[gpui_kit::test]
fn the_search_box_says_what_it_searches_in_the_room_it_has(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    let long = "Invoices and receipts";
    rig.disk
        .folder("C:\\", vec![folder("C:\\", long), folder("C:\\", "Users")]);
    rig.disk.folder(&format!("C:\\{long}"), Vec::new());
    let says = |rig: &mut Rig| {
        rig.settle();
        rig.visual.update(|window, cx| {
            window.render_frame(cx);
            let bar = rig.bar.read(cx);
            let (_, width) = bar.find_was_open.expect("it is drawn");
            // The room that is reckoned with is the one that the words have.
            let own = bar.search.read(cx).input_bounds().size.width;
            let clears = bar.seen.tab_state.has_find;
            let room = words_room(width, window.rem_size(), bar.find_focused || clears, clears);
            assert!((own - room).abs() < px(1.), "{own} {room}");
            assert!(width_at(theme::size::SM, &bar.placeholder, window) <= own);
            bar.placeholder.replace(['\u{2068}', '\u{2069}'], "")
        })
    };
    assert_eq!(says(&mut rig), "Search me");
    rig.go(&format!("C:\\{long}"));
    let closed = says(&mut rig);
    assert!(closed.starts_with("Search Inv") && closed.ends_with('…'), "{closed}");
    // More of it shows while it is typed in.
    rig.click("address-search");
    let open = says(&mut rig);
    assert!(open.len() > closed.len(), "{open}");
    rig.press("escape");
    // The flat view is left by the button at the box's end.
    let flat = rig.explorer.update(&mut rig.visual, Explorer::toggle_flat_view);
    rig.visual.foreground_executor().block_test(flat);
    assert!(says(&mut rig).ends_with('…'));
    let whole = rig.explorer.update(&mut rig.visual, Explorer::toggle_flat_view);
    rig.visual.foreground_executor().block_test(whole);
    let in_german = glint_model::i18n::speaking(Language::De, || {
        rig.resize(1000.);
        says(&mut rig)
    });
    assert!(
        in_german.starts_with("In") && in_german.ends_with("… durchsuchen"),
        "{in_german}"
    );
}

#[gpui_kit::test]
fn undo_and_redo_in_the_search_box_are_about_what_is_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_search();
    rig.type_text("zip");
    rig.press("ctrl-z");
    assert_eq!(rig.filter(), "");
    rig.press("ctrl-y");
    assert_eq!(rig.filter(), "zip");
    // Not a key of the box, and not one of the files' while the keyboard is here.
    let bound = rig.visual.update(|window, cx| {
        let keys = [Keystroke::parse("ctrl-shift-z").unwrap()];
        let bindings = cx.key_bindings();
        let (bound, _) = bindings.borrow().bindings_for_input(&keys, &window.context_stack());
        bound.len()
    });
    assert_eq!(bound, 0);
}

#[gpui_kit::test]
fn down_in_the_search_box_hands_the_keyboard_to_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_search();
    rig.type_text("zip");
    rig.press("down");
    assert_eq!(rig.events(), [AddressBarEvent::FocusFiles { first: true }]);
}

/// The switches at the end of the search box, in their order.
const SWITCHES: [&str; 3] = ["address-search-case", "address-search-word", "address-search-regex"];

/// Bug: the box closed once Tab had left its words, and the switch Tab had come to went with it.
#[gpui_kit::test]
fn tab_goes_through_the_switches_of_an_empty_search_box_and_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // With settings, which hold what a switch flips.
    let mut rig = rig_with_history(cx, "C:\\Users", &[]);
    rig.focus_search();
    for switch in SWITCHES {
        rig.press("tab");
        let on = testing::by_id(&mut rig.visual, switch);
        assert!(on.has_keyboard() && on.in_sight(), "{switch}");
    }
    assert!(!rig.hints(), "they belong to the words");

    // A key flips it there, and searches for nothing.
    for (key, is_on) in [("space", true), ("enter", false)] {
        rig.press(key);
        let last = testing::by_id(&mut rig.visual, SWITCHES[2]);
        assert_eq!((last.checked(), last.has_keyboard()), (Some(is_on), true), "{key}");
    }
    assert_eq!(rig.events(), []);

    for _ in SWITCHES {
        rig.press("shift-tab");
    }
    assert!(rig.in_search() && rig.hints(), "back in the words");
    // Past the last of them the box closes.
    for _ in 0..=SWITCHES.len() {
        rig.press("tab");
    }
    assert!(!rig.in_search());
    assert!(!testing::has_id(&mut rig.visual, SWITCHES[0]));
    assert!(rig.visual.update(|window, cx| window.focused(cx)).is_some());
}

/// As in its words: what is typed goes first, and from an empty box the files get the keyboard back.
#[gpui_kit::test]
fn escape_on_a_switch_of_the_search_box_is_the_boxs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_search();
    rig.type_text("me");
    rig.press("tab");
    assert!(testing::by_id(&mut rig.visual, SWITCHES[0]).has_keyboard());
    assert!(!rig.passes_on("escape"));
    assert_eq!((rig.search_text(), rig.filter()), (String::new(), String::new()));
    assert!(testing::by_id(&mut rig.visual, SWITCHES[0]).has_keyboard());
    assert!(!rig.passes_on("escape"), "it would minimize the window");
    let back = AddressBarEvent::FocusFiles { first: false };
    assert_eq!(rig.events(), [AddressBarEvent::ClearFind, back]);
    // The hints weren't shut by it.
    rig.press("shift-tab");
    assert!(rig.in_search() && rig.hints());
}

#[gpui_kit::test]
fn an_empty_focused_search_box_offers_its_filters_and_a_click_types_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_search();
    assert_eq!(rig.role("Search filters"), Some(Role::Group));
    assert_eq!(rig.role("ext:pdf"), Some(Role::Button));
    rig.click(("address-offer", 0usize));
    assert_eq!(rig.filter(), "ext:");
}

/// It ran out of the panel at its end, where nothing said that there was more.
#[gpui_kit::test]
fn a_hint_too_long_for_the_panel_goes_on_below_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_search();
    let [files_only, taken] = rig.visual.update(|window, cx| {
        window.render_frame(cx);
        [5usize, 8].map(|i| window.find(("address-offer", i)).bounds().size.height)
    });
    assert!(taken > files_only, "{taken} over {files_only}");
}

#[gpui_kit::test]
fn plain_words_read_as_filters_are_offered_under_the_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_search();
    rig.type_text("pdfs from last week");
    let plain = rig.bar.read_with(&rig.visual, |bar, _| bar.plain.clone());
    let plain = plain.expect("the words read as filters");
    assert!(plain.query.contains("ext:pdf"));
    // Tab takes them into the box.
    rig.press("tab");
    assert_eq!(rig.filter(), plain.query);
}

#[gpui_kit::test]
fn a_narrow_bar_folds_the_first_folders_into_a_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let deep =
        "C:\\Users\\me\\Documents\\an extremely long folder name to fill the bar\\and another very long name here";
    let mut rig = rig(cx, false, 700., "C:\\Users");
    let mut path = String::from("C:\\Users");
    for part in deep.split('\\').skip(2) {
        let parent = path.clone();
        rig.disk.folder(&parent, vec![folder(&parent, part)]);
        path = format!("{parent}\\{part}");
        rig.disk.folder(&path, vec![]);
    }
    rig.go(&path);
    // Everything that doesn't fit has gone into the "…" menu: the last folder is still there.
    assert!(rig.has("Folders above"), "something was folded");
    assert!(rig.has("and another very long name here"));
    rig.click("address-folded");
    let folded = rig.roles(Role::MenuItem);
    assert!(folded.iter().any(|name| name == "Local Disk (C:)"), "{folded:?}");
    assert!(!folded.iter().any(|name| name == "and another very long name here"));
    // Choosing one goes there.
    rig.click(("address-flyout-item", 0usize));
    assert_eq!(rig.path(), "C:\\");
}

/// The crumbs are folded for the room the bar has in the frame that draws them: going on down a path, and when the
/// bar is given another width at once (a pane opens beside it, the search box takes its room). Folded for the room
/// of the frame before, that frame showed a name cut at its start, or a gap where one was to come back.
#[gpui_kit::test]
fn the_crumbs_are_folded_for_the_room_of_the_frame_that_draws_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let mut rig = rig(cx, rtl, 1100., "C:\\Users");
        let mut path = String::from("C:\\Users");
        for part in [
            "me",
            "Documents",
            "a long folder name to fill the bar",
            "another long name here",
            "in",
        ] {
            let parent = path.clone();
            rig.disk.folder(&parent, vec![folder(&parent, part)]);
            path = format!("{parent}\\{part}");
            rig.disk.folder(&path, vec![]);
        }
        let above = path.rsplit_once('\\').expect("a folder above").0.to_string();
        rig.go(&above);
        let folded = rig.first_crumb(rtl);
        assert!(folded > 0, "rtl {rtl}: the path folds");
        // One more folder at the end, and one more gives way to it.
        rig.go(&path);
        let deeper = rig.first_crumb(rtl);
        assert!(deeper > folded, "rtl {rtl}: {deeper} after {folded}");
        // A narrower bar: the one frame drawn since has more of them in the "…", and none cut.
        rig.resize(600.);
        let narrower = rig.first_crumb(rtl);
        assert!(narrower > deeper, "rtl {rtl}: {narrower} after {deeper}");
        // As wide as it was: those with room are back in that frame, with no gap before them.
        rig.resize(1100.);
        assert_eq!(rig.first_crumb(rtl), deeper, "rtl {rtl}");
        // The search box takes its room from the bar as it gets the keyboard, and gives it back.
        rig.visual
            .update(|window, cx| rig.bar.update(cx, |bar, cx| bar.focus_search(window, cx)));
        let beside_search = rig.first_crumb(rtl);
        assert!(beside_search >= deeper, "rtl {rtl}: {beside_search} after {deeper}");
        rig.settle();
        assert_eq!(
            rig.first_crumb(rtl),
            beside_search,
            "rtl {rtl}: the frames after show the same"
        );
        // To a path with nothing to fold, where the "…" goes, and back to one that folds.
        rig.go("C:\\Users");
        assert_eq!(rig.first_crumb(rtl), 0, "rtl {rtl}");
        assert!(
            rig.visual
                .update(|window, _| window.try_find("address-folded").is_none())
        );
        rig.go(&above);
        assert!(rig.first_crumb(rtl) > 0, "rtl {rtl}");
        testing::set_rtl(false);
    }
}

/// The name of the folder you are in is cut at its end, where it has no room: its start is what says which one it is.
#[gpui_kit::test]
fn the_folder_shown_begins_where_the_crumbs_do_when_it_is_wider_than_they_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let mut rig = rig(cx, rtl, 420., "C:\\Users");
        let name = "a folder whose name is far too long for so narrow a bar";
        rig.disk.folder("C:\\Users", vec![folder("C:\\Users", name)]);
        rig.disk.folder(&format!("C:\\Users\\{name}"), vec![]);
        rig.go(&format!("C:\\Users\\{name}"));
        rig.settle();
        let row = testing::bounds_of(&mut rig.visual, "address-crumbs");
        let shown = testing::by_id(&mut rig.visual, ("address-crumb", 2usize)).bounds();
        assert!(
            shown.left() >= row.left() - px(0.5) && shown.right() <= row.right() + px(0.5),
            "rtl {rtl}: {shown:?} in {row:?}"
        );
        testing::set_rtl(false);
    }
}

#[gpui_kit::test]
fn the_panes_button_shows_for_several_panes_and_its_menu_lays_them_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    assert!(!rig.has("Arrange the panes"));
    rig.visual.update(|_, cx| {
        rig.explorer.update(cx, |e, cx| {
            for _ in 0..2 {
                e.tile_folder(Location::parse("C:\\"), &Spot::Edge(Side::End), cx);
            }
        });
    });
    rig.settle();
    rig.click("address-panes");
    for row in [
        "Side by side",
        "One above the other",
        "Grid",
        "Zoom this pane",
        "Pin group",
        "Ungroup",
    ] {
        assert!(rig.has(row), "{row}");
    }
    assert!(!rig.has("Even out the panes"), "they are even");
    testing::click_label(&mut rig.visual, "One above the other");
    let now = |rig: &Rig| rig.explorer.read_with(&rig.visual, |e, _| e.mosaic().arrangement());
    assert_eq!(now(&rig), Some(Arrangement::Rows));
    assert!(!rig.has("Ungroup"), "the menu is gone");
    rig.click("address-panes");
    testing::click_label(&mut rig.visual, "Zoom this pane");
    rig.click("address-panes");
    assert!(rig.has("Show all the panes"));
    testing::click_label(&mut rig.visual, "Ungroup");
    assert!(!rig.has("Arrange the panes"), "one pane");
}

#[gpui_kit::test]
fn the_icons_the_bar_draws_are_embedded(_cx: &mut TestAppContext) {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    // A missing icon draws nothing and says nothing, so each is checked here, beside kit.rs's own
    // list.
    for name in [
        IconName::ArrowLeft,
        IconName::ArrowRight,
        IconName::ArrowUp,
        IconName::Check,
        IconName::ChevronLeft,
        IconName::ChevronRight,
        IconName::Clock,
        IconName::Cloud,
        IconName::Copy,
        IconName::Ellipsis,
        IconName::File,
        IconName::FileArchive,
        IconName::Folder,
        IconName::FolderInput,
        IconName::Images,
        IconName::LoaderCircle,
        IconName::Monitor,
        IconName::PanelLeft,
        IconName::PanelRight,
        IconName::RotateCw,
        IconName::Search,
        IconName::Trash,
        IconName::X,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

#[gpui_kit::test]
fn an_arabic_name_is_a_crumb_a_suggestion_and_a_menu_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk_path = "C:\\ملفات";
    let mut rig = rig(cx, false, 900., "C:\\");
    rig.disk.folder(
        "C:\\",
        vec![
            folder("C:\\", "ملفات"),
            folder("C:\\", "Users"),
            folder("C:\\", "Windows"),
        ],
    );
    rig.disk.folder(disk_path, vec![folder(disk_path, "التقارير")]);
    rig.disk.folder("C:\\ملفات\\التقارير", vec![]);
    rig.go("C:\\ملفات\\التقارير");
    // The crumb's name is the file's, without the layout-only isolates.
    assert_eq!(rig.role("ملفات"), Some(Role::Button));
    assert_eq!(rig.role("التقارير"), Some(Role::Button));
    rig.click(("address-chevron", 1usize));
    assert_eq!(rig.roles(Role::MenuItem), ["التقارير"]);
    rig.press("escape");
    rig.focus_address();
    rig.type_text("C:\\ملفات\\الت");
    assert_eq!(rig.roles(Role::ListBoxOption), ["التقارير"]);
}

#[gpui_kit::test]
fn the_arabic_interface_mirrors_the_bar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, true, 900., "C:\\Users\\me");
    // Back is to the right of Forward, the path reads from the right, and the search box is at the far left.
    assert!(rig.x("Back (Alt+Left)") > rig.x("Forward (Alt+Right)"));
    let this_pc = t!("This PC").to_string();
    assert!(rig.x(&this_pc) > rig.x("Users"));
    assert!(rig.x("Users") > rig.x("me"));
    let search = rig.x("Search me and its subfolders.");
    assert!(
        search < rig.x("Users"),
        "the search box is at the end, which is the left"
    );
    // The menu opens, and still names everything.
    rig.click(("address-chevron", 1usize));
    assert_eq!(rig.roles(Role::MenuItem), ["me", "other", "backup.zip"]);
    rig.press("escape");
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_narrow_arabic_bar_folds_the_first_folders_at_the_right(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, true, 700., "C:\\Users");
    let mut path = String::from("C:\\Users");
    for part in ["اسم مجلد طويل جدا ليملأ الشريط", "واسم آخر طويل جدا أيضا هنا"]
    {
        let parent = path.clone();
        rig.disk.folder(&parent, vec![folder(&parent, part)]);
        path = format!("{parent}\\{part}");
        rig.disk.folder(&path, vec![]);
    }
    rig.go(&path);
    assert!(rig.has("Folders above"), "the first folders were folded away");
    assert!(rig.has("واسم آخر طويل جدا أيضا هنا"));
    rig.click("address-folded");
    assert_eq!(
        rig.roles(Role::MenuItem).first().map(String::as_str),
        Some("Local Disk (C:)")
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_drive_or_known_folder_is_offered_while_no_folder_is_typed_yet(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_address();
    rig.type_text("loc");
    assert_eq!(rig.roles(Role::ListBoxOption), ["Local Disk (C:)"]);
    // The drive's file system sits at the end of the row; Tab completes to the drive.
    rig.press("tab");
    assert_eq!(rig.address_text(), "C:\\");
}

#[gpui_kit::test]
fn the_box_starts_with_the_places_by_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "");
    rig.focus_address();
    assert_eq!(rig.address_text(), "This PC");
    // Nothing offered for "This PC"; Enter goes there (it is where we are).
    assert_eq!(rig.roles(Role::ListBoxOption), Vec::<String>::new());
    rig.press("escape");
    rig.go("shell:Recent");
    rig.focus_address();
    assert_eq!(rig.address_text(), "Recent");
}

#[gpui_kit::test]
fn tab_with_nothing_to_complete_does_not_type_a_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_address();
    rig.type_text("C:\\Nowhere\\x");
    assert_eq!(rig.roles(Role::ListBoxOption), Vec::<String>::new());
    rig.press("tab");
    assert_eq!(rig.address_text(), "C:\\Nowhere\\x");
}

#[gpui_kit::test]
fn the_box_closes_when_the_keyboard_goes_elsewhere(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.focus_address();
    assert!(rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
    // Ctrl+F: the keyboard goes to the search box and the path box gives up.
    rig.focus_search();
    assert!(!rig.bar.read_with(&rig.visual, |bar, _| bar.is_editing()));
    assert!(!rig.explorer.read_with(&rig.visual, |e, _| e.editing_address));
    // The window's keys still work: the keyboard stayed inside the bar's tree after the box went.
    rig.focus_address();
    rig.press("escape");
    let focused = rig.visual.update(|window, cx| window.focused(cx).is_some());
    assert!(focused, "something has the keyboard");
}

#[gpui_kit::test]
fn escape_in_a_menu_gives_the_keyboard_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    rig.focus_search();
    rig.click(("address-chevron", 1usize));
    assert_ne!(rig.roles(Role::MenuItem), Vec::<String>::new());
    rig.press("escape");
    assert_eq!(rig.roles(Role::MenuItem), Vec::<String>::new());
    // The keyboard went back to the chevron that opened the menu (the button has it once pressed), inside the bar.
    let in_bar = rig
        .visual
        .update(|window, cx| rig.bar.read(cx).focus.contains_focused(window, cx));
    assert!(in_bar);
}

#[gpui_kit::test]
fn a_middle_click_opens_a_crumb_in_a_new_tab_and_stays(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    let tabs = |rig: &mut Rig| rig.explorer.read_with(&rig.visual, |e, _| e.panes()[0].tabs.len());
    assert_eq!(tabs(&mut rig), 1);
    let at = rig.element("Users").expect("the crumb").bounds().center();
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.pointer_down(at, MouseButton::Middle, cx);
        window.pointer_up(at, MouseButton::Middle, cx);
    });
    rig.settle();
    assert_eq!(tabs(&mut rig), 2);
    assert_eq!(rig.path(), "C:\\Users\\me", "you stay where you are");
}

#[gpui_kit::test]
fn a_crumb_pulled_away_leaves_the_press_to_its_drag_and_a_release_forgets_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    let pressed = |rig: &mut Rig| {
        rig.bar.read_with(&rig.visual, |bar, _| {
            bar.crumb_press.as_ref().map(|(path, _)| path.clone())
        })
    };
    let started = || crate::components::file_list::pointer::STARTED.with(RefCell::take);
    started();
    let at = rig.element("Users").expect("the crumb").bounds().center();
    assert!(testing::drags_out(&mut rig.visual, at));
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.pointer_down(at, MouseButton::Left, cx);
    });
    assert_eq!(pressed(&mut rig).as_deref(), Some(Path::new("C:\\Users")));
    // A small move is still a click in the making.
    rig.visual
        .update(|window, cx| window.pointer_move(at + point(px(2.), px(0.)), Some(MouseButton::Left), cx));
    assert!(pressed(&mut rig).is_some());
    assert!(started().is_empty(), "not yet");
    // Far enough, the drag starts and the press is spent.
    rig.visual
        .update(|window, cx| window.pointer_move(at + point(px(30.), px(0.)), Some(MouseButton::Left), cx));
    assert_eq!(pressed(&mut rig), None);
    let dragged: Vec<Vec<PathBuf>> = started().into_iter().map(|(paths, _)| paths).collect();
    assert_eq!(dragged, [vec![PathBuf::from("C:\\Users")]]);
    // A release forgets a press that wasn't pulled away.
    rig.visual.update(|window, cx| {
        window.pointer_down(at, MouseButton::Left, cx);
        window.pointer_up(at, MouseButton::Left, cx);
    });
    assert_eq!(pressed(&mut rig), None);
}

#[gpui_kit::test]
fn a_crumb_dragged_out_reads_its_tab_again_once_its_folder_may_have_moved(cx: &mut TestAppContext) {
    use crate::platform::dragdrop::{DragEnd, DropEffect};
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    let (bar, explorer, disk) = (rig.bar.clone(), rig.explorer.clone(), rig.disk.clone());
    let tab = rig.visual.update(|_, cx| explorer.read(cx).active_tab_id());
    let mut read_after = |ended| {
        let before = disk.listed().len();
        rig.visual
            .update(|window, cx| bar.update(cx, |bar, cx| bar.crumb_drag_ended(tab, Ok(ended), window, cx)));
        rig.visual.run_until_parked();
        disk.listed().split_off(before)
    };
    // A move into a folder on the same drive comes back as no effect.
    assert_eq!(read_after(DragEnd::Dropped(DropEffect::None)), ["C:\\Users\\me"]);
    assert_eq!(read_after(DragEnd::Dropped(DropEffect::Move)), ["C:\\Users\\me"]);
    assert_eq!(read_after(DragEnd::Dropped(DropEffect::Copy)), Vec::<String>::new());
    assert_eq!(read_after(DragEnd::Released), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_crumb_drag_that_fails_says_so(cx: &mut TestAppContext) {
    use crate::platform::dragdrop::DragError;
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    let (bar, explorer) = (rig.bar.clone(), rig.explorer.clone());
    let tab = rig.visual.update(|_, cx| explorer.read(cx).active_tab_id());
    let notices = |visual: &mut VisualTestContext| visual.update(|window, cx| window.notifications(cx).len());
    assert_eq!(notices(&mut rig.visual), 0);
    rig.visual.update(|window, cx| {
        bar.update(cx, |bar, cx| {
            bar.crumb_drag_ended(tab, Err(DragError::NoWindow), window, cx);
        });
    });
    assert_eq!(notices(&mut rig.visual), 1);
}

#[gpui_kit::test]
fn the_copy_button_puts_the_folders_path_on_the_clipboard_and_shows_a_check(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    // The button shows when the pointer is over the bar.
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.hover("address-crumb-bar", cx);
    });
    rig.settle();
    rig.click("address-copy");
    let copied = rig
        .visual
        .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some("C:\\Users\\me"));
    assert!(rig.bar.read_with(&rig.visual, |bar, _| bar.copied));
    // It goes back after a moment.
    rig.visual.executor().advance_clock(Duration::from_millis(1500));
    rig.settle();
    assert!(!rig.bar.read_with(&rig.visual, |bar, _| bar.copied));
    // With the clipboard held by another program, nothing is copied and a notice says so.
    let _held = testing::held_clipboard(&mut rig.visual, "before");
    rig.click("address-copy");
    assert_eq!(testing::clipboard_text(&mut rig.visual).as_deref(), Some("before"));
    assert!(!rig.bar.read_with(&rig.visual, |bar, _| bar.copied), "no check");
    assert!(testing::take_down_not_copied(&mut rig.visual));
}

#[gpui_kit::test]
fn this_pc_has_no_copy_button(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "");
    assert!(!rig.has("Copy folder path"));
    assert_eq!(rig.role("This PC"), Some(Role::Button));
    assert!(rig.has("Drives and places"));
}

impl Rig {
    /// Sends one of the drop target's events to the window, as Windows' drop target would.
    fn drop_event(
        &mut self,
        answers: &crate::platform::dragdrop::DropAnswers,
        event: crate::platform::dragdrop::DropEvent,
    ) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            crate::drops::dispatch(event, answers, window, cx);
        });
        self.settle();
    }

    /// The middle of the element with this label.
    fn centre(&mut self, label: &str) -> (f32, f32) {
        let b = self
            .element(label)
            .unwrap_or_else(|| panic!("no element labelled {label:?}"))
            .bounds();
        (
            f32::from(b.origin.x + b.size.width / 2.),
            f32::from(b.origin.y + b.size.height / 2.),
        )
    }
}

#[gpui_kit::test]
fn files_dropped_on_a_crumb_go_into_its_folder_with_the_drag_words(cx: &mut TestAppContext) {
    use crate::explorer::FileOp;
    use crate::platform::dragdrop::{Answer, DropAnswers, DropEffect, DropEvent};
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 1400., "C:\\Users\\me\\Documents");
    let answers = DropAnswers::default();
    let files = vec![PathBuf::from("C:\\Users\\readme.txt")];
    let (x, y) = rig.centre("me");
    rig.drop_event(
        &answers,
        DropEvent::Enter {
            paths: files.clone(),
            x,
            y,
        },
    );
    rig.drop_event(&answers, DropEvent::Over { x, y });
    match answers.get() {
        Answer::Accept(under) => {
            assert_eq!(under.name, "me");
            assert_eq!(
                (under.copy.as_str(), under.moves.as_str()),
                ("Copy to %1", "Move to %1")
            );
        }
        other => panic!("the crumb should take the drop, got {other:?}"),
    }
    rig.drop_event(
        &answers,
        DropEvent::Drop {
            paths: files.clone(),
            x,
            y,
            drag: testing::drag_for(DropEffect::Move),
        },
    );
    assert!(
        rig.disk
            .ops()
            .iter()
            .any(|op| matches!(op, FileOp::Move { sources, dest } if sources == &files && dest == "C:\\Users\\me")),
        "moved into me, got {:?}",
        rig.disk.ops()
    );
}

/// [#202](https://github.com/shadijhade/glint/issues/202)
#[gpui_kit::test]
fn files_that_rest_on_a_folder_further_up_open_it_and_no_other(cx: &mut TestAppContext) {
    use crate::explorer::FileOp;
    use crate::platform::dragdrop::{DropAnswers, DropEffect, DropEvent};
    let _guard = testing::lock();
    let up = "C:\\Users\\me\\Documents";
    // In a narrow bar the folders before it come out of the "…" as it opens, and another one is under the files.
    for others_come in [true, false] {
        let (mut width, below) = if others_come {
            (700., "a long folder name that takes most of the bar")
        } else {
            (1400., "in")
        };
        let mut rig = rig(cx, false, width, up);
        let deep = format!("{up}\\{below}");
        rig.disk.folder(up, vec![folder(up, below)]);
        rig.disk.folder(&deep, vec![]);
        rig.go(&deep);
        while !rig.has("Documents") {
            width += 20.;
            rig.resize(width);
            rig.settle();
        }
        assert_eq!(rig.has("Folders above"), others_come, "{width}");
        // Whether folders open in the list makes no difference here.
        rig.visual
            .update(|_, cx| crate::state::update(cx, |s| s.drag.opens_folders = others_come));
        let answers = DropAnswers::default();
        let paths = vec![PathBuf::from("D:\\new.txt")];
        let (x, y) = rig.centre("Documents");
        let enter = DropEvent::Enter {
            paths: paths.clone(),
            x,
            y,
        };
        rig.drop_event(&answers, enter);
        let rest = |rig: &mut Rig| {
            rig.drop_event(&answers, DropEvent::Over { x, y });
            rig.visual.executor().advance_clock(Duration::from_millis(500));
            rig.settle();
        };
        assert_eq!(rig.path(), deep, "not at once");
        rest(&mut rig);
        assert_eq!(rig.path(), up, "{width}");
        let is_under = rig
            .element("Documents")
            .is_some_and(|crumb| crumb.bounds().contains(&point(px(x), px(y))));
        assert_eq!(is_under, !others_come, "{width}");
        for _ in 0..3 {
            rest(&mut rig);
            assert_eq!(rig.path(), up, "{width}: it stays there");
        }
        let drop = DropEvent::Drop {
            paths: paths.clone(),
            x,
            y,
            drag: testing::drag_for(DropEffect::Copy),
        };
        rig.drop_event(&answers, drop);
        let ops = rig.disk.ops();
        let went = matches!(&ops[..], [FileOp::Copy { dest, .. }] if dest == up);
        assert!(went, "{width}: {ops:?}");
    }
}

#[gpui_kit::test]
fn the_crumb_of_a_zip_takes_files_and_that_of_a_rar_does_not(cx: &mut TestAppContext) {
    use crate::platform::dragdrop::{Answer, DropAnswers, DropEffect, DropEvent};
    let _guard = testing::lock();
    let answers = DropAnswers::default();
    let paths = vec![PathBuf::from(r"C:\Users\readme.txt")];
    for (archive, takes) in [("old.rar", false), ("backup.zip", true)] {
        let mut rig = rig(cx, false, 1400., &format!(r"C:\Users\{archive}\docs"));
        let (x, y) = rig.centre(archive);
        let enter = DropEvent::Enter {
            paths: paths.clone(),
            x,
            y,
        };
        rig.drop_event(&answers, enter);
        rig.drop_event(&answers, DropEvent::Over { x, y });
        let accepts = matches!(answers.get(), Answer::Accept(under) if under.copy == "Add to %1");
        assert_eq!(accepts, takes, "{archive}");
        let drop = DropEvent::Drop {
            paths: paths.clone(),
            x,
            y,
            drag: testing::drag_for(DropEffect::Copy),
        };
        rig.drop_event(&answers, drop);
        let added = rig.disk.additions();
        let added: Vec<_> = added.iter().map(|(add, _)| (&add.paths, add.folder.as_str())).collect();
        let wanted = takes.then_some((&paths, ""));
        assert_eq!(added, wanted.into_iter().collect::<Vec<_>>(), "{archive}");
    }
}

#[gpui_kit::test]
fn the_recycle_bin_crumb_takes_no_drop_in_arabic(cx: &mut TestAppContext) {
    use crate::platform::dragdrop::{Answer, DropAnswers, DropEvent};
    let _guard = testing::lock();
    let mut rig = rig(cx, true, 1400., "shell:RecycleBinFolder");
    let answers = DropAnswers::default();
    let (x, y) = rig.centre(&crate::t!("Recycle Bin"));
    rig.drop_event(
        &answers,
        DropEvent::Enter {
            paths: vec!["C:\\Users\\readme.txt".into()],
            x,
            y,
        },
    );
    rig.drop_event(&answers, DropEvent::Over { x, y });
    assert_eq!(answers.get(), Answer::Refuse);
}

/// Instant search has `C:` ready.
fn index_on() -> explorer::SearchIndex {
    explorer::SearchIndex {
        on: true,
        ready: vec!["C:".into()],
        ..Default::default()
    }
}

#[gpui_kit::test]
fn the_box_searches_below_as_you_type_when_the_index_answers_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.disk.set_search_index(Some(index_on()));
    rig.focus_search();
    rig.type_text("read");
    rig.visual.executor().advance_clock(Duration::from_millis(150));
    rig.settle();
    let finds = rig.disk.finds();
    assert_eq!(finds.len(), 1, "one search, started by the bar itself");
    assert_eq!(finds[0].query, "read");
    assert_eq!(finds[0].roots, ["C:\\Users"]);
}

#[gpui_kit::test]
fn the_box_waits_for_enter_when_fd_would_answer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    // The service is older than the app: a filter in the query is fd's to answer.
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.disk.set_search_index(Some(explorer::SearchIndex {
        outdated: true,
        ..index_on()
    }));
    rig.focus_search();
    rig.type_text("read ext:txt");
    rig.visual.executor().advance_clock(Duration::from_millis(150));
    rig.settle();
    assert_eq!(rig.disk.finds(), Vec::<explorer::fake::FindCall>::new());
}

#[test]
fn a_search_as_typed_waits_less_the_more_there_is_to_go_on() {
    use super::find::as_typed_after;
    // A letter or two would fill the list with half the drive for the next letter to throw away.
    assert_eq!(as_typed_after("r"), Duration::from_millis(100));
    assert_eq!(as_typed_after("re"), Duration::from_millis(60));
    // From three letters on the results follow the keys.
    assert_eq!(as_typed_after("rep"), Duration::from_millis(20));
    assert_eq!(as_typed_after("report 2026"), Duration::from_millis(20));
    // Letters, not bytes.
    assert_eq!(as_typed_after("تق"), Duration::from_millis(60));
}

/// The hint rows the screen reader is told are current, by their labels.
fn current_hints(rig: &mut Rig) -> Vec<String> {
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        let mut found = Vec::new();
        for i in 0..8usize {
            if let Some(item) = window.try_find(("address-recent", i))
                && item.selected() == Some(true)
            {
                found.push(item.label().unwrap_or_default().to_string());
            }
        }
        for i in 0..20usize {
            if let Some(item) = window.try_find(("address-offer", i))
                && item.selected() == Some(true)
            {
                found.push(item.label().unwrap_or_default().to_string());
            }
        }
        found
    })
}

fn saved_history(rig: &mut Rig) -> Vec<String> {
    rig.visual.update(|_, cx| {
        crate::persistence::app(cx)
            .map(|app| app.history.iter().map(|h| h.query.clone()).collect())
            .unwrap_or_default()
    })
}

fn searches() -> [(&'static str, &'static str); 3] {
    [
        ("invoice", "C:\\Users"),
        ("holiday", "C:\\Users\\me"),
        ("zip", "C:\\Users"),
    ]
}

#[gpui_kit::test]
fn the_arrows_step_through_the_recent_searches_then_the_filters_and_enter_takes_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig_with_history(cx, "C:\\Users", &searches());
    rig.focus_search();
    assert!(rig.has("Search filters"));
    assert!(
        current_hints(&mut rig).is_empty(),
        "nothing is current until an arrow is pressed"
    );

    // Down: the first recent search, then the next ones, then the filters.
    rig.press("down");
    assert_eq!(current_hints(&mut rig), ["invoice in Users"]);
    rig.press("down");
    assert_eq!(current_hints(&mut rig), ["holiday in me"]);
    rig.press("down");
    rig.press("down");
    assert_eq!(current_hints(&mut rig), ["ext:pdf"]);
    // Up goes back, and from the first hint to the box.
    rig.press("up");
    assert_eq!(current_hints(&mut rig), ["zip in Users"]);
    for _ in 0..3 {
        rig.press("up");
    }
    assert_eq!(current_hints(&mut rig), Vec::<String>::new());
    assert!(!rig.events().contains(&AddressBarEvent::FocusFiles { first: true }));

    // Enter on a filter puts its start in the box.
    for _ in 0..4 {
        rig.press("down");
    }
    rig.press("enter");
    assert_eq!(rig.filter(), "ext:");

    // Enter on a recent search runs it again: its folder opens.
    rig.press("escape");
    rig.focus_search();
    rig.press("down");
    rig.press("down");
    rig.press("enter");
    assert_eq!(rig.path(), "C:\\Users\\me");
}

/// No screen reader was told which of the two are on, and on screen both looked almost the same (#149).
#[gpui_kit::test]
fn what_else_is_looked_inside_is_on_or_off_and_pictures_need_documents(cx: &mut TestAppContext) {
    const DOCUMENTS: &str = "address-search-documents";
    const PICTURES: &str = "address-search-pictures";
    let _guard = testing::lock();
    let mut rig = rig_with_history(cx, "C:\\Users", &searches());
    rig.focus_search();
    let mut on = |press: Option<&'static str>| {
        if let Some(press) = press {
            testing::click(&mut rig.visual, press);
        }
        [DOCUMENTS, PICTURES].map(|id| testing::by_id(&mut rig.visual, id).checked())
    };
    let (yes, no) = (Some(true), Some(false));
    assert_eq!(on(None), [no, no]);
    assert_eq!(on(Some(PICTURES)), [no, no], "without documents it does nothing");
    assert_eq!(on(Some(DOCUMENTS)), [yes, no]);
    assert_eq!(on(Some(PICTURES)), [yes, yes]);
    assert_eq!(on(Some(DOCUMENTS)), [no, no]);
    assert_eq!(on(Some(DOCUMENTS)), [yes, yes], "what was chosen for pictures is kept");
}

#[gpui_kit::test]
fn in_a_short_window_the_hints_scroll_to_the_one_the_arrows_are_on(cx: &mut TestAppContext) {
    use super::search::{FILTERS, PROP_FILTERS};
    let _guard = testing::lock();
    let mut rig = rig_with_history(cx, "C:\\Users", &searches());
    rig.visual.simulate_resize(size(px(900.), px(360.)));
    rig.focus_search();
    let shows = |rig: &mut Rig, id: ElementId| {
        rig.visual.update(|window, _| {
            let (panel, part) = (window.find("address-hints").bounds(), window.find(id).bounds());
            panel.top() <= part.top() && part.bottom() <= panel.bottom()
        })
    };
    let recent = (0..searches().len()).map(|i| ElementId::from(("address-recent", i)));
    let hints: Vec<_> = recent
        .chain((0..FILTERS.len() + PROP_FILTERS.len()).map(|i| ("address-offer", i).into()))
        .collect();
    assert!(
        !shows(&mut rig, hints[hints.len() - 1].clone()),
        "there is more than fits"
    );
    for hint in &hints {
        rig.press("down");
        assert!(shows(&mut rig, hint.clone()), "{hint}, going down");
    }
    for hint in hints.iter().rev().skip(1) {
        rig.press("up");
        assert!(shows(&mut rig, hint.clone()), "{hint}, going up");
    }
    // From the first one back to the box, the panel is at its top again.
    rig.press("up");
    assert!(shows(&mut rig, "address-search-reach".into()));
}

#[gpui_kit::test]
fn the_last_hint_stays_and_escape_lets_go_of_it_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig_with_history(cx, "C:\\Users", &searches());
    rig.focus_search();
    // 3 recent searches and 7 + 5 filters: more Downs than hints stay on the last one.
    for _ in 0..30 {
        rig.press("down");
    }
    assert_eq!(current_hints(&mut rig), ["artist:beatles"]);
    assert!(!rig.events().contains(&AddressBarEvent::FocusFiles { first: true }));
    assert!(!rig.passes_on("escape"));
    assert_eq!(current_hints(&mut rig), Vec::<String>::new());
    assert!(rig.hints(), "only the hint it was on is given up");
    assert!(!rig.passes_on("escape"));
    assert!(!rig.hints());
    assert_eq!(rig.events(), [AddressBarEvent::FocusFiles { first: false }]);
    // Asked for again, the hints start over.
    rig.focus_search();
    rig.press("down");
    assert_eq!(current_hints(&mut rig), ["invoice in Users"]);
}

#[gpui_kit::test]
fn with_text_in_the_box_down_still_goes_to_the_list_and_up_to_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig_with_history(cx, "C:\\Users", &searches());
    rig.focus_search();
    rig.type_text("zip");
    rig.press("up");
    assert_eq!(current_hints(&mut rig), Vec::<String>::new());
    rig.press("down");
    assert!(rig.events().contains(&AddressBarEvent::FocusFiles { first: true }));
    // A search box with no hints open gives nothing to Delete.
    rig.focus_search();
    rig.press("delete");
    assert_eq!(saved_history(&mut rig), ["invoice", "holiday", "zip"]);
}

#[gpui_kit::test]
fn the_x_button_and_delete_forget_a_recent_search_and_what_is_saved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig_with_history(cx, "C:\\Users", &searches());
    rig.focus_search();
    assert_eq!(rig.role("Remove holiday from the recent searches"), Some(Role::Button));
    // The × of the middle one: gone from the popup and from what is saved; it didn't run the search.
    rig.click(("address-recent-forget", 1usize));
    assert!(!rig.has("Remove holiday from the recent searches"));
    assert!(rig.has("Remove invoice from the recent searches"));
    assert_eq!(saved_history(&mut rig), ["invoice", "zip"]);
    assert_eq!(rig.path(), "C:\\Users", "the row's own click didn't run");
    assert!(rig.has("Search filters"), "the popup is still there");

    // Delete on the one the arrows are on.
    rig.press("down");
    rig.press("down");
    assert_eq!(current_hints(&mut rig), ["zip in Users"]);
    rig.press("delete");
    assert_eq!(saved_history(&mut rig), ["invoice"]);
    assert!(!rig.has("Remove zip from the recent searches"));
    // The arrows stay on the list: the filter that took its place is current.
    assert_eq!(current_hints(&mut rig), ["ext:pdf"]);
    rig.press("up");
    rig.press("delete");
    assert_eq!(saved_history(&mut rig), Vec::<String>::new());
    assert!(!rig.has("Recent searches"));
}

#[gpui_kit::test]
fn a_secondary_window_forgets_no_recent_search_and_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig_with_history(cx, "C:\\Users", &searches());
    let state = rig
        .visual
        .update(|_, cx| crate::persistence::app(cx).cloned())
        .expect("a saved state");
    let _secondary = rig.visual.update(|_, cx| testing::secondary_state(cx, state));
    rig.focus_search();
    rig.click(("address-recent-forget", 1usize));
    assert_eq!(saved_history(&mut rig), ["invoice", "holiday", "zip"]);
    assert!(rig.has("Remove holiday from the recent searches"));
    assert_eq!(
        rig.visual.update(|window, cx| window.notifications(cx).len()),
        1,
        "the window says why"
    );
}

impl Rig {
    fn card(&mut self) -> Option<(Option<Role>, String)> {
        testing::card(&mut self.visual)
    }

    fn hover(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.visual.update(|window, cx| window.hover(id, cx));
        self.visual.run_until_parked();
    }

    fn rest(&mut self, ms: u64) {
        self.visual.executor().advance_clock(Duration::from_millis(ms));
        self.visual.run_until_parked();
        self.visual.update(TestWindowExt::render_frame);
    }
}

#[gpui_kit::test]
fn the_pointer_resting_on_a_parent_crumb_shows_what_that_folder_holds_and_fills_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me\\Documents");
    // Crumbs: C:\\ , Users, me, Documents. "Users" is a parent nobody shows: it is read ahead for the card.
    rig.hover(("address-crumb", 1usize));
    rig.rest(300);
    assert!(rig.card().is_none(), "not before the rest");
    rig.rest(150);
    let (role, label) = rig.card().expect("the crumb's card");
    assert_eq!(role, Some(Role::Tooltip));
    assert!(label.starts_with("Users, C:\\Users"), "{label}");
    // What it holds arrives after, without anyone waiting: 2 folders, 2 files.
    testing::until(
        &mut rig,
        "the folder's contents on the card",
        |rig| rig.visual.run_until_parked(),
        |rig| rig.card().expect("still there").1.contains("folders"),
    );
    let (_, label) = rig.card().expect("still there");
    assert!(label.contains("2 files"), "{label}");
    assert!(
        rig.card().is_some_and(|(_, label)| label.contains("2 folders")),
        "{:?}",
        rig.card()
    );
    // Nothing was opened by looking.
    assert_eq!(rig.path(), "C:\\Users\\me\\Documents");
}

#[gpui_kit::test]
fn the_arrow_shows_the_same_card_and_the_folder_you_are_in_has_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me\\Documents");
    rig.hover(("address-chevron", 1usize));
    rig.rest(450);
    let (_, label) = rig.card().expect("the arrow's card");
    assert!(label.starts_with("Users, C:\\Users"), "{label}");
    assert!(label.ends_with("Subfolders of Users"), "{label}");
    // Moving from the arrow onto its folder's crumb keeps the card.
    rig.hover(("address-crumb", 1usize));
    rig.rest(300);
    assert!(rig.card().is_some());
    // The crumb of the folder shown (the last) says nothing more than the page does; its tooltip stays.
    rig.hover(("address-crumb", 3usize));
    rig.rest(100);
    assert!(rig.card().is_none(), "left the card's elements");
    rig.rest(600);
    assert!(rig.card().is_none());
    // Escape closes a card, and a click on the crumb goes there.
    rig.hover(("address-crumb", 2usize));
    rig.rest(450);
    assert!(rig.card().is_some());
    rig.visual.update(|window, cx| window.press("escape", cx));
    rig.visual.run_until_parked();
    assert!(rig.card().is_none());
    rig.click(("address-crumb", 2usize));
    assert_eq!(rig.path(), "C:\\Users\\me");
    assert!(rig.card().is_none());
}

#[gpui_kit::test]
fn a_flyout_in_a_short_window_stays_within_the_menu_cap_and_scrolls(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    let many: Vec<_> = (0..30).map(|i| folder("C:\\Users", &format!("dir{i:02}"))).collect();
    rig.disk.folder("C:\\Users", many);
    rig.visual.simulate_resize(size(px(900.), px(300.)));
    rig.settle();
    rig.click(("address-chevron", 1usize));
    let menu = rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.find("address-flyout").bounds()
    });
    let cap = rig.visual.update(|window, _| menu_max_height(window));
    assert!(
        menu.size.height <= cap,
        "the flyout is {:?} tall in a window whose cap is {cap:?}",
        menu.size.height
    );
    // More rows than fit are there to scroll to, and the filter is still on top.
    assert!(rig.has("Filter folders…"));
    assert!(rig.has("dir00"));
}

#[gpui_kit::test]
fn an_arrow_has_no_tooltip_while_its_menu_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me\\Documents");
    for arrow in [0_usize, 1] {
        let id = ("address-chevron", arrow);
        let at = testing::by_id(&mut rig.visual, id).bounds().center();
        assert!(testing::has_a_tip(&mut rig.visual, at), "arrow {arrow}");
        rig.click(id);
        assert!(
            !testing::has_a_tip(&mut rig.visual, at),
            "arrow {arrow}: it would lie over the menu"
        );
        rig.press("escape");
        assert!(testing::has_a_tip(&mut rig.visual, at), "arrow {arrow}");
    }
}

#[gpui_kit::test]
fn back_and_forward_have_no_tooltip_while_their_menu_is_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users");
    rig.go("C:\\Users\\me");
    rig.go("C:\\Users\\me\\Documents");
    rig.click("address-back");
    for button in ["address-back", "address-forward"] {
        let at = testing::by_id(&mut rig.visual, button).bounds().center();
        assert!(testing::has_a_tip(&mut rig.visual, at), "{button}");
        rig.visual.update(|window, cx| {
            window.pointer_down(at, MouseButton::Right, cx);
            window.pointer_up(at, MouseButton::Right, cx);
        });
        rig.settle();
        assert_eq!(rig.roles(Role::Menu).len(), 1, "{button}");
        assert!(
            !testing::has_a_tip(&mut rig.visual, at),
            "{button}: it would lie over the menu"
        );
        rig.press("escape");
    }
}

#[gpui_kit::test]
fn the_folders_come_out_of_stay_after_the_one_shown_and_lead_back_down(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let mut rig = rig(cx, rtl, 900., "C:\\Users\\me\\Documents");
        assert!(!rig.has("Back down to Documents"));
        rig.click(("address-crumb", 1usize));
        assert_eq!(rig.path(), "C:\\Users");
        assert_eq!(rig.role("Back down to me"), Some(Role::Button));
        let (shown, next, last) = (
            rig.x("Users"),
            rig.x("Back down to me"),
            rig.x("Back down to Documents"),
        );
        assert!(if rtl {
            shown > next && next > last
        } else {
            shown < next && next < last
        });

        // With less room they go one after the other, the furthest first, before any crumb does.
        let mut seen = Vec::new();
        let mut width = 900.;
        while width > 200. {
            rig.resize(width);
            let below = ["me", "Documents"].map(|name| rig.has(&format!("Back down to {name}")));
            let folded = rig.first_crumb(rtl) > 0;
            if seen.last() != Some(&(below, folded)) {
                seen.push((below, folded));
            }
            width -= 10.;
        }
        assert!(
            seen.starts_with(&[([true, true], false), ([true, false], false), ([false, false], false)]),
            "{seen:?}"
        );
        assert!(seen.iter().all(|(below, folded)| !(below[0] && *folded)), "{seen:?}");
        rig.resize(900.);
        rig.settle();

        // A click goes to the one clicked. Somewhere else, there is no way down.
        rig.click(("address-below", 1usize));
        assert_eq!(rig.path(), "C:\\Users\\me\\Documents");
        assert!(!rig.has("Back down to Documents"));
        rig.click("address-this-pc");
        assert!(rig.has("Back down to Local Disk (C:)") && rig.has("Back down to Documents"));
        rig.go("C:\\Windows");
        assert!(!rig.has("Back down to Documents"));
    }
}

#[gpui_kit::test]
fn files_dropped_on_a_folder_come_out_of_go_nowhere(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false, 900., "C:\\Users\\me");
    rig.go("C:\\Users");
    let mut over = |id: (&'static str, usize)| {
        let position = testing::by_id(&mut rig.visual, id).bounds().center();
        let paths = ExternalPaths(vec![PathBuf::from("D:\\new.txt")].into());
        for event in [
            FileDropEvent::Entered { position, paths },
            FileDropEvent::Pending { position },
        ] {
            rig.visual
                .update(|window, cx| window.dispatch_event(PlatformInput::FileDrop(event), cx));
            rig.settle();
        }
        rig.bar.read_with(&rig.visual, |bar, _| bar.drop_over)
    };
    assert_eq!(over(("address-crumb", 0usize)), Some(0));
    assert_eq!(over(("address-below", 0usize)), None);
}
