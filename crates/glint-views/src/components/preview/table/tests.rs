//! How cells, rows and columns are selected, and what is copied of them. (What the files are read as is in the tests of
//! the previews that share the table.)

use super::*;
use crate::testing::{self, by_id, clipboard_text, frames, press, table_of};
use glint_core::data_lens::ColumnKind;
use gpui_kit::test::{ElementSnapshot, TestQueryExt, TestWindowExt};
use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};
use std::ops::RangeInclusive;
use std::time::Duration;

/// A selection: its rows and its columns.
type Selected = Option<(RangeInclusive<usize>, RangeInclusive<usize>)>;

struct Opened {
    table: Entity<Table>,
    visual: VisualTestContext,
}

fn open(cx: &mut TestAppContext, read: TablePreview) -> Opened {
    cx.update(testing::init);
    let (visual, table) = testing::open_window(cx, |window, cx| {
        cx.new(|cx| {
            let mut table = Table::new("fruit.csv".into(), window, cx);
            table.show(read, window, cx);
            table
        })
    });
    let mut opened = Opened { table, visual };
    frames(&mut opened.visual);
    opened
}

/// Four rows, where a cell has what a spreadsheet reads as more than its text.
fn fruit() -> TablePreview {
    let columns = [
        ("name", ColumnKind::Text),
        ("count", ColumnKind::Number),
        ("note", ColumnKind::Text),
    ];
    table_of(
        "CSV",
        &columns,
        &[
            &["تفاح", "10", "red"],
            &["beta", "2", "say \"hi\"\nthere"],
            &["gamma", "300", ""],
            &["delta", "4", "a\tb"],
        ],
    )
}

/// As many rows as given, numbered from zero.
fn numbered(rows: usize) -> TablePreview {
    TablePreview {
        rows: (0..rows)
            .map(|row| vec![row.to_string(), format!("row {row}")])
            .collect(),
        ..table_of("CSV", &[("id", ColumnKind::Number), ("name", ColumnKind::Text)], &[])
    }
}

impl Opened {
    fn grid(&self) -> Entity<TableState<Grid>> {
        let grid = self.table.read_with(&self.visual, |table, _| table.grid.clone());
        grid.expect("a table is shown")
    }

    /// The middle of the element with this id.
    fn middle(&mut self, id: impl Into<ElementId>) -> Point<Pixels> {
        by_id(&mut self.visual, id).bounds().center()
    }

    fn cell(&mut self, row: usize, column: usize) -> Point<Pixels> {
        self.middle(format!("table-cell-{row}:{column}"))
    }

    fn row(&mut self, row: usize) -> Point<Pixels> {
        self.middle(("row-header", row))
    }

    fn column(&mut self, column: usize) -> Point<Pixels> {
        self.middle(("col-header", column))
    }

    /// Scrolls so far to the right and down.
    fn scroll_to(&mut self, at: Point<Pixels>) {
        self.grid().update(&mut self.visual, |grid, cx| {
            grid.horizontal_scroll_handle.set_offset(point(-at.x, px(0.)));
            grid.vertical_scroll_handle.set_offset(point(px(0.), -at.y));
            cx.notify();
        });
        frames(&mut self.visual);
    }

    fn click(&mut self, at: Point<Pixels>) {
        self.visual.simulate_click(at, Modifiers::none());
    }

    fn shift_click(&mut self, at: Point<Pixels>) {
        self.visual.simulate_click(at, Modifiers::shift());
    }

    fn right_click(&mut self, at: Point<Pixels>) {
        let none = Modifiers::none();
        self.visual.simulate_mouse_down(at, MouseButton::Right, none);
        self.visual.simulate_mouse_up(at, MouseButton::Right, none);
    }

    /// Goes there with the left button down.
    fn drag_to(&mut self, at: Point<Pixels>) {
        self.visual
            .simulate_mouse_move(at, MouseButton::Left, Modifiers::none());
    }

