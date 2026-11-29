//! Headless tests of the command bar: the buttons' states for a folder, a selection, an archive and the Recycle
//! Bin; what a click does; folding at narrow widths; the menus; and the Arabic interface. A fake disk stands
//! behind the explorer and a fake source behind the project tasks.

use super::*;
use crate::components::menus::{Entry, Task};
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{NavOptions, TabId};
use crate::testing;
use glint_core::projects::{Task as ProjectTask, TaskGroup};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{TestAppContext, VisualTestContext};

/// The window's content: the bar in a box of a width the test sets, listening for every action the bar
/// dispatches (the workspace's handlers, here a log) and for the bar's own events.
struct Host {
    bar: Entity<CommandBar>,
    width: Pixels,
    actions: Rc<RefCell<Vec<String>>>,
    events: Rc<RefCell<Vec<CommandBarEvent>>>,
    _subscription: Subscription,
}

macro_rules! logged {
    ($element:expr, $cx:expr, $($action:ident),* $(,)?) => {
        $element$(.on_action($cx.listener(|this: &mut Host, _: &actions::$action, _, _| {
            this.actions.borrow_mut().push(stringify!($action).to_string())
        })))*
    };
}

impl Render for Host {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        logged!(
            div().w(self.width),
            cx,
            NewFolder,
            Cut,
            Copy,
            Paste,
            Rename,
            Delete,
            DeletePermanently,
            BatchRename,
            DiskUsage,
            CommandPalette,
            ToggleHidden,
            TogglePreview,
            DualPane,
            ComparePanes,
            ToggleTerminal,
            CompareFiles,
        )
        .child(self.bar.clone())
    }
}

/// A window with the bar over an explorer on a fake disk.
struct Rig {
    cx: VisualTestContext,
    host: Entity<Host>,
    bar: Entity<CommandBar>,
    disk: FakeDisk,
}

fn disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\Work",
        vec![
            folder("C:\\Work", "src"),
            file("C:\\Work", "notes.txt", 120, 0),
            file("C:\\Work", "todo.txt", 80, 0),
            file("C:\\Work", "تقرير.txt", 5, 0),
        ],
    );
    disk.folder(
        "C:\\Other",
        vec![
            file("C:\\Other", "notes.txt", 7, 0),
            file("C:\\Other", "other.txt", 9, 0),
        ],
    );
    disk.archive_folder(
        "C:\\Work\\pack.zip",
        "C:\\Work\\pack.zip",
        vec![file("C:\\Work\\pack.zip", "inner.txt", 4, 0)],
    );
    disk.archive_folder(
        "C:\\Work\\pack.zip\\docs",
        "C:\\Work\\pack.zip",
        vec![file("C:\\Work\\pack.zip\\docs", "deep.md", 4, 0)],
    );
    disk
}

fn open(cx: &mut TestAppContext, rtl: bool, width: f32) -> Rig {
    open_with(cx, rtl, width, Sources::empty())
}

fn open_with(cx: &mut TestAppContext, rtl: bool, width: f32, sources: Sources) -> Rig {
    cx.update(testing::init);
    let disk = disk();
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    testing::set_rtl(rtl);
    let (visual, host) = testing::open_window(cx, |window, cx| {
        let bar = cx.new(|cx| CommandBar::with_sources(window, cx, sources));
        cx.new(|cx| {
            let events: Rc<RefCell<Vec<CommandBarEvent>>> = Rc::default();
            let sink = events.clone();
            let subscription = cx.subscribe(&bar, move |_, _, event: &CommandBarEvent, _| {
                sink.borrow_mut().push(event.clone())
            });
            Host {
                bar,
                width: px(width),
                actions: Rc::default(),
                events,
                _subscription: subscription,
            }
        })
    });
    let bar = host.read_with(&visual, |host, _| host.bar.clone());
    let mut rig = Rig {
        cx: visual,
        host,
        bar,
        disk,
    };
    rig.settle();
    rig
}

impl Rig {
    /// Draws until the bar stops changing (it measures, folds and draws again).
    fn settle(&mut self) {
        let mut last = None;
        let mut stable = 0;
        for _ in 0..40 {
            self.cx.update(|window, cx| window.render_frame(cx));
            self.cx.run_until_parked();
            let now = self.bar.read_with(&self.cx, |bar, _| {
                let m = &bar.measured;
                (
                    bar.fold(),
                    m.bar.get() as i32,
                    m.left.get() as i32,
                    m.right.get() as i32,
                )
            });
            if last == Some(now) {
                stable += 1;
                if stable >= 2 {
                    return;
                }
            } else {
                stable = 0;
            }
            last = Some(now);
        }
        panic!("the bar never settled: {last:?}");
    }

    fn fold(&self) -> usize {
        self.bar.read_with(&self.cx, |bar, _| bar.fold())
    }

    fn width(&mut self, width: f32) {
        self.host.update(&mut self.cx, |host, cx| {
            host.width = px(width);
            cx.notify();
        });
        self.settle();
    }

    /// Runs `f` on the explorer and lets what it started finish.
    fn act(&mut self, f: impl FnOnce(&mut Explorer, &mut Context<Explorer>)) {
        let explorer = self.cx.update(|_, cx| explorer::explorer(cx));
        explorer.update(&mut self.cx, f);
        self.cx.run_until_parked();
        self.settle();
    }

    fn go(&mut self, path: &str) {
        let path = path.to_string();
        self.act(move |e, cx| e.navigate(path, NavOptions::default(), cx));
    }

    fn select(&mut self, paths: &[&str]) {
        let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
        self.act(move |e, cx| e.set_selection(paths, None, None, cx));
    }

    /// The element with this accessible name: whether it's disabled, its bounds and whether it's pressed.
    fn find(&mut self, label: &str) -> Option<(bool, Bounds<Pixels>, Option<bool>)> {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find_by_label(label)
                .map(|e| (e.disabled().unwrap_or(false), e.bounds(), e.checked()))
        })
    }

    fn present(&mut self, label: &str) -> bool {
        self.find(label).is_some()
    }

    fn enabled(&mut self, label: &str) -> bool {
        match self.find(label) {
            Some((disabled, _, _)) => !disabled,
            None => panic!("no control named {label:?}"),
        }
    }

    fn click(&mut self, id: &'static str) {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        self.cx.run_until_parked();
        self.settle();
    }

    fn press(&mut self, key: &str) {
        self.cx.update(|window, cx| window.press(key, cx));
        self.cx.run_until_parked();
    }

    fn log(&self) -> Vec<String> {
        self.host.read_with(&self.cx, |host, _| host.actions.borrow().clone())
    }

    fn events(&self) -> Vec<CommandBarEvent> {
        self.host.read_with(&self.cx, |host, _| host.events.borrow().clone())
    }

    fn clear(&self) {
        self.host.read_with(&self.cx, |host, _| {
            host.actions.borrow_mut().clear();
            host.events.borrow_mut().clear();
        });
    }

    fn facts(&self) -> Facts {
        self.bar.read_with(&self.cx, |bar, _| bar.facts().clone())
    }

    /// Every accessible name of a button in the bar, in reading order.
    fn buttons(&mut self) -> Vec<String> {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window
                .find_all_by_role(Role::Button)
                .into_iter()
                .filter_map(|e| e.label().map(str::to_string))
                .collect()
        })
    }
}

/// The labels of a menu's rows, headings as "# text", lines as "-".
fn labels(nodes: &[Node]) -> Vec<String> {
    nodes
        .iter()
        .map(|node| match node {
            Node::Item(e) => e.label.to_string(),
            Node::Menu { label, .. } => format!("{label}>"),
            Node::Heading(h) => format!("# {h}"),
            Node::Separator => "-".into(),
            Node::Strip(entries) => format!("[{}]", entries.len()),
            Node::Head(head) => format!("<{}>", head.title),
            Node::Swatches(entries) => format!("({})", entries.len()),
        })
        .collect()
}

