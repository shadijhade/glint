//! Headless tests of the columns view: what the two side columns list and name, what a click and the keys do to
//! the explorer, hidden items, a stale listing, a folder that cannot be read, a folder whose name isn't valid Unicode,
//! and the Arabic layout. They run on a fake disk behind the explorer's `Source`, with Arabic folder and file names.

use super::*;
use crate::components::shortened::drawn_instead;
use crate::explorer::fake::{FakeDisk, file, folder, hidden, path_with_unit};
use crate::explorer::{ClipboardMode, Explorer, FileOp};
use crate::platform::dragdrop::{Answer, DropAnswers, DropEffect, DropEvent, Offer};
use crate::testing;
use glint_model::paths::{THIS_PC, into_text};
use glint_model::store::StartFolder;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{Entity, TestAppContext, VisualTestContext};

const ME: &str = "C:\\Users\\me";
const PROJECTS: &str = "C:\\Users\\me\\Projects";
const REPORTS: &str = "C:\\Users\\me\\Projects\\التقارير";
const SRC: &str = "C:\\Users\\me\\Projects\\src";
const PICTURES: &str = r"C:\Users\me\الصور";
const ARCHIVE: &str = r"C:\Users\me\Projects\التقارير\أرشيف";
const NOTES: &str = "C:\\Users\\me\\Projects\\notes.txt";

#[test]
fn the_folder_above_is_none_at_this_pc_and_at_a_root() {
    let above = |path: &str| parent_of(&Location::parse(path));
    assert_eq!(above(THIS_PC), None);
    assert_eq!(above("C:\\"), None);
    assert_eq!(above("C:\\Users"), Some(Location::parse("C:\\")));
    assert_eq!(above(PROJECTS), Some(Location::parse(ME)));
    assert_eq!(above(REPORTS), Some(Location::parse(PROJECTS)));
}

/// A stand-in for the pane's file list.
struct Middle;

impl Render for Middle {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().id("middle").test_support().size_full()
    }
}

struct Rig {
    visual: VisualTestContext,
    view: Entity<ColumnsView>,
    explorer: Entity<Explorer>,
    disk: FakeDisk,
}

fn settle(visual: &mut VisualTestContext) {
    for _ in 0..30 {
        visual.run_until_parked();
    }
}

/// The explorer on a fake disk, opened on `PROJECTS`; the columns view in pane 0 with a stand-in list between.
fn setup(cx: &mut TestAppContext, rtl: bool) -> Rig {
    cx.update(testing::init);
    cx.update(|cx| state::update(cx, |settings| settings.start_folder = StartFolder::ThisPc));
    testing::set_rtl(rtl);
    let disk = FakeDisk::new();
    disk.folder("C:\\", vec![folder("C:\\", "Users")]);
    disk.folder(
        ME,
        vec![
            folder(ME, "Projects"),
            folder(ME, "Downloads"),
            folder(ME, "الصور"),
            file(ME, "ملاحظات.txt", 2_048, 1),
        ],
    );
    disk.folder(
        PROJECTS,
        vec![
            folder(PROJECTS, "التقارير"),
            folder(PROJECTS, "src"),
            file(PROJECTS, "notes.txt", 1_536, 1),
            hidden(PROJECTS, ".secret"),
        ],
    );
    disk.folder(
        REPORTS,
        vec![
            file(REPORTS, "تقرير الربع الأول.pdf", 100, 1),
            file(REPORTS, "ملخص.txt", 10, 1),
            folder(REPORTS, "أرشيف"),
        ],
    );
    disk.folder(SRC, vec![]);
    disk.folder(PICTURES, vec![]);
    disk.folder(ARCHIVE, vec![]);
    cx.update(|cx| crate::explorer::init_with(cx, disk.source()));
    let explorer = cx.update(|cx| explorer(cx));
    let source = disk.source();
    let (mut visual, view) = testing::open_window(cx, |window, cx| {
        let columns = cx.new(|cx| ColumnsView::with_source(0, source.clone(), window, cx));
        let middle = cx.new(|_| Middle);
        columns.update(cx, |columns, cx| columns.set_center(middle.into(), cx));
        columns
    });
    visual.update(|_, cx| explorer.update(cx, |e, cx| e.init_explorer(Vec::new(), cx).detach()));
    settle(&mut visual);
    // The pane shows its columns: in any other view they read nothing.
    visual.update(|_, cx| explorer.update(cx, |e, cx| e.set_view(ViewMode::Columns, None, cx)));
    settle(&mut visual);
    let mut rig = Rig {
        visual,
        view,
        explorer,
        disk,
    };
    rig.navigate(PROJECTS);
    rig
}

impl Rig {
    fn navigate(&mut self, target: &str) {
        self.visual.update(|_, cx| {
            self.explorer.update(cx, |e, cx| {
                e.navigate(Location::parse(target), NavOptions::default(), cx);
            });
        });
        settle(&mut self.visual);
    }

    fn focus_item(&mut self, path: &str) {
        self.visual.update(|_, cx| {
            self.explorer
                .update(cx, |e, cx| e.select_only(Some(Path::new(path)), cx));
        });
        settle(&mut self.visual);
    }

    fn path(&mut self) -> String {
        self.explorer.read_with(&self.visual, |e, _| {
            e.pane_tab(0)
                .map(|t| t.location.text().into_owned())
                .unwrap_or_default()
        })
    }

    fn names(&self, which: Which) -> Vec<String> {
        self.view.read_with(&self.visual, |v, _| {
            let side = v.side(which);
            (0..side.count())
                .filter_map(|i| side.entry(i).map(|e| e.name.clone()))
                .collect()
        })
    }

    fn index_of(&self, which: Which, name: &str) -> usize {
        self.names(which)
            .iter()
            .position(|n| n == name)
            .unwrap_or_else(|| panic!("{name} is not in the {which:?} column: {:?}", self.names(which)))
    }

    fn frame(&mut self) {
        self.visual.update(TestWindowExt::render_frame);
    }

    fn role(&mut self, label: &str) -> Option<Role> {
        testing::role_of(&mut self.visual, label)
    }

    fn click_row(&mut self, which: Which, name: &str) {
        let index = self.index_of(which, name);
        let id = match which {
            Which::Parent => ("columns-parent-row", index),
            Which::Next => ("columns-next-row", index),
        };
        self.frame();
        self.visual.update(|window, cx| window.click(id, cx));
        settle(&mut self.visual);
    }

    fn focus_column(&mut self, which: Which) {
        self.frame();
        let focus = self.view.read_with(&self.visual, |v, _| v.side(which).focus.clone());
        self.visual.update(|window, cx| focus.focus(window, cx));
        self.frame();
    }

    fn press(&mut self, key: &str) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        });
        settle(&mut self.visual);
    }

    fn cursor(&self, which: Which) -> usize {
        self.view.read_with(&self.visual, |v, _| v.side(which).cursor)
    }
}

