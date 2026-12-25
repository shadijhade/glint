use super::*;
use crate::components::preview::sources::{Sources, init_with};
use crate::components::preview::{Found, spot};
use crate::platform::pickers::{self, Kind};
use crate::testing::{self, Scratch, entry_of, frames, has, has_id, table_of};
use glint_core::archive::{Damage, Failure};
use glint_core::data_lens::ColumnKind;
use glint_model::entries::attr;
use glint_model::paths::into_text;
use gpui_kit::test::{ElementSnapshot, TestQueryExt as _, TestWindowExt};
use gpui_kit::{TestAppContext, VisualTestContext};
use std::cell::Cell;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// The workbooks read: each one's file, and which of its sheets.
type Asked = Arc<Mutex<Vec<(PathBuf, Option<usize>)>>>;

/// The sheets saved: each one's workbook, its name, and the file it was saved as.
type Saved = Arc<Mutex<Vec<(PathBuf, String, PathBuf)>>>;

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
    saved: Saved,
    /// Lets a save as `slow.csv` end.
    release: async_channel::Sender<()>,
}

/// Opens `entry`, whose sheets read as `answer` says.
fn open_entry(
    cx: &mut TestAppContext,
    entry: FileEntry,
    answer: impl Fn(usize) -> Result<Sheet, sheet::Error> + Send + Sync + 'static,
) -> Opened {
    let (asked, saved) = (Asked::default(), Saved::default());
    let (log, record) = (asked.clone(), saved.clone());
    let (release, held) = async_channel::bounded::<()>(1);
    let workbooks = Workbooks {
        read: Rc::new(move |path, sheet| {
            log.lock().unwrap_or_else(PoisonError::into_inner).push((path, sheet));
            let answer = answer(sheet.unwrap_or(0));
            Box::pin(async move { answer })
        }),
        // A file is saved or not as its name says.
        save: Rc::new(move |path, sheet, to| {
            let (is_slow, is_locked) = (to.ends_with("slow.csv"), to.ends_with("locked.csv"));
            record
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push((path, sheet, to));
            let held = held.clone();
            Box::pin(async move {
                if is_slow {
                    held.recv().await.expect("the test lets it go");
                }
                if is_locked {
                    return Err(io::Error::from_raw_os_error(32).into());
                }
                Ok(())
            })
        }),
    };
    let (visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| SheetPreview::with_workbooks(&entry, workbooks, window, cx).at(Place::Pane, window, cx))
    });
    let mut opened = Opened {
        view,
        visual,
        asked,
        saved,
        release,
    };
    opened.settle();
    opened
}

fn open(
    cx: &mut TestAppContext,
    answer: impl Fn(usize) -> Result<Sheet, sheet::Error> + Send + Sync + 'static,
) -> Opened {
    cx.update(testing::init);
    open_entry(cx, sized(entry_of(r"C:\data\book.xlsx")), answer)
}