    /// Drags from the first of these places over the others, and lets go at the last.
    fn drag(&mut self, places: &[Point<Pixels>]) {
        let none = Modifiers::none();
        self.visual.simulate_mouse_down(places[0], MouseButton::Left, none);
        for &place in &places[1..] {
            self.drag_to(place);
        }
        self.visual
            .simulate_mouse_up(places[places.len() - 1], MouseButton::Left, none);
    }

    fn selected(&self) -> Selected {
        self.grid().read_with(&self.visual, TableState::selected_range)
    }

    /// What is on the clipboard after Ctrl+C.
    fn copied(&mut self) -> Option<String> {
        press(&mut self.visual, "ctrl-c");
        clipboard_text(&mut self.visual)
    }
}

#[gpui_kit::test]
fn cells_rows_and_columns_are_copied_as_a_spreadsheet_reads_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fruit = open(cx, fruit());
    // Under the last row, which gives the table the keyboard.
    let nowhere = fruit.cell(3, 0) + point(px(0.), px(200.));
    fruit.click(nowhere);
    assert_eq!((fruit.selected(), fruit.copied()), (None, None), "nothing is selected");

    let cell = fruit.cell(1, 2);
    fruit.click(cell);
    assert_eq!(fruit.selected(), Some((1..=1, 2..=2)));
    assert_eq!(
        fruit.copied().as_deref(),
        Some("say \"hi\"\nthere"),
        "a cell alone is its text as it is"
    );

    let row = fruit.row(1);
    fruit.click(row);
    assert_eq!(fruit.selected(), Some((1..=1, 0..=2)));
    assert_eq!(fruit.copied().as_deref(), Some("beta\t2\t\"say \"\"hi\"\"\nthere\""));

    let column = fruit.column(0);
    fruit.click(column);
    assert_eq!(fruit.selected(), Some((0..=3, 0..=0)));
    assert_eq!(
        fruit.copied().as_deref(),
        Some("name\r\nتفاح\r\nbeta\r\ngamma\r\ndelta"),
        "a whole column has its name"
    );

    let (first, last) = (fruit.cell(2, 1), fruit.cell(3, 2));
    fruit.click(first);
    fruit.shift_click(last);
    assert_eq!(fruit.selected(), Some((2..=3, 1..=2)));
    assert_eq!(fruit.copied().as_deref(), Some("300\t\r\n4\t\"a\tb\""));
}

/// A file that names no columns has letters over them, which aren't its own.
#[gpui_kit::test]
fn the_letters_over_columns_without_names_are_not_copied(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let unnamed = TablePreview {
        named: false,
        ..table_of("CSV", &[("A", ColumnKind::Text)], &[&["b"], &["a"]])
    };
    let mut table = open(cx, unnamed);
    let column = table.column(0);
    table.click(column);
    assert_eq!(table.copied().as_deref(), Some("b\r\na"));
}

#[gpui_kit::test]
fn shift_selects_from_where_the_selection_was_begun(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fruit = open(cx, fruit());
    let middle = fruit.cell(1, 1);
    fruit.click(middle);
    for (keys, selected) in [
        (&["shift-down", "shift-right"][..], (1..=2, 1..=2)),
        (&["shift-up", "shift-up"], (0..=1, 1..=2)),
        (&["shift-home"], (0..=1, 0..=1)),
        (&["shift-end", "shift-pagedown"], (1..=3, 1..=2)),
        // Without it, on from where the selection ends.
        (&["left"], (3..=3, 1..=1)),
        (&["down", "right", "right"], (3..=3, 2..=2)),
    ] {
        for key in keys {
            press(&mut fruit.visual, key);
        }
        assert_eq!(fruit.selected(), Some(selected), "{keys:?}");
    }

    let rows = [1, 3, 0].map(|row| fruit.row(row));
    fruit.click(rows[0]);
    fruit.shift_click(rows[1]);
    assert_eq!(fruit.selected(), Some((1..=3, 0..=2)));
    fruit.shift_click(rows[2]);
    assert_eq!(fruit.selected(), Some((0..=1, 0..=2)));
    press(&mut fruit.visual, "right");
    assert_eq!(fruit.selected(), Some((0..=0, 0..=0)), "the row's first cell");

    let columns = [2, 1].map(|column| fruit.column(column));
    fruit.click(columns[0]);
    fruit.shift_click(columns[1]);
    assert_eq!(fruit.selected(), Some((0..=3, 1..=2)));
    press(&mut fruit.visual, "down");
    assert_eq!(fruit.selected(), Some((0..=0, 1..=1)), "the column's first cell");

    // What is of another kind has no way from the one to the other.
    fruit.click(rows[1]);
    fruit.shift_click(middle);
    assert_eq!(fruit.selected(), Some((1..=1, 1..=1)));
    press(&mut fruit.visual, "escape");
    assert_eq!(fruit.selected(), None);
}