#[gpui_kit::test]
fn the_folder_above_lists_its_items_and_marks_the_open_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    // Folders first, as the folder lists, hidden items left out.
    let names = rig.names(Which::Parent);
    assert_eq!(names.len(), 4, "{names:?}");
    assert!(names.contains(&"الصور".to_string()));
    assert_eq!(rig.role("The folder above: me"), Some(Role::Group));
    assert_eq!(rig.role("Items in the folder above"), Some(Role::ListBox));
    assert_eq!(rig.role("الصور, in the folder above"), Some(Role::ListBoxOption));
    assert_eq!(rig.role("Projects, in the folder above"), Some(Role::ListBoxOption));
    // The open folder is the selected option, and the keyboard starts on it.
    let projects = rig.index_of(Which::Parent, "Projects");
    rig.frame();
    let selected: Vec<bool> = rig.visual.update(|window, _| {
        ["Projects", "Downloads", "الصور"]
            .iter()
            .map(|name| {
                window
                    .try_find_by_label(&format!("{name}, in the folder above"))
                    .and_then(|e| e.selected())
                    .unwrap_or(false)
            })
            .collect()
    });
    assert_eq!(selected, [true, false, false]);
    assert_eq!(rig.cursor(Which::Parent), projects);
}

/// Issue #114: the three columns begin at the same height, with their heads and without them.
#[gpui_kit::test]
fn without_the_column_heads_the_columns_at_the_sides_have_no_titles(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.focus_item(REPORTS);
    let titles = ["columns-parent-header", "columns-next-header"];
    assert_eq!(titles.map(|id| testing::has_id(&mut rig.visual, id)), [true, true]);
    rig.visual
        .update(|_, cx| state::update(cx, |s| s.hides.column_heads = true));
    settle(&mut rig.visual);
    assert_eq!(titles.map(|id| testing::has_id(&mut rig.visual, id)), [false, false]);
    assert_eq!(
        rig.role("The folder above: me"),
        Some(Role::Group),
        "it still says which it is"
    );
}

#[gpui_kit::test]
fn there_is_no_folder_above_at_a_root_or_this_pc(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.navigate("C:\\");
    assert_eq!(
        rig.view.read_with(&rig.visual, |v, _| v.parent_location().cloned()),
        None
    );
    assert_eq!(
        rig.role("Items in the folder above"),
        None,
        "the column is not drawn at all"
    );
    rig.navigate(THIS_PC);
    assert_eq!(rig.role("Items in the folder above"), None);
}

#[gpui_kit::test]
fn the_last_column_says_what_to_do_until_something_is_focused(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    assert_eq!(rig.role("What's in the focused folder"), Some(Role::Group));
    assert_eq!(rig.role("← and → move between the columns."), Some(Role::Status));
    assert_eq!(rig.view.read_with(&rig.visual, |v, _| v.next_location().cloned()), None);
}

#[gpui_kit::test]
fn a_focused_folder_lists_its_items_with_a_count_and_arabic_names(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.focus_item(REPORTS);
    assert_eq!(
        rig.view.read_with(&rig.visual, |v, _| v.next_location().cloned()),
        Some(Location::parse(REPORTS))
    );
    assert_eq!(rig.names(Which::Next).len(), 3);
    assert_eq!(
        rig.role("تقرير الربع الأول.pdf, in the focused folder"),
        Some(Role::ListBoxOption)
    );
    assert_eq!(rig.role("أرشيف, in the focused folder"), Some(Role::ListBoxOption));
    assert_eq!(rig.role("Items in the focused folder"), Some(Role::ListBox));
    // The title carries the count.
    assert_eq!(rig.role("التقارير (3)"), Some(Role::Heading));
}

#[gpui_kit::test]
fn long_names_that_are_alike_keep_what_tells_them_apart(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let names = [
        "Quarterly report Acme 2026-03 final.pdf",
        "Quarterly report Acme 2026-04 final.pdf",
    ];
    rig.disk.folder(SRC, names.map(|name| file(SRC, name, 1, 1)).into());
    rig.focus_item(SRC);
    let made = drawn_instead(&mut rig.visual, row_id(Which::Next, 1)).expect("it is alike");
    assert!(made.starts_with("Quar") && made.ends_with("…04 final.pdf"), "{made}");
}

#[gpui_kit::test]
fn an_empty_folder_says_so_and_so_does_one_that_cannot_be_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.focus_item(SRC);
    assert_eq!(rig.role("It's empty"), Some(Role::Status));
    rig.disk.deny(REPORTS);
    rig.focus_item(REPORTS);
    assert!(
        rig.names(Which::Next).is_empty(),
        "a failed listing leaves the column empty"
    );
    assert_eq!(
        rig.role("It's empty"),
        None,
        "a folder that cannot be read is not empty"
    );
    assert_eq!(rig.role("Can't open this folder"), Some(Role::Alert));
}

/// Bug: the folder above looked empty when it couldn't be read, and both columns did for as long as they were read.
#[gpui_kit::test]
fn a_column_says_that_its_folder_is_being_read_and_why_it_cant_be(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let gate = rig.disk.hold(REPORTS);
    rig.focus_item(REPORTS);
    assert_eq!(rig.role("Loading…"), Some(Role::Status));
    drop(gate);
    settle(&mut rig.visual);
    assert_eq!(rig.role("Loading…"), None);
    assert_eq!(rig.names(Which::Next).len(), 3);

    rig.navigate("C:\\");
    rig.disk.deny(ME);
    rig.navigate(PROJECTS);
    assert_eq!(rig.names(Which::Parent), Vec::<String>::new());
    assert_eq!(rig.role("Can't open this folder"), Some(Role::Alert));
    // The keyboard can be in it all the same, and go on up from there.
    rig.focus_column(Which::Parent);
    rig.press("left");
    assert_eq!(rig.path(), ME);
}

#[gpui_kit::test]
fn a_folder_with_only_hidden_items_isnt_called_empty(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.disk.folder(SRC, vec![hidden(SRC, ".git")]);
    rig.focus_item(SRC);
    assert_eq!(rig.role("It's empty"), None);
    assert_eq!(rig.role("This folder only has hidden items."), Some(Role::Status));
}

#[gpui_kit::test]
fn in_a_side_column_only_a_name_that_is_cut_has_a_tooltip(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let long = "Quarterly report for the northern region 2026-03 final and checked.pdf";
    rig.disk
        .folder(SRC, vec![file(SRC, "a.txt", 1, 1), file(SRC, long, 1, 1)]);
    rig.focus_item(SRC);
    for (name, is_cut) in [("a.txt", false), (long, true)] {
        let row = row_id(Which::Next, rig.index_of(Which::Next, name));
        rig.frame();
        let at = rig.visual.update(|window, _| window.find(row).bounds().center());
        assert_eq!(testing::has_a_tip(&mut rig.visual, at), is_cut, "{name}");
    }
}

/// Bug: the name was cut off, and nothing showed the rest.
#[gpui_kit::test]
fn a_long_name_goes_on_below_in_the_column_about_the_file(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let long = "Quarterly report for the northern region 2026-03 final and checked.pdf";
    rig.disk
        .folder(SRC, vec![file(SRC, long, 1, 1), file(SRC, "a.txt", 1, 1)]);
    rig.navigate(SRC);
    let mut name_at = |name: &str| {
        rig.focus_item(&format!("{SRC}\\{name}"));
        testing::bounds_of(&mut rig.visual, "columns-file-name")
    };
    let (short, long) = (name_at("a.txt"), name_at(long));
    assert!(long.size.height > short.size.height * 1.5, "{long:?}, {short:?}");
    let column = testing::bounds_of(&mut rig.visual, "columns-next");
    assert!(long.right() <= column.right(), "{long:?} in {column:?}");
}

