//! A table on a plugin's page. Its rows are sorted by a press on a column's name, and are known to the plugin by their
//! places in the table as it gave it. Those that belong together stay so, under a head of their own.

use super::Did;
use crate::components::cursor::menu_under;
use crate::components::letters::Widths;
use crate::kit::prelude::*;
use crate::kit::{one_line, page_scroll, spoken};
use crate::plugins::draw::{is_at_its_end, on_a_line};
use crate::{i18n, t, theme};
use glint_model::format::format_count;
use glint_model::num::{nearest_f32, usize_from_u64};
use glint_model::plugins::page::{self, Line, Need, Ticks, follows, shared};
use glint_model::plugins::value::{Kind, Value};
use glint_model::text::without_tabs;
use gpui_kit::base::actions::Cancel;
use gpui_kit::component::table::TableEvent;
use std::sync::Arc;

/// The most letters of a column's name that it has room for, and of what is in it, where there is that much room.
const MOST_LETTERS: usize = 40;
const LONGEST: usize = 160;

/// How wide a column is at least, and at most before the others have what they need, in rems.
const NARROWEST: f32 = 3.;
const FIRST: f32 = 20.;

/// How wide a column with long texts is at least that makes room for the others, in rems.
const STILL: f32 = 10.;

/// How wide the boxes to tick are, in rems.
const BOXES: f32 = 2.25;

/// The rows that are looked at for how wide a column is.
const LOOKED_AT: usize = 200;

/// The fewest rows in sight, where there are so many.
const FEWEST: f32 = 6.;

/// How wide a column can be at least where not all have room, in rems.
const LEAST_HALF: f32 = 8.;

/// How tall a row is. The kit's tables have rows of the same height whatever size the text is.
const ROW: Pixels = px(30.);

/// How thick the kit's bars are that a table scrolls by. It has as much room after the last column.
const BAR: Pixels = px(12.);

/// How tall the line is that says how many rows or tiles there are, in rems.
pub(super) const COUNTS: f32 = 1.25;

/// The table of a block.
pub(super) struct Rows {
    grid: Entity<TableState<Grid>>,
    /// The line that was selected last.
    selected: usize,
    _heard: Subscription,
}

impl EventEmitter<Did> for Rows {}

impl Rows {
    pub(super) fn new(table: Arc<page::Table>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let grid = Grid::new(table, cx);
        let grid = cx.new(|cx| {
            let mut grid = TableState::new(grid, window, cx)
                .row_selectable(true)
                .col_selectable(false)
                .col_movable(false)
                .loop_selection(false);
            select_picked(&mut grid, cx);
            grid
        });
        let heard = cx.subscribe(&grid, |rows, _, event: &TableEvent, cx| match event {
            TableEvent::DoubleClickedRow(line) => rows.open(*line, cx),
            TableEvent::SelectRow(line) => rows.selects(*line, cx),
            _ => {}
        });
        // The boxes and the rows are in the table, and what the person does with them is said by this view.
        cx.observe(&grid, |rows, _, cx| rows.says(cx)).detach();
        Self {
            grid,
            selected: 0,
            _heard: heard,
        }
    }

    /// Has `table` for the one before. With the same columns it stays sorted, and they are as wide or wider, where there is
    /// more in them now. The ticks go with their rows, as does the keyboard.
    pub(super) fn take(&mut self, table: Arc<page::Table>, is_waited: bool, cx: &mut Context<Self>) {
        self.grid.update(cx, |grid, cx| {
            if *grid.delegate().table == *table {
                return;
            }
            let (widths, selected) = (widths_now(grid), grid.selected_row());
            let has_same_columns = grid.delegate().table.has_columns_of(&table);
            let selected = grid.delegate_mut().take(table, is_waited, widths, selected, cx);
            grid.refresh(cx);
            if has_same_columns {
                select(grid, selected, cx);
            } else {
                select_picked(grid, cx);
            }
            cx.notify();
        });
        cx.notify();
    }

    /// Is sorted and as wide as `other`, which has the same columns.
    pub(super) fn begins_as(&mut self, other: &Entity<Self>, cx: &mut Context<Self>) {
        let other = other.read(cx).grid.clone();
        self.grid.update(cx, |grid, cx| {
            let other = other.read(cx);
            let widths = widths_now(other);
            grid.delegate_mut().begins_as(other.delegate(), widths);
            grid.refresh(cx);
            cx.notify();
        });
    }

