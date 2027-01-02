//! Headless tests of the sidebar: on a fake disk and fake sources, what is drawn (labels, roles), that clicks and keys
//! change the explorer, an Arabic folder name, and the mirrored layout.

use super::tree::{Subfolder, key_of};
use super::*;
use crate::actions;
use crate::components::file_grid::labeled_in;
use crate::components::menus::Node;
use crate::components::shortened::drawn_instead;
use crate::dialogs::action_run::CoreError;
use crate::dialogs::tags::set_tags;
use crate::explorer::fake::{FakeDisk, file, folder, path_with_unit};
use crate::explorer::{Drive, DriveKind, KnownFolder, KnownId, NavOptions, Reach, init_with};
use crate::platform::dragdrop::{Answer, DropAnswers, DropEffect, DropEvent, DropPlace};
use crate::platform::file_dialog::testing::{FakeDialog, asked_with};
use crate::testing;
use glint_model::entries::FoldersAt;
use glint_model::file_dialog::Wants;
use glint_model::location::{Location, Place};
use glint_model::marks::{Marks, default_labels};
use glint_model::paths::{RECYCLE_BIN, THIS_PC};
use glint_model::store::{AppState, RemoteConnection, Session, SessionPane};
use gpui_kit::test::{ClickOptions, ElementSnapshot, TestEventExt as _, TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Mutex;

mod edit;
mod files;
mod groups;
mod marks;
mod order;
mod slim;

const HOME: &str = "C:\\Users\\me";
const DOCS: &str = "C:\\Users\\me\\Documents";

/// Names with how many items have each.
type Counted = Vec<(String, u64)>;

/// A change of tags the backend was asked for: the paths, the tags added and the tags taken off.
type TagsChange = (Vec<String>, Vec<String>, Vec<String>);

/// What the fake sources know, and what they were asked.
struct Fakes {
    folders: Mutex<HashMap<String, Vec<Subfolder>>>,
    asked: Mutex<Vec<(String, bool)>>,
    count: Mutex<Option<String>>,
    /// The tags instant search lists (an error where it is off), and how many times it was asked.
    tags: Mutex<Result<Vec<(String, u64)>, CoreError>>,
    tags_asked: Mutex<usize>,
    /// The labels and tags the index and the ledger count (an error where marks can't be counted), and what has a tag.
    marks: Mutex<Result<(Counted, Counted), CoreError>>,
    /// What the counts were asked with each time: "show hidden" and the exclusions.
    marks_asked: Mutex<Vec<(bool, Vec<String>)>>,
    tagged: Mutex<Result<Vec<String>, CoreError>>,
    /// The tags asked of the `tagged` source, and the tags changes the backend was asked for: (paths, add, remove).
    tagged_asked: Mutex<Vec<String>>,
    /// While set, the `tagged` source waits until this channel is closed or sent to (a drive the index doesn't cover).
    tagged_hold: Mutex<Option<async_channel::Receiver<()>>>,
    sets: Mutex<Vec<TagsChange>>,
    /// The marks of what has any, by its path.
    marks_of: Mutex<HashMap<String, Marks>>,
    /// The letter of a drive whose disk stands still.
    asleep: Mutex<Option<char>>,
    /// The cloud drives on this PC, and how many times they were looked for.
    clouds: Mutex<Vec<CloudDrive>>,
    clouds_asked: Mutex<usize>,
    /// The programs that files were dropped on, with those files.
    opened_in: Mutex<Vec<(PathBuf, Vec<PathBuf>)>>,
    /// The programs that have a window, and those that were asked to show theirs.
    running: Mutex<Vec<PathBuf>>,
    shown: Mutex<Vec<PathBuf>>,
    /// What File Explorer has pinned.
    explorers_pins: Mutex<Result<Vec<PathBuf>, CoreError>>,
}

impl Default for Fakes {
    fn default() -> Self {
        Fakes {
            folders: Mutex::default(),
            asked: Mutex::default(),
            count: Mutex::default(),
            tags: Mutex::new(Err(CoreError::failed("Instant search is off"))),
            tags_asked: Mutex::default(),
            marks: Mutex::new(Err(CoreError::failed("Marks can't be counted"))),
            marks_asked: Mutex::default(),
            tagged: Mutex::new(Err(CoreError::failed("Nothing can be searched"))),
            tagged_asked: Mutex::default(),
            tagged_hold: Mutex::default(),
            sets: Mutex::default(),
            marks_of: Mutex::default(),
            asleep: Mutex::default(),
            clouds: Mutex::default(),
            clouds_asked: Mutex::default(),
            opened_in: Mutex::default(),
            running: Mutex::default(),
            shown: Mutex::default(),
            explorers_pins: Mutex::new(Ok(Vec::new())),
        }
    }
}

/// glint-core's tags, as the tests need them: nothing has any tags, and setting them works (and is written down).
struct NoTags(Arc<Fakes>);

impl tags::Backend for NoTags {
    fn read(&self, paths: Vec<String>) -> tags::Fut<Vec<Vec<String>>> {
        Box::pin(async move { Ok(paths.iter().map(|_| Vec::new()).collect()) })
    }

    fn read_marks(&self, paths: Vec<String>) -> tags::Fut<Vec<Marks>> {
        let marks = self.0.marks_of.lock().unwrap().clone();
        let of = move |path: &String| marks.get(path).cloned().unwrap_or_default();
        Box::pin(async move { Ok(paths.iter().map(of).collect()) })
    }

    fn are_awake(&self, paths: Vec<String>) -> tags::Fut<Vec<bool>> {
        let asleep = *self.0.asleep.lock().unwrap();
        Box::pin(async move { Ok(paths.iter().map(|path| path.chars().next() != asleep).collect()) })
    }

    fn set(
        &self,
        paths: Vec<String>,
        add: Vec<String>,
        remove: Vec<String>,
    ) -> tags::Fut<Vec<(String, glint_model::marks::NotMarked)>> {
        self.0.sets.lock().unwrap().push((paths, add, remove));
        Box::pin(async { Ok(Vec::new()) })
    }
}

impl Fakes {
    fn sources(self: &Arc<Self>) -> Sources {
        let (for_folders, for_counts, for_tags) = (self.clone(), self.clone(), self.clone());
        let (for_marks, for_tagged, for_clouds) = (self.clone(), self.clone(), self.clone());
        let (for_programs, for_pins, for_running) = (self.clone(), self.clone(), self.clone());
        Sources {
            subfolders: Arc::new(move |path, hidden| {
                let folders = for_folders.clone();
                Box::pin(async move {
                    folders.asked.lock().unwrap().push((path.clone(), hidden));
                    match folders.folders.lock().unwrap().get(&key_of(&path)) {
                        Some(list) => Ok(list.clone()),
                        None => Err(CoreError::failed("The system cannot find the path specified")),
                    }
                })
            }),
            saved_count: Arc::new(move |_, _| {
                let counts = for_counts.clone();
                Box::pin(async move { Ok(counts.count.lock().unwrap().clone()) })
            }),
            tags: Arc::new(move || {
                let tags = for_tags.clone();
                Box::pin(async move {
                    *tags.tags_asked.lock().unwrap() += 1;
                    tags.tags.lock().unwrap().clone()
                })
            }),
            marks: Arc::new(move |hidden, exclude| {
                let marks = for_marks.clone();
                Box::pin(async move {
                    marks.marks_asked.lock().unwrap().push((hidden, exclude));
                    marks.marks.lock().unwrap().clone()
                })
            }),
            tagged: Arc::new(move |tag| {
                let tagged = for_tagged.clone();
                Box::pin(async move {
                    tagged.tagged_asked.lock().unwrap().push(tag);
                    let hold = tagged.tagged_hold.lock().unwrap().clone();
                    if let Some(hold) = hold {
                        let _ = hold.recv().await;
                    }
                    tagged.tagged.lock().unwrap().clone()
                })
            }),
            clouds: Arc::new(move || {
                let clouds = for_clouds.clone();
                Box::pin(async move {
                    *clouds.clouds_asked.lock().unwrap() += 1;
                    Ok(clouds.clouds.lock().unwrap().clone())
                })
            }),
            open_in: Arc::new(move |program, files| {
                for_programs.opened_in.lock().unwrap().push((program, files));
                Box::pin(async { Ok(()) })
            }),
            show_running: Arc::new(move |program| {
                let runs = for_running.running.lock().unwrap().contains(&program);
                for_running.shown.lock().unwrap().push(program);
                Box::pin(async move { runs })
            }),
            explorers_pins: Arc::new(move || {
                let pins = for_pins.clone();
                Box::pin(async move { pins.explorers_pins.lock().unwrap().clone() })
            }),
        }
    }

    fn set(&self, path: &str, kids: &[(&str, Option<bool>)]) {
        self.folders.lock().unwrap().insert(
            key_of(path),
            kids.iter()
                .map(|(name, children)| Subfolder {
                    name: (*name).to_string(),
                    children: *children,
                })
                .collect(),
        );
    }

    fn times_asked(&self, path: &str) -> usize {
        self.asked
            .lock()
            .unwrap()
            .iter()
            .filter(|(p, _)| key_of(p) == key_of(path))
            .count()
    }
}

struct World {
    cx: VisualTestContext,
    sidebar: Entity<Sidebar>,
    fakes: Arc<Fakes>,
    events: Rc<RefCell<Vec<SidebarEvent>>>,
    requests: Rc<RefCell<Vec<SidebarRequest>>>,
    disk: FakeDisk,
    explorer: Entity<Explorer>,
    _subscriptions: Vec<Subscription>,
}

/// A window with the sidebar over an explorer on a fake disk: Home with Documents and Pictures, drives C: and a
/// USB drive E:, opened at Home.
fn world(cx: &mut TestAppContext) -> World {
    world_with(cx, |_| {})
}

/// [`world`], with `before` done to the app before its window is made.
fn world_with(cx: &mut TestAppContext, before: impl FnOnce(&mut App)) -> World {
    cx.update(testing::init);
    let disk = FakeDisk::new();
    disk.set_known(vec![
        KnownFolder {
            id: KnownId::Home,
            name: "Home",
            path: HOME.into(),
        },
        KnownFolder {
            id: KnownId::Documents,
            name: "Documents",
            path: DOCS.into(),
        },
    ]);
    disk.set_drives(vec![
        Drive {
            path: "C:\\".into(),
            label: String::new(),
            kind: DriveKind::Fixed,
            fs: "NTFS".into(),
            total: 1000,
            free: 400,
        },
        Drive {
            path: "E:\\".into(),
            label: "Photos".into(),
            kind: DriveKind::Removable,
            fs: "FAT32".into(),
            total: 0,
            free: 0,
        },
    ]);
    disk.folder(
        HOME,
        vec![
            folder(HOME, "Documents"),
            folder(HOME, "Pictures"),
            file(HOME, "readme.txt", 5, 1),
        ],
    );
    disk.folder(DOCS, vec![folder(DOCS, "Reports"), file(DOCS, "a.txt", 5, 1)]);
    disk.folder(
        &format!("{DOCS}\\Reports"),
        vec![file(&format!("{DOCS}\\Reports"), "q1.txt", 1, 1)],
    );
    disk.folder("C:\\", vec![folder("C:\\", "Windows")]);
    let fakes = Arc::new(Fakes::default());
    cx.update(|cx| {
        init_with(cx, disk.source());
        persistence::init_with(cx, AppState::default());
        before(cx);
        tags::init_with(cx, Arc::new(NoTags(fakes.clone())));
        row_facts::init_with(cx, row_facts::fake::Media::with(vec![]));
        // Settings start with the seven labels, which would add a section to every list below: the tests of
        // labels set their own. And Quick access is a list here, each place with its tree, as these tests were
        // written for; the tests of tiles turn them on.
        state::update(cx, |s| {
            s.labels.clear();
            s.sidebar.sidebar_tiles = false;
        });
    });
    fakes.set(HOME, &[("Documents", Some(true)), ("Pictures", Some(false))]);
    fakes.set(DOCS, &[("Reports", None)]);
    fakes.set("C:\\", &[("Windows", Some(true))]);
    let explorer = cx.update(|cx| explorer(cx));
    let sources = fakes.sources();
    let (mut visual, sidebar) =
        testing::open_window(cx, |window, cx| cx.new(|cx| Sidebar::with_sources(sources, window, cx)));
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    let requests = Rc::new(RefCell::new(Vec::new()));
    let asked = requests.clone();
    let subscriptions = visual.update(|_, cx| {
        vec![
            cx.subscribe(&sidebar, move |_, event: &SidebarEvent, _| {
                sink.borrow_mut().push(event.clone());
            }),
            cx.subscribe(&sidebar, move |_, event: &SidebarRequest, _| {
                asked.borrow_mut().push(event.clone());
            }),
        ]
    });
    let task = explorer.update(&mut visual, |e, cx| e.init_explorer(Vec::new(), cx));
    visual.foreground_executor().block_test(task);
    let mut world = World {
        cx: visual,
        sidebar,
        fakes,
        events,
        requests,
        disk,
        explorer,
        _subscriptions: subscriptions,
    };
    world.settle(|w| w.path() == HOME && !w.tab_loading());
    world
}

impl World {
    /// Lets the background reads come back until `done`.
    fn settle(&mut self, done: impl FnMut(&mut World) -> bool) {
        testing::until(self, "the sidebar's state", |world| world.cx.run_until_parked(), done);
    }

    fn path(&mut self) -> String {
        self.explorer
            .read_with(&self.cx, |e, _| e.current_location().text().into_owned())
    }

    fn tab_loading(&mut self) -> bool {
        self.explorer
            .read_with(&self.cx, |e, _| e.active_tab().is_some_and(|t| t.loading))
    }

    fn frame(&mut self) {
        self.cx.update(TestWindowExt::render_frame);
    }

    fn rows(&mut self) -> Vec<Row> {
        self.sidebar.read_with(&self.cx, |s, _| s.rows().to_vec())
    }

    fn names(&mut self) -> Vec<String> {
        self.rows()
            .iter()
            .map(|r| match r {
                Row::Heading { section, .. } => format!("# {}", section.title()),
                Row::Offer { why, .. } => format!("= {why:?}"),
                Row::Place(p) => match &p.label {
                    Label::Fixed(s) => (*s).to_string(),
                    Label::Plain(s) => s.to_string(),
                },
                Row::Folder(f) => format!("{}> {}", " ".repeat(f.depth), f.name),
                Row::Note { .. } => "!".to_string(),
                Row::Search(s) => format!("? {}", s.query),
                Row::Label(l) => format!("~ {}", l.name),
                Row::Tag(t) => format!("# {}", t.name),
                Row::Workspaces => "Workspaces".to_string(),
                Row::AddConnection => "+ add".to_string(),
                Row::Foot(foot) => foot.title().to_string(),
                Row::Edit(edit) => format!("{} {}", if edit.shown { "+" } else { "-" }, row_name(&edit.row)),
                Row::Group(group) => format!("[{}]", group.name),
                Row::Reset => "reset".to_string(),
            })
            .collect()
    }

    fn role_of(&mut self, label: &str) -> Option<Role> {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.try_find_by_label(label).and_then(|e| e.role())
        })
    }

    fn has(&mut self, label: &str) -> bool {
        testing::has(&mut self.cx, label)
    }

    fn id_of(&mut self, label: &str) -> ElementId {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window
                .find_by_label(label)
                .path()
                .last()
                .cloned()
                .expect("an element with an id")
        })
    }

    fn click(&mut self, label: &str) {
        let id = self.id_of(label);
        self.cx.update(|window, cx| window.click(id, cx));
    }

    fn middle_click(&mut self, label: &str) {
        let id = self.id_of(label);
        self.cx.update(|window, cx| {
            window.click_with_options(id, ClickOptions::new().with_button(MouseButton::Middle), cx);
        });
    }

    fn press(&mut self, key: &str) {
        self.cx.update(|window, cx| window.press(key, cx));
    }

    fn focus(&mut self) {
        let focus = self.sidebar.read_with(&self.cx, |s, _| s.focus.clone());
        self.cx.update(|window, cx| window.focus(&focus, cx));
        self.frame();
    }

    fn cursor_row(&mut self) -> Option<String> {
        let (cursor, rows) = self.sidebar.read_with(&self.cx, |s, _| (s.cursor, s.rows.clone()));
        cursor.and_then(|c| rows.get(c).map(Row::key))
    }

    fn at_keyboard(&self) -> Option<PathBuf> {
        self.sidebar.read_with(&self.cx, |s, _| s.at_keyboard())
    }

    fn selected(&mut self, label: &str) -> Option<bool> {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.try_find_by_label(label).and_then(|e| e.selected())
        })
    }

    fn expanded(&mut self, label: &str) -> Option<bool> {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.try_find_by_label(label).and_then(|e| e.expanded())
        })
    }

    fn pin(&mut self, path: &str) {
        let path = Location::parse(path);
        self.cx
            .update(|_, cx| persistence::update_app(cx, |app| app.toggle_pin(&path)));
        self.cx.run_until_parked();
    }

    fn x_of(&mut self, id: impl Into<ElementId>) -> f32 {
        let id = id.into();
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            f32::from(window.find(id).bounds().center().x)
        })
    }
}

#[gpui_kit::test]
fn draws_the_places_with_roles_and_names(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    assert_eq!(w.role_of("Places"), Some(Role::Navigation));
    // The sections: Pinned, Searches and Remote's title only appear with something in them.
    assert_eq!(
        w.names(),
        [
            "# Quick access",
            "Recent",
            "Gallery",
            "Home",
            "Documents",
            "# This PC",
            "Local Disk (C:)",
            "Photos (E:)",
            "Recycle Bin",
            "+ add",
        ]
    );
    for label in [
        "Recent",
        "Gallery",
        "Home",
        "Documents",
        "Local Disk (C:)",
        "Photos (E:)",
        "Recycle Bin",
    ] {
        assert_eq!(w.role_of(label), Some(Role::TreeItem), "{label}");
    }
    assert_eq!(w.role_of("Quick access"), Some(Role::Heading));
    assert_eq!(w.role_of("Remote"), None, "no connection, no title");
    assert_eq!(w.role_of("This PC"), Some(Role::TreeItem), "its title opens it");
    assert_eq!(w.role_of("Add a remote connection"), Some(Role::Button));
    // The folder shown is marked; the others are not.
    assert_eq!(w.selected("Home"), Some(true));
    assert_eq!(w.selected("Documents"), Some(false));
    // Only the removable drive can be ejected.
    assert_eq!(w.role_of("Eject Photos (E:)"), Some(Role::Button));
    assert!(!w.has("Eject Local Disk (C:)"));
    // The drive's space is in its description (what the tooltip says).
    let described = w.cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_by_label("Local Disk (C:)")
            .description()
            .map(str::to_string)
    });
    assert_eq!(described.as_deref(), Some("400 B free of 1000 B"));
}