#[gpui_kit::test]
fn a_focused_file_shows_its_name_and_size_not_a_listing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.focus_item(NOTES);
    assert_eq!(rig.view.read_with(&rig.visual, |v, _| v.next_location().cloned()), None);
    assert_eq!(rig.role("notes.txt, details"), Some(Role::Group));
    assert_eq!(rig.role("Items in the focused folder"), None);
}

#[gpui_kit::test]
fn a_click_on_a_folder_in_the_folder_above_opens_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.click_row(Which::Parent, "الصور");
    assert_eq!(rig.path(), "C:\\Users\\me\\الصور");
}

#[gpui_kit::test]
fn a_click_on_a_file_in_the_folder_above_opens_that_folder_with_it_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.click_row(Which::Parent, "ملاحظات.txt");
    assert_eq!(rig.path(), ME);
    let selected = rig.explorer.read_with(&rig.visual, |e, _| {
        e.pane_tab(0)
            .map(|t| t.selection.contains(Path::new("C:\\Users\\me\\ملاحظات.txt")))
    });
    assert_eq!(selected, Some(true));
}

#[gpui_kit::test]
fn a_click_in_the_last_column_opens_a_folder_or_selects_a_file_in_the_focused_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.focus_item(REPORTS);
    rig.click_row(Which::Next, "ملخص.txt");
    assert_eq!(rig.path(), REPORTS, "the focused folder opens, the file selected");
    let selected = rig.explorer.read_with(&rig.visual, |e, _| {
        e.pane_tab(0).map(|t| {
            t.selection
                .contains(Path::new("C:\\Users\\me\\Projects\\التقارير\\ملخص.txt"))
        })
    });
    assert_eq!(selected, Some(true));
}

#[gpui_kit::test]
fn hidden_items_show_only_when_the_setting_says_so_without_listing_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    // From "me", focusing Projects lists it in the last column.
    rig.navigate(ME);
    rig.focus_item(PROJECTS);
    assert!(!rig.names(Which::Next).contains(&".secret".to_string()));
    let listed = rig.disk.listed().len();
    rig.visual
        .update(|_, cx| state::update(cx, |settings| settings.show_hidden = true));
    settle(&mut rig.visual);
    assert!(
        rig.names(Which::Next).contains(&".secret".to_string()),
        "{:?}",
        rig.names(Which::Next)
    );
    assert_eq!(rig.disk.listed().len(), listed, "filtered again, not listed again");
    rig.visual
        .update(|_, cx| state::update(cx, |settings| settings.show_hidden = false));
    settle(&mut rig.visual);
    assert!(!rig.names(Which::Next).contains(&".secret".to_string()));
}

#[gpui_kit::test]
fn the_folders_are_where_each_folder_has_them_without_listing_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.focus_item(REPORTS);
    let (above, inside) = (rig.names(Which::Parent), rig.names(Which::Next));
    assert_eq!(above, ["Downloads", "Projects", "الصور", "ملاحظات.txt"]);
    assert_eq!(inside, ["أرشيف", "تقرير الربع الأول.pdf", "ملخص.txt"]);
    let listed = rig.disk.listed().len();
    // Settings' choice is for every folder without one of its own.
    rig.visual
        .update(|_, cx| state::update(cx, |settings| settings.folders_at = FoldersAt::Last));
    settle(&mut rig.visual);
    assert_eq!(
        rig.names(Which::Parent),
        ["ملاحظات.txt", "Downloads", "Projects", "الصور"]
    );
    assert_eq!(rig.names(Which::Next), ["تقرير الربع الأول.pdf", "ملخص.txt", "أرشيف"]);
    assert_eq!(rig.disk.listed().len(), listed, "put in order again, not listed again");
    // The keyboard is still on the open folder in the one above, and at the start of the other.
    assert_eq!(rig.cursor(Which::Parent), rig.index_of(Which::Parent, "Projects"));
    assert_eq!(rig.cursor(Which::Next), 0);
    // The folder above has its own from here on.
    rig.navigate(ME);
    rig.visual.update(|_, cx| {
        let explorer = rig.explorer.clone();
        explorer.update(cx, |e, cx| e.set_folders_at(FoldersAt::Among, cx));
    });
    rig.navigate(PROJECTS);
    rig.focus_item(REPORTS);
    assert_eq!(
        rig.names(Which::Parent),
        ["Downloads", "Projects", "الصور", "ملاحظات.txt"]
    );
    assert_eq!(rig.names(Which::Next), ["تقرير الربع الأول.pdf", "ملخص.txt", "أرشيف"]);
}

/// The order can change while a folder is read, and while what was read is put in order.
#[gpui_kit::test]
fn a_listing_shows_in_the_order_that_was_chosen_meanwhile(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let gate = rig.disk.hold(REPORTS);
    rig.focus_item(REPORTS);
    rig.visual
        .update(|_, cx| state::update(cx, |settings| settings.folders_at = FoldersAt::Last));
    gate.send_blocking(()).ok();
    settle(&mut rig.visual);
    assert_eq!(rig.names(Which::Next), ["تقرير الربع الأول.pdf", "ملخص.txt", "أرشيف"]);
}

#[gpui_kit::test]
fn a_listing_that_arrives_late_for_another_folder_is_dropped(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let gate = rig.disk.hold(REPORTS);
    rig.focus_item(REPORTS);
    assert!(rig.names(Which::Next).is_empty(), "still being read");
    // The focus moves on to the other folder before the first listing is in.
    rig.focus_item(SRC);
    gate.send_blocking(()).ok();
    settle(&mut rig.visual);
    assert_eq!(
        rig.view.read_with(&rig.visual, |v, _| v.next_location().cloned()),
        Some(Location::parse(SRC))
    );
    assert!(
        rig.names(Which::Next).is_empty(),
        "the late listing of the report folder is not shown"
    );
}

/// A folder beside the focused one waits as well while the window is minimized or in the tray.
#[gpui_kit::test]
fn the_folder_above_is_read_once_the_window_shows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let seen = |rig: &mut Rig, seen: bool| {
        rig.visual
            .update(|_, cx| explorer(cx).update(cx, |explorer, cx| explorer.set_seen(seen, cx)));
        settle(&mut rig.visual);
    };
    let before = rig.disk.listed().len();
    seen(&mut rig, false);
    rig.disk.folder(ME, vec![folder(ME, "Projects")]);
    changed(&mut rig, ME);
    changed(&mut rig, ME);
    assert_eq!(rig.disk.listed().len(), before);
    seen(&mut rig, true);
    assert_eq!(rig.names(Which::Parent), ["Projects"]);
    assert_eq!(rig.disk.listed().len(), before + 1, "{:?}", rig.disk.listed());
}

/// Core says that `folder` changed on disk, and what follows of that is done.
fn changed(rig: &mut Rig, folder: &str) {
    rig.visual
        .update(|_, cx| core_bridge::emit(cx, CoreEvent::DirChanged(folder.to_lowercase())));
    settle(&mut rig.visual);
}

