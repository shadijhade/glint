//! Workbooks as tables.
//!
//! glint-core reads one sheet at a time, its first 1,000 rows and 200 columns (an .xlsx or .xlsb sheet is streamed, so
//! a big one isn't read whole). Picking another sheet reads it while the one before stays on screen, and starts the
//! filter and the sort over. When it can't be read, the others are still there to pick. A workbook that was written
//! since has its sheet read again, which then stays filtered and sorted as it was.

use super::find::Searched;
use super::foot::foot;
use super::on_core::{self, TaskError};
use super::previewer::Previewer;
use super::sources::{ArchiveError, sources};
use super::states::{Waiting, middle};
use super::table::{Table, bar, bar_end};
use super::trouble::{Told, Trouble, cant_show};
use crate::kit::prelude::*;
use crate::{t, theme};
use glint_core::sheet::{self, SheetPreview as Sheet};
use glint_model::entries::{FileEntry, is_archived};
use gpui_kit::Task;
use std::future::Future;
use std::mem::take;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

/// Reads a sheet of the workbook at a path: the one at this place among those that aren't hidden, or else the first.
type SheetSource = Arc<
    dyn Fn(PathBuf, Option<usize>) -> Pin<Box<dyn Future<Output = Result<Sheet, sheet::Error>> + Send>> + Send + Sync,
>;

/// Why a sheet couldn't be read.
#[derive(Debug, thiserror::Error)]
enum SheetError {
    /// Its workbook couldn't be copied out of the archive it is in.
    #[error(transparent)]
    Copy(#[from] ArchiveError),
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Read(#[from] sheet::Error),
}

impl From<&SheetError> for Trouble {
    fn from(error: &SheetError) -> Self {
        match error {
            SheetError::Copy(error) => error.into(),
            SheetError::Task(error) => error.into(),
            SheetError::Read(sheet::Error::Io(error)) => error.into(),
            SheetError::Read(sheet::Error::Task(error)) => error.into(),
            SheetError::Read(error) if error.wants_password() => Self::new(t!("This file is password-protected.")),
            SheetError::Read(error) => match error.of_reader() {
                Some(words) => Self::new(t!("This workbook is damaged, or isn't a workbook inside.")).with_raw(&words),
                None => Self::new(error.to_string()),
            },
        }
    }
}

/// What came of reading the sheet.
enum Load {
    Waiting(Entity<Waiting>),
    /// There is nothing in it.
    Empty,
    /// It couldn't be read, and why.
    Failed(Trouble),
    /// Its table is there to see.
    Ready,
}

/// A workbook's sheets by name.
#[derive(Debug, PartialEq, Eq)]
struct Sheets {
    names: Vec<String>,
    /// The one that is shown, or that couldn't be read.
    at: usize,
}

/// A sheet of a workbook as a table, and the others to pick from.
pub struct SheetPreview {
    entry: FileEntry,
    source: SheetSource,
    load: Load,
    table: Entity<Table>,
    /// What there is to pick from, once one of them was read.
    sheets: Option<Sheets>,
    reading: Option<Task<()>>,
    /// The workbook was written since that read began.
    again: bool,
}

impl SheetPreview {
    /// The workbook `entry`, read in the background.
    pub fn new(entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let source: SheetSource = Arc::new(|path, sheet| Box::pin(sheet::inspect_sheet(path, sheet)));
        Self::with_source(entry, source, window, cx)
    }

    /// [`SheetPreview::new`] reading through `source` (tests pass fakes).
    fn with_source(entry: &FileEntry, source: SheetSource, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            entry: entry.clone(),
            source,
            load: Self::waiting(entry, cx),
            table: cx.new(|cx| Table::new(entry.name.clone().into(), window, cx)),
            sheets: None,
            reading: None,
            again: false,
        };
        this.read(None, window, cx);
        this
    }

    /// What shows until a sheet was read for the first time.
    fn waiting(entry: &FileEntry, cx: &mut Context<Self>) -> Load {
        let what = if is_archived(entry) {
            t!("Extracting from the archive…")
        } else {
            t!("Reading the table…")
        };
        Load::Waiting(cx.new(|cx| Waiting::new(entry, Some(what), cx)))
    }

    /// Reads the sheet at `index`, or the first one, instead of what is being read. What is on screen stays until then.
    fn read(&mut self, index: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.again = false;
        let (file, source) = (sources(cx).file_of(&self.entry), self.source.clone());
        self.reading = Some(cx.spawn_in(window, async move |this, cx| {
            let read = match file.await {
                Ok(file) => on_core::try_run(source(file, index)).await,
                Err(error) => Err(SheetError::Copy(error)),
            };
            this.update_in(cx, |this, window, cx| this.has_read(index, read, window, cx))
                .ok();
        }));
    }

    /// The sheet asked for at `index` was read, or couldn't be.
    fn has_read(
        &mut self,
        index: Option<usize>,
        read: Result<Sheet, SheetError>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.reading = None;
        self.load = match read {
            Ok(sheet) => self.show(sheet, window, cx),
            Err(error) => {
                if let (Some(sheets), Some(index)) = (&mut self.sheets, index) {
                    sheets.at = index;
                }
                Load::Failed(Trouble::from(&error))
            }
        };
        if take(&mut self.again) {
            self.read_anew(window, cx);
        }
        cx.notify();
    }

    /// Shows `sheet` in the place of the one before. If that had its name, it is the same one, written since.
    fn show(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) -> Load {
        let Sheet { table, sheets, sheet } = sheet;
        let sheets = Sheets {
            names: sheets,
            at: sheet,
        };
        let is_empty = table.columns.is_empty();
        let is_another = self.sheets.as_ref().and_then(Sheets::name) != sheets.name();
        self.sheets = Some(sheets);
        self.table.update(cx, |shown, cx| {
            if is_another || is_empty {
                shown.start_over(window, cx);
            }
            if !is_empty {
                shown.show(table, window, cx);
            }
        });
        if is_empty { Load::Empty } else { Load::Ready }
    }

    /// Reads the sheet again that is shown, or that couldn't be read.
    fn read_anew(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read(self.sheets.as_ref().map(|sheets| sheets.at), window, cx);
    }

    /// Reads the sheet anew, after it couldn't be.
    fn try_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load = Self::waiting(&self.entry, cx);
        self.read_anew(window, cx);
        cx.notify();
    }

