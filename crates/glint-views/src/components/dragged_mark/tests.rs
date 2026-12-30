//! A label that is dragged out of what stands for the sidebar here, onto each view of files.

use super::*;
use crate::components::columns_view::ColumnsView;
use crate::components::file_grid::FileGrid;
use crate::components::file_list::FileList;
use crate::components::row_facts::{self, fake};
use crate::explorer::fake::{FakeDisk, file, folder};
use crate::explorer::tags::{Backend, Fut, init_with};
use crate::explorer::{self, Explorer, NavOptions};
use crate::testing::{self, Scratch};
use glint_model::location::Location;
use glint_model::marks::{Home, Marks, NotMarked, Outcome};
use glint_model::store::ViewMode;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{TestAppContext, VisualTestContext};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const RED: u32 = 0x00ef_4444;
const FOLDER: &str = r"C:\x";

/// Marks that are written down here instead of on a disk.
#[derive(Default)]
struct Written {
    changes: Mutex<Vec<(Vec<String>, Change)>>,
    /// Nothing can be marked.
    refuses: bool,
    /// When set, a change is only made once this lets it.
    gate: Mutex<Option<async_channel::Receiver<()>>>,
}

impl Backend for Written {
    fn read(&self, paths: Vec<String>) -> Fut<Vec<Vec<String>>> {
        Box::pin(async move { Ok(vec![Vec::new(); paths.len()]) })
    }

    fn set(&self, _: Vec<String>, _: Vec<String>, _: Vec<String>) -> Fut<Vec<(String, NotMarked)>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn set_marks(&self, paths: Vec<String>, change: Change) -> Fut<Vec<Outcome>> {
        self.changes.lock().unwrap().push((paths.clone(), change));
        let refuses = self.refuses;
        let outcome = move |path| Outcome {
            path,
            before: Marks::default(),
            after: if refuses {
                Err(NotMarked::Drive)
            } else {
                Ok((testing::marks(Some("Red"), &[], None), Home::Stream))
            },
        };
        let gate = self.gate.lock().unwrap().clone();
        Box::pin(async move {
            if let Some(gate) = gate {
                gate.recv().await.ok();
            }
            Ok(paths.into_iter().map(outcome).collect())
        })
    }
}

/// A label over a view of files, as the sidebar has it beside one.
struct Beside {
    mark: DraggedMark,
    files: AnyView,
}

impl Render for Beside {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let label = div().id("label").test_support().flex_none().size(px(24.));
        col()
            .size_full()
            .child(drags(label, self.mark.clone()))
            .child(div().flex_1().min_h_0().child(self.files.clone()))
    }
}

struct Rig {
    visual: VisualTestContext,
    explorer: Entity<Explorer>,
    written: Arc<Written>,
    view: ViewMode,
}

/// The items' names, in the order that they are shown in.
const DOCS: usize = 0;
const PICTURE: usize = 1;
const ONLINE: usize = 2;
const TEXT: usize = 3;
const NONE: [usize; 0] = [];