    /// What is in it now, as the plugin gave it.
    pub(super) fn table<'a>(&self, cx: &'a App) -> &'a page::Table {
        &self.grid.read(cx).delegate().table
    }

    /// The numbers of the rows that are ticked, if any can be.
    pub(super) fn picked(&self, cx: &App) -> Option<Vec<usize>> {
        let ticks = &self.grid.read(cx).delegate().ticks;
        ticks.is_possible().then(|| ticks.numbers().iter().copied().collect())
    }

    /// The numbers of those, for the plugin to hear of now.
    pub(super) fn tell(&mut self, cx: &mut Context<Self>) -> Option<Vec<usize>> {
        self.grid.update(cx, |grid, _| grid.delegate_mut().ticks.tell());
        self.picked(cx)
    }

    /// Says what the person did in the table since this was looked at last: that they ticked others, or point at a row.
    fn says(&mut self, cx: &mut Context<Self>) {
        let (is_other, pointed) = self.grid.update(cx, |grid, _| {
            let grid = grid.delegate_mut();
            (std::mem::take(&mut grid.is_ticked), grid.pointed.take())
        });
        if is_other && let Some(function) = self.grid.read(cx).delegate().table.does.change.clone() {
            cx.emit(Did::Ticked(function));
        }
        if let Some((number, column, at)) = pointed {
            cx.emit(Did::PointedAt { number, column, at });
        }
        cx.notify();
    }

    /// The menu key points at the row that is selected, with the keyboard on the table. Whether that has a menu.
    pub(super) fn points(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.grid.focus_handle(cx).is_focused(window) {
            return false;
        }
        let grid = self.grid.read(cx);
        let line = grid.selected_row();
        let row = line.and_then(|line| Some((line, grid.delegate().row_at(line)?)));
        let row = row.filter(|&(_, number)| !grid.delegate().table.menu(number, None).is_empty());
        let Some((line, number)) = row else {
            return false;
        };
        let at = menu_under(place_of(grid, line));
        cx.emit(Did::PointedAt {
            number,
            column: None,
            at,
        });
        true
    }

    /// Has a ring around the row of this `number`, whose menu is open, or around none.
    pub(super) fn rings(&mut self, number: Option<usize>, cx: &mut Context<Self>) {
        self.grid.update(cx, |grid, cx| {
            let line = number.and_then(|number| grid.delegate().line_of(number));
            if grid.right_clicked_row() != line {
                grid.set_right_clicked_row(line, cx);
            }
        });
    }

    /// The `line` was selected, which picks it where one can be. A head can't be selected: the next line is, the way the
    /// person went.
    fn selects(&mut self, line: usize, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.selected, line);
        let grid = self.grid.read(cx).delegate();
        if let Some(row) = grid.row_at(line) {
            if grid.ticks.takes_one() && !grid.ticks.has(row) {
                self.grid.update(cx, |grid, cx| {
                    grid.delegate_mut().tick(row);
                    cx.notify();
                });
            }
            return;
        }
        let next = if line < before { line.checked_sub(1) } else { None };
        self.grid.update(cx, |grid, cx| {
            let next = next.unwrap_or(line + 1);
            if next < grid.delegate().lines.len() {
                grid.set_selected_row(next, cx);
            }
        });
    }

    /// Enter with the keyboard on the table opens the row that is selected. Whether it did.
    pub(super) fn enter(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        let grid = self.grid.read(cx);
        let line = grid.selected_row().filter(|_| {
            let opens = grid.delegate().table.does.open.is_some();
            opens && self.grid.focus_handle(cx).is_focused(window)
        });
        if let Some(line) = line {
            self.open(line, cx);
        }
        line.is_some()
    }

    /// Opens the row that is drawn at `line`.
    fn open(&mut self, line: usize, cx: &mut Context<Self>) {
        let grid = self.grid.read(cx).delegate();
        let function = grid.table.does.open.clone();
        if let Some((function, row)) = function.zip(grid.row_at(line)) {
            cx.emit(Did::Opened(function, row));
        }
    }

    /// The space bar ticks the row that is selected.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let is_space = event.keystroke.key == "space" && !event.keystroke.modifiers.modified();
        if !is_space || !self.grid.focus_handle(cx).is_focused(window) {
            return;
        }
        self.grid.update(cx, |grid, cx| {
            let row = grid.selected_row().and_then(|line| grid.delegate().row_at(line));
            if let Some(row) = row.filter(|_| grid.delegate().has_boxes()) {
                grid.delegate_mut().tick(row);
                cx.stop_propagation();
                cx.notify();
            }
        });
    }

    /// Escape is for whoever closes or stops something. The kit's table would take it first, to select nothing any more.
    fn passes_escape(&mut self, _: &Cancel, window: &mut Window, cx: &mut Context<Self>) {
        self.grid.update(cx, TableState::clear_selection);
        cx.defer_in(window, |rows, _, cx| rows.grid.update(cx, select_picked));
    }

    /// Scrolls its rows by what is in sight of them. Whether there were more.
    pub(super) fn scroll(&self, page: Page, cx: &App) -> bool {
        page_scroll(&self.grid.read(cx).vertical_scroll_handle, page)
    }

    /// How many rows there are, and how many of them are ticked, where that isn't seen.
    fn counts(&self, cx: &App) -> Option<SharedString> {
        let grid = self.grid.read(cx).delegate();
        let here = grid.table.rows.len();
        let all = all_of(here, grid.table.total);
        if grid.ticks.takes_many() {
            Some(ticked_of(grid.ticks.numbers().len(), all))
        } else {
            (all > here).then(|| t!("{shown} of {n} rows", shown = format_count(here), n = format_count(all)))
        }
    }

    /// How tall it is where there is room for only a few rows, and with all of them.
    pub(super) fn heights(&self, rem: Pixels, cx: &App) -> (Pixels, Pixels) {
        let grid = self.grid.read(cx).delegate();
        let lines = nearest_f32(grid.lines.len()).max(1.);
        let counts = self.counts(cx).map(|_| below(rem)).unwrap_or_default();
        let bar = if grid.is_wide { BAR } else { px(0.) };
        // Its head, the rows, the bar it scrolls sideways by, the line around it, and how many they are. Lengths are rounded
        // to the screen's pixels, and rows that lack a part of one would have a bar to scroll by.
        let of = |lines: f32| ROW * (lines + 1.) + bar + px(3.) + counts;
        (of(lines.min(FEWEST)), of(lines))
    }
}

