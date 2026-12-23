//! A pen's second tap on a name, which renames the item as in File Explorer, and what keeps one from doing so.

use super::*;

/// [`open`], with a pen in the hand.
fn open_with_pen(cx: &mut TestAppContext, disk: &FakeDisk, path: &str) -> Ui {
    let mut ui = open(cx, disk, path);
    ui.take_pen();
    ui
}

impl Ui {
    /// Every press from now on is a pen's.
    fn take_pen(&mut self) {
        self.list.update(&mut self.visual, |list, cx| {
            list.name_click.update(cx, |click, _| click.take_pen());
        });
    }

    /// A point on the name in row `i`.
    fn name_at(&mut self, i: usize) -> Point<Pixels> {
        let row = self.row_at(i);
        point(row.left() + px(50.), row.center().y)
    }

    /// The left button goes down and up again at `at`, as the `count`th click of a series.
    fn click_at(&mut self, at: Point<Pixels>, count: usize) {
        testing::press_at(&mut self.visual, at, count);
        self.frame();
    }

    /// The time for a double click is over.
    fn wait_out(&mut self) {
        let time = glint_win::input::double_click_time() + Duration::from_millis(50);
        self.visual.background_executor.advance_clock(time);
        self.frame();
    }

    /// A single click at `at`, with nothing done after it for a while.
    fn click_and_wait(&mut self, at: Point<Pixels>) {
        self.click_at(at, 1);
        self.wait_out();
    }

    /// Whether a tooltip comes once the pointer has rested at `at` for a while.
    fn has_a_tip(&mut self, at: Point<Pixels>) -> bool {
        // The caret of a text box comes and goes meanwhile.
        let blocks = |window: &mut Window, _: &mut App| {
            let quads = window.painted_quads();
            quads
                .iter()
                .filter(|quad| quad.bounds.size.width > px(6.).scale(1.))
                .count()
        };
        for at in [point(px(1.), px(1.)), at] {
            self.visual.simulate_mouse_move(at, None, Modifiers::none());
            self.frame();
        }
        let before = self.visual.update(blocks);
        self.visual.background_executor.advance_clock(Duration::from_secs(1));
        self.frame();
        self.visual.update(blocks) > before
    }

    fn renaming(&mut self) -> Option<String> {
        self.explorer.read_with(&self.visual, |e, _| {
            e.active_tab().and_then(|t| t.renaming.as_deref().map(testing::name_of))
        })
    }
}

#[gpui_kit::test]
fn a_mouses_second_click_on_a_name_renames_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let name = ui.name_at(1);
    for _ in 0..3 {
        ui.click_and_wait(name);
        assert_eq!((ui.selected(), ui.renaming()), (vec!["alpha.txt".to_string()], None));
    }
    // The mouse has selected the item, so the pen's first tap on the name is a second one.
    ui.take_pen();
    ui.click_and_wait(name);
    assert_eq!(ui.renaming().as_deref(), Some("alpha.txt"));
}

#[gpui_kit::test]
fn a_second_tap_on_a_name_opens_its_box_once_it_cant_be_a_double_tap(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_with_pen(cx, &small_disk(), "C:\\x");
    let name = ui.name_at(1);
    // The first tap selects the item, and nothing comes of it later.
    ui.click_and_wait(name);
    assert_eq!((ui.selected(), ui.renaming()), (vec!["alpha.txt".to_string()], None));
    ui.click_at(name, 1);
    assert_eq!(ui.renaming(), None, "it may be half of a double tap");
    ui.wait_out();
    assert_eq!(ui.renaming().as_deref(), Some("alpha.txt"));
    assert_eq!(ui.role_of("New name"), Some(Role::TextInput));
}

#[gpui_kit::test]
fn a_double_tap_on_a_name_opens_the_item_and_leaves_its_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_with_pen(cx, &small_disk(), "C:\\x");
    let name = ui.name_at(0);
    ui.click_and_wait(name);
    ui.click_at(name, 1);
    ui.click_at(name, 2);
    until(&mut ui, "the folder opened", |ui| ui.path() == "C:\\x\\docs");
    ui.wait_out();
    assert_eq!(ui.renaming(), None);
}

