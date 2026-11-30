//! Workbooks as tables.
//!
//! - [`SheetPreview`]: the sheet read by glint-core, the sheets as tabs.
//! - [`SheetSource`] (glint-core's `inspect_sheet`, in the background).
//! - The header, the filter and the grid below; [`Grid`] is its table.
//! - The "Sheets" tab list in the header picks the sheet.
//! - [`is_sheet_candidate`]: which files.
//!
//! glint-core reads one sheet at a time: its first 1,000 rows and 200 columns (an .xlsx or .xlsb sheet is
//! streamed, so a big one isn't read whole). The header counts the rows the sheet has, not the ones read, and a
//! note under the grid says how many were read.
//! The grid is the kit's `DataTable`, which draws only the rows on screen; the filter box matches any cell, and a
//! click on a column's name sorts it (numbers by value in a number column, anything else by the user's language
//! with digits read as numbers).
//!
//! Picking another sheet reads it while the one before stays on screen, and starts the filter and the sort over.
//!
//! Notes:
//! - A cell's full text has no hover tooltip: a cell that doesn't fit ends in an ellipsis and the whole row is read by
//!   screen readers.
//! - The Previewer view of a workbook (Excel's own, with Office) is the frame's: it is `Body::Shell` in choose.rs.
//! - The kit's `DataTable` cycles a column's sort descending, ascending, off.

use super::table::{Grid, shown_rows};
use super::text::{big_icon, name_of, note_centered, redraw_after_delay, waiting};
use crate::kit::prelude::*;
use crate::{actions, core_bridge, t, theme};
use glint_core::sheet::SheetPreview as Sheet;
use glint_model::format::format_count;
use gpui_kit::Task;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

/// The extensions of workbooks (`SHEET_EXTS`).
const SHEET_EXTS: [&str; 10] = [
    "xlsx", "xlsm", "xltx", "xltm", "xlam", "xlsb", "xls", "xla", "xlt", "ods",
];

/// Whether the file is a workbook the preview reads, by its extension (for a file on disk).
pub fn is_sheet_candidate(path: &str) -> bool {
    SHEET_EXTS.contains(&super::text::ext_of(path).as_str())
}

/// Reads a sheet: the path and which sheet (None: the first one that isn't hidden).
pub type SheetSource =
    Arc<dyn Fn(String, Option<usize>) -> Pin<Box<dyn Future<Output = Result<Sheet, String>> + Send>> + Send + Sync>;

/// glint-core's `inspect_sheet`.
pub fn core_sheet_source() -> SheetSource {
    Arc::new(|path, sheet| Box::pin(glint_core::sheet::inspect_sheet(path, sheet)))
}

/// The rows line of the header: `{cols} cols · {shown} of {total} rows` while a filter is on, else without
/// `shown of`. `total` is the rows the sheet has.
pub fn counts_text(columns: usize, shown: usize, total: usize, filtered: bool) -> SharedString {
    if filtered {
        t!(
            "{cols} cols · {shown} of {total}{plus} rows",
            cols = format_count(columns),
            shown = format_count(shown),
            total = format_count(total),
            plus = ""
        )
    } else {
        t!(
            "{cols} cols · {total}{plus} rows",
            cols = format_count(columns),
            total = format_count(total),
            plus = ""
        )
    }
}

// ---- The previewer -----------------------------------------------------------------------------------------------

/// What the previewer shows.
enum Load {
    /// Nothing read yet.
    Waiting,
    /// The read failed, with why.
    Failed(SharedString),
    /// A sheet read, and its grid.
    Ready {
        sheet: Arc<Sheet>,
        grid: Entity<TableState<Grid>>,
    },
}

/// A workbook's sheet (with its others to pick from), as a table.
pub struct SheetPreview {
    path: String,
    source: SheetSource,
    load: Load,
    /// The sheet asked for (None: the first one that isn't hidden).
    wanted: Option<usize>,
    filter: Entity<InputState>,
    started: Instant,
    generation: u64,
    _read: Task<()>,
    _filter_events: Subscription,
}

impl SheetPreview {
    /// The previewer for the workbook at `path`. Reading happens in the background.
    pub fn new(path: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_source(path, core_sheet_source(), window, cx)
    }