#[gpui_kit::test]
fn a_click_opens_the_place_and_a_middle_click_opens_it_in_a_new_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.click("Documents");
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
    assert_eq!(w.selected("Documents"), Some(true));
    assert_eq!(w.selected("Home"), Some(false));
    // Middle-click: a new tab next to this one; the one shown stays.
    let tabs_before = w.explorer.read_with(&w.cx, |e, _| e.panes()[0].tabs.len());
    w.middle_click("Recycle Bin");
    let (tabs, active) = w
        .explorer
        .read_with(&w.cx, |e, _| (e.panes()[0].tabs.clone(), e.active_tab_id()));
    assert_eq!(tabs.len(), tabs_before + 1);
    assert_eq!(w.path(), DOCS, "the tab shown does not change");
    assert!(tabs.contains(&active));
    // The title of This PC opens This PC.
    w.click("This PC");
    w.settle(|w| w.path() == THIS_PC && !w.tab_loading());
    assert_eq!(w.selected("This PC"), Some(true));
    // It has the middle click too, and Ctrl+Enter is that click for the keyboard.
    let on = |w: &mut World, place: &str| {
        w.explorer.read_with(&w.cx, |e, _| {
            let tabs = e.panes()[0].tabs.iter().filter_map(|&id| e.tab(id));
            tabs.filter(|tab| tab.location.text() == place).count()
        })
    };
    w.middle_click("This PC");
    assert_eq!(on(&mut w, THIS_PC), 2);
    let documents = w.row_of(&format!("p:{DOCS}"));
    w.sidebar.update(&mut w.cx, |s, cx| s.set_cursor(Some(documents), cx));
    w.focus();
    w.press("ctrl-enter");
    assert_eq!((on(&mut w, DOCS), w.path()), (1, THIS_PC.to_string()));
}

/// The menu key on a saved search, and a right click on it or on a label's dot, open its own menu and not that of the
/// sidebar's empty part.
#[gpui_kit::test]
fn a_saved_searchs_menu_takes_it_out_of_the_sidebar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let names = |w: &mut World| -> Vec<String> { w.title_rows().into_iter().map(|(_, name, _)| name).collect() };
    for by_key in [false, true] {
        let search = SavedSearch {
            query: "invoice".into(),
            folder: Location::default(),
        };
        w.cx.update(|_, cx| persistence::update_app(cx, |app| app.toggle_saved_search(search)));
        w.cx.run_until_parked();
        let at = w.row_of("s:\ninvoice");
        if by_key {
            w.sidebar.update(&mut w.cx, |s, cx| s.set_cursor(Some(at), cx));
            w.focus();
            w.press("menu");
        } else {
            w.right_click(("search", at));
        }
        assert_eq!(names(&mut w), ["Remove from the sidebar"], "by the key: {by_key}");
        w.choose("Remove from the sidebar");
        w.cx.run_until_parked();
        assert!(w.cx.update(|_, cx| persistence::app(cx).unwrap().saved_searches.is_empty()));
    }
    w.set_labels(vec![mark_label("Important", 0x00ef_4444, &[])]);
    let label = w.rows().iter().position(|r| matches!(r, Row::Label(_))).unwrap();
    w.right_click(("label", label));
    assert!(names(&mut w).contains(&"Hide from sidebar".to_string()));
}

#[gpui_kit::test]
fn pinned_folders_show_with_their_names_and_the_menu_pins_and_unpins(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.pin("D:\\Work\\تقارير 2024");
    assert_eq!(w.names()[5..7], ["# Pinned", "تقارير 2024"]);
    assert_eq!(
        w.role_of("تقارير 2024"),
        Some(Role::TreeItem),
        "the plain name, no direction marks"
    );
    // Its right-click asks the window for the shared folder menu (which says Unpin for a pinned folder).
    let id = w.id_of("تقارير 2024");
    w.cx.update(|window, cx| window.right_click(id, cx));
    assert!(
        matches!(w.requests.borrow().last(), Some(SidebarRequest::ContextMenu { path, .. }) if path.text() == r"D:\Work\تقارير 2024"),
        "{:?}",
        w.requests.borrow()
    );
    // Unpinning (the menu's job now) takes it out of the list.
    w.pin(r"D:\Work\تقارير 2024");
    assert!(!w.names().contains(&"# Pinned".to_string()));
    // The sidebar has no menu of its own any more.
    assert!(!w.has("Pin to sidebar") && !w.has("Unpin from sidebar"));
}

#[gpui_kit::test]
fn a_pinned_share_is_in_network_and_takes_a_name_from_the_rename_box(cx: &mut TestAppContext) {
    // Issue #10: `\\192.168.1.6\share` in the sidebar as "nShare", opened with one click, its path in the tooltip, and
    // more than one of them.
    let _guard = testing::lock();
    let mut w = world(cx);
    let share = r"\\192.168.1.6\share";
    let other = r"\\nas\photos";
    w.disk.folder(share, vec![file(share, "movie.mkv", 5, 1)]);
    w.pin(share);
    w.pin(other);
    let names = w.names();
    let network = names.iter().position(|n| n == "# Network").expect("the section");
    assert_eq!(
        names[network..network + 3],
        ["# Network", r"share (\\192.168.1.6)", r"photos (\\nas)"]
    );
    assert!(
        !names.contains(&"# Pinned".to_string()),
        "a share isn't a pinned folder of this PC"
    );

    // Rename in sidebar…: the box shows the path and the share's own name; Enter keeps the name typed.
    w.cx.update(|window, cx| pins::ask_name(window, cx, Location::parse(share)));
    w.frame();
    assert!(w.has("Name in the sidebar"));
    w.press("ctrl-a");
    w.cx.update(|window, cx| window.input("  nShare ", cx));
    w.cx.run_until_parked();
    w.press("enter");
    w.settle(|w| w.names().contains(&"nShare".to_string()));
    assert!(!w.has("Name in the sidebar"), "the box closed");
    let names = w.names();
    assert_eq!(names[network..network + 3], ["# Network", "nShare", r"photos (\\nas)"]);
    assert_eq!(w.role_of("nShare"), Some(Role::TreeItem));
    // Its tooltip's second line is its description: where it goes.
    let described = w.cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("nShare").description().map(str::to_string)
    });
    assert_eq!(described.as_deref(), Some(share));
    // Kept in the saved state.
    let kept =
        w.cx.update(|_, cx| persistence::app(cx).and_then(|a| a.pin_name(&Location::parse(share)).map(str::to_string)));
    assert_eq!(kept.as_deref(), Some("nShare"));

    // One click opens the share.
    w.click("nShare");
    w.settle(|w| w.path() == share && !w.tab_loading());
    assert_eq!(w.selected("nShare"), Some(true));

    // Its menu is the shared folder menu (with Rename in sidebar… for a pinned place).
    let id = w.id_of("nShare");
    w.cx.update(|window, cx| window.right_click(id, cx));
    assert!(
        matches!(w.requests.borrow().last(), Some(SidebarRequest::ContextMenu { path, .. }) if path.text() == share),
        "{:?}",
        w.requests.borrow()
    );

    // The share's own name typed back, through the button: no name of its own any more.
    w.cx.update(|window, cx| pins::ask_name(window, cx, Location::parse(share)));
    w.frame();
    w.press("ctrl-a");
    w.cx.update(|window, cx| window.input(r"share (\\192.168.1.6)", cx));
    w.cx.run_until_parked();
    w.click("Rename");
    w.settle(|w| w.names().contains(&r"share (\\192.168.1.6)".to_string()));
    let kept =
        w.cx.update(|_, cx| persistence::app(cx).map(|a| a.pin_names.is_empty()));
    assert_eq!(kept, Some(true));

    // Unpinned, it leaves the list.
    w.pin(share);
    assert!(!w.names().iter().any(|n| n.contains("192.168.1.6")));
}

#[gpui_kit::test]
fn a_pinned_folder_whose_path_is_not_valid_unicode_opens_and_asks_for_its_menu_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let odd = Location::from_path(path_with_unit("C:\\Work\\a", 0xD800, ""));
    // The fake files its folders by their paths as text.
    w.disk.folder("C:\\Work\\a\u{FFFD}", vec![]);
    w.cx.update(|_, cx| persistence::update_app(cx, |app| app.toggle_pin(&odd)));
    w.cx.run_until_parked();
    let id = w.id_of("a\u{FFFD}");
    w.cx.update(|window, cx| window.right_click(id, cx));
    assert!(
        matches!(w.requests.borrow().last(), Some(SidebarRequest::ContextMenu { path, .. }) if *path == odd),
        "{:?}",
        w.requests.borrow()
    );
    w.click("a\u{FFFD}");
    w.settle(|w| w.explorer.read_with(&w.cx, |e, _| *e.current_location() == odd) && !w.tab_loading());
}

#[gpui_kit::test]
fn the_tree_opens_and_closes_from_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.focus();
    // Tabbing in lands on the folder shown.
    assert_eq!(w.cursor_row().as_deref(), Some(&*format!("p:{HOME}")));
    assert_eq!(w.expanded("Home"), Some(false));
    // Right opens it and reads its folders; the arrow key doesn't navigate.
    w.press("right");
    w.settle(|w| w.fakes.times_asked(HOME) == 1 && w.names().contains(&"> Pictures".to_string()));
    assert_eq!(w.expanded("Home"), Some(true));
    assert_eq!(w.path(), HOME);
    let names = w.names();
    let home = names.iter().position(|n| n == "Home").unwrap();
    assert_eq!(names[home + 1..home + 3], ["> Documents", "> Pictures"]);
    assert_eq!(w.role_of("Pictures"), Some(Role::TreeItem));
    // Pictures is known to hold no folders: no expanded state, Right does nothing.
    assert_eq!(w.expanded("Pictures"), None);
    // Right on an open folder goes into it; Down moves; Left on a closed child goes up to its parent.
    w.press("right");
    assert_eq!(w.cursor_row().as_deref(), Some(&*format!("f:{DOCS}")));
    w.press("down");
    assert_eq!(w.cursor_row().as_deref(), Some(&*format!("f:{HOME}\\Pictures")));
    w.press("right");
    assert_eq!(w.cursor_row().as_deref(), Some(&*format!("f:{HOME}\\Pictures")));
    w.press("left");
    assert_eq!(w.cursor_row().as_deref(), Some(&*format!("p:{HOME}")));
    // Left on an open folder closes it.
    w.press("left");
    assert_eq!(w.expanded("Home"), Some(false));
    assert!(!w.names().contains(&"> Pictures".to_string()));
    // Down moves on to the next place, and Enter does what a click does.
    w.press("down");
    assert_eq!(w.cursor_row().as_deref(), Some(&*format!("p:{DOCS}")));
    w.press("enter");
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
    // Up goes back, and past the first place it stays; Home and End jump.
    w.press("up");
    assert_eq!(w.cursor_row().as_deref(), Some(&*format!("p:{HOME}")));
    // The first stop is Quick access's title (it folds its section).
    w.press("home");
    assert_eq!(w.cursor_row().as_deref(), Some("h:Quick access"));
    w.press("up");
    assert_eq!(w.cursor_row().as_deref(), Some("h:Quick access"));
    w.press("down");
    assert_eq!(w.cursor_row().as_deref(), Some("p:shell:Recent"));
    w.press("end");
    assert_eq!(w.cursor_row().as_deref(), Some("add"));
}

/// Bug: a screen reader stayed on "Places" while the ring went from row to row, and which place is the one shown was only
/// to be seen.
#[gpui_kit::test]
fn a_screen_reader_hears_the_row_that_the_arrows_are_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.focus();
    w.press("home");
    let mut heard = Vec::new();
    for _ in 0..6 {
        heard.push(testing::heard(&mut w.cx));
        w.press("down");
    }
    assert_eq!(
        heard,
        [
            "Quick access, Heading, level 2",
            "Recent, TreeItem",
            "Gallery, TreeItem",
            "Home, TreeItem, selected",
            "Documents, TreeItem",
            "This PC, TreeItem",
        ]
    );
}

impl World {
    /// Where the top of the row called `label` is laid out, from a fresh frame.
    fn top_of(&mut self, label: &str) -> f32 {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            f32::from(window.find_by_label(label).bounds().top())
        })
    }

    /// How far down the lines under what was folded are still drawn, while they come up.
    fn coming_up(&mut self) -> Option<f32> {
        self.sidebar.read_with(&self.cx, |s, _| match &s.shift {
            Some(Shift::Out { by, .. }) => Some(f32::from(*by)),
            _ => None,
        })
    }

    /// How many lines are coming in under what was opened.
    fn coming_in(&mut self) -> Option<usize> {
        self.sidebar.read_with(&self.cx, |s, _| match &s.shift {
            Some(Shift::In { tall, .. }) => Some(tall.borrow().len()),
            _ => None,
        })
    }

    /// Lets `ms` pass and draws what the list shows then.
    fn rest(&mut self, ms: u64) {
        self.cx.executor().advance_clock(std::time::Duration::from_millis(ms));
        self.cx.run_until_parked();
        self.frame();
    }
}

#[gpui_kit::test]
fn a_section_that_folds_or_opens_takes_what_is_under_it_along(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.focus();
    let open = w.top_of("Local Disk (C:)");
    w.press("home");
    assert_eq!(w.cursor_row().as_deref(), Some("h:Quick access"));

    // With motion reduced a fold is simply there.
    w.press("left");
    let folded = w.top_of("Local Disk (C:)");
    assert!(folded < open && w.coming_up().is_none());
    w.press("right");
    assert!((w.top_of("Local Disk (C:)") - open).abs() < 0.5 && w.coming_in().is_none());

    // Folded: its places are gone, and what was under them comes up from where it was.
    w.cx.update(|_, cx| cx.set_reduce_motion(false));
    w.press("left");
    assert!((w.top_of("Local Disk (C:)") - folded).abs() < 0.5);
    let by = w.coming_up().expect("the lines under the fold are on their way");
    assert!((by - (open - folded)).abs() < 1., "{by} of {}", open - folded);
    w.rest(400);
    assert!(w.coming_up().is_none());

    // Opened: its places come one after another, and what is under them is pushed down as they do.
    w.press("right");
    let lines = w.coming_in().expect("the section's lines are on their way");
    assert!(lines > 0);
    w.frame();
    w.rest(60);
    let half = w.top_of("Local Disk (C:)");
    assert!(
        half > folded + 1. && half < open - 1.,
        "{half} between {folded} and {open}"
    );
    w.rest(400);
    assert!(w.coming_in().is_none());
    assert!((w.top_of("Local Disk (C:)") - open).abs() < 0.5);
}

#[gpui_kit::test]
fn a_folders_folders_come_in_under_it_once_they_are_read_and_nothing_else_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.focus();
    w.cx.update(|_, cx| cx.set_reduce_motion(false));
    let closed = w.top_of("Local Disk (C:)");
    // Home's folders are read after it opens: they come in when they are there.
    w.press("right");
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    assert_eq!(w.coming_in(), Some(2));
    // What is found out about them meanwhile leaves them on their way: Pictures holds a folder after all.
    w.fakes
        .set(HOME, &[("Documents", Some(true)), ("Pictures", Some(true))]);
    w.sidebar.update(&mut w.cx, |s, cx| {
        s.load(HOME.to_string(), cx);
    });
    w.settle(|w| w.expanded("Pictures") == Some(false));
    assert_eq!(w.coming_in(), Some(2));
    w.rest(400);
    assert!(w.coming_in().is_none());
    let opened = w.top_of("Local Disk (C:)");
    assert!(opened > closed);
    // A place the person pins is not what they opened: it is simply there.
    w.pin("C:\\Pinned");
    assert!(w.coming_in().is_none() && w.coming_up().is_none());
    // Closed again, what was under its folders comes up.
    w.press("left");
    assert!(w.coming_up().is_some());
    w.rest(400);
    assert!(w.coming_up().is_none());
}

impl World {
    /// Presses `button` `times` times in a row on the tree's folder at `path`.
    fn press_folder(&mut self, path: &str, button: MouseButton, times: usize) {
        let row = self.row_of(&format!("f:{path}"));
        let press = ClickOptions::new().with_button(button).with_count(times);
        self.cx
            .update(|window, cx| window.click_with_options(("folder", row), press, cx));
    }
}

#[gpui_kit::test]
fn a_click_on_a_folder_of_the_tree_opens_it_there_and_leaves_the_tab_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.focus();
    w.press("right");
    w.settle(|w| w.names().contains(&"> Documents".to_string()));
    let shows_reports = |w: &mut World| w.names().contains(&" > Reports".to_string());
    w.press_folder(DOCS, MouseButton::Left, 1);
    w.settle(shows_reports);
    w.press_folder(DOCS, MouseButton::Left, 1);
    assert!(!shows_reports(&mut w));
    // Pressed twice, as in a list, it is open as well.
    w.press_folder(DOCS, MouseButton::Left, 2);
    w.settle(shows_reports);
    // Pictures is known to hold no folders.
    w.press_folder(&format!("{HOME}\\Pictures"), MouseButton::Left, 1);
    w.cx.run_until_parked();
    assert_eq!(w.path(), HOME);

    // Enter goes there.
    w.press("up");
    w.press("up");
    assert_eq!(w.cursor_row().as_deref(), Some(&*format!("f:{DOCS}")));
    w.press("enter");
    w.settle(|w| w.path() == DOCS);
    assert_eq!(w.explorer.read_with(&w.cx, |e, _| e.panes()[0].tabs.len()), 1);
}

