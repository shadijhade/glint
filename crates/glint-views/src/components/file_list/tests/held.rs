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

/// Lets the files be held for as long as a folder under them takes to open.
fn held(ui: &mut Ui) {
    ui.visual.executor().advance_clock(Duration::from_millis(500));
    ui.frame();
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

/// The one thing to fear of a folder that opens under held files: the drop meant for it going into whatever has come up
/// under the pointer.
#[gpui_kit::test]
fn a_drop_right_after_a_folder_opened_goes_into_it_and_not_into_the_row_that_came_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = deep_disk();
    let mut ui = open(cx, &disk, r"C:\g");
    let answers = DropAnswers::default();
    let at = ui.row_at(3).center();
    ui.over(&answers, &HELD, at);
    assert_eq!(ui.path(), r"C:\g", "not yet");
    assert_eq!(ui.frame_of().opening.as_deref(), Some(Path::new(r"C:\g\d03")));
    held(&mut ui);
    assert_eq!(ui.path(), r"C:\g\d03");
    // Another folder is under the pointer, which isn't lit, nor opens. A pixel or two is no move.
    for at in [at, at + point(px(2.), px(1.))] {
        ui.moved(&answers, at);
        held(&mut ui);
        assert_eq!(ui.drawn_at(at).as_deref(), Some("in03"));
        assert_eq!(ui.lit(), None);
        assert_eq!(answers.get(), under("d03"));
    }
    ui.dropped(&answers, at);
    assert_eq!(copied_to(&disk), Path::new(r"C:\g\d03"));
}

/// A hand that is moving already as it lets go: nobody has seen the row that has come up under it.
#[gpui_kit::test]
fn a_drop_made_on_the_move_as_a_folder_opens_still_goes_into_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for moves_first in [false, true] {
        let disk = deep_disk();
        let mut ui = open(cx, &disk, r"C:\g");
        let answers = DropAnswers::default();
        let at = ui.row_at(3).center();
        ui.over(&answers, &HELD, at);
        held(&mut ui);
        assert_eq!(ui.path(), r"C:\g\d03");
        let along = at + point(px(10.), px(0.));
        if moves_first {
            ui.moved(&answers, along);
            assert_eq!(answers.get(), under("d03"));
        }
        ui.dropped(&answers, along);
        assert_eq!(copied_to(&disk), Path::new(r"C:\g\d03"));
    }
}

/// Out of the window and back to the same row, while the folder is read or after that.
#[gpui_kit::test]
fn files_that_come_back_to_a_folder_open_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for read_first in [false, true] {
        let disk = deep_disk();
        let mut ui = open(cx, &disk, r"C:\g");
        let answers = DropAnswers::default();
        let at = ui.row_at(3).center();
        let gate = disk.hold(r"C:\g\d03");
        ui.over(&answers, &HELD, at);
        held(&mut ui);
        ui.dispatch(&answers, DropEvent::Leave);
        let mut gate = Some(gate);
        if read_first {
            gate = None;
            ui.visual.run_until_parked();
        }
        ui.over(&answers, &HELD, at);
        assert!(ui.frame_of().opening.is_some());
        drop(gate);
        held(&mut ui);
        assert_eq!(ui.path(), r"C:\g\d03");
    }
}

/// A folder on a share can take seconds to be read. The files are over another one by then, or gone.
#[gpui_kit::test]
fn a_folder_read_slowly_stays_shut_once_the_files_have_left_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = deep_disk();
    let mut ui = open(cx, &disk, r"C:\g");
    let answers = DropAnswers::default();
    let [third, fourth, eighth] = [3, 4, 8].map(|row| ui.row_at(row).center());
    let loading = |ui: &Ui| {
        ui.explorer
            .read_with(&ui.visual, |e, _| e.active_tab().expect("a tab").loading)
    };
    // Given up while it is read.
    let gate = disk.hold(r"C:\g\d03");
    ui.over(&answers, &HELD, third);
    held(&mut ui);
    assert!(loading(&ui));
    ui.dispatch(&answers, DropEvent::Leave);
    assert!(!loading(&ui));
    drop(gate);
    held(&mut ui);
    assert_eq!(ui.path(), r"C:\g");

    // On to another folder, which takes the drop.
    let gate = disk.hold(r"C:\g\d04");
    ui.over(&answers, &HELD, fourth);
    held(&mut ui);
    assert!(loading(&ui));
    ui.moved(&answers, eighth);
    assert!(!loading(&ui));
    drop(gate);
    ui.visual.run_until_parked();
    ui.moved(&answers, eighth);
    assert_eq!(ui.path(), r"C:\g");
    assert_eq!(ui.lit().as_deref(), Some("d08"));
    assert_eq!(answers.get(), under("d08"));
    ui.dropped(&answers, eighth);
    assert_eq!(copied_to(&disk), Path::new(r"C:\g\d08"));
    held(&mut ui);
    assert_eq!(ui.path(), r"C:\g");
}