/// Bug: a side column showed its folder as it was when it was first listed, whatever happened in it since.
#[gpui_kit::test]
fn the_side_columns_follow_their_folders_on_disk(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    assert_eq!(rig.disk.watched(), [PathBuf::from(PROJECTS), PathBuf::from(ME)]);
    // Something goes and something comes in the folder above: its cursor stays on the open folder.
    rig.disk.folder(
        ME,
        vec![folder(ME, "Archive"), folder(ME, "Pictures"), folder(ME, "Projects")],
    );
    let gate = rig.disk.hold(ME);
    changed(&mut rig, ME);
    assert_eq!(rig.names(Which::Parent).len(), 4, "the rows stay while it is read");
    drop(gate);
    settle(&mut rig.visual);
    assert_eq!(rig.names(Which::Parent), ["Archive", "Pictures", "Projects"]);
    assert_eq!(rig.cursor(Which::Parent), 2);
    // More that comes right after is shown a moment later, with one reading for all of it.
    let before = rig.disk.listed().len();
    rig.disk.folder(ME, vec![folder(ME, "Projects")]);
    changed(&mut rig, ME);
    changed(&mut rig, ME);
    assert_eq!(rig.disk.listed().len(), before);
    rig.visual.executor().advance_clock(REREAD_PAUSE);
    settle(&mut rig.visual);
    assert_eq!(rig.names(Which::Parent), ["Projects"]);
    assert_eq!(rig.disk.listed().len(), before + 1, "{:?}", rig.disk.listed());

    // A file is made in the focused folder: that folder has another date in the list it is in.
    rig.focus_item(SRC);
    assert_eq!(rig.names(Which::Next), Vec::<String>::new());
    rig.disk.folder(SRC, vec![file(SRC, "main.rs", 1, 1)]);
    let src = FileEntry {
        modified: 7,
        ..folder(PROJECTS, "src")
    };
    rig.disk.folder(PROJECTS, vec![src]);
    changed(&mut rig, PROJECTS);
    assert_eq!(rig.names(Which::Next), ["main.rs"]);

    // The list has no column for the folder above.
    let explorer = rig.explorer.clone();
    rig.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.set_view(ViewMode::List, None, cx)));
    assert_eq!(rig.disk.watched(), [PathBuf::from(PROJECTS)]);
}

/// Windows tells nothing of a USB stick.
#[gpui_kit::test]
fn what_glint_does_to_an_item_shows_in_a_side_column_at_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    assert!(rig.names(Which::Parent).contains(&"Downloads".to_string()));
    let purge = FileOp::Purge {
        paths: vec![Path::new(ME).join("Downloads")],
    };
    let explorer = rig.explorer.clone();
    rig.visual
        .update(|_, cx| explorer.update(cx, |_, cx| Explorer::file_op(purge, cx).detach()));
    settle(&mut rig.visual);
    assert!(!rig.names(Which::Parent).contains(&"Downloads".to_string()));
}

#[gpui_kit::test]
fn a_click_on_a_row_that_became_another_item_opens_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let at = rig.index_of(Which::Parent, "الصور");
    rig.frame();
    let row = rig
        .visual
        .update(|window, _| window.find(row_id(Which::Parent, at)).bounds().center());
    rig.visual
        .update(|window, cx| window.pointer_down(row, MouseButton::Left, cx));
    // The folder goes while the button is down, and the file after it takes its row.
    let file = file(ME, "ملاحظات.txt", 2_048, 1);
    rig.disk
        .folder(ME, vec![folder(ME, "Downloads"), folder(ME, "Projects"), file]);
    changed(&mut rig, ME);
    assert_eq!(rig.index_of(Which::Parent, "ملاحظات.txt"), at);
    rig.frame();
    rig.visual
        .update(|window, cx| window.pointer_up(row, MouseButton::Left, cx));
    settle(&mut rig.visual);
    assert_eq!(rig.path(), PROJECTS);
    rig.click_row(Which::Parent, "ملاحظات.txt");
    assert_eq!(rig.path(), ME);
}

#[gpui_kit::test]
fn the_keys_move_the_cursor_and_enter_opens_the_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.focus_item(REPORTS);
    rig.focus_column(Which::Next);
    assert_eq!(rig.cursor(Which::Next), 0);
    rig.press("down");
    assert_eq!(rig.cursor(Which::Next), 1);
    let second = rig.names(Which::Next)[1].clone();
    let heard = testing::heard(&mut rig.visual);
    assert!(
        heard.starts_with(&format!("{second}, in the focused folder, ListBoxOption")),
        "{heard}"
    );
    rig.press("end");
    assert_eq!(rig.cursor(Which::Next), 2);
    rig.press("down");
    assert_eq!(rig.cursor(Which::Next), 2, "stops at the last row");
    rig.press("home");
    assert_eq!(rig.cursor(Which::Next), 0);
    // The first row is a folder (folders first): Enter opens it.
    let first = rig.names(Which::Next)[0].clone();
    rig.press("enter");
    assert_eq!(rig.path(), format!("{REPORTS}\\{first}"));
}

#[gpui_kit::test]
fn letters_go_to_the_next_name_with_them_as_in_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.focus_column(Which::Parent);
    for (letter, name) in [("d", "Downloads"), ("shift-p", "Projects")] {
        rig.press(letter);
        assert_eq!(rig.cursor(Which::Parent), rig.index_of(Which::Parent, name));
        rig.visual.executor().advance_clock(Duration::from_secs(1));
    }
    rig.press("z");
    assert_eq!(rig.cursor(Which::Parent), rig.index_of(Which::Parent, "Projects"));
    rig.frame();
    assert!(testing::has(&mut rig.visual, "Nothing matches “z”"));
    rig.press("enter");
    assert_eq!(rig.path(), PROJECTS);
}

/// Bug: a cut item was faint in the list alone.
#[gpui_kit::test]
fn the_columns_are_drawn_again_when_something_is_cut(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let (view, explorer, drawn) = (rig.view.clone(), rig.explorer.clone(), Rc::new(Cell::new(0)));
    let times = drawn.clone();
    rig.visual
        .update(|_, cx| cx.observe(&view, move |_, _| times.set(times.get() + 1)).detach());
    let cut = |rig: &mut Rig| {
        rig.visual.update(|_, cx| {
            explorer.update(cx, |e, cx| {
                e.copy_to_clipboard(vec![PathBuf::from(PROJECTS)], ClipboardMode::Cut, cx)
                    .detach();
            });
        });
        settle(&mut rig.visual);
    };
    cut(&mut rig);
    assert!(drawn.get() > 0);
    let entry = |rig: &Rig| {
        let at = rig.index_of(Which::Parent, "Projects");
        rig.view
            .read_with(&rig.visual, |v, _| v.side(Which::Parent).entry(at).cloned())
    };
    let cut = rig.explorer.read_with(&rig.visual, |e, _| e.cut_paths().clone());
    assert_eq!(faded(&entry(&rig).expect("the open folder"), &cut, None), Some(0.55));
}