/// #212: with the keyboard in the sidebar, Alt+Enter did nothing.
#[gpui_kit::test]
fn alt_enter_is_for_the_folder_the_keyboard_is_on_or_else_the_one_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // The window answers for the folder shown.
    let of_the_shown = Rc::new(Cell::new(0));
    let sink = of_the_shown.clone();
    w.cx.update(|_, cx| {
        cx.on_action(move |_: &actions::Properties, _| sink.set(sink.get() + 1));
    });

    w.click("Documents");
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
    assert_eq!(w.at_keyboard(), Some(DOCS.into()));
    // The test's window isn't a real one that Properties could lie over, and a notice says that they couldn't be shown.
    w.press("alt-enter");
    assert_eq!((w.notices(), of_the_shown.get()), (1, 0));

    // A click on a folder of the tree leaves the tab where it is.
    w.press("right");
    w.settle(|w| w.names().contains(&"> Reports".to_string()));
    let reports = format!("{DOCS}\\Reports");
    w.press_folder(&reports, MouseButton::Left, 1);
    w.cx.run_until_parked();
    assert_eq!((w.path().as_str(), w.at_keyboard()), (DOCS, Some(reports.into())));

    // A title has no folder of its own.
    w.press("home");
    assert_eq!(w.at_keyboard(), None);
    w.press("alt-enter");
    assert_eq!((w.notices(), of_the_shown.get()), (1, 1));
}

#[gpui_kit::test]
fn a_click_on_a_folder_of_the_tree_goes_there_where_settings_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.cx.update(|_, cx| state::update(cx, |s| s.tree.click_opens = true));
    w.focus();
    w.press("right");
    w.settle(|w| w.names().contains(&"> Documents".to_string()));
    w.press_folder(DOCS, MouseButton::Left, 1);
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
    assert_eq!(w.explorer.read_with(&w.cx, |e, _| e.panes()[0].tabs.len()), 1);
    // Its arrow opens it in the tree, and a click doesn't.
    assert!(!w.names().contains(&" > Reports".to_string()));
}

#[gpui_kit::test]
fn a_middle_click_on_a_folder_of_the_tree_shows_it_in_a_new_tab(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.focus();
    w.press("right");
    w.settle(|w| w.names().contains(&"> Documents".to_string()));
    w.press_folder(DOCS, MouseButton::Middle, 1);
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
    let tabs: Vec<String> = w.explorer.read_with(&w.cx, |e, _| {
        let tabs = e.panes()[0].tabs.iter();
        tabs.filter_map(|&id| Some(e.tab(id)?.location.text().into_owned()))
            .collect()
    });
    assert_eq!(tabs, [HOME, DOCS]);
    let active: Vec<Location> = w
        .rows()
        .iter()
        .filter_map(|r| match r {
            Row::Folder(f) if f.active => Some(f.location.clone()),
            Row::Place(p) if p.active => Some(p.location.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        active,
        [Location::parse(DOCS), Location::parse(DOCS)],
        "the Documents place and its folder in Home's tree"
    );
}

#[gpui_kit::test]
fn an_explorer_change_the_sidebar_does_not_show_rebuilds_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.settle(|w| w.path() == HOME && !w.tab_loading());
    let built = |w: &mut World| w.sidebar.read_with(&w.cx, |s, _| s.built);
    let before = built(&mut w);
    // A selection and a sort change the explorer and the settings, not what the sidebar shows.
    w.explorer.update(&mut w.cx, |e, cx| {
        e.set_selection([format!("{HOME}\\readme.txt")], None, None, cx);
    });
    w.cx.update(|_, cx| state::update(cx, |s| s.folders_at = FoldersAt::Among));
    w.cx.run_until_parked();
    assert_eq!(built(&mut w), before);
    // Another folder does.
    w.explorer.update(&mut w.cx, |e, cx| {
        e.navigate(Location::from_path(DOCS), NavOptions::default(), cx);
    });
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
    assert!(built(&mut w) > before);
}

#[gpui_kit::test]
fn the_tree_follows_the_folder_shown_when_asked_and_keeps_up_with_its_listing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // Off by default: going into Documents opens nothing.
    w.explorer.update(&mut w.cx, |e, cx| {
        e.navigate(
            Location::from_path(format!("{DOCS}\\Reports")),
            NavOptions::default(),
            cx,
        );
    });
    w.settle(|w| w.path() == format!("{DOCS}\\Reports") && !w.tab_loading());
    assert!(w.rows().iter().all(|r| !matches!(r, Row::Folder(_))));
    // On: it opens down to the folder shown, below Home (the closest place), and the folder is marked.
    w.cx.update(|_, cx| state::update(cx, |s| s.sidebar.tree_follows = true));
    w.explorer.update(&mut w.cx, |e, cx| {
        e.navigate(Location::from_path(DOCS), NavOptions::default(), cx);
    });
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
    w.explorer.update(&mut w.cx, |e, cx| {
        e.navigate(
            Location::from_path(format!("{DOCS}\\Reports")),
            NavOptions::default(),
            cx,
        );
    });
    w.settle(|w| w.path() == format!("{DOCS}\\Reports") && !w.tab_loading());
    w.settle(|w| w.names().contains(&" > Reports".to_string()));
    let names = w.names();
    let home = names.iter().position(|n| n == "Home").unwrap();
    assert_eq!(names[home + 1], "> Documents");
    assert_eq!(names[home + 2], " > Reports");
    // Reports is in the tree twice: below Home's Documents and below the Documents place. Both are marked.
    let marked = w.cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_label("Reports")
            .iter()
            .map(ElementSnapshot::selected)
            .collect::<Vec<_>>()
    });
    assert_eq!(marked, [Some(true), Some(true)]);
}

#[gpui_kit::test]
fn a_listing_tells_the_open_folder_which_folders_it_holds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.focus();
    w.press("right");
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    // The source knows Documents and Pictures; the disk's listing of Home also has no more folders, so the
    // same two stay. Make the source stale (it lists one folder fewer) and list Home again.
    w.fakes.set(HOME, &[("Documents", Some(true))]);
    w.explorer.update(&mut w.cx, |e, cx| {
        e.reload(None, cx).detach();
    });
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    // The listing keeps what the tree knew of Documents (it has folders), and still shows Pictures.
    let docs = w.rows().into_iter().find_map(|r| match r {
        Row::Folder(f) if f.name == "Documents" => Some(f),
        _ => None,
    });
    assert_eq!(docs.map(|f| f.has), Some(Some(true)));
}

#[gpui_kit::test]
fn showing_hidden_folders_reads_the_open_ones_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.focus();
    w.press("right");
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    assert_eq!(w.fakes.asked.lock().unwrap().last(), Some(&(HOME.to_string(), false)));
    w.cx.update(|_, cx| state::update(cx, |s| s.show_hidden = true));
    w.settle(|w| w.fakes.times_asked(HOME) == 2);
    assert_eq!(w.fakes.asked.lock().unwrap().last(), Some(&(HOME.to_string(), true)));
}

/// A click on a tag searches with the settings' "show hidden" and exclusions, so its count is of what that finds:
/// asked with them, and again when they change.
#[gpui_kit::test]
fn the_tag_counts_are_asked_with_what_a_search_leaves_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let last = |w: &World| w.fakes.marks_asked.lock().unwrap().last().cloned();
    let exclusions = w.cx.update(|_, cx| state::settings(cx).find_exclusions.clone());
    w.settle(|w| last(w) == Some((false, exclusions.clone())));
    w.cx.update(|_, cx| state::update(cx, |s| s.show_hidden = true));
    w.settle(|w| last(w) == Some((true, exclusions.clone())));
    w.cx.update(|_, cx| state::update(cx, |s| s.find_exclusions = vec!["build".into()]));
    w.settle(|w| last(w) == Some((true, vec!["build".to_string()])));
    let asked = w.fakes.marks_asked.lock().unwrap().len();
    w.cx.update(|_, cx| state::update(cx, |s| s.sidebar.sidebar_tiles = !s.sidebar.sidebar_tiles));
    w.cx.run_until_parked();
    assert_eq!(
        w.fakes.marks_asked.lock().unwrap().len(),
        asked,
        "nothing a search leaves out changed"
    );
}

#[gpui_kit::test]
fn a_folder_that_cannot_be_read_says_so_and_a_search_reports_its_count(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.focus();
    // Windows isn't listed in the fake source for D:, so opening a drive that fails shows the note.
    w.fakes.folders.lock().unwrap().clear();
    w.press("right");
    w.settle(|w| w.names().contains(&"!".to_string()));
    assert!(w.has("Can't look inside") || w.names().contains(&"!".to_string()));
    // A saved search is drawn with its count from instant search, and clicking it asks the find part to run it.
    *w.fakes.count.lock().unwrap() = Some("1,000+".to_string());
    let search = SavedSearch {
        query: "invoice".into(),
        folder: Location::Place(Place::ThisPc),
    };
    let kept = search.clone();
    w.cx.update(|_, cx| persistence::update_app(cx, |app| app.toggle_saved_search(kept)));
    w.settle(|w| matches!(w.rows().iter().find(|r| matches!(r, Row::Search(_))), Some(Row::Search(s)) if s.count.as_deref() == Some("1,000+")));
    assert_eq!(w.role_of("invoice"), Some(Role::Button));
    assert_eq!(w.role_of("Searches"), Some(Role::Heading));
    w.click("invoice");
    assert_eq!(w.events.borrow().last(), Some(&SidebarEvent::RunSavedSearch(search)));
    // The cross takes it out of the sidebar.
    w.click("Remove the saved search “invoice”");
    w.cx.run_until_parked();
    assert!(w.cx.update(|_, cx| persistence::app(cx).unwrap().saved_searches.is_empty()));
    assert!(!w.names().contains(&"# Searches".to_string()));
    // Delete does the same from the keyboard.
    w.cx.update(|_, cx| {
        persistence::update_app(cx, |app| {
            app.toggle_saved_search(SavedSearch {
                query: "report".into(),
                folder: Location::from_path("C:\\"),
            });
        });
    });
    w.cx.run_until_parked();
    w.focus();
    let at = w.rows().iter().position(|r| matches!(r, Row::Search(_))).unwrap();
    w.sidebar.update(&mut w.cx, |s, cx| s.set_cursor(Some(at), cx));
    w.press("delete");
    w.cx.run_until_parked();
    assert!(w.cx.update(|_, cx| persistence::app(cx).unwrap().saved_searches.is_empty()));
}

#[gpui_kit::test]
fn a_secondary_window_removes_no_saved_search_and_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // The main window's state, with the settings `world` chose, and a saved search.
    let mut state =
        w.cx.update(|_, cx| persistence::app(cx).cloned())
            .expect("a saved state");
    state.saved_searches.push(SavedSearch {
        query: "invoice".into(),
        folder: Location::Place(Place::ThisPc),
    });
    let _secondary = w.cx.update(|_, cx| testing::secondary_state(cx, state));
    w.settle(|w| w.has("Remove the saved search “invoice”"));
    // The cross (shown while the pointer is on its row) and Delete leave the saved search where it is, and each
    // says why.
    let before = w.notices();
    let row = w.id_of("invoice");
    w.cx.update(|window, cx| window.hover(row, cx));
    w.cx.run_until_parked();
    w.click("Remove the saved search “invoice”");
    w.cx.run_until_parked();
    assert_eq!(w.notices(), before + 1);
    w.focus();
    let at = w.rows().iter().position(|r| matches!(r, Row::Search(_))).unwrap();
    w.sidebar.update(&mut w.cx, |s, cx| s.set_cursor(Some(at), cx));
    w.press("delete");
    w.cx.run_until_parked();
    assert_eq!(w.notices(), before + 2);
    let kept =
        w.cx.update(|_, cx| persistence::app(cx).map(|a| a.saved_searches.len()));
    assert_eq!(kept, Some(1));
    assert!(w.has("Remove the saved search “invoice”"));
}

#[gpui_kit::test]
fn a_secondary_window_names_no_pin_and_says_why(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let share = r"\\192.168.1.6\share";
    let mut state =
        w.cx.update(|_, cx| persistence::app(cx).cloned())
            .expect("a saved state");
    state.pinned.push(Location::parse(share));
    let _secondary = w.cx.update(|_, cx| testing::secondary_state(cx, state));
    let before = w.notices();
    // Rename in sidebar… closes its box and leaves the pin without a name of its own.
    w.cx.update(|window, cx| pins::ask_name(window, cx, Location::parse(share)));
    w.frame();
    w.press("ctrl-a");
    w.cx.update(|window, cx| window.input("nShare", cx));
    w.cx.run_until_parked();
    w.press("enter");
    w.cx.run_until_parked();
    assert!(!w.has("Name in the sidebar"), "the box closed");
    assert_eq!(w.notices(), before + 1);
    let named =
        w.cx.update(|_, cx| persistence::app(cx).map(|a| a.pin_names.is_empty()));
    assert_eq!(named, Some(true));
    assert!(!w.names().contains(&"nShare".to_string()));
}

impl World {
    /// The tag rows, in order, with their counts.
    fn tag_rows(&mut self) -> Vec<(String, Option<u64>)> {
        self.rows()
            .iter()
            .filter_map(|r| match r {
                Row::Tag(t) => Some((t.name.clone(), t.count)),
                _ => None,
            })
            .collect()
    }
}

#[gpui_kit::test]
fn the_tags_instant_search_lists_show_with_their_counts_and_a_click_finds_what_has_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // 15 tags in the index, most used first: the sidebar shows twelve, with how many items have each.
    let all: Vec<(String, u64)> = (0..15).map(|n| (format!("tag{n:02}"), 100 - n)).collect();
    *w.fakes.tags.lock().unwrap() = Ok(all);
    w.sidebar.update(&mut w.cx, Sidebar::read_tags);
    w.settle(|w| w.tag_rows().len() == 12);
    assert_eq!(w.tag_rows()[0], ("tag00".to_string(), Some(100)));
    assert_eq!(w.tag_rows()[11], ("tag11".to_string(), Some(89)));
    // They come after the drives, with what else finds things.
    let names = w.names();
    let tags_at = names.iter().position(|n| n == "# Tags").expect("a Tags title");
    assert_eq!(names[tags_at + 1], "# tag00");
    assert!(names.iter().position(|n| n == "# This PC").unwrap() < tags_at);
    // Named for a screen reader: the tag, and what a click does with how many have it.
    assert_eq!(w.role_of("Tags"), Some(Role::Heading));
    assert_eq!(w.role_of("tag00"), Some(Role::Button));
    // A click finds what has it, on every drive: a saved search of `tag:"name"` at This PC.
    w.click("tag03");
    assert_eq!(
        w.events.borrow().last(),
        Some(&SidebarEvent::RunSavedSearch(SavedSearch {
            query: "tag:\"tag03\"".into(),
            folder: Location::Place(Place::ThisPc),
        }))
    );
    // The keyboard does the same: Enter on the row it is on.
    w.focus();
    let at = w
        .rows()
        .iter()
        .position(|r| matches!(r, Row::Tag(t) if t.name == "tag05"))
        .unwrap();
    w.sidebar.update(&mut w.cx, |s, cx| s.set_cursor(Some(at), cx));
    w.press("enter");
    assert_eq!(
        w.events.borrow().last(),
        Some(&SidebarEvent::RunSavedSearch(tag_search("tag05")))
    );
}

#[gpui_kit::test]
fn with_no_tags_from_instant_search_the_recent_ones_show_and_setting_a_tag_adds_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // Instant search is off (its answer is an error) and nothing was tagged yet: no section at all.
    w.cx.run_until_parked();
    assert_eq!(w.tag_rows(), Vec::<(String, Option<u64>)>::new());
    assert!(!w.names().contains(&"# Tags".to_string()));
    // Tagging something makes the tag recent, and the sidebar lists it without a count.
    w.cx.update(|window, cx| {
        set_tags(
            window,
            cx,
            vec![format!("{HOME}\\readme.txt")],
            vec!["Work".to_string()],
            Vec::new(),
        );
    });
    w.settle(|w| w.tag_rows() == [("Work".to_string(), None)]);
    assert!(w.has("Work"));
    // Asked again when the recent tags changed (after marks were asked and failed).
    w.settle(|w| *w.fakes.tags_asked.lock().unwrap() >= 2);
    // Instant search answers now: its list wins, with counts.
    *w.fakes.tags.lock().unwrap() = Ok(vec![("Work".to_string(), 7), ("Home".to_string(), 2)]);
    w.cx.update(|window, cx| {
        set_tags(
            window,
            cx,
            vec![format!("{HOME}\\readme.txt")],
            vec!["Later".to_string()],
            Vec::new(),
        );
    });
    w.settle(|w| w.tag_rows() == [("Work".to_string(), Some(7)), ("Home".to_string(), Some(2))]);
}

#[gpui_kit::test]
fn an_arabic_tag_draws_with_its_name_and_the_mirrored_row_still_fills_the_sidebar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    *w.fakes.tags.lock().unwrap() = Ok(vec![("ضريبة".to_string(), 4)]);
    w.sidebar.update(&mut w.cx, Sidebar::read_tags);
    w.settle(|w| w.tag_rows().len() == 1);
    assert_eq!(w.role_of("ضريبة"), Some(Role::Button));
    let ix = w.rows().iter().position(|r| matches!(r, Row::Tag(_))).unwrap();
    let english = w.bounds_of(("tag", ix));
    testing::set_rtl(true);
    w.frame();
    let mirrored = w.bounds_of(("tag", ix));
    // Mirroring changes what is at which end, not how wide the row is.
    assert_eq!(english.size.width, mirrored.size.width);
    assert_eq!(w.role_of("ضريبة"), Some(Role::Button));
    testing::set_rtl(false);
}

fn mark_label(name: &str, color: u32, was: &[&str]) -> glint_model::marks::Label {
    glint_model::marks::Label {
        name: name.into(),
        color,
        was: was.iter().map(|w| (*w).to_string()).collect(),
    }
}

