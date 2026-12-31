//! The columns in another order: dragged by their heads, and moved by the header's menu.

use super::*;
use crate::components::file_list::pointer::DRAG_AFTER;
use crate::components::menus::Node;
use crate::explorer::Wider;
use glint_model::paths::RECENT;

/// The head of the column that sorts by `key`.
fn head(ui: &mut Ui, key: &str) -> Bounds<Pixels> {
    let id = format!("file-list-sort-{key}");
    ui.visual.update(|window, _| window.find(id).bounds())
}

/// The heads in sight, from the left.
fn heads(ui: &mut Ui) -> Vec<&'static str> {
    let mut heads: Vec<(Pixels, &str)> = ui.visual.update(|window, _| {
        let keys = ["Name", "Modified", "Taken", "Type", "Size"].into_iter();
        let in_sight = keys.filter_map(|key| {
            let head = window.try_find(format!("file-list-sort-{key}"))?;
            Some((head.bounds().left(), key))
        });
        in_sight.collect()
    });
    heads.sort_by_key(|(left, _)| *left);
    heads.into_iter().map(|(_, key)| key).collect()
}

/// All the columns of the folder, also those that are out of sight.
fn columns(ui: &Ui) -> Vec<ColumnId> {
    ui.explorer
        .read_with(&ui.visual, |e, _| e.active_tab().expect("a tab").columns.clone())
}

fn sort(ui: &Ui) -> (SortKey, bool) {
    let sort = ui
        .explorer
        .read_with(&ui.visual, |e, _| e.active_tab().expect("a tab").sort);
    (sort.key, sort.desc)
}

/// Drags the head of the column `from` onto that of `to`.
fn drag_head(ui: &mut Ui, from: &str, to: &str) {
    let [from, to] = [from, to].map(|key| head(ui, key).center());
    ui.visual.update(|window, cx| window.drag(from, to, cx));
    ui.frame();
}

/// Presses the head of `key` and begins to drag it.
fn take_head(ui: &mut Ui, key: &str) {
    let at = head(ui, key).center();
    ui.down(at);
    ui.drag_to(at + point(px(DRAG_AFTER + 1.), px(0.)));
}

/// Where the line is that shows where a column would land: how far from the left its middle is.
fn line(ui: &mut Ui) -> Option<Pixels> {
    ui.visual.update(|window, cx| {
        let scale = window.scale_factor();
        let (lit, wide) = (theme::tokens(cx).primary.into(), px(2.).scale(scale));
        let quads = window.painted_quads();
        let line = quads
            .iter()
            .find(|quad| quad.background == lit && quad.bounds.size.width == wide)?;
        Some(px(line.bounds.center().x / px(1.).scale(scale)))
    })
}

/// The middle of the room between two heads that are next to each other.
fn between(one: Bounds<Pixels>, other: Bounds<Pixels>) -> Pixels {
    let (left, right) = if one.left() < other.left() {
        (one, other)
    } else {
        (other, one)
    };
    (left.right() + right.left()) * 0.5
}

#[gpui_kit::test]
fn a_column_dragged_onto_another_takes_its_place_and_does_not_sort(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let sorted = sort(&ui);
    assert_eq!(heads(&mut ui), ["Name", "Modified", "Type", "Size"]);
    drag_head(&mut ui, "Size", "Modified");
    assert_eq!(heads(&mut ui), ["Name", "Size", "Modified", "Type"]);
    drag_head(&mut ui, "Modified", "Type");
    assert_eq!(heads(&mut ui), ["Name", "Size", "Type", "Modified"]);
    // The names stay first, and what is dropped on them comes right after them.
    drag_head(&mut ui, "Type", "Name");
    assert_eq!(heads(&mut ui), ["Name", "Type", "Size", "Modified"]);
    drag_head(&mut ui, "Name", "Size");
    assert_eq!(heads(&mut ui), ["Name", "Type", "Size", "Modified"]);
    assert_eq!(sort(&ui), sorted, "a drag is no click");
}