/// The folder `C:\x` in `view`: a folder, a picture, a file that is only online, a text and `more` files after them.
fn open(cx: &mut TestAppContext, view: ViewMode, more: usize, refuses: bool) -> Rig {
    cx.update(testing::init);
    let disk = FakeDisk::new();
    let mut online = file(FOLDER, "b.docx", 10, 2);
    online.attrs |= ONLINE_ONLY;
    let mut entries = vec![
        folder(FOLDER, "docs"),
        file(FOLDER, "a.jpg", 2_000, 1),
        online,
        file(FOLDER, "c.txt", 10, 3),
    ];
    entries.extend((0..more).map(|n| file(FOLDER, &format!("d{n:03}.dat"), 1, 4)));
    disk.folder(FOLDER, entries);
    disk.folder(r"C:\", vec![folder(r"C:\", "x")]);
    let written = Arc::new(Written {
        refuses,
        ..Written::default()
    });
    let backend: Arc<dyn Backend> = written.clone();
    cx.update(|cx| {
        explorer::init_with(cx, disk.source());
        init_with(cx, backend);
        row_facts::init_with(cx, fake::Media::with(vec![]));
    });
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let opened = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse(FOLDER), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(opened);
    explorer.update(cx, |e, cx| e.set_view(view, None, cx));
    let source = disk.source();
    let (visual, _) = testing::open_window(cx, |window, cx| {
        let files: AnyView = match view {
            ViewMode::Grid | ViewMode::Photos => cx.new(|cx| FileGrid::new(0, window, cx)).into(),
            ViewMode::Columns => {
                let list = cx.new(|cx| FileList::new(0, window, cx));
                let columns = cx.new(|cx| ColumnsView::with_source(0, source, window, cx));
                columns.update(cx, |columns, cx| columns.set_center(list.into(), cx));
                columns.into()
            }
            ViewMode::List => cx.new(|cx| FileList::new(0, window, cx)).into(),
        };
        cx.new(|_| Beside {
            mark: DraggedMark::label("Red", RED),
            files,
        })
    });
    let mut rig = Rig {
        visual,
        explorer,
        written,
        view,
    };
    rig.frame();
    rig
}

impl Rig {
    fn frame(&mut self) {
        self.visual.run_until_parked();
        self.visual.update(TestWindowExt::render_frame);
    }

    fn middle_of(&mut self, id: impl Into<ElementId>) -> Point<Pixels> {
        testing::by_id(&mut self.visual, id).bounds().center()
    }

    /// Where item `i` is, and what its light is called.
    fn item(&self, i: usize) -> [(&'static str, usize); 2] {
        match self.view {
            ViewMode::Grid | ViewMode::Photos => [("file-grid-tile", i), ("file-grid-mark", i)],
            _ => [("file-row", i), ("file-row-mark", i)],
        }
    }

    /// The label is picked up and held at `at`.
    fn hold(&mut self, at: Point<Pixels>) {
        if !self.visual.update(|_, cx| is_dragged(cx)) {
            let from = self.middle_of("label");
            self.visual
                .simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
            self.move_to(from + point(px(6.), px(0.)));
            assert!(self.visual.update(|_, cx| is_dragged(cx)), "it is picked up");
        }
        self.move_to(at);
    }

    fn move_to(&mut self, at: Point<Pixels>) {
        self.visual
            .simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::default());
        self.frame();
    }

    fn hold_over(&mut self, i: usize) {
        let [item, _] = self.item(i);
        let at = self.middle_of(item);
        self.hold(at);
    }

    fn let_go(&mut self) {
        let at = self.visual.update(|window, _| window.mouse_position());
        self.visual
            .simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        self.frame();
    }

    /// Which of the first four items are lit.
    fn lit(&mut self) -> Vec<usize> {
        self.frame();
        let lights = [DOCS, PICTURE, ONLINE, TEXT].map(|i| (i, self.item(i)[1]));
        self.visual.update(|window, _| {
            let is_lit = |(_, light): &(usize, (&'static str, usize))| window.try_find(*light).is_some();
            lights.into_iter().filter(is_lit).map(|(i, _)| i).collect()
        })
    }

    fn select(&mut self, names: &[&str]) {
        let paths: Vec<PathBuf> = names.iter().map(|name| PathBuf::from(FOLDER).join(name)).collect();
        self.explorer.update(&mut self.visual, |explorer, cx| {
            explorer.set_selection(paths, None, None, cx);
        });
        self.frame();
    }

    /// The names of what was marked at each time. All of it got the label.
    fn marked(&self) -> Vec<Vec<String>> {
        let changes = self.written.changes.lock().unwrap();
        let names = |(paths, change): &(Vec<String>, Change)| {
            assert_eq!(*change, Change::Label(Some("Red".to_owned())));
            paths.iter().map(|path| base_name(path).to_owned()).collect()
        };
        changes.iter().map(names).collect()
    }

    /// Lets the light of what was marked go out.
    fn wait(&mut self, for_: Duration) {
        self.visual.executor().advance_clock(for_);
        self.frame();
    }
}

#[gpui_kit::test]
fn a_label_lights_the_item_it_is_held_over_and_is_put_on_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in [ViewMode::List, ViewMode::Grid, ViewMode::Photos] {
        let mut rig = open(cx, view, 0, false);
        assert_eq!(rig.lit(), NONE, "{view:?}");
        for i in [DOCS, TEXT, PICTURE] {
            rig.hold_over(i);
            assert_eq!(rig.lit(), [i], "{view:?}");
        }
        rig.let_go();
        assert_eq!(rig.marked(), [["a.jpg"]], "{view:?}");
        assert_eq!(
            rig.lit(),
            [PICTURE],
            "{view:?}: it shows for a moment that it was marked"
        );
        assert_eq!(testing::notices(&mut rig.visual), 1, "{view:?}: with a way back");
        rig.wait(FLASH);
        assert_eq!(rig.lit(), NONE, "{view:?}");
    }
}

#[gpui_kit::test]
fn a_label_let_go_over_nothing_or_what_is_only_online_marks_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in [ViewMode::List, ViewMode::Grid, ViewMode::Photos] {
        let mut rig = open(cx, view, 0, false);
        rig.hold_over(ONLINE);
        assert_eq!(rig.lit(), NONE, "{view:?}: Windows would download it to mark it");
        rig.let_go();
        rig.hold_over(TEXT);
        let empty = point(px(700.), px(650.));
        rig.move_to(empty);
        assert_eq!(rig.lit(), NONE, "{view:?}: no item is there");
        rig.let_go();
        rig.hold_over(TEXT);
        let label = rig.middle_of("label");
        rig.move_to(label);
        assert_eq!(rig.lit(), NONE, "{view:?}: it is back where it was");
        rig.let_go();
        assert_eq!(rig.marked(), Vec::<Vec<String>>::new(), "{view:?}");
    }
}

#[gpui_kit::test]
fn all_that_is_selected_gets_the_label_with_one_of_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in [ViewMode::List, ViewMode::Grid, ViewMode::Photos] {
        let mut rig = open(cx, view, 0, false);
        rig.select(&["c.txt", "b.docx", "a.jpg"]);
        rig.hold_over(DOCS);
        assert_eq!(rig.lit(), [DOCS], "{view:?}: this one isn't selected");
        rig.hold_over(TEXT);
        assert_eq!(
            rig.lit(),
            [PICTURE, TEXT],
            "{view:?}: and one of the three is only online"
        );
        rig.let_go();
        assert_eq!(
            rig.marked(),
            [["a.jpg", "c.txt"]],
            "{view:?}: at once, so that one Undo is for both"
        );
        assert_eq!(rig.lit(), [PICTURE, TEXT], "{view:?}");
        rig.wait(FLASH);
    }
}