const FILE_A: &str = "C:\\Users\\me\\a.txt";
const FILE_B: &str = "D:\\work\\b.txt";

impl World {
    fn set_labels(&mut self, labels: Vec<glint_model::marks::Label>) {
        self.cx.update(|_, cx| state::update(cx, |s| s.labels = labels));
        self.cx.run_until_parked();
    }

    /// The label rows, in order, with their counts.
    fn label_rows(&mut self) -> Vec<(String, Option<u64>)> {
        self.rows()
            .iter()
            .filter_map(|r| match r {
                Row::Label(l) => Some((l.name.clone(), l.count)),
                _ => None,
            })
            .collect()
    }

    /// Tells the sidebar what the index and the ledger count, and waits for it to be listed.
    fn count_marks(&mut self, labels: &[(&str, u64)], tags: &[(&str, u64)]) {
        let own = |list: &[(&str, u64)]| list.iter().map(|(n, c)| ((*n).to_string(), *c)).collect::<Vec<_>>();
        *self.fakes.marks.lock().unwrap() = Ok((own(labels), own(tags)));
        self.sidebar.update(&mut self.cx, Sidebar::read_tags);
        self.settle(|w| w.fakes.marks.lock().unwrap().is_ok());
        self.cx.run_until_parked();
    }

    /// The keyboard on the tag's row, and its menu opened with the menu key.
    fn open_tag_menu_by_key(&mut self, tag: &str) {
        self.focus();
        let ix = self.row_of(&format!("t:{tag}"));
        self.sidebar.update(&mut self.cx, |s, cx| s.set_cursor(Some(ix), cx));
        self.press("menu");
        self.frame();
    }

    fn dialog_open(&mut self) -> bool {
        self.cx.update(WindowExt::has_active_dialog)
    }

    fn type_into_dialog(&mut self, text: &str) {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.press("ctrl-a", cx);
            if text.is_empty() {
                window.press("backspace", cx);
            } else {
                window.input(text, cx);
            }
        });
        self.cx.run_until_parked();
    }

    fn sets(&mut self) -> Vec<TagsChange> {
        self.fakes.sets.lock().unwrap().clone()
    }
}

#[gpui_kit::test]
fn labels_come_above_tags_in_the_settings_order_with_their_counts_and_a_tag_named_as_one_is_counted_with_it(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.set_labels(vec![
        mark_label("Important", 0x00ef_4444, &["Red"]),
        mark_label("Later", 0x003b_82f6, &[]),
        mark_label("ضريبة", 0x0022_c55e, &[]),
    ]);
    // Important has 3 under its name and 5 under the one it was; Later has none but a 0.16 tag of its name has 2.
    w.count_marks(
        &[("Important", 3), ("red", 5), ("ضريبة", 4)],
        &[("Work", 9), ("Later", 2), ("Red", 1)],
    );
    w.settle(|w| w.label_rows().iter().any(|(_, count)| count.is_some()));
    assert_eq!(
        w.label_rows(),
        [
            ("Important".to_string(), Some(9)),
            ("Later".to_string(), Some(2)),
            ("ضريبة".to_string(), Some(4)),
        ]
    );
    // Above Tags, after the drives; and a tag that is a label (or was one) is not in Tags.
    let names = w.names();
    let at = |what: &str| names.iter().position(|n| n == what).unwrap();
    assert!(at("Recycle Bin") < at("# Labels") && at("# Labels") < at("# Tags"));
    assert_eq!(
        &names[at("# Labels")..at("# Tags") + 2],
        ["# Labels", "~ Important", "~ Later", "~ ضريبة", "# Tags", "# Work"]
    );
    assert_eq!(w.tag_rows(), [("Work".to_string(), Some(9))]);
    // Every row has a role and a name.
    assert_eq!(w.role_of("Labels"), Some(Role::Heading));
    assert_eq!(w.role_of("Label Important, 9"), Some(Role::Button));
    assert_eq!(w.role_of("Label ضريبة, 4"), Some(Role::Button));
}

#[gpui_kit::test]
fn with_no_counts_known_the_labels_have_no_numbers_and_with_no_labels_there_is_no_section(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // Marks can't be counted and neither can the tags: the seven of Settings are listed, each without a number.
    w.set_labels(default_labels());
    let labels = w.label_rows();
    assert_eq!(labels.len(), 7);
    assert_eq!(labels[0], ("Red".to_string(), None));
    assert!(labels.iter().all(|(_, count)| count.is_none()));
    assert_eq!(w.role_of("Label Red"), Some(Role::Button));
    // Marks fail, so the tags are asked of instant search as before, and a tag of a label's name counts for it.
    *w.fakes.tags.lock().unwrap() = Ok(vec![("Work".to_string(), 4), ("red".to_string(), 6)]);
    w.sidebar.update(&mut w.cx, Sidebar::read_tags);
    w.settle(|w| w.tag_rows() == [("Work".to_string(), Some(4))]);
    assert_eq!(w.label_rows()[0], ("Red".to_string(), Some(6)));
    // No label in Settings: no section, no title.
    w.set_labels(Vec::new());
    assert_eq!(w.label_rows(), Vec::<(String, Option<u64>)>::new());
    assert!(!w.names().contains(&"# Labels".to_string()));
}

#[gpui_kit::test]
fn a_press_on_a_label_finds_what_has_it_at_this_pc_by_the_mouse_and_by_enter(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.set_labels(vec![
        mark_label("Important", 0x00ef_4444, &[]),
        mark_label("Later", 0x003b_82f6, &[]),
    ]);
    w.count_marks(&[("Important", 3)], &[]);
    w.settle(|w| w.label_rows()[0].1 == Some(3));
    w.click("Label Important, 3");
    assert_eq!(
        w.events.borrow().last(),
        Some(&SidebarEvent::RunSavedSearch(SavedSearch {
            query: "label:\"Important\"".into(),
            folder: Location::Place(Place::ThisPc),
        }))
    );
    // The keyboard walks the line of labels as it walks the tags' chips: Right from one lands on the next, Enter
    // finds it.
    w.focus();
    let first = w.row_of("l:Important");
    w.sidebar.update(&mut w.cx, |s, cx| s.set_cursor(Some(first), cx));
    w.press("right");
    assert_eq!(w.cursor_row().as_deref(), Some("l:Later"));
    w.press("enter");
    assert_eq!(
        w.events.borrow().last(),
        Some(&SidebarEvent::RunSavedSearch(label_search("Later")))
    );
    // Down leaves the line for what follows (the tags, else the next place).
    w.press("down");
    assert_ne!(w.cursor_row().as_deref(), Some("l:Later"));
}

#[gpui_kit::test]
fn the_mirrored_rows_of_a_label_and_a_tag_with_arabic_names_still_fill_the_sidebar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.set_labels(vec![mark_label("مهم", 0x00ef_4444, &[])]);
    w.count_marks(&[("مهم", 2)], &[("ضريبة", 4)]);
    w.settle(|w| w.label_rows() == [("مهم".to_string(), Some(2))] && w.tag_rows().len() == 1);
    let label_ix = w.row_of("l:مهم");
    let tag_ix = w.row_of("t:ضريبة");
    let english = (w.bounds_of(("label", label_ix)), w.bounds_of(("tag", tag_ix)));
    testing::set_rtl(true);
    w.frame();
    let mirrored = (w.bounds_of(("label", label_ix)), w.bounds_of(("tag", tag_ix)));
    assert_eq!(english.0.size.width, mirrored.0.size.width);
    assert_eq!(english.1.size.width, mirrored.1.size.width);
    assert_eq!(w.role_of("Label مهم, 2"), Some(Role::Button));
    assert_eq!(w.role_of("ضريبة"), Some(Role::Button));
    testing::set_rtl(false);
}

/// A world with the tag "Work" listed, and two files that have it.
fn world_with_work(cx: &mut TestAppContext) -> World {
    let mut w = world(cx);
    w.count_marks(&[], &[("Work", 2)]);
    w.settle(|w| w.tag_rows() == [("Work".to_string(), Some(2))]);
    *w.fakes.tagged.lock().unwrap() = Ok(vec![FILE_A.to_string(), FILE_B.to_string()]);
    w
}

#[gpui_kit::test]
fn the_menu_key_on_a_tags_row_opens_its_two_rows_and_not_the_shared_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world_with_work(cx);
    let before = w.rows();
    w.open_tag_menu_by_key("Work");
    assert!(w.has("Rename everywhere…") && w.has("Take off every file…"));
    assert!(
        w.requests.borrow().is_empty(),
        "the shared folder menu was not asked for"
    );
    // Nothing is searched until a row is chosen; Escape closes it and changes nothing.
    assert!(w.fakes.tagged_asked.lock().unwrap().is_empty());
    w.press("escape");
    assert!(!w.has("Rename everywhere…"));
    assert_eq!(w.rows(), before);
    // Shift+F10 and the pointer open it as well.
    w.press("shift-f10");
    w.frame();
    assert!(w.has("Take off every file…"));
    w.press("escape");
    let id = w.id_of("Work");
    w.cx.update(|window, cx| window.right_click(id, cx));
    w.frame();
    assert!(w.has("Rename everywhere…"));
}

#[gpui_kit::test]
fn rename_everywhere_asks_set_tags_once_with_the_paths_found_and_an_empty_or_unchanged_name_asks_nothing(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let mut w = world_with_work(cx);
    w.open_tag_menu_by_key("Work");
    w.click("Rename everywhere…");
    // The dialog opens at once; it is ready when it has stopped saying it is finding.
    w.settle(|w| w.dialog_open() && !w.has("Finding what has “Work”…"));
    assert_eq!(*w.fakes.tagged_asked.lock().unwrap(), ["Work".to_string()]);
    assert!(w.has("New name"));
    // Empty, the same, the same in another case: refused in the dialog, which stays.
    for refused in ["", "Work", "  work "] {
        w.type_into_dialog(refused);
        w.press("enter");
        w.cx.run_until_parked();
        assert!(w.dialog_open(), "{refused:?} is refused");
        assert!(w.has("Give the tag another name"));
        assert!(w.sets().is_empty(), "{refused:?} asks nothing");
    }
    // A new name: one change over what the source gave, adding it and taking the old one off.
    w.type_into_dialog("Projects");
    w.press("enter");
    w.settle(|w| !w.sets().is_empty());
    assert_eq!(
        w.sets(),
        [(
            vec![FILE_A.to_string(), FILE_B.to_string()],
            vec!["Projects".to_string()],
            vec!["Work".to_string()]
        )]
    );
    assert!(!w.dialog_open(), "Rename closes the dialog");
}

#[gpui_kit::test]
fn take_off_every_file_asks_with_the_number_and_yes_takes_the_tag_off_those_paths_and_no_does_nothing(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let mut w = world_with_work(cx);
    // No: nothing is changed.
    w.open_tag_menu_by_key("Work");
    w.click("Take off every file…");
    // The dialog opens at once; it is ready when it has stopped saying it is finding.
    w.settle(|w| w.dialog_open() && !w.has("Finding what has “Work”…"));
    assert!(w.has("Take off “Work”"), "the dialog is about the tag");
    let said = w.cx.update(|window, _| {
        window
            .try_find_by_label("Take off “Work”")
            .and_then(|e| e.description().map(str::to_string))
    });
    assert_eq!(said.as_deref(), Some("Take “Work” off 2 items?"));
    w.click("Cancel");
    w.cx.run_until_parked();
    assert!(!w.dialog_open());
    assert_eq!(w.sets(), Vec::<(Vec<String>, Vec<String>, Vec<String>)>::new());
    // Yes: the tag comes off every path the source gave, as one change.
    w.open_tag_menu_by_key("Work");
    w.click("Take off every file…");
    // The dialog opens at once; it is ready when it has stopped saying it is finding.
    w.settle(|w| w.dialog_open() && !w.has("Finding what has “Work”…"));
    w.click("Take off");
    w.settle(|w| !w.sets().is_empty());
    assert_eq!(
        w.sets(),
        [(
            vec![FILE_A.to_string(), FILE_B.to_string()],
            Vec::new(),
            vec!["Work".to_string()]
        )]
    );
}

#[gpui_kit::test]
fn while_the_files_with_a_tag_are_being_found_both_dialogs_say_so_and_their_button_waits(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world_with_work(cx);
    let finding = "Finding what has “Work”…";
    for (row, button, id) in [
        ("Rename everywhere…", "Rename", "rename-tag-ok"),
        ("Take off every file…", "Take off", "take-off-tag-ok"),
    ] {
        let (hold, gate) = async_channel::bounded::<()>(1);
        *w.fakes.tagged_hold.lock().unwrap() = Some(gate);
        w.fakes.tagged_asked.lock().unwrap().clear();
        w.open_tag_menu_by_key("Work");
        w.click(row);
        w.settle(|w| w.dialog_open() && !w.fakes.tagged_asked.lock().unwrap().is_empty());
        // Hanging: the words are where the count or the button would be, and the button can't act.
        w.frame();
        assert!(w.has(finding), "{row}: says it is finding");
        assert_eq!(w.role_of(finding), Some(Role::Status), "{row}");
        assert_eq!(
            w.cx.update(|window, _| window.find(id).disabled()),
            Some(true),
            "{row}: {button} waits"
        );
        w.press("enter");
        w.cx.run_until_parked();
        assert!(w.sets().is_empty(), "{row}: Enter waits too");
        // Answered: the words go, the button acts.
        drop(hold);
        w.settle(|w| !w.has(finding));
        assert_ne!(
            w.cx.update(|window, _| window.find(id).disabled()),
            Some(true),
            "{row}: {button} can act"
        );
        w.click("Cancel");
        w.cx.run_until_parked();
        assert!(!w.dialog_open());
    }
    *w.fakes.tagged_hold.lock().unwrap() = None;
    assert_eq!(w.sets(), Vec::<(Vec<String>, Vec<String>, Vec<String>)>::new());
}

impl World {
    fn notices(&mut self) -> usize {
        self.frame();
        self.cx.update(|window, cx| window.notifications(cx).len())
    }

    /// Takes down the notices that say finding what has a tag failed, and says how many there were.
    fn take_down_failures(&mut self) -> usize {
        let before = self.notices();
        self.cx
            .update(WindowExt::remove_notification::<interact::TagSearchFailed>);
        testing::settle_notifications(&mut self.cx);
        before - self.notices()
    }

    /// Chooses `row` of the tag Work's menu, and waits for the notice that replaces its dialog.
    fn choose_and_be_told(&mut self, row: &str) {
        let before = self.notices();
        self.open_tag_menu_by_key("Work");
        self.click(row);
        self.settle(|w| w.notices() == before + 1);
        assert!(!self.dialog_open(), "{row} opened nothing");
    }
}

#[gpui_kit::test]
fn a_source_that_finds_nothing_says_so_and_opens_no_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world_with_work(cx);
    *w.fakes.tagged.lock().unwrap() = Ok(Vec::new());
    for row in ["Rename everywhere…", "Take off every file…"] {
        w.choose_and_be_told(row);
        assert_eq!(w.take_down_failures(), 0, "{row}: finding nothing is no failure");
    }
    assert_eq!(w.sets(), Vec::<(Vec<String>, Vec<String>, Vec<String>)>::new());
}

#[gpui_kit::test]
fn a_question_that_comes_up_while_a_tags_files_are_found_stays_when_the_dialog_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world_with_work(cx);
    *w.fakes.tagged.lock().unwrap() = Ok(Vec::new());
    for row in ["Rename everywhere…", "Take off every file…"] {
        let (hold, gate) = async_channel::bounded::<()>(1);
        *w.fakes.tagged_hold.lock().unwrap() = Some(gate);
        w.open_tag_menu_by_key("Work");
        w.click(row);
        w.settle(|w| w.has("Finding what has “Work”…"));
        w.cx.update(crate::dialogs::interrupt);
        let before = w.notices();
        // Nothing has the tag: the dialog gives way to a notice.
        drop(hold);
        w.settle(|w| w.notices() == before + 1);
        assert!(w.has("Sure?"), "{row}");
        assert!(!w.has("Finding what has “Work”…"), "{row}");
        w.click("Cancel");
        w.settle(|w| !w.dialog_open());
    }
}

#[gpui_kit::test]
fn a_search_that_fails_says_it_failed_and_not_that_nothing_has_the_tag(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world_with_work(cx);
    for failure in [CoreError::failed("The index is off"), CoreError::SearchNotReady] {
        *w.fakes.tagged.lock().unwrap() = Err(failure.clone());
        for row in ["Rename everywhere…", "Take off every file…"] {
            w.choose_and_be_told(row);
            assert_eq!(w.take_down_failures(), 1, "{failure:?}: {row} says the search failed");
        }
    }
    assert_eq!(w.sets(), Vec::<(Vec<String>, Vec<String>, Vec<String>)>::new());
}

#[gpui_kit::test]
fn setting_a_tag_reads_the_counts_again_labels_included(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.set_labels(vec![mark_label("Important", 0x00ef_4444, &[])]);
    w.count_marks(&[("Important", 1)], &[]);
    w.settle(|w| w.label_rows() == [("Important".to_string(), Some(1))]);
    // Something was marked: the index now counts more, and TagsChanged makes the sidebar ask again.
    *w.fakes.marks.lock().unwrap() = Ok((vec![("Important".to_string(), 5)], vec![("Work".to_string(), 2)]));
    w.cx.update(|window, cx| {
        set_tags(
            window,
            cx,
            vec![FILE_A.to_string()],
            vec!["Work".to_string()],
            Vec::new(),
        );
    });
    w.settle(|w| w.label_rows() == [("Important".to_string(), Some(5))] && w.tag_rows().len() == 1);
}