#[gpui_kit::test]
fn left_goes_to_the_folder_above_and_right_goes_into_a_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.focus_column(Which::Parent);
    rig.press("left");
    assert_eq!(rig.path(), ME);
    // Now the folder above is the Users folder; its cursor is on "me". Right goes in.
    rig.focus_column(Which::Parent);
    rig.press("right");
    assert_eq!(
        rig.path(),
        ME,
        "the cursor is on the open folder, a folder: it opens (again)"
    );
}

#[gpui_kit::test]
fn the_folder_aboves_cursor_follows_the_open_folder_within_one_parent(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.disk.folder("C:\\Users\\me\\Downloads", vec![]);
    // The folder above stays "me" while the tab goes from Projects to Downloads.
    rig.navigate("C:\\Users\\me\\Downloads");
    assert_eq!(rig.path(), "C:\\Users\\me\\Downloads");
    let downloads = rig.index_of(Which::Parent, "Downloads");
    assert_eq!(rig.cursor(Which::Parent), downloads, "the cursor went with it");
}

fn check_layout(cx: &mut TestAppContext, rtl: bool) {
    let mut rig = setup(cx, rtl);
    rig.frame();
    let (parent, middle, next) = rig.visual.update(|window, _| {
        (
            window.try_find("columns-parent").map(|e| e.bounds()),
            window.try_find("middle").map(|e| e.bounds()),
            window.try_find("columns-next").map(|e| e.bounds()),
        )
    });
    let (parent, middle, next) = (
        parent.expect("the folder above"),
        middle.expect("the list"),
        next.expect("the last column"),
    );
    if rtl {
        assert!(
            parent.left() >= middle.right() - px(1.),
            "the folder above is at the right: {parent:?} {middle:?}"
        );
        assert!(next.right() <= middle.left() + px(1.), "the last column is at the left");
    } else {
        assert!(
            parent.right() <= middle.left() + px(1.),
            "the folder above is at the left"
        );
        assert!(
            next.left() >= middle.right() - px(1.),
            "the last column is at the right"
        );
    }
    let rem = rig.visual.update(|window, _| f32::from(window.rem_size()));
    assert!((f32::from(parent.size.width) - PARENT_WIDTH * rem).abs() < 1.5, "w-56");
    assert!((f32::from(next.size.width) - NEXT_WIDTH * rem).abs() < 1.5, "w-64");
    testing::set_rtl(false);
}

/// With the preview pane wide, or the window small, the pane is narrower than the two side columns' own widths:
/// they kept them, and the tab's own column between them was squeezed to nothing.
#[gpui_kit::test]
fn in_a_narrow_pane_the_three_columns_give_way_together(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let widths = |rig: &mut Rig, wide: f32| {
        rig.visual.simulate_resize(size(px(wide), px(600.)));
        rig.frame();
        rig.visual.update(|window, _| {
            ["columns-parent", "columns-center", "columns-next"].map(|column| {
                let bounds = window.find(column).bounds();
                (f32::from(bounds.size.width), f32::from(bounds.right()))
            })
        })
    };
    let rem = rig.visual.update(|window, _| f32::from(window.rem_size()));
    let (narrow, all) = (26. * rem, PARENT_WIDTH + CENTER_WIDTH + NEXT_WIDTH);
    let [(parent, _), (center, _), (next, ends)] = widths(&mut rig, narrow);
    for (width, asks) in [(parent, PARENT_WIDTH), (center, CENTER_WIDTH), (next, NEXT_WIDTH)] {
        assert!(
            (width - narrow * asks / all).abs() < 1.5,
            "its share of the pane: {width} of {narrow}"
        );
    }
    assert!(ends <= narrow + 1., "and nothing runs out of the pane: {ends}");

    // With room for the three, the side columns have their own widths and the tab's column the rest.
    let wide = 70. * rem;
    let [(parent, _), (center, _), (next, ends)] = widths(&mut rig, wide);
    assert!((parent - PARENT_WIDTH * rem).abs() < 1.5 && (next - NEXT_WIDTH * rem).abs() < 1.5);
    assert!(
        (center - (wide - (PARENT_WIDTH + NEXT_WIDTH) * rem)).abs() < 1.5,
        "{center}"
    );
    assert!((ends - wide).abs() < 1.5);
}

#[gpui_kit::test]
fn the_columns_sit_around_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    check_layout(cx, false);
}

#[gpui_kit::test]
fn in_arabic_the_columns_mirror_around_the_list(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    check_layout(cx, true);
}

#[gpui_kit::test]
fn a_long_folder_is_virtualized(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let big: Vec<FileEntry> = (0..5_000)
        .map(|i| file(SRC, &format!("ملف {i:05}.txt"), i, 1))
        .collect();
    rig.disk.folder(SRC, big);
    rig.disk.touch(SRC);
    rig.focus_item(PROJECTS);
    rig.focus_item(SRC);
    assert_eq!(rig.names(Which::Next).len(), 5_000);
    rig.frame();
    let drawn = rig.visual.update(|window, _| {
        window
            .find_all_by_role(Role::ListBoxOption)
            .into_iter()
            .filter(|e| e.label().is_some_and(|l| l.ends_with(", in the focused folder")))
            .count()
    });
    assert!(
        drawn > 0 && drawn < 100,
        "only the rows on screen are drawn, not {drawn}"
    );
}

#[test]
fn the_icons_the_columns_draw_are_embedded() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [
        IconName::Folder,
        IconName::File,
        IconName::ChevronLeft,
        IconName::ChevronRight,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

#[gpui_kit::test]
fn a_pane_in_another_view_reads_nothing_for_its_columns_and_keeps_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    // Shown: the folder above is listed in the first column.
    let above = rig.visual.update(|_, cx| rig.view.read(cx).parent_location().cloned());
    assert_eq!(above, Some(Location::parse(ME)));
    // The pane goes to the list: the columns let go of what they listed.
    let explorer = rig.explorer.clone();
    rig.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.set_view(ViewMode::List, None, cx)));
    settle(&mut rig.visual);
    let (above, next) = rig.visual.update(|_, cx| {
        let view = rig.view.read(cx);
        (view.parent_location().cloned(), view.next_location().cloned())
    });
    assert_eq!((above, next), (None, None));
    // Folders opened and items focused meanwhile are read once, by the list alone.
    let before = rig.disk.listed().len();
    rig.navigate(REPORTS);
    assert_eq!(rig.disk.listed().len(), before + 1, "{:?}", rig.disk.listed());
    // Back in the columns view they are read again.
    rig.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.set_view(ViewMode::Columns, None, cx)));
    settle(&mut rig.visual);
    let above = rig.visual.update(|_, cx| rig.view.read(cx).parent_location().cloned());
    assert_eq!(above, Some(Location::parse(PROJECTS)));
}

use crate::components::menus::alone_fake::{Asked, Played};
use crate::components::menus::{Command, MenuHost, Sources};
use glint_core::shellmenu::{Choice, Chose, Subject};
use gpui_kit::test::{ClickOptions, TestEventExt as _};
use gpui_kit::{MouseButton, point, px};

/// A menu host the right-click can reach (`menus::host` finds it while this is alive).
fn menus_for(rig: &mut Rig) -> Entity<MenuHost> {
    rig.visual
        .update(|_, cx| cx.new(|cx| MenuHost::with_sources(Sources::empty(), cx)))
}

