//! A table's rows and columns as the kit's `DataTable` asks for them: which rows are shown, in which order, how tall
//! they and how wide the columns are, and what a cell looks like.

use super::{draw, rows};
use crate::components::letters::{letters, name_rems};
use crate::components::preview::SheetRow;
use crate::kit::prelude::*;
use crate::kit::{self, one_line};
use crate::theme::{Tailwind, Tone};
use crate::{t, theme};
use glint_core::data_lens::{ColumnKind, TablePreview, cut};
use glint_core::doctext::cell_in;
use glint_model::format::plural_sentence;
use glint_model::num::nearest_f32;
use glint_model::text;
use gpui_kit::component::table::ColumnSort;
use std::rc::Rc;

/// The most lines of a cell that are shown.
const MOST_LINES: usize = 10;

/// The height of a line in a cell.
const LINE: Rems = rems(1.2);

/// The most characters of a cell or a name that a column is given room for.
const MOST_LETTERS: usize = 160;

/// The widest a column begins, in rems. Only what the others leave of the view makes it wider ([`filled`]).
const WIDEST: f32 = 16.;

/// The strip that the scrollbar lies over: behind the last column, or in Arabic before the numbers of the rows.
const STRIP: Pixels = px(12.);

/// How tall the rows shown are.
struct Heights {
    /// The height of a row with one line, and of each line more, which the others are made from.
    of: (Pixels, Pixels),
    rows: Rc<Vec<Size<Pixels>>>,
}

/// A table, its rows filtered and sorted.
pub(super) struct Grid {
    table: TablePreview,
    /// How many lines each of the table's rows is tall.
    lines: Vec<usize>,
    /// The column it is sorted by, and whether the largest comes first.
    sort: Option<(usize, bool)>,
    /// All the rows in that order, as indices into the table's, so a key typed in the filter sorts nothing again.
    sorted: Vec<usize>,
    /// Those of them the filter leaves, which are the ones shown.
    shown: Vec<usize>,
    /// `None` until they are asked for.
    heights: Option<Heights>,
    /// What the filter box says.
    query: String,
    /// How wide each column would have to be to show the widest of its cells.
    wants: Vec<Pixels>,
    widths: Vec<Pixels>,
    /// How wide the view was when the columns filled it last.
    view: Option<Pixels>,
    /// Whether somebody has made a column wider or narrower: they all stay as they are then.
    is_sized: bool,
}

impl Grid {
    /// All the rows of `table`, in the file's order.
    pub(super) fn new(table: TablePreview, rem: Pixels) -> Self {
        let (lines, letters) = extents_of(&table);
        let wants = widths_of(&table, &letters, rem);
        let mut grid = Self {
            widths: begun(&wants, rem),
            wants,
            view: None,
            is_sized: false,
            lines,
            table,
            sort: None,
            sorted: Vec::new(),
            shown: Vec::new(),
            heights: None,
            query: String::new(),
        };
        grid.order();
        grid
    }

    /// Takes `table` for the one before, which is read again from the same file, and filters it as that was. If it has
    /// the same columns, they stay sorted, and as wide as they are now, which is `widths`.
    pub(super) fn renew(&mut self, table: TablePreview, widths: Option<Vec<Pixels>>, rem: Pixels) {
        let names = |table: &TablePreview| Vec::from_iter(table.columns.iter().map(|column| column.name.clone()));
        let (lines, letters) = extents_of(&table);
        match widths {
            Some(widths) if names(&table) == names(&self.table) => self.widths = widths,
            _ => {
                self.wants = widths_of(&table, &letters, rem);
                self.widths = begun(&self.wants, rem);
                (self.view, self.is_sized) = (None, false);
                self.sort = None;
            }
        }
        self.lines = lines;
        self.table = table;
        self.order();
    }

    pub(super) fn table(&self) -> &TablePreview {
        &self.table
    }