#[gpui_kit::test]
fn a_drag_selects_what_it_goes_over(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fruit = open(cx, fruit());
    let [first, second, third] = [(0, 0), (1, 2), (2, 1)].map(|(row, column)| fruit.cell(row, column));
    fruit.drag(&[first, second, third]);
    assert_eq!(fruit.selected(), Some((0..=2, 0..=1)));
    let along = fruit.cell(0, 2);
    fruit.drag(&[first, along]);
    assert_eq!(fruit.selected(), Some((0..=0, 0..=2)), "letting go selects no row");
    fruit.drag(&[first, along, first]);
    assert_eq!(fruit.selected(), Some((0..=0, 0..=0)), "and back");

    let rows = [0, 2].map(|row| fruit.row(row));
    fruit.drag(&[rows[0], second, rows[1]]);
    assert_eq!(
        fruit.selected(),
        Some((0..=2, 0..=2)),
        "whole rows, over their cells too"
    );

    // With Shift held, from where the selection was begun.
    fruit.click(third);
    let shift = Modifiers::shift();
    fruit.visual.simulate_mouse_down(first, MouseButton::Left, shift);
    fruit.drag_to(along);
    fruit.visual.simulate_mouse_up(along, MouseButton::Left, shift);
    assert_eq!(fruit.selected(), Some((0..=2, 1..=2)));
}

/// The button can come up over another window, when a dialog opened meanwhile.
#[gpui_kit::test]
fn a_drag_whose_end_was_not_heard_is_over(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fruit = open(cx, fruit());
    let [first, second, third] = [(0, 0), (1, 1), (2, 2)].map(|(row, column)| fruit.cell(row, column));
    let none = Modifiers::none();
    fruit.visual.simulate_mouse_down(first, MouseButton::Left, none);
    fruit.drag_to(second);
    fruit.visual.simulate_mouse_move(third, None, none);
    assert_eq!(fruit.selected(), Some((0..=1, 0..=1)));
    fruit.drag_to(third);
    assert_eq!(fruit.selected(), Some((0..=1, 0..=1)), "a drag of something else");
}