fn row_id(which: Which, index: usize) -> (&'static str, usize) {
    match which {
        Which::Parent => ("columns-parent-row", index),
        Which::Next => ("columns-next-row", index),
    }
}

#[gpui_kit::test]
fn a_right_click_on_a_row_opens_that_items_menu_and_on_the_empty_part_the_columns_folder_menu(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let host = menus_for(&mut rig);
    rig.frame();
    let index = rig.index_of(Which::Parent, "الصور");
    rig.visual
        .update(|window, cx| window.right_click(row_id(Which::Parent, index), cx));
    settle(&mut rig.visual);
    assert!(host.read_with(&rig.visual, |h, _| h.is_open()), "the item menu is open");
    rig.visual.update(|_, cx| host.update(cx, MenuHost::close));
    assert!(!host.read_with(&rig.visual, |h, _| h.is_open()));
    // Below the last row: the menu of the folder the column lists.
    rig.frame();
    rig.visual
        .update(|window, cx| window.right_click("columns-parent-box", cx));
    settle(&mut rig.visual);
    assert!(
        host.read_with(&rig.visual, |h, _| h.is_open()),
        "the folder menu is open"
    );
    assert_eq!(rig.path(), PROJECTS, "a right-click goes nowhere");
}

#[gpui_kit::test]
fn the_menu_key_opens_the_menu_of_the_row_the_keyboard_is_on_or_of_a_folder_without_any(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let host = menus_for(&mut rig);
    rig.focus_column(Which::Parent);
    rig.press("home");
    rig.press("shift-f10");
    let first = rig.view.read_with(&rig.visual, |view, _| {
        view.side(Which::Parent).entry(0).map(|entry| into_text(&entry.path))
    });
    rig.visual
        .update(|window, cx| host.update(cx, |host, cx| host.choose(Command::CopyPath, window, cx)));
    settle(&mut rig.visual);
    assert_eq!(testing::clipboard_text(&mut rig.visual), first);

    rig.focus_item(SRC);
    rig.focus_column(Which::Next);
    assert!(!host.read_with(&rig.visual, |h, _| h.is_open()));
    rig.press("menu");
    assert!(
        host.read_with(&rig.visual, |h, _| h.is_open()),
        "the empty folder's menu"
    );
    assert_eq!(rig.path(), PROJECTS, "a menu goes nowhere");
}

/// The commands of a menu go to the tab's selection, which isn't what a side column's menu was opened for.
#[gpui_kit::test]
fn what_a_side_columns_menu_does_is_done_to_its_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let host = menus_for(&mut rig);
    let there = rig.path();
    let name = "الصور";
    let choose = |rig: &mut Rig, command| {
        rig.frame();
        let index = rig.index_of(Which::Parent, name);
        rig.visual
            .update(|window, cx| window.right_click(row_id(Which::Parent, index), cx));
        settle(&mut rig.visual);
        rig.visual
            .update(|window, cx| host.update(cx, |host, cx| host.choose(command, window, cx)));
        settle(&mut rig.visual);
    };
    let item = Path::new(PROJECTS).with_file_name(name);
    choose(&mut rig, Command::CopyPath);
    assert_eq!(testing::clipboard_text(&mut rig.visual), Some(into_text(&item)));
    assert_eq!(rig.path(), there, "copying goes nowhere");

    choose(&mut rig, Command::Delete);
    let selected = rig.visual.read(|cx| explorer(cx).read(cx).selected_paths());
    assert_eq!(
        selected,
        [item],
        "it is selected in its own folder, for the command to go to it"
    );
}

/// As above, for Windows' menu.
#[gpui_kit::test]
fn what_glint_does_of_windows_menu_of_a_side_column_is_done_to_its_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let windows = Played::new();
    let sources = Sources {
        alone: Arc::new(windows.clone()),
        ..Sources::empty()
    };
    let _host = rig
        .visual
        .update(|_, cx| cx.new(|cx| MenuHost::with_sources(sources, cx)));
    rig.visual
        .update(|_, cx| state::update(cx, |s| s.right_click.windows_first = true));
    rig.frame();
    let name = "الصور";
    let index = rig.index_of(Which::Parent, name);
    rig.visual
        .update(|window, cx| window.right_click(row_id(Which::Parent, index), cx));
    settle(&mut rig.visual);
    let item = Path::new(PROJECTS).with_file_name(name);
    let before = rig.visual.read(|cx| explorer(cx).read(cx).selected_paths());
    assert!(!before.contains(&item));
    let asked = windows.asked();
    let of_item = Subject::chosen([item.clone()].into());
    assert!(
        matches!(asked.as_slice(), [Asked::Find(subject), Asked::Show(_)] if *subject == of_item),
        "{asked:?}"
    );
    windows.chose(Ok(Some(Chose::played(Choice::Delete, Ok(())))));
    settle(&mut rig.visual);
    let selected = rig.visual.read(|cx| explorer(cx).read(cx).selected_paths());
    assert_eq!(selected, [item], "not what the tab had selected");
}

#[gpui_kit::test]
fn a_middle_click_opens_a_folder_in_a_new_tab_and_a_file_in_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let tabs = |rig: &Rig| rig.explorer.read_with(&rig.visual, |e, _| e.panes()[0].tabs.len());
    let before = tabs(&rig);
    rig.frame();
    let folder = rig.index_of(Which::Parent, "الصور");
    rig.visual.update(|window, cx| {
        window.click_with_options(
            row_id(Which::Parent, folder),
            ClickOptions::new().with_button(MouseButton::Middle),
            cx,
        );
    });
    settle(&mut rig.visual);
    assert_eq!(tabs(&rig), before + 1);
    let file = rig.index_of(Which::Parent, "ملاحظات.txt");
    rig.visual.update(|window, cx| {
        window.click_with_options(
            row_id(Which::Parent, file),
            ClickOptions::new().with_button(MouseButton::Middle),
            cx,
        );
    });
    settle(&mut rig.visual);
    assert_eq!(tabs(&rig), before + 1, "a plain file opens no tab");
}

#[gpui_kit::test]
fn the_middle_buttons_scrolling_ends_when_the_columns_change_or_the_pane_shows_another_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.frame();
    let scrolling = |rig: &Rig| rig.view.read_with(&rig.visual, |view, _| view.autoscroll.is_some());
    // Clicked on a file: the pointer steers from now on.
    let click = |rig: &mut Rig| {
        let file = rig.index_of(Which::Parent, "ملاحظات.txt");
        rig.visual.update(|window, cx| {
            window.click_with_options(
                row_id(Which::Parent, file),
                ClickOptions::new().with_button(MouseButton::Middle),
                cx,
            );
        });
        settle(&mut rig.visual);
    };
    click(&mut rig);
    assert!(scrolling(&rig));
    // Another folder opens in the tab, as the keyboard can make it while the pointer steers.
    rig.navigate(REPORTS);
    assert!(!scrolling(&rig), "it was for the columns before");
    rig.navigate(PROJECTS);
    rig.frame();
    click(&mut rig);
    assert!(scrolling(&rig));
    // The pane goes to the list: the columns rest, and take no Esc for a mark nobody sees.
    let explorer = rig.explorer.clone();
    rig.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.set_view(ViewMode::List, None, cx)));
    settle(&mut rig.visual);
    assert!(!scrolling(&rig));
}

