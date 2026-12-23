//! The better names beside the rename box: when they come and go, and how one gets into the box and onto the item.

use super::*;
use glint_model::better_names::{Origin, Told};
use gpui_kit::accesskit::Live;

/// `C:\x` with a scan that has a title, among files whose names nothing is wrong with.
fn a_scan_that_has_a_title() -> FakeDisk {
    let disk = FakeDisk::new();
    let files = (0..12)
        .map(|n| format!("page {n:02}.txt"))
        .chain(["scan_01.pdf".into()]);
    disk.folder("C:\\x", files.map(|name| file("C:\\x", &name, 100, 0)).collect());
    let names = vec![("The plan".into(), Origin::Text)];
    disk.on_told("C:\\x\\scan_01.pdf", Told { names, taken: None });
    disk
}

impl Ui {
    /// The names offered, with what each was made from.
    fn offered(&mut self) -> Vec<(String, String)> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let rows = (0..4).map_while(|at: usize| window.try_find(("rename-idea", at)));
            rows.map(|row| {
                let text = |text: Option<&str>| text.unwrap_or_default().to_owned();
                (text(row.label()), text(row.description()))
            })
            .collect()
        })
    }

    /// The person looks at the box for a moment.
    fn wait_for_ideas(&mut self) {
        self.visual
            .background_executor
            .advance_clock(Duration::from_millis(250));
        self.frame();
    }

    fn bounds_of(&mut self, id: impl Into<ElementId>) -> Bounds<Pixels> {
        let id = id.into();
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.find(id).bounds()
        })
    }
}

#[gpui_kit::test]
fn the_arrows_put_better_names_in_the_box_and_enter_takes_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = a_scan_that_has_a_title();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.begin_rename("C:\\x\\scan_01.pdf");
    assert_eq!(ui.offered(), [], "not at once");
    ui.wait_for_ideas();
    let of = |name: &str, origin: &str| (name.to_owned(), origin.to_owned());
    assert_eq!(
        ui.offered(),
        [of("The plan.pdf", "From its text"), of("scan 01.pdf", "Tidied up")]
    );
    for (key, name) in [
        ("up", "scan_01.pdf"),
        ("down", "The plan.pdf"),
        ("down", "scan 01.pdf"),
        ("down", "scan 01.pdf"),
        ("up", "The plan.pdf"),
        ("up", "scan_01.pdf"),
        ("down", "The plan.pdf"),
    ] {
        ui.press(key);
        assert_eq!(ui.box_text().as_deref(), Some(name), "after {key}");
        assert_eq!(ui.offered().len(), 2, "they stay while one is looked for");
    }
    let chosen = |ui: &mut Ui, at: usize| {
        ui.visual.update(|window, _| {
            let row = window.find(("rename-idea", at));
            (row.selected(), row.live())
        })
    };
    assert_eq!(
        chosen(&mut ui, 0),
        (Some(true), Some(Live::Polite)),
        "a screen reader says it"
    );
    assert_eq!(chosen(&mut ui, 1), (Some(false), None));
    // It is selected without its extension, as a name is when the box opens.
    ui.visual.update(|window, cx| window.input("Our plan", cx));
    assert_eq!(ui.box_text().as_deref(), Some("Our plan.pdf"));
    assert_eq!(ui.offered(), [], "another name is being typed");
    ui.press("enter");
    ui.wait_for_row("Our plan.pdf");
    assert_eq!(renames(&disk), [renamed("C:\\x\\scan_01.pdf", "Our plan.pdf")]);
}

#[gpui_kit::test]
fn a_click_on_a_better_name_takes_it_at_once_and_only_once(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = a_scan_that_has_a_title();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.begin_rename("C:\\x\\scan_01.pdf");
    ui.wait_for_ideas();
    ui.visual.update(|window, cx| window.click(("rename-idea", 0usize), cx));
    ui.wait_for_row("The plan.pdf");
    ui.settle_rename(None);
    assert_eq!(renames(&disk), [renamed("C:\\x\\scan_01.pdf", "The plan.pdf")]);
    assert_eq!(ui.offered(), []);
}

#[gpui_kit::test]
fn a_press_beside_a_better_name_leaves_the_keyboard_in_the_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &a_scan_that_has_a_title(), "C:\\x");
    ui.begin_rename("C:\\x\\scan_01.pdf");
    ui.wait_for_ideas();
    let edge = ui.bounds_of("rename-ideas").origin + point(px(2.), px(2.));
    testing::press_at(&mut ui.visual, edge, 1);
    ui.frame();
    assert_eq!(ui.offered().len(), 2);
    ui.visual.update(|window, cx| window.input("my", cx));
    assert_eq!(ui.box_text().as_deref(), Some("my.pdf"));
}

#[gpui_kit::test]
fn typing_at_once_keeps_the_better_names_away_and_leaves_the_arrows_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &a_scan_that_has_a_title(), "C:\\x");
    ui.begin_rename("C:\\x\\scan_01.pdf");
    ui.visual.update(|window, cx| window.input("my", cx));
    ui.wait_for_ideas();
    assert_eq!(ui.offered(), []);
    ui.press("down");
    assert_eq!(ui.box_text().as_deref(), Some("my.pdf"));
    // Nor are there any for a name that is right, of a file that says nothing of itself.
    ui.press("escape");
    ui.settle_rename(None);
    ui.begin_rename("C:\\x\\page 01.txt");
    ui.wait_for_ideas();
    assert_eq!(ui.offered(), []);
}

#[gpui_kit::test]
fn the_better_names_begin_where_the_box_does_and_are_over_it_at_the_windows_end(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for rtl in [false, true] {
        testing::set_rtl(rtl);
        let mut ui = open(cx, &a_scan_that_has_a_title(), "C:\\x");
        ui.begin_rename("C:\\x\\scan_01.pdf");
        ui.wait_for_ideas();
        let name = |ui: &mut Ui| ui.visual.update(|window, _| window.find_by_label("New name").bounds());
        let (of_box, list) = (name(&mut ui), ui.bounds_of("rename-ideas"));
        let starts = |bounds: Bounds<Pixels>| if rtl { bounds.right() } else { bounds.left() };
        // What is written in the box begins a little further in.
        assert!((starts(list) - starts(of_box)).abs() < px(16.), "{list:?} {of_box:?}");
        assert!(list.top() >= of_box.bottom(), "{list:?} {of_box:?}");
        // The window ends right below the row.
        let size = ui.visual.update(|window, _| window.viewport_size());
        ui.visual
            .simulate_resize(gpui_kit::size(size.width, of_box.bottom() + px(20.)));
        ui.frame();
        let (of_box, list) = (name(&mut ui), ui.bounds_of("rename-ideas"));
        assert!(
            list.bottom() <= of_box.top() && list.top() >= px(0.),
            "{list:?} {of_box:?}"
        );
    }
    testing::set_rtl(false);
}