    /// Fills a view that is `wide` with the columns. Says whether that changes how wide any of them is.
    pub(super) fn fill(&mut self, wide: Pixels, cx: &App) -> bool {
        if self.is_sized || self.view == Some(wide) {
            return false;
        }
        self.view = Some(wide);
        let begun = begun(&self.wants, theme::rem_size(cx));
        let widths = filled(begun, &self.wants, wide - self.row_header_width(cx) - STRIP);
        let changes = widths != self.widths;
        self.widths = widths;
        changes
    }

    /// Somebody made a column wider or narrower, so none is changed any more.
    pub(super) fn sized(&mut self) {
        self.is_sized = true;
    }

    /// The rows shown, in order, as indices into the table's.
    pub(super) fn shown(&self) -> &[usize] {
        &self.shown
    }

    /// Shows the rows with `query` in a cell, in the order they have.
    pub(super) fn filter(&mut self, query: &str) {
        query.clone_into(&mut self.query);
        self.show();
    }

    /// Sorts the rows, and filters them.
    fn order(&mut self) {
        self.sorted = rows::sorted(&self.table, self.sort);
        self.show();
    }

    /// Filters the rows.
    fn show(&mut self) {
        self.shown = rows::matching(&self.table, &self.sorted, &self.query);
        self.heights = None;
    }

    /// The number of a row shown in its file.
    fn number(&self, row: usize) -> String {
        self.shown
            .get(row)
            .map_or_else(String::new, |&row| self.number_of(row).to_string())
    }

    /// The number of the table's `row`.
    fn number_of(&self, row: usize) -> usize {
        self.table.first as usize + row
    }

    /// Where `found` is: in this row of the table, or in the names of its columns when there is none, and in this column,
    /// where that can be told. None when its row wasn't read.
    pub(super) fn place_of(&self, found: &SheetRow) -> Option<(Option<usize>, Option<usize>)> {
        let Some(row) = found.row.checked_sub(self.table.first) else {
            // The names are the row above the first one.
            let is_in_names = self.table.named && found.row + 1 == self.table.first;
            let names = self.table.columns.iter().map(|column| column.name.as_str());
            return is_in_names.then(|| (None, column_of(&Vec::from_iter(names), found)));
        };
        let row = row as usize;
        let cells = self.table.rows.get(row)?.iter().map(String::as_str);
        Some((Some(row), column_of(&Vec::from_iter(cells), found)))
    }

    /// A cell of a row shown, as the table has it: what is copied. [`cut`] makes what is drawn of it.
    pub(super) fn cell(&self, row: usize, column: usize) -> &str {
        let cells = self.shown.get(row).and_then(|&row| self.table.rows.get(row));
        cells.and_then(|cells| cells.get(column)).map_or("", String::as_str)
    }
}

/// The column in which `found` is, whose row has these `cells`. None when something else is written there by now.
fn column_of(cells: &[&str], found: &SheetRow) -> Option<usize> {
    let (column, place) = cell_in(cells.iter().copied(), found.first.as_ref()?)?;
    (cells[column].get(place) == Some(found.words.as_str())).then_some(column)
}

/// How many lines tall each row is, up to [`MOST_LINES`], and how many letters wide the widest line of each column is,
/// up to [`MOST_LETTERS`].
fn extents_of(table: &TablePreview) -> (Vec<usize>, Vec<usize>) {
    let mut tall = vec![1; table.rows.len()];
    let mut wide = vec![0; table.columns.len()];
    for (row, tall) in table.rows.iter().zip(&mut tall) {
        for (cell, wide) in row.iter().zip(&mut wide) {
            for (at, line) in text::lines(cell).take(MOST_LINES).enumerate() {
                *tall = (at + 1).max(*tall);
                *wide = letters(line, MOST_LETTERS).max(*wide);
            }
        }
    }
    (tall, wide)
}

/// How wide each column has to be for its widest line, which is so many `letters`, and for its name with the icons before
/// and after it, and at least 3 rems. Nothing is measured for it, since a table is laid out before it has a window.
fn widths_of(table: &TablePreview, letters: &[usize], rem: Pixels) -> Vec<Pixels> {
    let columns = table.columns.iter().zip(letters).map(|(column, &letters)| {
        // A letter of the cells' font is 0.42 rem wide.
        let cell = nearest_f32(letters) * 0.42 + 1.75;
        let name = name_rems(&column.name, MOST_LETTERS) + 3.5;
        rem * cell.max(name).max(3.)
    });
    columns.collect()
}