/// [#202](https://github.com/shadijhade/glint/issues/202)
#[gpui_kit::test]
fn folders_stay_shut_under_files_once_that_is_chosen_and_take_them_still(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = deep_disk();
    let mut ui = open(cx, &disk, r"C:\g");
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.drag.opens_folders = false));
    let answers = DropAnswers::default();
    let at = ui.row_at(3).center();
    ui.over(&answers, &HELD, at);
    assert_eq!(ui.frame_of().opening, None);
    held(&mut ui);
    assert_eq!(ui.path(), r"C:\g");
    assert_eq!((ui.lit().as_deref(), answers.get()), (Some("d03"), under("d03")));
    ui.dropped(&answers, at);
    assert_eq!(copied_to(&disk), Path::new(r"C:\g\d03"));
}

#[gpui_kit::test]
fn files_dropped_on_a_folder_that_is_still_read_go_into_it_and_it_stays_shut(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = deep_disk();
    let mut ui = open(cx, &disk, r"C:\g");
    let answers = DropAnswers::default();
    let gate = disk.hold(r"C:\g\d03");
    let at = ui.row_at(3).center();
    ui.over(&answers, &HELD, at);
    held(&mut ui);
    ui.dropped(&answers, at);
    drop(gate);
    held(&mut ui);
    assert_eq!(copied_to(&disk), Path::new(r"C:\g\d03"));
    assert_eq!(ui.path(), r"C:\g");
}

#[gpui_kit::test]
fn files_that_pass_over_folders_have_none_of_them_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = deep_disk();
    let mut ui = open(cx, &disk, r"C:\g");
    let answers = DropAnswers::default();
    let rows = [3, 4, 5, 6].map(|row| ui.row_at(row).center());
    ui.over(&answers, &HELD, rows[0]);
    for at in rows {
        ui.moved(&answers, at);
        ui.visual.executor().advance_clock(Duration::from_millis(20));
    }
    let read = |name: &str| disk.listed().iter().any(|path| path.ends_with(name));
    assert_eq!(["d03", "d04", "d05", "d06"].map(read), [false; 4]);
    ui.visual.executor().advance_clock(Duration::from_millis(100));
    assert_eq!(["d05", "d06"].map(read), [false, true], "the one they rest on");
}

#[gpui_kit::test]
fn a_folder_that_cant_be_opened_loses_its_bar_and_is_tried_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = deep_disk();
    let mut ui = open(cx, &disk, r"C:\g");
    disk.fail_listing(r"C:\g\d03", explorer::ListKind::Other, "The device is not ready.");
    let answers = DropAnswers::default();
    let at = ui.row_at(3).center();
    ui.over(&answers, &HELD, at);
    assert!(ui.frame_of().opening.is_some());
    held(&mut ui);
    let tried = disk.listed().len();
    for _ in 0..2 {
        ui.moved(&answers, at);
        held(&mut ui);
    }
    assert_eq!(ui.frame_of().opening, None);
    assert_eq!(ui.lit().as_deref(), Some("d03"), "a drop still goes into it");
    assert_eq!((ui.path().as_str(), disk.listed().len()), (r"C:\g", tried));
}

#[gpui_kit::test]
fn held_files_go_on_into_folders_and_back_returns_when_the_drag_is_given_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = deep_disk();
    disk.folder(r"C:\g\d03\in04", vec![file(r"C:\g\d03\in04", "end.txt", 1, 0)]);
    let mut ui = open(cx, &disk, r"C:\g");
    let answers = DropAnswers::default();
    let (third, fourth) = (ui.row_at(3).center(), ui.row_at(4).center());
    ui.over(&answers, &HELD, third);
    held(&mut ui);
    // The pointer moves on: the row under it counts once a person can have seen it, and opens in its turn.
    ui.moved(&answers, fourth);
    assert_eq!(ui.lit(), None);
    held(&mut ui);
    assert_eq!(ui.lit().as_deref(), Some("in04"));
    held(&mut ui);
    assert_eq!(ui.path(), r"C:\g\d03\in04");
    ui.dispatch(&answers, DropEvent::Leave);
    held(&mut ui);
    assert_eq!(ui.path(), r"C:\g\d03\in04");
    for before in [r"C:\g\d03", r"C:\g"] {
        let back = ui.explorer.update(&mut ui.visual, Explorer::go_back);
        ui.visual.foreground_executor().block_test(back);
        assert_eq!(ui.path(), before);
    }
    assert_eq!(disk.ops().len(), 0);
}

