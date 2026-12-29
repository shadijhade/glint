//! A drag that starts on an item, beside its name: it selects, where one from its icon or its name moves the item.

use super::*;

/// The names of what the drags since the last call took with them.
fn dragged() -> Vec<Vec<String>> {
    let names = |paths: &Vec<PathBuf>| paths.iter().map(|path| testing::name_of(path)).collect();
    started().iter().map(|(paths, _)| names(paths)).collect()
}

impl Ui {
    /// The empty end of row `i`'s name, and its size.
    fn beside(&mut self, i: usize) -> [Point<Pixels>; 2] {
        let y = self.row_at(i).center().y;
        self.visual.update(|window, _| {
            let name = window.find("file-list-sort-Name").bounds();
            let size = window.find("file-list-sort-Size").bounds();
            [point(name.right() - px(4.), y), point(size.center().x, y)]
        })
    }

    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.down(from);
        self.drag_to(to);
        self.up(to);
    }

    fn hold_keys(&mut self, keys: Modifiers) {
        self.visual.update(|window, cx| window.change_modifiers(keys, cx));
    }
}

#[gpui_kit::test]
fn a_drag_from_beside_a_name_selects_the_rows_it_crosses(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    started();
    let to = ui.row_at(2).center();
    for from in ui.beside(1) {
        ui.click(3);
        assert!(!testing::drags_out(&mut ui.visual, from));
        ui.down(from);
        // The press selects the item, as every press does, and nothing is drawn yet.
        assert_eq!(ui.selected(), ["alpha.txt"]);
        ui.drag_to(point(from.x + px(3.), from.y));
        ui.visual
            .update(|window, _| assert!(window.try_find("file-list-marquee").is_none()));
        ui.drag_to(to);
        ui.visual.update(|window, _| {
            let rect = window.find("file-list-marquee").bounds();
            assert_eq!((rect.top(), rect.bottom()), (from.y, to.y));
        });
        ui.up(to);
        assert_eq!(ui.selected(), ["alpha.txt", "berry.png"]);
        assert_eq!(ui.anchor().as_deref(), Some("alpha.txt"));
    }
    assert_eq!(dragged(), Vec::<Vec<String>>::new());
}

#[gpui_kit::test]
fn a_drag_from_the_icon_or_the_name_or_from_a_selected_item_moves_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    started();
    let (row, to) = (ui.row_at(1), ui.row_at(3).center());
    // The icon, the gap after it, and the name with the few pixels above it.
    for (x, y) in [(20., 0.), (34., 0.), (50., 0.), (50., -9.)] {
        ui.click(0);
        let from = point(row.left() + px(x), row.center().y + px(y));
        assert!(testing::drags_out(&mut ui.visual, from), "{x}, {y}");
        ui.drag(from, to);
        assert_eq!(dragged(), [["alpha.txt"]], "{x}, {y}");
    }
    // It is selected now, and so is the next one.
    ui.click_with(2, shift());
    for from in ui.beside(1) {
        assert!(testing::drags_out(&mut ui.visual, from));
        ui.drag(from, to);
        assert_eq!(dragged(), [["alpha.txt", "berry.png"]]);
        assert_eq!(ui.selected(), ["alpha.txt", "berry.png"]);
    }
}

#[gpui_kit::test]
fn ctrl_or_shift_adds_to_what_was_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    started();
    let [from, _] = ui.beside(2);
    let to = ui.row_at(3).center();
    for keys in [ctrl(), shift()] {
        ui.click(0);
        ui.hold_keys(keys);
        ui.drag(from, to);
        ui.hold_keys(Modifiers::default());
        assert_eq!(ui.selected(), ["docs", "berry.png", "beta.md"]);
    }
    assert_eq!(dragged(), Vec::<Vec<String>>::new());
}

#[gpui_kit::test]
fn a_click_beside_a_name_is_what_it_was_and_so_is_a_pens_or_a_fingers_drag(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    started();
    let [end, size] = ui.beside(1);
    ui.click(3);
    ui.down(end);
    ui.up(end);
    assert_eq!(ui.selected(), ["alpha.txt"]);
    ui.click(3);
    ui.list.update(&mut ui.visual, |list, _| list.by_hand = || true);
    ui.drag(size, point(size.x, size.y + px(40.)));
    assert_eq!(dragged(), [["alpha.txt"]]);
    // A press on a name that was over before it became a drag says nothing of the next press.
    ui.list.update(&mut ui.visual, |list, _| {
        list.by_hand = glint_win::input::by_pen_or_finger;
    });
    ui.click(3);
    let icon = point(ui.row_at(2).left() + px(20.), ui.row_at(2).center().y);
    ui.down(icon);
    ui.up(icon);
    let to = ui.row_at(2).center();
    ui.drag(end, to);
    assert_eq!(ui.selected(), ["alpha.txt", "berry.png"]);
    let [folder, _] = ui.beside(0);
    testing::press_at(&mut ui.visual, folder, 1);
    testing::press_at(&mut ui.visual, folder, 2);
    until(&mut ui, "the folder opened", |ui| ui.path() == "C:\\x\\docs");
}