/// The room that the line takes which says how many there are.
pub(super) fn below(rem: Pixels) -> Pixels {
    space(1.).to_pixels(rem) + rem * COUNTS
}

/// How many there are, where `total` is known and only some are `here`.
pub(super) fn all_of(here: usize, total: Option<u64>) -> usize {
    total.map_or(here, usize_from_u64).max(here)
}

/// How many of `all` are `ticked`, in words.
pub(super) fn ticked_of(ticked: usize, all: usize) -> SharedString {
    t!(
        "{n} of {total} ticked",
        n = format_count(ticked),
        total = format_count(all)
    )
}

impl Focusable for Rows {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.grid.focus_handle(cx)
    }
}

/// How wide the columns of `grid` are now, in the order of [`Grid::widths`]: the person can have made one wider.
fn widths_now(grid: &TableState<Grid>) -> Option<Vec<Pixels>> {
    let columns = 0..grid.delegate().widths.len();
    columns
        .map(|column| grid.col_width(grid.delegate().turned(column)))
        .collect()
}

/// Where the row is that is drawn at `line` of `grid`, or the nearest place in sight.
fn place_of(grid: &TableState<Grid>, line: usize) -> Bounds<Pixels> {
    let rows = grid.vertical_scroll_handle.bounds();
    let top = rows.top() + grid.vertical_scroll_handle.offset().y + ROW * nearest_f32(line);
    let top = top.min(rows.bottom() - ROW).max(rows.top());
    Bounds::new(point(rows.left(), top), size(rows.size.width, ROW))
}