/// How wide the columns begin that would have to be as wide as `wants`.
fn begun(wants: &[Pixels], rem: Pixels) -> Vec<Pixels> {
    wants.iter().map(|&wants| wants.min(rem * WIDEST)).collect()
}

/// The `widths` with what they leave of the `room` shared out: each column that cuts its cells gets as much of it as the
/// others, and none more than it `wants`.
fn filled(mut widths: Vec<Pixels>, wants: &[Pixels], room: Pixels) -> Vec<Pixels> {
    let mut left = room - widths.iter().copied().sum::<Pixels>();
    loop {
        let short = Vec::from_iter((0..widths.len()).filter(|&ix| widths[ix] < wants[ix]));
        let share = (left / nearest_f32(short.len().max(1))).floor();
        if short.is_empty() || share < px(1.) {
            return widths;
        }
        for ix in short {
            let more = (wants[ix] - widths[ix]).min(share);
            widths[ix] += more;
            left -= more;
        }
    }
}

/// How wide `text` is on one line.
fn width_of(text: &str, font: Font, size: Pixels, window: &Window) -> Pixels {
    let text = SharedString::from(text.replace(['\r', '\n'], " "));
    let run = TextRun {
        len: text.len(),
        font,
        color: Hsla::default(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window.text_system().shape_line(text, size, &[run], None).width
}

impl TableDelegate for Grid {
    fn columns_count(&self, _: &App) -> usize {
        self.table.columns.len()
    }

    fn rows_count(&self, _: &App) -> usize {
        self.shown.len()
    }

    /// Each row has room for the lines of its cells.
    fn row_sizes(
        &mut self,
        one_line: Pixels,
        window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> Rc<Vec<Size<Pixels>>> {
        let line = window.pixel_snap(LINE.to_pixels(theme::rem_size(cx)));
        let of = (one_line, line);
        if let Some(heights) = self.heights.as_ref().filter(|heights| heights.of == of) {
            return heights.rows.clone();
        }
        let more = self.shown.iter().map(|&row| nearest_f32(self.lines[row] - 1));
        let rows = Rc::new(Vec::from_iter(more.map(|more| size(px(0.), one_line + line * more))));
        self.heights = Some(Heights { of, rows: rows.clone() });
        rows
    }

    fn column(&self, ix: usize, _: &App) -> Column {
        let column = &self.table.columns[ix];
        let sort = match self.sort {
            Some((sorted, descending)) if sorted == ix => {
                if descending {
                    ColumnSort::Descending
                } else {
                    ColumnSort::Ascending
                }
            }
            _ => ColumnSort::Default,
        };
        Column::new(format!("column-{ix}"), column.name.clone())
            .width(self.widths[ix])
            .movable(false)
            .sort(sort)
            .when(column.kind == ColumnKind::Number, Column::text_right)
    }

    /// As wide as the widest of the cells shown, and as the name with its icons.
    fn fit_column(&mut self, ix: usize, window: &mut Window, cx: &mut Context<TableState<Self>>) -> Option<Pixels> {
        let rem = theme::rem_size(cx);
        let cells = self.shown.iter().filter_map(|&row| self.table.rows[row].get(ix));
        let lines = cells.flat_map(|cell| text::first_lines(cell, MOST_LINES));
        let widest = lines.max_by_key(|line| letters(line, usize::MAX));
        let cell = widest.map_or(Pixels::ZERO, |line| {
            width_of(
                &cut(&line),
                font(theme::mono_font(cx)),
                theme::size::XS.to_pixels(rem),
                window,
            )
        });
        let heavy = Font {
            weight: FontWeight::SEMIBOLD,
            ..font(theme::ui_font(cx))
        };
        let name = width_of(
            &self.table.columns[ix].name,
            heavy,
            theme::size::SM.to_pixels(rem),
            window,
        );
        // The icons before and after the name, and the gaps between them, take the rest.
        Some(cell.max(name + rem * 2.5))
    }

    fn perform_sort(&mut self, ix: usize, sort: ColumnSort, window: &mut Window, cx: &mut Context<TableState<Self>>) {
        self.sort = match sort {
            ColumnSort::Default => None,
            ColumnSort::Ascending => Some((ix, false)),
            ColumnSort::Descending => Some((ix, true)),
        };
        self.order();
        // The row that was selected is elsewhere now. The table, which is asking, can be told once it has its answer.
        cx.defer_in(window, |state, _, cx| state.clear_selection(cx));
    }

    fn render_th(&mut self, ix: usize, _: &mut Window, _: &mut Context<TableState<Self>>) -> impl IntoElement {
        let column = &self.table.columns[ix];
        let (glyph, tone) = match column.kind {
            ColumnKind::Number => (IconName::Hash, Tailwind::Amber500),
            ColumnKind::Boolean => (IconName::ToggleLeft, Tailwind::Emerald500),
            ColumnKind::Text => (IconName::Type, Tailwind::Sky500),
        };
        let name = SharedString::from(column.name.clone());
        row_start()
            .w_full()
            .min_w_0()
            .gap(space(1.5))
            .font_weight(FontWeight::SEMIBOLD)
            .child(icon(glyph).size_3().flex_none().text_color(tone.hsla()))
            .child(one_line("name", isolate(name)))
    }

    /// Room for the number of the last row that is read, and for four digits at least.
    fn row_header_width(&self, cx: &App) -> Pixels {
        let digits = self.number_of(self.table.rows.len()).to_string().len();
        theme::rem_size(cx) * (nearest_f32(digits.max(4)) * 0.42 + 1.07)
    }

    fn render_row_header(
        &mut self,
        row: Option<usize>,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let head = div()
            .w_full()
            .text_right()
            .text_size(theme::size::XXS)
            .text_color(theme::tokens(cx).muted_foreground);
        let Some(row) = row else {
            return head.child("#").into_any_element();
        };
        let number = self.number(row);
        head.id("number")
            .role(Role::RowHeader)
            .aria_label(number.clone())
            .test_support()
            .child(number)
            .into_any_element()
    }

    /// The item's menu opens there.
    fn has_context_menu(&self, _: &App) -> bool {
        false
    }

    fn render_td(
        &mut self,
        row: usize,
        ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let is_dark = theme::tokens(cx).dark;
        let tone = match self.table.columns[ix].kind {
            ColumnKind::Number => Some(Tone::Amber),
            ColumnKind::Boolean => Some(Tone::Emerald),
            ColumnKind::Text => None,
        };
        div()
            .w_full()
            .font_family(theme::mono_font(cx))
            .text_size(theme::size::XS)
            .line_height(LINE)
            .when_some(tone, |cell, tone| cell.text_color(tone.bar_text(is_dark)))
            .child(kit::first_lines("text", cut(self.cell(row, ix)).into(), MOST_LINES))
    }

    fn cell_label(&self, row: usize, ix: usize, _: &App) -> Option<SharedString> {
        Some(cut(self.cell(row, ix)).into())
    }

    fn render_empty(&mut self, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let why = if self.table.rows.is_empty() {
            t!("No rows")
        } else if draw::is_cut(&self.table) {
            // For translators: nothing in the first {n} rows of a table matches the filter. It has more rows, which are
            // not read, so it may be in one of those.
            plural_sentence(
                self.table.rows.len(),
                "The first row doesn't match.",
                "None of the first {n} rows match.",
                &[],
            )
            .into()
        } else {
            t!("No rows match.")
        };
        div()
            .id("table-no-rows")
            .role(Role::Status)
            .aria_label(why.clone())
            .test_support()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_size(theme::size::SM)
            .text_color(theme::tokens(cx).muted_foreground)
            .child(why)
    }
}
