use super::*;
use crate::components::preview::tests::{Env, setup as preview_setup};
use crate::testing::{self, choose, click, entry_of, frames, has, has_id, table_of};
use glint_core::data_lens::{ColumnKind, ReadAs, Split};
use glint_model::delimited::Delimiter;
use glint_model::entries::FileEntry;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt};
use gpui_kit::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point};
use std::fmt::Write as _;
use std::sync::{Mutex, PoisonError};

/// What was chosen for each read of the file.
#[derive(Clone, Default)]
struct Asked(Arc<Mutex<Vec<Choices>>>);

impl Asked {
    fn note(&self, chosen: Choices) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).push(chosen);
    }

    /// What was chosen for the last of them.
    fn last(&self) -> Choices {
        self.all().pop().expect("the file was read")
    }

    fn all(&self) -> Vec<Choices> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

struct Opened {
    view: Entity<DelimitedPreview>,
    visual: VisualTestContext,
    asked: Asked,
}

/// Opens the file at `path`, which reads as `answer` says for what is chosen.
fn open(
    cx: &mut TestAppContext,
    path: &str,
    answer: impl Fn(&Choices) -> Result<TablePreview, data_lens::Error> + Send + Sync + 'static,
) -> Opened {
    cx.update(testing::init);
    let asked = Asked::default();
    let log = asked.clone();
    let source: TableSource = Arc::new(move |_, chosen| {
        let answer = answer(&chosen);
        log.note(chosen);
        Box::pin(async move { answer })
    });
    let entry = entry_of(path);
    let (visual, view) = testing::open_window(cx, move |window, cx| {
        cx.new(|cx| DelimitedPreview::with_source(&entry, source, window, cx))
    });
    let mut opened = Opened { view, visual, asked };
    opened.settle();
    opened
}

/// Three files as a CSV whose first row names the columns, read as it is chosen.
fn files(chosen: &Choices) -> TablePreview {
    let split = Split {
        delimiter: chosen.delimiter.unwrap_or(Delimiter::Comma),
        header: chosen.header.unwrap_or(true),
    };
    let columns = [
        ("name", ColumnKind::Text),
        ("size", ColumnKind::Number),
        ("done", ColumnKind::Boolean),
    ];
    TablePreview {
        read_as: Some(ReadAs {
            encoding: chosen.encoding.clone(),
            guessed: false,
            split: Some(split),
        }),
        ..table_of(
            "CSV",
            &columns,
            &[
                &["alpha", "10", "true"],
                &["beta", "2", "false"],
                &["غاما", "300", "true"],
            ],
        )
    }
}

fn open_files(cx: &mut TestAppContext) -> Opened {
    open(cx, r"C:\data\files.csv", |chosen| Ok(files(chosen)))
}

impl Opened {
    /// Lets the read that is under way end.
    fn settle(&mut self) {
        let view = self.view.clone();
        testing::settle(&mut self.visual, "the table", |cx| {
            view.read_with(cx, |v, _| v.reading.is_none())
        });
        frames(&mut self.visual);
    }

    fn click(&mut self, id: &'static str) {
        click(&mut self.visual, id);
        frames(&mut self.visual);
    }

    /// Chooses `name` in the menu of the button `id`.
    fn choose(&mut self, id: &'static str, name: &str) {
        self.click(id);
        choose(&mut self.visual, name);
        self.settle();
    }