#[gpui_kit::test]
fn a_shares_connection_is_listed_with_the_drives_and_the_add_button_asks_for_the_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let remotes = vec![RemoteConnection {
        id: "nas".into(),
        name: "NAS".into(),
        endpoint: "\\\\nas\\photos".into(),
        ..Default::default()
    }];
    w.cx.update(|_, cx| persistence::update_app(cx, |app| app.remotes = remotes));
    w.settle(|w| w.names().contains(&"NAS".to_string()));
    let names = w.names();
    assert!(!names.contains(&"# Remote".to_string()), "{names:?}");
    assert_eq!(names.last().map(String::as_str), Some("+ add"));
    w.click("Add a remote connection");
    assert_eq!(w.events.borrow().last(), Some(&SidebarEvent::AddConnection));
    // A connection's menu is the shared folder menu, asked of the window for the share.
    let id = w.id_of("NAS");
    w.cx.update(|window, cx| window.right_click(id, cx));
    assert!(
        matches!(w.requests.borrow().last(), Some(SidebarRequest::ContextMenu { path, .. }) if path.text() == "\\\\nas\\photos"),
        "{:?}",
        w.requests.borrow()
    );
}

#[gpui_kit::test]
fn arabic_names_draw_and_the_arabic_interface_mirrors(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.pin("D:\\تقارير");
    w.focus();
    w.press("right");
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    // English: the open Home's arrow is by the start (left) edge of the place, the label to its right.
    let home_ix = w.rows().iter().position(|r| r.key() == format!("p:{HOME}")).unwrap();
    let arrow_en = w.x_of(("arrow", home_ix));
    let label_en = w.x_of(("place", home_ix));
    assert!(arrow_en < label_en);
    testing::set_rtl(true);
    w.frame();
    let ix = w.rows().iter().position(|r| r.key() == format!("p:{HOME}")).unwrap();
    let arrow_ar = w.x_of(("arrow", ix));
    let place_ar = w.x_of(("place", ix));
    assert!(
        arrow_ar > place_ar,
        "the arrow is at the start edge, which is the right in Arabic"
    );
    // The Arabic folder keeps its plain name for the screen reader and is drawn.
    assert_eq!(w.role_of("تقارير"), Some(Role::TreeItem));
    // Right closes in the mirrored interface and Left opens: the keys follow the reading direction. (The places
    // are named in Arabic now, so the rows are asked rather than the accessibility tree.)
    let home = Location::parse(HOME);
    let home_open = |w: &mut World| w.rows().iter().any(|r| r.tree_path() == Some(&home) && r.is_open());
    assert!(home_open(&mut w));
    w.press("right");
    assert!(!home_open(&mut w));
    w.press("left");
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    assert!(home_open(&mut w));
    testing::set_rtl(false);
}

impl World {
    fn row_of(&mut self, key: &str) -> usize {
        self.rows().iter().position(|r| r.key() == key).expect("a row")
    }

    fn bounds_of(&mut self, id: impl Into<ElementId>) -> Bounds<Pixels> {
        let id = id.into();
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.find(id).bounds()
        })
    }

    /// Drags `files` over the middle of element `id` (entering, then moving), as File Explorer would.
    fn drag_over(&mut self, answers: &DropAnswers, files: &[PathBuf], id: impl Into<ElementId>) {
        let at = self.bounds_of(id).center();
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        let paths = files.to_vec();
        self.cx.update(|window, cx| {
            crate::drops::dispatch(DropEvent::Leave, answers, window, cx);
            crate::drops::dispatch(DropEvent::Enter { paths, x, y }, answers, window, cx);
            crate::drops::dispatch(DropEvent::Over { x, y }, answers, window, cx);
        });
        self.frame();
    }

    fn drop_at(&mut self, answers: &DropAnswers, files: &[PathBuf], id: impl Into<ElementId>, effect: DropEffect) {
        let at = self.bounds_of(id).center();
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        let (paths, drag) = (files.to_vec(), testing::drag_for(effect));
        self.cx.update(|window, cx| {
            crate::drops::dispatch(DropEvent::Drop { paths, x, y, drag }, answers, window, cx);
        });
        self.cx.run_until_parked();
    }

    /// Moves the files that are dragged to `at`.
    fn drag_on(&mut self, answers: &DropAnswers, at: Point<Pixels>) {
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        self.cx.update(|window, cx| {
            crate::drops::dispatch(DropEvent::Over { x, y }, answers, window, cx);
        });
        self.frame();
    }

    fn lit(&mut self) -> Option<String> {
        self.sidebar.read_with(&self.cx, |s, _| s.drop_hover.clone())
    }

    fn cursor_row_ix(&mut self) -> usize {
        self.sidebar
            .read_with(&self.cx, |s, _| s.cursor)
            .expect("the keyboard is on a row")
    }
}

#[gpui_kit::test]
fn the_menu_key_and_shift_f10_ask_for_the_menu_at_the_rows_bottom_start_corner(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.focus();
    assert_eq!(w.cursor_row().as_deref(), Some(&*format!("p:{HOME}")));
    let ix = w.row_of(&format!("p:{HOME}"));
    let row = w.bounds_of(("place", ix));
    w.press("menu");
    let asked = |w: &World| w.requests.borrow().clone();
    let first = asked(&w);
    assert_eq!(first.len(), 1, "{first:?}");
    let SidebarRequest::ContextMenu { path, position, .. } = first[0].clone();
    assert_eq!(path.text(), HOME);
    assert!(
        (f32::from(position.x) - f32::from(row.left())).abs() < 1.5,
        "the start edge"
    );
    let below = f32::from(position.y) - f32::from(row.bottom());
    assert!((0. ..4.).contains(&below), "just under the row: {below}");
    // Shift+F10 is the same; F10 alone is not.
    w.press("f10");
    assert_eq!(asked(&w).len(), 1);
    w.press("shift-f10");
    assert_eq!(asked(&w).len(), 2);
    assert_eq!(asked(&w)[1], first[0]);
    // On a folder in the tree it asks for that folder; in Arabic the start edge is the right one.
    w.press("right");
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    w.press("down");
    testing::set_rtl(true);
    w.frame();
    let ix = w.cursor_row_ix();
    let row = w.bounds_of(("folder", ix));
    w.press("menu");
    let last = asked(&w).pop().expect("a request");
    let SidebarRequest::ContextMenu { path, position, .. } = last;
    assert!(path.text().starts_with(HOME), "{path:?}");
    assert!(
        (f32::from(position.x) - f32::from(row.right())).abs() < 1.5,
        "the right edge in Arabic"
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn ejecting_goes_through_the_explorer_and_the_button_is_a_tab_stop(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // Each button does what it is for, and the place the keyboard was on is not opened as well.
    let documents = w.row_of(&format!("p:{DOCS}"));
    w.sidebar.update(&mut w.cx, |s, cx| s.set_cursor(Some(documents), cx));
    w.focus();
    w.cx.update(Window::focus_next);
    w.frame();
    w.press("enter");
    w.cx.run_until_parked();
    assert!(w.has("Save current layout as…"), "the Workspaces menu is open");
    assert_eq!(w.path(), HOME);
    w.press("escape");
    // From the button the arrows don't open the place's folders, unseen: Up goes back to the places.
    w.cx.update(Window::focus_next);
    w.frame();
    let closed = w.names();
    w.press("right");
    w.cx.run_until_parked();
    assert_eq!(w.names(), closed);
    w.press("up");
    assert_eq!(w.cursor_row(), Some(format!("p:{HOME}")));
    w.press("right");
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    w.press("left");
    w.cx.run_until_parked();
    assert_eq!(w.names(), closed);
    w.sidebar.update(&mut w.cx, |s, cx| s.set_cursor(Some(documents), cx));
    // Tab moves from the list through the Workspaces button (at the top) on to the eject button of the removable
    // drive, which then shows.
    w.focus();
    w.cx.update(Window::focus_next);
    w.frame();
    let sidebar = w.sidebar.clone();
    let on_button =
        w.cx.update(|window, cx| sidebar.read(cx).eject_focus.values().any(|h| h.is_focused(window)));
    assert!(!on_button, "the Workspaces button comes first");
    w.cx.update(Window::focus_next);
    w.frame();
    let sidebar = w.sidebar.clone();
    let on_button =
        w.cx.update(|window, cx| sidebar.read(cx).eject_focus.values().any(|h| h.is_focused(window)));
    assert!(on_button, "Tab reaches the eject button");
    assert_eq!(w.disk.ejected(), Vec::<String>::new());
    w.press("enter");
    w.cx.run_until_parked();
    assert_eq!(w.disk.ejected(), ["E:\\"], "ejected through the explorer's source");
    assert_eq!(w.path(), HOME);
    // The mouse does the same.
    w.click("Eject Photos (E:)");
    w.cx.run_until_parked();
    assert_eq!(w.disk.ejected().len(), 2);
}

/// What a row has over it is pressed for itself: the row's place isn't opened, nor its search run.
#[gpui_kit::test]
fn a_press_on_a_rows_button_is_not_one_on_the_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.disk.folder("E:\\", Vec::new());
    let search = SavedSearch {
        query: "invoice".into(),
        folder: Location::default(),
    };
    w.cx.update(|_, cx| persistence::update_app(cx, |app| app.toggle_saved_search(search)));
    w.click("Documents");
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
    // It is seen while the pointer is on the row.
    let press = |w: &mut World, button: &str, row: (&'static str, usize)| {
        let at = w.bounds_of(row).center();
        w.cx.simulate_mouse_move(at, None, Modifiers::default());
        w.click(button);
        w.cx.run_until_parked();
    };
    let drive = w.row_of("p:E:\\");
    press(&mut w, "Eject Photos (E:)", ("place", drive));
    assert_eq!((w.disk.ejected().len(), w.path()), (1, DOCS.to_string()));
    let search = w.row_of("s:\ninvoice");
    press(&mut w, "Remove the saved search “invoice”", ("search", search));
    assert!(!w.names().contains(&"? invoice".to_string()));
    assert_eq!(*w.events.borrow(), []);
    // A place's arrow opens the tree, as File Explorer's does.
    let home = w.row_of(&format!("p:{HOME}"));
    w.cx.update(|window, cx| window.click(("arrow", home), cx));
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    assert_eq!(w.path(), DOCS);
}

#[gpui_kit::test]
fn files_dropped_on_a_place_or_a_tree_folder_are_copied_or_moved_into_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.disk.folder(
        "D:\\Inbox",
        vec![file("D:\\Inbox", "a.txt", 3, 1), file("D:\\Inbox", "ملف.txt", 3, 1)],
    );
    let files = vec![PathBuf::from("D:\\Inbox\\a.txt"), PathBuf::from("D:\\Inbox\\ملف.txt")];
    let answers = DropAnswers::default();
    let docs = w.row_of(&format!("p:{DOCS}"));
    // Over Documents: the drag says where it goes, and the row is lit.
    w.drag_over(&answers, &files, ("place", docs));
    match answers.get() {
        Answer::Accept(under) => {
            assert_eq!(under.name, "Documents");
            assert_eq!(under.copy, "Copy to %1");
            assert_eq!(under.moves, "Move to %1");
            assert_eq!(under.place, DropPlace::Folder { drive: "C:".into() });
        }
        other => panic!("expected Accept, got {other:?}"),
    }
    assert_eq!(w.lit(), Some(format!("p:{DOCS}")));
    // A copy leaves the files where they were.
    w.drop_at(&answers, &files, ("place", docs), DropEffect::Copy);
    w.settle(|w| w.disk.names(DOCS).contains(&"ملف.txt".to_string()));
    assert_eq!(w.lit(), None, "the highlight goes with the drop");
    assert!(w.disk.names("D:\\Inbox").contains(&"a.txt".to_string()));
    // Shift moves them.
    w.disk.folder("D:\\Box", vec![file("D:\\Box", "b.txt", 3, 1)]);
    let moved = vec![PathBuf::from("D:\\Box\\b.txt")];
    w.drag_over(&answers, &moved, ("place", docs));
    w.drop_at(&answers, &moved, ("place", docs), DropEffect::Move);
    w.settle(|w| w.disk.names(DOCS).contains(&"b.txt".to_string()));
    assert_eq!(w.disk.names("D:\\Box"), Vec::<String>::new());
    // A folder in the tree takes them too, and a folder that already holds them refuses.
    w.focus();
    w.press("right");
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    let pictures = w.row_of(&format!("f:{HOME}\\Pictures"));
    w.drag_over(&answers, &files, ("folder", pictures));
    assert!(matches!(answers.get(), Answer::Accept(u) if u.name == "Pictures"));
    let home_files = vec![PathBuf::from(format!("{HOME}\\readme.txt"))];
    let home = w.row_of(&format!("p:{HOME}"));
    w.drag_over(&answers, &home_files, ("place", home));
    assert_eq!(answers.get(), Answer::Refuse, "already in Home");
    assert_eq!(w.lit(), None);
}

#[gpui_kit::test]
fn a_pinned_folder_in_a_zip_takes_files_and_one_in_a_rar_does_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let (yes, no) = (r"D:\pack.zip\2024", r"D:\old.rar\2024");
    w.pin(yes);
    w.pin(no);
    let files = vec![PathBuf::from(r"D:\Inbox\a.txt")];
    let answers = DropAnswers::default();
    let row = w.row_of(&format!("p:{no}"));
    w.drag_over(&answers, &files, ("place", row));
    assert_eq!((answers.get(), w.lit()), (Answer::Refuse, None));
    let row = w.row_of(&format!("p:{yes}"));
    w.drag_over(&answers, &files, ("place", row));
    assert!(matches!(answers.get(), Answer::Accept(under) if under.name == "2024" && under.copy == "Add to %1"));
    w.drop_at(&answers, &files, ("place", row), DropEffect::Copy);
    let added = w.disk.additions();
    let added: Vec<_> = added
        .iter()
        .map(|(add, _)| (&add.archive, add.folder.as_str()))
        .collect();
    assert_eq!(added, [(&PathBuf::from(r"D:\pack.zip"), "2024")]);
}

#[gpui_kit::test]
fn files_that_rest_on_a_closed_folder_open_it_in_the_tree(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let pictures = format!("{HOME}\\Pictures");
    w.disk.folder(&pictures, Vec::new());
    // They are in Home already, which doesn't take them, and are to go further in.
    let files = vec![PathBuf::from(format!("{HOME}\\readme.txt"))];
    let answers = DropAnswers::default();
    let (home, documents) = (w.row_of(&format!("p:{HOME}")), w.row_of(&format!("p:{DOCS}")));
    let rest = |w: &mut World, times: f32| {
        w.cx.executor()
            .advance_clock(crate::components::held_files::SPRING_DELAY.mul_f32(times));
        w.cx.run_until_parked();
    };
    // What they only pass over stays closed.
    w.drag_over(&answers, &files, ("place", documents));
    rest(&mut w, 0.8);
    w.drag_over(&answers, &files, ("place", home));
    assert_eq!(answers.get(), Answer::Refuse);
    rest(&mut w, 0.8);
    assert!(w.rows().iter().all(|row| !row.is_open()));
    rest(&mut w, 0.4);
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    assert!(!w.names().contains(&"> Reports".to_string()));
    let inside = w.row_of(&format!("f:{pictures}"));
    w.drag_over(&answers, &files, ("folder", inside));
    w.drop_at(&answers, &files, ("folder", inside), DropEffect::Move);
    w.settle(|w| w.disk.names(&pictures) == ["readme.txt"]);
}

#[gpui_kit::test]
fn a_row_that_comes_under_the_files_held_waits_for_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let files = vec![PathBuf::from(format!("{HOME}\\readme.txt"))];
    let answers = DropAnswers::default();
    let rest = |w: &mut World, times: f32| {
        w.cx.executor()
            .advance_clock(crate::components::held_files::SPRING_DELAY.mul_f32(times));
        w.cx.run_until_parked();
    };
    let open = |w: &mut World| -> Vec<String> { w.rows().iter().filter(|row| row.is_open()).map(Row::key).collect() };
    let (home, documents) = (format!("p:{HOME}"), format!("p:{DOCS}"));
    let held = w.row_of("p:C:\\");
    w.drag_over(&answers, &files, ("place", held));
    rest(&mut w, 0.5);
    // Home's two folders come in above, so Documents is where the drive was.
    w.sidebar.update(&mut w.cx, |sidebar, cx| {
        sidebar.toggle_folder(&Location::parse(HOME), Some(true), cx);
    });
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    assert_eq!(w.row_of(&documents), held);
    w.drag_over(&answers, &files, ("place", held));
    rest(&mut w, 0.8);
    assert_eq!(open(&mut w), [home.as_str()]);
    rest(&mut w, 0.4);
    // It is in Home's tree as well.
    assert_eq!(open(&mut w), [home, format!("f:{DOCS}"), documents]);
}

/// Bug: a place that opened under the files on their way put its folders where the next place had been, and the drop meant for
/// that went into one of them.
#[gpui_kit::test]
fn files_go_where_they_were_brought_though_rows_come_in_under_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.disk.folder(
        "D:\\Inbox",
        vec![file("D:\\Inbox", "b.txt", 3, 1), file("D:\\Inbox", "c.txt", 3, 1)],
    );
    let answers = DropAnswers::default();
    let goes_to = |answers: &DropAnswers| match answers.get() {
        Answer::Accept(under) => Some(under.name),
        Answer::Refuse | Answer::Unknown => None,
    };
    let toggle = |w: &mut World, open: bool| {
        w.sidebar.update(&mut w.cx, |sidebar, cx| {
            sidebar.toggle_folder(&Location::parse(HOME), Some(open), cx);
        });
        w.settle(|w| w.names().contains(&"> Pictures".to_string()) == open);
        w.frame();
    };
    let documents = format!("p:{DOCS}");
    let (ix, files) = (w.row_of(&documents), [PathBuf::from("D:\\Inbox\\b.txt")]);
    let at = w.bounds_of(("place", ix)).center();
    w.drag_over(&answers, &files, ("place", ix));
    toggle(&mut w, true);
    let came_up = w.rows()[ix].key();
    assert_ne!(came_up, documents);
    // They tremble, and are dropped: into the folder that the drag picture names, and that is lit further down.
    w.drag_on(&answers, at + point(px(2.), px(2.)));
    assert_eq!(goes_to(&answers).as_deref(), Some("Documents"));
    assert_eq!(w.lit(), Some(documents.clone()));
    w.drop_at(&answers, &files, ("folder", ix), DropEffect::Move);
    w.settle(|w| w.disk.names(DOCS).contains(&"b.txt".to_string()));
    // Moved on to what has come up there, they are for that as soon as a person can have seen it, also while they rest.
    toggle(&mut w, false);
    let files = [PathBuf::from("D:\\Inbox\\c.txt")];
    w.drag_over(&answers, &files, ("place", ix));
    toggle(&mut w, true);
    w.drag_on(&answers, at + point(px(9.), px(0.)));
    assert_eq!((goes_to(&answers), w.lit()), (None, None));
    w.cx.executor().advance_clock(crate::drops::SEEN);
    w.cx.run_until_parked();
    assert!(goes_to(&answers).is_some());
    assert_eq!(w.lit(), Some(came_up));
}