#[gpui_kit::test]
fn a_drag_past_an_edge_selects_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut table = open(cx, numbered(1000));
    table.visual.update(|window, _| window.activate_window());
    let tick = |table: &mut Opened, times: usize| {
        for _ in 0..times {
            table.visual.executor().advance_clock(Duration::from_millis(50));
            frames(&mut table.visual);
        }
    };
    let last = |table: &Opened| *table.selected().expect("cells are selected").0.end();
    let first_in_view = |table: &Opened| table.table.read_with(&table.visual, Table::first_in_view);

    let begun = table.cell(3, 0);
    table
        .visual
        .simulate_mouse_down(begun, MouseButton::Left, Modifiers::none());
    let below = table.visual.update(|window, _| window.viewport_size().height) + px(5.);
    table.drag_to(point(begun.x, below));
    tick(&mut table, 20);
    let near = last(&table);
    assert!((20..40).contains(&near), "a row each time: {near}");
    assert!(first_in_view(&table) > Some(0), "the rows follow");
    table.drag_to(point(begun.x, below + px(300.)));
    tick(&mut table, 5);
    assert!(last(&table) > near + 40, "the farther, the faster: {}", last(&table));
    assert_eq!(table.selected().map(|(rows, _)| *rows.start()), Some(3));

    // Over the top, and over the far end.
    table.drag_to(point(begun.x, px(-5000.)));
    tick(&mut table, 20);
    assert_eq!(table.selected(), Some((0..=3, 0..=0)));
    assert_eq!(first_in_view(&table), Some(0));
    let end = point(begun.x, below);
    table
        .visual
        .simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    tick(&mut table, 5);
    assert_eq!(table.selected(), Some((0..=3, 0..=0)), "it is over");
}

/// The menu that opens there is about what is selected.
#[gpui_kit::test]
fn the_right_button_selects_what_is_not_selected_yet(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fruit = open(cx, fruit());
    let [first, inside, last, outside] = [(0, 0), (1, 0), (1, 1), (2, 1)].map(|(row, column)| fruit.cell(row, column));
    fruit.right_click(outside);
    assert_eq!(fruit.selected(), Some((2..=2, 1..=1)));
    fruit.drag(&[first, last]);
    fruit.right_click(inside);
    assert_eq!(fruit.selected(), Some((0..=1, 0..=1)), "one of them");
    let (row, column) = (fruit.row(1), fruit.column(1));
    fruit.right_click(row);
    assert_eq!(fruit.selected(), Some((1..=1, 0..=2)), "only cells of the row were");
    fruit.right_click(last);
    assert_eq!(fruit.selected(), Some((1..=1, 0..=2)), "a cell of it");
    fruit.right_click(column);
    assert_eq!(fruit.selected(), Some((0..=3, 1..=1)));
    fruit.right_click(outside);
    assert_eq!(fruit.selected(), Some((0..=3, 1..=1)), "a cell of the column");
    let other = fruit.column(2);
    fruit.right_click(other);
    assert_eq!(fruit.selected(), Some((0..=3, 2..=2)));
}

#[gpui_kit::test]
fn everything_is_selected_without_going_anywhere(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut table = open(cx, numbered(200));
    let cell = table.cell(0, 0);
    table.click(cell);
    for key in ["pagedown", "pagedown", "ctrl-a"] {
        press(&mut table.visual, key);
        frames(&mut table.visual);
    }
    assert_eq!(table.selected(), Some((0..=199, 0..=1)));
    let first = table.table.read_with(&table.visual, Table::first_in_view);
    assert!(first > Some(0), "still where the rows were");
    let copied = table.copied().expect("all of it");
    let lines: Vec<_> = copied.split("\r\n").collect();
    assert_eq!((lines.len(), lines[0], lines[200]), (201, "id\tname", "199\trow 199"));
}

#[gpui_kit::test]
fn the_rows_are_copied_as_they_are_filtered_and_sorted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fruit = open(cx, fruit());
    let column = fruit.column(0);
    fruit.click(column);
    let mark = fruit.middle(("icon-sort", 1_usize));
    fruit.click(mark);
    frames(&mut fruit.visual);
    assert_eq!(fruit.selected(), None, "a press on the mark that sorts selects nothing");
    fruit.click(column);
    assert_eq!(
        fruit.copied().as_deref(),
        Some("name\r\ngamma\r\nتفاح\r\ndelta\r\nbeta")
    );

    let table = fruit.table.clone();
    table.update_in(&mut fruit.visual, |table, window, cx| {
        table.filter.update(cx, |filter, cx| {
            filter.focus(window, cx);
            filter.change_value("ta", window, cx);
        });
        // Typed, it would tell so itself.
        table.apply_filter(cx);
    });
    frames(&mut fruit.visual);
    assert_eq!(fruit.selected(), None, "other rows are there now");
    let row = fruit.row(0);
    fruit.click(row);
    assert_eq!(fruit.copied().as_deref(), Some("delta\t4\t\"a\tb\""));
}