#[gpui_kit::test]
fn an_item_stays_lit_while_it_is_marked_however_slowly(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, ViewMode::List, 0, false);
    let (opens, gate) = async_channel::bounded(1);
    *rig.written.gate.lock().unwrap() = Some(gate);
    rig.hold_over(TEXT);
    rig.let_go();
    rig.wait(FLASH * 2);
    assert_eq!(rig.lit(), [TEXT], "a share takes its time");
    assert_eq!(testing::notices(&mut rig.visual), 0);
    opens.try_send(()).unwrap();
    rig.frame();
    assert_eq!(rig.lit(), [TEXT]);
    assert_eq!(testing::notices(&mut rig.visual), 1);
    rig.wait(FLASH);
    assert_eq!(rig.lit(), NONE);
    // The window may close before it is said that the item has the mark.
    rig.hold_over(TEXT);
    rig.let_go();
    rig.wait(WAITS);
    assert_eq!(rig.lit(), NONE);
}

#[gpui_kit::test]
fn an_item_that_couldnt_be_marked_isnt_lit(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, ViewMode::List, 0, true);
    rig.hold_over(TEXT);
    rig.let_go();
    assert_eq!(rig.marked(), [["c.txt"]]);
    assert_eq!(rig.lit(), NONE);
    assert_eq!(testing::notices(&mut rig.visual), 1, "why is said");
}