/// Bug: a click on a file closed the menu of a saved search, and the keyboard went back to the sidebar: Delete then took the
/// search out, and the file stayed.
#[gpui_kit::test]
fn a_press_beside_a_menu_leaves_the_keyboard_where_it_goes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let search = SavedSearch {
        query: "invoice".into(),
        folder: Location::default(),
    };
    w.cx.update(|_, cx| persistence::update_app(cx, |app| app.toggle_saved_search(search)));
    w.cx.run_until_parked();
    let at = w.row_of("s:\ninvoice");
    w.right_click(("search", at));
    assert!(w.has("Remove from the sidebar"));
    let button = w.bounds_of("workspaces").center();
    w.cx.update(|window, cx| window.pointer_down(button, MouseButton::Left, cx));
    w.cx.run_until_parked();
    w.frame();
    assert!(!w.has("Remove from the sidebar"));
    let sidebar = w.sidebar.clone();
    assert!(!w.cx.update(|window, cx| sidebar.read(cx).focus.is_focused(window)));
    w.press("delete");
    w.cx.run_until_parked();
    assert!(w.has("Remove the saved search “invoice”"));
    // Escape gives it back to the rows.
    w.right_click(("search", at));
    w.press("escape");
    w.cx.run_until_parked();
    assert!(w.cx.update(|window, cx| sidebar.read(cx).focus.is_focused(window)));
}

#[gpui_kit::test]
fn views_and_titles_refuse_files_and_the_bin_takes_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.disk.folder("D:\\Inbox", vec![file("D:\\Inbox", "a.txt", 3, 1)]);
    let files = vec![PathBuf::from("D:\\Inbox\\a.txt")];
    let answers = DropAnswers::default();
    // Recent, Gallery and the This PC title take nothing.
    for (key, id) in [
        ("p:shell:Recent", "place"),
        ("p:shell:Gallery", "place"),
        ("h:This PC", "heading"),
    ] {
        let ix = w.row_of(key);
        w.drag_over(&answers, &files, (id, ix));
        assert_eq!(answers.get(), Answer::Refuse, "{key}");
        assert_eq!(w.lit(), None, "{key}");
    }
    // The Recycle Bin always moves.
    let bin = w.row_of(&format!("p:{RECYCLE_BIN}"));
    w.drag_over(&answers, &files, ("place", bin));
    assert!(matches!(answers.get(), Answer::Accept(u) if u.place == DropPlace::RecycleBin && u.name == "Recycle Bin"));
    // A drop on the Recycle Bin recycles them.
    w.drag_over(&answers, &files, ("place", bin));
    w.drop_at(&answers, &files, ("place", bin), DropEffect::Move);
    w.settle(|w| !w.disk.names("D:\\Inbox").contains(&"a.txt".to_string()));
    assert_eq!(w.disk.bin_names(), ["a.txt"]);
}

#[gpui_kit::test]
fn the_icons_the_sidebar_draws_are_in_the_embedded_assets(_cx: &mut TestAppContext) {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [
        IconName::Clock,
        IconName::Images,
        IconName::Folder,
        IconName::FolderOpen,
        IconName::Trash,
        IconName::Unplug,
        IconName::Monitor,
        IconName::ChevronDown,
        IconName::ChevronLeft,
        IconName::ChevronRight,
        IconName::LoaderCircle,
        IconName::Plus,
        IconName::Search,
        IconName::X,
        IconName::Pin,
        IconName::PinOff,
        IconName::ClipboardCopy,
        IconName::SquarePlus,
        IconName::TextSearch,
        IconName::PlugZap,
        IconName::PencilOff,
        IconName::Archive,
        IconName::DatabaseBackup,
        IconName::RefreshCw,
        IconName::Copy,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

#[gpui_kit::test]
fn a_folder_with_a_label_has_its_color_and_follows_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let red = Marks {
        label: Some("Red".into()),
        ..Marks::default()
    };
    w.fakes.marks_of.lock().unwrap().insert(r"D:\Work".into(), red.clone());
    w.cx.update(|_, cx| state::update(cx, |s| s.labels = default_labels()));
    w.pin(r"D:\Work");
    let is_red = |w: &mut World| testing::has_id(&mut w.cx, labeled_in(theme::label_tone(0x00ef_4444)));
    w.settle(is_red);
    w.fakes.marks_of.lock().unwrap().clear();
    w.cx.update(|_, cx| {
        let paths = vec![r"d:\work".to_string()];
        tags::hub(cx).update(cx, |_, cx| cx.emit(tags::TagsChanged { paths }));
    });
    w.settle(|w| !is_red(w));
    // The folders of the tree have theirs as well.
    let pictures = format!("{HOME}\\Pictures");
    w.fakes.marks_of.lock().unwrap().insert(pictures, red);
    w.focus();
    w.press("right");
    w.settle(|w| w.names().contains(&"> Pictures".to_string()));
    w.settle(is_red);
}

/// Issue #140. Documents looks as Glint draws it until a person chooses an icon for it.
#[gpui_kit::test]
fn a_folder_has_the_icon_it_was_given_in_windows_and_so_has_documents(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.pin(r"D:\Work");
    for path in [r"D:\Work", DOCS] {
        assert!(!testing::has_given_icon(&mut w.cx), "{path}");
        testing::give_icon(&w.disk, path);
        w.explorer.update(&mut w.cx, Explorer::look_again);
        w.settle(|w| testing::has_given_icon(&mut w.cx));
        w.disk.give_icon(path, None);
        w.explorer.update(&mut w.cx, Explorer::look_again);
        w.settle(|w| !testing::has_given_icon(&mut w.cx));
    }
    let asked = w.disk.take_icons_asked();
    assert!(
        !asked.is_empty() && asked.iter().all(|(_, reach)| *reach == Reach::Near),
        "naming a folder asks nothing over the network: {asked:?}"
    );
}

mod workspace_tests {
    use super::*;
    use crate::components::sidebar::workspaces;
    use crate::explorer::TabId;
    use glint_model::store::ViewMode;

    /// Every pane's tabs, as (folder, view) pairs.
    fn layout(w: &mut World) -> Vec<Vec<(String, ViewMode)>> {
        w.explorer.read_with(&w.cx, |e, _| {
            e.panes()
                .iter()
                .map(|p| {
                    p.tabs
                        .iter()
                        .filter_map(|id| e.tab(*id).map(|t| (t.location.text().into_owned(), t.view)))
                        .collect()
                })
                .collect()
        })
    }

    fn act(w: &mut World, f: impl FnOnce(&mut Explorer, &mut Context<Explorer>)) {
        w.explorer.update(&mut w.cx, f);
        w.settle(|w| !w.tab_loading());
    }

    fn active_tab(w: &mut World) -> TabId {
        w.explorer.read_with(&w.cx, |e, _| e.active_tab_id())
    }

    #[gpui_kit::test]
    fn a_saved_workspace_puts_the_tabs_views_split_and_scroll_back_without_reading_open_folders(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let mut w = world(cx);
        // "Work": Home and Documents (as tiles) on the left, This drive on the right, split at 30 %, the right
        // list scrolled a little.
        act(&mut w, |e, cx| e.new_tab(Some(Location::parse(DOCS)), cx));
        w.settle(|w| w.path() == DOCS && !w.tab_loading());
        act(&mut w, |e, cx| e.set_view(ViewMode::Grid, None, cx));
        act(&mut w, Explorer::toggle_dual);
        act(&mut w, |e, cx| {
            e.navigate(Location::from_path("C:\\"), NavOptions::default(), cx);
        });
        w.settle(|w| w.path() == "C:\\" && !w.tab_loading());
        let right = active_tab(&mut w);
        let key = w.explorer.read_with(&w.cx, |e, _| e.view_key(None));
        act(&mut w, |e, _| e.save_scroll(right, &key, 33.));
        w.cx.update(|_, cx| state::update(cx, |s| s.dual_split = Some(0.3)));
        let before = layout(&mut w);
        assert_eq!(before.len(), 2);

        let id = w.cx.update(|_, cx| workspaces::save_as("  Work ", cx)).expect("saved");
        let listed = w.cx.update(|_, cx| workspaces::listed(cx));
        assert_eq!(
            listed,
            [workspaces::Listed {
                id: id.clone(),
                name: "Work".into(),
                current: true
            }]
        );

        // Then the window goes elsewhere: one pane, the right folder shown in the Documents tab, no split.
        act(&mut w, |e, cx| e.close_pane(1, cx));
        act(&mut w, |e, cx| {
            e.navigate(Location::from_path("C:\\"), NavOptions::default(), cx);
        });
        w.settle(|w| w.path() == "C:\\" && !w.tab_loading());
        w.cx.update(|_, cx| state::update(cx, |s| s.dual_split = None));
        assert_ne!(layout(&mut w), before);
        assert!(!w.cx.update(|_, cx| workspaces::listed(cx))[0].current);

        // Switching puts it all back, and reads only the folder no tab had open.
        let reads = w.disk.listed().len();
        assert!(w.cx.update(|_, cx| workspaces::switch_to(&id, cx)));
        w.settle(|w| !w.tab_loading());
        w.cx.run_until_parked();
        assert_eq!(layout(&mut w), before);
        let (dual, pane, split) = w.cx.update(|_, cx| {
            let e = explorer(cx).read(cx);
            (e.is_dual(), e.active_pane(), state::settings(cx).dual_split)
        });
        assert!(dual && pane == 1 && split == Some(0.3), "{dual} {pane} {split:?}");
        let again: Vec<String> = w.disk.listed()[reads..].iter().map(|p| p.to_lowercase()).collect();
        assert_eq!(again, [DOCS.to_lowercase()], "only Documents was read again");
        // The right list is where it was left, and the layout is the one saved.
        let right = active_tab(&mut w);
        assert_eq!(w.explorer.read_with(&w.cx, |e, _| e.saved_scroll(right, &key)), 33.);
        assert!(w.cx.update(|_, cx| workspaces::listed(cx))[0].current);
        // Switching to what is already there changes no listing.
        let reads = w.disk.listed().len();
        assert!(w.cx.update(|_, cx| workspaces::switch_to(&id, cx)));
        w.settle(|w| !w.tab_loading());
        assert_eq!(w.disk.listed().len(), reads, "nothing was read again");
        assert_eq!(layout(&mut w), before);
    }

    #[gpui_kit::test]
    fn workspaces_are_saved_again_under_a_name_renamed_and_deleted(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut w = world(cx);
        let work = w.cx.update(|_, cx| workspaces::save_as("Work", cx)).unwrap();
        act(&mut w, |e, cx| e.new_tab(Some(Location::parse(DOCS)), cx));
        let photos = w.cx.update(|_, cx| workspaces::save_as("تقارير", cx)).unwrap();
        assert_ne!(work, photos);
        // The same name (in any case) keeps the workspace and takes the new layout.
        let again = w.cx.update(|_, cx| workspaces::save_as("WORK", cx)).unwrap();
        assert_eq!(again, work);
        // A name with nothing in it keeps nothing, and says why.
        assert_eq!(
            w.cx.update(|_, cx| workspaces::save_as("   ", cx)),
            Err(workspaces::SaveWorkspaceError::NotSaved(
                glint_model::store::WorkspaceNotSaved::NoName
            ))
        );
        let names = |w: &mut World| {
            w.cx.update(|_, cx| workspaces::listed(cx))
                .into_iter()
                .map(|l| l.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&mut w), ["WORK", "تقارير"]);

        assert_eq!(w.cx.update(|_, cx| workspaces::rename(&photos, "Pictures", cx)), Ok(()));
        let not_allowed = Err(workspaces::WorkspaceError::NotAllowed);
        assert_eq!(
            w.cx.update(|_, cx| workspaces::rename(&photos, "work", cx)),
            not_allowed,
            "taken"
        );
        assert_eq!(
            w.cx.update(|_, cx| workspaces::rename(&photos, "   ", cx)),
            not_allowed,
            "empty"
        );
        assert_eq!(names(&mut w), ["WORK", "Pictures"]);
        assert_eq!(w.cx.update(|_, cx| workspaces::delete(&work, cx)), Ok(()));
        assert_eq!(w.cx.update(|_, cx| workspaces::delete(&work, cx)), not_allowed, "gone");
        assert_eq!(names(&mut w), ["Pictures"]);
        // A workspace that is gone can't be switched to, and the window stays as it is.
        let shown = layout(&mut w);
        assert!(!w.cx.update(|_, cx| workspaces::switch_to(&work, cx)));
        assert_eq!(layout(&mut w), shown);
        // They are in the saved state, so they come back with the next start.
        let saved = w.cx.update(|_, cx| persistence::app(cx).map(|a| a.workspaces.len()));
        assert_eq!(saved, Some(1));
    }

    #[gpui_kit::test]
    fn the_workspaces_button_lists_them_and_the_name_box_saves_renames_and_refuses_a_name_in_use(
        cx: &mut TestAppContext,
    ) {
        let _guard = testing::lock();
        let mut w = world(cx);
        assert_eq!(w.role_of("Workspaces"), Some(Role::Button));

        // Nothing saved: the menu says so and offers to save. A second click closes it, and a third opens it.
        let button = w.cx.update(|window, cx| {
            window.render_frame(cx);
            window.find("workspaces").bounds().center()
        });
        for open in [true, false, true] {
            testing::press_at(&mut w.cx, button, 1);
            w.frame();
            assert_eq!(w.has("Save current layout as…"), open);
        }
        assert!(!w.has("Rename workspace"), "nothing to rename yet");
        w.press("escape");

        // Save as…: the box takes a name; Enter saves.
        w.cx.update(workspaces::ask_save_as);
        w.frame();
        assert!(w.has("Workspace name"));
        w.cx.update(|window, cx| window.input("  Work  day ", cx));
        w.cx.run_until_parked();
        w.press("enter");
        w.settle(|w| w.cx.update(|_, cx| workspaces::listed(cx)).len() == 1);
        assert_eq!(w.cx.update(|_, cx| workspaces::listed(cx))[0].name, "Work day");
        assert!(!w.has("Workspace name"), "the box closed");

        // The menu has it now, checked, with Rename and Delete.
        w.click("Workspaces");
        w.frame();
        assert!(w.has("Work day") && w.has("Rename workspace") && w.has("Delete workspace"));
        w.press("escape");

        // Rename: a name another workspace has is refused (Enter does nothing), another name works.
        let other = w.cx.update(|_, cx| workspaces::save_as("Other", cx)).unwrap();
        w.cx.update(|window, cx| workspaces::ask_rename(window, cx, other.clone()));
        w.frame();
        w.press("ctrl-a");
        w.cx.update(|window, cx| window.input("work DAY", cx));
        w.cx.run_until_parked();
        w.frame();
        assert!(w.has("Another workspace has this name"));
        w.press("enter");
        assert!(w.has("Workspace name"), "still asking");
        w.press("ctrl-a");
        w.cx.update(|window, cx| window.input("Later", cx));
        w.cx.run_until_parked();
        w.press("enter");
        w.settle(|w| {
            w.cx.update(|_, cx| workspaces::listed(cx))
                .iter()
                .any(|l| l.name == "Later")
        });
    }

    #[gpui_kit::test]
    fn a_secondary_window_saves_renames_and_deletes_no_workspace_and_says_why(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        let mut w = world(cx);
        let work =
            w.cx.update(|_, cx| workspaces::save_as("Work", cx))
                .expect("saved in the main window");
        let state =
            w.cx.update(|_, cx| persistence::app(cx).cloned())
                .expect("a saved state");
        let _secondary = w.cx.update(|_, cx| testing::secondary_state(cx, state));
        let refused = workspaces::WorkspaceError::NotChanged(persistence::NotChanged::SecondaryWindow);
        assert_eq!(
            w.cx.update(|_, cx| workspaces::save_as("Other", cx)),
            Err(workspaces::SaveWorkspaceError::NotChanged(
                persistence::NotChanged::SecondaryWindow
            ))
        );
        assert_eq!(
            w.cx.update(|_, cx| workspaces::rename(&work, "Later", cx)),
            Err(refused)
        );
        assert_eq!(w.cx.update(|_, cx| workspaces::delete(&work, cx)), Err(refused));
        let names = |w: &mut World| {
            w.cx.update(|_, cx| workspaces::listed(cx))
                .into_iter()
                .map(|l| l.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&mut w), ["Work"]);
        // Asked through the window, each says why instead of what it would have done.
        let before = w.notices();
        w.cx.update(workspaces::ask_save_as);
        w.frame();
        w.cx.update(|window, cx| window.input("Other", cx));
        w.cx.run_until_parked();
        w.press("enter");
        assert_eq!(w.notices(), before + 1);
        w.cx.update(|window, cx| workspaces::ask_delete(window, cx, work.clone()));
        w.frame();
        testing::click(&mut w.cx, "confirm-ok");
        assert_eq!(w.notices(), before + 2);
        assert_eq!(names(&mut w), ["Work"]);
    }

    #[test]
    fn the_palette_offers_save_and_one_entry_for_each_workspace_with_rename_and_delete_when_typing() {
        use crate::components::palette::commands::{self, Inputs, Run, WorkspaceDo};
        let none = commands::actions(&Inputs::default());
        let save = none
            .iter()
            .find(|c| c.id == "workspace-save")
            .expect("Save workspace as…");
        assert_eq!(save.label.as_ref(), "Save workspace as…");
        assert!(matches!(&save.run, Run::Workspace(WorkspaceDo::SaveAs)));
        assert!(none.iter().all(|c| !c.id.starts_with("workspace-ws")));

        let inputs = Inputs {
            workspaces: vec![
                ("ws-1".into(), "Work".into(), true),
                ("ws-2".into(), "تقارير".into(), false),
            ],
            ..Default::default()
        };
        let all = commands::actions(&inputs);
        let find = |id: &str| all.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("{id}"));
        let work = find("workspace-ws-1");
        assert_eq!(work.label.as_ref(), "Workspace: Work");
        assert!(work.detail.is_some() && !work.search_only, "the one on screen says so");
        assert!(matches!(&work.run, Run::Workspace(WorkspaceDo::Switch(id)) if id == "ws-1"));
        assert!(find("workspace-ws-2").detail.is_none());
        assert_eq!(find("workspace-ws-2").label.as_ref(), "Workspace: تقارير");
        for (id, what) in [("workspace-rename-ws-2", "Rename"), ("workspace-delete-ws-2", "Delete")] {
            let command = find(id);
            assert!(command.search_only, "{id} is listed once something is typed");
            assert_eq!(command.label.as_ref(), format!("{what} workspace: تقارير"));
        }
        assert!(matches!(&find("workspace-delete-ws-1").run, Run::Workspace(WorkspaceDo::Delete(id)) if id == "ws-1"));
    }
}