#[gpui_kit::test]
fn a_screen_reader_hears_what_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fruit = open(cx, fruit());
    let [first, last] = [(0, 0), (1, 1)].map(|(row, column)| fruit.cell(row, column));
    fruit.drag(&[first, last]);
    // The names of what is selected, of this role.
    let selected = |fruit: &mut Opened, role: Role| {
        fruit.visual.update(|window, cx| {
            window.render_frame(cx);
            let elements = window
                .elements()
                .into_iter()
                .filter(|element| element.role() == Some(role));
            let selected = elements.filter(|element| element.selected() == Some(true));
            Vec::from_iter(selected.map(|element| element.label().unwrap_or_default().to_owned()))
        })
    };
    let mut cells = selected(&mut fruit, Role::GridCell);
    cells.sort();
    assert_eq!(cells, ["10", "2", "beta", "تفاح"]);
    assert_eq!(selected(&mut fruit, Role::Row).len(), 0);

    let row = fruit.row(2);
    fruit.click(row);
    assert_eq!(selected(&mut fruit, Role::Row).len(), 1);
    let mut cells = selected(&mut fruit, Role::GridCell);
    cells.sort();
    assert_eq!(cells, ["", "300", "gamma"]);

    let column = fruit.column(1);
    fruit.click(column);
    assert_eq!(selected(&mut fruit, Role::ColumnHeader), ["count"]);
    let numbers = fruit.visual.update(|window, _| {
        let headers = window
            .elements()
            .into_iter()
            .filter(|e| e.role() == Some(Role::RowHeader));
        Vec::from_iter(headers.filter_map(|header| header.label().map(str::to_owned)))
    });
    assert_eq!(numbers.len(), 4);
    assert!(
        ["1", "2", "3", "4"]
            .iter()
            .all(|number| numbers.iter().any(|n| n == number))
    );
}

/// The others would cost time on every frame of a scroll, and nobody sees them.
#[gpui_kit::test]
fn the_cells_in_view_are_drawn_and_no_others(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let rows = [&["cell"; 30][..]; 60];
    let mut table = open(cx, table_of("CSV", &[("name", ColumnKind::Text); 30], &rows));
    let one = table.cell(1, 1) - table.cell(0, 0);
    let end = table.grid().read_with(&table.visual, |grid, _| {
        point(
            grid.horizontal_scroll_handle.max_offset().x,
            grid.vertical_scroll_handle.max_offset().y,
        )
    });
    // Where a row ends at the edge of the view, and where the edges cut a row and a column.
    for cells_before_the_end in [1., 1.5] {
        table.scroll_to(end - one * cells_before_the_end);
        let (cells, view) = table.visual.update(|window, _| {
            let elements = window.elements();
            let of = |role: Role| {
                let of_it = elements.iter().filter(move |element| element.role() == Some(role));
                of_it.map(ElementSnapshot::bounds)
            };
            let names = of(Role::ColumnHeader).next().expect("the columns have names");
            let numbers = of(Role::RowHeader).next().expect("the rows have numbers");
            let all = Bounds::from_corners(point(numbers.right(), names.bottom()), window.viewport_size().into());
            (Vec::from_iter(of(Role::GridCell)), all)
        });
        assert!(cells.iter().all(|cell| cell.intersects(&view)), "{cells:?} in {view:?}");
        let drawn = cells.into_iter().reduce(|all, cell| all.union(&cell));
        let drawn = drawn.expect("there are cells");
        assert!(
            drawn.left() <= view.left() && drawn.top() <= view.top(),
            "{drawn:?} of {view:?}"
        );
        // A row ends in a line, and before a strip that is always empty.
        let end = view.bottom_right() - point(px(12.), px(1.));
        assert!(
            drawn.right() >= end.x && drawn.bottom() >= end.y,
            "{drawn:?} of {view:?}"
        );
    }
}

