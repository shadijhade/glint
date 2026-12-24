//! What is said around a table's rows: what it is in the bar over them, and how much of it is shown in the line under
//! them.

use super::Table;
use crate::components::preview::foot::word;
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::kit::rtl_line;
use crate::t;
use crate::theme::{self, Tokens, Tone};
use glint_core::data_lens::TablePreview;
use glint_model::format::{format_count, format_duration, plural, plural_sentence};
use glint_model::num::usize_from_u64;

/// The bar over a table.
pub(in crate::components::preview) fn bar(t: &Tokens) -> Div {
    row_start()
        .flex_none()
        .flex_wrap()
        .items_center()
        .gap(space(2.))
        .px(space(3.))
        .py(space(2.))
        .border_b_1()
        .border_color(t.border)
        .bg(t.muted.opacity(0.2))
        .text_size(theme::size::XS)
}

/// The end of the bar: on a line of its own where it has no room beside the rest, and never wider than that line.
pub(in crate::components::preview) fn bar_end() -> Div {
    align_row(1.).ms(0.).flex_auto().min_w_0().pack_end()
}

/// Whether `table` has more rows than were read, which are all that the filter and the sorting go over.
pub(super) fn is_cut(table: &TablePreview) -> bool {
    table.goes_on || table.total_rows > table.rows.len() as u64
}

/// How many columns and rows `table` has ("3 columns · 1,200 rows"). While there is a filter, how many rows it leaves,
/// `shown`, and of how many that it went over ("3 columns · 40 of the first 1,000 rows").
fn counts(table: &TablePreview, shown: Option<usize>) -> SharedString {
    let total = usize_from_u64(table.total_rows);
    let rows = plural(total, "row");
    let rows = match shown {
        None if table.goes_on => t!("at least {rows}", rows = rows).to_string(),
        None => rows,
        // For translators: how many of a big table's rows the filter leaves. Only its first {n} rows are read, and the
        // filter goes over those alone. {n} and {shown} are numbers: "40 of the first 1,000 rows".
        Some(shown) if is_cut(table) => plural_sentence(
            table.rows.len(),
            "{shown} of the first {n} row",
            "{shown} of the first {n} rows",
            &[("shown", &format_count(shown))],
        ),
        Some(shown) => plural_sentence(
            total,
            "{shown} of {n} row",
            "{shown} of {n} rows",
            &[("shown", &format_count(shown))],
        ),
    };
    let columns = plural(usize_from_u64(table.total_columns), "column");
    i18n::join(&[columns, rows], Separator::Dot).into()
}

/// How much of `table` there is to see ("First 1,000 rows"). None when that is all of it.
fn part_shown(table: &TablePreview) -> Option<String> {
    let (rows, columns) = (table.rows.len(), table.columns.len());
    let some_columns = table.total_columns > columns as u64;
    let rows = is_cut(table).then(|| plural_sentence(rows, "First row", "First {n} rows", &[]));
    let columns = some_columns.then(|| plural_sentence(columns, "First column", "First {n} columns", &[]));
    let parts: Vec<String> = rows.into_iter().chain(columns).collect();
    (!parts.is_empty()).then(|| i18n::join(&parts, Separator::Dot))
}

impl Table {
    /// What the table is: its format, how many columns and rows it has, and how long they took to read. None until then.
    pub(in crate::components::preview) fn facts(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let t = theme::tokens(cx);
        let grid = self.grid.as_ref()?.read(cx).delegate();
        let table = grid.table();
        let filtered = !self.filter.read(cx).value().trim().is_empty();
        let counts = counts(table, filtered.then_some(grid.shown().len()));
        let format = row_start()
            .id("table-format")
            .role(Role::Group)
            .aria_label(table.format)
            .test_support()
            .gap(space(1.))
            .px(space(2.))
            .py(space(0.5))
            .rounded(theme::size::RADIUS)
            .bg(Tone::Emerald.tint(0.15))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(Tone::Emerald.badge_text(t.dark))
            .child(icon(IconName::Table2).size_3())
            .child(table.format);
        let counts = div()
            .id("table-counts")
            .role(Role::Status)
            .aria_label(counts.clone())
            .test_support()
            .text_color(t.muted_foreground)
            .child(rtl_line(counts));
        let read_in = div()
            .font_family(theme::mono_font(cx))
            .text_size(theme::size::XXS)
            .text_color(t.muted_foreground)
            .child(format_duration(table.elapsed_ms));
        Some(
            row_start()
                .flex_wrap()
                .items_center()
                .gap(space(2.))
                .child(format)
                .child(counts)
                .child(read_in),
        )
    }

    /// The box that filters the rows. In a narrow pane it gives way to what is beside it.
    pub(in crate::components::preview) fn filter_box(&self, cx: &App) -> impl IntoElement + use<> {
        let magnifier = icon(IconName::Search)
            .size_3()
            .text_color(theme::tokens(cx).muted_foreground);
        div()
            .w(space(40.))
            .min_w_0()
            .on_key_down(clears_on_escape(&self.filter))
            .child(
                Input::new(&self.filter)
                    .small()
                    .cleanable(true)
                    .aria_label(t!("Filter rows…"))
                    .prefix(magnifier),
            )
    }

    /// How much of the table is shown, and where the rest is. None when that is all of it.
    pub(in crate::components::preview) fn how_much(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let shown = part_shown(self.grid.as_ref()?.read(cx).delegate().table())?;
        let rest = t!("Open it to see the rest");
        Some(
            row_start()
                .flex_wrap()
                .items_center()
                .child(word("table-part", Role::Label, rtl_line(shown.clone()), shown.into()))
                .child(word("table-rest", Role::Label, rest.clone(), rest)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::table_of;
    use glint_core::data_lens::ColumnKind;

    /// A table of two rows of one column, which says that it has `rows` rows and `columns` columns.
    fn part_of(rows: u64, columns: u64, goes_on: bool) -> TablePreview {
        TablePreview {
            total_rows: rows,
            total_columns: columns,
            goes_on,
            ..table_of("CSV", &[("n", ColumnKind::Number)], &[&["1"], &["2"]])
        }
    }

    #[test]
    fn the_counts_say_how_many_rows_there_are_and_how_many_the_filter_leaves() {
        let said = |rows, columns, goes_on, shown| counts(&part_of(rows, columns, goes_on), shown).to_string();
        assert_eq!(said(1200, 3, false, None), "3 columns · 1,200 rows");
        assert_eq!(said(2, 3, false, Some(1)), "3 columns · 1 of 2 rows");
        assert_eq!(said(1, 1, false, None), "1 column · 1 row");
        assert_eq!(said(20_000, 2, true, None), "2 columns · at least 20,000 rows");
        // Of what isn't read nobody knows whether it matches.
        assert_eq!(said(1200, 3, false, Some(1)), "3 columns · 1 of the first 2 rows");
        assert_eq!(said(2, 2, true, Some(0)), "2 columns · 0 of the first 2 rows");
    }

    #[test]
    fn a_table_that_is_cut_says_how_much_of_it_there_is_to_see() {
        let said = |rows, columns, goes_on| part_shown(&part_of(rows, columns, goes_on));
        assert_eq!(said(2, 1, false), None);
        assert_eq!(said(3, 1, false).as_deref(), Some("First 2 rows"));
        assert_eq!(
            said(2, 1, true).as_deref(),
            Some("First 2 rows"),
            "nobody knows how many"
        );
        assert_eq!(said(2, 9, false).as_deref(), Some("First column"));
        assert_eq!(said(3, 9, true).as_deref(), Some("First 2 rows · First column"));
    }
}