/// The person points `at` the row that is drawn at `line` of `grid`, with the right button. Whether it has a menu.
fn points_at(grid: &mut TableState<Grid>, line: usize, at: Point<Pixels>, cx: &mut Context<TableState<Grid>>) -> bool {
    // The kit has a ring around the row by now. It is there again as soon as there is a menu.
    grid.set_right_clicked_row(None, cx);
    let columns = &grid.horizontal_scroll_handle;
    let mut end = columns.bounds().left() + columns.offset().x;
    let mut drawn = 0..grid.delegate().widths.len();
    let under = drawn.find(|&column| {
        end += grid.col_width(column).unwrap_or_default();
        at.x < end
    });
    let table = grid.delegate();
    let column = under.and_then(|column| table.column_at(column));
    let row = table.row_at(line);
    let row = row.filter(|&row| !table.table.menu(row, column).is_empty());
    grid.delegate_mut().pointed = row.map(|row| (row, column, at));
    row.is_some()
}

/// Selects the row that is drawn at `line`, or none any more. The person can have scrolled away from it, and stays where
/// they are.
fn select(grid: &mut TableState<Grid>, line: Option<usize>, cx: &mut Context<TableState<Grid>>) {
    match line {
        Some(line) if grid.selected_row() != Some(line) => {
            grid.set_selected_row(line, cx);
            // The kit would scroll to it. What is in the middle is in sight already.
            let in_sight = grid.visible_range().rows();
            let middle = usize::midpoint(in_sight.start, in_sight.end);
            grid.scroll_to_row(middle, cx);
        }
        None if grid.selected_row().is_some() => grid.clear_selection(cx),
        _ => {}
    }
}

/// Selects the row that is picked, wherever it stands now, where one can be. Else none is selected any more.
fn select_picked(grid: &mut TableState<Grid>, cx: &mut Context<TableState<Grid>>) {
    let line = grid.delegate().picked_line();
    match line {
        Some(line) if grid.selected_row() != Some(line) => grid.set_selected_row(line, cx),
        None if grid.selected_row().is_some() => grid.clear_selection(cx),
        _ => {}
    }
}

/// Has the columns of `grid` fill the `room` that the table has, when that isn't what it had before. Whether it has come to
/// be [wide](Grid::is_wide), or isn't any more.
fn fill(grid: &mut TableState<Grid>, room: Pixels, cx: &mut Context<TableState<Grid>>) -> bool {
    let Some(widths) = widths_now(grid) else {
        return false;
    };
    let before = grid.delegate().room;
    if before != Some(room) || grid.delegate().needs_more {
        let rem = theme::rem_size(cx);
        grid.delegate_mut().fill(&widths, room, rem);
        grid.refresh(cx);
        // Where they don't all fit, the first are in sight.
        if before.is_none() && i18n::is_rtl() {
            grid.scroll_to_col(grid.delegate().turned(0), cx);
        }
    }
    let all: Pixels = widths_now(grid).unwrap_or(widths).into_iter().sum();
    let is_wide = all > room - BAR + px(1.);
    std::mem::replace(&mut grid.delegate_mut().is_wide, is_wide) != is_wide
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let counts = self.counts(cx);
        let grid = self.grid.clone();
        let id = cx.entity_id();
        let table = move |bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            if grid.update(cx, |grid, cx| fill(grid, bounds.size.width, cx)) {
                // It has another height with a bar than without one.
                window.on_next_frame(move |_, cx| cx.notify(id));
            }
            DataTable::new(&grid)
                .small()
                .bordered(false)
                .accessibility_label(t!("Rows"))
                .into_any_element()
        };
        col()
            .size_full()
            .gap(space(1.))
            .capture_action(cx.listener(Self::passes_escape))
            .on_key_down(cx.listener(Self::key))
            .child(
                div()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .rounded(theme::size::RADIUS_LG)
                    .border_1()
                    .border_color(t.border)
                    .child(fitted(table).size_full()),
            )
            .children(counts.map(|counts| {
                div()
                    .id("plugin-rows")
                    .role(Role::Status)
                    .aria_label(counts.clone())
                    .test_support()
                    .flex_none()
                    .h(rems(COUNTS))
                    .text_start()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(counts)
            }))
    }
}