#[gpui_kit::test]
fn a_folder_stays_shut_under_itself_and_under_files_that_go_by_or_scroll(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &deep_disk(), r"C:\g");
    let answers = DropAnswers::default();
    let (third, fourth) = (ui.row_at(3).center(), ui.row_at(4).center());
    // The folder that is dragged can't go into itself, and with others it takes those but stays shut.
    for dragged in [&[r"C:\g\d03"][..], &[r"C:\g\p00.png", r"C:\g\d03"]] {
        ui.over(&answers, dragged, third);
        held(&mut ui);
        assert_eq!((ui.path().as_str(), ui.frame_of().opening.is_some()), (r"C:\g", false));
    }
    // On to another folder before the time is over: the time starts again.
    ui.over(&answers, &HELD, third);
    let short = Duration::from_millis(300);
    for at in [fourth, third] {
        ui.visual.executor().advance_clock(short);
        ui.moved(&answers, at);
    }
    // And given up.
    ui.dispatch(&answers, DropEvent::Leave);
    held(&mut ui);
    assert_eq!(ui.path(), r"C:\g");
    // Where the list scrolls under them, no folder opens.
    let area = ui.area();
    ui.over(&answers, &HELD, point(area.center().x, area.bottom() - px(30.)));
    assert!(ui.after_frames(40) > 10.);
    assert_eq!(ui.path(), r"C:\g");
}

/// Bug: the dragged picture named the folder, and the files that were let go stayed where they were.
#[gpui_kit::test]
fn files_let_go_on_a_notice_go_into_the_folder_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = deep_disk();
    let mut ui = open(cx, &disk, r"C:\g");
    let answers = DropAnswers::default();
    ui.visual
        .update(|window, cx| window.push_notification(Notification::info("Moved 1 item"), cx));
    testing::settle_notifications(&mut ui.visual);
    let notice = testing::bounds_of(&mut ui.visual, "notification").center();
    let under_it = ui.drawn_at(notice).expect("a folder's row");
    assert_eq!(ui.over(&answers, &HELD, notice), under(&under_it));
    ui.dropped(&answers, notice);
    assert_eq!(copied_to(&disk), Path::new(r"C:\g").join(under_it));
}

/// Bug: the dragged picture named the folder under a dialog, where nothing can be dropped.
#[gpui_kit::test]
fn files_over_a_dialog_are_not_over_the_list_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &deep_disk(), r"C:\g");
    let answers = DropAnswers::default();
    let at = ui.area().center();
    let under_it = ui.drawn_at(at).expect("a folder's row");
    assert_eq!(ui.over(&answers, &HELD, at), under(&under_it));
    ui.visual
        .update(|window, cx| window.open_dialog(cx, |dialog, _, _| dialog));
    ui.frame();
    ui.moved(&answers, at);
    assert_eq!(answers.get(), Answer::Refuse);
    assert_eq!(ui.lit(), None);
    held(&mut ui);
    assert_eq!(ui.path(), r"C:\g", "nor does its folder open");
}

/// Held over the title that stays on top, files scroll the list up, and light no row that goes by under it. The folder
/// shown takes them.
#[gpui_kit::test]
fn files_held_over_the_title_on_top_scroll_up_and_light_nothing_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = deep_disk();
    let mut ui = open(cx, &disk, r"C:\g");
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.group_by = GroupBy::Kind));
    ui.frame();
    let answers = DropAnswers::default();
    let area = ui.area();
    ui.over(&answers, &HELD, point(area.center().x, area.bottom() - px(2.)));
    let before = ui.after_frames(20);
    let title = point(area.center().x, area.top() + px(16.));
    ui.moved(&answers, title);
    for _ in 0..5 {
        ui.after_frames(1);
        assert_eq!(ui.lit(), None);
        assert_eq!(answers.get(), under("g"));
    }
    assert!(ui.after_frames(0) < before - 5.);
    ui.dropped(&answers, title);
    assert_eq!(copied_to(&disk), Path::new(r"C:\g"));
}