/// `entry` as a file with something in it.
fn sized(entry: FileEntry) -> FileEntry {
    FileEntry { size: 100, ..entry }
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

    /// How tall each row that is shown is.
    fn heights(&mut self) -> Vec<Pixels> {
        let rows = 0..self.items().len();
        let height = |row| testing::by_id(&mut self.visual, ("row", row)).bounds().size.height;
        rows.map(height).collect()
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

    /// Asks to save the sheet that is shown, with a picker that answers `picked`: nothing is a cancel. Returns whether
    /// that is over, which [`Opened::until_saved`] waits for.
    fn save(&mut self, picked: &[&str]) -> Rc<Cell<bool>> {
        pickers::fake::answer_with(vec![Ok(picked.iter().map(|&path| path.to_owned()).collect())]);
        let over = Rc::new(Cell::new(false));
        let (view, ended) = (self.view.clone(), over.clone());
        self.visual.update(|window, cx| {
            let saving = view.update(cx, |view, cx| view.save_sheet(window, cx));
            let told = window.spawn(cx, async move |_| {
                saving.await;
                ended.set(true);
            });
            told.detach();
        });
        over
    }

    /// Waits for a save to be over, and for the notices that it took down to leave.
    fn until_saved(&mut self, over: &Rc<Cell<bool>>) {
        testing::settle(&mut self.visual, "the save", |_| over.get());
        testing::settle_notifications(&mut self.visual);
    }

    fn saved(&self) -> Vec<(PathBuf, String, PathBuf)> {
        self.saved.lock().unwrap_or_else(PoisonError::into_inner).clone()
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
    book.filter("zzz");
    assert!(has(&mut book.visual, "300 columns · 0 of the first 3 rows"));
    assert!(has(&mut book.visual, "None of the first 3 rows match."));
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

/// Row `row` of the sheet called `sheet`, with `words` at the start of its line.
fn found(sheet: &str, row: u32, words: &str) -> Found {
    Found {
        path: r"C:\data\book.xlsx".into(),
        at: FoundAt::Row(SheetRow {
            sheet: sheet.into(),
            row,
            first: Some(0..words.len()),
            words: words.into(),
        }),
    }
}

impl Opened {
    /// A search's line pressed in the list.
    fn press_found(&mut self, found: Found) {
        self.visual.update(|_, cx| spot(cx, found));
        self.settle();
    }

    /// The first row and the first column that are selected.
    fn selected(&self) -> Option<(usize, usize)> {
        let table = self.view.read_with(&self.visual, |view, _| view.table.clone());
        let selected = table.read_with(&self.visual, Table::selected)?;
        Some((*selected.0.start(), *selected.1.start()))
    }
}

#[gpui_kit::test]
fn what_a_search_found_is_shown_in_its_own_sheet(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    cx.update(|cx| spot(cx, found(SHEETS[1], 2, "حقيبة")));
    let mut book = open_entry(cx, sized(entry_of(r"C:\data\book.xlsx")), |at| Ok(sheet_at(at)));
    assert_eq!(book.asked(), [None, Some(1)]);
    assert_eq!((book.items().len(), book.selected()), (2, Some((1, 0))));

    book.press_found(found(SHEETS[0], 3, "قلم"));
    assert_eq!((book.items().len(), book.selected()), (3, Some((2, 0))));
    assert_eq!(book.asked(), [None, Some(1), Some(0)]);
    // In the sheet that is shown nothing has to be read.
    book.press_found(found(SHEETS[0], 1, "pen"));
    assert_eq!(book.selected(), Some((0, 0)));
    // One that has been renamed or hidden since.
    book.press_found(found("Costs", 2, "book"));
    assert_eq!(book.selected(), None);
    assert_eq!(book.asked().len(), 3);
}

#[gpui_kit::test]
fn a_press_on_the_sheet_still_shown_calls_off_the_one_being_read(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut book = open(cx, |at| Ok(sheet_at(at)));
    book.filter("bo");
    book.visual.update(|window, cx| {
        window.click(("sheet-tab", 1_usize), cx);
        window.click(("sheet-tab", 0_usize), cx);
    });
    book.settle();
    assert_eq!(book.items(), ["book"], "it is still filtered");
}

/// A cell has the lines that were typed in it with Alt+Enter, and each row has room for those of its own.
#[gpui_kit::test]
fn a_row_is_as_tall_as_the_lines_in_its_cells(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut book = open(cx, |_| {
        let columns = ["编号", "名称", "变动"].map(|name| (name, ColumnKind::Text));
        let rows: [&[&str]; 4] = [
            &["A-1", "笔记本电脑", ""],
            &["A-2", "激光打印机\n（二楼）", "报废"],
            &["A-3", "会议桌", "原部门：行政部\r\n新部门：财务部\r\n\r\n十二月一日\n"],
            &["A-4", "", "无"],
        ];
        Ok(Sheet {
            table: table_of("XLSX", &columns, &rows),
            sheets: vec!["变动登记表".to_owned()],
            sheet: 0,
        })
    });
    let heights = book.heights();
    let (one, line) = (heights[0], heights[1] - heights[0]);
    assert!(line > px(12.), "a line has room for its letters: {line}");
    assert_eq!(heights, [one, one + line, one + line * 3., one]);
    book.filter("A-3");
    assert_eq!(book.heights(), [one + line * 3.], "the first row now");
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

/// No reader opens a workbook of no bytes, which isn't a damaged one. It keeps its filter for what is written to it.
#[gpui_kit::test]
fn a_workbook_emptied_and_written_again_says_it_is_empty_and_keeps_its_filter(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let is_emptied = Arc::new(AtomicBool::new(false));
    let emptied = is_emptied.clone();
    let mut book = open(cx, move |at| {
        if emptied.load(Ordering::SeqCst) {
            return Err(sheet::Error::TooBig);
        }
        Ok(sheet_at(at))
    });
    book.filter("bo");
    let shown = book.items();
    let written = |book: &mut Opened, size| {
        is_emptied.store(size == 0, Ordering::SeqCst);
        let entry = FileEntry {
            size,
            ..entry_of(r"C:\data\book.xlsx")
        };
        let renews = |view: &mut SheetPreview, window: &mut Window, cx: &mut Context<SheetPreview>| {
            view.renew(&entry, window, cx)
        };
        assert!(book.view.update_in(&mut book.visual, renews));
        testing::settle(&mut book.visual, "it is read", |cx| {
            book.view.read_with(cx, |view, _| view.reading.is_none())
        });
    };
    written(&mut book, 0);
    assert!(has(&mut book.visual, "This file is empty."));
    written(&mut book, 100);
    assert_eq!(book.items(), shown);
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
            return Err(io::Error::from_raw_os_error(32).into());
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
    let dir = Scratch::new("sheet-broken");
    let path = dir.join("broken.xlsx");
    std::fs::write(&path, b"no workbook").expect("the temp file");
    let entry = sized(entry_of(&into_text(&path)));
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

#[gpui_kit::test]
fn the_sheet_shown_is_saved_where_the_picker_says(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut book = open(cx, |at| Ok(sheet_at(at)));
    assert!(book.view.read_with(&book.visual, Previewer::saves_csv));
    let over = book.save(&[r"D:\out\sales.csv"]);
    book.until_saved(&over);
    let asked = pickers::fake::asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(
        asked[0].kind,
        Kind::Save {
            file_name: "book - Sales.csv".into()
        },
        "named as the workbook and the sheet"
    );
    let options = &asked[0].options;
    assert_eq!(options.title.as_deref(), Some("Save as CSV"));
    assert_eq!(options.start.as_deref(), Some(r"C:\data"), "beside the workbook");
    assert_eq!(options.filters.len(), 1);
    assert_eq!(options.filters[0].spec(), "*.csv");
    let (workbook, out) = (PathBuf::from(r"C:\data\book.xlsx"), PathBuf::from(r"D:\out"));
    assert_eq!(
        book.saved(),
        [(workbook.clone(), "Sales".to_owned(), out.join("sales.csv"))]
    );
    assert_eq!(testing::notices(&mut book.visual), 1, "it says so");

    // Another sheet is saved by its own name.
    book.pick(1);
    let over = book.save(&[r"D:\out\other.csv"]);
    book.until_saved(&over);
    let name = "book - المبيعات.csv".to_owned();
    assert_eq!(pickers::fake::asked()[0].kind, Kind::Save { file_name: name });
    assert_eq!(
        book.saved()[1],
        (workbook, "المبيعات".to_owned(), out.join("other.csv"))
    );
}

#[gpui_kit::test]
fn a_save_that_is_cancelled_or_fails_writes_nothing_more(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut book = open(cx, |at| Ok(sheet_at(at)));
    let over = book.save(&[]);
    book.until_saved(&over);
    assert_eq!((book.saved().len(), testing::notices(&mut book.visual)), (0, 0));

    let over = book.save(&[r"D:\out\locked.csv"]);
    book.until_saved(&over);
    assert_eq!((book.saved().len(), testing::notices(&mut book.visual)), (1, 1));
}

/// A big workbook takes a while to read. The notice of that is gone once it is saved.
#[gpui_kit::test]
fn a_save_that_takes_long_says_that_it_is_under_way(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut book = open(cx, |at| Ok(sheet_at(at)));
    let over = book.save(&[r"D:\out\slow.csv"]);
    book.visual.run_until_parked();
    assert_eq!(testing::notices(&mut book.visual), 0, "not at once");
    book.visual.executor().advance_clock(Duration::from_secs(1));
    book.visual.run_until_parked();
    assert_eq!(testing::notices(&mut book.visual), 1);
    assert!(!over.get());

    book.release.send_blocking(()).expect("the save waits for it");
    book.until_saved(&over);
    assert_eq!(testing::notices(&mut book.visual), 1, "what came of it, in its place");
}

/// Its copy is in a folder of Glint's, where nobody wants the file: Windows begins where a file was saved last.
#[gpui_kit::test]
fn a_workbook_in_an_archive_is_saved_from_its_copy(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    cx.update(testing::init);
    let mut entry = entry_of(r"C:\data\pack.zip\book.xlsx");
    entry.attrs = attr::IN_ARCHIVE;
    cx.update(|cx| {
        let mut fakes: Sources = sources(cx);
        fakes.extract = Rc::new(|_| Box::pin(async { Ok(PathBuf::from(r"C:\temp\book.xlsx")) }));
        init_with(cx, fakes);
    });
    let mut book = open_entry(cx, entry, |at| Ok(sheet_at(at)));
    let over = book.save(&[r"D:\out\sales.csv"]);
    book.until_saved(&over);
    assert_eq!(pickers::fake::asked()[0].options.start, None);
    let saved = (
        r"C:\temp\book.xlsx".into(),
        "Sales".to_owned(),
        r"D:\out\sales.csv".into(),
    );
    assert_eq!(book.saved(), [saved]);
}

#[gpui_kit::test]
fn there_is_nothing_to_save_of_a_sheet_that_is_not_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut book = open(cx, |at| match at {
        0 => Ok(Sheet {
            table: table_of("XLSX", &[], &[]),
            ..sheet_at(0)
        }),
        _ => Err(sheet::Error::NoSheet),
    });
    let saves = |book: &Opened| book.view.read_with(&book.visual, Previewer::saves_csv);
    assert!(!saves(&book), "an empty sheet");
    book.pick(1);
    assert!(!saves(&book), "one that couldn't be read");
    let over = book.save(&[r"D:\out\sales.csv"]);
    book.until_saved(&over);
    assert_eq!(
        (book.saved().len(), pickers::fake::asked().len()),
        (0, 0),
        "nothing is asked"
    );
}