#[gpui_kit::test]
fn a_tap_beside_the_name_or_not_a_second_one_renames_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_with_pen(cx, &small_disk(), "C:\\x");
    let (row, name) = (ui.row_at(1), ui.name_at(1));
    ui.click_and_wait(name);
    // Its picture, and the row beyond its name.
    for beside in [point(row.left() + px(20.), row.center().y), row.center()] {
        ui.click_and_wait(beside);
        assert_eq!(ui.renaming(), None, "{beside:?}");
    }
    // With a key held, or the tap that brings the window to the front.
    let click = MouseDownEvent {
        position: name,
        button: MouseButton::Left,
        click_count: 1,
        ..MouseDownEvent::default()
    };
    let shift = MouseDownEvent {
        modifiers: Modifiers::shift(),
        ..click.clone()
    };
    let to_the_front = MouseDownEvent {
        first_mouse: true,
        ..click
    };
    for press in [shift, to_the_front] {
        ui.visual.simulate_event(press.clone());
        ui.up(name);
        ui.wait_out();
        assert_eq!((ui.selected().len(), ui.renaming()), (1, None), "{press:?}");
    }
    // The one that gives the list the keyboard. The next one renames.
    ui.visual.update(Window::blur);
    ui.click_and_wait(name);
    assert_eq!(ui.renaming(), None, "the keyboard was elsewhere");
    ui.click_and_wait(name);
    assert_eq!(ui.renaming().as_deref(), Some("alpha.txt"));
}

#[gpui_kit::test]
fn a_tap_on_the_name_of_one_of_several_selects_it_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_with_pen(cx, &small_disk(), "C:\\x");
    ui.click(1);
    ui.click_with(2, Modifiers::control());
    let name = ui.name_at(2);
    ui.click_and_wait(name);
    assert_eq!((ui.selected(), ui.renaming()), (vec!["berry.png".to_string()], None));
    ui.click_and_wait(name);
    assert_eq!(ui.renaming().as_deref(), Some("berry.png"));
}

#[gpui_kit::test]
fn a_names_tooltip_doesnt_come_over_its_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open_with_pen(cx, &small_disk(), "C:\\x");
    let name = ui.name_at(1);
    ui.click_and_wait(name);
    assert!(ui.has_a_tip(name));
    // The pen is still over the name when the box opens there.
    ui.click_and_wait(name);
    assert_eq!(ui.renaming().as_deref(), Some("alpha.txt"));
    assert!(!ui.has_a_tip(name));
}

/// Something a person does.
type Act = fn(&mut Ui);

#[gpui_kit::test]
fn anything_done_before_the_box_opens_keeps_it_shut(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = big_disk(60);
    let mut ui = open_with_pen(cx, &disk, "C:\\big");
    let name = ui.name_at(1);
    ui.click_and_wait(name);
    let chosen = ui.selected();
    let meanwhile: [(&str, Act); 5] = [
        ("a key", |ui| ui.press("f15")),
        ("a press of another button", |ui| {
            let at = ui.name_at(1);
            ui.visual.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
            ui.visual.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        }),
        ("the keyboard taken away", |ui| ui.visual.update(Window::blur)),
        ("another window in front", |ui| ui.visual.deactivate_window()),
        ("the list scrolled", |ui| {
            ui.list.read_with(&ui.visual, |list, _| {
                let state = list.scroll.0.borrow();
                state.base_handle.set_offset(point(px(0.), px(-8.)));
            });
        }),
    ];
    for (what, act) in meanwhile {
        ui.click_at(name, 1);
        act(&mut ui);
        ui.wait_out();
        assert_eq!((ui.selected(), ui.renaming()), (chosen.clone(), None), "{what}");
        // As it was, for the next one.
        ui.visual.update(|window, _| window.activate_window());
        ui.focus();
        ui.frame();
    }
    // A drag is no click.
    started();
    ui.down(name);
    ui.drag_to(point(name.x + px(20.), name.y));
    ui.up(name);
    ui.wait_out();
    assert_eq!((started().len(), ui.renaming()), (1, None));
}