/// The table as the kit's `DataTable` asks for it. Before its columns is one of boxes to tick, where many rows can be
/// picked. Where one can, that is the row which is selected.
struct Grid {
    table: Arc<page::Table>,
    /// The column it is sorted by, and whether the greatest comes first.
    sort: Option<(usize, bool)>,
    /// What is drawn in each line under its head.
    lines: Vec<Line>,
    /// How wide the boxes and each column are.
    widths: Vec<Pixels>,
    /// How wide they have to be for what is in them.
    needs: Vec<Need>,
    /// How wide they were made last. One that isn't so any more is as wide as the person has it.
    made: Vec<Pixels>,
    /// How wide the table was when its columns filled it.
    room: Option<Pixels>,
    /// Whether they need more than they did then.
    needs_more: bool,
    /// Whether they are wider than it together, so that it has a bar to scroll sideways by.
    is_wide: bool,
    ticks: Ticks,
    /// Whether the person has ticked others since this was looked at last.
    is_ticked: bool,
    /// The row and the column that they have pointed at since then, and where.
    pointed: Option<(usize, Option<usize>, Point<Pixels>)>,
}

impl Grid {
    fn new(table: Arc<page::Table>, cx: &App) -> Self {
        let needs = needs_of(&table, cx);
        let widths = firsts(&needs);
        Self {
            sort: None,
            lines: table.lines(None),
            widths: widths.clone(),
            made: widths,
            needs,
            room: None,
            needs_more: false,
            is_wide: false,
            ticks: Ticks::new(&table.does),
            is_ticked: false,
            pointed: None,
            table,
        }
    }

    /// See [`Rows::take`]. The columns are as wide as `widths` now, and the line `selected` is the one that is selected. It
    /// says which that is now.
    fn take(
        &mut self,
        table: Arc<page::Table>,
        is_waited: bool,
        widths: Option<Vec<Pixels>>,
        selected: Option<usize>,
        cx: &App,
    ) -> Option<usize> {
        let had_boxes = self.has_boxes();
        let has_same_columns = self.table.has_columns_of(&table);
        let stood = if has_same_columns {
            let stood = self.table.stood(&table);
            self.ticks.take(&table.does, is_waited, &stood);
            stood
        } else {
            self.sort = None;
            self.ticks = Ticks::new(&table.does);
            Vec::new()
        };
        let needs = needs_of(&table, cx);
        let has_same_columns = has_same_columns && had_boxes == self.has_boxes();
        match widths {
            // Without rows only their names were known. Else they get no narrower: they would move with each letter that is
            // typed into a search.
            Some(widths) if has_same_columns && !self.table.rows.is_empty() => {
                self.widths = widths;
                let grown: Vec<Need> = needs
                    .iter()
                    .zip(&self.needs)
                    .map(|(now, before)| now.grown(before))
                    .collect();
                self.needs_more |= grown != self.needs;
                self.needs = grown;
            }
            _ => {
                self.needs = needs;
                let widths = firsts(&self.needs);
                (self.widths, self.made, self.room) = (widths.clone(), widths, None);
            }
        }
        self.table = table;
        let before = std::mem::replace(&mut self.lines, self.table.lines(self.sort));
        if self.ticks.takes_one() {
            self.picked_line()
        } else {
            follows(&before, selected?, &stood, &self.lines)
        }
    }

    /// See [`Rows::begins_as`]. The columns of `other` have these `widths` now. What the person made of them stays, and the
    /// others fit what is in this one.
    fn begins_as(&mut self, other: &Self, widths: Option<Vec<Pixels>>) {
        self.sort = other.sort;
        self.lines = self.table.lines(self.sort);
        if let Some(widths) = widths.filter(|widths| widths.len() == self.widths.len()) {
            (self.widths, self.made, self.room) = (widths, other.made.clone(), None);
        }
    }

    /// Sorts by the table's `column`: words from A on, and numbers and dates from the greatest. A second time sorts the
    /// other way, and a third as the plugin has them.
    fn sort_by(&mut self, column: usize) {
        let first = self
            .table
            .columns
            .get(column)
            .is_some_and(|column| column.kind.begins_with_greatest());
        self.sort = match self.sort {
            Some((sorted, greatest_first)) if sorted == column => (greatest_first == first).then_some((column, !first)),
            _ => Some((column, first)),
        };
        self.lines = self.table.lines(self.sort);
    }

    /// The number of the row that is drawn at `line`, if that is one.
    fn row_at(&self, line: usize) -> Option<usize> {
        match self.lines.get(line)? {
            Line::Row(row) => Some(*row),
            Line::Head(_) => None,
        }
    }