/// The same text is as wide as its letters are, whatever they are.
#[gpui_kit::test]
fn a_column_is_as_wide_as_its_cells_in_any_script(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let columns = [
        ("a", ColumnKind::Text),
        ("b", ColumnKind::Text),
        ("c", ColumnKind::Text),
    ];
    let table = open(
        cx,
        table_of(
            "CSV",
            &columns,
            &[&["twelve chars", "十二个字符的一段文字吧", "한국어 문장이 여기"]],
        ),
    );
    let widths = table.grid().read_with(&table.visual, |grid, _| {
        [0, 1, 2].map(|column| grid.col_width(column).expect("there are three"))
    });
    assert!(widths[1] > widths[0] + px(40.), "{widths:?}");
    assert!(widths[2] > widths[0], "{widths:?}");
}

/// A name is longer than the cells under it in many a table of numbers, and it is in a heavier font than they are.
#[gpui_kit::test]
fn a_column_begins_with_room_for_its_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let columns = [
        ("Owner", ColumnKind::Text),
        ("Planned", ColumnKind::Number),
        ("负责人姓名", ColumnKind::Text),
    ];
    let mut table = open(cx, table_of("CSV", &columns, &[&["Nova", "1", "王"]]));
    let widths = |table: &Opened| {
        let grid = table.grid();
        grid.read_with(&table.visual, |grid, _| {
            [0, 1, 2].map(|column| grid.col_width(column).expect("there are three"))
        })
    };
    let began = widths(&table);
    for column in 0..3 {
        table.grid().update_in(&mut table.visual, |grid, window, cx| {
            assert!(grid.fit_col(column, window, cx), "it can be resized");
        });
    }
    frames(&mut table.visual);
    // Fitted, a column is as wide as its name and the icons beside it need.
    for (began, needed) in began.into_iter().zip(widths(&table)) {
        assert!(began >= needed && began < needed + px(40.), "{began} for {needed}");
    }
}

/// A double-click on a column's end makes it as wide as it has to be, and no wider.
#[gpui_kit::test]
fn a_column_is_fitted_to_its_widest_cell(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let long = "a text that is a good deal longer than a column begins with room for";
    let columns = [
        ("long", ColumnKind::Text),
        ("a name longer than its cells", ColumnKind::Number),
    ];
    let mut table = open(cx, table_of("CSV", &columns, &[&["short", "1"], &[long, "2"]]));
    let width = |table: &Opened, column: usize| {
        let grid = table.grid();
        grid.read_with(&table.visual, |grid, _| grid.col_width(column).expect("it is there"))
    };
    let before = [width(&table, 0), width(&table, 1)];
    for column in [0, 1] {
        table.grid().update_in(&mut table.visual, |grid, window, cx| {
            assert!(grid.fit_col(column, window, cx), "it can be resized");
        });
    }
    frames(&mut table.visual);
    let after = [width(&table, 0), width(&table, 1)];
    assert!(after[0] > before[0] + px(100.), "{before:?} and then {after:?}");
    for (column, cell) in [(0, "table-cell-1:0"), (1, "table-cell-1:1")] {
        let drawn = by_id(&mut table.visual, cell).bounds().size.width;
        assert!((drawn - after[column]).abs() < px(1.5), "{cell}: {drawn}");
    }
    // As wide as the text and what is around it in its cell, and no wider.
    let whole = table.visual.update(|window, cx| {
        window.render_frame(cx);
        window.find("table-cell-1:0").bounds().size.width
    });
    let shaped = px(12. * 0.6 * 68.);
    assert!(whole > shaped && whole < shaped + px(40.), "{whole} for {shaped}");
}