    /// The names of the menu's rows that are checked.
    fn checked(&self) -> Vec<String> {
        self.view.read_with(&self.visual, |v, cx| {
            v.menu.as_ref().expect("a menu is open").1.checked(cx)
        })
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
    fn names(&self) -> Vec<String> {
        let cells = self.view.read_with(&self.visual, |v, cx| v.table.read(cx).cells(cx));
        cells.into_iter().filter_map(|row| row.into_iter().next()).collect()
    }

    /// What a screen reader says for the element `id`. None when it isn't there.
    fn said(&mut self, id: &'static str) -> Option<String> {
        has_id(&mut self.visual, id).then(|| {
            let element = testing::by_id(&mut self.visual, id);
            element.label().unwrap_or_default().to_owned()
        })
    }

    /// The file was written: its listing has another time.
    fn written(&mut self) {
        let entry = FileEntry {
            modified: 2,
            ..entry_of(r"C:\data\files.csv")
        };
        let view = self.view.clone();
        let renews = view.update_in(&mut self.visual, |v, window, cx| v.renew(&entry, window, cx));
        assert!(renews, "the view is kept");
    }

    /// Presses the mark that sorts by the column at `ix`: from the largest, then from the smallest, then not.
    fn sort(&mut self, ix: usize) {
        self.visual.update(|window, cx| window.click(("icon-sort", ix), cx));
        frames(&mut self.visual);
    }

    /// How wide the column at `ix` is.
    fn width(&mut self, ix: usize) -> Pixels {
        self.visual
            .update(|window, _| window.find(("col-header", ix)).bounds().size.width)
    }

    /// Drags the end of the column at `ix` 40 px farther.
    fn widen(&mut self, ix: usize) {
        let header = self.visual.update(|window, _| window.find(("col-header", ix)).bounds());
        let edge = point(header.right() - px(2.), header.center().y);
        let visual = &mut self.visual;
        visual.simulate_mouse_down(edge, MouseButton::Left, Modifiers::none());
        for step in [px(10.), px(40.)] {
            let there = edge + point(step, px(0.));
            visual.simulate_mouse_move(there, MouseButton::Left, Modifiers::none());
        }
        let there = edge + point(px(40.), px(0.));
        visual.simulate_mouse_up(there, MouseButton::Left, Modifiers::none());
        frames(visual);
    }
}

fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

#[gpui_kit::test]
fn the_table_shows_its_rows_and_filters_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut file = open_files(cx);
    assert_eq!(file.said("table-format").as_deref(), Some("CSV"));
    assert_eq!(file.said("table-counts").as_deref(), Some("3 columns · 3 rows"));
    assert_eq!(file.names(), ["alpha", "beta", "غاما"]);
    assert!(has(&mut file.visual, "غاما"), "Arabic cells show");

    file.filter("fal");
    assert_eq!(file.names(), ["beta"], "any cell counts");
    assert_eq!(file.said("table-counts").as_deref(), Some("3 columns · 1 of 3 rows"));
    file.filter("x");
    assert_eq!(file.names().len(), 0);
    assert!(has(&mut file.visual, "No rows match."));
}

#[gpui_kit::test]
fn the_line_says_what_the_file_was_read_as(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut file = open_files(cx);
    assert_eq!(file.said("table-delimiter").as_deref(), Some("Comma"));
    assert_eq!(file.said("table-encoding").as_deref(), Some("UTF-8"));
    assert!(!has_id(&mut file.visual, "table-part"), "all of it is there to see");

    let guessed = |chosen: &Choices| {
        let read_as = ReadAs {
            encoding: Some("windows-1256".into()),
            guessed: true,
            split: Some(Split {
                delimiter: Delimiter::Semicolon,
                header: false,
            }),
        };
        Ok(TablePreview {
            total_rows: 1200,
            goes_on: true,
            read_as: Some(read_as),
            ..files(chosen)
        })
    };
    let mut file = open(cx, r"C:\data\old.csv", guessed);
    assert_eq!(
        file.said("table-counts").as_deref(),
        Some("3 columns · at least 1,200 rows")
    );
    assert_eq!(file.said("table-part").as_deref(), Some("First 3 rows"));
    assert_eq!(file.said("table-rest").as_deref(), Some("Open it to see the rest"));
    assert_eq!(file.said("table-delimiter").as_deref(), Some("Semicolon"));
    let encoding = testing::by_id(&mut file.visual, "table-encoding");
    assert_eq!(
        encoding.description(),
        Some("Detected as Arabic (Windows-1256): choose another")
    );
}

#[gpui_kit::test]
fn a_file_is_read_as_it_is_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut file = open_files(cx);
    assert_eq!(file.asked.all(), [Choices::default()]);
    file.click("table-delimiter");
    let rows = file.view.read_with(&file.visual, |v, cx| {
        v.menu.as_ref().expect("a menu is open").1.rows(cx)
    });
    let names: Vec<_> = rows.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Comma",
            "Semicolon",
            "Vertical bar",
            "Tab character",
            "First row names the columns"
        ]
    );
    assert_eq!(file.checked(), ["Comma", "First row names the columns"]);
    let button = testing::by_id(&mut file.visual, "table-delimiter");
    assert_eq!(button.expanded(), Some(true));

    choose(&mut file.visual, "Semi");
    file.settle();
    assert_eq!(file.said("table-delimiter").as_deref(), Some("Semicolon"));
    file.choose("table-delimiter", "First row");
    file.choose("table-encoding", "Windows-1256");
    let all = Choices {
        encoding: Some("windows-1256".into()),
        delimiter: Some(Delimiter::Semicolon),
        header: Some(false),
    };
    assert_eq!(file.asked.last(), all, "what was chosen before holds");
    file.click("table-delimiter");
    assert_eq!(file.checked(), ["Semicolon"]);
    testing::press(&mut file.visual, "escape");
    file.click("table-encoding");
    assert_eq!(file.checked(), ["Arabic (Windows-1256)"]);
}