    /// [`SheetPreview::new`] reading through `source` (tests pass fakes).
    pub fn with_source(path: String, source: SheetSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Filter rows…")));
        let events = cx.subscribe(&filter, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.filter_changed(cx);
            }
        });
        let mut this = Self {
            path,
            source,
            load: Load::Waiting,
            wanted: None,
            filter,
            started: Instant::now(),
            generation: 0,
            _read: Task::ready(()),
            _filter_events: events,
        };
        this.read(window, cx);
        this
    }

    /// The file shown.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// Shows another file, from its first sheet.
    pub fn set_path(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.path != path {
            self.path = path;
            self.wanted = None;
            self.read(window, cx);
        }
    }

    /// Reads the sheet again (the file changed on disk).
    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read(window, cx);
    }

    /// The sheet showing (its position among the sheets that aren't hidden), once read.
    pub fn sheet_index(&self) -> Option<usize> {
        match &self.load {
            Load::Ready { sheet, .. } => Some(sheet.sheet),
            _ => None,
        }
    }

    /// The names of the sheets there are to pick from.
    #[cfg(test)]
    pub fn sheet_names(&self) -> Vec<String> {
        match &self.load {
            Load::Ready { sheet, .. } => sheet.sheets.clone(),
            _ => Vec::new(),
        }
    }

    /// The rows the grid shows now, as text.
    #[cfg(test)]
    pub fn shown_cells(&self, cx: &App) -> Vec<Vec<String>> {
        match &self.load {
            Load::Ready { sheet, grid } => {
                let delegate = grid.read(cx).delegate();
                delegate
                    .order
                    .iter()
                    .filter_map(|&i| sheet.table.rows.get(i).cloned())
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Picks a sheet (a click on its tab).
    pub fn select_sheet(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.sheet_index() == Some(index) {
            return;
        }
        self.wanted = Some(index);
        self.read(window, cx);
    }

    /// Scrolls the rows a page (Page Down and Page Up in Quick Look). Returns whether it moved.
    pub fn page(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let Load::Ready { grid, .. } = &self.load else {
            return false;
        };
        grid.update(cx, |grid, cx| {
            let rows = grid.delegate().order.len();
            let visible = grid.visible_range().rows().clone();
            let page = visible.len().max(2) - 1;
            let target = if down {
                (visible.end.saturating_sub(1) + page).min(rows.saturating_sub(1))
            } else {
                visible.start.saturating_sub(page)
            };
            if rows == 0 || visible.contains(&target) && visible.len() >= rows {
                return false;
            }
            grid.scroll_to_row(target, cx);
            true
        })
    }

    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.generation += 1;
        let generation = self.generation;
        self.started = Instant::now();
        // The sheet on screen stays until the next one is read; a first read shows the wait.
        if matches!(self.load, Load::Failed(_)) {
            self.load = Load::Waiting;
        }
        let read = (self.source)(self.path.clone(), self.wanted);
        self._read = cx.spawn_in(window, async move |this, cx| {
            let result = core_bridge::run(read).await.and_then(|inner| inner);
            this.update_in(cx, |this, window, cx| {
                if this.generation != generation {
                    return;
                }
                this.load = match result {
                    Err(reason) => Load::Failed(reason.into()),
                    Ok(sheet) => {
                        // A new sheet starts the filter and the sort over.
                        this.filter.update(cx, |filter, cx| filter.set_value("", window, cx));
                        let sheet = Arc::new(sheet);
                        let table = Arc::new(sheet.table.clone());
                        let rem = theme::rem_size(cx);
                        let grid = cx.new(|cx| {
                            TableState::new(Grid::new(table, rem), window, cx)
                                .col_movable(false)
                                .row_selectable(true)
                        });
                        Load::Ready { sheet, grid }
                    }
                };
                cx.notify();
            })
            .ok();
        });
        redraw_after_delay(cx);
        cx.notify();
    }

    /// The filter box changed: the rows follow (the sort is kept by the grid).
    fn filter_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.filter.read(cx).value().to_string();
        if let Load::Ready { grid, .. } = &self.load {
            grid.update(cx, |grid, cx| {
                let delegate = grid.delegate_mut();
                delegate.query = query.clone();
                delegate.order = shown_rows(&delegate.table, &query, delegate.sort);
                grid.refresh(cx);
                cx.notify();
            });
        }
        cx.notify();
    }

    /// The sheets as tabs, when there is more than one.
    fn picker(&self, sheet: &Sheet, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        if sheet.sheets.len() < 2 {
            return None;
        }
        Some(
            row_start()
                .id("sheet-tabs")
                .role(Role::TabList)
                .aria_label(t!("Sheets"))
                .test_support()
                .min_w_0()
                .max_w_full()
                .gap(space(0.5))
                .overflow_x_scroll()
                .children(sheet.sheets.iter().enumerate().map(|(i, name)| {
                    let active = i == sheet.sheet;
                    Button::new(("sheet-tab", i))
                        .custom(
                            ButtonCustomVariant::new(cx)
                                .color(if active {
                                    if t.dark {
                                        t.foreground.opacity(0.12)
                                    } else {
                                        t.background
                                    }
                                } else {
                                    t.background.opacity(0.)
                                })
                                .foreground(if active { t.primary } else { t.muted_foreground })
                                .hover(t.accent)
                                .active(t.accent),
                        )
                        .compact()
                        .flex_none()
                        .h(px(24.))
                        .px(space(2.))
                        .text_size(theme::size::XXS)
                        .when(active, |b| b.font_weight(FontWeight::MEDIUM))
                        .label(isolate(name.clone()))
                        .selected(active)
                        .accessibility_label(SharedString::from(name.clone()))
                        .on_click(cx.listener(move |this, _, window, cx| this.select_sheet(i, window, cx)))
                })),
        )
    }

    /// The header: the format, the counts, how long it took, the sheets, and the filter.
    fn header(&self, sheet: &Sheet, shown: usize, t: &theme::Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let filtered = !self.filter.read(cx).value().trim().is_empty();
        let counts = counts_text(sheet.table.columns.len(), shown, sheet.total_rows as usize, filtered);
        let green = theme::tailwind(if t.dark { "emerald-400" } else { "emerald-600" }).unwrap_or(t.primary);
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
            .child(
                row_start()
                    .id("sheet-format")
                    .role(Role::Group)
                    .aria_label(SharedString::from(sheet.table.format.clone()))
                    .test_support()
                    .gap(space(1.))
                    .px(space(2.))
                    .py(space(0.5))
                    .rounded(theme::size::RADIUS)
                    .bg(green.opacity(0.15))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(green)
                    .child(icon(IconName::Table2).size_3())
                    .child(SharedString::from(sheet.table.format.clone())),
            )
            .child(
                div()
                    .id("sheet-counts")
                    .role(Role::Status)
                    .aria_label(counts.clone())
                    .test_support()
                    .text_color(t.muted_foreground)
                    .child(counts),
            )
            .child(
                div()
                    .font_family(theme::mono_font(cx))
                    .text_size(theme::size::XXS)
                    .text_color(t.muted_foreground)
                    .child(format!("{:.2} ms", sheet.table.elapsed_ms)),
            )
            .children(self.picker(sheet, t, cx))
            .child(
                align_row(1.).ms(0.).flex_1().justify_end().child(
                    div()
                        .w(space(40.))
                        .on_key_down(cx.listener(|this, event: &gpui_kit::KeyDownEvent, window, cx| {
                            // Escape clears the filter before anything else takes it.
                            if event.keystroke.key == "escape" && !this.filter.read(cx).value().is_empty() {
                                this.filter.update(cx, |filter, cx| filter.set_value("", window, cx));
                                cx.stop_propagation();
                            }
                        }))
                        .child(
                            Input::new(&self.filter)
                                .small()
                                .cleanable(true)
                                .aria_label(t!("Filter rows…"))
                                .prefix(icon(IconName::Search).size_3().text_color(t.muted_foreground)),
                        ),
                ),
            )
    }
}

