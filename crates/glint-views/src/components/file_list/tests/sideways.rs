//! A list that keeps all of its columns and scrolls sideways where they don't fit.

use super::super::sideways::reached;
use super::*;

/// The list with all its columns kept, in a window so `wide`.
fn kept(cx: &mut TestAppContext, wide: f32) -> Ui {
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.list.keep_columns = true));
    ui.visual.simulate_resize(size(px(wide), px(500.)));
    ui.frame();
    ui.frame();
    ui
}

/// Where the head of the column that sorts by `key` begins, from the start of the line, and how wide it is.
fn head(ui: &mut Ui, key: &str) -> (f32, f32) {
    let area = ui.area();
    let id = format!("file-list-sort-{key}");
    let head = ui.visual.update(|window, _| window.find(id).bounds());
    let begin = if i18n::is_rtl() {
        area.right() - head.right()
    } else {
        head.left() - area.left()
    };
    (f32::from(begin), f32::from(head.size.width))
}

fn past(ui: &Ui) -> f32 {
    ui.list.read_with(&ui.visual, |list, _| list.sideways.past())
}

/// How far the columns can go in the frame that is shown.
fn most(ui: &mut Ui) -> f32 {
    let across = ui.frame_of().across.expect("not all fit");
    f32::from(across.past + across.to_come())
}

/// The wheel turned over `at`, so many lines to each side, with `modifiers` held.
fn wheel(ui: &mut Ui, at: Point<Pixels>, lines: (f32, f32), modifiers: Modifiers) {
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        let event = ScrollEvent {
            position: at,
            delta: ScrollDelta::Lines(point(lines.0, lines.1)),
            modifiers,
            ..Default::default()
        };
        window.dispatch_event(event.to_platform_input(), cx);
    });
    ui.frame();
}

#[gpui_kit::test]
fn a_list_too_narrow_leaves_columns_out_until_they_are_kept(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.visual.simulate_resize(size(px(420.), px(500.)));
    ui.frame();
    ui.frame();
    assert!(!testing::has_id(&mut ui.visual, "file-list-sort-Type"));
    assert!(!testing::has_id(&mut ui.visual, "file-list-sideways"));
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.list.keep_columns = true));
    ui.frame();
    for key in ["Modified", "Type", "Size"] {
        assert!(
            testing::has_id(&mut ui.visual, SharedString::from(format!("file-list-sort-{key}"))),
            "{key}"
        );
    }
    assert!(testing::has_id(&mut ui.visual, "file-list-sideways"));
    // With room for all of them it is the list it always was.
    ui.visual.simulate_resize(size(px(1200.), px(500.)));
    ui.frame();
    ui.frame();
    assert_eq!(ui.frame_of().across, None);
    assert!(!testing::has_id(&mut ui.visual, "file-list-sideways"));
}

