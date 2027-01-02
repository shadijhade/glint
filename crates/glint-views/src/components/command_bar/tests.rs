//! Headless tests of the command bar: the buttons' states for a folder, a selection, an archive and the Recycle
//! Bin; what a click does; folding at narrow widths; the menus; and the Arabic interface. A fake disk stands
//! behind the explorer.

use super::*;
use crate::components::keyed::{keyed, keyed_with, keys_of};
use crate::components::menus::Entry;
use crate::components::shown::{Shown, shown_in};
use crate::components::time_machine::{self, Source};
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::{NavOptions, TabId};
use crate::testing;
use facts::SEARCHES;
use glint_model::entries::attr;
use glint_model::location::Location;
use glint_model::num::saturating_i32;
use glint_model::paths::{Keeper, into_text};
use glint_model::style::BarFill;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::path::PathBuf;

/// Room for every button with its word.
pub(super) const WIDE: f32 = 3200.;

/// Makes the tests' window wide enough for the bar at [`WIDE`]: a button past its edge takes no click.
pub(super) fn widen(cx: &VisualTestContext) {
    cx.simulate_resize(size(px(WIDE + 100.), px(700.)));
}

/// The window's content: the bar in a box of a width the test sets, near the foot of the window as in the app, listening
/// for every action the bar dispatches (the workspace's handlers, here a log) and for the bar's own events.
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
            div().pt(px(600.)).w(self.width),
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

/// An archive that Glint can read and not write.
const RAR: &str = "C:\\Work\\old.rar";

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
    disk.archive_folder(RAR, RAR, vec![file(RAR, "inner.txt", 4, 0)]);
    disk
}

fn open(cx: &mut TestAppContext, rtl: bool, width: f32) -> Rig {
    open_with(cx, rtl, width, Sources::empty())
}

fn open_with(cx: &mut TestAppContext, rtl: bool, width: f32, sources: Sources) -> Rig {
    cx.update(testing::init);
    open_app(cx, rtl, width, sources)
}