/// The whole of the header takes a column, not only the heads, and says where that would land. In the Arabic interface it
/// all runs the other way.
#[gpui_kit::test]
fn a_line_shows_where_a_dragged_column_would_land_all_along_the_header(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    for is_mirrored in [false, true] {
        testing::set_rtl(is_mirrored);
        ui.list.update(&mut ui.visual, |_, cx| cx.notify());
        ui.frame();
        let [name, date, kind, size] = ["Name", "Modified", "Type", "Size"].map(|key| head(&mut ui, key));
        // So far on towards the end of the line.
        let on = |at: Pixels, by: f32| if is_mirrored { at - px(by) } else { at + px(by) };
        let end = |head: Bounds<Pixels>| if is_mirrored { head.left() } else { head.right() };
        let y = name.center().y;
        let held = |ui: &mut Ui, x: Pixels| {
            ui.drag_to(point(x, y));
            line(ui)
        };
        take_head(&mut ui, "Modified");
        assert_eq!(held(&mut ui, date.center().x), None, "it stands there");
        assert_eq!(
            held(&mut ui, name.center().x),
            None,
            "nothing is before it but the names"
        );
        let after_kind = Some(between(kind, size));
        assert_eq!(held(&mut ui, kind.center().x), after_kind);
        // Between two heads it is the nearer one's place.
        assert_eq!(held(&mut ui, on(end(kind), 1.)), after_kind);
        let last = Some(on(end(size), 6.));
        assert_eq!(held(&mut ui, on(end(kind), 11.)), last);
        assert_eq!(held(&mut ui, size.center().x), last);
        assert_eq!(held(&mut ui, on(end(size), 8.)), last, "past the last one");
        // It is let go of below the header.
        let below = point(size.center().x, name.bottom() + px(60.));
        ui.drag_to(below);
        assert_eq!(line(&mut ui), None);
        ui.up(below);
        take_head(&mut ui, "Size");
        assert_eq!(held(&mut ui, kind.center().x), Some(between(date, kind)));
        assert_eq!(held(&mut ui, name.center().x), Some(between(name, date)));
        ui.up(below);
        assert_eq!(line(&mut ui), None);
        assert_eq!(columns(&ui), [ColumnId::Modified, ColumnId::Type, ColumnId::Size]);
    }
    drag_head(&mut ui, "Size", "Type");
    assert_eq!(heads(&mut ui), ["Type", "Size", "Modified", "Name"]);
    testing::set_rtl(false);
}

/// Those that a narrow list leaves out keep their places among the others.
#[gpui_kit::test]
fn in_a_narrow_list_a_column_goes_past_those_in_sight(cx: &mut TestAppContext) {
    use ColumnId::{Modified, Size, Taken, Type};
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    set_columns(&mut ui, vec![Modified, Taken, Type, Size]);
    ui.visual.simulate_resize(size(px(500.), px(700.)));
    ui.frame();
    assert_eq!(heads(&mut ui), ["Name", "Modified", "Size"]);
    drag_head(&mut ui, "Size", "Modified");
    assert_eq!(heads(&mut ui), ["Name", "Size", "Modified"]);
    assert_eq!(columns(&ui), [Size, Modified, Taken, Type]);
    drag_head(&mut ui, "Size", "Modified");
    assert_eq!(heads(&mut ui), ["Name", "Modified", "Size"]);
    assert_eq!(columns(&ui), [Modified, Size, Taken, Type]);
}

#[gpui_kit::test]
fn a_click_on_a_head_sorts_though_the_hand_slips(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let at = head(&mut ui, "Type").center();
    let slip = |ui: &mut Ui, by: f32| {
        let to = at + point(px(by), px(0.));
        ui.visual.update(|window, cx| window.drag(at, to, cx));
        ui.frame();
        sort(ui)
    };
    assert_eq!(slip(&mut ui, DRAG_AFTER), (SortKey::Type, false));
    assert_eq!(slip(&mut ui, -3.), (SortKey::Type, true));
    assert_eq!(slip(&mut ui, DRAG_AFTER + 1.), (SortKey::Type, true), "that is a drag");
    assert_eq!(heads(&mut ui), ["Name", "Modified", "Type", "Size"]);
}

/// The keyboard may be in the other pane, on another folder.
#[gpui_kit::test]
fn a_column_is_moved_in_the_pane_it_is_dragged_in(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    disk.folder("C:\\y", vec![file("C:\\y", "other.txt", 1, 1)]);
    let mut ui = open(cx, &disk, "C:\\x");
    ui.explorer.update(&mut ui.visual, Explorer::toggle_dual);
    let there = ui.explorer.update(&mut ui.visual, |e, cx| {
        e.navigate_task(Location::parse("C:\\y"), NavOptions::default(), cx)
    });
    ui.visual.foreground_executor().block_test(there);
    ui.frame();
    let panes = |ui: &Ui| {
        ui.explorer.read_with(&ui.visual, |e, _| {
            let first = |pane| e.pane_tab(pane).and_then(|tab| tab.columns.first().copied());
            (e.active_pane(), [0, 1].map(first))
        })
    };
    assert_eq!(panes(&ui), (1, [Some(ColumnId::Modified); 2]));
    drag_head(&mut ui, "Size", "Modified");
    assert_eq!(panes(&ui), (0, [Some(ColumnId::Size), Some(ColumnId::Modified)]));
}