    /// Whether each row has a box to tick.
    fn has_boxes(&self) -> bool {
        self.ticks.takes_many()
    }

    /// Where the row is drawn that is picked, where one can be.
    fn picked_line(&self) -> Option<usize> {
        let picked = *self.ticks.numbers().first().filter(|_| self.ticks.takes_one())?;
        self.line_of(picked)
    }

    /// Where the row of the number `row` is drawn.
    fn line_of(&self, row: usize) -> Option<usize> {
        self.lines.iter().position(|line| *line == Line::Row(row))
    }

    /// What stands in the head that is drawn at `line`, if that is one.
    fn head_at(&self, line: usize) -> Option<&str> {
        match self.lines.get(line)? {
            Line::Row(_) => None,
            Line::Head(head) => self.table.groups.get(*head).map(|(_, words)| words.as_str()),
        }
    }

    /// Which of [`Grid::widths`] is drawn at `at`, and where a width is drawn: in Arabic the first is at the right.
    fn turned(&self, at: usize) -> usize {
        if i18n::is_rtl() {
            self.widths.len().saturating_sub(at + 1)
        } else {
            at
        }
    }

    /// Which of the table's columns is drawn at `at`. The boxes are none.
    fn column_at(&self, at: usize) -> Option<usize> {
        self.turned(at).checked_sub(usize::from(self.has_boxes()))
    }

    /// Whether the column at `ix` has numbers in it, which stand at its end.
    fn has_numbers(&self, ix: usize) -> bool {
        self.table.columns.get(ix).is_some_and(|column| column.kind.is_number())
    }

    /// Has the columns fill `room`, now that they are as wide as `now`. One that the person made wider or narrower stays so.
    fn fill(&mut self, now: &[Pixels], room: Pixels, rem: Pixels) {
        let inside = room - BAR;
        let is_theirs = |(now, made): (&Pixels, &Pixels)| (now != made).then(|| f32::from(*now));
        let own = now.iter().zip(&self.made).map(is_theirs);
        let needs: Vec<Need> = self
            .needs
            .iter()
            .zip(own)
            .map(|(need, own)| Need { own, ..*need })
            .collect();
        let widths = shared(&needs, f32::from(inside), f32::from(rem * LEAST_HALF));
        self.widths = widths.into_iter().map(px).collect();
        for ((made, width), need) in self.made.iter_mut().zip(&self.widths).zip(&needs) {
            if need.own.is_none() {
                *made = *width;
            }
        }
        self.room = Some(room);
        self.needs_more = false;
    }

    /// The value that is drawn there.
    fn value(&self, line: usize, at: usize) -> Option<&Value> {
        self.table.rows.get(self.row_at(line)?)?.get(self.column_at(at)?)
    }

    /// Ticks the row of the number `row`, or takes that away.
    fn tick(&mut self, row: usize) {
        self.is_ticked |= self.ticks.turn(row);
    }

    /// Ticks all rows, or none.
    fn tick_all(&mut self, is_ticked: bool) {
        self.is_ticked |= self.ticks.turn_all(self.table.rows.len(), is_ticked);
    }

    /// The box of the row that is drawn at `line`.
    fn tick_of(&self, line: usize, cx: &mut Context<TableState<Self>>) -> Option<Checkbox> {
        let number = self.row_at(line)?;
        let first = self
            .table
            .rows
            .get(number)?
            .first()
            .map(Value::words)
            .unwrap_or_default();
        let checkbox = Checkbox::new(("plugin-tick", number))
            .checked(self.ticks.has(number))
            // The space bar does it, once the row is selected: a table is one stop for the keyboard.
            .tab_stop(false)
            .accessibility_label(spoken(first))
            .on_click(cx.listener(move |grid, _: &bool, _, cx| {
                grid.delegate_mut().tick(number);
                cx.notify();
            }));
        Some(checkbox)
    }
}

/// How wide each column is before others have what they need, by these `needs`.
fn firsts(needs: &[Need]) -> Vec<Pixels> {
    needs.iter().map(|need| px(need.first)).collect()
}

