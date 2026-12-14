//! Workbooks as tables.
//!
//! glint-core reads one sheet at a time, its first 1,000 rows and 200 columns (an .xlsx or .xlsb sheet is
//! streamed, so a big one isn't read whole). The header counts the rows the sheet has, not the ones read, and a
//! note under the grid says how many were read.
//!
//! Picking another sheet reads it while the one before stays on screen, and starts the filter and the sort over.

use super::find::Searched;
use super::on_core::{self, TaskError};
use super::previewer::Previewer;
use super::states::{Waiting, big_icon, empty};
use super::table::{Grid, filter_rows, page_rows};
use crate::i18n::{self, Separator};
use crate::keep::Keep;
use crate::kit::prelude::*;
use crate::theme::Tailwind;
use crate::{t, theme};
use glint_core::sheet::SheetPreview as Sheet;
use glint_model::entries::FileEntry;
use glint_model::format::{format_count, plural, plural_sentence};
use glint_model::paths::into_text;
use gpui_kit::Task;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Reads a sheet: the path and which sheet (None: the first one that isn't hidden).
pub type SheetSource = Arc<
    dyn Fn(String, Option<usize>) -> Pin<Box<dyn Future<Output = Result<Sheet, glint_core::sheet::Error>> + Send>>
        + Send
        + Sync,
>;

/// Why a sheet couldn't be read.
#[derive(Debug, thiserror::Error)]
pub enum SheetError {
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Read(#[from] glint_core::sheet::Error),
}

/// glint-core's `inspect_sheet`.
#[must_use]
pub fn core_sheet_source() -> SheetSource {
    Arc::new(|path, sheet| Box::pin(glint_core::sheet::inspect_sheet(path.into(), sheet)))
}

/// The counts in a table's header: its columns and rows ("3 columns · 1,200 rows"), and while a filter is on the rows
/// it leaves, `shown` ("3 columns · 40 of 1,200 rows"). `at_least` says the table was cut short at `total` rows.
#[must_use]
pub fn counts_text(columns: usize, shown: Option<usize>, total: usize, at_least: bool) -> SharedString {
    let rows = plural(total, "row");
    let rows = match (shown, at_least) {
        (None, false) => rows,
        (None, true) => t!("at least {rows}", rows = rows).to_string(),
        (Some(shown), false) => plural_sentence(
            total,
            "{shown} of {n} row",
            "{shown} of {n} rows",
            &[("shown", &format_count(shown))],
        ),
        (Some(shown), true) => plural_sentence(
            total,
            "{shown} of at least {n} row",
            "{shown} of at least {n} rows",
            &[("shown", &format_count(shown))],
        ),
    };
    i18n::join(&[plural(columns, "column"), rows], Separator::Dot).into()
}

/// What the previewer shows.
enum Load {
    /// Nothing read yet.
    Waiting(Entity<Waiting>),
    /// The read failed, with why.
    Failed(SheetError),
    /// A sheet read, and its grid.
    Ready {
        sheet: Arc<Sheet>,
        grid: Entity<TableState<Grid>>,
    },
}

/// A workbook's sheet (with its others to pick from), as a table.
pub struct SheetPreview {
    entry: FileEntry,
    source: SheetSource,
    load: Load,
    filter: Entity<InputState>,
    read: Keep<Task<()>>,
    _filter_events: Subscription,
}

impl SheetPreview {
    /// The workbook `entry`, read in the background.
    pub fn new(entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_source(entry, core_sheet_source(), window, cx)
    }

    /// [`SheetPreview::new`] reading through `source` (tests pass fakes).
    pub fn with_source(entry: &FileEntry, source: SheetSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t!("Filter rows…")));
        let events = cx.subscribe(&filter, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.filter_changed(cx);
            }
        });
        let mut this = Self {
            entry: entry.clone(),
            source,
            load: Load::Waiting(cx.new(|cx| Waiting::new(entry, Some(t!("Reading the table…")), cx))),
            filter,
            read: Keep::default(),
            _filter_events: events,
        };
        this.read(None, window, cx);
        this
    }

    /// The sheet showing (its position among the sheets that aren't hidden), once read.
    #[must_use]
    pub fn sheet_index(&self) -> Option<usize> {
        match &self.load {
            Load::Ready { sheet, .. } => Some(sheet.sheet),
            _ => None,
        }
    }

    /// The rows the grid shows now, as text.
    #[cfg(test)]
    pub fn shown_cells(&self, cx: &App) -> Vec<Vec<String>> {
        match &self.load {
            Load::Ready { sheet, grid } => {
                let delegate = grid.read(cx).delegate();
                delegate
                    .shown()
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
        self.read(Some(index), window, cx);
    }

    /// Reads the sheet at `index` (None: the first one that isn't hidden). The one on screen stays until it is in.
    fn read(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        // glint-core takes the path as text.
        let read = (self.source)(into_text(self.entry.path.clone()), index);
        self.read.hold(cx.spawn_in(window, async move |this, cx| {
            let result = on_core::try_run(read).await;
            this.update_in(cx, |this, window, cx| {
                this.load = match result {
                    Err(error) => Load::Failed(error),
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
        }));
    }

    /// The filter box changed: the rows follow (the sort is kept by the grid).
    fn filter_changed(&mut self, cx: &mut Context<Self>) {
        let query = self.filter.read(cx).value().to_string();
        if let Load::Ready { grid, .. } = &self.load {
            filter_rows(grid, &query, cx);
        }
        cx.notify();
    }

    /// The sheets as tabs, when there is more than one.
    fn picker(sheet: &Sheet, t: &theme::Tokens, cx: &mut Context<Self>) -> Option<impl IntoElement> {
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
                        .role(Role::Tab)
                        .aria_selected(active)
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
        let counts = counts_text(
            sheet.table.columns.len(),
            filtered.then_some(shown),
            glint_model::num::usize_from_u64(sheet.total_rows),
            false,
        );
        let green = if t.dark {
            Tailwind::Emerald400
        } else {
            Tailwind::Emerald600
        }
        .hsla();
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
            .children(Self::picker(sheet, t, cx))
            .child(
                align_row(1.).ms(0.).flex_1().justify_end().child(
                    div().w(space(40.)).on_key_down(clears_on_escape(&self.filter)).child(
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

impl Previewer for SheetPreview {
    fn is_ready(&self, _: &App) -> bool {
        !matches!(self.load, Load::Waiting(_))
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        let Load::Ready { grid, .. } = &self.load else {
            return false;
        };
        page_rows(grid, page, cx)
    }

    fn searched(&self, _: &App) -> Option<Searched> {
        matches!(self.load, Load::Ready { .. }).then(|| Searched::ByBox(self.filter.clone()))
    }
}

impl Render for SheetPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let root = col()
            .id("sheet-preview")
            .role(Role::Group)
            .aria_label(t!("Table of {name}", name = self.entry.name.clone()))
            .test_support()
            .size_full()
            .min_h_0()
            .text_start();
        let (sheet, grid) = match &self.load {
            Load::Waiting(waiting) => return root.child(waiting.clone()),
            Load::Failed(error) => {
                return root.child(big_icon(&self.entry, Some(error.to_string().into()), None, cx));
            }
            Load::Ready { sheet, grid } => (sheet.clone(), grid.clone()),
        };
        let shown = grid.read(cx).delegate().shown().len();
        let body = if sheet.table.rows.is_empty() {
            empty(cx).into_any_element()
        } else {
            div()
                .flex_1()
                .min_h_0()
                .child(
                    DataTable::new(&grid)
                        .bordered(false)
                        .accessibility_label(t!("Rows of {name}", name = self.entry.name.clone())),
                )
                .into_any_element()
        };
        let note = sheet.table.truncated.then(|| {
            let text = t!(
                "Showing the first {count} rows of {total}. Open it to see the rest, or ask Query.",
                count = format_count(sheet.table.rows.len()),
                total = format_count(glint_model::num::usize_from_u64(sheet.total_rows))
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
    use crate::testing::{self, entry_of, frames, has};
    use glint_core::data_lens::{ColumnKind, TableColumn, TablePreview};
    use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt};
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::sync::Mutex;
    use std::time::Duration;

    fn columns(list: &[(&str, ColumnKind)]) -> Vec<TableColumn> {
        list.iter()
            .map(|(name, kind)| TableColumn {
                name: (*name).into(),
                kind: *kind,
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
                    columns(&[
                        ("item", ColumnKind::Text),
                        ("qty", ColumnKind::Number),
                        ("paid", ColumnKind::Boolean),
                    ]),
                    cells(&[&["pen", "10", "true"], &["book", "2", "false"], &["قلم", "300", "true"]]),
                )
            } else {
                sheet_of(
                    &names,
                    1,
                    columns(&[("البند", ColumnKind::Text), ("الكمية", ColumnKind::Number)]),
                    cells(&[&["دفتر", "5"], &["حقيبة", "9"]]),
                )
            };
            Box::pin(async move { Ok(read) })
        });
        (source, asked)
    }

    fn open(cx: &mut TestAppContext, path: &str, source: SheetSource) -> (Entity<SheetPreview>, VisualTestContext) {
        cx.update(testing::init);
        let entry = entry_of(path);
        let (visual, view) = testing::open_window(cx, move |window, cx| {
            cx.new(|cx| SheetPreview::with_source(&entry, source, window, cx))
        });
        (view, visual)
    }

    fn settle(cx: &mut VisualTestContext, done: impl FnMut(&mut VisualTestContext) -> bool) {
        testing::settle(cx, "the sheet", done);
    }

    fn ready(view: &Entity<SheetPreview>, visual: &mut VisualTestContext, sheet: usize) {
        settle(visual, |cx| view.read_with(cx, |v, _| v.sheet_index() == Some(sheet)));
        frames(visual);
    }

    #[test]
    fn the_counts_say_how_many_rows_the_sheet_has_and_how_many_the_filter_leaves() {
        assert_eq!(counts_text(3, None, 1200, false), "3 columns · 1,200 rows");
        assert_eq!(counts_text(3, Some(40), 1200, false), "3 columns · 40 of 1,200 rows");
        assert_eq!(counts_text(1, None, 1, false), "1 column · 1 row");
        assert_eq!(counts_text(2, None, 20_000, true), "2 columns · at least 20,000 rows");
        assert_eq!(
            counts_text(2, Some(7), 20_000, true),
            "2 columns · 7 of at least 20,000 rows"
        );
    }

    #[gpui_kit::test]
    fn the_first_sheet_shows_as_a_table_with_its_sheets_as_tabs(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(true);
        let (workbook, asked) = workbook();
        // The read waits for the test, so it can't have come before the test looks. Were opening to wait for the
        // read, the gate opens by itself after a while and the check below fails, rather than the test hanging.
        let (go, gate) = async_channel::bounded::<()>(1);
        let late = go.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(30));
            late.close();
        });
        let source: SheetSource = Arc::new(move |path, sheet| {
            let (read, gate) = (workbook(path, sheet), gate.clone());
            Box::pin(async move {
                let _ = gate.recv().await;
                read.await
            })
        });
        let (view, mut visual) = open(cx, "C:\\data\\book.xlsx", source);
        // The read is under way: the UI thread didn't wait for it.
        assert!(view.read_with(&visual, |v, _| v.sheet_index().is_none()));
        assert!(
            view.read_with(&visual, |v, cx| v.searched(cx).is_none()),
            "there are no rows to filter yet"
        );
        // Closing the gate's channel lets the read go on.
        go.close();
        ready(&view, &mut visual, 0);
        assert_eq!(asked.lock().map(|a| a.clone()).unwrap_or_default(), vec![None]);
        assert!(has(&mut visual, "XLSX"));
        assert!(has(&mut visual, "3 columns · 3 rows"));
        let filter = view.read_with(&visual, |v, _| v.filter.clone());
        let searched = view.read_with(&visual, Previewer::searched);
        assert!(matches!(searched, Some(Searched::ByBox(input)) if input == filter));
        let lists = visual.update(|window, _| window.find_all_by_role(Role::TabList).len());
        assert_eq!(lists, 1);
        let tabs = |visual: &mut VisualTestContext| {
            visual.update(|window, cx| {
                window.render_frame(cx);
                let tabs = window.find_all_by_role(Role::Tab);
                let named = |tab: &ElementSnapshot| (tab.label().map(str::to_string), tab.selected());
                tabs.iter().map(named).collect::<Vec<_>>()
            })
        };
        let named = |name: &str, shown| (Some(name.to_string()), Some(shown));
        assert_eq!(tabs(&mut visual), [named("Sales", true), named("المبيعات", false)]);
        assert_eq!(view.read_with(&visual, |v, cx| v.shown_cells(cx).len()), 3);
        assert!(has(&mut visual, "قلم"), "Arabic cells show");
        testing::set_rtl(false);
    }

    #[gpui_kit::test]
    fn escape_in_the_filter_shows_every_row_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let (source, _) = workbook();
        let (view, mut visual) = open(cx, "C:\\data\\book.xlsx", source);
        ready(&view, &mut visual, 0);
        visual.update(|window, cx| {
            let filter = view.read(cx).filter.clone();
            filter.update(cx, |f, cx| f.focus(window, cx));
            window.input("bo", cx);
        });
        frames(&mut visual);
        let rows = |visual: &VisualTestContext| view.read_with(visual, SheetPreview::shown_cells).len();
        assert_eq!(rows(&visual), 1);
        testing::press(&mut visual, "escape");
        frames(&mut visual);
        assert_eq!(rows(&visual), 3, "the filter is gone, and so is what it hid");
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
            view.read_with(&visual, SheetPreview::shown_cells),
            cells(&[&["book", "2", "false"]])
        );
        assert!(has(&mut visual, "3 columns · 1 of 3 rows"));
        // ...doesn't follow to the second.
        visual.update(|window, cx| window.click(("sheet-tab", 1_usize), cx));
        ready(&view, &mut visual, 1);
        assert_eq!(asked.lock().map(|a| a.clone()).unwrap_or_default(), vec![None, Some(1)]);
        assert_eq!(
            view.read_with(&visual, SheetPreview::shown_cells),
            cells(&[&["دفتر", "5"], &["حقيبة", "9"]])
        );
        assert_eq!(
            view.read_with(&visual, |v, cx| v.filter.read(cx).value().to_string()),
            ""
        );
        assert!(has(&mut visual, "2 columns · 2 rows"));
        // Asking for the sheet that is showing reads nothing.
        visual.update(|window, cx| view.update(cx, |v, cx| v.select_sheet(1, window, cx)));
        assert_eq!(asked.lock().map_or(0, |a| a.len()), 2);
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
        let failing: SheetSource = Arc::new(|_, _| {
            let locked = std::io::Error::other("The workbook is password-protected");
            Box::pin(async { Err(locked.into()) })
        });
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