#[gpui_kit::test]
fn json_lines_have_no_delimiter_to_choose(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut file = open(cx, r"C:\data\log.jsonl", |_| {
        Ok(TablePreview {
            read_as: Some(ReadAs {
                encoding: None,
                guessed: false,
                split: None,
            }),
            ..table_of("JSONL", &[("level", ColumnKind::Text)], &[&["info"]])
        })
    });
    assert!(!has_id(&mut file.visual, "table-delimiter"));
    assert_eq!(file.said("table-encoding").as_deref(), Some("UTF-8"));
}

/// Typing in the filter, choosing how the file is read, and a file that was written leave the columns as wide as they
/// were dragged and the rows sorted. The mark that sorts them knows it: each press goes on from the one before.
#[gpui_kit::test]
fn the_rows_stay_sorted_and_the_columns_as_wide_as_they_were_made(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut file = open_files(cx);
    let narrow = file.width(0);
    file.widen(0);
    let wide = file.width(0);
    assert!(wide > narrow + px(30.), "{narrow} and then {wide}");
    let (largest_first, smallest_first) = (["غاما", "alpha", "beta"], ["beta", "alpha", "غاما"]);
    file.sort(1);
    assert_eq!(file.names(), largest_first);

    file.filter("e");
    assert_eq!((file.names(), file.width(0)), (owned(&largest_first), wide));
    file.sort(1);
    assert_eq!(file.names(), smallest_first);

    file.choose("table-delimiter", "Semi");
    assert_eq!((file.names(), file.width(0)), (owned(&smallest_first), wide));
    file.sort(1);
    assert_eq!(file.names(), ["alpha", "beta", "غاما"], "as in the file");
    file.sort(1);

    file.written();
    file.settle();
    assert_eq!(file.asked.last().delimiter, Some(Delimiter::Semicolon));
    assert_eq!((file.names(), file.width(0)), (owned(&largest_first), wide));
    file.sort(1);
    assert_eq!(file.names(), smallest_first);
}

/// Other columns are another table, for which neither holds.
#[gpui_kit::test]
fn other_columns_start_the_sort_and_the_widths_over(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut file = open(cx, r"C:\data\files.csv", |chosen| {
        let read = files(chosen);
        Ok(match chosen.header {
            Some(false) => TablePreview {
                read_as: read.read_as,
                named: false,
                ..table_of("CSV", &[("A", ColumnKind::Text)], &[&["b"], &["a"], &["c"]])
            },
            _ => read,
        })
    });
    file.widen(0);
    let wide = file.width(0);
    file.sort(0);
    file.choose("table-delimiter", "First row");
    assert_eq!(file.names(), ["b", "a", "c"], "as in the file");
    assert!(file.width(0) < wide, "as wide as its cells");
    file.sort(0);
    assert_eq!(file.names(), ["c", "b", "a"]);
}

#[gpui_kit::test]
fn what_cannot_be_read_as_it_is_chosen_leaves_the_table(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut file = open(cx, r"C:\data\files.csv", |chosen| match chosen.encoding {
        Some(_) => Err(data_lens::Error::NoObjects),
        None => Ok(files(chosen)),
    });
    file.choose("table-encoding", "UTF-16 LE");
    assert_eq!(file.asked.all().len(), 2);
    assert_eq!(testing::notices(&mut file.visual), 1);
    assert_eq!(file.names().len(), 3, "the table is still there");
    assert_eq!(file.said("table-encoding").as_deref(), Some("UTF-8"));

    file.written();
    file.settle();
    assert_eq!(file.asked.last(), Choices::default(), "read as it can be");
}

