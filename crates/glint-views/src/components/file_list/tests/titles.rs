//! A grouped list's titles.

use super::*;
use std::path::Path;

/// Sixty folders, then sixty pictures, grouped by kind.
fn grouped(cx: &mut TestAppContext) -> Ui {
    let disk = FakeDisk::new();
    let folders = (0..60).map(|i| folder("C:\\g", &format!("d{i:02}")));
    let pictures = (0..60).map(|i| file("C:\\g", &format!("p{i:02}.png"), 1, 0));
    disk.folder("C:\\g", folders.chain(pictures).collect());
    let mut ui = open(cx, &disk, "C:\\g");
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.group_by = GroupBy::Kind));
    ui.frame();
    ui
}

impl Ui {
    /// Scrolls the list down by `rows` rows.
    fn scrolled_by(&mut self, rows: f32) {
        self.list.update(&mut self.visual, |list, cx| {
            let handle = list.scroll.0.borrow().base_handle.clone();
            handle.set_offset(point(px(0.), px(-32. * rows)));
            cx.notify();
        });
        self.frame();
    }

    /// How far the title on top is moved from the top of the list, up being less than nothing. None without one.
    fn title_moved(&mut self) -> Option<Pixels> {
        let top = self.area().top();
        testing::has_id(&mut self.visual, "file-group-on-top")
            .then(|| testing::bounds_of(&mut self.visual, "file-group-on-top").top() - top)
    }
}

#[gpui_kit::test]
fn a_groups_title_stays_on_top_until_the_next_one_pushes_it_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = grouped(cx);
    assert_eq!(ui.title_moved(), None, "every title is in its place");
    ui.scrolled_by(10.);
    assert_eq!(ui.title_moved(), Some(px(0.)));
    // The pictures' title is on line 61, half a line below the top now.
    ui.scrolled_by(60.5);
    assert_eq!(ui.title_moved(), Some(px(-16.)));
    ui.scrolled_by(62.);
    assert_eq!(ui.title_moved(), Some(px(0.)));
    let at = ui.area().origin + point(px(24.), px(20.));
    ui.down(at);
    ui.up(at);
    assert_eq!(ui.selected().len(), 60);
    assert!(
        ui.selected().iter().all(|name| name.starts_with('p')),
        "the pictures' title"
    );
}

#[gpui_kit::test]
fn a_press_on_the_title_on_top_never_reaches_the_row_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = grouped(cx);
    ui.scrolled_by(10.);
    let top = |ui: &Ui| ui.list.read_with(&ui.visual, |list, _| list.scroll_top());
    let words = ui.area().origin + point(px(24.), px(20.));
    ui.down(words);
    ui.up(words);
    assert_eq!(ui.selected().len(), 60, "the folders");
    assert!((top(&ui) - 320.).abs() < 0.5, "nothing moved: {}", top(&ui));
    // Beside the words it is the empty part of the list.
    let beside = ui.area().origin + point(px(400.), px(20.));
    ui.down(beside);
    ui.up(beside);
    assert_eq!(ui.selected(), Vec::<String>::new());
    let row = |ui: &mut Ui, at: Point<Pixels>| {
        let list = ui.list.clone();
        ui.visual.update(|window, cx| {
            let list = list.read(cx);
            list.row_at(&list.frame.rows, at, window)
        })
    };
    assert_eq!(row(&mut ui, beside), None, "nor does a drop");
    assert_eq!(row(&mut ui, beside + point(px(0.), px(32.))), Some(10));
}

#[gpui_kit::test]
fn a_row_brought_into_view_is_clear_of_the_title(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = grouped(cx);
    ui.scrolled_by(10.);
    ui.explorer.update(&mut ui.visual, |explorer, cx| {
        explorer.select_only(Some(Path::new("C:\\g\\d05")), cx);
    });
    ui.frame();
    assert_eq!(ui.row_at(5).top() - ui.area().top(), px(32.));
}
