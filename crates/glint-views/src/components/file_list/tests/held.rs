//! Files held over the list.

use super::*;

/// Sixty folders, `d00` to `d59`, each with a folder `in` in it, and sixty files.
fn deep_disk() -> FakeDisk {
    let disk = FakeDisk::new();
    let folders = (0..60).map(|i| folder(r"C:\g", &format!("d{i:02}")));
    let files = (0..60).map(|i| file(r"C:\g", &format!("p{i:02}.png"), 1, 0));
    disk.folder(r"C:\g", folders.chain(files).collect());
    for i in 0..60 {
        let path = format!(r"C:\g\d{i:02}");
        let inside = (0..60).map(|i| folder(&path, &format!("in{i:02}")));
        disk.folder(&path, inside.collect());
    }
    disk
}

const HELD: [&str; 1] = [r"D:\Work\report.docx"];

impl Ui {
    fn moved(&mut self, answers: &DropAnswers, at: Point<Pixels>) {
        let (x, y) = (f32::from(at.x), f32::from(at.y));
        self.dispatch(answers, DropEvent::Over { x, y });
    }

    fn dropped(&mut self, answers: &DropAnswers, at: Point<Pixels>) {
        let event = DropEvent::Drop {
            paths: HELD.map(PathBuf::from).to_vec(),
            x: f32::from(at.x),
            y: f32::from(at.y),
            drag: testing::drag_for(DropEffect::Copy),
        };
        self.dispatch(answers, event);
    }

    /// Lets `n` frames go by, and gives how far down the list is then.
    fn after_frames(&mut self, n: usize) -> f32 {
        for _ in 0..n {
            testing::frame_after(&mut self.visual, Duration::from_millis(16));
            self.frame();
        }
        self.list.read_with(&self.visual, |list, _| list.scroll_top())
    }

    /// The name of the row drawn at `at`.
    fn drawn_at(&mut self, at: Point<Pixels>) -> Option<String> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let rows = window.find_all_by_role(Role::ListBoxOption);
            let row = rows.iter().find(|row| row.bounds().contains(&at))?;
            row.label().map(str::to_owned)
        })
    }

    fn lit(&mut self) -> Option<String> {
        self.frame_of().drop_row.as_deref().map(testing::name_of)
    }
}

/// The folder that the only copy went to.
fn copied_to(disk: &FakeDisk) -> PathBuf {
    match disk.ops().as_slice() {
        [explorer::FileOp::Copy { dest, .. }] => dest.clone(),
        other => panic!("one copy, not {other:?}"),
    }
}

#[gpui_kit::test]
fn files_held_near_the_bottom_scroll_the_list_and_go_into_the_folder_that_comes_under_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = deep_disk();
    let mut ui = open(cx, &disk, r"C:\g");
    let answers = DropAnswers::default();
    let area = ui.area();
    let near = |up: f32| point(area.center().x, area.bottom() - px(up));
    // In the middle nothing moves.
    ui.over(&answers, &HELD, area.center());
    assert!(ui.after_frames(5) < 0.5);
    ui.moved(&answers, near(20.));
    let slow = ui.after_frames(10);
    assert!(slow > 10., "{slow}");
    ui.moved(&answers, near(6.));
    let fast = ui.after_frames(10) - slow;
    assert!(fast > 2. * slow, "faster toward the edge: {slow}, then {fast}");

    // The pointer rests, and what is lit, said and dropped into is the folder under it now.
    let under_it = ui.drawn_at(near(6.)).expect("a folder's row");
    assert_eq!(ui.lit().as_ref(), Some(&under_it));
    assert_eq!(answers.get(), under(&under_it));
    ui.dropped(&answers, near(6.));
    assert_eq!(copied_to(&disk), Path::new(r"C:\g").join(under_it));
    let let_go = ui.after_frames(1);
    assert!((ui.after_frames(5) - let_go).abs() < 0.5, "let go, it stops");
}

#[gpui_kit::test]
fn the_list_stops_under_held_files_that_leave_and_where_it_ends(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &deep_disk(), r"C:\g");
    let answers = DropAnswers::default();
    let area = ui.area();
    let (top, bottom) = (
        point(area.center().x, area.top() + px(4.)),
        point(area.center().x, area.bottom() - px(4.)),
    );
    // Nothing is above the first row.
    ui.over(&answers, &HELD, top);
    assert!(ui.after_frames(3) < 0.5);
    ui.moved(&answers, bottom);
    assert!(ui.after_frames(5) > 20.);
    ui.dispatch(&answers, DropEvent::Leave);
    let left = ui.after_frames(1);
    assert!((ui.after_frames(5) - left).abs() < 0.5, "the drag has left");
    // To the end, and no further.
    ui.over(&answers, &HELD, bottom);
    let end = ui.after_frames(300);
    assert!((ui.after_frames(5) - end).abs() < 0.5);
    assert_eq!(ui.labels().last().map(String::as_str), Some("p59.png"));
}

/// Held over the title that stays on top, files scroll the list up, and light no row that goes by under it.
#[gpui_kit::test]
fn files_held_over_the_title_on_top_scroll_up_and_light_nothing_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &deep_disk(), r"C:\g");
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.group_by = GroupBy::Kind));
    ui.frame();
    let answers = DropAnswers::default();
    let area = ui.area();
    ui.over(&answers, &HELD, point(area.center().x, area.bottom() - px(2.)));
    let before = ui.after_frames(20);
    ui.moved(&answers, point(area.center().x, area.top() + px(16.)));
    for _ in 0..5 {
        ui.after_frames(1);
        assert_eq!(ui.lit(), None);
        assert_eq!(answers.get(), under("g"));
    }
    assert!(ui.after_frames(0) < before - 5.);
}