#[gpui_kit::test]
fn a_press_that_moves_six_pixels_drags_the_item_out_and_one_that_does_not_does_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let index = rig.index_of(Which::Parent, "ملاحظات.txt");
    crate::components::file_list::pointer::STARTED.with(|s| s.borrow_mut().clear());
    let row = testing::by_id(&mut rig.visual, row_id(Which::Parent, index)).bounds();
    assert!(testing::drags_out(&mut rig.visual, row.center()));
    rig.visual.update(|window, cx| {
        window.render_frame(cx);
        let from = window.find(row_id(Which::Parent, index)).bounds().center();
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(from + point(px(2.), px(0.)), Some(MouseButton::Left), cx);
    });
    assert!(
        crate::components::file_list::pointer::STARTED.with(|s| s.borrow().is_empty()),
        "not yet"
    );
    rig.visual.update(|window, cx| {
        let from = window.find(row_id(Which::Parent, index)).bounds().center();
        window.pointer_move(from + point(px(12.), px(0.)), Some(MouseButton::Left), cx);
        window.pointer_up(from + point(px(12.), px(0.)), MouseButton::Left, cx);
    });
    settle(&mut rig.visual);
    let started = crate::components::file_list::pointer::STARTED.with(|s| s.borrow().clone());
    assert_eq!(started, [(vec![PathBuf::from(NOTES_IN_ME)], Offer::Any)]);
}

const NOTES_IN_ME: &str = r"C:\Users\me\ملاحظات.txt";

#[gpui_kit::test]
fn files_dropped_go_into_the_folder_row_under_the_pointer_else_the_columns_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.frame();
    let (view, which) = (rig.view.clone(), Which::Parent);
    let elsewhere = vec![PathBuf::from(r"D:\Elsewhere\a.txt")];
    let (over_folder, over_empty, same_place) = rig.visual.update(|window, cx| {
        window.render_frame(cx);
        let rows = view.read(cx).side(which).rows.clone().unwrap_or_default();
        let index = rows.iter().position(|entry| entry.name == "الصور");
        let list = window.find("columns-parent-drop").bounds();
        view.update(cx, |v, _| v.side_mut(which).list_at = list);
        let height = f32::from(space(7.).to_pixels(window.rem_size()));
        let row_at = |i: usize| {
            point(
                list.origin.x + px(20.),
                list.origin.y + px(height * (nearest_f32(i) + 0.5)),
            )
        };
        let v = view.read(cx);
        (
            v.drop_target(which, row_at(index.unwrap()), list, &elsewhere, window, cx),
            v.drop_target(
                which,
                point(list.origin.x + px(20.), list.origin.y + list.size.height - px(4.)),
                list,
                &elsewhere,
                window,
                cx,
            ),
            v.drop_target(
                which,
                point(list.origin.x + px(20.), list.origin.y + list.size.height - px(4.)),
                list,
                &[PathBuf::from(r"C:\Users\me\x.txt")],
                window,
                cx,
            ),
        )
    });
    assert!(
        matches!(over_folder, Some((DropOver::Row(Which::Parent, _), ref dest)) if dest.ends_with("الصور")),
        "{over_folder:?}"
    );
    assert_eq!(over_empty, Some((DropOver::Column(Which::Parent), PathBuf::from(ME))));
    // A file already in the column's folder, dropped on its empty part: nowhere to go.
    assert!(same_place.is_none(), "{same_place:?}");
}

impl Rig {
    /// Holds a file from elsewhere over the middle of the row `name`, for as long as a folder takes to open.
    fn hold_over(&mut self, answers: &DropAnswers, which: Which, name: &str) -> Point<Pixels> {
        let index = self.index_of(which, name);
        self.frame();
        let at = self
            .visual
            .update(|window, _| window.find(row_id(which, index)).bounds().center());
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        self.visual.update(|window, cx| {
            let paths = vec![PathBuf::from(r"D:\Elsewhere\a.txt")];
            drops::dispatch(DropEvent::Enter { paths, x, y }, answers, window, cx);
            drops::dispatch(DropEvent::Over { x, y }, answers, window, cx);
        });
        self.visual.executor().advance_clock(held_files::SPRING_DELAY * 2);
        settle(&mut self.visual);
        at
    }
}

#[gpui_kit::test]
fn files_that_leave_the_window_light_nothing_any_more(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let answers = DropAnswers::default();
    let index = rig.index_of(Which::Parent, "Downloads");
    rig.frame();
    let at = rig
        .visual
        .update(|window, _| window.find(row_id(Which::Parent, index)).bounds().center());
    let (x, y) = (f32::from(at.x), f32::from(at.y));
    let paths = vec![PathBuf::from(r"D:\Elsewhere\a.txt")];
    let mut lit_after = |events: Vec<DropEvent>| {
        rig.visual.update(|window, cx| {
            for event in events {
                drops::dispatch(event, &answers, window, cx);
            }
        });
        rig.frame();
        rig.view.read_with(&rig.visual, |view, _| view.drop_over.is_some())
    };
    assert!(lit_after(vec![
        DropEvent::Enter { paths, x, y },
        DropEvent::Over { x, y }
    ]));
    assert!(!lit_after(vec![DropEvent::Leave]));
}

/// Bug: the dragged picture named the folder under a dialog, where nothing can be dropped.
#[gpui_kit::test]
fn files_over_a_dialog_are_not_over_the_column_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let answers = DropAnswers::default();
    rig.visual
        .update(|window, cx| window.open_dialog(cx, |dialog, _, _| dialog));
    rig.hold_over(&answers, Which::Parent, "الصور");
    assert_eq!(answers.get(), Answer::Refuse);
    assert_eq!(rig.path(), PROJECTS, "nor does the folder open");
}

/// Files held over a folder lit it, but it never opened, as it does in the list.
#[gpui_kit::test]
fn a_folder_of_a_side_column_opens_under_held_files_and_takes_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let answers = DropAnswers::default();
    // The folder that is open stays so: nothing is read again.
    let read = rig.disk.listed().len();
    rig.hold_over(&answers, Which::Parent, "Projects");
    assert_eq!((rig.path().as_str(), rig.disk.listed().len()), (PROJECTS, read));
    // A neighbor of it.
    rig.hold_over(&answers, Which::Parent, "الصور");
    assert_eq!(rig.path(), PICTURES);
    // One in the focused folder: another column is under the pointer then, and the folder still takes the drop.
    rig.navigate(PROJECTS);
    rig.focus_item(REPORTS);
    let at = rig.hold_over(&answers, Which::Next, "أرشيف");
    assert_eq!(rig.path(), ARCHIVE);
    rig.frame();
    let dropped = DropEvent::Drop {
        paths: vec![PathBuf::from(r"D:\Elsewhere\a.txt")],
        x: f32::from(at.x),
        y: f32::from(at.y),
        drag: testing::drag_for(DropEffect::Copy),
    };
    rig.visual
        .update(|window, cx| drops::dispatch(dropped, &answers, window, cx));
    settle(&mut rig.visual);
    let into = rig.disk.ops().into_iter().map(|op| match op {
        FileOp::Copy { dest, .. } => dest,
        other => panic!("a copy, not {other:?}"),
    });
    assert_eq!(into.collect::<Vec<_>>(), [PathBuf::from(ARCHIVE)]);
}