/// How wide the boxes and each column have to be: a column as wide as the widest of the values that are looked at and as
/// its name with the arrow after it.
fn needs_of(table: &page::Table, cx: &App) -> Vec<Need> {
    let rem = theme::rem_size(cx);
    let mut words = Widths::new(theme::ui_font(cx), cx);
    let mut code = Widths::new(theme::mono_font(cx), cx);
    let need = |rems: f32, has_words| Need {
        all: f32::from(rem * rems),
        first: f32::from(rem * rems.min(FIRST)),
        least: f32::from(rem * rems.min(STILL)),
        has_words,
        own: None,
    };
    let ticks = Ticks::new(&table.does).takes_many().then(|| need(BOXES, false));
    let columns = table.columns.iter().enumerate().map(|(at, column)| {
        let values = table.rows.iter().take(LOOKED_AT).filter_map(|row| row.get(at));
        let cell = values
            .map(|value| rems_of(value, &mut words, &mut code))
            .fold(0., f32::max)
            + 1.25;
        // A name is as large as they are but heavier, and has an arrow beside it.
        let name = words.of(&column.title, MOST_LETTERS) * 0.8 + 2.5;
        let has_words = matches!(column.kind, Kind::Text | Kind::Code);
        need(cell.max(name).max(NARROWEST), has_words)
    });
    ticks.into_iter().chain(columns).collect()
}

/// How many rems wide `value` is in a cell, where `words` are in the window's font, and lines of `code` in their own.
fn rems_of(value: &Value, words: &mut Widths, code: &mut Widths) -> f32 {
    let mut of = |text: &str| words.of(text, LONGEST) * 0.75;
    match value {
        Value::Code(line) => code.of(&without_tabs(line), LONGEST) * 0.75,
        // A pill has a dot, and room at its ends.
        Value::Chip(text, _) => of(text) + 1.75,
        // A file has its icon before its name.
        Value::File { name, .. } => of(name) + 1.4,
        _ => of(&value.words()),
    }
}

impl TableDelegate for Grid {
    fn columns_count(&self, _: &App) -> usize {
        self.widths.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.lines.len()
    }

    fn column(&self, at: usize, _: &App) -> Column {
        let width = self.widths.get(self.turned(at)).copied().unwrap_or_default();
        let Some((ix, column)) = self
            .column_at(at)
            .and_then(|ix| Some((ix, self.table.columns.get(ix)?)))
        else {
            return Column::new("ticks", "").width(width).movable(false).resizable(false);
        };
        Column::new(format!("column-{ix}"), column.title.clone())
            .width(width)
            .movable(false)
    }

    /// The whole of a column's head sorts by it, as in a list of files. The kit has a small button there for that.
    fn render_th(&mut self, at: usize, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let Some((ix, column)) = self
            .column_at(at)
            .and_then(|ix| Some((ix, self.table.columns.get(ix)?)))
        else {
            let rows = self.table.rows.len();
            let all = (rows > 0).then(|| {
                Checkbox::new("plugin-tick-all")
                    .checked(self.ticks.numbers().len() == rows)
                    .accessibility_label(t!("All rows"))
                    .on_click(cx.listener(|grid, is_ticked: &bool, _, cx| {
                        grid.delegate_mut().tick_all(*is_ticked);
                        cx.notify();
                    }))
            });
            return row_start().size_full().children(all).into_any_element();
        };
        // Nobody could tell what a press there would do.
        if column.title.trim().is_empty() {
            return row_start().size_full().into_any_element();
        }
        let sorted = self.sort.filter(|&(sorted, _)| sorted == ix);
        let way = sorted.map(|(_, greatest_first)| {
            if greatest_first {
                (IconName::ChevronDown, t!("Descending"))
            } else {
                (IconName::ChevronUp, t!("Ascending"))
            }
        });
        let is_end = is_at_its_end(column.kind);
        row_start()
            .id(("plugin-sort", ix))
            .role(Role::Button)
            .aria_label(spoken(t!("Sort by {name}", name = column.title.clone())))
            .when_some(way.clone(), |head, (_, way)| head.aria_description(way))
            .test_support()
            .size_full()
            .min_w_0()
            .gap(space(1.))
            .when(is_end, |head| head.pack_end().text_end())
            .cursor_pointer()
            .text_size(theme::size::XS)
            .font_weight(FontWeight::SEMIBOLD)
            .on_click(cx.listener(move |grid, _, _, cx| {
                let selected = grid.selected_row().and_then(|line| grid.delegate().row_at(line));
                grid.delegate_mut().sort_by(ix);
                let line = selected.and_then(|row| grid.delegate().line_of(row));
                select(grid, line, cx);
                cx.notify();
            }))
            .child(one_line("name", isolate(column.title.clone())))
            .children(way.map(|(arrow, _)| icon(arrow).size_3p5().flex_none()))
            .into_any_element()
    }