#[gpui_kit::test]
fn beside_a_programs_dialog_the_likely_folders_lead_and_nothing_is_arranged(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut state = AppState {
        session: Some(Session {
            panes: vec![SessionPane {
                paths: vec![Location::parse(DOCS)],
                ..SessionPane::default()
            }],
            ..Session::default()
        }),
        ..AppState::default()
    };
    state.file_dialogs.used("paint.exe", &Location::parse("C:\\"));
    let mut secondary = None;
    let mut w = world_with(cx, |cx| {
        secondary = Some(testing::secondary_state(cx, state));
        let dialog = Arc::new(FakeDialog::default());
        file_dialog::answer(cx, asked_with(&dialog, Wants::Open { several: false }));
    });
    assert_eq!(
        w.names()[..5],
        [
            "= OpenInGlint",
            "Documents",
            "= UsedIn(\"Paint\")",
            "Local Disk (C:)",
            "# Quick access"
        ]
    );
    assert!(w.has("Open in Glint") && w.has("Used in Paint"));
    assert!(!w.has("Workspaces") && !w.has("Add a connection"));
    // The first one: the sidebar has Documents in Quick access too.
    testing::click(&mut w.cx, ("place", 1usize));
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
    let active: Vec<usize> = (0..)
        .zip(w.rows())
        .filter(|(_, row)| matches!(row, Row::Place(p) if p.active))
        .map(|(at, _)| at)
        .collect();
    assert_eq!(active.len(), 2, "lit in both places");
    // The menus that arrange the sidebar are for Glint's own window. A folder has its own.
    let menu = |w: &mut World, ix: usize| {
        w.sidebar.update_in(&mut w.cx, |sidebar, window, cx| {
            sidebar.right_click(ix, point(px(5.), px(5.)), window, cx);
            sidebar.row_menu.is_some()
        })
    };
    assert!(!menu(&mut w, 0) && !menu(&mut w, 4));
    assert!(w.requests.borrow().is_empty());
    assert!(!menu(&mut w, 1));
    assert_eq!(w.requests.borrow().len(), 1);

    // It has one tab, so a click on a folder of the tree goes there.
    let reports = format!("{DOCS}\\Reports");
    w.sidebar.update(&mut w.cx, |s, cx| {
        s.toggle_folder(&Location::parse(DOCS), Some(true), cx);
    });
    w.settle(|w| w.rows().iter().any(|row| row.key() == format!("f:{reports}")));
    w.press_folder(&reports, MouseButton::Left, 1);
    w.settle(|w| w.path() == reports);
}

#[gpui_kit::test]
fn the_rail_fades_at_its_bottom_edge_only_while_more_is_below(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // The test window is tall: everything fits, nothing fades.
    w.frame();
    w.frame();
    assert!(
        !w.sidebar.read_with(&w.cx, |s, _| s.frame.fade_below),
        "nothing is below"
    );
    w.cx.simulate_resize(size(px(300.), px(180.)));
    w.frame();
    w.frame();
    assert!(
        w.sidebar.read_with(&w.cx, |s, _| s.frame.fade_below),
        "rows run on below the window"
    );
    w.cx.simulate_resize(size(px(300.), px(900.)));
    w.frame();
    w.frame();
    assert!(
        !w.sidebar.read_with(&w.cx, |s, _| s.frame.fade_below),
        "and it goes when they fit"
    );
}

#[gpui_kit::test]
fn scrolling_the_rail_moves_its_fade_and_never_panics(cx: &mut TestAppContext) {
    use gpui_kit::InputEvent as _;
    let _guard = testing::lock();
    let mut w = world(cx);
    w.cx.simulate_resize(size(px(300.), px(180.)));
    w.frame();
    w.frame();
    assert!(
        w.sidebar.read_with(&w.cx, |s, _| s.frame.fade_below),
        "rows run on below the window"
    );
    // 0.16.0 read the list in its scroll handler while the list still held itself: the first scroll over the
    // rail panicked inside the window procedure and Windows closed Glint. A touchpad's pixels to the bottom,
    // then a wheel's notch back up (it glides).
    let steps = [
        (ScrollDelta::Pixels(point(px(0.), px(-2000.))), false),
        (ScrollDelta::Lines(point(0., 3.)), true),
    ];
    for (delta, below) in steps {
        let at = w.bounds_of("places").center();
        w.cx.update(|window, cx| {
            let event = ScrollEvent {
                position: at,
                delta,
                ..Default::default()
            };
            window.dispatch_event(event.to_platform_input(), cx);
        });
        w.cx.run_until_parked();
        w.frame();
        assert_eq!(
            w.sidebar.read_with(&w.cx, |s, _| s.frame.fade_below),
            below,
            "after {delta:?}"
        );
    }
}

#[gpui_kit::test]
fn a_drive_without_a_known_size_keeps_the_bars_place_so_rows_do_not_jump(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let names = w.names();
    // C: has a size, E: (a USB drive) doesn't know its own this moment.
    let (c, e) = (
        names.iter().find(|n| n.contains("C:")).expect("C:").clone(),
        names.iter().find(|n| n.contains("E:")).expect("E:").clone(),
    );
    let (c_id, e_id) = (w.id_of(&c), w.id_of(&e));
    let (c_box, e_box) = (w.bounds_of(c_id), w.bounds_of(e_id));
    assert_eq!(
        c_box.size.height, e_box.size.height,
        "the same row height with and without a size"
    );
}

#[gpui_kit::test]
fn a_drives_bar_is_gray_until_the_theme_has_a_color_for_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let name = w.names().into_iter().find(|name| name.contains("C:")).expect("C:");
    let id = w.id_of(&name);
    let gray = w.cx.update(|_, cx| CapacityTone::Quiet.fill(theme::tokens(cx)));
    assert!(testing::fills_in(&mut w.cx, id.clone()).contains(&gray));
    let own = testing::color_drive_bars(&mut w.cx);
    let fills = testing::fills_in(&mut w.cx, id);
    assert!(fills.contains(&own) && !fills.contains(&gray), "{fills:?}");
}

impl World {
    /// Quick access as tiles (the app's default) or as a list (this file's).
    fn tiles(&mut self, on: bool) {
        self.cx
            .update(|_, cx| state::update(cx, |s| s.sidebar.sidebar_tiles = on));
        self.cx.run_until_parked();
        self.frame();
    }

    fn folded(&mut self) -> Vec<String> {
        self.cx.update(|_, cx| state::settings(cx).sidebar_folded.clone())
    }

    /// Where the element `kind` of the row with `key` is drawn.
    fn drawn(&mut self, kind: &'static str, key: &str) -> Bounds<Pixels> {
        let ix = self.row_of(key);
        self.bounds_of((kind, ix))
    }

    fn cursor_on(&mut self, key: &str) {
        self.focus();
        let ix = self.row_of(key);
        self.sidebar.update(&mut self.cx, |s, cx| s.set_cursor(Some(ix), cx));
    }
}

#[gpui_kit::test]
fn quick_access_is_tiles_two_to_a_line_and_the_keys_walk_them_as_a_grid(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.tiles(true);
    let (home_key, docs_key) = (format!("p:{HOME}"), format!("p:{DOCS}"));
    let (recent, gallery) = (w.drawn("place", "p:shell:Recent"), w.drawn("place", "p:shell:Gallery"));
    let (home, docs) = (w.drawn("place", &home_key), w.drawn("place", &docs_key));
    // Recent and Gallery share a line, Home and Documents the next; each half is as wide as the other.
    assert_eq!(recent.top(), gallery.top());
    assert!(gallery.left() >= recent.right(), "side by side: {recent:?} {gallery:?}");
    assert_eq!(home.top(), docs.top());
    assert!(home.top() >= recent.bottom());
    assert_eq!(home.left(), recent.left());
    assert!((recent.size.width - gallery.size.width).abs() < px(2.));
    assert_eq!(w.expanded("Home"), None, "a tile has no tree to open");
    // A click opens the place, as a row's does.
    w.click("Documents");
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
    assert_eq!(w.selected("Documents"), Some(true));
    // Right and Left go along a line; Down and Up between lines, in the same half.
    w.cursor_on("p:shell:Recent");
    w.press("right");
    assert_eq!(w.cursor_row().as_deref(), Some("p:shell:Gallery"));
    w.press("right");
    assert_eq!(
        w.cursor_row().as_deref(),
        Some("p:shell:Gallery"),
        "the line ends there"
    );
    w.press("down");
    assert_eq!(w.cursor_row().as_deref(), Some(&*docs_key));
    w.press("left");
    assert_eq!(w.cursor_row().as_deref(), Some(&*home_key));
    w.press("up");
    assert_eq!(w.cursor_row().as_deref(), Some("p:shell:Recent"));
    w.press("up");
    assert_eq!(w.cursor_row().as_deref(), Some("h:Quick access"));
    // Down from the last line of tiles reaches what follows them.
    w.cursor_on(&docs_key);
    w.press("down");
    assert_eq!(w.cursor_row().as_deref(), Some("h:This PC"));
    // Enter opens the tile the keyboard is on.
    w.cursor_on(&home_key);
    w.press("enter");
    w.settle(|w| w.path() == HOME && !w.tab_loading());
}

#[gpui_kit::test]
fn the_switch_at_quick_accesss_title_turns_the_tiles_into_a_list_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.tiles(true);
    assert_eq!(w.role_of("Show Quick access as a list"), Some(Role::Button));
    // The switch shows to the pointer on the title's line, and while the keyboard is on the title.
    w.cursor_on("h:Quick access");
    w.press("home");
    w.click("Show Quick access as a list");
    w.frame();
    assert!(!w.cx.update(|_, cx| state::settings(cx).sidebar.sidebar_tiles));
    assert_eq!(w.expanded("Home"), Some(false), "a list again: Home opens its folders");
    let (recent, gallery) = (w.drawn("place", "p:shell:Recent"), w.drawn("place", "p:shell:Gallery"));
    assert!(gallery.top() >= recent.bottom(), "one to a line");
    w.cursor_on("h:Quick access");
    w.press("home");
    w.click("Show Quick access as tiles");
    w.frame();
    assert!(w.cx.update(|_, cx| state::settings(cx).sidebar.sidebar_tiles));
    assert_eq!(w.expanded("Home"), None);
}

/// Issue #98.
#[gpui_kit::test]
fn the_switch_at_pinneds_title_turns_the_list_into_tiles_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = world(cx);
    let places = ["D:\\Work", "D:\\Photos", "D:\\Music"];
    for place in places {
        w.pin(place);
    }
    w.frame();
    assert_eq!(w.expanded("Work"), Some(false), "a list, each with its folders");
    // The switch is there before the pointer or the keyboard is on the title.
    w.click("Show Pinned as tiles");
    w.cx.run_until_parked();
    let [work, photos, music] = places.map(|place| w.drawn("place", &format!("p:{place}")));
    assert_eq!(work.top(), photos.top());
    assert!(photos.left() >= work.right(), "side by side: {work:?} {photos:?}");
    assert!(music.top() >= work.bottom());
    assert_eq!(w.expanded("Work"), None, "a tile has no tree to open");
    let settings = w.cx.update(|_, cx| state::settings(cx).clone());
    assert!(
        settings.pinned.tiles && !settings.sidebar.sidebar_tiles,
        "Quick access is as it was"
    );
    w.click("Show Pinned as a list");
    w.cx.run_until_parked();
    assert!(!w.cx.update(|_, cx| state::settings(cx).pinned.tiles));
    assert_eq!(w.expanded("Work"), Some(false));
}

/// Issue #219.
#[gpui_kit::test]
fn the_switch_at_this_pcs_title_turns_the_drives_into_tiles_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = world(cx);
    w.frame();
    let places = ["p:C:\\", "p:shell:RecycleBinFolder"];
    let rows = places.map(|key| w.drawn("place", key).size.width);
    w.click("Show the drives as tiles");
    w.cx.run_until_parked();
    let tiles = places.map(|key| w.drawn("place", key).size.width);
    for (row, tile) in rows.into_iter().zip(tiles) {
        assert!(tile < row * 0.6, "{tile} of {row}");
    }
    let settings = w.cx.update(|_, cx| state::settings(cx).clone());
    assert!(settings.drive_tiles.this_pc && !settings.drive_tiles.network && !settings.pinned.tiles);
    w.click("Show the drives as a list");
    w.cx.run_until_parked();
    assert!(!w.cx.update(|_, cx| state::settings(cx).drive_tiles.this_pc));
}

#[gpui_kit::test]
fn a_section_folds_to_its_title_from_the_pointer_and_from_the_keyboard_and_stays_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    assert!(w.names().contains(&"Recent".to_string()));
    // Its arrow says what a press does; a press folds the section to its title, and the settings keep it.
    assert_eq!(w.role_of("Fold Quick access"), Some(Role::Button));
    // (An open section's arrow shows to the pointer on the title's line, and while the keyboard is on the title.)
    w.cursor_on("h:Quick access");
    w.press("home");
    w.click("Fold Quick access");
    w.frame();
    assert!(!w.names().contains(&"Recent".to_string()));
    assert!(w.names().contains(&"# Quick access".to_string()));
    assert_eq!(w.folded(), ["Quick access"]);
    assert_eq!(w.role_of("Show Quick access"), Some(Role::Button));
    // The title itself is a target too.
    w.click("Quick access");
    w.frame();
    assert!(w.names().contains(&"Recent".to_string()));
    assert_eq!(w.folded(), Vec::<String>::new());
    // The keyboard: Left on a title folds its section and Right opens it, and the keyboard stays on the title.
    w.cursor_on("h:This PC");
    w.press("left");
    w.frame();
    assert!(!w.names().contains(&"Recycle Bin".to_string()));
    assert_eq!(w.cursor_row().as_deref(), Some("h:This PC"));
    assert_eq!(w.folded(), ["This PC"]);
    w.press("left");
    assert_eq!(w.folded(), ["This PC"], "folded already: nothing more to do");
    w.press("right");
    w.frame();
    assert!(w.names().contains(&"Recycle Bin".to_string()));
    assert_eq!(w.folded(), Vec::<String>::new());
    // Enter on This PC's title still opens This PC.
    w.press("enter");
    w.settle(|w| w.path() == THIS_PC);
}

impl World {
    fn right_click(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.right_click(id, cx);
        });
        self.frame();
    }

    /// What the settings hide from the sidebar.
    fn hidden(&mut self) -> Vec<String> {
        self.cx.update(|_, cx| state::settings(cx).sidebar_hidden.clone())
    }

    /// The rows of the open section title's menu: each one's place in it, its name, and whether it is checked.
    fn title_rows(&mut self) -> Vec<(usize, String, bool)> {
        let view = self
            .sidebar
            .read_with(&self.cx, |s, _| s.row_menu.as_ref().map(|menu| menu.view().clone()))
            .expect("a menu is open");
        view.read_with(&self.cx, |view, _| {
            view.nodes()
                .iter()
                .enumerate()
                .filter_map(|(ix, node)| match node {
                    Node::Item(entry) => Some((ix, entry.label.to_string(), entry.check == Some(true))),
                    _ => None,
                })
                .collect()
        })
    }

    /// Presses the row called `name` in the open section title's menu.
    fn choose(&mut self, name: &str) {
        let rows = self.title_rows();
        let (ix, ..) = rows.iter().find(|(_, row, _)| row == name).expect("a row of the menu");
        let id = ElementId::from(("menu-row", *ix));
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        self.frame();
    }
}

/// Issue #97.
#[gpui_kit::test]
fn what_file_explorer_has_pinned_is_pinned_here_too_from_a_titles_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.pin("D:\\Work");
    // Documents is here already, and so is the pinned folder, whichever way its path is written.
    let there = [DOCS, "D:\\Photos", "d:\\work", r"\\nas\media"].map(PathBuf::from);
    *w.fakes.explorers_pins.lock().unwrap() = Ok(there.into());
    let pinned = |w: &mut World| {
        let pinned = |cx: &App| persistence::app(cx).expect("a saved state").pinned.clone();
        let pinned = w.cx.update(|_, cx| pinned(cx));
        pinned.iter().map(|place| place.text().into_owned()).collect::<Vec<_>>()
    };
    let add = |w: &mut World| {
        let (title, before) = (w.row_of("h:Quick access"), w.notices());
        w.right_click(("heading", title));
        w.choose("Add File Explorer's pins");
        w.settle(|w| w.notices() > before);
    };
    add(&mut w);
    assert_eq!(pinned(&mut w), ["D:\\Work", "D:\\Photos", r"\\nas\media"]);
    let names = w.names();
    let after = |title: &str| {
        names
            .iter()
            .position(|name| name == title)
            .map(|at| names[at + 1].clone())
    };
    assert_eq!(after("# Network").as_deref(), Some(r"media (\\nas)"), "{names:?}");

    // Those go again, and only those.
    let undo = w.bounds_of("undo-explorers-pins").center();
    testing::press_at(&mut w.cx, undo, 1);
    testing::settle_notifications(&mut w.cx);
    assert_eq!(pinned(&mut w), ["D:\\Work"]);
    // With nothing to add a notice says so, and so it does where they can't be read.
    for answer in [Ok(vec![DOCS.into()]), Err(CoreError::failed("The shell didn't answer"))] {
        *w.fakes.explorers_pins.lock().unwrap() = answer;
        add(&mut w);
        assert_eq!(pinned(&mut w), ["D:\\Work"]);
        assert!(!testing::has_id(&mut w.cx, "undo-explorers-pins"));
    }
}