impl Render for SheetPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let root = col()
            .id("sheet-preview")
            .role(Role::Group)
            .aria_label(t!("Table of {name}", name = name_of(&self.path)))
            .test_support()
            .size_full()
            .min_h_0()
            .text_start()
            .on_action(cx.listener(|this, _: &actions::QuickLookScrollDown, _, cx| {
                this.page(true, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::QuickLookScrollUp, _, cx| {
                this.page(false, cx);
            }));
        let (sheet, grid) = match &self.load {
            Load::Waiting => return root.child(waiting(self.started, Some(t!("Reading the table…")), cx)),
            Load::Failed(reason) => return root.child(big_icon(&self.path, Some(reason.clone()), cx)),
            Load::Ready { sheet, grid } => (sheet.clone(), grid.clone()),
        };
        let shown = grid.read(cx).delegate().order.len();
        let body = if sheet.table.rows.is_empty() {
            note_centered("sheet-empty", t!("This file is empty."), cx)
        } else {
            div()
                .flex_1()
                .min_h_0()
                .child(
                    DataTable::new(&grid)
                        .bordered(false)
                        .accessibility_label(t!("Rows of {name}", name = name_of(&self.path))),
                )
                .into_any_element()
        };
        let note = sheet.table.truncated.then(|| {
            let text = t!(
                "Showing the first {count} rows of {total}. Open it to see the rest, or ask Query.",
                count = format_count(sheet.table.rows.len()),
                total = format_count(sheet.total_rows as usize)
            );
            div()
                .id("sheet-truncated")
                .role(Role::Status)
                .aria_label(text.clone())
                .test_support()
                .flex_none()
                .px(space(3.))
                .py(space(2.))
                .border_t_1()
                .border_color(t.border)
                .bg(t.muted.opacity(0.1))
                .text_size(theme::size::XXS)
                .text_color(t.muted_foreground)
                .child(text)
        });
        root.child(self.header(&sheet, shown, &t, cx))
            .child(body)
            .children(note)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing;
    use glint_core::data_lens::{TableColumn, TablePreview};
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::sync::Mutex;
    use std::time::Duration;

    fn columns(list: &[(&str, &str)]) -> Vec<TableColumn> {
        list.iter()
            .map(|(name, kind)| TableColumn {
                name: (*name).into(),
                kind: (*kind).into(),
            })
            .collect()
    }

    /// A sheet read: `names` are the sheets there are, `at` the one shown.
    fn sheet_of(names: &[&str], at: usize, columns: Vec<TableColumn>, rows: Vec<Vec<String>>) -> Sheet {
        let total = rows.len();
        Sheet {
            table: TablePreview {
                format: "XLSX".into(),
                delimiter: String::new(),
                total_rows_sampled: total,
                columns,
                rows,
                truncated: false,
                elapsed_ms: 2.5,
            },
            sheets: names.iter().map(|n| (*n).to_string()).collect(),
            sheet: at,
            total_rows: total as u64,
            total_cols: 3,
        }
    }

    fn cells(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter()
            .map(|r| r.iter().map(|c| (*c).to_string()).collect())
            .collect()
    }

    /// A workbook of two sheets, the second named in Arabic, remembering which sheets were asked for.
    fn workbook() -> (SheetSource, Arc<Mutex<Vec<Option<usize>>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        let source: SheetSource = Arc::new(move |_, sheet| {
            if let Ok(mut log) = log.lock() {
                log.push(sheet);
            }
            let names = ["Sales", "المبيعات"];
            let at = sheet.unwrap_or(0);
            let read = if at == 0 {
                sheet_of(
                    &names,
                    0,
                    columns(&[("item", "text"), ("qty", "number"), ("paid", "boolean")]),
                    cells(&[&["pen", "10", "true"], &["book", "2", "false"], &["قلم", "300", "true"]]),
                )
            } else {
                sheet_of(
                    &names,
                    1,
                    columns(&[("البند", "text"), ("الكمية", "number")]),
                    cells(&[&["دفتر", "5"], &["حقيبة", "9"]]),
                )
            };
            Box::pin(async move { Ok(read) })
        });
        (source, asked)
    }

    fn open(cx: &mut TestAppContext, path: &str, source: SheetSource) -> (Entity<SheetPreview>, VisualTestContext) {
        cx.update(testing::init);
        let path = path.to_string();
        let (visual, view) = testing::open_window(cx, move |window, cx| {
            cx.new(|cx| SheetPreview::with_source(path, source, window, cx))
        });
        (view, visual)
    }

    fn has(cx: &mut VisualTestContext, label: &str) -> bool {
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.try_find_by_label(label).is_some()
        })
    }

    fn settle(cx: &mut VisualTestContext, mut done: impl FnMut(&mut VisualTestContext) -> bool) {
        for _ in 0..400 {
            cx.run_until_parked();
            if done(cx) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the sheet never arrived");
    }

    fn frames(visual: &mut VisualTestContext) {
        for _ in 0..3 {
            visual.update(|window, cx| window.render_frame(cx));
            visual.run_until_parked();
        }
    }

    fn ready(view: &Entity<SheetPreview>, visual: &mut VisualTestContext, sheet: usize) {
        settle(visual, |cx| view.read_with(cx, |v, _| v.sheet_index() == Some(sheet)));
        frames(visual);
    }

    #[test]
    fn workbooks_are_told_by_their_extension() {
        for path in [
            "C:\\a\\x.xlsx",
            "C:\\a\\x.XLSM",
            "C:\\a\\x.xlsb",
            "C:\\a\\x.xls",
            "C:\\a\\x.ods",
            "C:\\a\\x.xlam",
        ] {
            assert!(is_sheet_candidate(path), "{path}");
        }
        assert!(!is_sheet_candidate("C:\\a\\x.csv"));
        assert!(!is_sheet_candidate("C:\\a\\x.xlsx.bak"));
        assert!(!is_sheet_candidate("C:\\a\\x.parquet"));
    }

    #[test]
    fn the_counts_say_how_many_rows_the_sheet_has_and_how_many_the_filter_leaves() {
        assert_eq!(counts_text(3, 3, 1200, false), "3 cols · 1,200 rows");
        assert_eq!(counts_text(3, 40, 1200, true), "3 cols · 40 of 1,200 rows");
    }

    #[gpui_kit::test]
    fn the_first_sheet_shows_as_a_table_with_its_sheets_as_tabs(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(true);
        let (source, asked) = workbook();
        let (view, mut visual) = open(cx, "C:\\data\\book.xlsx", source);
        // The read is under way: the UI thread didn't wait for it.
        assert!(view.read_with(&visual, |v, _| v.sheet_index().is_none()));
        ready(&view, &mut visual, 0);
        assert_eq!(asked.lock().map(|a| a.clone()).unwrap_or_default(), vec![None]);
        assert!(has(&mut visual, "XLSX"));
        assert!(has(&mut visual, "3 cols · 3 rows"));
        assert!(has(&mut visual, "Sales"), "the sheets are tabs");
        assert!(has(&mut visual, "المبيعات"));
        let tabs = visual.update(|window, _| window.find_all_by_role(Role::TabList).len());
        assert_eq!(tabs, 1);
        assert_eq!(view.read_with(&visual, |v, cx| v.shown_cells(cx).len()), 3);
        assert!(has(&mut visual, "قلم"), "Arabic cells show");
        testing::set_rtl(false);
    }

    #[gpui_kit::test]
    fn picking_a_sheet_reads_it_and_starts_the_filter_over(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let (source, asked) = workbook();
        let (view, mut visual) = open(cx, "C:\\data\\book.xlsx", source);
        ready(&view, &mut visual, 0);
        // A filter on the first sheet...
        visual.update(|window, cx| {
            let filter = view.read(cx).filter.clone();
            filter.update(cx, |f, cx| f.focus(window, cx));
            window.input("bo", cx);
        });
        frames(&mut visual);
        assert_eq!(
            view.read_with(&visual, |v, cx| v.shown_cells(cx)),
            cells(&[&["book", "2", "false"]])
        );
        assert!(has(&mut visual, "3 cols · 1 of 3 rows"));
        // ...doesn't follow to the second.
        visual.update(|window, cx| window.click(("sheet-tab", 1_usize), cx));
        ready(&view, &mut visual, 1);
        assert_eq!(asked.lock().map(|a| a.clone()).unwrap_or_default(), vec![None, Some(1)]);
        assert_eq!(
            view.read_with(&visual, |v, cx| v.shown_cells(cx)),
            cells(&[&["دفتر", "5"], &["حقيبة", "9"]])
        );
        assert_eq!(
            view.read_with(&visual, |v, cx| v.filter.read(cx).value().to_string()),
            ""
        );
        assert!(has(&mut visual, "2 cols · 2 rows"));
        // Asking for the sheet that is showing reads nothing.
        visual.update(|window, cx| view.update(cx, |v, cx| v.select_sheet(1, window, cx)));
        assert_eq!(asked.lock().map(|a| a.len()).unwrap_or(0), 2);
    }

    #[gpui_kit::test]
    fn an_empty_sheet_and_a_failed_read_say_so(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let empty: SheetSource = Arc::new(|_, _| {
            let read = sheet_of(&["Sheet1"], 0, columns(&[]), Vec::new());
            Box::pin(async move { Ok(read) })
        });
        let (view, mut visual) = open(cx, "C:\\data\\blank.xlsx", empty);
        ready(&view, &mut visual, 0);
        assert!(has(&mut visual, "This file is empty."));
        let failing: SheetSource =
            Arc::new(|_, _| Box::pin(async { Err("The workbook is password-protected".to_string()) }));
        let (view, mut visual) = open(cx, "C:\\data\\locked.xlsx", failing);
        settle(&mut visual, |cx| {
            view.read_with(cx, |v, _| matches!(v.load, Load::Failed(_)))
        });
        assert!(has(&mut visual, "The workbook is password-protected"));
    }

    #[test]
    fn every_icon_the_sheet_view_draws_is_embedded() {
        use gpui_kit::AssetSource as _;
        use gpui_kit::assets::AllAssets;
        for name in [
            IconName::Table2,
            IconName::Hash,
            IconName::ToggleLeft,
            IconName::Type,
            IconName::Search,
        ] {
            let path = name.path();
            assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
        }
    }
}