    /// The page has one for its rows.
    fn has_context_menu(&self, _: &App) -> bool {
        false
    }

    /// A head stands over the cells of its line, which are empty. The last line ends where the table does, if no bar is
    /// below it, and has its corners.
    fn render_tr(&mut self, line: usize, _: &mut Window, cx: &mut Context<TableState<Self>>) -> Stateful<Div> {
        let ends = line + 1 == self.lines.len() && !self.is_wide;
        let around = div()
            .id(("row", line))
            .when(ends, |row| row.border_b_0().rounded_b(theme::size::RADIUS_LG - px(1.)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |grid, event: &MouseDownEvent, _, cx| {
                    if points_at(grid, line, event.position, cx) {
                        cx.stop_propagation();
                    }
                }),
            );
        let Some(words) = self.head_at(line).map(|words| SharedString::from(words.to_owned())) else {
            return around;
        };
        let t = theme::tokens(cx);
        around.relative().bg(t.muted).child(
            row_start()
                .absolute()
                .inset_0()
                .px(space(2.))
                .text_size(theme::size::XS)
                .font_weight(FontWeight::SEMIBOLD)
                .child(div().min_w_0().child(one_line("head", isolate(words)))),
        )
    }

    fn row_label(&self, line: usize, cx: &App) -> Option<SharedString> {
        if let Some(words) = self.head_at(line) {
            return Some(spoken(words.to_owned()));
        }
        let cells = (0..self.widths.len()).filter_map(|at| self.cell_label(line, at, cx));
        let cells: Vec<_> = cells.filter(|words| !words.is_empty()).collect();
        (!cells.is_empty()).then(|| i18n::join(&cells, i18n::Separator::Comma).into())
    }

    fn render_td(
        &mut self,
        row: usize,
        at: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(column) = self.column_at(at) else {
            // A second press on it isn't one on the row.
            return row_start()
                .size_full()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .children(self.tick_of(row, cx))
                .into_any_element();
        };
        let muted = theme::tokens(cx).muted_foreground;
        let sign = match self.value(row, at) {
            Some(Value::YesNo(true)) => icon(IconName::Check).size_3p5(),
            Some(Value::YesNo(false)) => icon(IconName::Minus).size_3p5().text_color(muted),
            Some(value @ (Value::Chip(..) | Value::File { .. } | Value::Code(_))) => {
                let value = on_a_line(value, theme::tokens(cx), cx);
                return row_start()
                    .size_full()
                    .min_w_0()
                    .text_size(theme::size::XS)
                    .child(value)
                    .into_any_element();
            }
            value => {
                let words = value.map(Value::words).unwrap_or_default();
                let text = div().w_full().min_w_0().child(one_line("text", isolate(words)));
                let text = if self.has_numbers(column) {
                    text.text_end()
                } else {
                    text.text_start()
                };
                // As a file's name stands beside it.
                return row_start()
                    .size_full()
                    .min_w_0()
                    .text_size(theme::size::XS)
                    .child(text)
                    .into_any_element();
            }
        };
        row_start().size_full().child(sign).into_any_element()
    }

    fn cell_label(&self, row: usize, at: usize, _: &App) -> Option<SharedString> {
        if self.column_at(at).is_none() {
            let number = self.row_at(row)?;
            return self.ticks.has(number).then(|| t!("Ticked"));
        }
        self.value(row, at).map(|value| spoken(value.words()))
    }

    fn render_empty(&mut self, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let why = t!("No rows");
        row_start()
            .id("plugin-no-rows")
            .role(Role::Status)
            .aria_label(why.clone())
            .test_support()
            .size_full()
            .justify_center()
            .text_size(theme::size::XS)
            .text_color(theme::tokens(cx).muted_foreground)
            .child(why)
    }
}