#[gpui_kit::test]
fn a_titles_menu_hides_its_section_and_a_notice_brings_it_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.set_labels(vec![mark_label("Important", 0x00ef_4444, &[])]);
    // Any section's title has it: the line of one, and the labels' beside their dots.
    let labels = w.row_of("h:Labels");
    w.right_click(("heading", labels));
    let names: Vec<String> = w.title_rows().into_iter().map(|(_, name, _)| name).collect();
    assert_eq!(names, ["Move up", "Hide from sidebar", "Edit sidebar"]);
    let before = w.notices();
    w.choose("Hide from sidebar");
    assert_eq!(w.hidden(), ["labels"]);
    assert!(!w.names().contains(&"# Labels".to_string()));
    assert_eq!(w.notices(), before + 1);
    let undo = w.bounds_of("sidebar-undo-hide").center();
    testing::press_at(&mut w.cx, undo, 1);
    assert!(w.names().contains(&"# Labels".to_string()));

    // From the keyboard, on a title.
    w.cursor_on("h:Quick access");
    w.press("shift-f10");
    w.frame();
    w.choose("Hide from sidebar");
    assert_eq!(w.hidden(), ["quickAccess"]);
    assert_eq!(w.names()[0], "# This PC");
    assert!(w.requests.borrow().is_empty(), "the shared menu was not asked for");
}

#[gpui_kit::test]
fn a_place_hidden_from_its_menu_comes_back_with_the_notices_undo(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let before = w.notices();
    w.cx.update(|window, cx| hidden::hide(SidebarPart::Known(KnownId::Documents), window, cx));
    w.cx.run_until_parked();
    assert_eq!(w.hidden(), ["documents"]);
    assert!(!w.names().contains(&"Documents".to_string()));
    assert_eq!(w.notices(), before + 1);
    let undo = w.bounds_of("sidebar-undo-hide").center();
    testing::press_at(&mut w.cx, undo, 1);
    assert_eq!(w.hidden(), Vec::<String>::new());
    assert!(w.names().contains(&"Documents".to_string()));
}

/// Hiding place after place left a notice for each, up until Glint was closed (#46).
#[gpui_kit::test]
fn the_notice_of_a_hidden_place_goes_by_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let before = w.notices();
    for place in [KnownId::Documents, KnownId::Pictures] {
        w.cx.update(|window, cx| hidden::hide(SidebarPart::Known(place), window, cx));
    }
    let mut wait = |seconds: u64| {
        for _ in 0..seconds * 10 {
            w.cx.executor().advance_clock(std::time::Duration::from_millis(100));
            w.cx.run_until_parked();
        }
        w.notices()
    };
    assert_eq!(wait(7), before + 2, "time enough to press Undo");
    assert_eq!(wait(3), before);
    assert_eq!(w.hidden(), ["documents", "pictures"], "what was hidden stays hidden");
}

#[gpui_kit::test]
fn a_places_menu_is_asked_for_with_what_of_the_sidebar_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.pin(DOCS);
    let part_of = |w: &mut World, key: &str| {
        let ix = w.row_of(key);
        w.right_click(("place", ix));
        let Some(SidebarRequest::ContextMenu { seat, .. }) = w.requests.borrow().last().cloned() else {
            panic!("no menu was asked for");
        };
        seat.part
    };
    assert_eq!(part_of(&mut w, "p:shell:Recent"), Some(SidebarPart::Recent));
    assert_eq!(
        part_of(&mut w, &format!("p:{HOME}")),
        Some(SidebarPart::Known(KnownId::Home))
    );
    assert_eq!(part_of(&mut w, "p:E:\\"), Some(SidebarPart::Drive("E:\\".into())));
    // Documents is there twice: pinned, it goes with Unpin.
    let pinned = w.rows().iter().rposition(|r| r.key() == format!("p:{DOCS}")).unwrap();
    w.right_click(("place", pinned));
    assert!(matches!(
        w.requests.borrow().last(),
        Some(SidebarRequest::ContextMenu { seat, .. }) if seat.part.is_none()
    ));
}

#[gpui_kit::test]
fn the_cloud_drives_are_looked_for_and_shown_only_while_they_are_wanted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let folder = format!("{HOME}\\iCloudDrive");
    w.disk.folder(&folder, vec![file(&folder, "a.txt", 5, 1)]);
    let cloud = |name: &str, path: &str| CloudDrive {
        name: name.into(),
        path: path.into(),
    };
    *w.fakes.clouds.lock().unwrap() = vec![cloud("iCloud Drive", &folder)];
    let without = w.names();
    let want = |w: &mut World, on: bool| {
        w.cx.update(|_, cx| state::update(cx, |s| s.clouds.in_sidebar = on));
        w.cx.run_until_parked();
    };
    w.explorer.update(&mut w.cx, |_, cx| cx.notify());
    w.cx.run_until_parked();
    assert_eq!(*w.fakes.clouds_asked.lock().unwrap(), 0, "nobody wants them");

    want(&mut w, true);
    w.settle(|w| w.names().contains(&"iCloud Drive".to_string()));
    let mut with = without.clone();
    let bin = with.iter().position(|name| name == "Recycle Bin").unwrap();
    with.insert(bin, "iCloud Drive".into());
    assert_eq!(w.names(), with);
    w.click("iCloud Drive");
    w.settle(|w| w.path() == folder && !w.tab_loading());
    assert_eq!(w.selected("iCloud Drive"), Some(true));

    // Another cloud's program started, and brought a drive with it.
    let google = cloud("Meu Drive", &format!("{HOME}\\Meu Drive"));
    w.fakes.clouds.lock().unwrap().push(google);
    let mut drives = w.explorer.read_with(&w.cx, |e, _| e.drives().to_vec());
    drives[1].label = "Backup".into();
    w.disk.set_drives(drives);
    let read = w.explorer.update(&mut w.cx, Explorer::refresh_drives);
    w.cx.foreground_executor().block_test(read);
    w.settle(|w| w.names().contains(&"Meu Drive".to_string()));

    // One set up in another window is there on coming back to this one.
    w.cx.deactivate_window();
    w.cx.run_until_parked();
    let dropbox = cloud("Dropbox", &format!("{HOME}\\Dropbox"));
    w.fakes.clouds.lock().unwrap().push(dropbox);
    w.cx.update(|window, _| window.activate_window());
    w.settle(|w| w.names().contains(&"Dropbox".to_string()));

    want(&mut w, false);
    let names = w.names();
    assert!(!names.contains(&"iCloud Drive".to_string()) && !names.contains(&"Meu Drive".to_string()));
}

#[gpui_kit::test]
fn the_recycle_bins_line_says_how_much_is_in_it_now(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let now_holds = |w: &mut World, sizes: &[u64]| {
        let items = sizes.iter().map(|&size| file("C:\\$Recycle.Bin", "gone.txt", size, 1));
        w.disk.folder(RECYCLE_BIN, items.collect());
        w.explorer.update(&mut w.cx, |_, cx| cx.emit(ExplorerEvent::BinChanged));
        w.cx.run_until_parked();
    };
    let says = |w: &mut World| {
        w.cx.update(|window, cx| {
            window.render_frame(cx);
            let about = window.find_by_label("Recycle Bin").description().map(str::to_string);
            about.and_then(|about| about.lines().next().map(str::to_string))
        })
    };
    now_holds(&mut w, &[2000, 48]);
    w.settle(|w| says(w).as_deref() == Some("2 items · 2.0 KB"));

    // The size is at the line's end where all of it has room there, and gone where it doesn't.
    let line = ("place", w.row_of(&format!("p:{RECYCLE_BIN}")));
    assert_eq!(drawn_instead(&mut w.cx, line), None);
    w.cx.simulate_resize(size(px(130.), px(900.)));
    assert_eq!(drawn_instead(&mut w.cx, line).as_deref(), Some(""));

    // Nobody asks for a line that isn't there. Once it is back, it says what the bin holds by then.
    let show = |w: &mut World, shown: bool| {
        w.cx.update(|_, cx| {
            state::update(cx, |s| {
                SidebarPart::RecycleBin.set_hidden(&mut s.sidebar_hidden, !shown);
            });
        });
        w.cx.run_until_parked();
    };
    show(&mut w, false);
    let before = w.disk.bin_asked();
    now_holds(&mut w, &[]);
    assert_eq!(w.disk.bin_asked(), before);
    show(&mut w, true);
    w.settle(|w| says(w).as_deref() == Some("Empty"));
}

#[gpui_kit::test]
fn the_tree_follows_the_folder_below_its_cloud_drive_also_when_that_is_a_tile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let icloud = format!("{HOME}\\iCloudDrive");
    let photos = format!("{icloud}\\Photos");
    w.disk.folder(&icloud, vec![folder(&icloud, "Photos")]);
    w.disk.folder(&photos, vec![file(&photos, "a.txt", 5, 1)]);
    *w.fakes.clouds.lock().unwrap() = vec![CloudDrive {
        name: "iCloud Drive".into(),
        path: icloud.clone().into(),
    }];
    w.pin(&icloud);
    w.cx.update(|_, cx| {
        persistence::update_app(cx, |app| {
            app.put_pin(&Location::parse(&icloud), SidebarSection::QuickAccess, None);
        });
        state::update(cx, |s| s.clouds.in_sidebar = true);
    });
    w.tiles(true);
    let cloud = |w: &mut World| {
        let is_cloud = |row: &Row| matches!(row, Row::Place(place) if place.glyph == Glyph::Cloud);
        w.rows().iter().find(|row| is_cloud(row)).map(Row::is_open)
    };
    w.settle(|w| cloud(w) == Some(false));
    w.explorer.update(&mut w.cx, |e, cx| {
        e.navigate(Location::from_path(&photos), NavOptions::default(), cx);
    });
    w.settle(|w| w.path() == photos && !w.tab_loading());
    // Followed only from here: the drive opens down to Home, where it began, and stays open.
    w.cx.update(|_, cx| state::update(cx, |s| s.sidebar.tree_follows = true));
    w.settle(|w| cloud(w) == Some(true));
    let drive = w.row_of("p:C:\\");
    assert!(!w.rows()[drive].is_open(), "and the drive it is on doesn't");
}

#[gpui_kit::test]
fn the_tree_follows_the_folder_below_its_drive_where_the_closer_places_hang_no_folders(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let reports = format!("{DOCS}\\Reports");
    w.cx.update(|_, cx| {
        state::update(cx, |s| {
            s.sidebar.tree_follows = true;
            // Hidden, Home and Documents have no row to hang a folder from.
            for part in [KnownId::Home, KnownId::Documents].map(SidebarPart::Known) {
                part.set_hidden(&mut s.sidebar_hidden, true);
            }
        });
    });
    w.explorer.update(&mut w.cx, |e, cx| {
        e.navigate(Location::from_path(&reports), NavOptions::default(), cx);
    });
    w.settle(|w| w.path() == reports && !w.tab_loading());
    let open = |w: &mut World| {
        let drive = w.row_of("p:C:\\");
        w.rows()[drive].is_open()
    };
    assert!(open(&mut w), "C: opens down to it");
    // As tiles they hang none either.
    w.cx.update(|_, cx| state::update(cx, |s| s.sidebar_hidden.clear()));
    w.tiles(true);
    w.explorer.update(&mut w.cx, |e, cx| {
        e.navigate(Location::from_path(HOME), NavOptions::default(), cx);
    });
    w.settle(|w| w.path() == HOME && !w.tab_loading());
    assert!(open(&mut w), "and for a tile's folder");
}

/// Shows a folder below a pinned one while the tree follows. Gives whether the pin is open, and whether its drive is.
fn open_down_to_the_folder_shown(cx: &mut TestAppContext, tiles: bool) -> [bool; 2] {
    let mut w = world(cx);
    let (pin, shown) = ("C:\\Windows", "C:\\Windows\\Fonts");
    w.disk.folder(pin, vec![folder(pin, "Fonts")]);
    w.disk.folder(shown, Vec::new());
    w.fakes.set(pin, &[("Fonts", None)]);
    w.pin(pin);
    w.cx.update(|_, cx| state::update(cx, |s| s.pinned.tiles = tiles));
    w.explorer.update(&mut w.cx, |e, cx| {
        e.navigate(Location::from_path(shown), NavOptions::default(), cx);
    });
    w.settle(|w| w.path() == shown && !w.tab_loading());
    let open = |w: &mut World| {
        [pin, "C:\\"].map(|place| {
            let at = w.row_of(&format!("p:{place}"));
            w.rows()[at].is_open()
        })
    };
    // Followed only from here: the drive opens down to Home, where it began, and stays open.
    w.cx.update(|_, cx| state::update(cx, |s| s.sidebar.tree_follows = true));
    w.settle(|w| open(w) != [false, false]);
    open(&mut w)
}

#[gpui_kit::test]
fn the_tree_follows_the_folder_below_its_pin_which_is_closer_than_the_drive(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    assert_eq!(open_down_to_the_folder_shown(cx, false), [true, false]);
}

#[gpui_kit::test]
fn the_tree_follows_the_folder_below_its_drive_where_its_pin_is_a_tile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    assert_eq!(open_down_to_the_folder_shown(cx, true), [false, true]);
}

#[gpui_kit::test]
fn dots_that_do_not_all_fit_after_their_title_go_under_it_together(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let names = ["Red", "Orange", "Yellow", "Green", "Blue", "Purple", "Gray"];
    let colors = [
        0x00ef_4444,
        0x00f9_7316,
        0x00ea_b308,
        0x0022_c55e,
        0x003b_82f6,
        0x00a8_55f7,
        0x009c_a3af,
    ];
    w.set_labels(
        names
            .iter()
            .zip(colors)
            .map(|(name, color)| mark_label(name, color, &[]))
            .collect(),
    );
    let dots = |w: &mut World| {
        w.frame();
        let title = w.drawn("heading", "h:Labels");
        (title, names.map(|name| w.drawn("label", &format!("l:{name}"))))
    };
    // In a rail wide enough they follow their title, on its line.
    w.cx.simulate_resize(size(px(300.), px(900.)));
    let (title, line) = dots(&mut w);
    assert!(line.iter().all(|dot| dot.top() == line[0].top()), "{line:?}");
    assert!(
        title.top() < line[0].bottom() && line[0].top() < title.bottom(),
        "on its line"
    );
    // Narrower, until the last has no room there (as after a longer word for "Labels" in another language):
    // they all go under the title, not the last of them alone.
    let narrow = (180..300u16).rev().step_by(4).find(|&width| {
        w.cx.simulate_resize(size(px(f32::from(width)), px(900.)));
        let (title, line) = dots(&mut w);
        line[6].top() >= title.bottom()
    });
    let (title, line) = dots(&mut w);
    assert!(narrow.is_some(), "never too narrow: {title:?} {line:?}");
    assert!(
        line.iter().all(|dot| dot.top() == line[0].top()),
        "at {narrow:?}: {line:?}"
    );
    assert!(
        line[0].left() < title.right(),
        "from the line's start: {title:?} {line:?}"
    );
}

#[gpui_kit::test]
fn the_labels_are_one_line_of_dots_and_the_tags_a_line_of_chips(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.set_labels(vec![
        mark_label("Important", 0x00ef_4444, &[]),
        mark_label("Later", 0x003b_82f6, &[]),
        mark_label("ضريبة", 0x0022_c55e, &[]),
    ]);
    *w.fakes.tags.lock().unwrap() = Ok(vec![("work".to_string(), 3), ("home".to_string(), 1)]);
    w.sidebar.update(&mut w.cx, Sidebar::read_tags);
    w.settle(|w| w.tag_rows().len() == 2);
    w.frame();
    // The dots follow their title on its line, in the labels' order.
    let (a, b, c) = (
        w.drawn("label", "l:Important"),
        w.drawn("label", "l:Later"),
        w.drawn("label", "l:ضريبة"),
    );
    assert!(a.top() == b.top() && b.top() == c.top(), "one line: {a:?} {b:?} {c:?}");
    assert!(a.right() <= b.left() && b.right() <= c.left());
    let title = w.drawn("heading", "h:Labels");
    assert!(title.right() <= a.left(), "after their title: {title:?} {a:?}");
    assert!(title.top() < a.bottom() && a.top() < title.bottom(), "on its line");
    // The chips follow theirs.
    let (work, home) = (w.drawn("tag", "t:work"), w.drawn("tag", "t:home"));
    assert_eq!(work.top(), home.top());
    assert!(work.right() <= home.left());
    let tags = w.drawn("heading", "h:Tags");
    assert!(tags.right() <= work.left() && tags.top() < work.bottom() && work.top() < tags.bottom());
    assert!(work.top() >= a.bottom(), "the tags' line is under the labels'");
    // The keys go along a line and leave it by Down, onto the next line's first stop.
    w.cursor_on("l:Important");
    w.press("right");
    w.press("right");
    assert_eq!(w.cursor_row().as_deref(), Some("l:ضريبة"));
    w.press("right");
    assert_eq!(w.cursor_row().as_deref(), Some("l:ضريبة"));
    w.press("down");
    assert_eq!(w.cursor_row().as_deref(), Some("h:Tags"));
    w.press("right");
    assert_eq!(w.cursor_row().as_deref(), Some("t:work"));
    w.press("up");
    assert_eq!(w.cursor_row().as_deref(), Some("l:Important"));
    // The tags fold from their title, on the line or by the key.
    w.cursor_on("h:Tags");
    w.press("left");
    w.frame();
    assert_eq!(w.tag_rows(), Vec::<(String, Option<u64>)>::new());
    assert_eq!(w.folded(), ["Tags"]);
}
