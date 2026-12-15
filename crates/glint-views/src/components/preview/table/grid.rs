//! A table's rows and columns as the kit's `DataTable` asks for them: which rows are shown, in which order, how tall
//! they and how wide the columns are, and what a cell looks like.

use super::rows;
use crate::kit::prelude::*;
use crate::kit::{self, one_line};
use crate::theme::{Tailwind, Tone};
use crate::{t, theme};
use glint_core::data_lens::{ColumnKind, TablePreview};
use glint_model::num::nearest_f32;
use glint_model::text;
use gpui_kit::component::table::ColumnSort;
use std::rc::Rc;

/// The most lines of a cell that are shown.
const MOST_LINES: usize = 10;

/// The height of a line in a cell.
const LINE: Rems = rems(1.2);

/// The most characters that a column begins with room for.
const MOST_LETTERS: usize = 40;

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
    widths: Vec<Pixels>,
}

impl Grid {
    /// All the rows of `table`, in the file's order.
    pub(super) fn new(table: TablePreview, rem: Pixels) -> Self {
        let (lines, letters) = extents_of(&table);
        let mut grid = Self {
            widths: widths_of(&table, &letters, rem),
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
                self.widths = widths_of(&table, &letters, rem);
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

    /// The number of a row shown in the table, from 1.
    fn number(&self, row: usize) -> String {
        self.shown
            .get(row)
            .map_or_else(String::new, |row| (row + 1).to_string())
    }

    /// A cell of a row shown, as the table has it.
    pub(super) fn cell(&self, row: usize, column: usize) -> &str {
        let cells = self.shown.get(row).and_then(|&row| self.table.rows.get(row));
        cells.and_then(|cells| cells.get(column)).map_or("", String::as_str)
    }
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

/// How wide each column begins: as wide as its widest line, which is so many `letters`, and as its name with the icons
/// before and after it, between 3 and 16 rems. Nothing is measured for it, since a table is laid out before it has a
/// window.
fn widths_of(table: &TablePreview, letters: &[usize], rem: Pixels) -> Vec<Pixels> {
    let columns = table.columns.iter().zip(letters).map(|(column, &letters)| {
        // A letter of the cells' font is 0.42 rem wide.
        let cell = nearest_f32(letters) * 0.42 + 1.75;
        let name = name_rems(&column.name, MOST_LETTERS) + 3.5;
        rem * cell.max(name).clamp(3., 16.)
    });
    columns.collect()
}

/// Whether `c` is as wide as two letters in a font that has all letters as wide: a Chinese, Japanese or Korean
/// character.
fn is_wide(c: char) -> bool {
    matches!(c,
        '\u{1100}'..='\u{115F}' | '\u{2E80}'..='\u{A4CF}' | '\u{AC00}'..='\u{D7A3}' | '\u{F900}'..='\u{FAFF}'
        | '\u{FE30}'..='\u{FE6F}' | '\u{FF00}'..='\u{FF60}' | '\u{FFE0}'..='\u{FFE6}'
        | '\u{20000}'..='\u{3FFFD}')
}

/// How many letters wide the first `most` characters of `text` are, in a font that has them all as wide.
fn letters(text: &str, most: usize) -> usize {
    text.chars().take(most).map(|c| if is_wide(c) { 2 } else { 1 }).sum()
}

/// About how many rems wide the first `most` characters of a column's name are. Names are in the window's font,
/// larger and heavier than the cells: a Chinese, Japanese or Korean character is as wide as that is high, a letter a
/// good half of it.
fn name_rems(name: &str, most: usize) -> f32 {
    name.chars()
        .take(most)
        .map(|c| if is_wide(c) { 0.9 } else { 0.55 })
        .sum()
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
                &line,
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

    /// Room for the number of the last row that is read.
    fn row_header_width(&self, cx: &App) -> Pixels {
        theme::rem_size(cx) * 2.75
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
            .child(kit::first_lines("text", self.cell(row, ix).into(), MOST_LINES))
    }

    fn cell_label(&self, row: usize, ix: usize, _: &App) -> Option<SharedString> {
        Some(self.cell(row, ix).to_owned().into())
    }

    fn render_empty(&mut self, _: &mut Window, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        let why = if self.table.rows.is_empty() {
            t!("No rows")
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