#[gpui_kit::test]
fn a_file_that_cannot_be_read_says_why_and_is_tried_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let held = Arc::new(Mutex::new(true));
    let holds = held.clone();
    let mut file = open(cx, r"C:\data\files.csv", move |chosen| {
        if *holds.lock().unwrap_or_else(PoisonError::into_inner) {
            let locked = std::io::Error::from_raw_os_error(32);
            return Err(data_lens::Error::Unread(locked.into()));
        }
        Ok(files(chosen))
    });
    assert!(has_id(&mut file.visual, "preview-failed"));
    let searched = |file: &Opened| file.view.read_with(&file.visual, |v, cx| v.searched(cx).is_some());
    assert!(!searched(&file), "there are no rows to filter");
    // The app that had it lets go of it.
    *held.lock().unwrap_or_else(PoisonError::into_inner) = false;
    file.click("preview-try-again");
    file.settle();
    assert_eq!(file.names().len(), 3);
    assert!(searched(&file));
    assert_eq!(testing::notices(&mut file.visual), 0);

    // And when it is taken again while its table is there to see, that is said in the table's place.
    *held.lock().unwrap_or_else(PoisonError::into_inner) = true;
    file.written();
    file.settle();
    assert!(has_id(&mut file.visual, "preview-failed"));
}

#[gpui_kit::test]
fn an_empty_file_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut file = open(cx, r"C:\data\files.csv", |_| Err(data_lens::Error::Empty));
    assert!(has(&mut file.visual, "This file is empty."));
    // A first row that names the columns is something.
    let mut file = open(cx, r"C:\data\files.csv", |_| {
        Ok(table_of("CSV", &[("name", ColumnKind::Text)], &[]))
    });
    assert_eq!(file.said("table-counts").as_deref(), Some("1 column · 0 rows"));
    assert!(has(&mut file.visual, "No rows"));
}

/// A file that is written all the time would never be read to the end if each time began a read of its own.
#[gpui_kit::test]
fn a_file_written_while_it_is_read_is_read_once_more(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut file = open_files(cx);
    for _ in 0..3 {
        file.written();
    }
    assert_eq!(file.asked.all().len(), 2, "one read is under way");
    let asked = file.asked.clone();
    testing::settle(&mut file.visual, "the second read", |_| asked.all().len() == 3);
    file.settle();
    assert_eq!(file.asked.all().len(), 3);
}

#[gpui_kit::test]
fn the_bar_trades_the_filter_for_the_text_and_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut file = open_files(cx);
    assert!(has(&mut file.visual, "Filter rows…"));
    assert!(has_id(&mut file.visual, "table-status"));
    assert_eq!(file.said("table-raw").as_deref(), Some("Raw"));
    file.click("table-raw");
    assert!(!has(&mut file.visual, "Filter rows…"));
    assert!(
        !has_id(&mut file.visual, "table-status"),
        "the text has a line of its own"
    );
    assert_eq!(file.said("table-raw").as_deref(), Some("Table"));
    assert_eq!(file.said("table-format").as_deref(), Some("CSV"));
    file.click("table-raw");
    assert!(has(&mut file.visual, "Filter rows…"));
    assert_eq!(file.said("table-raw").as_deref(), Some("Raw"));
}

/// In Quick Look, and through glint-core.
#[gpui_kit::test]
fn the_text_in_the_tables_place_follows_the_file_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    env.open_files("data", &[("a.csv", b"name\nold\n")]);
    env.select("a.csv");
    env.look();
    let file = env.looked_as::<DelimitedPreview>();
    env.click_in_look("table-raw");
    env.settle();
    let text = |env: &Env| file.read_with(&env.visual, |file, _| file.raw.as_ref().map(|raw| raw.text.entity_id()));
    let before = text(&env);
    assert!(before.is_some());

    std::fs::write(env.path("a.csv"), b"name\nnew\n").expect("the folder is the test's own");
    let written = FileEntry {
        modified: 99,
        ..entry_of(&env.path("a.csv"))
    };
    let renews = file.update_in(&mut env.visual, |file, window, cx| file.renew(&written, window, cx));
    assert!(renews);
    env.until("the new rows", |env| {
        file.read_with(&env.visual, |file, cx| file.table.read(cx).cells(cx) == [["new"]])
    });
    assert_eq!(text(&env), before, "the text is renewed where it is");
    assert!(file.read_with(&env.visual, |file, _| file.shows_raw));
}