#[gpui_kit::test]
fn files_held_at_the_bottom_of_a_column_scroll_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let many = (0..500).map(|i| folder(SRC, &format!("مجلد {i:03}")));
    rig.disk.folder(SRC, many.collect());
    rig.disk.touch(SRC);
    rig.focus_item(PROJECTS);
    rig.focus_item(SRC);
    let list = testing::bounds_of(&mut rig.visual, "columns-next-drop");
    let (x, y) = (f32::from(list.center().x), f32::from(list.bottom()) - 4.);
    let answers = DropAnswers::default();
    let paths = vec![PathBuf::from(r"D:\Elsewhere\a.txt")];
    let enter = DropEvent::Enter { paths, x, y };
    rig.visual.update(|window, cx| {
        drops::dispatch(enter, &answers, window, cx);
        drops::dispatch(DropEvent::Over { x, y }, &answers, window, cx);
    });
    let row_lit = |rig: &Rig| {
        rig.view.read_with(&rig.visual, |view, _| match view.drop_over {
            Some(DropOver::Row(Which::Next, row)) => row,
            _ => 0,
        })
    };
    let before = row_lit(&rig);
    for _ in 0..10 {
        testing::frame_after(&mut rig.visual, Duration::from_millis(16));
        rig.frame();
    }
    assert!(
        row_lit(&rig) > before + 5,
        "the row lit: {before}, then {}",
        row_lit(&rig)
    );
}

#[gpui_kit::test]
fn the_column_of_a_zip_takes_files_and_that_of_a_rar_does_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    let dragged = [PathBuf::from(r"D:\Elsewhere\a.txt")];
    for (archive, takes) in [(r"C:\Users\me\photos.zip", true), (r"C:\Users\me\old.rar", false)] {
        let inside = format!("{archive}\\2024");
        rig.disk.archive_folder(archive, archive, vec![folder(archive, "2024")]);
        rig.disk.archive_folder(&inside, archive, vec![]);
        rig.navigate(&inside);
        rig.frame();
        let view = rig.view.clone();
        let goes = rig.visual.update(|window, cx| {
            window.render_frame(cx);
            let list = window.find("columns-parent-drop").bounds();
            view.update(cx, |v, _| v.side_mut(Which::Parent).list_at = list);
            let row = window.find(row_id(Which::Parent, 0)).bounds().center();
            let below = point(list.origin.x + px(20.), list.origin.y + list.size.height - px(4.));
            [row, below].map(|at| {
                let dest = view.read(cx).drop_target(Which::Parent, at, list, &dragged, window, cx);
                dest.map(|(_, dest)| dest)
            })
        });
        let wanted = [&inside, archive].map(|dest| takes.then(|| PathBuf::from(dest)));
        assert_eq!(goes, wanted, "{archive}");
    }
}

#[gpui_kit::test]
fn a_drop_above_a_rows_first_pixel_goes_to_the_row_above(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.frame();
    let (view, which) = (rig.view.clone(), Which::Parent);
    let dragged = [PathBuf::from(r"D:\Elsewhere\a.txt")];
    let (row, at_top, just_above) = rig.visual.update(|window, cx| {
        window.render_frame(cx);
        let wrapper = window.find("columns-parent-drop").bounds();
        // The list fills the drop area, whose padding sits on the box around it: its first row starts at its top.
        let inner_top = window.find(row_id(which, 0)).bounds().origin.y;
        let height = f32::from(space(7.).to_pixels(window.rem_size()));
        let view = view.read(cx);
        let rows = view.side(which).rows.as_ref().expect("it was read");
        let row = rows
            .iter()
            .position(|entry| entry.name == "الصور")
            .expect("the pictures folder");
        let probe = |dy: f32| {
            let at = point(
                wrapper.origin.x + px(20.),
                inner_top + px(height * nearest_f32(row) + dy),
            );
            view.drop_target(which, at, wrapper, &dragged, window, cx)
        };
        (row, probe(0.), probe(-1.))
    });
    assert!(
        matches!(at_top, Some((DropOver::Row(_, targeted), _)) if targeted == row),
        "the first pixel of a row is that row: {at_top:?}"
    );
    assert!(
        matches!(just_above, Some((DropOver::Row(_, targeted), _)) if targeted + 1 == row),
        "the pixel above it is the row above: {just_above:?}"
    );
}

#[gpui_kit::test]
fn a_folder_above_whose_name_is_not_unicode_keeps_every_unit_and_takes_a_drop(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    // An unpaired surrogate: Windows allows it in a name, and no `String` can hold the path.
    let odd = path_with_unit(r"C:\Users\me\", 0xD800, "x");
    let inside = odd.join("child");
    // The fake files its folders by their paths as text.
    let odd_text = into_text(odd.clone());
    rig.disk.folder(&odd_text, vec![folder(&odd_text, "child")]);
    rig.disk.folder(&into_text(inside.clone()), vec![]);
    let explorer = rig.explorer.clone();
    rig.visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            e.navigate(Location::from_path(inside), NavOptions::default(), cx);
        });
    });
    settle(&mut rig.visual);
    assert_eq!(
        rig.view.read_with(&rig.visual, |v, _| v.parent_location().cloned()),
        Some(Location::from_path(odd.clone()))
    );
    assert_eq!(rig.names(Which::Parent), ["child"]);
    rig.frame();
    let view = rig.view.clone();
    let below_the_rows = rig.visual.update(|window, cx| {
        window.render_frame(cx);
        let list = window.find("columns-parent-drop").bounds();
        view.update(cx, |v, _| v.side_mut(Which::Parent).list_at = list);
        let under = point(list.origin.x + px(20.), list.origin.y + list.size.height - px(4.));
        let dragged = [PathBuf::from(r"D:\Elsewhere\a.txt")];
        view.read(cx)
            .drop_target(Which::Parent, under, list, &dragged, window, cx)
    });
    assert_eq!(below_the_rows, Some((DropOver::Column(Which::Parent), odd)));
}

#[gpui_kit::test]
fn the_inspector_shows_the_thumbnail_and_what_the_menus_head_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = setup(cx, false);
    rig.focus_item(NOTES);
    rig.frame();
    assert_eq!(rig.role("notes.txt, details"), Some(Role::Group));
    assert_eq!(
        rig.role("notes.txt"),
        Some(Role::Image),
        "the thumbnail square is named"
    );
    // The type and the size, from the entry itself; nothing is said that isn't known.
    let said = rig.visual.update(|window, cx| {
        window.render_frame(cx);
        window.find("columns-file-facts").label().map(ToString::to_string)
    });
    let said = said.expect("facts are there");
    assert!(said.contains("1.5 KB"), "{said}");
    // Looking at another folder lets the thumbnail go.
    rig.focus_item(REPORTS);
    let held = rig.view.read_with(&rig.visual, |v, _| v.thumb_of.clone());
    assert_eq!(held, None);
}