/// What the list shows can change while a column is held: then that column isn't one of it.
#[gpui_kit::test]
fn a_column_that_is_held_stays_where_it_is_once_a_search_or_another_tab_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let usual = [ColumnId::Modified, ColumnId::Type, ColumnId::Size];
    let to = head(&mut ui, "Modified").center();
    take_head(&mut ui, "Size");
    ui.drag_to(to);
    assert!(line(&mut ui).is_some());
    let folder = Location::parse("C:\\x\\docs");
    ui.explorer
        .update(&mut ui.visual, |e, cx| e.show_in_new_tab(folder, cx));
    ui.frame();
    ui.drag_to(to + point(px(1.), px(0.)));
    assert_eq!(line(&mut ui), None);
    ui.up(to);
    assert_eq!((ui.path().as_str(), columns(&ui)), ("C:\\x\\docs", usual.to_vec()));

    take_head(&mut ui, "Size");
    ui.drag_to(to);
    let search = |e: &mut Explorer, cx: &mut Context<Explorer>| e.run_find("a", &Wider::default(), cx).detach();
    ui.explorer.update(&mut ui.visual, search);
    ui.frame();
    ui.up(to);
    ui.explorer.update(&mut ui.visual, Explorer::clear_find);
    ui.frame();
    assert_eq!(columns(&ui), usual);
}

/// The rows of the header's menu: a heading as "# Columns", and a menu with what is in it.
fn rows(ui: &mut Ui) -> Vec<String> {
    let menu = ui
        .list
        .read_with(&ui.visual, |list, _| list.header_menu_view().cloned());
    let menu = menu.expect("the header's menu is open");
    let nodes = menu.read_with(&ui.visual, |menu, _| menu.nodes().to_vec());
    let named = |node: &Node| match node {
        Node::Heading(name) => format!("# {name}"),
        Node::Item(entry) => entry.label.to_string(),
        Node::Menu { label, items, .. } => {
            let items: Vec<String> = items
                .iter()
                .filter_map(|item| match item {
                    Node::Item(entry) => Some(entry.label.to_string()),
                    _ => None,
                })
                .collect();
            format!("{label}: {}", items.join(", "))
        }
        _ => String::new(),
    };
    nodes.iter().map(named).collect()
}

/// The rows of the menu that a right-click on the head of `key` opens, down to the columns to choose from.
fn rows_of(ui: &mut Ui, key: &str) -> Vec<String> {
    let id = format!("file-list-sort-{key}");
    ui.visual.update(|window, cx| window.right_click(id, cx));
    ui.frame();
    let mut rows = rows(ui);
    ui.list.update(&mut ui.visual, FileList::close_header_menu);
    ui.frame();
    rows.truncate(rows.iter().position(|row| row == "# Columns").unwrap_or(rows.len()));
    rows
}

/// Opens the header's menu as the keyboard does, from the commands.
fn by_keyboard(ui: &mut Ui) {
    let list = ui.list.clone();
    ui.visual
        .update(|window, cx| list.update(cx, |list, cx| list.choose_columns(window, cx)));
    ui.frame();
}

#[gpui_kit::test]
fn the_menu_of_a_head_moves_its_column(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    assert_eq!(rows_of(&mut ui, "Name"), Vec::<String>::new());
    assert_eq!(rows_of(&mut ui, "Modified"), ["# Date modified", "Move right"]);
    assert_eq!(rows_of(&mut ui, "Type"), ["# Type", "Move left", "Move right"]);
    assert_eq!(rows_of(&mut ui, "Size"), ["# Size", "Move left"]);
    // The first one stands at the right in the Arabic interface.
    testing::set_rtl(true);
    let mirrored = rows_of(&mut ui, "Modified");
    testing::set_rtl(false);
    assert_eq!(mirrored, ["# Date modified", "Move left"]);
    ui.visual
        .update(|window, cx| window.right_click("file-list-sort-Size", cx));
    ui.frame();
    ui.choose_in_header_menu(&["Move left"]);
    assert_eq!(heads(&mut ui), ["Name", "Modified", "Size", "Type"]);
    // A list with one column has nowhere to put it.
    set_columns(&mut ui, vec![ColumnId::Size]);
    assert_eq!(rows_of(&mut ui, "Size"), Vec::<String>::new());
}