#[gpui_kit::test]
fn the_columns_beside_the_list_take_a_label_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, ViewMode::Columns, 0, false);
    // The folder above has `x`, which the tab shows.
    let light = |rig: &mut Rig| {
        rig.frame();
        let light = ("columns-parent-mark", 0_usize);
        rig.visual.update(|window, _| window.try_find(light).is_some())
    };
    let at = rig.middle_of(("columns-parent-row", 0_usize));
    rig.hold(at);
    assert!(light(&mut rig));
    rig.hold_over(TEXT);
    assert!(!light(&mut rig), "the list has it now");
    assert_eq!(rig.lit(), [TEXT]);
    rig.hold(at);
    assert_eq!(rig.lit(), NONE);
    rig.let_go();
    assert_eq!(rig.marked(), [["x"]]);
    assert!(light(&mut rig));
    rig.wait(FLASH);
    assert!(!light(&mut rig));
}

#[gpui_kit::test]
fn a_label_held_near_the_bottom_scrolls_the_items(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for view in [ViewMode::List, ViewMode::Grid] {
        let mut rig = open(cx, view, 300, false);
        let there = |rig: &mut Rig| {
            let [first, _] = rig.item(DOCS);
            rig.visual.update(|window, cx| {
                window.render_frame(cx);
                window
                    .try_find(first)
                    .is_some_and(|first| first.bounds().top() > px(0.))
            })
        };
        rig.hold(point(px(400.), px(600.)));
        testing::frame_after(&mut rig.visual, Duration::from_millis(100));
        assert!(there(&mut rig), "{view:?}: not there");
        rig.move_to(point(px(400.), px(698.)));
        for _ in 0..30 {
            testing::frame_after(&mut rig.visual, Duration::from_millis(16));
            rig.frame();
        }
        assert!(!there(&mut rig), "{view:?}");
        rig.let_go();
        let marked = rig.marked().concat();
        assert!(
            matches!(marked.as_slice(), [one] if one.starts_with('d')),
            "{view:?}: {marked:?}"
        );
    }
}

#[gpui_kit::test]
fn files_dropped_on_a_tag_get_it_but_for_those_that_would_be_downloaded(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = open(cx, ViewMode::List, 0, false);
    let scratch = Scratch::new("dragged-mark");
    let [here, online] = ["here.txt", "online.txt"].map(|name| scratch.join(name));
    for file in [&here, &online] {
        std::fs::write(file, "x").unwrap();
    }
    glint_win::files::set_attributes(&online, 0x1000).unwrap();
    let tag = DraggedMark::tag("Work");
    let elsewhere = [
        r"D:\old.zip\in.txt",
        r"shell:Devices\Pixel 8\Storage\a.jpg",
        "picture.png",
    ]
    .map(PathBuf::from);
    let files: Vec<PathBuf> = [here.clone(), online].into_iter().chain(elsewhere.clone()).collect();
    rig.visual.update(|window, cx| {
        assert_eq!(markable(&elsewhere, cx).count(), 0, "none of them is a file on a disk");
        give_files(&tag, &files, window, cx);
    });
    let changes = |rig: &Rig| rig.written.changes.lock().unwrap().clone();
    testing::until(&mut rig, "the change", Rig::frame, |rig| !changes(rig).is_empty());
    let add = Change::Tags {
        add: vec!["Work".to_owned()],
        remove: Vec::new(),
    };
    assert_eq!(changes(&rig), [(vec![into_text(here)], add)]);
    testing::until(&mut rig, "both notices", Rig::frame, |rig| {
        testing::notices(&mut rig.visual) == 2
    });
}

#[gpui_kit::test]
fn the_picture_of_files_over_a_label_says_what_they_get_and_moves_nothing(cx: &mut TestAppContext) {
    use crate::platform::dragdrop::DropPlace;
    let _guard = testing::lock();
    cx.update(testing::init);
    for (mark, words) in [
        (DraggedMark::label("Red", RED), "Label as %1"),
        (DraggedMark::tag("Red"), "Tag as %1"),
    ] {
        let under = mark.under();
        let said = [under.name, under.copy, under.moves];
        assert_eq!(said, ["Red", words, words]);
        assert_eq!(under.place, DropPlace::Aside);
    }
}