#[gpui_kit::test]
fn the_columns_go_past_the_names_which_stay(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = kept(cx, 420.);
    for is_mirrored in [false, true] {
        testing::set_rtl(is_mirrored);
        ui.list.update(&mut ui.visual, |list, cx| {
            list.sideways.to(0.);
            cx.notify();
        });
        ui.frame();
        let (name, date) = (head(&mut ui, "Name"), head(&mut ui, "Modified"));
        assert_eq!(date.1, 152., "as wide as in any list: 9.5rem");
        let at = ui.area().center();
        // The other way there is nothing.
        let on = if is_mirrored { 1. } else { -1. };
        wheel(&mut ui, at, (-on, 0.), shift());
        assert_eq!(past(&ui), 0.);
        wheel(&mut ui, at, (on * 3., 0.), shift());
        assert!((past(&ui) - 100.).abs() < 0.1, "{}", past(&ui));
        assert_eq!(head(&mut ui, "Name"), name, "mirrored: {is_mirrored}");
        assert!((head(&mut ui, "Modified").0 - (date.0 - 100.)).abs() < 1.);
        // Over the header too, and as far as there is something.
        let heading = testing::bounds_of(&mut ui.visual, "file-list-header").center();
        wheel(&mut ui, heading, (on * 90., 0.), Modifiers::default());
        let most = most(&mut ui);
        assert!(most > 100. && (past(&ui) - most).abs() < 0.1);
        let (size, wide) = (head(&mut ui, "Size"), f32::from(ui.area().size.width));
        assert!(
            (size.0 + size.1 - (wide - 12.)).abs() < 1.,
            "the last ends where it does in any list"
        );
        assert_eq!(ui.selected(), Vec::<String>::new());
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn left_and_right_go_from_column_to_column(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = kept(cx, 420.);
    ui.click(1);
    ui.focus();
    ui.press("right");
    assert!((past(&ui) - 164.).abs() < 0.1, "past the date: {}", past(&ui));
    ui.press("left");
    assert_eq!(past(&ui), 0.);
    ui.press("ctrl-right");
    assert!(past(&ui) > 100.);
    assert_eq!(ui.selected().len(), 1, "the selection stays");
    // The arrow is a group's first, and with Ctrl the columns' all the same.
    ui.press("ctrl-left");
    ui.explorer
        .update(&mut ui.visual, |e, cx| e.set_group(GroupBy::Kind, cx));
    ui.frame();
    ui.press("left");
    let folded = |ui: &mut Ui| {
        ui.frame_of()
            .rows
            .headers()
            .iter()
            .filter(|header| header.folded)
            .count()
    };
    assert_eq!((folded(&mut ui), past(&ui)), (1, 0.));
    ui.press("ctrl-right");
    assert!(folded(&mut ui) == 1 && past(&ui) > 100.);
}

#[gpui_kit::test]
fn an_edge_widens_the_column_that_ends_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = kept(cx, 500.);
    let [name, date, kind] = ["Name", "Modified", "Type"].map(|key| head(&mut ui, key));
    // The one before the type: the date is wider, the type goes on by as much and is as wide as it was.
    drag_edge(&mut ui, "type", 30.);
    assert_eq!(head(&mut ui, "Modified"), (date.0, date.1 + 30.));
    assert_eq!(head(&mut ui, "Type"), (kind.0 + 30., kind.1));
    let kept = ui.visual.update(|_, cx| state::settings(cx).columns.date);
    assert_eq!(kept, Some(182.));
    // The first is the names' own.
    drag_edge(&mut ui, "modified", -24.);
    assert_eq!(head(&mut ui, "Name"), (name.0, name.1 - 24.));
    assert_eq!(head(&mut ui, "Modified"), (date.0 - 24., date.1 + 30.));
    // And the last column has one at its end.
    ui.list.update(&mut ui.visual, |list, cx| {
        list.sideways.to(9000.);
        cx.notify();
    });
    ui.frame();
    let size = head(&mut ui, "Size").1;
    drag_edge(&mut ui, "end", -20.);
    assert_eq!(head(&mut ui, "Size").1, size - 20.);
}

#[gpui_kit::test]
fn a_row_is_hit_and_renamed_wherever_the_columns_are(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = kept(cx, 420.);
    ui.list.update(&mut ui.visual, |list, cx| {
        list.sideways.to(120.);
        cx.notify();
    });
    ui.frame();
    ui.click(1);
    assert_eq!(ui.selected(), ["alpha.txt"]);
    // The frame selects by where the pointer is, not by where the columns went.
    let area = ui.area();
    let from = point(area.right() - px(30.), area.top() + px(200.));
    ui.down(from);
    ui.drag_to(point(area.left() + px(200.), area.top() + px(48.)));
    ui.up(point(area.left() + px(200.), area.top() + px(48.)));
    assert_eq!(ui.selected(), ["alpha.txt", "berry.png", "beta.md"]);
    // The box is in the names' cell: nothing moves.
    let name = head(&mut ui, "Name");
    ui.begin_rename("C:\\x\\alpha.txt");
    ui.frame();
    assert_eq!((head(&mut ui, "Name"), past(&ui)), (name, 120.));
    ui.press("right");
    assert_eq!(past(&ui), 120., "the arrows are the box's");
    // That of a long name lies over the columns, which are where they were once it is gone.
    ui.visual.update(|window, cx| window.input(&"wide ".repeat(30), cx));
    ui.frame();
    let area = ui.area();
    let end = ui
        .visual
        .update(|window, _| window.find_by_label("New name").bounds().right());
    assert!(end > area.right() - px(30.), "{end:?} {area:?}");
    ui.press("escape");
    ui.settle_rename(None);
    assert_eq!((head(&mut ui, "Name"), past(&ui)), (name, 120.));
}

#[test]
fn a_box_reaches_over_as_many_columns_as_its_name_needs() {
    let after = [100., 50., 80.];
    let over = [90., 100., 101., 200., 201., 250., 251., 900.].map(|needs| reached(needs, 100., &after));
    assert_eq!(over, [0, 0, 1, 1, 2, 2, 3, 3]);
}