/// [`open_with`], where the test has started the app.
fn open_app(cx: &mut TestAppContext, rtl: bool, width: f32, sources: Sources) -> Rig {
    let disk = disk();
    cx.update(|cx| {
        explorer::init_with(cx, disk.source());
        time_machine::init_with(cx, Source::none());
    });
    testing::set_rtl(rtl);
    let (visual, host) = testing::open_window(cx, |window, cx| {
        let bar = cx.new(|cx| CommandBar::with_sources(window, cx, sources));
        cx.new(|cx| {
            let events: Rc<RefCell<Vec<CommandBarEvent>>> = Rc::default();
            let sink = events.clone();
            let subscription = cx.subscribe(&bar, move |_, _, event: &CommandBarEvent, _| {
                sink.borrow_mut().push(event.clone());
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
    widen(&visual);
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

/// Draws until the bar stops changing (it measures, folds and draws again).
pub(super) fn settle_bar(cx: &mut VisualTestContext, bar: &Entity<CommandBar>) {
    let mut last = None;
    let mut stable = 0;
    for _ in 0..40 {
        cx.update(TestWindowExt::render_frame);
        cx.run_until_parked();
        let now = bar.read_with(cx, |bar, _| {
            let m = &bar.measured;
            (
                bar.fold(),
                saturating_i32(m.bar.get()),
                saturating_i32(m.left.get()),
                saturating_i32(m.right.get()),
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

impl Rig {
    /// Draws until the bar stops changing (it measures, folds and draws again).
    fn settle(&mut self) {
        settle_bar(&mut self.cx, &self.bar);
    }

    fn fold(&self) -> Fold {
        self.bar.read_with(&self.cx, |bar, _| bar.fold())
    }

    /// Each fold with the least width that is enough for it (the last is for anything narrower), without the one for "…"
    /// where that has nothing yet. What the bar needs is measured off screen: it is what is then drawn, to the pixel, or
    /// the bar would fold with room to spare, or be cut.
    fn widths_of_the_folds(&mut self) -> Vec<(Fold, f32)> {
        self.width(WIDE);
        let mut widths = Vec::new();
        while self.fold() < Fold::Edits {
            let fold = self.fold();
            let (_, island) = self.bar.read_with(&self.cx, |bar, _| bar.widths(16.));
            // With the air the island keeps from the dock's edges.
            let need = island + 8.;
            self.width(need);
            assert_eq!(self.fold(), fold, "{need} px is enough");
            widths.push((fold, need));
            self.width(need - 1.5);
            assert!(self.fold() > fold, "{fold:?} in less than its {need} px");
        }
        widths.push((Fold::Edits, 200.));
        let (more, sizes) = self.bar.read_with(&self.cx, |bar, _| {
            let more = menus::edits_menu(&bar.facts, Fold::More, bar.copied.path.is_some());
            (!more.is_empty(), bar.facts.view.is_some_and(ViewMode::is_tiles))
        });
        let every = Fold::ALL
            .into_iter()
            .filter(|fold| (more || *fold != Fold::More) && (sizes || *fold != Fold::Sizes));
        assert!(widths.iter().map(|(fold, _)| *fold).eq(every), "{widths:?}");
        widths
    }

    /// How wide a button is.
    fn wide(&mut self, id: &'static str) -> Pixels {
        testing::bounds_of(&mut self.cx, id).size.width
    }

    /// The names of the buttons that are a picture and no word: they are square.
    fn pictures(&mut self) -> Vec<String> {
        self.cx.update(|window, cx| {
            window.render_frame(cx);
            window
                .find_all_by_role(Role::Button)
                .into_iter()
                .filter(|button| {
                    let size = button.bounds().size;
                    size.width <= size.height
                })
                .filter_map(|button| button.label().map(str::to_string))
                .collect()
        })
    }

    /// The rows of the menu that the button `id` opens.
    fn rows_of(&mut self, id: &'static str) -> Vec<String> {
        self.click(id);
        let nodes = self
            .bar
            .read_with(&self.cx, |bar, cx| bar.menu_view().map(|v| v.read(cx).nodes().to_vec()))
            .expect("the menu is open");
        self.press("escape");
        labels(&nodes)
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
        let location = Location::parse(path);
        self.act(move |e, cx| e.navigate(location, NavOptions::default(), cx));
    }

    fn select(&mut self, paths: &[&str]) {
        let paths: Vec<String> = paths.iter().map(ToString::to_string).collect();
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

#[gpui_kit::test]
fn a_folder_with_nothing_selected_offers_new_and_paste_but_not_cut_copy_rename_or_delete(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    assert_eq!(rig.fold(), Fold::Open, "everything fits");
    let f = rig.facts();
    assert!(f.folder.in_folder && !f.access.read_only && !f.access.bin && !f.shows.find && f.selected == 0);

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
        "Photos: pictures and videos side by side, each in its own shape (Ctrl+Shift+1)",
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
    let mut rig = open(cx, false, WIDE);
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
fn an_archive_only_takes_files_copies_out_and_can_be_extracted_whole_at_its_top(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work\\pack.zip");
    let f = rig.facts();
    assert!(f.access.read_only && f.access.adds_files && !f.access.closed && !f.access.bin);
    assert_eq!(
        f.whole_archive.as_deref(),
        Some(std::path::Path::new("C:\\Work\\pack.zip"))
    );
    assert!(rig.present("Files can only be added here"));
    assert!(rig.present("Extract all"));
    // The tools are for folders you may read and change: where they would be is the note.
    assert!(!rig.present("Tools"));
    assert!(!rig.enabled("New folder"));
    assert!(rig.enabled("Paste (Ctrl+V)"));
    rig.select(&["C:\\Work\\pack.zip\\inner.txt"]);
    // Copy works from an archive (extracted), and says so; cut, rename and delete don't.
    assert!(rig.enabled("Copy (Ctrl+C): extracted, to paste anywhere"));
    assert!(!rig.enabled("Cut (Ctrl+X)"));
    assert!(!rig.enabled("Rename (F2) · Ctrl+Shift+R renames many"));
    assert!(!rig.enabled("Delete (Del) · Shift+Del deletes permanently"));

    // A folder inside the archive can't be extracted whole.
    rig.go("C:\\Work\\pack.zip\\docs");
    assert!(rig.facts().whole_archive.is_none());
    assert!(rig.present("Files can only be added here") && !rig.present("Extract all"));

    rig.go(RAR);
    assert!(rig.facts().access.read_only && !rig.facts().access.adds_files);
    assert!(rig.present("Read-only archive") && !rig.enabled("Paste (Ctrl+V)"));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_servers_list_of_shares_is_its_servers_to_change(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.disk.folder("\\\\nas", vec![folder("\\\\nas", "photos")]);
    rig.disk
        .folder("\\\\nas\\photos", vec![folder("\\\\nas\\photos", "2024")]);
    rig.go("\\\\nas");
    let f = rig.facts();
    assert!(f.access.read_only && !f.access.closed && !f.access.bin);
    assert_eq!(f.keeper(), Some(Keeper::Server("nas")));
    assert!(rig.present("Shared by nas") && !rig.present("Tools"));
    assert!(!rig.enabled("New folder") && !rig.enabled("Paste (Ctrl+V)"));
    rig.select(&["\\\\nas\\photos"]);
    // A share is copied like any folder: nothing is extracted.
    assert!(rig.enabled("Copy (Ctrl+C)"));
    assert!(!rig.enabled("Cut (Ctrl+X)"));
    assert!(!rig.enabled("Rename (F2) · Ctrl+Shift+R renames many"));
    assert!(!rig.enabled("Delete (Del) · Shift+Del deletes permanently"));

    rig.go("\\\\nas\\photos");
    assert!(!rig.facts().access.read_only && rig.facts().keeper().is_none());
    assert!(!rig.present("Shared by nas") && rig.enabled("New folder"));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_phone_takes_files_and_folders_and_no_tool(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    let (phone, storage) = (r"shell:Devices\Pixel 8", r"shell:Devices\Pixel 8\Storage");
    rig.disk.folder(phone, vec![folder(phone, "Storage")]);
    rig.disk
        .folder(storage, vec![folder(storage, "DCIM"), file(storage, "a.txt", 1, 1)]);
    // Its storages are the phone's own.
    rig.go(phone);
    let f = rig.facts();
    assert!(f.access.read_only && f.keeper() == Some(Keeper::Device("Pixel 8")));
    assert!(rig.present("Storages of Pixel 8") && !rig.present("Tools"));
    assert!(!rig.enabled("New folder") && !rig.enabled("Paste (Ctrl+V)"));
    // What is in one is changed like any folder, by copying, and no tool reads it.
    rig.go(storage);
    let f = rig.facts();
    assert!(!f.access.read_only && f.keeper().is_none() && f.can_make());
    assert!(!f.can_map() && !f.can_size(false) && !f.folder.can_flat);
    assert!(rig.enabled("New folder") && rig.enabled("Paste (Ctrl+V)"));
    assert!(!rig.present("New: a folder, a text document, or a kind of file your apps make (a Word document, a zip…)"));
    let mut chosen = [file(storage, "a.txt", 1, 1)];
    chosen[0].attrs |= attr::ON_DEVICE;
    let tools = labels(&menus::tools_menu(&f, &chosen, Fold::Open, false));
    assert_eq!(tools, ["# Inspect", "Moved and deleted: where did a file go?"]);
}

#[gpui_kit::test]
fn extract_all_extracts_the_archive_beside_itself(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work\\pack.zip");
    rig.click("extract-all");
    for _ in 0..8 {
        rig.cx.run_until_parked();
    }
    assert_eq!(
        rig.disk.extractions().first().map(|(archive, _)| archive.clone()),
        Some(PathBuf::from("C:\\Work\\pack.zip"))
    );
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_recycle_bin_has_restore_delete_for_good_and_empty_instead_of_the_edits(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\notes.txt"]);
    let explorer = rig.cx.update(|_, cx| explorer::explorer(cx));
    explorer.update(&mut rig.cx, |e, cx| {
        e.delete_paths(
            vec!["C:\\Work\\notes.txt".into()],
            explorer::Deleting::ToRecycleBin,
            None,
            cx,
        )
        .detach();
    });
    rig.cx.run_until_parked();
    rig.go(glint_model::paths::RECYCLE_BIN);
    assert!(rig.facts().access.bin && rig.facts().access.read_only);
    assert!(!rig.present("New folder") && !rig.present("Cut (Ctrl+X)") && !rig.present("Tools"));
    assert!(rig.present("Restore") && rig.present("Empty the Recycle Bin"));
    // Nothing chosen: nothing to restore or delete.
    assert!(!rig.enabled("Restore"));
    assert!(!rig.enabled("Delete for good (Del)"));

    let in_bin = explorer.read_with(&rig.cx, |e, _| e.active_tab().map(|t| t.entries()[0].path.clone()));
    let in_bin = in_bin.expect("the deleted file is in the bin");
    rig.select(&[in_bin.to_str().unwrap()]);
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
    let mut rig = open(cx, false, WIDE);
    // This PC is not a folder: nothing is made or pasted there, no map, no folder sizes.
    assert!(!rig.facts().folder.in_folder);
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
        e.run_find("notes", &explorer::Wider::default(), cx).detach();
    });
    for _ in 0..8 {
        rig.cx.run_until_parked();
    }
    let f = rig.facts();
    assert!(f.shows.find, "a search is showing");
    for gone in ["New folder", "Paste (Ctrl+V)", "Disk usage", "Folder sizes"] {
        assert!(!rig.present(gone), "{gone} can't act on a search's results");
    }
    assert!(rig.present("List (Ctrl+Shift+6)"), "the views still apply");
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_edit_buttons_run_the_workspaces_actions(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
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
    let mut rig = open(cx, false, WIDE);
    // This archive can't be changed: New folder and Paste are there, greyed out, and pressing them does nothing.
    rig.go(RAR);
    assert!(!rig.enabled("New folder") && !rig.enabled("Paste (Ctrl+V)"));
    rig.click("new-folder");
    rig.click("paste");
    assert_eq!(rig.log(), Vec::<String>::new());
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_view_buttons_choose_the_tabs_view_and_the_pressed_one_follows_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    let view = |rig: &Rig| rig.facts().view;
    assert_eq!(view(&rig), Some(ViewMode::List));
    let pressed = |rig: &mut Rig, label: &str| rig.find(label).and_then(|(_, _, on)| on);
    assert_eq!(pressed(&mut rig, "List (Ctrl+Shift+6)"), Some(true));
    assert_eq!(pressed(&mut rig, "Grid, with thumbnails (Ctrl+Shift+2)"), Some(false));
    rig.click("view-grid");
    assert_eq!(view(&rig), Some(ViewMode::Grid));
    assert_eq!(pressed(&mut rig, "Grid, with thumbnails (Ctrl+Shift+2)"), Some(true));
    rig.click("view-columns");
    assert_eq!(view(&rig), Some(ViewMode::Columns));
    rig.click("view-list");
    assert_eq!(view(&rig), Some(ViewMode::List));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_disk_usage_map_unpresses_both_views_and_a_view_button_takes_it_off(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    let tab = rig.cx.update(|_, cx| explorer::explorer(cx).read(cx).active_tab_id());
    rig.cx.update(|_, cx| disk_usage::set(cx, tab, true));
    rig.settle();
    assert!(rig.facts().shows.mapped);
    let pressed = |rig: &mut Rig, label: &str| rig.find(label).and_then(|(_, _, on)| on);
    assert_eq!(pressed(&mut rig, "Disk usage"), Some(true));
    assert_eq!(
        pressed(&mut rig, "List (Ctrl+Shift+6)"),
        Some(false),
        "neither view is pressed"
    );
    rig.click("view-list");
    assert!(!rig.facts().shows.mapped, "back to the files");
    assert_eq!(pressed(&mut rig, "Disk usage"), Some(false));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_view_buttons_lead_from_time_machine_to_the_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    for (button, view) in [("view-list", Shown::List), ("view-grid", Shown::Grid)] {
        rig.cx.update(|_, cx| {
            let tab = explorer::explorer(cx).read(cx).active_tab_id();
            time_machine::set(cx, tab, true);
        });
        rig.settle();
        assert_eq!(rig.cx.update(|_, cx| shown_in(0, cx)), Some(Shown::TimeMachine));
        for label in ["List (Ctrl+Shift+6)", "Grid, with thumbnails (Ctrl+Shift+2)"] {
            assert_eq!(rig.find(label).and_then(|(_, _, on)| on), Some(false), "{label}");
        }
        assert!(!rig.present("Tile size"), "the grid isn't on screen");
        rig.click(button);
        assert_eq!(rig.cx.update(|_, cx| shown_in(0, cx)), Some(view));
    }
}

/// The bar, the preview pane and Quick Look all read the facts at each change. However big the other pane's folder is, it
/// is gone through once.
#[gpui_kit::test]
fn the_other_panes_folder_is_gone_through_once_for_a_files_namesake(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.act(Explorer::toggle_dual);
    rig.go("C:\\Other");
    rig.act(Explorer::switch_pane);
    let searches = || SEARCHES.with(Cell::get);
    let paired = |rig: &mut Rig| {
        let before = searches();
        let found = rig.cx.update(|_, cx| {
            let (explorer, settings) = (explorer::explorer(cx), state::settings(cx).clone());
            [(); 3].map(|()| Facts::read(explorer.read(cx), None, &settings).pair.is_some())
        });
        (found, searches() - before)
    };
    let start = searches();
    rig.select(&["C:\\Work\\notes.txt"]);
    assert_eq!(paired(&mut rig), ([true; 3], 0), "the bar has looked for it");
    assert_eq!(searches() - start, 1);
    rig.select(&["C:\\Work\\todo.txt"]);
    assert_eq!(paired(&mut rig), ([false; 3], 0), "there is none, which is known too");
    assert_eq!(searches() - start, 2);
    // Copied there, it has one: the folder is read again, and so is another listing.
    rig.click("copy-other");
    for _ in 0..8 {
        rig.cx.run_until_parked();
    }
    assert_eq!(paired(&mut rig).0, [true; 3]);
}

#[gpui_kit::test]
fn in_two_panes_items_go_to_the_other_pane_and_compare_panes_flips(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.act(Explorer::toggle_dual);
    rig.go("C:\\Other");
    rig.act(Explorer::switch_pane);
    let f = rig.facts();
    assert!(f.panes.dual && f.panes.other, "the other pane shows a folder");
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
    rig.act(Explorer::toggle_dual);
    assert_eq!(pressed(&mut rig), Some(false));
    assert!(!rig.present("Copy to the other pane"));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn folder_sizes_say_stop_while_they_run_and_ask_the_window_either_way(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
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
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    // The arrow is the grid's: the list has none.
    assert!(!rig.present("Tile size: Medium (Ctrl+wheel, Ctrl+= and Ctrl+-)"));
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
            "Huge",
            "Enormous",
            "Gigantic"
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
    assert_eq!(f.tile_size, TileSize::MediumPlus);
    assert_eq!(f.view, Some(ViewMode::Grid));
    // Photos have sizes too, and stay photos.
    rig.click("view-photos");
    rig.click("tile-sizes");
    rig.press("enter");
    rig.settle();
    let f = rig.facts();
    assert_eq!((f.tile_size, f.view), (TileSize::Large, Some(ViewMode::Photos)));
    testing::set_rtl(false);
}

/// In a pane this narrow a tile fills the row from Extra large on.
#[gpui_kit::test]
fn a_size_that_would_look_the_same_is_no_larger_tiles(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.click("view-grid");
    let explorer = rig.cx.update(|_, cx| explorer::explorer(cx));
    explorer.update(&mut rig.cx, |e, cx| {
        let room = glint_model::grid::GridRoom {
            width: 240.,
            height: None,
            rem: 16.,
            scale: 1.,
            names: true,
            photos: false,
        };
        e.set_grid_room(0, room);
        e.set_tile_size(TileSize::XLarge, None, cx);
    });
    rig.settle();
    rig.click("tile-sizes");
    let nodes = rig
        .bar
        .read_with(&rig.cx, |bar, cx| bar.menu_view().map(|v| v.read(cx).nodes().to_vec()))
        .expect("the menu is open");
    assert_eq!(labels(&nodes)[..3], ["Smaller tiles", "-", "Small"]);
    testing::set_rtl(false);
}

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
    let nodes = menus::new_menu(&kinds, Vec::new());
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
    assert_eq!(labels(&menus::new_menu(&[], Vec::new())), ["Folder", "Text document"]);
    // The quick folders come right after Folder.
    let quick = quick::folder_rows(&["Backup".to_string()], "C:\\x", 0);
    assert_eq!(
        labels(&menus::new_menu(&[], quick)),
        ["Folder", "Backup", "Edit quick folders…", "-", "Text document"]
    );
}

fn folder_facts() -> Facts {
    let mut f = Facts::none();
    f.tab = Some(TabId(1));
    f.location = Location::parse("C:\\Work");
    f.folder.in_folder = true;
    f.folder.can_flat = true;
    f.folder.has_folders = true;
    f.view = Some(ViewMode::List);
    f
}

#[test]
fn the_tools_menu_grows_as_the_bar_folds_and_is_greyed_for_what_cant_be_done() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let f = folder_facts();
    let at = |fold: Fold| labels(&menus::tools_menu(&f, &[], fold, false));
    let plain = at(Fold::Open);
    assert_eq!(
        plain,
        [
            "Open in Terminal",
            "# Inspect",
            "Recent changes in this folder",
            "Moved and deleted: where did a file go?",
            "# Clean up",
            "Clean up this folder…",
        ]
    );
    // The palette comes in first, then the map and folder sizes.
    assert_eq!(at(Fold::Toggles), plain);
    assert_eq!(&at(Fold::Panes)[..3], ["Command palette", "-", "Open in Terminal"]);
    assert_eq!(
        &at(Fold::Disk)[..6],
        [
            "Command palette",
            "-",
            "Disk usage",
            "Folder sizes",
            "-",
            "Open in Terminal"
        ]
    );

    let nodes = menus::tools_menu(&f, &[], Fold::Open, false);
    // What can't apply is not there; nothing is greyed with nothing selected.
    for gone in ["Compare two files", "File X-Ray", "Convert the selected pictures…"] {
        assert!(!plain.iter().any(|row| row == gone), "{gone}");
    }
    assert!(!nodes.iter().any(|node| matches!(node, Node::Item(e) if e.disabled)));
    assert!(!entry(&nodes, "Clean up this folder…").disabled);

    // A running measure says Stop; the map says how to get back.
    let mut mapped = f.clone();
    mapped.shows.mapped = true;
    let nodes = menus::tools_menu(&mapped, &[], Fold::Disk, true);
    assert_eq!(
        &labels(&nodes)[2..4],
        ["Back to the file list", "Stop calculating folder sizes"]
    );
}

#[test]
fn the_tools_menu_speaks_of_the_selection_and_offers_its_tools_on_one_file() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let f = folder_facts();
    let one = file("C:\\Work", "photo.jpg", 5, 0);
    let nodes = menus::tools_menu(&f, std::slice::from_ref(&one), Fold::Open, false);
    let x_ray = entry(&nodes, "File X-Ray");
    assert!(!x_ray.disabled);
    assert_eq!(
        x_ray.run,
        Run::Ask(MenuEvent::XRay {
            path: into_text(one.path.clone())
        })
    );
    assert_eq!(
        entry(&nodes, "Share the selection…").run,
        Run::Ask(MenuEvent::Share {
            paths: [into_text(one.path.clone())].into()
        })
    );
    // Two items: they are shared together (one path checks are for one thing).
    let two = [one.clone(), file("C:\\Work", "b.txt", 1, 0)];
    let nodes = menus::tools_menu(&f, &two, Fold::Open, false);
    assert_eq!(
        entry(&nodes, "Share the selection…").run,
        Run::Ask(MenuEvent::Share {
            paths: [into_text(one.path), into_text(two[1].path.clone())].into()
        })
    );
}

#[test]
fn clean_up_is_greyed_with_its_reason_and_left_out_of_places() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    // Each case: what the bar knows, and what Clean up says (None: no row at all).
    let cases: Vec<(Facts, Option<&str>)> = vec![
        (
            Facts {
                access: facts::Access {
                    read_only: true,
                    ..facts::Access::default()
                },
                ..folder_facts()
            },
            Some("Read-only"),
        ),
        (
            Facts {
                location: Location::parse("C:\\Work\\bundle.zip\\inner"),
                access: facts::Access {
                    read_only: true,
                    ..facts::Access::default()
                },
                ..folder_facts()
            },
            Some("Nothing changes inside an archive"),
        ),
        (
            Facts {
                access: facts::Access {
                    read_only: true,
                    closed: true,
                    ..facts::Access::default()
                },
                ..folder_facts()
            },
            Some("Windows keeps this folder closed"),
        ),
        (
            Facts {
                location: Location::from_path(format!("{windows}\\System32")),
                ..folder_facts()
            },
            Some("Clean up doesn't look in Windows' own folder or the Recycle Bin"),
        ),
        (
            Facts {
                location: Location::parse(glint_model::paths::RECYCLE_BIN),
                folder: facts::FolderFacts::default(),
                access: facts::Access {
                    read_only: true,
                    bin: true,
                    ..facts::Access::default()
                },
                ..folder_facts()
            },
            None,
        ),
        (
            Facts {
                location: Location::default(),
                folder: facts::FolderFacts::default(),
                ..folder_facts()
            },
            None,
        ),
    ];
    for (f, why) in cases {
        let nodes = menus::tools_menu(&f, &[], Fold::Open, false);
        match why {
            Some(why) => {
                let row = entry(&nodes, "Clean up this folder…");
                assert!(row.disabled, "{:?}: not greyed", f.location);
                assert_eq!(row.why_not.as_deref(), Some(why), "{:?}", f.location);
            }
            None => assert!(
                !labels(&nodes).iter().any(|row| row == "Clean up this folder…"),
                "{:?} has no folder to clean",
                f.location
            ),
        }
    }
}

/// The View menu's row for the flat view.
const FLAT: &str = "Flat view";

#[test]
fn the_view_menu_has_the_toggles_and_the_views_only_when_the_bar_is_that_narrow() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut f = folder_facts();
    f.show_hidden = true;
    f.panes.dual = true;
    let narrow = menus::view_menu(&f, Fold::Toggles);
    assert_eq!(
        labels(&narrow),
        ["Show hidden items", FLAT, "Preview pane", "Dual pane", "Compare panes"]
    );
    // The flat view is on offer in a folder (with its key), off while it can't be shown (This PC), and checked while
    // on.
    assert_eq!(entry(&narrow, FLAT).hint.as_deref(), Some("Ctrl+B"));
    assert!(!entry(&narrow, FLAT).disabled && entry(&narrow, FLAT).check == Some(false));
    let mut shown = f.clone();
    shown.shows.flat = true;
    assert_eq!(entry(&menus::view_menu(&shown, Fold::Toggles), FLAT).check, Some(true));
    assert!(
        !labels(&menus::view_menu(&Facts::none(), Fold::Toggles))
            .iter()
            .any(|row| row == FLAT)
    );
    assert_eq!(entry(&narrow, "Show hidden items").check, Some(true));
    assert_eq!(entry(&narrow, "Show hidden items").hint.as_deref(), Some("Ctrl+H"));
    assert_eq!(entry(&narrow, "Preview pane").hint.as_deref(), Some("Alt+P"));
    assert_eq!(entry(&narrow, "Dual pane").check, Some(true));
    assert_eq!(entry(&narrow, "Compare panes").check, Some(false));
    let narrower = menus::view_menu(&f, Fold::Views);
    assert_eq!(
        labels(&narrower),
        [
            "List",
            "Grid, with thumbnails",
            "Photos",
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
    assert!(
        !labels(&menus::view_menu(&pc, Fold::Views))
            .iter()
            .any(|row| row == "List")
    );
    f.view = None;
    assert_eq!(entry(&menus::view_menu(&f, Fold::Views), "List").check, Some(false));
}

#[test]
fn the_edits_menu_has_what_the_folded_buttons_had_with_their_conditions() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut f = folder_facts();
    // Nothing selected: only what needs no selection, and nothing greyed.
    let nothing = menus::edits_menu(&f, Fold::Edits, false);
    assert_eq!(labels(&nothing), ["Paste"]);
    assert!(!entry(&nothing, "Paste").disabled);
    let copied = menus::edits_menu(&f, Fold::Edits, true);
    assert_eq!(labels(&copied), ["Paste", "Go to copied path"]);
    assert_eq!(
        entry(&copied, "Go to copied path").hint.as_deref(),
        Some("Ctrl+Shift+L")
    );
    // While the pictures everybody knows are in the bar, they are not in the menu too.
    assert_eq!(labels(&menus::edits_menu(&f, Fold::More, false)), [""; 0]);
    assert_eq!(labels(&menus::edits_menu(&f, Fold::More, true)), ["Go to copied path"]);
    f.selected = 1;
    assert_eq!(labels(&menus::edits_menu(&f, Fold::Pictures, false)), [""; 0]);
    let nodes = menus::edits_menu(&f, Fold::Edits, false);
    assert_eq!(labels(&nodes), ["Cut", "Copy", "Paste", "-", "Rename", "Delete"]);
    assert!(!nodes.iter().any(|node| matches!(node, Node::Item(e) if e.disabled)));
    assert_eq!(entry(&nodes, "Cut").hint.as_deref(), Some("Ctrl+X"));
    assert_eq!(entry(&nodes, "Rename").hint.as_deref(), Some("F2"));
    assert_eq!(entry(&nodes, "Delete").hint.as_deref(), Some("Del"));
    assert!(entry(&nodes, "Delete").danger);

    f.selected = 3;
    f.panes.dual = true;
    f.panes.other = true;
    f.pair = Some(Pair {
        left: "C:\\a\\x.txt".into(),
        left_name: "x.txt".into(),
        right: "C:\\b\\x.txt".into(),
        right_name: "x.txt".into(),
    });
    assert_eq!(
        labels(&menus::edits_menu(&f, Fold::More, true)),
        [
            "Go to copied path",
            "Copy to the other pane",
            "Move to the other pane",
            "Compare “x.txt” and “x.txt”"
        ]
    );
    let nodes = menus::edits_menu(&f, Fold::Edits, false);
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
    f.access.read_only = true;
    let nodes = menus::edits_menu(&f, Fold::Edits, false);
    assert!(entry(&nodes, "Cut").disabled && entry(&nodes, "Paste").disabled);
    assert!(entry(&nodes, "Delete").disabled && entry(&nodes, "Rename 3 items").disabled);
    assert!(!entry(&nodes, "Copy").disabled);
}

/// Rename counts the selection in the forms the interface's language has for a count, such as Arabic's for two, and
/// in the user's digit grouping.
#[test]
fn rename_counts_the_selection_in_the_languages_own_forms() {
    use glint_model::format::plural;
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    let mut f = folder_facts();
    f.selected = 2;
    let (menu, tip, two) = speaking(Language::Ar, || {
        (
            labels(&menus::edits_menu(&f, Fold::Edits, false)),
            groups::rename_tip(2),
            plural(2, "item"),
        )
    });
    assert!(menu.iter().any(|label| label.contains(&two)), "{menu:?}");
    assert!(tip.contains(&two), "{tip}");
    assert_eq!(groups::rename_tip(1204), "Rename 1,204 items (F2)");
}

#[gpui_kit::test]
fn opening_a_menu_and_choosing_a_row_runs_it_and_escape_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.click("new-menu");
    assert!(rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    rig.press("escape");
    assert!(!rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    // Open again and take the first row, Folder: the New folder action.
    // The press that closed a menu belongs to the button that opened it, for a moment.
    rig.cx.executor().advance_clock(SAME_PRESS + Duration::from_millis(50));
    rig.click("new-menu");
    assert!(rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    rig.press("enter");
    assert!(!rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    assert_eq!(rig.log(), ["NewFolder"]);
    testing::set_rtl(false);
}

/// A menu on its button would take the second press of a double click: on "…" that press chose Delete.
#[gpui_kit::test]
fn a_menu_opens_above_its_button_and_the_second_press_of_a_double_click_only_closes_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, 300.);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\notes.txt"]);
    assert_eq!(rig.fold(), Fold::Edits);
    for id in ["new-menu", "edits", "tools", "view-menu"] {
        let button = testing::bounds_of(&mut rig.cx, id);
        testing::press_at(&mut rig.cx, button.center(), 1);
        rig.settle();
        let menu = rig
            .cx
            .update(|window, _| window.find_all_by_role(Role::Menu)[0].bounds());
        assert!(menu.bottom() <= button.top(), "{id}: {menu:?} is on {button:?}");
        testing::press_at(&mut rig.cx, button.center(), 2);
        assert!(!rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()), "{id}");
        assert!(rig.log().is_empty() && rig.events().is_empty(), "{id}: {:?}", rig.log());
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_tools_row_hands_its_dialog_to_the_window_as_a_menu_event(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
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
    rig.clear();
    assert!(!rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_bar_folds_as_it_narrows_and_unfolds_as_it_widens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\notes.txt"]);
    assert_eq!(rig.fold(), Fold::Open);
    let wide_new = rig.wide("new-folder");

    let mut folds = Vec::new();
    for width in (200..=3200u16).rev().step_by(100) {
        rig.width(f32::from(width));
        folds.push(rig.fold());
    }
    assert!(folds.is_sorted(), "narrower never unfolds: {folds:?}");
    assert_eq!((folds[0], folds[folds.len() - 1]), (Fold::Open, Fold::Edits));

    // Back to wide: every word is back.
    rig.width(WIDE);
    assert_eq!(rig.fold(), Fold::Open);
    assert_eq!(rig.wide("new-folder"), wide_new);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn what_each_fold_hides(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    // With something selected, so Cut, Copy, Rename and Delete are there to fold.
    rig.select(&["C:\\Work\\notes.txt"]);
    let toggles = ["hidden", "flat", "compare-panes"];
    let panes = ["preview", "dual", "palette"];
    let disk = ["disk-usage", "folder-sizes"];
    let views = ["view-list", "view-grid", "view-photos", "view-columns"];
    let edits = ["cut", "copy", "paste", "rename", "delete"];
    let (new, tools) = (rig.wide("new-folder"), rig.wide("tools"));
    for (fold, width) in rig.widths_of_the_folds() {
        rig.width(width);
        assert_eq!(rig.fold(), fold);
        let mut there = |ids: &[&'static str], until: Fold| {
            let drawn = shown(&mut rig, ids);
            let wanted = if fold < until { ids } else { &[] };
            assert_eq!(drawn, wanted, "at {fold:?}");
        };
        there(&toggles, Fold::Toggles);
        there(&panes, Fold::Panes);
        there(&disk, Fold::Disk);
        there(&views, Fold::Views);
        there(&edits, Fold::Edits);
        // What went is in a menu: the switches and the views in View, the rest in Tools, the edits in "…".
        assert_eq!(shown(&mut rig, &["view-menu"]).is_empty(), fold < Fold::Toggles);
        assert_eq!(shown(&mut rig, &["edits"]).is_empty(), fold < Fold::Edits);
        // The words go last, a menu's after a plain button's.
        assert_eq!(
            rig.wide("new-folder") == new,
            fold < Fold::Words,
            "New folder at {fold:?}"
        );
        assert_eq!(rig.wide("tools") == tools, fold < Fold::Pictures, "Tools at {fold:?}");
        assert!(rig.present("New folder") && rig.present("Tools"), "the names stay");
    }
    // What was folded is still reachable: the Tools menu at the last fold has it.
    assert_eq!(
        &rig.rows_of("tools")[..5],
        ["Command palette", "-", "Disk usage", "Folder sizes", "-"]
    );
    assert_eq!(
        &rig.rows_of("view-menu")[..5],
        ["List", "Grid, with thumbnails", "Photos", "Columns", "-"]
    );
    assert!(rig.present("View: list or grid, hidden items, preview pane, dual pane, compare panes"));
    assert!(rig.present("Cut, copy, paste, rename, delete"));
    testing::set_rtl(false);
}

/// A row of pictures is a riddle: every button says what it does in a word, but for the ones every file manager draws
/// alike, the "…" and the arrow tucked against New folder. At the narrowest New folder is a picture too, and a menu's
/// button a picture and an arrow (not counted here); what else has no room for its word is in a menu that has it.
#[gpui_kit::test]
fn only_the_pictures_everybody_knows_stand_without_a_word(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.act(Explorer::toggle_dual);
    rig.go("C:\\Other");
    rig.act(Explorer::switch_pane);
    rig.act(|e, cx| e.add_to_basket(vec!["C:\\Work\\todo.txt".into()], cx));
    let known = [
        "New: a folder, a text document, or a kind of file your apps make (a Word document, a zip…)",
        "Cut (Ctrl+X)",
        "Copy (Ctrl+C)",
        "Paste (Ctrl+V)",
        "Rename (F2) · Ctrl+Shift+R renames many",
        "Delete (Del) · Shift+Del deletes permanently",
        "List (Ctrl+Shift+6)",
        "Grid, with thumbnails (Ctrl+Shift+2)",
        "Photos: pictures and videos side by side, each in its own shape (Ctrl+Shift+1)",
        "More",
        "Cut, copy, paste, rename, delete",
    ];
    for selected in [&["C:\\Work\\notes.txt"][..], &[]] {
        rig.select(selected);
        let widths = rig.widths_of_the_folds();
        for &(fold, width) in &widths {
            rig.width(width);
            let pictures: Vec<String> = rig
                .pictures()
                .into_iter()
                .filter(|name| !known.contains(&name.as_str()) && !name.starts_with("Columns"))
                .collect();
            let wordless: &[&str] = if fold < Fold::Words { &[] } else { &["New folder"] };
            assert_eq!(pictures, wordless, "at {fold:?} with {selected:?}");
            // Alone between New folder and Tools, Paste's picture says little: it has its word there.
            let paste = rig.pictures().contains(&"Paste (Ctrl+V)".to_string());
            if fold < Fold::Words {
                assert_eq!(paste, !selected.is_empty(), "Paste at {fold:?}");
            }
        }
        // What a picture would say little of has its words in the menu of the "…", as soon as they have no room.
        let Some(&(_, width)) = widths.iter().find(|(fold, _)| *fold == Fold::More) else {
            assert!(selected.is_empty(), "nothing to send to the other pane");
            continue;
        };
        rig.width(width);
        assert_eq!(
            rig.rows_of("edits"),
            [
                "Copy to the other pane",
                "Move to the other pane",
                "Compare “notes.txt” and “notes.txt”"
            ]
        );
    }
    testing::set_rtl(false);
}

/// A frame at a fold that doesn't fit would be seen: the buttons would jump as a file is selected.
#[gpui_kit::test]
fn other_buttons_are_drawn_at_the_fold_that_fits_them_from_the_first_frame(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    let explorer = rig.cx.update(|_, cx| explorer::explorer(cx));
    let mut changed = 0;
    for width in (300..=2000u16).step_by(100) {
        rig.width(f32::from(width));
        let before = rig.fold();
        explorer.update(&mut rig.cx, |e, cx| {
            e.set_selection(vec!["C:\\Work\\notes.txt"], None, None, cx);
        });
        rig.cx.update(TestWindowExt::render_frame);
        let first = rig.fold();
        rig.settle();
        assert_eq!(first, rig.fold(), "at {width}");
        changed += usize::from(first != before);
        rig.select(&[]);
        assert_eq!(rig.fold(), before, "and back, at {width}");
    }
    assert!(changed > 0, "the selection's buttons never asked for another fold");
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn what_is_shown_fits_inside_the_bar_at_every_fold_but_the_last(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        let mut rig = open(cx, rtl, WIDE);
        rig.go("C:\\Work");
        // Each at the least width it is used at.
        for (fold, width) in rig.widths_of_the_folds() {
            if fold == Fold::Edits {
                continue;
            }
            rig.width(width);
            let island = testing::bounds_of(&mut rig.cx, "command-bar");
            assert!(
                island.left() >= px(0.) && island.right() <= px(width),
                "{fold:?}: {island:?}"
            );
            // The last button at the end edge: the compare panes switch, or the View menu once that folds into it.
            let last = if fold == Fold::Open {
                "compare-panes"
            } else {
                "view-menu"
            };
            let last = testing::bounds_of(&mut rig.cx, last);
            assert!(
                last.left() >= island.left() && last.right() <= island.right(),
                "{fold:?}: {last:?}"
            );
        }
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn text_size_and_the_button_set_are_measured_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    let before = rig.fold();
    // Dual pane adds buttons: the bar needs more, so it never folds less than before.
    rig.act(Explorer::toggle_dual);
    assert!(rig.fold() >= before);
    rig.width(WIDE);
    assert_eq!(rig.fold(), Fold::Open);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn every_control_has_a_name_and_no_two_share_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.act(Explorer::toggle_dual);
    rig.go("C:\\Other");
    rig.select(&["C:\\Other\\other.txt"]);
    let names = rig.buttons();
    assert!(names.len() >= 20, "{names:?}");
    let mut seen = std::collections::HashSet::new();
    for name in &names {
        assert_ne!(name, "");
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

/// A name with braces in it (Windows allows them) is filled in as it is, and never filled in again by the next name.
#[test]
fn a_name_with_braces_is_filled_in_as_it_is() {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let compare = |a: &str, b: &str| {
        keyed_with(
            "Compare “{a}” and “{b}” ({0})",
            &[&actions::CompareFiles],
            &[("a", a), ("b", b)],
        )
    };
    assert_eq!(compare("x{b}.txt", "y.txt"), "Compare “x{b}.txt” and “y.txt” (Ctrl+M)");
    assert_eq!(
        compare("x{0}.txt", "{a}.txt"),
        "Compare “x{0}.txt” and “{a}.txt” (Ctrl+M)"
    );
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
    let first: &dyn Action = &actions::NewFolder;
    // Every action the bar names a key for is bound.
    for action in [
        first,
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
        &actions::PhotosView,
        &actions::GridLarger,
        &actions::GridSmaller,
        &actions::GridReset,
        &actions::CompareFiles,
    ] {
        assert!(keys_of(action).is_some(), "{} has no key", action.name());
    }
}

#[gpui_kit::test]
fn in_arabic_the_bar_mirrors_and_the_tooltips_are_the_catalogs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, true, WIDE);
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
    assert!(rig.fold() > Fold::Open);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn an_arabic_name_is_in_the_compare_tooltip_and_the_menu_opens_toward_the_start(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, true, WIDE);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\تقرير.txt", "C:\\Work\\notes.txt"]);
    let pair = rig.facts().pair.expect("two files");
    assert_eq!(pair.left_name, "notes.txt");
    assert_eq!(pair.right_name, "تقرير.txt");
    let label = "Compare “notes.txt” and “تقرير.txt” (Ctrl+M)";
    assert!(rig.present(label), "{:?}", rig.buttons());
    // The Tools menu opens over its button (the island is at the foot of the window), at the button's start edge: the
    // right in Arabic.
    rig.click("tools");
    let button = testing::bounds_of(&mut rig.cx, "tools");
    let at = rig
        .bar
        .read_with(&rig.cx, |bar, _| bar.menu.as_ref().map(|(_, open)| open.at()));
    assert_eq!(at, Some(point(button.right(), button.top() - px(6.))));
    rig.press("escape");
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_arabic_bar_in_the_recycle_bin_and_an_archive_names_things_in_arabic_or_english(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, true, WIDE);
    rig.go("C:\\Work\\pack.zip");
    // The catalog has "Restore"; the archive note has no Arabic yet and stays English.
    assert!(rig.present("Files can only be added here") && rig.present("Extract all"));
    rig.go(glint_model::paths::RECYCLE_BIN);
    assert!(rig.present("Restore"), "{:?}", rig.buttons());
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn the_buttons_are_reached_with_tab_and_pressed_with_enter(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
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
        IconName::FolderInput,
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

#[gpui_kit::test]
fn the_basket_pill_is_in_the_island_only_while_the_basket_holds_something(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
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
    rig.act(Explorer::empty_basket);
    assert!(!rig.present("Basket 2 · 129 B"), "the pill goes with the last item");
}

/// The prune a right-click on the basket starts can take longer than a press lasts: the menu it opens is still
/// the one that press asked for, and a press that closed it must not open it again.
#[gpui_kit::test]
fn a_slow_basket_prune_does_not_reopen_the_menu_the_press_closed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.act(|e, cx| e.add_to_basket(vec!["C:\\Work\\notes.txt".into()], cx));
    let press = rig.cx.update(|_, cx| cx.background_executor().now());
    // The prune ends two seconds after the press, well past the moment a press counts as the same one.
    rig.cx.executor().advance_clock(SAME_PRESS + Duration::from_millis(50));
    rig.bar.update_in(&mut rig.cx, |bar, window, cx| {
        let items = bar.explorer.read(cx).basket().to_vec();
        let nodes = menus::basket_menu(&items, &bar.facts);
        bar.dismissed = Some(("basket", press));
        bar.open_menu_at("basket", nodes, "Basket".into(), press, window, cx);
    });
    assert!(
        !rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()),
        "the press that closed it opened it again"
    );
    // A press after it is a new one, and opens the menu.
    rig.bar.update_in(&mut rig.cx, |bar, window, cx| {
        let items = bar.explorer.read(cx).basket().to_vec();
        let nodes = menus::basket_menu(&items, &bar.facts);
        bar.dismissed = Some(("basket", press));
        let later = press + SAME_PRESS + Duration::from_millis(50);
        bar.open_menu_at("basket", nodes, "Basket".into(), later, window, cx);
    });
    assert!(rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
}

#[test]
fn the_baskets_menu_offers_the_four_jobs_lists_what_is_in_it_and_can_be_emptied() {
    let _guard = testing::lock();
    let here = Facts {
        folder: facts::FolderFacts {
            in_folder: true,
            ..facts::FolderFacts::default()
        },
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
    assert_eq!(menus::basket_menu(&[], &here), Vec::<Node>::new());
}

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
        let mut rig = open(cx, rtl, WIDE);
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
                CommandBarEvent::FolderSizes { .. } => None,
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
    rig.click("basket");
    assert!(!rig.drawer_open(), "a second press closes it again");
}

/// Issue #115: a toolbar that Settings hides has nothing to press, but for the basket while something is in it.
#[gpui_kit::test]
fn a_hidden_toolbar_leaves_only_the_basket_that_holds_something(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    let usual = rig.buttons();
    let hide = |rig: &mut Rig, hides: bool| {
        rig.cx.update(|_, cx| state::update(cx, |s| s.hides.toolbar = hides));
        rig.cx.run_until_parked();
        rig.settle();
    };
    let island = |rig: &Rig| rig.bar.read_with(&rig.cx, |bar, _| bar.widths(16.).1);
    hide(&mut rig, true);
    assert_eq!(rig.buttons(), Vec::<String>::new());
    assert_eq!(island(&rig), 0., "the words have the whole dock");
    rig.act(|e, cx| e.add_to_basket(vec!["C:\\Work\\notes.txt".into()], cx));
    assert_eq!(rig.buttons(), ["Basket 1 · 120 B"]);
    assert!(island(&rig) > 0., "the words keep off it");
    rig.click("basket");
    assert!(rig.drawer_open());
    rig.press("escape");
    rig.act(Explorer::empty_basket);
    assert_eq!(rig.buttons(), Vec::<String>::new());
    hide(&mut rig, false);
    assert_eq!(rig.buttons(), usual);
}

#[gpui_kit::test]
fn the_command_opens_and_closes_the_drawer_and_an_empty_basket_has_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.bar.update_in(&mut rig.cx, CommandBar::toggle_basket);
    rig.settle();
    assert!(!rig.drawer_open(), "nothing in the basket, nothing to open");
    rig.act(|e, cx| e.add_to_basket(vec!["C:\\Work\\notes.txt".into()], cx));
    rig.bar.update_in(&mut rig.cx, CommandBar::toggle_basket);
    rig.settle();
    assert!(rig.drawer_open());
    rig.bar.update_in(&mut rig.cx, CommandBar::toggle_basket);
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
    assert_eq!(rig.held(), Vec::<String>::new());
    assert!(!rig.drawer_open(), "an empty basket has no drawer");
    assert!(!rig.present("In the basket (1)"));
}

// Bug: "Hierher verschieben" and "Hierher kopieren" pushed the last button out of the drawer.
#[gpui_kit::test]
fn the_baskets_buttons_stay_in_its_drawer_in_german(cx: &mut TestAppContext) {
    use glint_model::i18n::{Language, speaking};
    let _guard = testing::lock();
    speaking(Language::De, || {
        let mut rig = Rig::with_open_drawer(cx, false);
        let [drawer, copy, zip] =
            ["basket-drawer", "basket-copy", "basket-zip"].map(|id| testing::bounds_of(&mut rig.cx, id));
        assert!(copy.right() < drawer.right(), "{copy:?} {drawer:?}");
        assert!(zip.right() < drawer.right(), "{zip:?} {drawer:?}");
        assert!(zip.bottom() < drawer.bottom(), "{zip:?} {drawer:?}");
    });
}

#[gpui_kit::test]
fn a_screen_reader_hears_the_basket_item_that_the_arrows_are_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::with_open_drawer(cx, false);
    assert_eq!(
        testing::heard(&mut rig.cx),
        "notes.txt, 120 B, ListBoxOption, selected, 1 of 2"
    );
    rig.press("down");
    assert_eq!(
        testing::heard(&mut rig.cx),
        format!("{ARABIC}, 5 B, ListBoxOption, selected, 2 of 2")
    );
}

/// Bug: two files of one name could only be told apart by their folders, which the drawer cuts, and nothing led there.
#[gpui_kit::test]
fn enter_and_a_double_click_show_an_item_in_its_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::with_open_drawer(cx, false);
    let shown = |rig: &mut Rig| {
        rig.settle();
        assert!(!rig.drawer_open(), "it would be over the item");
        rig.cx.update(|_, cx| {
            let tab = explorer::explorer(cx).read(cx).active_tab().expect("a tab");
            (tab.location.text().into_owned(), tab.selected_paths())
        })
    };
    let away = |rig: &mut Rig| {
        rig.go("C:\\Other");
        rig.click("basket");
        assert!(rig.drawer_open());
    };
    let arabic = PathBuf::from(format!("C:\\Work\\{ARABIC}"));

    rig.press("down");
    rig.press("enter");
    assert_eq!(shown(&mut rig), ("C:\\Work".into(), vec![arabic]));
    assert_eq!(rig.held().len(), 2, "the basket keeps it");

    away(&mut rig);
    let row = rig
        .cx
        .update(|window, _| window.find(("basket-item", 0_usize)).bounds().center());
    assert!(testing::drags_out(&mut rig.cx, row));
    testing::press_at(&mut rig.cx, row, 1);
    assert!(rig.drawer_open(), "one click only goes to the row");
    testing::press_at(&mut rig.cx, row, 2);
    assert_eq!(
        shown(&mut rig),
        ("C:\\Work".into(), vec![PathBuf::from("C:\\Work\\notes.txt")])
    );

    // On a button Enter presses it, and goes nowhere.
    away(&mut rig);
    rig.press("tab");
    rig.press("enter");
    let here = rig.cx.update(|_, cx| {
        explorer::explorer(cx)
            .read(cx)
            .active_tab()
            .map(|tab| tab.location.clone())
    });
    assert_eq!(here, Some(Location::parse("C:\\Other")));
}

/// Bug: the drawer is narrow, and nothing had the whole of a name that it cuts.
#[gpui_kit::test]
fn a_name_that_the_drawer_cuts_is_whole_at_the_pointer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let long = format!("{} (2).docx", "offer for the new office ".repeat(4).trim_end());
    let mut rig = open(cx, false, WIDE);
    rig.disk.folder("C:\\Offers", vec![file("C:\\Offers", &long, 1, 0)]);
    rig.act(|e, cx| e.add_to_basket(vec!["C:\\Work\\notes.txt".into(), format!("C:\\Offers\\{long}")], cx));
    rig.click("basket");
    for (row, cut) in [(0_usize, false), (1, true)] {
        let row = rig.cx.update(|window, _| window.find(("basket-item", row)).bounds());
        let name = point(row.origin.x + px(70.), row.center().y - px(8.));
        assert_eq!(testing::has_a_tip(&mut rig.cx, name), cut);
    }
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
    assert_eq!(rig.held(), Vec::<String>::new());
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
    // A zip takes them too, and an archive that can't be written doesn't.
    rig.go("C:\\Work\\pack.zip");
    assert!(rig.enabled("Move here") && rig.enabled("Copy here"));
    rig.go(RAR);
    assert!(!rig.enabled("Move here") && !rig.enabled("Copy here"));
    rig.clear();
    rig.click_id("basket-move");
    assert_eq!(rig.jobs(), Vec::<MenuEvent>::new());
}

/// Bug: where the newer file's name comes first, what was added in it showed as taken out.
#[gpui_kit::test]
fn the_older_of_two_files_is_on_the_left_when_they_are_compared(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::with_open_drawer(cx, false);
    let (new, old) = ("C:\\Letters\\letter new.txt", "C:\\Letters\\letter old.txt");
    let letters = [("letter new.txt", 2000), ("letter old.txt", 1000)];
    let letters = letters.map(|(name, modified)| file("C:\\Letters", name, 7, modified));
    rig.disk.folder("C:\\Letters", letters.to_vec());
    rig.go("C:\\Letters");
    rig.select(&[new, old]);
    let pair = rig.facts().pair.map(|pair| (pair.left, pair.right));
    assert_eq!(pair, Some((old.to_owned(), new.to_owned())));
    // And from the basket.
    rig.act(|e, cx| {
        e.add_to_basket(vec![new.into(), old.into()], cx);
        e.remove_from_basket("C:\\Work\\notes.txt", cx);
        e.remove_from_basket(&format!("C:\\Work\\{ARABIC}"), cx);
    });
    rig.clear();
    rig.click_id("basket-compare");
    let compare = |left: &str, right: &str| MenuEvent::Compare {
        left: left.into(),
        right: right.into(),
    };
    assert_eq!(rig.jobs(), [compare(old, new)]);
    // Bug: it went by the dates they had when they were added.
    let letters = [("letter new.txt", 2000), ("letter old.txt", 3000)];
    let letters = letters.map(|(name, modified)| file("C:\\Letters", name, 7, modified));
    rig.disk.folder("C:\\Letters", letters.to_vec());
    rig.click("basket");
    rig.settle();
    rig.click("basket");
    rig.settle();
    rig.click_id("basket-compare");
    assert_eq!(rig.jobs(), [compare(old, new), compare(new, old)]);
}

/// Bug: a labeled folder was an ordinary one in the basket, though it has its color everywhere else.
#[gpui_kit::test]
fn a_folder_with_a_label_has_its_color_in_the_basket(cx: &mut TestAppContext) {
    use crate::components::file_grid::labeled_in;
    use crate::components::row_facts::fake::{MarksBackend, Media};
    use glint_model::marks::Marks;
    let _guard = testing::lock();
    let red = Marks {
        label: Some("Red".into()),
        ..Marks::default()
    };
    let backend = MarksBackend::with(&[("C:\\Work\\src", red)]);
    cx.update(|cx| {
        testing::init(cx);
        explorer::tags::init_with(cx, backend.clone());
        crate::components::row_facts::init_with(cx, Media::with(vec![]));
    });
    let mut rig = open_app(cx, false, WIDE, Sources::empty());
    rig.act(|e, cx| e.add_to_basket(vec!["C:\\Work\\src".into()], cx));
    rig.click("basket");
    let is_red = |cx: &mut VisualTestContext| testing::has_id(cx, labeled_in(theme::label_tone(0x00ef_4444)));
    testing::settle(&mut rig.cx, "a red folder", is_red);
    rig.cx
        .update(|_, cx| backend.change("c:\\work\\src", Marks::default(), cx));
    testing::settle(&mut rig.cx, "an ordinary folder", |cx| !is_red(cx));
}

#[gpui_kit::test]
fn dragging_a_row_takes_the_whole_basket_out_as_a_group(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = Rig::with_open_drawer(cx, false);
    let drawer = rig.drawer();
    let started = || crate::components::file_list::pointer::STARTED.with(RefCell::take);
    started();
    drawer.update_in(&mut rig.cx, BasketDrawer::drag_out);
    let dragged: Vec<Vec<PathBuf>> = started().into_iter().map(|(paths, _)| paths).collect();
    let held: Vec<PathBuf> = rig.held().iter().map(PathBuf::from).collect();
    assert_eq!(dragged, [held]);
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
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    assert!(rig.facts().folder.has_folders);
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
    assert!(!rig.facts().folder.has_folders);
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
    let mut rig = open(cx, false, WIDE);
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
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.act(|e, cx| {
        e.run_find("notes", &explorer::Wider::default(), cx).detach();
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
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\todo.txt"]);
    let ids = ["copy-other", "move-other", "compare"];
    assert!(shown(&mut rig, &ids).is_empty(), "one pane, one file");
    rig.act(Explorer::toggle_dual);
    rig.go("C:\\Other");
    rig.act(Explorer::switch_pane);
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
    for fold in Fold::ALL {
        assert!(!greyed(&menus::tools_menu(&f, &[], fold, false)), "tools at {fold:?}");
        assert!(!greyed(&menus::view_menu(&f, fold)), "view at {fold:?}");
        assert!(!greyed(&menus::edits_menu(&f, fold, true)), "… at {fold:?}");
    }
    assert!(!greyed(&menus::new_menu(&[], Vec::new())));
    // The tile sizes at either end offer only the step that exists.
    let smallest = labels(&menus::sizes_menu(TileSize::Small, TileSize::Small, TileSize::Medium));
    assert!(smallest.contains(&"Larger tiles".to_string()) && !smallest.contains(&"Smaller tiles".to_string()));
    let tools = menus::tools_menu(&f, &[], Fold::Open, false);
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
        !labels(&menus::view_menu(&f, Fold::Views)).contains(&"Tile size>".to_string()),
        "a list has none"
    );
    f.view = Some(ViewMode::Grid);
    for fold in [Fold::Sizes, Fold::Views] {
        assert!(labels(&menus::view_menu(&f, fold)).contains(&"Tile size>".to_string()));
    }
    assert!(
        !labels(&menus::view_menu(&f, Fold::Disk)).contains(&"Tile size>".to_string()),
        "the arrow is still in the bar"
    );
}

/// The buttons must not go from under the pointer that pressed one of them.
#[gpui_kit::test]
fn the_views_stay_where_there_is_room_for_them_whichever_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    let views = ["view-list", "view-grid", "view-photos", "view-columns"];
    let widths = rig.widths_of_the_folds();
    let (_, least) = *widths.iter().find(|(fold, _)| *fold == Fold::Disk).expect("it folds");
    rig.width(least);
    for id in ["view-grid", "view-columns", "view-list", "view-photos"] {
        rig.click(id);
        assert_eq!(shown(&mut rig, &views), views, "after {id}");
    }
    assert_eq!(shown(&mut rig, &["tile-sizes"]), [""; 0]);
    assert_eq!(rig.rows_of("view-menu")[0], "Tile size>");
    rig.width(WIDE);
    assert_eq!(shown(&mut rig, &["tile-sizes"]), ["tile-sizes"]);
    assert!(rig.widths_of_the_folds().iter().any(|(fold, _)| *fold == Fold::Sizes));
    testing::set_rtl(false);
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
    assert_eq!(ease.snaps_for(at(1700)), Some(Duration::from_millis(150)));
    assert_eq!(ease.snaps_for(at(1850)), None);
    // Content not painted yet: what was shown is held.
    let held = ease.step(None, 900., false, at(2500));
    assert_eq!(held, Some(350.));
}

#[gpui_kit::test]
fn the_island_is_held_at_its_width_once_a_resize_is_over_with_no_frame_from_elsewhere(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.cx.update(|_, cx| cx.set_reduce_motion(false));
    let draw = |rig: &mut Rig| {
        rig.cx.update(TestWindowExt::render_frame);
        rig.cx.run_until_parked();
    };
    let state = |rig: &Rig| {
        rig.bar
            .read_with(&rig.cx, |bar, _| (bar.was_pinned, bar.settling.is_some()))
    };
    // The dock's width changes (it is in the future, so that a slow test has not left it behind): the island is left to
    // its content, and the bar waits for the resize to be over.
    rig.bar.update(&mut rig.cx, |bar, cx| {
        bar.ease.dock_moved = Some(Instant::now() + Duration::from_secs(3600));
        cx.notify();
    });
    draw(&mut rig);
    assert_eq!(state(&rig), (false, true));
    // It is over. No pointer moves and nothing else draws: the bar asks for the frame that holds the island again.
    let asked = Rc::new(Cell::new(0));
    let _watch = rig.cx.update(|_, cx| {
        let asked = asked.clone();
        cx.observe(&rig.bar, move |_, _| asked.set(asked.get() + 1))
    });
    rig.bar.update(&mut rig.cx, |bar, _| {
        bar.ease.dock_moved = Instant::now().checked_sub(RESIZING);
    });
    rig.cx.executor().advance_clock(RESIZING);
    rig.cx.run_until_parked();
    assert_eq!(asked.get(), 1);
    draw(&mut rig);
    assert_eq!(state(&rig), (true, false));
    rig.cx.update(|_, cx| cx.set_reduce_motion(true));
}

#[gpui_kit::test]
fn the_dock_draws_with_motion_on_while_buttons_come_and_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.cx.update(|_, cx| cx.set_reduce_motion(false));
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\notes.txt"]);
    for _ in 0..6 {
        rig.cx.update(TestWindowExt::render_frame);
        rig.cx.run_until_parked();
    }
    assert!(rig.present("Cut (Ctrl+X)"));
    rig.select(&[]);
    for _ in 0..6 {
        rig.cx.update(TestWindowExt::render_frame);
    }
    assert!(!rig.present("Cut (Ctrl+X)"));
    rig.cx.update(|_, cx| cx.set_reduce_motion(true));
    testing::set_rtl(false);
}

/// Settings the bar with `change`.
fn restyle(rig: &mut Rig, change: impl FnOnce(&mut Bar)) {
    rig.cx.update(|_, cx| state::update(cx, |s| change(&mut s.style.bar)));
    rig.settle();
}

fn style(rig: &mut Rig) -> Bar {
    rig.cx.update(|_, cx| state::settings(cx).style.bar)
}

#[gpui_kit::test]
fn a_part_left_out_of_the_bar_is_in_its_menus(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    let whole = rig.buttons();
    assert!(
        !whole.contains(&"View".to_string()),
        "nothing is folded into it: {whole:?}"
    );
    restyle(&mut rig, |bar| {
        for part in [
            BarPart::Paste,
            BarPart::Views,
            BarPart::Disk,
            BarPart::Palette,
            BarPart::Switches,
        ] {
            bar.hides = bar.hides.with(part, true);
        }
    });
    let left = rig.buttons();
    assert!(left.len() < whole.len(), "{left:?}");
    for gone in [
        "command-bar-paste",
        "command-bar-list",
        "command-bar-palette",
        "command-bar-hidden",
    ] {
        let there = rig.cx.update(|window, _| window.try_find(gone).is_some());
        assert!(!there, "{gone}");
    }
    // The views and the switches, and what the tools have.
    let (view, tools) = rig.bar.read_with(&rig.cx, |bar, _| {
        (
            labels(&menus::view_menu(&bar.facts, bar.view_fold(bar.fold()))),
            labels(&menus::tools_menu(&bar.facts, &[], bar.tools_fold(bar.fold()), false)),
        )
    });
    assert!(view.contains(&"List".to_string()), "{view:?}");
    assert!(view.contains(&"Show hidden items".to_string()), "{view:?}");
    assert!(tools.contains(&"Command palette".to_string()), "{tools:?}");
    assert!(tools.contains(&"Disk usage".to_string()), "{tools:?}");
    // All of them out: the island is still there, with the View menu.
    restyle(&mut rig, |bar| {
        for part in BarPart::ALL {
            bar.hides = bar.hides.with(*part, true);
        }
    });
    let left = rig.buttons();
    assert_eq!(left.len(), 1, "{left:?}");
    // It is as wide as that one, and the words of the status bar keep out of its way.
    settle_bar(&mut rig.cx, &rig.bar);
    let ((_, taken), drawn) = (
        rig.bar.read_with(&rig.cx, |bar, _| bar.widths(16.)),
        rig.cx
            .update(|window, _| window.find("command-bar").bounds().size.width),
    );
    assert!(drawn < px(140.) && taken >= f32::from(drawn), "{drawn:?} of {taken}");
}

#[gpui_kit::test]
fn a_right_click_on_the_bar_moves_it_and_takes_buttons_off_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    let nodes = menus::place_menu(style(&mut rig), false);
    assert_eq!(
        labels(&nodes),
        ["Position>", "Look>", "Buttons>", "-", "Icons only", "-", "Customize…"]
    );
    let at = rig.cx.update(|window, _| window.find("command-bar").bounds());
    let at = point(at.left() + px(3.), at.center().y);
    rig.cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::default());
    rig.cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::default());
    rig.settle();
    assert!(rig.bar.read_with(&rig.cx, |bar, _| bar.menu_open()));
    rig.press("escape");
    for (pick, says) in [
        (Pick::BarEdge(BarEdge::Top), "edge"),
        (Pick::BarAlign(BarAlign::End), "align"),
        (Pick::BarPart(BarPart::Tools), "part"),
        (Pick::BarShape(BarShape::Strip), "shape"),
        (Pick::BarFill(BarFill::Accent), "fill"),
        (Pick::BarIcons, "words"),
    ] {
        let before = style(&mut rig);
        rig.cx.update(|window, cx| CommandBar::pick_place(&pick, window, cx));
        assert_ne!(style(&mut rig), before, "{says}");
    }
    let now = style(&mut rig);
    assert_eq!((now.edge, now.align), (BarEdge::Top, BarAlign::End));
    assert_eq!(
        (now.shape, now.fill, now.words),
        (BarShape::Strip, BarFill::Accent, BarWords::Icons)
    );
    assert!(now.hides.has(BarPart::Tools));
}

/// Issue #180: the menu puts the bar beside the address and to an edge again.
#[gpui_kit::test]
fn the_bars_menu_puts_it_beside_the_address_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    let places = |rig: &mut Rig| {
        let (bar, beside) = rig.cx.update(|_, cx| {
            let settings = state::settings(cx);
            (settings.style.bar, settings.title_bar.one_row)
        });
        let nodes = menus::place_menu(bar, beside);
        let Some(Node::Menu { items, .. }) = nodes.first() else {
            panic!("the places are first");
        };
        let checked = items.iter().filter_map(|node| match node {
            Node::Item(entry) if entry.check == Some(true) => Some(entry.label.to_string()),
            _ => None,
        });
        checked.collect::<Vec<_>>()
    };
    assert_eq!(places(&mut rig), ["Bottom", "Middle"]);
    let pick = |rig: &mut Rig, pick: &Pick| rig.cx.update(|window, cx| CommandBar::pick_place(pick, window, cx));
    pick(&mut rig, &Pick::BarBeside);
    assert_eq!(places(&mut rig), ["Beside the address", "Middle"]);
    pick(&mut rig, &Pick::BarEdge(BarEdge::Top));
    assert_eq!(places(&mut rig), ["Top", "Middle"]);
}

/// Beside the address it is as symbols and low, whatever the style.
#[gpui_kit::test]
fn beside_the_address_the_bar_is_low_and_has_no_words(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    rig.select(&["C:\\Work\\notes.txt"]);
    let words = |rig: &mut Rig| rig.cx.update(|window, _| window.find("tools").bounds().size.width);
    let worded = words(&mut rig);
    rig.cx.update(|_, cx| beside::set(Some(px(1000.)), cx));
    rig.bar.update(&mut rig.cx, |_, cx| cx.notify());
    settle_bar(&mut rig.cx, &rig.bar);
    assert!(words(&mut rig) < worded - px(10.));
    assert_eq!(rig.bar.read_with(&rig.cx, |bar, _| bar.fold()), Fold::Open);
    let high = rig
        .cx
        .update(|window, _| window.find("command-bar").bounds().size.height);
    assert_eq!(high, px(32.));
    assert!(rig.cx.update(|window, _| window.try_find("command-bar-grip").is_none()));
}

#[gpui_kit::test]
fn the_grip_carries_the_bar_to_another_place_and_lets_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, false, WIDE);
    rig.go("C:\\Work");
    let grip = rig.cx.update(|window, cx| {
        window.render_frame(cx);
        window.find("command-bar-grip").bounds().center()
    });
    rig.cx
        .simulate_mouse_down(grip, MouseButton::Left, Modifiers::default());
    rig.settle();
    // Held where it is, the bar stays.
    rig.cx.simulate_mouse_move(
        grip + point(px(4.), px(1.)),
        Some(MouseButton::Left),
        Modifiers::default(),
    );
    assert_eq!(style(&mut rig), Bar::default());
    rig.cx
        .simulate_mouse_move(point(px(40.), px(90.)), Some(MouseButton::Left), Modifiers::default());
    let carried = style(&mut rig);
    assert_eq!((carried.edge, carried.align), (BarEdge::Top, BarAlign::Start));
    rig.settle();
    rig.cx
        .simulate_mouse_up(point(px(40.), px(90.)), MouseButton::Left, Modifiers::default());
    rig.settle();
    rig.cx
        .simulate_mouse_move(point(px(WIDE), px(690.)), None, Modifiers::default());
    assert_eq!(style(&mut rig), carried, "let go");
}