#[gpui_kit::test]
fn in_quick_look_a_tables_filter_is_typed_in_and_the_page_keys_still_page_the_rows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    let mut csv = String::from("name,city\n");
    for row in 0..200 {
        writeln!(csv, "row {row},city {row}").expect("a string takes any text");
    }
    env.open_files("data", &[("a.csv", csv.as_bytes())]);
    env.select("a.csv");
    env.look();
    let file = env.looked_as::<DelimitedPreview>();
    let table = file.read_with(&env.visual, |file, _| file.table.clone());
    let filter = table.read_with(&env.visual, |table, _| table.filter().clone());
    let first_row = |env: &Env| table.read_with(&env.visual, Table::first_in_view);
    assert_eq!(first_row(&env), Some(0));
    env.focus(&filter);
    env.press("pagedown");
    env.settle();
    assert!(first_row(&env) > Some(0), "Page Down in the filter box pages the rows");
    env.type_in("row 199");
    env.settle();
    let cells = |env: &Env| table.read_with(&env.visual, Table::cells);
    assert_eq!(cells(&env), [["row 199", "city 199"]]);
    env.press("escape");
    env.settle();
    assert_eq!(
        cells(&env).len(),
        200,
        "Escape clears the filter, and every row is back"
    );
    assert_eq!(env.looked_at().as_deref(), Some("a.csv"));
    env.press("escape");
    assert_eq!(env.looked_at(), None);
}

/// The keys are the table's while it has the keyboard, and Escape lets go of what is selected before anything else.
#[gpui_kit::test]
fn in_quick_look_cells_are_selected_and_copied_by_key(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut env = preview_setup(cx);
    env.open_files(
        "data",
        &[("a.csv", "name,city\nalpha,الرياض\nbeta,Jeddah\n".as_bytes())],
    );
    env.select("a.csv");
    env.look();
    let file = env.looked_as::<DelimitedPreview>();
    let table = file.read_with(&env.visual, |file, _| file.table.clone());
    let selected = |env: &Env| table.read_with(&env.visual, Table::selected);
    env.click_in_look("table-cell-0:1");
    assert_eq!(selected(&env), Some((0..=0, 1..=1)));
    for key in ["shift-down", "shift-left", "ctrl-c"] {
        env.press(key);
    }
    assert_eq!(
        env.looked_at().as_deref(),
        Some("a.csv"),
        "the arrows went nowhere else"
    );
    assert_eq!(
        testing::clipboard_text(&mut env.visual).as_deref(),
        Some("alpha\tالرياض\r\nbeta\tJeddah")
    );
    env.press("ctrl-a");
    assert_eq!(selected(&env), Some((0..=1, 0..=1)));
    env.press("ctrl-c");
    assert_eq!(
        testing::clipboard_text(&mut env.visual).as_deref(),
        Some("name\tcity\r\nalpha\tالرياض\r\nbeta\tJeddah"),
        "all of it has the names the file gives its columns"
    );

    env.press("escape");
    assert_eq!(selected(&env), None);
    assert_eq!(env.looked_at().as_deref(), Some("a.csv"), "the box stays");
    // Then the keyboard goes back to the box, which closes at the next one.
    let closes = (0..2).any(|_| {
        env.press("escape");
        env.looked_at().is_none()
    });
    assert!(closes);
}

#[gpui_kit::test]
fn a_long_table_only_draws_its_visible_rows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut file = open(cx, r"C:\data\big.csv", |chosen| {
        Ok(TablePreview {
            rows: (0..1000)
                .map(|i| vec![format!("row {i}"), i.to_string(), String::new()])
                .collect(),
            total_rows: 20_000,
            ..files(chosen)
        })
    });
    assert_eq!(file.said("table-counts").as_deref(), Some("3 columns · 20,000 rows"));
    assert_eq!(file.said("table-part").as_deref(), Some("First 1,000 rows"));
    let drawn = file.visual.update(|window, _| window.find_all_by_role(Role::Row).len());
    assert!((1..100).contains(&drawn), "{drawn} rows drawn");
}

#[test]
fn every_icon_a_table_draws_is_embedded() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    for name in [
        IconName::Table2,
        IconName::FileCode,
        IconName::Search,
        IconName::Hash,
        IconName::ToggleLeft,
        IconName::Type,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

// Bug: the button that shows the file's text hung out of a narrow pane, and in Russian out of an ordinary one.
#[gpui_kit::test]
fn in_a_narrow_pane_the_filter_gives_way_to_the_button_beside_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut file = open_files(cx);
    let filter = |file: &mut Opened| {
        let found = testing::element(&mut file.visual, "Filter rows…").expect("the filter is there");
        found.bounds().size.width
    };
    let whole = filter(&mut file);
    for pane in [200., 260.] {
        file.visual.simulate_resize(size(px(pane), px(400.)));
        frames(&mut file.visual);
        let button = testing::bounds_of(&mut file.visual, "table-raw");
        assert!(button.right() <= px(pane), "{button:?} in {pane}");
        assert!(filter(&mut file) <= whole);
    }
    assert_eq!(
        filter(&mut file),
        whole,
        "it has its width where there is room for both"
    );
}