    /// The sheet's tab was pressed.
    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let is_shown = self.sheets.as_ref().is_some_and(|sheets| sheets.at == index);
        if !is_shown || matches!(self.load, Load::Failed(_)) {
            self.read(Some(index), window, cx);
        }
    }

    /// The table, when there is one to see.
    fn table(&self) -> Option<&Entity<Table>> {
        matches!(self.load, Load::Ready).then_some(&self.table)
    }

    /// The sheets as tabs, when there is more than one.
    fn picker(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let t = theme::tokens(cx);
        let Sheets { names, at } = self.sheets.as_ref().filter(|sheets| sheets.names.len() > 1)?;
        let tabs = names.iter().enumerate().map(|(i, name)| {
            let active = i == *at;
            let fill = match (active, t.dark) {
                (true, true) => t.foreground.opacity(0.12),
                (true, false) => t.background,
                (false, _) => t.background.opacity(0.),
            };
            let look = ButtonCustomVariant::new(cx)
                .color(fill)
                .foreground(if active { t.primary } else { t.muted_foreground })
                .hover(t.accent)
                .active(t.accent);
            Button::new(("sheet-tab", i))
                .role(Role::Tab)
                .aria_selected(active)
                .custom(look)
                .compact()
                .flex_none()
                .h(px(24.))
                .px(space(2.))
                .text_size(theme::size::XXS)
                .when(active, |tab| tab.font_weight(FontWeight::MEDIUM))
                .label(isolate(name.clone()))
                .selected(active)
                .accessibility_label(SharedString::from(name.clone()))
                .on_click(cx.listener(move |this, _, window, cx| this.pick(i, window, cx)))
        });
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
                .children(tabs),
        )
    }

    /// The bar: what the table is, the sheets, and the box that filters the rows. None while there is nothing of that.
    fn bar(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let picker = self.picker(cx);
        let table = self.table().map(|table| table.read(cx));
        if table.is_none() && picker.is_none() {
            return None;
        }
        Some(
            bar(theme::tokens(cx))
                .children(table.and_then(|table| table.facts(cx)))
                .children(picker)
                .children(table.map(|table| bar_end().child(table.filter_box(cx)))),
        )
    }
}