/// The date there is when each was last used, and the head says so.
#[gpui_kit::test]
fn the_menu_of_a_head_in_recent_has_the_name_that_the_head_has(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    disk.folder(RECENT, vec![file("C:\\x", "alpha.txt", 100, 0)]);
    let mut ui = open(cx, &disk, RECENT);
    assert_eq!(ui.role_of("Last used"), Some(Role::Button));
    let rows = rows_of(&mut ui, "Modified");
    assert_eq!(rows.first().map(String::as_str), Some("# Last used"));
}

#[gpui_kit::test]
fn the_menu_that_the_keyboard_opens_moves_any_column(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    by_keyboard(&mut ui);
    let ways = |ui: &mut Ui| -> Vec<String> { rows(ui).into_iter().filter(|row| row.starts_with("Move")).collect() };
    assert_eq!(
        ways(&mut ui),
        ["Move left: Type, Size", "Move right: Date modified, Type"]
    );
    ui.choose_in_header_menu(&["Move left", "Size"]);
    assert_eq!(heads(&mut ui), ["Name", "Modified", "Size", "Type"]);
}

/// The menu is drawn in the list, whose own Enter opens what is selected.
#[gpui_kit::test]
fn enter_and_space_choose_in_the_headers_menu_and_open_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.click(0);
    assert_eq!(ui.selected(), ["docs"]);
    by_keyboard(&mut ui);
    // From the end: Group by, Sort by, Move right, Move left. The second one in there is the size.
    for key in ["up", "up", "up", "up", "right", "down", "enter"] {
        ui.press(key);
    }
    assert_eq!(heads(&mut ui), ["Name", "Modified", "Size", "Type"]);
    // It opens on the first column. The next one is when a picture was taken.
    by_keyboard(&mut ui);
    for key in ["down", "space"] {
        ui.press(key);
    }
    let with_taken = FileListEvent::SetColumns {
        columns: vec![ColumnId::Modified, ColumnId::Taken, ColumnId::Size, ColumnId::Type],
    };
    assert_eq!(ui.events().last(), Some(&with_taken));
    assert_eq!(ui.path(), "C:\\x");
    // With the menu gone, Enter is the list's again.
    ui.press("enter");
    assert_eq!(ui.path(), "C:\\x\\docs");
}

/// They are the same for every search, and for the Recycle Bin.
#[gpui_kit::test]
fn the_columns_of_the_recycle_bin_and_of_a_search_are_not_moved(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut gone = file("C:\\$Recycle.Bin", "gone.txt", 5, 0);
    gone.attrs |= attr::RECYCLED;
    disk.folder("shell:RecycleBinFolder", vec![gone]);
    let mut ui = open(cx, &disk, "shell:RecycleBinFolder");
    let moves = |rows: Vec<String>| rows.iter().any(|row| row.starts_with("Move") || row.starts_with('#'));
    let stay = |ui: &mut Ui| {
        let before = heads(ui);
        assert!(before.ends_with(&["Size"]), "{before:?}");
        take_head(ui, "Size");
        let to = head(ui, "Name").center();
        ui.drag_to(to);
        assert_eq!(line(ui), None);
        ui.up(to);
        assert_eq!(heads(ui), before);
        assert!(!moves(rows_of(ui, "Size")));
        by_keyboard(ui);
        assert!(!moves(rows(ui)));
        ui.list.update(&mut ui.visual, FileList::close_header_menu);
        ui.frame();
    };
    stay(&mut ui);
    let folder = Location::parse("C:\\x");
    let there = ui.explorer.update(&mut ui.visual, |e, cx| {
        e.navigate_task(folder, NavOptions::default(), cx)
    });
    ui.visual.foreground_executor().block_test(there);
    let search = |e: &mut Explorer, cx: &mut Context<Explorer>| e.run_find("a", &Wider::default(), cx).detach();
    ui.explorer.update(&mut ui.visual, search);
    ui.frame();
    stay(&mut ui);
}