fn entry<'a>(nodes: &'a [Node], label: &str) -> &'a Entry {
    nodes
        .iter()
        .find_map(|node| match node {
            Node::Item(e) if e.label == label => Some(e),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no row {label:?} in {:?}", labels(nodes)))
}

// ---- The buttons' states ---------------------------------------------------------------------------------------

#[gpui_kit::test]
fn a_folder_with_nothing_selected_offers_new_and_paste_but_not_cut_copy_rename_or_delete(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.go("C:\\Work");
    assert_eq!(rig.fold(), 0, "everything fits at 1400 px");
    let f = rig.facts();
    assert!(f.in_folder && !f.read_only && !f.bin && !f.find && f.selected == 0);

    assert!(rig.enabled("New folder"));
    assert!(rig.enabled("Paste (Ctrl+V)"));
    // What acts on a selection isn't in the island until there is one: nothing greyed out stands in it.
    let on_a_selection = [
        "Cut (Ctrl+X)",
        "Copy (Ctrl+C)",
        "Rename (F2) · Ctrl+Shift+R renames many",
        "Delete (Del) · Shift+Del deletes permanently",
    ];
    for absent in on_a_selection {
        assert!(!rig.present(absent), "{absent} needs a selection");
    }
    rig.select(&["C:\\Work\\notes.txt"]);
    for there in on_a_selection {
        assert!(rig.enabled(there), "{there} arrives with the selection");
    }
    rig.select(&[]);
    assert!(!rig.present("Cut (Ctrl+X)"), "and leaves with it");
    // Always on: the palette, the toggles, the views, the map, folder sizes, text search, the tools.
    for on in [
        "Command palette (Ctrl+K)",
        "Show hidden items (Ctrl+H)",
        "Preview pane (Alt+P)",
        "Dual pane: two folders side by side (Ctrl+Shift+D)",
        "Compare panes: highlight differences between both panes (Ctrl+Shift+M)",
        "List (Ctrl+Shift+6)",
        "Grid, with thumbnails (Ctrl+Shift+2)",
        "Disk usage",
        "Folder sizes",
        "Tools",
        "Run",
    ] {
        if on == "Run" {
            // No project tasks here.
            assert!(!rig.present(on));
        } else {
            assert!(rig.enabled(on), "{on}");
        }
    }
    // A dual pane's buttons and the Recycle Bin's aren't there.
    for absent in [
        "Copy to the other pane",
        "Move to the other pane",
        "Restore",
        "Extract all",
    ] {
        assert!(!rig.present(absent), "{absent}");
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_selection_turns_on_what_acts_on_it_and_names_how_many_rename_takes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\notes.txt"]);
    assert_eq!(rig.facts().selected, 1);
    for on in [
        "Cut (Ctrl+X)",
        "Copy (Ctrl+C)",
        "Rename (F2) · Ctrl+Shift+R renames many",
        "Delete (Del) · Shift+Del deletes permanently",
    ] {
        assert!(rig.enabled(on), "{on}");
    }
    rig.select(&["C:\\Work\\notes.txt", "C:\\Work\\todo.txt"]);
    assert!(rig.enabled("Rename 2 items (F2)"), "{:?}", rig.buttons());
    assert!(!rig.present("Rename (F2) · Ctrl+Shift+R renames many"));
    // Two files in one folder can be compared.
    assert!(rig.facts().pair.is_some());
    assert!(
        rig.enabled("Compare “notes.txt” and “todo.txt” (Ctrl+M)"),
        "{:?}",
        rig.buttons()
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn an_archive_is_read_only_copies_out_and_can_be_extracted_whole_at_its_top(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go("C:\\Work\\pack.zip");
    let f = rig.facts();
    assert!(f.read_only && !f.closed && !f.bin);
    assert_eq!(f.whole_archive.as_deref(), Some("C:\\Work\\pack.zip"));
    assert!(rig.present("Read-only archive"));
    assert!(rig.present("Extract all"));
    // The tools are for folders you may read and change: where they would be is the note.
    assert!(!rig.present("Tools"));
    assert!(!rig.enabled("New folder"));
    assert!(!rig.enabled("Paste (Ctrl+V)"));
    rig.select(&["C:\\Work\\pack.zip\\inner.txt"]);
    // Copy works from an archive (extracted), and says so; cut, rename and delete don't.
    assert!(rig.enabled("Copy (Ctrl+C): extracted, to paste anywhere"));
    assert!(!rig.enabled("Cut (Ctrl+X)"));
    assert!(!rig.enabled("Rename (F2) · Ctrl+Shift+R renames many"));
    assert!(!rig.enabled("Delete (Del) · Shift+Del deletes permanently"));

    // A folder inside the archive can't be extracted whole.
    rig.go("C:\\Work\\pack.zip\\docs");
    assert!(rig.facts().whole_archive.is_none());
    assert!(rig.present("Read-only archive") && !rig.present("Extract all"));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn extract_all_extracts_the_archive_beside_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go("C:\\Work\\pack.zip");
    rig.click("extract-all");
    for _ in 0..8 {
        rig.cx.run_until_parked();
    }
    assert_eq!(
        rig.disk.extractions().first().map(|(archive, _)| archive.clone()),
        Some("C:\\Work\\pack.zip".to_string())
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_recycle_bin_has_restore_delete_for_good_and_empty_instead_of_the_edits(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\notes.txt"]);
    let explorer = rig.cx.update(|_, cx| explorer::explorer(cx));
    explorer.update(&mut rig.cx, |e, cx| {
        e.delete_paths(vec!["C:\\Work\\notes.txt".into()], false, None, cx)
            .detach()
    });
    rig.cx.run_until_parked();
    rig.go(glint_model::paths::RECYCLE_BIN);
    assert!(rig.facts().bin && rig.facts().read_only);
    assert!(!rig.present("New folder") && !rig.present("Cut (Ctrl+X)") && !rig.present("Tools"));
    assert!(rig.present("Restore") && rig.present("Empty the Recycle Bin"));
    // Nothing chosen: nothing to restore or delete.
    assert!(!rig.enabled("Restore"));
    assert!(!rig.enabled("Delete for good (Del)"));

    let in_bin = explorer.read_with(&rig.cx, |e, _| e.active_tab().map(|t| t.entries()[0].path.clone()));
    let in_bin = in_bin.expect("the deleted file is in the bin");
    rig.select(&[&in_bin]);
    assert!(rig.enabled("Restore") && rig.enabled("Delete for good (Del)"));

    // Restore puts it back where it was; Empty asks the window, Delete for good is the Delete action.
    rig.click("restore");
    for _ in 0..8 {
        rig.cx.run_until_parked();
    }
    assert!(rig.disk.names("C:\\Work").contains(&"notes.txt".to_string()));
    rig.clear();
    rig.click("empty-bin");
    assert_eq!(rig.events(), [CommandBarEvent::Menu(MenuEvent::EmptyRecycleBin)]);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_search_keeps_the_edits_off_what_cant_be_made_and_this_pc_has_no_folder_tools(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    // This PC is not a folder: nothing is made or pasted there, no map, no folder sizes.
    assert!(!rig.facts().in_folder);
    for gone in [
        "New folder",
        "Paste (Ctrl+V)",
        "Disk usage",
        "Folder sizes",
        "List (Ctrl+Shift+6)",
    ] {
        assert!(!rig.present(gone), "{gone} has nothing to act on in This PC");
    }
    // The palette and the toggles still work.
    assert!(rig.enabled("Command palette (Ctrl+K)") && rig.enabled("Show hidden items (Ctrl+H)"));

    rig.go("C:\\Work");
    rig.act(|e, cx| {
        e.run_find("notes", explorer::Wider::default(), cx).detach();
    });
    for _ in 0..8 {
        rig.cx.run_until_parked();
    }
    let f = rig.facts();
    assert!(f.find, "a search is showing");
    for gone in ["New folder", "Paste (Ctrl+V)", "Disk usage", "Folder sizes"] {
        assert!(!rig.present(gone), "{gone} can't act on a search's results");
    }
    assert!(rig.present("List (Ctrl+Shift+6)"), "the views still apply");
    testing::set_rtl(false);
}

// ---- What a click does -----------------------------------------------------------------------------------------

#[gpui_kit::test]
fn the_edit_buttons_run_the_workspaces_actions(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\notes.txt"]);
    for id in ["new-folder", "cut", "copy", "paste", "rename", "delete"] {
        rig.click(id);
    }
    assert_eq!(rig.log(), ["NewFolder", "Cut", "Copy", "Paste", "Rename", "Delete"]);
    rig.clear();
    for id in ["disk-usage", "palette", "hidden", "preview", "dual"] {
        rig.click(id);
    }
    assert_eq!(
        rig.log(),
        [
            "DiskUsage",
            "CommandPalette",
            "ToggleHidden",
            "TogglePreview",
            "DualPane"
        ]
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_disabled_button_does_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    // An archive can't be changed: New folder and Paste are there, greyed out, and pressing them does nothing.
    rig.go("C:\\Work\\pack.zip");
    assert!(!rig.enabled("New folder") && !rig.enabled("Paste (Ctrl+V)"));
    rig.click("new-folder");
    rig.click("paste");
    assert!(rig.log().is_empty());
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_view_buttons_choose_the_tabs_view_and_the_pressed_one_follows_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go("C:\\Work");
    let view = |rig: &Rig| rig.facts().view;
    assert_eq!(view(&rig), ViewMode::List);
    let pressed = |rig: &mut Rig, label: &str| rig.find(label).and_then(|(_, _, on)| on);
    assert_eq!(pressed(&mut rig, "List (Ctrl+Shift+6)"), Some(true));
    assert_eq!(pressed(&mut rig, "Grid, with thumbnails (Ctrl+Shift+2)"), Some(false));
    rig.click("view-grid");
    assert_eq!(view(&rig), ViewMode::Grid);
    assert_eq!(pressed(&mut rig, "Grid, with thumbnails (Ctrl+Shift+2)"), Some(true));
    rig.click("view-columns");
    assert_eq!(view(&rig), ViewMode::Columns);
    rig.click("view-list");
    assert_eq!(view(&rig), ViewMode::List);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_disk_usage_map_unpresses_both_views_and_a_view_button_takes_it_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go("C:\\Work");
    let tab = rig.cx.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id());
    rig.cx.update(|_, cx| disk_usage::set(cx, tab, true));
    rig.settle();
    assert!(rig.facts().mapped);
    let pressed = |rig: &mut Rig, label: &str| rig.find(label).and_then(|(_, _, on)| on);
    assert_eq!(pressed(&mut rig, "Disk usage"), Some(true));
    assert_eq!(
        pressed(&mut rig, "List (Ctrl+Shift+6)"),
        Some(false),
        "neither view is pressed"
    );
    rig.click("view-list");
    assert!(!rig.facts().mapped, "back to the files");
    assert_eq!(pressed(&mut rig, "Disk usage"), Some(false));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn in_two_panes_items_go_to_the_other_pane_and_compare_panes_flips(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go("C:\\Work");
    rig.act(|e, cx| e.toggle_dual(cx));
    rig.go("C:\\Other");
    rig.act(|e, cx| e.switch_pane(cx));
    let f = rig.facts();
    assert!(f.dual && f.other, "the other pane shows a folder");
    assert!(
        !rig.present("Copy to the other pane"),
        "nothing is selected: nothing to send"
    );
    rig.select(&["C:\\Work\\todo.txt"]);
    assert!(rig.enabled("Copy to the other pane") && rig.enabled("Move to the other pane"));
    // The same name in the other folder is its namesake: one file here compares with it.
    rig.select(&["C:\\Work\\notes.txt"]);
    assert!(
        rig.enabled("Compare “notes.txt” and “notes.txt” (Ctrl+M)"),
        "{:?}",
        rig.buttons()
    );
    assert_eq!(
        rig.facts().pair.map(|p| (p.left, p.right)),
        Some(("C:\\Work\\notes.txt".to_string(), "C:\\Other\\notes.txt".to_string()))
    );
    rig.clear();
    rig.click("compare");
    assert!(matches!(
        rig.events().as_slice(),
        [CommandBarEvent::Menu(MenuEvent::Compare { left, right })]
            if left == "C:\\Work\\notes.txt" && right == "C:\\Other\\notes.txt"
    ));

    // Copy to the other pane copies through the explorer.
    rig.click("copy-other");
    for _ in 0..8 {
        rig.cx.run_until_parked();
    }
    assert!(rig.disk.names("C:\\Other").contains(&"notes.txt".to_string()), "copied");

    // Compare panes is pressed once flipped.
    let pressed = |rig: &mut Rig| {
        rig.find("Compare panes: highlight differences between both panes (Ctrl+Shift+M)")
            .and_then(|(_, _, on)| on)
    };
    assert_eq!(pressed(&mut rig), Some(false));
    rig.click("compare-panes");
    assert_eq!(pressed(&mut rig), Some(true));
    // One pane again: nothing to compare.
    rig.act(|e, cx| e.toggle_dual(cx));
    assert_eq!(pressed(&mut rig), Some(false));
    assert!(!rig.present("Copy to the other pane"));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn folder_sizes_say_stop_while_they_run_and_ask_the_window_either_way(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go("C:\\Work");
    rig.click("folder-sizes");
    assert_eq!(rig.events(), [CommandBarEvent::FolderSizes { stop: false }]);
    rig.bar
        .update(&mut rig.cx, |bar, cx| bar.set_folder_sizes_running(true, cx));
    rig.settle();
    assert!(rig.present("Stop") && !rig.present("Folder sizes"));
    rig.clear();
    rig.click("folder-sizes");
    assert_eq!(rig.events(), [CommandBarEvent::FolderSizes { stop: true }]);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_tile_size_menu_sets_the_size_and_shows_the_grid(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go("C:\\Work");
    // The arrow is the grid's: the list has none.
    assert!(!rig.present("Tile size: Medium (Ctrl+wheel, Ctrl+= and Ctrl+- in the grid)"));
    rig.click("view-grid");
    rig.click("tile-sizes");
    assert!(rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    let nodes = rig
        .bar
        .read_with(&rig.cx, |bar, cx| bar.menu_view().map(|v| v.read(cx).nodes().to_vec()))
        .expect("the menu is open");
    assert_eq!(
        labels(&nodes),
        [
            "Larger tiles",
            "Smaller tiles",
            "-",
            "Small",
            "Medium",
            "Large",
            "Extra large",
            "Huge"
        ]
    );
    // Medium is the one chosen; Ctrl+0 resets to it.
    assert_eq!(entry(&nodes, "Medium").check, Some(true));
    assert_eq!(entry(&nodes, "Medium").hint.as_deref(), Some("Ctrl+0"));
    assert_eq!(entry(&nodes, "Larger tiles").hint.as_deref(), Some("Ctrl+="));
    // Choose "Larger tiles" (the first row): the size grows and the grid shows.
    rig.press("enter");
    assert!(!rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    rig.settle();
    let f = rig.facts();
    assert_eq!(f.tile_size, TileSize::Large);
    assert_eq!(f.view, ViewMode::Grid);
    testing::set_rtl(false);
}

// ---- Menus ------------------------------------------------------------------------------------------------------

#[test]
fn the_new_menu_lists_a_folder_a_text_document_and_the_kinds_windows_makes() {
    let _guard = testing::lock();
    let kinds = vec![
        explorer::NewKind {
            ext: ".docx".into(),
            name: "Microsoft Word Document".into(),
            icon: None,
            by_app: true,
        },
        explorer::NewKind {
            ext: ".zip".into(),
            name: "Compressed (zipped) Folder".into(),
            icon: None,
            by_app: false,
        },
    ];
    let nodes = menus::new_menu(&kinds);
    assert_eq!(
        labels(&nodes),
        [
            "Folder",
            "Text document",
            "-",
            "Microsoft Word Document",
            "Compressed (zipped) Folder"
        ]
    );
    assert_eq!(entry(&nodes, "Folder").hint.as_deref(), Some("Ctrl+Shift+N"));
    assert_eq!(
        entry(&nodes, "Microsoft Word Document").run,
        Run::Ask(MenuEvent::NewOfKind { ext: ".docx".into() })
    );
    assert_eq!(labels(&menus::new_menu(&[])), ["Folder", "Text document"]);
}

fn folder_facts() -> Facts {
    let mut f = Facts::none();
    f.tab = Some(TabId(1));
    f.path = "C:\\Work".into();
    f.in_folder = true;
    f.can_flat = true;
    f.has_folders = true;
    f
}

#[test]
fn the_tools_menu_grows_as_the_bar_folds_and_is_greyed_for_what_cant_be_done() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let f = folder_facts();
    let at = |fold: usize| labels(&menus::tools_menu(&f, &[], fold, false));
    let plain = at(0);
    assert_eq!(
        plain,
        [
            "Terminal here, under the files",
            "Open in Terminal",
            "# Inspect",
            "What's locking this folder?",
            "Recent changes in this folder",
            "Moved and deleted: where did a file go?",
            "# Clean up",
            "Find duplicate files in this folder",
            "Clean up this folder…",
            "Folder rules: sort out what comes in…",
            "# Share",
            "Share this folder…",
            "# Check",
            "Scan this folder with Microsoft Defender",
        ]
    );
    // At 4 the map and folder sizes come in; at 5 the palette too.
    assert_eq!(&at(4)[..3], ["Disk usage", "Folder sizes", "-"]);
    assert_eq!(&at(5)[..2], ["Command palette", "-"]);
    assert_eq!(at(3), plain);

    let nodes = menus::tools_menu(&f, &[], 0, false);
    // What can't apply is not there; nothing is greyed with nothing selected.
    for gone in [
        "Compare two files",
        "File X-Ray: hashes and hidden streams",
        "Convert the selected pictures…",
    ] {
        assert!(!plain.iter().any(|row| row == gone), "{gone}");
    }
    assert!(!nodes.iter().any(|node| matches!(node, Node::Item(e) if e.disabled)));
    assert!(!entry(&nodes, "Find duplicate files in this folder").disabled);

    // A running measure says Stop; the map says how to get back.
    let mut mapped = f.clone();
    mapped.mapped = true;
    let nodes = menus::tools_menu(&mapped, &[], 4, true);
    assert_eq!(
        &labels(&nodes)[..2],
        ["Back to the file list", "Stop calculating folder sizes"]
    );
}

#[test]
fn the_tools_menu_speaks_of_the_selection_and_offers_its_tools_on_one_file() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let f = folder_facts();
    let one = file("C:\\Work", "photo.jpg", 5, 0);
    let nodes = menus::tools_menu(&f, std::slice::from_ref(&one), 0, false);
    let x_ray = entry(&nodes, "File X-Ray: hashes and hidden streams");
    assert!(!x_ray.disabled);
    assert_eq!(x_ray.run, Run::Ask(MenuEvent::XRay { path: one.path.clone() }));
    assert_eq!(
        entry(&nodes, "What's locking the selection?").run,
        Run::Ask(MenuEvent::Locks {
            paths: vec![one.path.clone()]
        })
    );
    assert!(
        !entry(&nodes, "Convert the selected pictures…").disabled,
        "a jpg converts"
    );
    assert_eq!(
        entry(&nodes, "Share the selection…").run,
        Run::Ask(MenuEvent::Share {
            paths: vec![one.path.clone()]
        })
    );
    assert_eq!(
        entry(&nodes, "Scan the selection with Microsoft Defender").run,
        Run::Ask(MenuEvent::Defender {
            paths: vec![one.path.clone()]
        })
    );
    // Two items: they are shared together (one path checks are for one thing).
    let two = [one.clone(), file("C:\\Work", "b.txt", 1, 0)];
    let nodes = menus::tools_menu(&f, &two, 0, false);
    assert_eq!(
        entry(&nodes, "Share the selection…").run,
        Run::Ask(MenuEvent::Share {
            paths: vec![one.path.clone(), two[1].path.clone()]
        })
    );
    assert!(!entry(&nodes, "Scan the selection with Microsoft Defender").disabled);
}

#[test]
fn the_tools_are_greyed_in_a_read_only_place_and_a_remote_has_no_clean_up() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut f = folder_facts();
    f.read_only = true;
    let nodes = menus::tools_menu(&f, &[], 0, false);
    let words = labels(&nodes);
    for off in ["Clean up this folder…", "Scan this folder with Microsoft Defender"] {
        assert!(
            !words.iter().any(|row| row == off),
            "{off} is left out of a read-only place"
        );
    }
    // The rules in general still open (an empty folder asks for them all).
    assert_eq!(
        entry(&nodes, "Folder rules: sort out what comes in…").run,
        Run::Ask(MenuEvent::Rule { folder: String::new() })
    );
    f.read_only = false;
    let nodes = menus::tools_menu(&f, &[], 0, false);
    assert_eq!(
        entry(&nodes, "Folder rules: sort out what comes in…").run,
        Run::Ask(MenuEvent::Rule {
            folder: "C:\\Work".into()
        })
    );
}

/// The View menu's row for the flat view.
const FLAT: &str = "Flat view: every file in this folder and its subfolders";

#[test]
fn the_view_menu_has_the_toggles_and_the_views_only_when_the_bar_is_that_narrow() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut f = folder_facts();
    f.show_hidden = true;
    f.dual = true;
    let narrow = menus::view_menu(&f, 3);
    assert_eq!(
        labels(&narrow),
        ["Show hidden items", FLAT, "Preview pane", "Dual pane", "Compare panes"]
    );
    // The flat view is on offer in a folder (with its key), off while it can't be shown (This PC), and checked while on.
    assert_eq!(entry(&narrow, FLAT).hint.as_deref(), Some("Ctrl+B"));
    assert!(!entry(&narrow, FLAT).disabled && entry(&narrow, FLAT).check == Some(false));
    let mut shown = f.clone();
    shown.flat = true;
    assert_eq!(entry(&menus::view_menu(&shown, 3), FLAT).check, Some(true));
    assert!(
        !labels(&menus::view_menu(&Facts::none(), 3))
            .iter()
            .any(|row| row == FLAT)
    );
    assert_eq!(entry(&narrow, "Show hidden items").check, Some(true));
    assert_eq!(entry(&narrow, "Show hidden items").hint.as_deref(), Some("Ctrl+H"));
    assert_eq!(entry(&narrow, "Preview pane").hint.as_deref(), Some("Alt+P"));
    assert_eq!(entry(&narrow, "Dual pane").check, Some(true));
    assert_eq!(entry(&narrow, "Compare panes").check, Some(false));
    let narrower = menus::view_menu(&f, 5);
    assert_eq!(
        labels(&narrower),
        [
            "List",
            "Grid, with thumbnails",
            "Columns",
            "-",
            "Show hidden items",
            FLAT,
            "Preview pane",
            "Dual pane",
            "Compare panes"
        ]
    );
    assert_eq!(entry(&narrower, "List").check, Some(true));
    assert_eq!(entry(&narrower, "List").hint.as_deref(), Some("Ctrl+Shift+6"));
    // Where views can't be chosen (This PC) they are not offered; a map unchecks them.
    let pc = Facts::none();
    assert!(!labels(&menus::view_menu(&pc, 5)).iter().any(|row| row == "List"));
    f.mapped = true;
    assert_eq!(entry(&menus::view_menu(&f, 5), "List").check, Some(false));
}

#[test]
fn the_edits_menu_has_what_the_folded_buttons_had_with_their_conditions() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut f = folder_facts();
    // Nothing selected: only what needs no selection, and nothing greyed.
    let nothing = menus::edits_menu(&f);
    assert_eq!(labels(&nothing), ["Paste"]);
    assert!(!entry(&nothing, "Paste").disabled);
    f.selected = 1;
    let nodes = menus::edits_menu(&f);
    assert_eq!(labels(&nodes), ["Cut", "Copy", "Paste", "-", "Rename", "Delete"]);
    assert!(!nodes.iter().any(|node| matches!(node, Node::Item(e) if e.disabled)));
    assert_eq!(entry(&nodes, "Cut").hint.as_deref(), Some("Ctrl+X"));
    assert_eq!(entry(&nodes, "Rename").hint.as_deref(), Some("F2"));
    assert_eq!(entry(&nodes, "Delete").hint.as_deref(), Some("Del"));
    assert!(entry(&nodes, "Delete").danger);

    f.selected = 3;
    f.dual = true;
    f.other = true;
    f.pair = Some(Pair {
        left: "C:\\a\\x.txt".into(),
        left_name: "x.txt".into(),
        right: "C:\\b\\x.txt".into(),
        right_name: "x.txt".into(),
    });
    let nodes = menus::edits_menu(&f);
    assert_eq!(
        labels(&nodes),
        [
            "Cut",
            "Copy",
            "Paste",
            "Copy to the other pane",
            "Move to the other pane",
            "Compare “x.txt” and “x.txt”",
            "-",
            "Rename 3 items",
            "Delete"
        ]
    );
    assert!(!entry(&nodes, "Copy to the other pane").disabled);
    // Read-only: only Copy (extracted) stays.
    f.read_only = true;
    let nodes = menus::edits_menu(&f);
    assert!(entry(&nodes, "Cut").disabled && entry(&nodes, "Paste").disabled);
    assert!(entry(&nodes, "Delete").disabled && entry(&nodes, "Rename 3 items").disabled);
    assert!(!entry(&nodes, "Copy").disabled);
}

#[test]
fn a_project_menu_lists_tasks_under_the_projects_and_offers_the_tool_a_project_needs() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let groups = vec![
        TaskGroup {
            folder: "C:\\Work\\app".into(),
            source: "npm".into(),
            tasks: vec![
                ProjectTask {
                    name: "build".into(),
                    command: "npm run build".into(),
                    detail: "vite build".into(),
                },
                ProjectTask {
                    name: "test".into(),
                    command: "npm run test".into(),
                    detail: String::new(),
                },
            ],
            missing: None,
        },
        TaskGroup {
            folder: "C:\\Work".into(),
            source: "just".into(),
            tasks: vec![],
            missing: Some("just".into()),
        },
    ];
    let nodes = menus::tasks_menu(&groups);
    assert_eq!(
        labels(&nodes),
        [
            "# app · npm",
            "build: vite build",
            "test",
            "# Work · just",
            "Install just to run these"
        ]
    );
    assert_eq!(
        Pick::of(&entry(&nodes, "test").run),
        Some(Pick::Task { group: 0, task: 1 })
    );
    assert_eq!(
        entry(&nodes, "Install just to run these").run,
        Run::Ask(MenuEvent::InstallTool { tool: "just".into() })
    );
}

#[test]
fn a_pick_survives_being_carried_in_a_run() {
    let picks = [
        Pick::Hidden,
        Pick::Preview,
        Pick::Dual,
        Pick::ComparePanes,
        Pick::View(ViewMode::List),
        Pick::View(ViewMode::Grid),
        Pick::View(ViewMode::Columns),
        Pick::Tiles(TileSize::Small),
        Pick::Tiles(TileSize::Huge),
        Pick::Larger,
        Pick::Smaller,
        Pick::Palette,
        Pick::DiskUsage,
        Pick::FolderSizes,
        Pick::TerminalPane,
        Pick::CopyToOther,
        Pick::MoveToOther,
        Pick::Task { group: 3, task: 12 },
    ];
    for pick in picks {
        assert_eq!(Pick::of(&pick.run()), Some(pick.clone()), "{pick:?}");
    }
    // A folder a menu would open is not a pick.
    assert_eq!(Pick::of(&Run::Do(Task::Navigate("C:\\Work".into()))), None);
    assert_eq!(Pick::of(&Run::Do(Task::Navigate("command-bar:nonsense".into()))), None);
    assert_eq!(Pick::of(&Run::Nothing), None);
}

#[gpui_kit::test]
fn opening_a_menu_and_choosing_a_row_runs_it_and_escape_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go("C:\\Work");
    rig.click("new-menu");
    assert!(rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    rig.press("escape");
    assert!(!rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    // Open again and take the first row, Folder: the New folder action.
    // The press that closed a menu belongs to the button that opened it, for a moment.
    std::thread::sleep(SAME_PRESS + Duration::from_millis(50));
    rig.click("new-menu");
    assert!(rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    rig.press("enter");
    assert!(!rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    assert_eq!(rig.log(), ["NewFolder"]);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_tools_row_hands_its_dialog_to_the_window_as_a_menu_event(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go(r"C:\Work");
    // Open the Tools menu and walk down to "Recent changes in this folder" with the keyboard.
    rig.click("tools");
    let nodes = rig
        .bar
        .read_with(&rig.cx, |bar, cx| bar.menu_view().map(|v| v.read(cx).nodes().to_vec()))
        .expect("open");
    let rows: Vec<&Entry> = nodes
        .iter()
        .filter_map(|n| match n {
            Node::Item(e) if !e.disabled => Some(e),
            _ => None,
        })
        .collect();
    let at = rows
        .iter()
        .position(|e| e.label == "Recent changes in this folder")
        .expect("the row");
    for _ in 0..at {
        rig.press("down");
    }
    rig.press("enter");
    assert_eq!(
        rig.events(),
        [CommandBarEvent::Menu(MenuEvent::Timeline {
            folder: r"C:\Work".into()
        })]
    );
    // Folder rules with no folder is the window's dialog, not an event: the bar opens it itself.
    rig.clear();
    assert!(!rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    testing::set_rtl(false);
}

// ---- Project tasks ---------------------------------------------------------------------------------------------

fn tasks_source() -> Sources {
    let mut sources = Sources::empty();
    sources.tasks = Rc::new(|folder| {
        Box::pin(async move {
            Ok(if folder == "C:\\Work" {
                vec![TaskGroup {
                    folder,
                    source: "npm".into(),
                    tasks: vec![ProjectTask {
                        name: "build".into(),
                        command: "npm run build".into(),
                        detail: String::new(),
                    }],
                    missing: None,
                }]
            } else {
                Vec::new()
            })
        })
    });
    sources
}

#[gpui_kit::test]
fn a_run_button_appears_for_a_project_and_a_task_goes_to_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open_with(cx, false, 1000., tasks_source());
    rig.go("C:\\Other");
    assert!(!rig.present("Run"));
    rig.go("C:\\Work");
    for _ in 0..16 {
        rig.cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
    rig.settle();
    assert!(rig.present("Run"), "the project's tasks were read");
    rig.click("run");
    assert!(rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    // The first row past the heading is the task.
    rig.press("enter");
    assert_eq!(
        rig.events(),
        [CommandBarEvent::RunTask {
            folder: "C:\\Work".into(),
            command: "npm run build".into()
        }]
    );
    // Back in a folder with nothing to run, it goes again.
    rig.go("C:\\Other");
    assert!(!rig.present("Run"));
    testing::set_rtl(false);
}

// ---- Folding -----------------------------------------------------------------------------------------------------

#[gpui_kit::test]
fn the_bar_folds_as_it_narrows_and_unfolds_as_it_widens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\notes.txt"]);
    assert_eq!(rig.fold(), 0);
    let wide_new = rig.find("New folder").expect("New folder").1.size.width;

    let mut folds = Vec::new();
    for width in [1400., 900., 700., 600., 500., 400., 300., 200.] {
        rig.width(width);
        folds.push(rig.fold());
    }
    assert!(
        folds.windows(2).all(|pair| pair[0] <= pair[1]),
        "narrower never unfolds: {folds:?}"
    );
    assert_eq!(folds[0], 0);
    assert_eq!(*folds.last().expect("folds"), MOST, "{folds:?}");
    // Every fold between is used on the way (the bar goes through them as the widths shrink).
    assert!(
        folds.iter().collect::<std::collections::HashSet<_>>().len() >= 4,
        "{folds:?}"
    );

    // Back to wide: every label is back.
    rig.width(1400.);
    assert_eq!(rig.fold(), 0);
    assert_eq!(rig.find("New folder").expect("New folder").1.size.width, wide_new);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn each_fold_hides_what_the_typescript_hid(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.go("C:\\Work");
    // With something selected, so Cut, Copy, Rename and Delete are there to fold.
    rig.select(&["C:\\Work\\notes.txt"]);
    // Find a width for each fold by narrowing until the bar reaches it.
    let mut seen: std::collections::BTreeMap<usize, f32> = Default::default();
    let mut width = 1400.;
    while width > 150. {
        rig.width(width);
        seen.entry(rig.fold()).or_insert(width);
        width -= 20.;
    }
    for fold in 0..=MOST {
        assert!(seen.contains_key(&fold), "fold {fold} never reached: {seen:?}");
    }
    let at = |rig: &mut Rig, fold: usize| rig.width(seen[&fold]);

    // Fold 0 shows the words beside the icons: the button is wider than its icon alone.
    at(&mut rig, 0);
    let wide = rig.find("New folder").expect("New folder").1.size.width;
    // Fold 1 and 2 take the labels off but keep the buttons and their names.
    at(&mut rig, 1);
    let icon_only = rig.find("New folder").expect("the name stays").1.size.width;
    assert!(icon_only < wide, "labels go first: {icon_only:?} < {wide:?}");
    assert!(rig.present("Disk usage") && rig.present("Show hidden items (Ctrl+H)"));
    // Fold 3: the four toggles are in the View menu.
    at(&mut rig, 3);
    assert!(!rig.present("Show hidden items (Ctrl+H)") && !rig.present("Preview pane (Alt+P)"));
    assert!(rig.present("View: hidden items, preview pane, dual pane, compare panes"));
    assert!(rig.present("Disk usage"));
    // Fold 4: Disk usage and Folder sizes are in the Tools menu.
    at(&mut rig, 4);
    assert!(!rig.present("Disk usage") && !rig.present("Folder sizes"));
    assert!(rig.present("List (Ctrl+Shift+6)") && rig.present("Command palette (Ctrl+K)"));
    // Fold 5: list and grid are in the View menu, the palette in Tools.
    at(&mut rig, 5);
    assert!(!rig.present("List (Ctrl+Shift+6)") && !rig.present("Command palette (Ctrl+K)"));
    assert!(rig.present("View: list or grid, hidden items, preview pane, dual pane, compare panes"));
    assert!(rig.present("Cut (Ctrl+X)"));
    // Fold 6: the edits are in a "…" menu.
    at(&mut rig, 6);
    assert!(!rig.present("Cut (Ctrl+X)") && !rig.present("Delete (Del) · Shift+Del deletes permanently"));
    assert!(rig.present("Cut, copy, paste, rename, delete"));
    // What was folded is still reachable: the Tools menu at this fold has them.
    rig.click("tools");
    let nodes = rig
        .bar
        .read_with(&rig.cx, |bar, cx| bar.menu_view().map(|v| v.read(cx).nodes().to_vec()))
        .expect("the Tools menu is open");
    let words = labels(&nodes);
    assert_eq!(&words[..5], ["Command palette", "-", "Disk usage", "Folder sizes", "-"]);
    rig.press("escape");
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn what_is_shown_fits_inside_the_bar_at_every_fold_but_the_last(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.go("C:\\Work");
    let mut width = 1400.;
    while width > 330. {
        rig.width(width);
        let end = rig.cx.update(|window, cx| {
            window.render_frame(cx);
            window.find("command-bar").bounds().right()
        });
        // The last button at the end edge: the compare panes toggle, or the View menu once they fold into it.
        let last = rig.cx.update(|window, _| {
            window
                .try_find("compare-panes")
                .or_else(|| window.try_find("view-menu"))
                .map(|e| e.bounds().right())
                .expect("the end of the bar")
        });
        if rig.fold() < MOST {
            assert!(
                last <= end + px(1.),
                "at {width} (fold {}): {last:?} past {end:?}",
                rig.fold()
            );
        }
        width -= 50.;
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn text_size_and_the_button_set_are_measured_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1000.);
    rig.go("C:\\Work");
    let before = rig.fold();
    // Dual pane adds buttons: the bar needs more, so it never folds less than before.
    rig.act(|e, cx| e.toggle_dual(cx));
    assert!(rig.fold() >= before);
    rig.width(1400.);
    assert_eq!(rig.fold(), 0);
    testing::set_rtl(false);
}

// ---- Names, keys and tooltips ------------------------------------------------------------------------------------

#[gpui_kit::test]
fn every_control_has_a_name_and_no_two_share_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.go("C:\\Work");
    rig.act(|e, cx| e.toggle_dual(cx));
    rig.go("C:\\Other");
    rig.select(&["C:\\Other\\other.txt"]);
    let names = rig.buttons();
    assert!(names.len() >= 20, "{names:?}");
    let mut seen = std::collections::HashSet::new();
    for name in &names {
        assert!(!name.is_empty());
        assert!(seen.insert(name.clone()), "two controls are named {name:?}: {names:?}");
    }
    let (toolbar, views) = rig.cx.update(|window, _| {
        (
            window.try_find_by_label("Commands").map(|e| e.role()),
            window.try_find_by_label("View").map(|e| e.role()),
        )
    });
    assert_eq!(toolbar, Some(Some(Role::Toolbar)));
    assert_eq!(views, Some(Some(Role::Group)));
    testing::set_rtl(false);
}

#[test]
fn the_tooltips_name_the_keys_the_bindings_table_gives_each_action() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    for (sentence, expected) in [
        (
            keyed("New folder ({0})", &[&actions::NewFolder]),
            "New folder (Ctrl+Shift+N)",
        ),
        (keyed("Cut ({0})", &[&actions::Cut]), "Cut (Ctrl+X)"),
        (keyed("Copy ({0})", &[&actions::Copy]), "Copy (Ctrl+C)"),
        (keyed("Paste ({0})", &[&actions::Paste]), "Paste (Ctrl+V)"),
        (
            keyed(
                "Rename ({0}) · {1} renames many",
                &[&actions::Rename, &actions::BatchRename],
            ),
            "Rename (F2) · Ctrl+Shift+R renames many",
        ),
        (
            keyed(
                "Delete ({0}) · {1} deletes permanently",
                &[&actions::Delete, &actions::DeletePermanently],
            ),
            "Delete (Del) · Shift+Del deletes permanently",
        ),
        (
            keyed("Command palette ({0})", &[&actions::CommandPalette]),
            "Command palette (Ctrl+K)",
        ),
        (
            keyed("Show hidden items ({0})", &[&actions::ToggleHidden]),
            "Show hidden items (Ctrl+H)",
        ),
        (
            keyed("Preview pane ({0})", &[&actions::TogglePreview]),
            "Preview pane (Alt+P)",
        ),
        (
            keyed("Dual pane: two folders side by side ({0})", &[&actions::DualPane]),
            "Dual pane: two folders side by side (Ctrl+Shift+D)",
        ),
        (
            keyed(
                "Compare panes: highlight differences between both panes ({0})",
                &[&actions::ComparePanes],
            ),
            "Compare panes: highlight differences between both panes (Ctrl+Shift+M)",
        ),
        (keyed("List ({0})", &[&actions::ListView]), "List (Ctrl+Shift+6)"),
        (
            keyed("Grid, with thumbnails ({0})", &[&actions::GridView]),
            "Grid, with thumbnails (Ctrl+Shift+2)",
        ),
        (
            keyed("Compare files ({0})", &[&actions::CompareFiles]),
            "Compare files (Ctrl+M)",
        ),
    ] {
        assert_eq!(sentence, expected);
    }
    // Every action the bar names a key for is bound.
    for action in [
        &actions::NewFolder as &dyn Action,
        &actions::Cut,
        &actions::Copy,
        &actions::Paste,
        &actions::Rename,
        &actions::BatchRename,
        &actions::Delete,
        &actions::DeletePermanently,
        &actions::CommandPalette,
        &actions::ToggleHidden,
        &actions::TogglePreview,
        &actions::DualPane,
        &actions::ComparePanes,
        &actions::ListView,
        &actions::GridView,
        &actions::GridLarger,
        &actions::GridSmaller,
        &actions::GridReset,
        &actions::CompareFiles,
        &actions::ToggleTerminal,
    ] {
        assert!(keys_of(action).is_some(), "{} has no key", action.name());
    }
}

// ---- The Arabic interface ----------------------------------------------------------------------------------------

#[gpui_kit::test]
fn in_arabic_the_bar_mirrors_and_the_tooltips_are_the_catalogs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, true, 1200.);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\تقرير.txt"]);
    // The start edge is the right: New folder is right of the palette, and the view toggles are at the left end.
    let new = rig.find("New folder").expect("the catalog's New folder").1;
    let palette = rig.find("Command palette (Ctrl+K)").expect("the catalog's palette").1;
    assert!(
        new.left() > palette.left(),
        "New folder {new:?} is at the start (right), the palette {palette:?} at the end"
    );
    // Cut, Paste, hidden items and the preview pane are in the catalog with their keys.
    for name in [
        "Cut (Ctrl+X)",
        "Paste (Ctrl+V)",
        "Show hidden items (Ctrl+H)",
        "Preview pane (Alt+P)",
    ] {
        assert!(rig.present(name), "{name}");
    }
    // Cut and Copy keep their order along the reading direction: Cut is first, so it is right of Copy.
    let cut = rig.find("Cut (Ctrl+X)").expect("cut").1;
    let paste = rig.find("Paste (Ctrl+V)").expect("paste").1;
    assert!(cut.left() > paste.left());
    // A sentence nobody translated stays English, whatever the direction.
    assert!(rig.present("Rename (F2) · Ctrl+Shift+R renames many"));
    // Narrow, the fold still works mirrored.
    rig.width(300.);
    assert!(rig.fold() > 0);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn an_arabic_name_is_in_the_compare_tooltip_and_the_menu_opens_toward_the_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, true, 1000.);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\تقرير.txt", "C:\\Work\\notes.txt"]);
    let pair = rig.facts().pair.expect("two files");
    assert_eq!(pair.left_name, "notes.txt");
    assert_eq!(pair.right_name, "تقرير.txt");
    let label = "Compare “notes.txt” and “تقرير.txt” (Ctrl+M)";
    assert!(rig.present(label), "{:?}", rig.buttons());
    // The New menu opens over its button (the island is at the foot of the window), anchored at the button's
    // start edge: the right in Arabic.
    rig.click("new-menu");
    let (at, button) = rig.bar.read_with(&rig.cx, |bar, _| {
        (
            bar.menu.as_ref().map(|m| m.at),
            bar.anchors.borrow().get("new").copied(),
        )
    });
    let (at, button) = (at.expect("open"), button.expect("measured"));
    assert_eq!(at.x, button.right());
    assert_eq!(at.y, button.top() - px(6.));
    rig.press("escape");
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_arabic_bar_in_the_recycle_bin_and_an_archive_names_things_in_arabic_or_english(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, true, 1200.);
    rig.go("C:\\Work\\pack.zip");
    // The catalog has "Restore"; the archive note has no Arabic yet and stays English.
    assert!(rig.present("Read-only archive") && rig.present("Extract all"));
    rig.go(glint_model::paths::RECYCLE_BIN);
    assert!(rig.present("Restore"), "{:?}", rig.buttons());
    testing::set_rtl(false);
}

// ---- Keyboard and icons -----------------------------------------------------------------------------------------

#[gpui_kit::test]
fn the_buttons_are_reached_with_tab_and_pressed_with_enter(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.go(r"C:\Work");
    // The bar takes the keyboard (as a click on empty space beside the buttons would), then Tab walks the buttons.
    rig.bar
        .update_in(&mut rig.cx, |bar, window, cx| bar.focus.focus(window, cx));
    rig.press("tab");
    rig.press("enter");
    assert_eq!(rig.log(), ["NewFolder"], "the first button is New folder");
    rig.clear();
    // New's arrow is next; Enter opens its menu, which has the keyboard until Escape.
    rig.press("tab");
    rig.press("enter");
    assert!(rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    rig.press("escape");
    assert!(!rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    testing::set_rtl(false);
}

#[test]
fn every_icon_the_bar_draws_is_in_the_embedded_assets() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    // A missing icon draws nothing and says nothing, so each one the bar uses is checked here, beside kit.rs's own
    // list.
    for name in [
        IconName::ArchiveRestore,
        IconName::BrushCleaning,
        IconName::Check,
        IconName::ChevronDown,
        IconName::ClipboardPaste,
        IconName::ClockArrowLeft,
        IconName::Columns2,
        IconName::Columns3,
        IconName::Command,
        IconName::Copy,
        IconName::CopyPlus,
        IconName::Download,
        IconName::Ellipsis,
        IconName::Eye,
        IconName::EyeOff,
        IconName::FileClock,
        IconName::FilePlus,
        IconName::FileText,
        IconName::Files,
        IconName::FingerprintPattern,
        IconName::FolderLock,
        IconName::FolderOutput,
        IconName::FolderPlus,
        IconName::GitCompareArrows,
        IconName::HardDrive,
        IconName::ImageDown,
        IconName::KeyRound,
        IconName::LayoutDashboard,
        IconName::LayoutGrid,
        IconName::List,
        IconName::LoaderCircle,
        IconName::Lock,
        IconName::PanelRight,
        IconName::PencilOff,
        IconName::PenLine,
        IconName::Play,
        IconName::RotateCcw,
        IconName::ScanSearch,
        IconName::Scissors,
        IconName::Send,
        IconName::ShieldCheck,
        IconName::SlidersHorizontal,
        IconName::SquareTerminal,
        IconName::TextSearch,
        IconName::Trash,
        IconName::WandSparkles,
        IconName::Wifi,
        IconName::Wrench,
        IconName::ZoomIn,
        IconName::ZoomOut,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

// ---- The basket ------------------------------------------------------------------------------------------------

#[gpui_kit::test]
fn the_basket_pill_is_in_the_island_only_while_the_basket_holds_something(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.go("C:\\Work");
    assert!(
        !rig.present("Basket 1 · 120 B") && !rig.present("Basket 2 · 129 B"),
        "no pill for an empty basket"
    );
    rig.act(|e, cx| e.add_to_basket(vec!["C:\\Work\\notes.txt".into()], cx));
    assert!(rig.present("Basket 1 · 120 B"));
    // It stays across folders, and counts.
    rig.go("C:\\Other");
    rig.act(|e, cx| e.add_to_basket(vec!["C:\\Other\\other.txt".into()], cx));
    assert!(rig.present("Basket 2 · 129 B"));
    rig.act(|e, cx| e.empty_basket(cx));
    assert!(!rig.present("Basket 2 · 129 B"), "the pill goes with the last item");
}

#[test]
fn the_baskets_menu_offers_the_four_jobs_lists_what_is_in_it_and_can_be_emptied() {
    let _guard = testing::lock();
    let here = Facts {
        in_folder: true,
        ..Facts::none()
    };
    let items: Vec<String> = (0..15).map(|n| format!("C:\\Work\\file{n}.txt")).collect();
    let nodes = menus::basket_menu(&items, &here);
    let label = |node: &Node| match node {
        Node::Item(entry) => Some(entry.label.to_string()),
        Node::Menu { label, .. } => Some(label.to_string()),
        _ => None,
    };
    let labels: Vec<String> = nodes.iter().filter_map(label).collect();
    assert_eq!(
        labels,
        [
            "Move here",
            "Copy here",
            "Zip",
            "Batch rename",
            "What is in it (15)",
            "Empty the basket"
        ]
    );
    // Each listed item takes itself out; past twelve it says how many more.
    let Some(Node::Menu { items: listed, .. }) = nodes.iter().find(|n| matches!(n, Node::Menu { .. })) else {
        panic!("the list of what it holds")
    };
    assert_eq!(listed.len(), 13);
    assert!(
        matches!(listed.last(), Some(Node::Heading(_))),
        "the count of the rest is a line, not a row"
    );
    assert!(matches!(
        &listed[0],
        Node::Item(Entry { run: Run::Ask(MenuEvent::BasketRemove { path }), .. }) if path == "C:\\Work\\file0.txt"
    ));
    // Move and Copy need a folder that can take them; the other two do not.
    let nowhere = menus::basket_menu(&items, &Facts::none());
    let offered: Vec<String> = nowhere
        .iter()
        .filter_map(|n| match n {
            Node::Item(entry) => {
                assert!(!entry.disabled, "nothing greyed");
                Some(entry.label.to_string())
            }
            _ => None,
        })
        .collect();
    assert_eq!(offered, ["Zip", "Batch rename", "Empty the basket"]);
    assert!(menus::basket_menu(&[], &here).is_empty());
}

// ---- The basket's drawer ---------------------------------------------------------------------------------------

/// An Arabic file name ("report.txt"), as the fake disk holds it.
const ARABIC: &str = "تقرير.txt";

impl Rig {
    fn drawer(&self) -> Entity<BasketDrawer> {
        self.bar.read_with(&self.cx, |bar, _| bar.drawer.clone())
    }

    fn drawer_open(&self) -> bool {
        self.drawer().read_with(&self.cx, |drawer, _| drawer.is_open())
    }

    fn click_id(&mut self, id: impl Into<ElementId>) {
        let id = id.into();
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        self.cx.run_until_parked();
        self.settle();
    }

    fn held(&mut self) -> Vec<String> {
        self.cx
            .update(|_, cx| explorer::explorer(cx).read(cx).basket().to_vec())
    }

    /// The basket holds two files from Work (one with an Arabic name) and the drawer is open over the pill.
    fn with_open_drawer(cx: &mut TestAppContext, rtl: bool) -> Rig {
        let mut rig = open(cx, rtl, 1400.);
        rig.go("C:\\Work");
        rig.act(|e, cx| e.add_to_basket(vec!["C:\\Work\\notes.txt".into(), format!("C:\\Work\\{ARABIC}")], cx));
        rig.click("basket");
        rig
    }

    fn jobs(&self) -> Vec<MenuEvent> {
        self.events()
            .into_iter()
            .filter_map(|event| match event {
                CommandBarEvent::Menu(menu) => Some(menu),
                _ => None,
            })
            .collect()
    }
}

#[gpui_kit::test]
fn pressing_the_pill_opens_a_drawer_with_a_named_row_for_each_item_and_escape_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::with_open_drawer(cx, false);
    assert!(rig.drawer_open());
    assert!(rig.present("Basket"), "the drawer is a group named Basket");
    assert!(rig.present("In the basket (2)"));
    assert!(rig.present("notes.txt, 120 B"));
    // An Arabic name is a row like any other.
    assert!(rig.present(&format!("{ARABIC}, 5 B")));
    assert!(rig.present("Basket: 2 items · 125 B"));
    // The jobs and the buttons that take items out are named.
    for name in [
        "Batch rename",
        "Compare",
        "Zip",
        "Move here",
        "Copy here",
        "Clear",
        "Close the basket",
    ] {
        assert!(rig.present(name), "{name}");
    }
    assert!(rig.present("Take out “notes.txt”"));
    rig.press("escape");
    rig.settle();
    assert!(!rig.drawer_open());
    assert!(!rig.present("In the basket (2)"));
    // The pill is still there, and pressing it opens the drawer again and closes it again.
    rig.click("basket");
    assert!(rig.drawer_open());
    // (The test window is too short for the drawer to clear the pill, so the second press is the command.)
    rig.bar
        .update_in(&mut rig.cx, |bar, window, cx| bar.toggle_basket(window, cx));
    rig.settle();
    assert!(!rig.drawer_open(), "the command closes it again");
}

#[gpui_kit::test]
fn the_command_opens_and_closes_the_drawer_and_an_empty_basket_has_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.go("C:\\Work");
    rig.bar
        .update_in(&mut rig.cx, |bar, window, cx| bar.toggle_basket(window, cx));
    rig.settle();
    assert!(!rig.drawer_open(), "nothing in the basket, nothing to open");
    rig.act(|e, cx| e.add_to_basket(vec!["C:\\Work\\notes.txt".into()], cx));
    rig.bar
        .update_in(&mut rig.cx, |bar, window, cx| bar.toggle_basket(window, cx));
    rig.settle();
    assert!(rig.drawer_open());
    rig.bar
        .update_in(&mut rig.cx, |bar, window, cx| bar.toggle_basket(window, cx));
    rig.settle();
    assert!(!rig.drawer_open());
}

#[gpui_kit::test]
fn an_item_is_taken_out_by_its_button_and_clear_empties_the_basket_and_closes_the_drawer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::with_open_drawer(cx, false);
    rig.click_id(("basket-take-out", 0usize));
    assert_eq!(rig.held().len(), 1);
    assert!(!rig.present("notes.txt, 120 B"), "the row went with the item");
    assert!(rig.present("In the basket (1)"));
    rig.click_id("basket-clear");
    assert!(rig.held().is_empty());
    assert!(!rig.drawer_open(), "an empty basket has no drawer");
    assert!(!rig.present("In the basket (1)"));
}

#[gpui_kit::test]
fn the_arrows_move_through_the_items_and_delete_takes_the_one_the_keyboard_is_on_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::with_open_drawer(cx, false);
    let cursor = |rig: &Rig| rig.drawer().read_with(&rig.cx, |drawer, _| drawer.cursor());
    assert_eq!(cursor(&rig), 0);
    rig.press("down");
    assert_eq!(cursor(&rig), 1);
    rig.press("down");
    assert_eq!(cursor(&rig), 1, "it stops at the last item");
    rig.press("home");
    assert_eq!(cursor(&rig), 0);
    rig.press("end");
    assert_eq!(cursor(&rig), 1);
    rig.press("delete");
    rig.settle();
    assert_eq!(
        rig.held(),
        ["C:\\Work\\notes.txt"],
        "the Arabic one, which the keyboard was on, went"
    );
    assert_eq!(cursor(&rig), 0);
    rig.press("backspace");
    rig.settle();
    assert!(rig.held().is_empty());
    assert!(!rig.drawer_open());
}

#[gpui_kit::test]
fn each_job_in_the_drawer_asks_the_window_for_the_action_the_baskets_menu_asks_for(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::with_open_drawer(cx, false);
    rig.clear();
    for id in [
        "basket-rename",
        "basket-zip",
        "basket-move",
        "basket-copy",
        "basket-compare",
    ] {
        rig.click_id(id);
    }
    assert_eq!(
        rig.jobs(),
        [
            MenuEvent::BasketRename,
            MenuEvent::BasketZip,
            MenuEvent::BasketMove,
            MenuEvent::BasketCopy,
            MenuEvent::Compare {
                left: "C:\\Work\\notes.txt".into(),
                right: format!("C:\\Work\\{ARABIC}"),
            },
        ]
    );
}

#[gpui_kit::test]
fn compare_needs_two_files_and_move_and_copy_need_a_folder_that_can_take_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::with_open_drawer(cx, false);
    assert!(rig.enabled("Compare"));
    assert!(rig.enabled("Move here") && rig.enabled("Copy here"));
    rig.act(|e, cx| e.add_to_basket(vec!["C:\\Work\\todo.txt".into()], cx));
    assert!(!rig.enabled("Compare"), "three files are not a pair");
    rig.clear();
    rig.click_id("basket-compare");
    assert!(rig.jobs().is_empty(), "a disabled job asks for nothing");
    rig.act(|e, cx| e.remove_from_basket("C:\\Work\\todo.txt", cx));
    assert!(rig.enabled("Compare"));
    // A folder is not a file to compare.
    rig.act(|e, cx| e.add_to_basket(vec!["C:\\Work\\src".into()], cx));
    rig.act(|e, cx| e.remove_from_basket("C:\\Work\\notes.txt", cx));
    assert!(!rig.enabled("Compare"));
    // Inside an archive nothing can be put.
    rig.go("C:\\Work\\pack.zip");
    assert!(!rig.enabled("Move here") && !rig.enabled("Copy here"));
    rig.clear();
    rig.click_id("basket-move");
    assert!(rig.jobs().is_empty());
}

#[gpui_kit::test]
fn dragging_a_row_takes_the_whole_basket_out_as_a_group(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::with_open_drawer(cx, false);
    let drawer = rig.drawer();
    drawer.update_in(&mut rig.cx, |drawer, window, cx| drawer.drag_out(window, cx));
    let dragged = drawer.read_with(&rig.cx, |drawer, _| drawer.dragged().to_vec());
    assert_eq!(dragged, [rig.held()]);
    assert_eq!(dragged[0].len(), 2);
}

#[gpui_kit::test]
fn the_drawer_works_mirrored_with_arabic_names(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::with_open_drawer(cx, true);
    assert!(rig.drawer_open());
    assert!(rig.present(&format!("{ARABIC}, 5 B")));
    assert!(rig.present("Copy here"));
    rig.press("escape");
    rig.settle();
    assert!(!rig.drawer_open());
    testing::set_rtl(false);
}

// ---- What the dock shows where ---------------------------------------------------------------------------------

/// The ids of the buttons the island draws now.
fn shown(rig: &mut Rig, ids: &[&'static str]) -> Vec<&'static str> {
    rig.cx.update(|window, cx| {
        window.render_frame(cx);
        ids.iter()
            .copied()
            .filter(|id| window.try_find(*id).is_some())
            .collect()
    })
}

#[gpui_kit::test]
fn a_plain_folder_shows_what_acts_here_and_a_folder_of_only_files_has_no_folder_sizes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.go("C:\\Work");
    assert!(rig.facts().has_folders);
    let all = [
        "new-folder",
        "paste",
        "disk-usage",
        "folder-sizes",
        "view-list",
        "flat",
        "palette",
        "tools",
    ];
    assert_eq!(shown(&mut rig, &all), all);
    // No folder inside: nothing for Folder sizes to measure; the map still has files to show.
    rig.go("C:\\Other");
    assert!(!rig.facts().has_folders);
    let here = shown(&mut rig, &all);
    assert!(
        !here.contains(&"folder-sizes") && here.contains(&"disk-usage"),
        "{here:?}"
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn folder_sizes_stays_while_it_runs_so_it_can_be_stopped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.go("C:\\Other");
    rig.bar
        .update(&mut rig.cx, |bar, cx| bar.set_folder_sizes_running(true, cx));
    rig.settle();
    assert!(rig.present("Stop"));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn search_results_drop_what_cant_act_on_them_and_keep_the_views(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.go("C:\\Work");
    rig.act(|e, cx| {
        e.run_find("notes", explorer::Wider::default(), cx).detach();
    });
    for _ in 0..8 {
        rig.cx.run_until_parked();
    }
    rig.select(&["C:\\Work\\notes.txt"]);
    let ids = [
        "new-folder",
        "paste",
        "disk-usage",
        "folder-sizes",
        "view-list",
        "copy",
        "tools",
    ];
    let here = shown(&mut rig, &ids);
    assert_eq!(here, ["view-list", "copy", "tools"], "{here:?}");
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_other_panes_buttons_and_compare_come_only_when_they_apply(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\todo.txt"]);
    let ids = ["copy-other", "move-other", "compare"];
    assert!(shown(&mut rig, &ids).is_empty(), "one pane, one file");
    rig.act(|e, cx| e.toggle_dual(cx));
    rig.go("C:\\Other");
    rig.act(|e, cx| e.switch_pane(cx));
    rig.select(&["C:\\Work\\todo.txt"]);
    // A file with no namesake over there: send it, nothing to compare.
    assert_eq!(shown(&mut rig, &ids), ["copy-other", "move-other"]);
    rig.select(&["C:\\Work\\notes.txt"]);
    assert_eq!(shown(&mut rig, &ids), ["copy-other", "move-other", "compare"]);
    testing::set_rtl(false);
}

#[test]
fn no_menu_of_the_dock_has_a_greyed_row_where_nothing_is_selected() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let f = folder_facts();
    let greyed = |nodes: &[Node]| nodes.iter().any(|node| matches!(node, Node::Item(e) if e.disabled));
    for fold in [0, 4, 5] {
        assert!(!greyed(&menus::tools_menu(&f, &[], fold, false)), "tools at {fold}");
        assert!(!greyed(&menus::view_menu(&f, fold)), "view at {fold}");
    }
    assert!(!greyed(&menus::edits_menu(&f)));
    assert!(!greyed(&menus::new_menu(&[])));
    // The tile sizes at either end offer only the step that exists.
    let smallest = labels(&menus::sizes_menu(TileSize::Small));
    assert!(smallest.contains(&"Larger tiles".to_string()) && !smallest.contains(&"Smaller tiles".to_string()));
    let tools = menus::tools_menu(&f, &[], 0, false);
    assert!(
        !labels(&tools).iter().any(|row| row.starts_with('#') && row.len() < 3),
        "no empty heading"
    );
}

#[test]
fn the_view_menu_holds_the_tile_sizes_once_the_arrow_has_folded_away() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut f = folder_facts();
    assert!(
        !labels(&menus::view_menu(&f, 5)).contains(&"Tile size>".to_string()),
        "a list has none"
    );
    f.view = ViewMode::Grid;
    assert!(labels(&menus::view_menu(&f, 5)).contains(&"Tile size>".to_string()));
    assert!(
        !labels(&menus::view_menu(&f, 3)).contains(&"Tile size>".to_string()),
        "the arrow is still in the bar"
    );
}

#[test]
fn the_island_eases_to_a_new_width_and_snaps_while_the_window_is_resized() {
    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut ease = Ease::default();
    // The first width is taken as it is.
    assert_eq!(ease.step(Some(400.), 1000., false, at(0)), None);
    // Buttons arrive: the island is held at 400 and grows toward 460, never jumping.
    let first = ease.step(Some(460.), 1000., false, at(1000)).expect("pinned");
    assert!((first - 400.).abs() < 1.);
    let mid = ease.step(Some(460.), 1000., false, at(1085)).expect("moving");
    assert!(mid > 400. && mid < 460., "{mid}");
    assert!(ease.moving());
    assert_eq!(
        ease.step(Some(460.), 1000., false, at(1400)),
        Some(460.),
        "arrived, held at its width"
    );
    assert!(!ease.moving());
    // Reduce motion lands at once.
    assert_eq!(ease.step(Some(300.), 1000., true, at(1500)), None);
    // A window being resized does not slide the island behind it.
    assert_eq!(ease.step(Some(300.), 900., false, at(1600)), None);
    assert_eq!(ease.step(Some(350.), 900., false, at(1700)), None);
    // Content not painted yet: what was shown is held.
    let held = ease.step(None, 900., false, at(2500));
    assert_eq!(held, Some(350.));
}

#[gpui_kit::test]
fn the_dock_draws_with_motion_on_while_buttons_come_and_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 1400.);
    rig.cx.update(|_, cx| cx.set_reduce_motion(false));
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\notes.txt"]);
    for _ in 0..6 {
        rig.cx.update(|window, cx| window.render_frame(cx));
        rig.cx.run_until_parked();
    }
    assert!(rig.present("Cut (Ctrl+X)"));
    rig.select(&[]);
    for _ in 0..6 {
        rig.cx.update(|window, cx| window.render_frame(cx));
    }
    assert!(!rig.present("Cut (Ctrl+X)"));
    rig.cx.update(|_, cx| cx.set_reduce_motion(true));
    testing::set_rtl(false);
}