impl Sheets {
    /// The name of the one that is shown.
    fn name(&self) -> Option<&str> {
        self.names.get(self.at).map(String::as_str)
    }
}

/// "This sheet is empty." in the middle of the pane.
fn nothing_there(cx: &App) -> impl IntoElement + use<> {
    let empty = t!("This sheet is empty.");
    middle("preview-empty", Role::Status, empty.clone(), cx).child(empty)
}

impl Previewer for SheetPreview {
    fn is_ready(&self, _: &App) -> bool {
        !matches!(self.load, Load::Waiting(_))
    }

    fn page(&mut self, page: Page, cx: &mut Context<Self>) -> bool {
        self.table()
            .is_some_and(|table| table.update(cx, |table, cx| table.page(page, cx)))
    }

    fn searched(&self, cx: &App) -> Option<Searched> {
        self.table()?.read(cx).searched(cx)
    }

    fn renew(&mut self, entry: &FileEntry, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.entry = entry.clone();
        // What is being read is wanted still, such as another sheet.
        if self.reading.is_some() {
            self.again = true;
        } else {
            self.read_anew(window, cx);
        }
        true
    }
}

impl Render for SheetPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.load {
            Load::Waiting(waiting) => waiting.clone().into_any_element(),
            Load::Empty => nothing_there(cx).into_any_element(),
            Load::Failed(trouble) => {
                let told = Told::new(trouble).or_again(cx.listener(|this, _, window, cx| this.try_again(window, cx)));
                cant_show(&self.entry, told, cx).into_any_element()
            }
            Load::Ready => self.table.clone().into_any_element(),
        };
        let part = self.table().and_then(|table| table.read(cx).how_much(cx));
        col()
            .id("sheet-preview")
            .role(Role::Group)
            .aria_label(t!("Table of {name}", name = self.entry.name.clone()))
            .test_support()
            .size_full()
            .min_h_0()
            .text_start()
            .children(self.bar(cx))
            .child(div().w_full().flex_1().min_h_0().child(body))
            .children(part.map(|part| foot("sheet-status", theme::tokens(cx)).child(part)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::preview::sources::{Sources, init_with};
    use crate::testing::{self, entry_of, frames, has, has_id, table_of};
    use glint_core::archive::{Damage, Failure};
    use glint_core::data_lens::ColumnKind;
    use glint_model::entries::attr;
    use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt};
    use gpui_kit::{TestAppContext, VisualTestContext};
    use std::rc::Rc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, PoisonError};

    /// The workbooks read: each one's file, and which of its sheets.
    type Asked = Arc<Mutex<Vec<(PathBuf, Option<usize>)>>>;

    const SHEETS: [&str; 2] = ["Sales", "المبيعات"];

    /// The sheet at `at` of a workbook of two, the second one named in Arabic.
    fn sheet_at(at: usize) -> Sheet {
        let (columns, rows): (&[_], &[&[&str]]) = if at == 0 {
            (
                &[
                    ("item", ColumnKind::Text),
                    ("qty", ColumnKind::Number),
                    ("paid", ColumnKind::Boolean),
                ],
                &[&["pen", "10", "true"], &["book", "2", "false"], &["قلم", "300", "true"]],
            )
        } else {
            (
                &[("البند", ColumnKind::Text), ("الكمية", ColumnKind::Number)],
                &[&["دفتر", "5"], &["حقيبة", "9"]],
            )
        };
        Sheet {
            table: table_of("XLSX", columns, rows),
            sheets: SHEETS.map(str::to_owned).to_vec(),
            sheet: at,
        }
    }

    struct Opened {
        view: Entity<SheetPreview>,
        visual: VisualTestContext,
        asked: Asked,
    }

    /// Opens `entry`, whose sheets read as `answer` says.
    fn open_entry(
        cx: &mut TestAppContext,
        entry: FileEntry,
        answer: impl Fn(usize) -> Result<Sheet, sheet::Error> + Send + Sync + 'static,
    ) -> Opened {
        let asked = Asked::default();
        let log = asked.clone();
        let source: SheetSource = Arc::new(move |path, sheet| {
            log.lock().unwrap_or_else(PoisonError::into_inner).push((path, sheet));
            let answer = answer(sheet.unwrap_or(0));
            Box::pin(async move { answer })
        });
        let (visual, view) = testing::open_window(cx, move |window, cx| {
            cx.new(|cx| SheetPreview::with_source(&entry, source, window, cx))
        });
        let mut opened = Opened { view, visual, asked };
        opened.settle();
        opened
    }

    fn open(
        cx: &mut TestAppContext,
        answer: impl Fn(usize) -> Result<Sheet, sheet::Error> + Send + Sync + 'static,
    ) -> Opened {
        cx.update(testing::init);
        open_entry(cx, entry_of(r"C:\data\book.xlsx"), answer)
    }

    impl Opened {
        /// Lets the read that is under way end.
        fn settle(&mut self) {
            let view = self.view.clone();
            testing::settle(&mut self.visual, "the sheet", |cx| {
                view.read_with(cx, |v, _| v.reading.is_none())
            });
            frames(&mut self.visual);
        }

        fn pick(&mut self, sheet: usize) {
            self.visual.update(|window, cx| window.click(("sheet-tab", sheet), cx));
            self.settle();
        }

        /// Types `text` in the filter.
        fn filter(&mut self, text: &str) {
            self.visual.update(|window, cx| {
                let filter = self.view.read(cx).table.read(cx).filter().clone();
                filter.update(cx, |filter, cx| filter.focus(window, cx));
                window.input(text, cx);
            });
            frames(&mut self.visual);
        }

        /// The first cell of each row that is shown.
        fn items(&self) -> Vec<String> {
            let cells = self.view.read_with(&self.visual, |v, cx| v.table.read(cx).cells(cx));
            cells.into_iter().filter_map(|row| row.into_iter().next()).collect()
        }

        /// The sheets there are to pick from, from left to right, and which of them is shown.
        fn tabs(&mut self) -> Vec<(String, bool)> {
            self.visual.update(|window, cx| {
                window.render_frame(cx);
                let named = |tab: &ElementSnapshot| {
                    let name = tab.label().unwrap_or_default().to_owned();
                    (name, tab.selected() == Some(true))
                };
                window.find_all_by_role(Role::Tab).iter().map(named).collect()
            })
        }

        /// The sheets that were asked for.
        fn asked(&self) -> Vec<Option<usize>> {
            let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
            asked.iter().map(|(_, sheet)| *sheet).collect()
        }

        fn has_rows_to_filter(&mut self) -> bool {
            let searched = self.view.read_with(&self.visual, |v, cx| v.searched(cx).is_some());
            assert_eq!(has(&mut self.visual, "Filter rows…"), searched);
            searched
        }
    }

    #[gpui_kit::test]
    fn the_first_sheet_shows_as_a_table_with_its_sheets_as_tabs(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        cx.update(testing::init);
        testing::set_rtl(true);
        let mut book = open_entry(cx, entry_of(r"C:\data\book.xlsx"), |at| Ok(sheet_at(at)));
        let format = has(&mut book.visual, "XLSX");
        let counts = has(&mut book.visual, "3 columns · 3 rows");
        let arabic = has(&mut book.visual, "قلم");
        let tabs = book.tabs();
        let can_filter = book.has_rows_to_filter();
        testing::set_rtl(false);
        assert_eq!((format, counts, arabic, can_filter), (true, true, true, true));
        assert_eq!(
            tabs,
            [(SHEETS[1].to_owned(), false), (SHEETS[0].to_owned(), true)],
            "the first one is at the right"
        );
        assert_eq!(book.asked(), [None]);
        assert_eq!(book.items(), ["pen", "book", "قلم"]);
        assert!(!has_id(&mut book.visual, "sheet-status"), "all of it is there to see");
    }

    #[gpui_kit::test]
    fn a_sheet_that_is_cut_says_how_much_of_it_is_shown(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let mut book = open(cx, |at| {
            let mut sheet = sheet_at(at);
            (sheet.table.total_rows, sheet.table.total_columns) = (5000, 300);
            Ok(sheet)
        });
        assert!(has(&mut book.visual, "300 columns · 5,000 rows"));
        let part = testing::by_id(&mut book.visual, "table-part");
        assert_eq!(part.label(), Some("First 3 rows · First 3 columns"));
    }

    #[gpui_kit::test]
    fn escape_in_the_filter_shows_every_row_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let mut book = open(cx, |at| Ok(sheet_at(at)));
        book.filter("bo");
        assert_eq!(book.items(), ["book"]);
        testing::press(&mut book.visual, "escape");
        frames(&mut book.visual);
        assert_eq!(book.items().len(), 3, "the filter is gone, and so is what it hid");
    }

    #[gpui_kit::test]
    fn picking_a_sheet_reads_it_and_starts_the_filter_over(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let mut book = open(cx, |at| Ok(sheet_at(at)));
        book.filter("bo");
        assert!(has(&mut book.visual, "3 columns · 1 of 3 rows"));
        book.pick(1);
        assert_eq!(book.asked(), [None, Some(1)]);
        assert_eq!(book.items(), ["دفتر", "حقيبة"]);
        assert!(has(&mut book.visual, "2 columns · 2 rows"));
        // The sheet that is showing isn't read for a press on its tab.
        book.pick(1);
        assert_eq!(book.asked().len(), 2);
    }

    /// The same sheet of a workbook that was written since is as it was looked at. Another one in its place isn't.
    #[gpui_kit::test]
    fn a_workbook_written_since_has_its_sheet_read_again(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        // What the sheets are called, and what is in the second row.
        let written = Arc::new(Mutex::new((SHEETS, "book")));
        let there = written.clone();
        let mut book = open(cx, move |at| {
            let (names, item) = *there.lock().unwrap_or_else(PoisonError::into_inner);
            let mut sheet = sheet_at(at);
            sheet.sheets = names.map(str::to_owned).to_vec();
            item.clone_into(&mut sheet.table.rows[1][0]);
            Ok(sheet)
        });
        book.filter("p");
        assert_eq!(book.items(), ["pen"]);
        let entry = FileEntry {
            modified: 2,
            ..entry_of(r"C:\data\book.xlsx")
        };
        let save = |book: &mut Opened, names, item| {
            *written.lock().unwrap_or_else(PoisonError::into_inner) = (names, item);
            let view = book.view.clone();
            let renews = view.update_in(&mut book.visual, |v, window, cx| v.renew(&entry, window, cx));
            assert!(renews, "the view is kept");
            book.settle();
        };
        save(&mut book, SHEETS, "paper");
        assert_eq!(book.asked(), [None, Some(0)]);
        assert_eq!(book.items(), ["pen", "paper"]);
        save(&mut book, ["Prices", "Sales"], "clip");
        assert_eq!(book.items(), ["pen", "clip", "قلم"], "nothing is filtered");
        assert_eq!(book.tabs()[0].0, "Prices");
    }

    #[gpui_kit::test]
    fn an_empty_sheet_says_so_and_leaves_the_others_to_pick(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let mut book = open(cx, |at| {
            let mut sheet = sheet_at(at);
            if at == 1 {
                sheet.table = table_of("XLSX", &[], &[]);
            }
            Ok(sheet)
        });
        book.filter("bo");
        book.pick(1);
        assert!(has(&mut book.visual, "This sheet is empty."));
        assert!(!book.has_rows_to_filter());
        book.pick(0);
        assert_eq!(book.items().len(), 3, "the filter was for the sheet before");
    }

    #[gpui_kit::test]
    fn a_workbook_that_cannot_be_read_says_why(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let mut book = open(cx, |_| Err(sheet::Error::TooBig));
        let line = format!("Can't show this file · {}", sheet::Error::TooBig);
        assert!(has(&mut book.visual, &line));
        assert!(!has(&mut book.visual, "Try again"));
        assert!(!book.has_rows_to_filter());
    }

    /// The sheets that can be read are still there to pick from when one of them can't.
    #[gpui_kit::test]
    fn a_sheet_that_cannot_be_read_leaves_the_others_to_pick(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        let held = Arc::new(AtomicBool::new(true));
        let holds = held.clone();
        let mut book = open(cx, move |at| {
            if at == 1 && holds.load(Ordering::Relaxed) {
                return Err(std::io::Error::from_raw_os_error(32).into());
            }
            Ok(sheet_at(at))
        });
        book.pick(1);
        assert!(has_id(&mut book.visual, "preview-failed"));
        let shown = |book: &mut Opened| book.tabs().iter().position(|(_, shown)| *shown);
        assert_eq!(shown(&mut book), Some(1));
        assert!(!book.has_rows_to_filter());

        book.pick(0);
        assert_eq!((shown(&mut book), book.items().len()), (Some(0), 3));
        book.pick(1);
        // The app that had the file lets go of it.
        held.store(false, Ordering::Relaxed);
        book.visual.update(|window, cx| window.click("preview-try-again", cx));
        book.settle();
        assert_eq!((shown(&mut book), book.items().len()), (Some(1), 2));
        assert!(book.has_rows_to_filter());
    }

    #[gpui_kit::test]
    fn a_workbook_in_an_archive_is_read_from_a_copy_of_it(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        cx.update(testing::init);
        let mut entry = entry_of(r"C:\data\pack.zip\book.xlsx");
        entry.attrs = attr::IN_ARCHIVE;
        let copies = |cx: &mut TestAppContext, copy: fn() -> Result<PathBuf, ArchiveError>| {
            cx.update(|cx| {
                let mut fakes: Sources = sources(cx);
                fakes.extract = Rc::new(move |_| Box::pin(async move { copy() }));
                init_with(cx, fakes);
            });
        };
        copies(cx, || Ok(PathBuf::from(r"C:\temp\book.xlsx")));
        let mut book = open_entry(cx, entry.clone(), |at| Ok(sheet_at(at)));
        book.pick(1);
        let asked = book.asked.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let copy = PathBuf::from(r"C:\temp\book.xlsx");
        assert_eq!(asked, [(copy.clone(), None), (copy, Some(1))]);

        copies(cx, || {
            Err(ArchiveError::Archive(
                Failure::Damaged(Damage::Zip("bad header".into())).into(),
            ))
        });
        let mut book = open_entry(cx, entry, |at| Ok(sheet_at(at)));
        assert!(has_id(&mut book.visual, "preview-failed"));
        assert_eq!(book.asked().len(), 0);
    }

    #[gpui_kit::test]
    fn what_the_workbooks_reader_says_is_only_in_the_details(cx: &mut TestAppContext) {
        let _guard = testing::lock();
        testing::set_rtl(false);
        cx.update(testing::init);
        let path = std::env::temp_dir().join(format!("glint-sheet-broken-{}.xlsx", std::process::id()));
        std::fs::write(&path, b"no workbook").expect("the temp file");
        let entry = entry_of(&glint_model::paths::into_text(&path));
        let (mut visual, view) =
            testing::open_window(cx, move |window, cx| cx.new(|cx| SheetPreview::new(&entry, window, cx)));
        testing::settle(&mut visual, "the failure", |cx| {
            view.read_with(cx, |v, _| matches!(v.load, Load::Failed(_)))
        });
        std::fs::remove_file(&path).expect("nobody has it open");
        assert!(has(
            &mut visual,
            "Can't show this file · This workbook is damaged, or isn't a workbook inside."
        ));
        assert!(!has_id(&mut visual, "preview-error"));
        visual.update(|window, cx| window.click("preview-error-details", cx));
        frames(&mut visual);
        let words = testing::by_id(&mut visual, "preview-error").label().map(str::to_string);
        assert!(words.is_some_and(|words| words.contains("Zip")), "the reader's words");
    }
}
