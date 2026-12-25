//! How cells, rows and columns are selected, and what is copied of them. (What the files are read as is in the tests of
//! the previews that share the table.)

use super::*;
use crate::testing::{self, by_id, clipboard_text, frames, press, table_of};
use glint_core::data_lens::ColumnKind;
use glint_model::store::FontSize;
use gpui_kit::base::ScrollbarMode;
use gpui_kit::component::Theme;
use gpui_kit::test::{ElementSnapshot, TestQueryExt, TestWindowExt};
use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};
use std::ops::{Range, RangeInclusive};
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

/// As many rows as given, with one line, with four, with seven and with ten, and so on.
fn uneven(rows: usize) -> TablePreview {
    let lines = |row: usize| ["line"; 10][..=row % 4 * 3].join("\n");
    TablePreview {
        rows: (0..rows).map(|row| vec![row.to_string(), lines(row)]).collect(),
        ..numbered(0)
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

    /// How tall the first rows shown are.
    fn heights<const N: usize>(&mut self) -> [Pixels; N] {
        std::array::from_fn(|row| by_id(&mut self.visual, ("row", row)).bounds().size.height)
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

    /// Whether all of the row is in view.
    fn shows_whole(&mut self, row: usize) -> bool {
        let names = by_id(&mut self.visual, ("col-header", 0_usize)).bounds();
        let row = by_id(&mut self.visual, ("row", row)).bounds();
        let end = self.visual.update(|window, _| window.viewport_size().height);
        row.top() >= names.bottom() - px(1.) && row.bottom() <= end + px(1.)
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

    /// Shows what a search found in row `row` of the sheet: `words` at `first` in its line.
    fn show_found(&mut self, row: u32, first: Range<usize>, words: &str) {
        let found = SheetRow {
            sheet: "Sales".into(),
            row,
            first: Some(first),
            words: words.into(),
        };
        let table = self.table.clone();
        self.visual.update(|window, cx| {
            table.update(cx, |table, cx| table.show_found(Some(&found), window, cx));
        });
        frames(&mut self.visual);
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

/// A sheet of a hundred rows under its names, which are in its fourth row.
fn sheet() -> TablePreview {
    TablePreview {
        first: 5,
        ..numbered(100)
    }
}

#[gpui_kit::test]
fn what_a_search_found_is_selected_in_the_row_that_has_its_number(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut table = open(cx, sheet());
    let numbers = table.visual.update(|window, _| {
        let heads = window.find_all_by_role(Role::RowHeader);
        let numbers = heads.iter().filter_map(|head| head.label().map(str::to_owned));
        numbers.take(2).collect::<Vec<_>>()
    });
    assert_eq!(numbers, ["5", "6"]);

    // Row 65 is the sixty-first one: "60  row 60".
    table.show_found(65, 8..10, "60");
    assert_eq!(table.selected(), Some((60..=60, 1..=1)));
    assert!(table.shows_whole(60) && table.shows_whole(56) && table.shows_whole(64));
    let stands = table.row(60);
    table.show_found(67, 0..2, "62");
    assert_eq!(table.selected(), Some((62..=62, 0..=0)));
    assert_eq!(table.row(60), stands, "nothing moves for a row that is in view");

    // What is there has changed since.
    table.show_found(65, 8..10, "61");
    assert_eq!(table.selected(), Some((60..=60, 0..=1)));
    // A column's name, over the first row.
    table.show_found(4, 4..8, "name");
    assert_eq!(table.selected(), Some((0..=99, 1..=1)));
    // Of a row that isn't read nothing is selected, nor what was found before.
    for row in [1, 3, 105, 9000] {
        table.show_found(67, 0..2, "62");
        table.show_found(row, 0..1, "9");
        assert_eq!(table.selected(), None, "{row}");
    }
}

#[gpui_kit::test]
fn a_filter_that_hides_what_a_search_found_is_taken_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut table = open(cx, sheet());
    let view = table.table.clone();
    table.visual.update(|window, cx| {
        view.update(cx, |table, cx| {
            table
                .filter
                .update(cx, |filter, cx| filter.change_value("9", window, cx));
            table.apply_filter(cx);
        });
    });
    frames(&mut table.visual);
    let filter = |table: &Opened| {
        table
            .table
            .read_with(&table.visual, |table, cx| table.filter().read(cx).value().to_string())
    };
    // Of the rows with a 9 in them this is the second one, "19  row 19".
    table.show_found(24, 0..2, "19");
    assert_eq!((table.selected(), filter(&table)), (Some((1..=1, 0..=0)), "9".into()));
    table.show_found(85, 0..2, "80");
    assert_eq!(
        (table.selected(), filter(&table)),
        (Some((80..=80, 0..=0)), String::new())
    );
    assert!(table.shows_whole(80));
}

/// Only its beginning is drawn, and said.
#[gpui_kit::test]
fn a_long_cell_is_copied_whole(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let long = "long ".repeat(1000);
    let mut table = open(cx, table_of("CSV", &[("text", ColumnKind::Text)], &[&[&long]]));
    let cell = by_id(&mut table.visual, "table-cell-0:0");
    assert!(
        cell.label()
            .is_some_and(|label| label.len() < long.len() && label.ends_with('…'))
    );
    table.click(cell.bounds().center());
    assert_eq!(table.copied(), Some(long));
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

#[gpui_kit::test]
fn a_row_has_room_for_ten_lines_at_most(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let [two, ten, page] = [2, 10, 400].map(|lines| vec!["line"; lines].join("\r\n"));
    let rows: [&[&str]; 4] = [&["line"], &[&two], &[&ten], &[&page]];
    let mut table = open(cx, table_of("CSV", &[("text", ColumnKind::Text)], &rows));
    let [one, two, ten, page] = table.heights();
    assert!(two > one, "{two} for two lines, {one} for one");
    assert_eq!((ten, page), (one + (two - one) * 9., ten));
}

#[gpui_kit::test]
fn a_row_is_as_tall_where_it_is_sorted_to(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fruit = open(cx, fruit());
    let [one, two, ..] = fruit.heights::<4>();
    assert!(two > one, "{two} for two lines, {one} for one");
    let mark = fruit.middle(("icon-sort", 1_usize));
    fruit.click(mark);
    frames(&mut fruit.visual);
    assert_eq!(fruit.heights(), [one, one, one, two], "by the count, from 300 to 2");
}

/// The setting can be changed while the table is shown, and the window moved to a display of another scale. A row is
/// whole pixels of the display tall, or the rows would be drawn elsewhere than the table has them.
#[gpui_kit::test]
fn the_lines_of_a_row_are_taller_in_larger_text(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut fruit = open(cx, fruit());
    for scale in [1., 1.25, 1.5, 1.75] {
        fruit.visual.simulate_scale_factor_change(scale);
        let lines = [FontSize::Small, FontSize::Medium, FontSize::Large].map(|size| {
            fruit.visual.update(|window, cx| {
                crate::state::update(cx, |settings| settings.font_size = size);
                window.set_rem_size(theme::rem_size(cx));
            });
            frames(&mut fruit.visual);
            let [one, two] = fruit.heights().map(|height| f32::from(height) * scale);
            assert!((two - two.round()).abs() < 0.01, "{two} pixels at {scale}");
            two - one
        });
        assert!(
            lines.is_sorted_by(|smaller, larger| smaller < larger),
            "{lines:?} at {scale}"
        );
    }
}

/// A page is as many rows as are whole in view together, so none of them is passed over.
#[gpui_kit::test]
fn the_page_keys_pass_over_no_row_whatever_their_heights(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut table = open(cx, uneven(100));
    let first = table.cell(0, 0);
    table.click(first);
    let mut at = 0;
    for (key, end) in [("pagedown", 99), ("pageup", 0)] {
        while at != end {
            let before = at;
            press(&mut table.visual, key);
            frames(&mut table.visual);
            at = *table.selected().expect("a cell is selected").0.end();
            assert_ne!(at, before, "{key} goes on");
            let next = if at > before { before + 1 } else { before - 1 };
            for row in [next, at] {
                assert!(table.shows_whole(row), "{key} from row {before} to {at}: row {row}");
            }
        }
    }
}

/// What the page keys do in the file list, beside which the preview is.
#[gpui_kit::test]
fn rows_of_different_heights_are_paged_to_their_end_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut table = open(cx, uneven(100));
    let mut pages = |page: Page| {
        let moves = |_: &usize| {
            let moved = table.table.update(&mut table.visual, |table, cx| table.page(page, cx));
            frames(&mut table.visual);
            moved
        };
        let pages = (0..100).take_while(moves).count();
        let first_in_view = table.table.read_with(&table.visual, Table::first_in_view);
        (
            pages,
            first_in_view,
            table.shows_whole(if page == Page::Down { 99 } else { 0 }),
        )
    };
    let (down, first, at_end) = pages(Page::Down);
    assert!(down > 5 && first > Some(80) && at_end, "{down} pages to {first:?}");
    assert_eq!(pages(Page::Up), (down, Some(0), true));
}

/// A row of ten lines is taller than a small pane.
#[gpui_kit::test]
fn a_key_begins_in_the_one_row_in_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut table = open(cx, uneven(20));
    let [before @ .., tall] = table.heights::<4>();
    let names = by_id(&mut table.visual, ("col-header", 0_usize)).bounds();
    table.visual.simulate_resize(size(px(600.), names.bottom() + tall / 2.));
    let above = before.into_iter().fold(tall / 4., |above, height| above + height);
    table.scroll_to(point(px(0.), above));
    let column = table.column(1);
    table.click(column);
    press(&mut table.visual, "down");
    assert_eq!(table.selected(), Some((3..=3, 1..=1)));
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

/// Bug: a long text was cut after 40 letters, with half of the window empty beside it.
#[gpui_kit::test]
fn a_column_that_cuts_its_cells_takes_the_room_that_the_others_leave(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let columns = [
        ("id", ColumnKind::Number),
        ("title", ColumnKind::Text),
        ("note", ColumnKind::Text),
    ];
    let long = "a note that goes on and on ".repeat(6);
    let mut table = open(cx, table_of("CSV", &columns, &[&["1", "short", &long]]));
    let widths = |table: &mut Opened, window: f32| {
        table.visual.simulate_resize(size(px(window), px(400.)));
        frames(&mut table.visual);
        table.grid().read_with(&table.visual, |grid, _| {
            [0, 1, 2].map(|column| grid.col_width(column).expect("there are three"))
        })
    };
    let narrow = widths(&mut table, 300.);
    assert_eq!(narrow[2], px(256.), "the rows can be scrolled there");
    for window in [700., 900.] {
        let now = widths(&mut table, window);
        assert_eq!(now[..2], narrow[..2], "nothing is cut in these");
        // The numbers of the rows are before them, and an empty strip is behind them.
        let end = now.into_iter().sum::<Pixels>() + px(44. + 12.);
        assert!(end <= px(window) && end > px(window - 2.), "{now:?} in {window}");
    }
    // It takes no more than it needs.
    let whole = widths(&mut table, 4000.);
    assert!(whole[2] > px(1000.) && whole[2] < px(1200.), "{whole:?}");
    // Once somebody has made one wider or narrower, they stay as they are.
    table.grid().update_in(&mut table.visual, |grid, window, cx| {
        assert!(grid.fit_col(1, window, cx), "it can be resized");
    });
    let chosen = widths(&mut table, 900.);
    assert_eq!(chosen[2], whole[2]);
    assert_eq!(widths(&mut table, 300.), chosen);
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
    // With no room to spare, the columns are as wide as they begin.
    table.visual.simulate_resize(size(px(500.), px(400.)));
    frames(&mut table.visual);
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
    // Fitted, they stay as they are, with room beside them too.
    table.visual.simulate_resize(size(px(1000.), px(400.)));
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

/// The strip for the scrollbar is before the numbers of the rows in Arabic, for the names of the columns as well.
#[gpui_kit::test]
fn a_table_makes_room_for_a_scrollbar_at_the_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut table = open(cx, numbered(400));
    table
        .visual
        .update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
    table.visual.simulate_resize(size(px(320.), px(400.)));
    frames(&mut table.visual);
    let places = |table: &mut Opened| {
        let area = by_id(&mut table.visual, "table-inner").bounds();
        let mut left = |id: ElementId| by_id(&mut table.visual, id).bounds().left() - area.left();
        let number = left(("row-header", 0_usize).into());
        let name = left(("col-header", 1_usize).into());
        (area, number, name, left("table-cell-0:1".into()))
    };
    let (_, number, name, cell) = places(&mut table);
    assert_eq!((number, name), (px(0.), cell));
    testing::mirror(&mut table.visual, true);
    frames(&mut table.visual);
    let (area, number, name_beside, cell_beside) = places(&mut table);
    assert_eq!(
        (number, name_beside, cell_beside),
        (px(12.), name + px(12.), cell + px(12.))
    );
    testing::press_at(&mut table.visual, testing::on_scrollbar(area, area.size.height / 2.), 1);
    let offset = |table: &Opened| {
        table.grid().read_with(&table.visual, |grid, _| {
            (
                grid.horizontal_scroll_handle.offset().x,
                grid.vertical_scroll_handle.offset().y,
            )
        })
    };
    let down = offset(&table);
    assert!(down.1 < px(-1000.), "{down:?}");
    testing::set_rtl(false);
}

/// Bug: the numbers of the rows counted as room for the columns, so that the last of them stayed out of reach.
#[gpui_kit::test]
fn the_bar_below_a_table_goes_to_the_end_of_its_columns(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let columns = ["a", "b", "c", "d", "e", "f", "g", "h"].map(|name| (name, ColumnKind::Text));
    let row: &[&str] = &["one", "two", "three", "four", "five", "six", "seven", "eight"];
    let mut table = open(cx, table_of("CSV", &columns, &[row; 400]));
    table
        .visual
        .update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
    table.visual.simulate_resize(size(px(320.), px(400.)));
    for rtl in [false, true] {
        testing::mirror(&mut table.visual, rtl);
        table.grid().update(&mut table.visual, |grid, cx| {
            grid.horizontal_scroll_handle.set_offset(Point::default());
            cx.notify();
        });
        frames(&mut table.visual);
        let area = by_id(&mut table.visual, "table-inner").bounds();
        // On its track, before the corner that is the other bar's in English.
        let end = area.bottom_right() - point(px(18.), px(5.));
        testing::press_at(&mut table.visual, end, 1);
        frames(&mut table.visual);
        let (at, most) = table.grid().read_with(&table.visual, |grid, _| {
            let handle = &grid.horizontal_scroll_handle;
            (-handle.offset().x, handle.max_offset().x)
        });
        // The names of the columns are set on whole pixels, and the cells under them are not.
        assert!(
            most > px(100.) && most - at < px(2.),
            "mirrored: {rtl}, {at:?} of {most:?}"
        );
        let last = by_id(&mut table.visual, "table-cell-0:7").bounds();
        assert!(
            last.right() <= area.right() + px(1.),
            "mirrored: {rtl}, {last:?} in {area:?}"
        );
    }
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn a_column_is_fitted_when_both_clicks_were_on_its_end(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let columns = ["a", "b"].map(|name| (name, ColumnKind::Text));
    let long = "a text that is a good deal longer than a column begins with room for";
    let mut table = open(cx, table_of("CSV", &columns, &[&[long, "2"]]));
    table.visual.simulate_resize(size(px(320.), px(400.)));
    frames(&mut table.visual);
    let width = |table: &Opened| {
        let grid = table.grid();
        grid.read_with(&table.visual, |grid, _| grid.col_width(0).expect("it is there"))
    };
    let began = width(&table);
    let name = by_id(&mut table.visual, ("col-header", 0_usize)).bounds();
    let end = point(name.right() - px(1.), name.center().y);
    testing::second_click_at(&mut table.visual, end);
    frames(&mut table.visual);
    assert_eq!(width(&table), began, "its end had one click");
    for count in 1..=2 {
        testing::press_at(&mut table.visual, end, count);
    }
    frames(&mut table.visual);
    assert!(width(&table) > began + px(100.), "{began} and then {}", width(&table));
}

/// The lines of a cell are under one another, so they need no more than the widest of them does alone.
#[gpui_kit::test]
fn a_column_is_as_wide_as_the_widest_line_in_its_cells(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let columns = ["a", "b"].map(|name| (name, ColumnKind::Text));
    let rows: [&[&str]; 2] = [
        &["a line of this width", "two\na line of this width\nlines"],
        &["one line", "and one"],
    ];
    let mut table = open(cx, table_of("CSV", &columns, &rows));
    let widths = |table: &Opened| {
        table.grid().read_with(&table.visual, |grid, _| {
            [0, 1].map(|column| grid.col_width(column).expect("there are two"))
        })
    };
    let began = widths(&table);
    assert_eq!(began[0], began[1]);
    for column in [0, 1] {
        table.grid().update_in(&mut table.visual, |grid, window, cx| {
            assert!(grid.fit_col(column, window, cx), "it can be resized");
        });
    }
    let fitted = widths(&table);
    assert_eq!(fitted[0], fitted[1]);
    assert!(fitted[0] > px(100.), "{fitted:?}");
}
