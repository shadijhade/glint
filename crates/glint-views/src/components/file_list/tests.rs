//! Headless tests of the details view, on a fake disk behind the explorer: what is drawn (labels, roles), that
//! presses and keys change the explorer, an Arabic name, and the Arabic interface.

use super::*;
use crate::components::preview::{Found, FoundAt, Passage, Quoted, SheetRow, Spot};
use crate::components::shortened::{drawn_instead, width_at};
use crate::explorer::fake::{FakeDisk, file, folder, hidden, inside_event, inside_match, path_with_unit};
use crate::explorer::{Choosing, ClipboardMode, ExplorerEvent, LaunchTarget, NavOptions, OpenHow, Request, ViewMode};
use crate::testing::allocations::allocations_of;
use crate::testing::{self, under};
use glint_model::columns::ColumnId;
use glint_model::entries::{RawEntry, SortKey, attr, with_details};
use glint_model::file_dialog::FileKind;
use glint_model::file_lego::LegoAction;
use glint_model::groups::GroupBy;
use glint_model::num::nearest_f64;
use glint_model::quote::Quote;
use glint_model::text::Segment;
use gpui_kit::test::{TestEventExt as _, TestQueryExt as _, TestWindowExt};
use gpui_kit::{InputEvent as _, Modifiers, TestAppContext, VisualTestContext};
use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::time::Duration;

mod diff_marks;

/// A window with a list on a folder of a fake disk, and the events the list raised.
struct Ui {
    visual: VisualTestContext,
    list: Entity<FileList>,
    explorer: Entity<Explorer>,
    events: Rc<RefCell<Vec<FileListEvent>>>,
}

/// `C:\x` with a folder, a few files and a hidden one.
fn small_disk() -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\x",
        vec![
            folder("C:\\x", "docs"),
            file("C:\\x", "alpha.txt", 100, 0),
            file("C:\\x", "beta.md", 3000, 0),
            file("C:\\x", "berry.png", 20_000, 0),
            hidden("C:\\x", ".secret"),
        ],
    );
    disk.folder("C:\\x\\docs", vec![file("C:\\x\\docs", "inner.txt", 1, 0)]);
    disk
}

fn open(cx: &mut TestAppContext, disk: &FakeDisk, path: &str) -> Ui {
    open_with(cx, disk, path, None)
}

/// [`open`], the thumbnail service reading from `pictures` when given.
fn open_with(cx: &mut TestAppContext, disk: &FakeDisk, path: &str, pictures: Option<Rc<dyn ThumbSource>>) -> Ui {
    open_setting(cx, disk, path, pictures, true)
}

/// [`open_with`], Settings' "pictures in the list" on or off.
fn open_setting(
    cx: &mut TestAppContext,
    disk: &FakeDisk,
    path: &str,
    pictures: Option<Rc<dyn ThumbSource>>,
    list_thumbnails: bool,
) -> Ui {
    cx.update(testing::init);
    cx.update(|cx| state::update(cx, |settings| settings.preview.list_thumbnails = list_thumbnails));
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    if let Some(pictures) = pictures {
        cx.update(|cx| {
            thumbnail::init_with(cx, pictures);
        });
    }
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::parse(path), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    let (mut visual, list) = testing::open_window(cx, |window, cx| cx.new(|cx| FileList::new(0, window, cx)));
    list.update(&mut visual, |list, cx| {
        list.typeahead = cx.new(|_| TypeAhead::new(testing::english_and_arabic));
    });
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    visual.update(|_, cx| {
        cx.subscribe(&list, move |_, event: &FileListEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    // Focus events (the rename box leaving focus, a click making a pane active) only come in an active window.
    visual.update(|window, _| window.activate_window());
    let mut ui = Ui {
        visual,
        list,
        explorer,
        events,
    };
    ui.focus();
    ui.frame();
    ui
}

fn until(ui: &mut Ui, what: &str, done: impl FnMut(&mut Ui) -> bool) {
    testing::until(ui, what, Ui::frame, done);
}

fn set_columns(ui: &mut Ui, columns: Vec<ColumnId>) {
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.set_columns(columns, cx)));
    ui.frame();
}

impl Ui {
    /// Lets the explorer's work and a frame finish.
    fn frame(&mut self) {
        self.visual.run_until_parked();
        self.visual.update(TestWindowExt::render_frame);
    }

    fn focus(&mut self) {
        let list = self.list.clone();
        self.visual
            .update(|window, cx| list.update(cx, |list, cx| list.focus(window, cx)));
    }

    fn click(&mut self, i: usize) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(("file-row", i), cx);
        });
        self.frame();
    }

    fn click_with(&mut self, i: usize, modifiers: Modifiers) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click_with_modifiers(("file-row", i), modifiers, cx);
        });
        self.frame();
    }

    fn press(&mut self, key: &str) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        });
        self.frame();
    }

    /// The rows drawn, as a screen reader names them.
    fn labels(&mut self) -> Vec<String> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .find_all_by_role(Role::ListBoxOption)
                .iter()
                .map(|row| row.label().unwrap_or_default().to_string())
                .collect()
        })
    }

    /// What the explorer has selected, by name, in the order selected.
    fn selected(&mut self) -> Vec<String> {
        self.explorer.read_with(&self.visual, |e, _| {
            e.active_tab()
                .map(|t| t.selection.iter().map(testing::name_of).collect())
                .unwrap_or_default()
        })
    }

    fn focused(&mut self) -> Option<String> {
        self.explorer.read_with(&self.visual, |e, _| {
            e.active_tab().and_then(|t| t.selection.focus().map(testing::name_of))
        })
    }

    fn path(&mut self) -> String {
        self.explorer
            .read_with(&self.visual, |e, _| e.current_location().text().into_owned())
    }

    fn role_of(&mut self, label: &str) -> Option<Role> {
        testing::role_of(&mut self.visual, label)
    }

    /// What a screen reader says of what `label` names, after its name.
    fn described(&mut self, label: &str) -> Option<String> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let element = window.try_find_by_label(label)?;
            element.description().map(str::to_owned)
        })
    }

    fn events(&self) -> Vec<FileListEvent> {
        self.events.borrow().clone()
    }
}

fn ctrl() -> Modifiers {
    Modifiers {
        control: true,
        ..Default::default()
    }
}

fn shift() -> Modifiers {
    Modifiers {
        shift: true,
        ..Default::default()
    }
}

#[gpui_kit::test]
fn the_rows_are_a_named_listbox_of_options_in_the_listings_order(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    // Folders first, then names; the hidden item is left out.
    assert_eq!(ui.labels(), ["docs", "alpha.txt", "berry.png", "beta.md"]);
    assert_eq!(ui.role_of("Files"), Some(Role::ListBox));
    // Each row says what it is for a screen reader beyond its name.
    ui.visual.update(|window, _| {
        let row = window.find(("file-row", 2usize));
        assert_eq!(row.role(), Some(Role::ListBoxOption));
        assert_eq!(row.selected(), Some(false));
        assert_eq!(row.description(), Some("PNG image, 20 KB"));
    });
}

#[gpui_kit::test]
fn the_header_has_a_button_per_column_that_sorts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    for label in ["Name", "Date modified", "Type", "Size"] {
        assert_eq!(ui.role_of(label), Some(Role::Button), "{label}");
    }
    // The first click on Size puts the biggest first; the next turns it round.
    ui.visual.update(|window, cx| window.click("file-list-sort-Size", cx));
    ui.frame();
    let sort = ui.explorer.read_with(&ui.visual, |e, _| e.active_tab().map(|t| t.sort));
    assert_eq!(sort.map(|s| (s.key, s.desc)), Some((SortKey::Size, true)));
    assert_eq!(ui.labels(), ["docs", "berry.png", "beta.md", "alpha.txt"]);
    ui.visual.update(|window, cx| window.click("file-list-sort-Size", cx));
    ui.frame();
    let sort = ui.explorer.read_with(&ui.visual, |e, _| e.active_tab().map(|t| t.sort));
    assert_eq!(sort.map(|s| (s.key, s.desc)), Some((SortKey::Size, false)));
    // Name sorts ascending first.
    ui.visual.update(|window, cx| window.click("file-list-sort-Name", cx));
    ui.frame();
    let sort = ui.explorer.read_with(&ui.visual, |e, _| e.active_tab().map(|t| t.sort));
    assert_eq!(sort.map(|s| (s.key, s.desc)), Some((SortKey::Name, false)));
}

/// Issue #114: what is over the columns gives its room to the files.
#[gpui_kit::test]
fn without_the_column_heads_the_rows_begin_higher_and_the_columns_can_still_be_chosen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let top = |ui: &mut Ui| {
        ui.visual.update(|window, cx| {
            window.render_frame(cx);
            window.find(("file-row", 0usize)).bounds().top()
        })
    };
    let usual = top(&mut ui);
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.hides.column_heads = true));
    ui.frame();
    assert!(!testing::has_id(&mut ui.visual, "file-list-header"));
    assert!(top(&mut ui) <= usual - px(24.), "{:?} of {usual:?}", top(&mut ui));
    let list = ui.list.clone();
    ui.visual
        .update(|window, cx| list.update(cx, |list, cx| list.choose_columns(window, cx)));
    ui.frame();
    let is_open = |list: &FileList, _: &App| list.header_menu_view().is_some();
    assert!(ui.list.read_with(&ui.visual, is_open));
}

#[gpui_kit::test]
fn a_click_selects_only_it_ctrl_toggles_shift_extends_and_empty_space_clears(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.click(1);
    assert_eq!(ui.selected(), ["alpha.txt"]);
    assert_eq!(ui.focused().as_deref(), Some("alpha.txt"));
    ui.click_with(3, ctrl());
    assert_eq!(ui.selected(), ["alpha.txt", "beta.md"]);
    ui.click_with(3, ctrl());
    assert_eq!(
        ui.selected(),
        ["alpha.txt"],
        "Ctrl+click on a selected row takes it out"
    );
    // Shift from the anchor (the last Ctrl+clicked row).
    ui.click(0);
    ui.click_with(2, shift());
    assert_eq!(ui.selected(), ["docs", "alpha.txt", "berry.png"]);
    ui.visual.update(|window, _| {
        assert_eq!(window.find(("file-row", 1usize)).selected(), Some(true));
        assert_eq!(window.find(("file-row", 3usize)).selected(), Some(false));
    });
    // A press below the last row clears the selection.
    ui.visual.update(|window, cx| {
        window.click_at("file-list-area", point(px(300.), px(400.)), cx);
    });
    ui.frame();
    assert_eq!(ui.selected(), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_press_on_a_selection_of_several_keeps_it_until_the_button_is_let_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.click(1);
    ui.click_with(2, shift());
    assert_eq!(ui.selected(), ["alpha.txt", "berry.png"]);
    // The click is a press and a release: the release narrows to the pressed row.
    ui.click(2);
    assert_eq!(ui.selected(), ["berry.png"]);
}

#[gpui_kit::test]
fn arrows_home_end_and_pages_move_the_selection_and_shift_extends(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.press("down");
    assert_eq!(ui.selected(), ["docs"], "from nothing, Down lands on the first");
    ui.press("down");
    ui.press("down");
    assert_eq!(ui.selected(), ["berry.png"]);
    ui.press("up");
    assert_eq!(ui.selected(), ["alpha.txt"]);
    ui.press("end");
    assert_eq!(ui.selected(), ["beta.md"]);
    ui.press("home");
    assert_eq!(ui.selected(), ["docs"]);
    ui.press("shift-down");
    ui.press("shift-down");
    assert_eq!(ui.selected(), ["docs", "alpha.txt", "berry.png"]);
    assert_eq!(ui.focused().as_deref(), Some("berry.png"));
    ui.press("pagedown");
    assert_eq!(ui.selected(), ["beta.md"], "a page past the end stops at the last");
}

/// Bug: a screen reader was told that the keyboard is on the window, so no item was named as the arrows went over them. A
/// row's place in the list was one too many, and of how many it is wasn't said.
#[gpui_kit::test]
fn a_screen_reader_hears_the_item_that_the_arrows_are_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.press("down");
    assert_eq!(testing::heard(&mut ui.visual), "docs, ListBoxOption, selected, 1 of 4");
    ui.press("end");
    assert_eq!(
        testing::heard(&mut ui.visual),
        "beta.md, ListBoxOption, selected, 4 of 4"
    );
    // The box that a name is changed in has the keyboard itself.
    ui.begin_rename("C:\\x\\beta.md");
    assert_eq!(testing::heard(&mut ui.visual), "New name, TextInput");
}

#[gpui_kit::test]
fn letters_jump_to_the_next_name_that_starts_with_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.press("b");
    assert_eq!(ui.selected(), ["berry.png"]);
    // The same letter again cycles to the next.
    ui.press("b");
    assert_eq!(ui.selected(), ["beta.md"]);
    ui.press("b");
    assert_eq!(ui.selected(), ["berry.png"], "and wraps");
    // Nothing starts with z. A letter always goes on: Windows needs it to put an accent on it.
    assert!(glint_kit::testing::passes_on(&mut ui.visual, "z"));
    assert_eq!(ui.selected(), ["berry.png"]);
}

#[gpui_kit::test]
fn a_letter_jumps_with_the_arabic_keyboard_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    // B, which types two letters there.
    ui.press("b->لا");
    assert_eq!(ui.selected(), ["berry.png"]);
    ui.press("b->لا");
    assert_eq!(ui.selected(), ["beta.md"]);
}

#[gpui_kit::test]
fn letters_that_no_name_has_are_said_for_a_moment(cx: &mut TestAppContext) {
    fn said(ui: &mut Ui, typed: &str) -> bool {
        ui.frame();
        testing::has(&mut ui.visual, &format!("Nothing matches “{typed}”"))
    }
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.press("b");
    assert!(!said(&mut ui, "b"));
    ui.press("q");
    assert!(said(&mut ui, "bq"));
    ui.press("z");
    assert!(said(&mut ui, "bqz") && !said(&mut ui, "bq"));
    let later = |ui: &mut Ui, seconds| {
        ui.visual.executor().advance_clock(Duration::from_secs(seconds));
        ui.visual.run_until_parked();
    };
    later(&mut ui, 1);
    assert!(said(&mut ui, "bqz"));
    later(&mut ui, 2);
    assert!(!said(&mut ui, "bqz"));
    // A letter that finds something takes it away at once, and so does another folder.
    ui.press("q");
    assert!(said(&mut ui, "q"));
    later(&mut ui, 1);
    ui.press("b");
    assert!(!said(&mut ui, "q") && !said(&mut ui, "b"));
}

#[gpui_kit::test]
fn ctrl_space_toggles_the_focused_item_and_escape_clears(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.click(1);
    ui.press("ctrl-space");
    assert_eq!(ui.selected(), Vec::<String>::new());
    ui.press("ctrl-space");
    assert_eq!(ui.selected(), ["alpha.txt"]);
    ui.press("escape");
    assert_eq!(ui.selected(), Vec::<String>::new());
}

#[gpui_kit::test]
fn escape_leaves_what_is_chosen_for_a_programs_dialog(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let explorer = ui.explorer.clone();
    ui.visual.update(|_, cx| {
        explorer.update(cx, |e, cx| e.set_choosing(Choosing::Files(FileKind::default()), cx));
    });
    ui.frame();
    ui.click(1);
    let chosen = ui.selected();
    assert_eq!(chosen.len(), 1);
    // It is for the window, which cancels the dialog.
    assert!(glint_kit::testing::passes_on(&mut ui.visual, "escape"));
    assert_eq!(ui.selected(), chosen);
}

#[gpui_kit::test]
fn ctrl_a_selects_all_rows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.press("ctrl-a");
    assert_eq!(ui.selected().len(), 4);
}

#[gpui_kit::test]
fn enter_and_a_double_click_open_a_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.click(0);
    ui.press("enter");
    assert_eq!(ui.path(), "C:\\x\\docs");
    assert_eq!(ui.labels(), ["inner.txt"]);
    // Back, then a double-click on the same folder.
    let back = ui.explorer.update(&mut ui.visual, Explorer::go_back);
    ui.visual.foreground_executor().block_test(back);
    ui.frame();
    assert_eq!(ui.path(), "C:\\x");
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        window.double_click(("file-row", 0usize), cx);
    });
    ui.frame();
    assert_eq!(ui.path(), "C:\\x\\docs");
}

/// `C:\x` with folders enough to fill the list, each with a folder `inner` in it.
fn many_folders() -> FakeDisk {
    let disk = FakeDisk::new();
    let names: Vec<String> = (0..60).map(|n| format!("folder {n:02}")).collect();
    disk.folder("C:\\x", names.iter().map(|name| folder("C:\\x", name)).collect());
    for name in &names {
        let path = format!("C:\\x\\{name}");
        disk.folder(&path, vec![folder(&path, "inner")]);
        disk.folder(&format!("{path}\\inner"), Vec::new());
    }
    disk
}

impl Ui {
    /// Asks a question over the list and closes it with one click on its Cancel. Gives where that button was.
    fn click_a_question_away(&mut self) -> Point<Pixels> {
        self.visual.update(crate::dialogs::interrupt);
        self.frame();
        let at = testing::bounds_of(&mut self.visual, "confirm-cancel").center();
        testing::press_at(&mut self.visual, at, 1);
        self.frame();
        assert!(!self.visual.update(WindowExt::has_active_dialog));
        at
    }
}

/// Somebody's mouse doesn't double-click any more ([#222](https://github.com/shadijhade/glint/issues/222)).
#[gpui_kit::test]
fn the_button_held_down_on_an_item_opens_it_once_settings_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let held = |ui: &mut Ui, dragged: bool, time: u64| {
        let at = ui.middle_of(0);
        ui.visual
            .simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
        if dragged {
            let to = at + point(px(30.), px(0.));
            ui.visual
                .simulate_mouse_move(to, MouseButton::Left, Modifiers::default());
        }
        ui.visual.executor().advance_clock(Duration::from_millis(time));
        ui.visual.run_until_parked();
        ui.visual.simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
        ui.frame();
        ui.path()
    };
    assert_eq!(held(&mut ui, false, 1500), "C:\\x", "a press is a press");
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.list.hold_opens = true));
    assert_eq!(held(&mut ui, false, 600), "C:\\x", "too short");
    assert_eq!(held(&mut ui, true, 1500), "C:\\x", "it was dragged");
    assert_eq!(held(&mut ui, false, 1100), "C:\\x\\docs");
}

#[gpui_kit::test]
fn a_double_click_that_begins_on_a_dialogs_button_opens_nothing_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &many_folders(), "C:\\x");
    let at = ui.click_a_question_away();
    assert_eq!(ui.selected(), Vec::<String>::new());
    // The second click lands on the row that was under the button.
    testing::press_at(&mut ui.visual, at, 2);
    ui.frame();
    assert_eq!(ui.path(), "C:\\x", "the row had one click");
    assert_eq!(ui.selected().len(), 1, "which selects it");
    // Both clicks on the row open it.
    testing::press_at(&mut ui.visual, at, 1);
    testing::press_at(&mut ui.visual, at, 2);
    ui.frame();
    assert_ne!(ui.path(), "C:\\x");
}

#[gpui_kit::test]
fn a_double_click_on_the_empty_part_goes_up_once_settings_say_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x\\docs");
    let row = ui.row_at(0);
    let below = point(row.center().x, row.bottom() + px(40.));
    let double_click = |ui: &mut Ui| {
        testing::press_at(&mut ui.visual, below, 1);
        testing::press_at(&mut ui.visual, below, 2);
        ui.frame();
    };
    double_click(&mut ui);
    assert_eq!(ui.path(), "C:\\x\\docs", "nothing until Settings say so");
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.list.double_click_up = true));
    testing::press_at(&mut ui.visual, below, 1);
    ui.frame();
    assert_eq!(ui.path(), "C:\\x\\docs", "one click stays");
    double_click(&mut ui);
    assert_eq!(ui.path(), "C:\\x");
    assert_eq!(
        ui.selected(),
        ["docs"],
        "the folder it came from is selected, as Alt+Up leaves it"
    );
}

#[gpui_kit::test]
fn a_double_click_on_an_empty_folders_button_doesnt_go_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    disk.folder("C:\\x\\kept", vec![hidden("C:\\x\\kept", ".secret")]);
    let mut ui = open(cx, &disk, "C:\\x\\kept");
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.list.double_click_up = true));
    ui.frame();
    let button = testing::bounds_of(&mut ui.visual, "file-list-show-hidden").center();
    // The first click shows the hidden file, and the second one lands on the empty part under it.
    testing::press_at(&mut ui.visual, button, 1);
    ui.frame();
    testing::press_at(&mut ui.visual, button, 2);
    ui.frame();
    assert_eq!(ui.path(), "C:\\x\\kept");
}

#[gpui_kit::test]
fn quick_clicks_go_one_folder_deeper_with_every_second_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &many_folders(), "C:\\x");
    let at = ui.row_at(0).center();
    let paths = [
        "C:\\x",
        "C:\\x\\folder 00",
        "C:\\x\\folder 00",
        "C:\\x\\folder 00\\inner",
    ];
    // Windows counts on while the clicks come soon enough after each other, whatever they open.
    for (count, path) in (1..).zip(paths) {
        testing::press_at(&mut ui.visual, at, count);
        ui.frame();
        assert_eq!(ui.path(), path, "after click {count}");
    }
}

/// The left button pressed `count` times on `at`, with `held` down.
fn quick_presses(ui: &mut Ui, at: Point<Pixels>, count: usize, held: Modifiers) {
    for click_count in 1..=count {
        testing::press_with_at(&mut ui.visual, at, click_count, held);
        ui.frame();
    }
}

#[gpui_kit::test]
fn three_quick_clicks_open_a_file_once_and_so_do_three_on_a_line_found_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, disk) = searched_inside(cx);
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.editor_path = "C:\\Code\\code.exe".into()));
    let line = testing::by_id(&mut ui.visual, ("file-hit", 4usize)).bounds().center();
    assert!(testing::drags_out(&mut ui.visual, line), "it is dragged as its file");
    quick_presses(&mut ui, line, 3, Modifiers::none());
    assert_eq!(disk.opened().len(), 1);

    // A disc image is handed to the part that mounts it.
    disk.folder("C:\\discs", vec![file("C:\\discs", "setup.iso", 100, 0)]);
    let opened = Rc::new(Cell::new(0));
    let (explorer, count) = (ui.explorer.clone(), opened.clone());
    ui.visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            e.navigate(Location::parse("C:\\discs"), NavOptions::default(), cx);
        });
        cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
            if matches!(event, ExplorerEvent::Handoff(_)) {
                count.set(count.get() + 1);
            }
        })
        .detach();
    });
    ui.frame();
    let row = ui.row_at(0).center();
    quick_presses(&mut ui, row, 3, Modifiers::none());
    assert_eq!(opened.get(), 1);
}

#[gpui_kit::test]
fn a_double_click_with_ctrl_opens_a_new_tab_and_with_alt_the_properties(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let asked = Rc::new(Cell::new(false));
    let sink = asked.clone();
    ui.visual.update(|_, cx| {
        cx.on_action(move |_: &actions::Properties, _| sink.set(true));
    });
    let folder = ui.row_at(0).center();
    quick_presses(&mut ui, folder, 2, Modifiers::control());
    let tabs: Vec<String> = ui.explorer.read_with(&ui.visual, |e, _| {
        let tabs = e.panes()[0].tabs.iter().filter_map(|&id| e.tab(id));
        tabs.map(|tab| tab.location.text().into_owned()).collect()
    });
    assert_eq!(tabs, ["C:\\x", "C:\\x\\docs"]);
    assert_eq!((ui.path().as_str(), ui.selected()), ("C:\\x", vec!["docs".to_string()]));
    assert!(!asked.get());
    quick_presses(&mut ui, folder, 2, Modifiers::alt());
    assert!(asked.get());
    assert_eq!(ui.path(), "C:\\x", "the folder wasn't opened");
}

#[gpui_kit::test]
fn space_goes_on_with_the_name_being_typed_and_previews_at_any_other_time(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let names = ["music.mp3", "my photos.txt", "my recipes.txt"];
    disk.folder("C:\\x", names.map(|name| file("C:\\x", name, 1, 0)).to_vec());
    let mut ui = open(cx, &disk, "C:\\x");
    let looks = Rc::new(Cell::new(0));
    let sink = looks.clone();
    ui.visual.update(|_, cx| {
        cx.on_action(move |_: &actions::QuickLook, _| sink.set(sink.get() + 1));
    });
    for key in ["m", "y", "space", "r"] {
        ui.press(key);
    }
    assert_eq!((ui.selected(), looks.get()), (vec!["my recipes.txt".to_string()], 0));
    // A pause ends the word.
    ui.visual.executor().advance_clock(Duration::from_secs(1));
    ui.press("space");
    assert_eq!(looks.get(), 1);
    // No name goes on with a space after an m.
    ui.press("m");
    ui.press("space");
    assert_eq!(looks.get(), 2);
    // With other keys for Quick Look a space is only that, and they are never one.
    ui.visual
        .update(|_, cx| testing::choose_keys(cx, r#"{"QuickLook":["Ctrl+Y"],"Redo":[]}"#));
    ui.visual.executor().advance_clock(Duration::from_secs(1));
    for key in ["m", "y", "ctrl-y", "space", "p"] {
        ui.press(key);
    }
    assert_eq!((ui.selected(), looks.get()), (vec!["my photos.txt".to_string()], 3));
}

#[gpui_kit::test]
fn the_context_menu_is_asked_for_with_the_item_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.click(1);
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        window.right_click(("file-row", 2usize), cx);
    });
    ui.frame();
    assert_eq!(
        ui.selected(),
        ["berry.png"],
        "a right-click selects what isn't selected"
    );
    let events = ui.events();
    assert!(
        matches!(events.as_slice(), [FileListEvent::ContextMenu { target: Some(path), at: Some(_), shift: false }] if path == "C:\\x\\berry.png"),
        "{events:?}"
    );
    // On the empty part of the list: the folder's menu, nothing selected.
    let area = ui
        .visual
        .update(|window, cx| {
            window.right_click("file-list-area", cx);
            window.find("file-list-area").bounds()
        })
        .center();
    ui.frame();
    assert_eq!(ui.selected(), Vec::<String>::new());
    assert!(matches!(
        ui.events().last(),
        Some(FileListEvent::ContextMenu {
            target: None,
            shift: false,
            ..
        })
    ));
    // With Shift it says so, as on an item.
    ui.visual.simulate_mouse_down(area, MouseButton::Right, shift());
    ui.visual.simulate_mouse_up(area, MouseButton::Right, shift());
    ui.frame();
    assert!(matches!(
        ui.events().last(),
        Some(FileListEvent::ContextMenu {
            target: None,
            shift: true,
            ..
        })
    ));
}

impl Ui {
    /// What the rename box holds, while one is open.
    fn box_text(&mut self) -> Option<String> {
        let list = self.list.clone();
        self.visual.update(|_, cx| {
            list.read(cx)
                .rename
                .as_ref()
                .map(|rename| rename.state.read(cx).value().to_string())
        })
    }

    /// Waits until the list shows a row named `name`.
    fn wait_for_row(&mut self, name: &str) {
        until(self, &format!("a row named {name}"), |ui| {
            ui.labels().iter().any(|label| label.contains(name))
        });
    }

    /// The explorer's rename part closes the box it shows (the person pressed elsewhere, or a dialog took the
    /// keyboard).
    fn close_rename(&mut self) {
        self.explorer.update(&mut self.visual, |e, cx| {
            let tab = e.active_tab_id();
            e.cancel_rename_in(tab, cx);
        });
        self.settle_rename(None);
    }
}

/// The renames asked of the disk, in order: the item, and the name it was to take.
fn renames(disk: &FakeDisk) -> Vec<(PathBuf, OsString)> {
    disk.ops()
        .into_iter()
        .filter_map(|op| match op {
            explorer::FileOp::Rename { path, name } => Some((path, name)),
            _ => None,
        })
        .collect()
}

fn renamed(path: &str, name: &str) -> (PathBuf, OsString) {
    (PathBuf::from(path), OsString::from(name))
}

#[gpui_kit::test]
fn the_row_being_renamed_shows_a_box_with_the_name_selected_and_enter_renames(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.begin_rename("C:\\x\\alpha.txt");
    assert_eq!(ui.role_of("New name"), Some(Role::TextInput));
    // "alpha" is selected, ".txt" is not: typing replaces the first.
    ui.visual.update(|window, cx| window.input("gamma", cx));
    ui.press("enter");
    ui.wait_for_row("gamma.txt");
    assert_eq!(renames(&disk), [renamed("C:\\x\\alpha.txt", "gamma.txt")]);
    assert_eq!(
        ui.events(),
        [],
        "the explorer was asked directly, not through the list's events"
    );
    // The box says it once: leaving it after Enter renames nothing more.
    ui.click(0);
    ui.frame();
    assert_eq!(renames(&disk).len(), 1);
}

/// Issue #186: the press went on to the row, whose menu closed the box.
#[gpui_kit::test]
fn a_right_click_in_the_rename_box_is_the_boxs_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.begin_rename("C:\\x\\alpha.txt");
    let name = ui.visual.update(|window, _| window.find_by_label("New name").bounds());
    // Beside the name, which stays selected (Copy in the box's menu is for it), and on the box's edge.
    for past in [px(-4.), px(6.)] {
        let beside = point(name.right() + past, name.center().y);
        for button in [MouseButton::Right, MouseButton::Middle] {
            ui.visual.simulate_mouse_down(beside, button, Modifiers::default());
            ui.visual.simulate_mouse_up(beside, button, Modifiers::default());
            ui.frame();
            assert_eq!(ui.role_of("New name"), Some(Role::TextInput), "{button:?}, {past:?}");
            assert_eq!(ui.events(), [], "{button:?}, {past:?}");
            let selected = ui.list.read_with(&ui.visual, |list, cx| {
                let input = list.rename.as_ref()?.state.read(cx);
                Some(input.selected_value())
            });
            assert_eq!(selected.as_deref(), Some("alpha"), "{button:?}, {past:?}");
        }
    }
}

#[gpui_kit::test]
fn escape_cancels_the_rename_and_leaving_the_box_renames(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.begin_rename("C:\\x\\beta.md");
    ui.visual.update(|window, cx| window.input("delta", cx));
    ui.press("escape");
    ui.settle_rename(None);
    assert_eq!(ui.role_of("New name"), None, "the box is gone");

    // Another box: pressing on another row blurs it, which renames to what is there.
    ui.begin_rename("C:\\x\\berry.png");
    ui.visual.update(|window, cx| window.input("cherry", cx));
    ui.click(0);
    ui.wait_for_row("cherry.png");
    assert_eq!(
        renames(&disk),
        [renamed("C:\\x\\berry.png", "cherry.png")],
        "and Escape renamed nothing"
    );
}

#[gpui_kit::test]
fn enter_in_the_rename_box_renames_and_does_not_open_the_item(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.click(0);
    // Quick Look is what the list's own Enter closes (`open_selected`): it shows whether that Enter ran.
    ui.explorer.update(&mut ui.visual, |e, cx| e.set_quick_look(true, cx));
    ui.begin_rename("C:\\x\\alpha.txt");
    ui.visual.update(|window, cx| window.input("gamma", cx));
    ui.press("enter");
    ui.wait_for_row("gamma.txt");
    assert!(
        ui.explorer.read_with(&ui.visual, |e, _| e.quick_look()),
        "Quick Look stays open: the list's Enter did not open the old name"
    );
    // The same for Ctrl+Enter and F2, which the list binds too, each in a box of its own.
    for key in ["ctrl-enter", "f2"] {
        ui.begin_rename("C:\\x\\beta.md");
        ui.press(key);
        assert!(ui.explorer.read_with(&ui.visual, |e, _| e.quick_look()), "{key}");
        ui.close_rename();
    }
    assert_eq!(renames(&disk), [renamed("C:\\x\\alpha.txt", "gamma.txt")]);
}

/// Space in the rename box types a space. The list binds Space to Quick Look and the box is inside the list, so
/// that binding won and Quick Look opened (the workspace handles it); the box's context switches it off. This
/// window has no workspace to open Quick Look, so what the keymap gives Space under the box is what shows it.
#[gpui_kit::test]
fn space_in_the_rename_box_types_a_space_not_quick_look(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    // What the keymap runs for `key` where the keyboard is now.
    let bound = |ui: &mut Ui, key: &'static str| -> Vec<KeyBinding> {
        ui.visual.update(|window, cx| {
            let stack = window.context_stack();
            let keystroke = Keystroke::parse(key).unwrap();
            cx.key_bindings()
                .borrow()
                .bindings_for_input(&[keystroke], &stack)
                .0
                .into_vec()
        })
    };
    let quick_look = |bindings: &[KeyBinding]| bindings.iter().any(|b| b.action().as_any().is::<actions::QuickLook>());
    ui.click(0);
    assert!(quick_look(&bound(&mut ui, "space")), "in the list, Space is Quick Look");
    ui.begin_rename("C:\\x\\alpha.txt");
    assert!(
        !quick_look(&bound(&mut ui, "space")),
        "in the rename box, Space is typing"
    );
    let is_for_files = |b: &KeyBinding| b.action().as_any().is::<actions::DeletePermanently>();
    assert!(
        !bound(&mut ui, "shift-delete").iter().any(is_for_files),
        "Shift+Delete in the rename box deletes no file"
    );
    assert!(
        bound(&mut ui, "f7").is_empty(),
        "F7 puts nothing in a new folder while one is named"
    );
    assert!(
        bound(&mut ui, "ctrl-shift-a").is_empty(),
        "nor does Ctrl+Shift+A select anything"
    );
    // "alpha" is selected: typing replaces it, with a space in the middle.
    ui.visual.update(|window, cx| window.input("my", cx));
    ui.press("space");
    ui.visual.update(|window, cx| window.input("file", cx));
    ui.press("enter");
    ui.wait_for_row("my file.txt");
    assert_eq!(renames(&disk), [renamed("C:\\x\\alpha.txt", "my file.txt")]);
}

/// The list binds these keys to the last change of files, and the box is inside the list.
#[gpui_kit::test]
fn undo_and_redo_in_the_rename_box_are_about_what_is_typed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.begin_rename("C:\\x\\alpha.txt");
    ui.visual.update(|window, cx| window.input("g", cx));
    for redo in ["ctrl-y", "ctrl-shift-z"] {
        ui.press("ctrl-z");
        assert_eq!(ui.box_text().as_deref(), Some("alpha.txt"));
        ui.press(redo);
        assert_eq!(ui.box_text().as_deref(), Some("g.txt"), "{redo}");
    }
}

#[gpui_kit::test]
fn the_list_takes_the_keyboard_back_when_the_rename_box_closes(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    for key in ["escape", "enter"] {
        let mut ui = open(cx, &small_disk(), "C:\\x");
        ui.begin_rename("C:\\x\\alpha.txt");
        let list = ui.list.clone();
        let list_has_it = |ui: &mut Ui| ui.visual.update(|window, cx| list.read(cx).focus.is_focused(window));
        assert!(!list_has_it(&mut ui), "the box holds the keyboard while it is open");
        ui.press(key);
        // The explorer's rename part clears `Tab::renaming` once it has heard.
        ui.settle_rename(None);
        assert!(list_has_it(&mut ui), "after {key} nothing holds the keyboard");
        // A key that is an action of the list reaches it again.
        ui.press("ctrl-a");
        assert!(!ui.selected().is_empty(), "Ctrl+A after {key}");
    }
}

#[gpui_kit::test]
fn a_rename_box_closed_by_going_elsewhere_leaves_the_focus_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let other = ui.visual.update(|_, cx| cx.focus_handle());
    ui.begin_rename("C:\\x\\alpha.txt");
    ui.visual.update(|window, cx| other.focus(window, cx));
    ui.frame();
    ui.close_rename();
    assert!(ui.visual.update(|window, _| other.is_focused(window)));
}

#[gpui_kit::test]
fn a_character_no_name_can_hold_is_refused(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.begin_rename("C:\\x\\alpha.txt");
    for sign in ["?", "\\"] {
        ui.press(sign);
    }
    // Nothing replaced the selected "alpha".
    assert_eq!(ui.box_text().as_deref(), Some("alpha.txt"));
    ui.press("enter");
    ui.settle_rename(None);
    assert_eq!(renames(&disk), [], "the name is the one it had");
}

#[gpui_kit::test]
fn a_new_folder_is_named_with_the_folders_in_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    let new = explorer::NewItem::Folder;
    let making = ui.explorer.update(&mut ui.visual, |e, cx| e.new_item(new, cx));
    ui.visual.foreground_executor().block_test(making);
    ui.frame();
    ui.frame();
    for sign in ["2", "\\", "q", "/"] {
        ui.press(sign);
    }
    assert_eq!(ui.box_text().as_deref(), Some("2\\q"), "/ is in no name");
    ui.visual
        .write_to_clipboard(ClipboardItem::new_string("3\\drafts".into()));
    ui.press("ctrl-v");
    ui.press("enter");
    ui.settle_rename(None);
    assert_eq!(disk.names("C:\\x\\2\\q3"), ["drafts"]);
}

#[gpui_kit::test]
fn a_name_that_cant_be_stays_in_the_box_with_the_keyboard(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.begin_rename("C:\\x\\alpha.txt");
    ui.press("ctrl-a");
    ui.visual.update(|window, cx| window.input("beta.md", cx));
    ui.press("enter");
    ui.frame();
    assert_eq!(ui.box_text().as_deref(), Some("beta.md"), "that name is taken");
    // Another one, right there.
    ui.visual.update(|window, cx| window.input("2", cx));
    ui.press("enter");
    ui.wait_for_row("beta.md2");
    ui.settle_rename(None);
    ui.press("ctrl-a");
    assert_eq!(ui.selected().len(), 4, "the list has the keyboard again");
    // Whoever has gone elsewhere before a slow drive says no doesn't come back to an open box.
    for key in ["enter", "tab"] {
        ui.begin_rename("C:\\x\\beta.md");
        ui.press("ctrl-a");
        ui.visual.update(|window, cx| window.input("beta.md2", cx));
        let focus = ui.list.read_with(&ui.visual, |list, _| list.focus.clone());
        ui.visual
            .update(|window, cx| window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx));
        ui.visual.update(|window, cx| focus.focus(window, cx));
        ui.settle_rename(None);
        assert_eq!(ui.box_text(), None, "after {key}");
    }
    // Nor does whoever leaves the box with that name in it.
    ui.begin_rename("C:\\x\\beta.md");
    ui.press("ctrl-a");
    ui.visual.update(|window, cx| window.input("beta.md2", cx));
    ui.click(0);
    ui.settle_rename(None);
    assert_eq!(ui.box_text(), None);
}

#[gpui_kit::test]
fn a_pasted_title_is_made_to_fit_and_f2_selects_the_next_part_of_the_name(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.begin_rename("C:\\x\\alpha.txt");
    let paste = |ui: &mut Ui, text: &str| {
        ui.visual.write_to_clipboard(ClipboardItem::new_string(text.into()));
        ui.press("ctrl-v");
        ui.box_text().expect("the box is open")
    };
    assert_eq!(
        paste(&mut ui, "Report: Q3/Q4 results?\r\nDraft\r\n"),
        "Report - Q3-Q4 results Draft.txt"
    );
    // What a name can have goes in as it is, over what is selected.
    ui.press("f2");
    assert_eq!(paste(&mut ui, "two  blanks "), "two  blanks .txt");
    // Each F2 selects the next part, which is what is typed over.
    for (times, typed, now) in [
        (1, "a", "a.txt"),
        (2, "b.md", "b.md"),
        (3, "rs", "b.rs"),
        (4, "c", "c.rs"),
    ] {
        (0..times).for_each(|_| ui.press("f2"));
        ui.visual.update(|window, cx| window.input(typed, cx));
        assert_eq!(ui.box_text().as_deref(), Some(now));
    }
}

#[gpui_kit::test]
fn an_empty_folder_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder("C:\\e", vec![]);
    let mut ui = open(cx, &disk, "C:\\e");
    assert_eq!(ui.labels(), Vec::<String>::new());
    assert_eq!(ui.role_of("This folder is empty"), Some(Role::Status));
}

/// Bug: an empty folder of a previous version, and a server that shares nothing, asked for files, which both refuse.
#[gpui_kit::test]
fn only_a_folder_that_takes_files_asks_for_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let old = r"\\?\GLOBALROOT\Device\HarddiskVolumeShadowCopy7\e";
    let disk = FakeDisk::new();
    for (path, bare) in [
        ("C:\\e", calm::Bare::Plain),
        (old, calm::Bare::ReadOnly),
        (r"\\server", calm::Bare::ReadOnly),
    ] {
        disk.folder(path, vec![]);
        let ui = open(cx, &disk, path);
        let found = ui
            .explorer
            .read_with(&ui.visual, |e, _| calm::Bare::of(e.active_tab().expect("a tab")));
        assert_eq!(found, bare, "{path}");
    }
}

#[gpui_kit::test]
fn a_folder_of_only_hidden_items_offers_to_show_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder("C:\\h", vec![hidden("C:\\h", ".secret")]);
    let mut ui = open(cx, &disk, "C:\\h");
    assert_eq!(ui.role_of("This folder only has hidden items."), Some(Role::Status));
    ui.visual.update(|window, cx| window.click("file-list-show-hidden", cx));
    ui.frame();
    assert_eq!(ui.labels(), [".secret"]);
}

#[gpui_kit::test]
fn beside_a_programs_dialog_a_folder_says_what_it_leaves_out(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder("C:\\h", vec![file("C:\\h", "a.txt", 1, 0), hidden("C:\\h", "b.png")]);
    let mut ui = open(cx, &disk, "C:\\h");
    let explorer = ui.explorer.clone();
    let act = |ui: &mut Ui, change: &dyn Fn(&mut Explorer, &mut Context<Explorer>)| {
        ui.visual.update(|_, cx| explorer.update(cx, |e, cx| change(e, cx)));
        ui.frame();
    };
    let pictures = FileKind::typed("*.png").expect("a pattern");
    act(&mut ui, &|e, cx| e.set_choosing(Choosing::Files(pictures.clone()), cx));
    assert_eq!(ui.role_of("No files of this kind"), Some(Role::Status));
    let asked = Rc::new(Cell::new(0));
    let heard = asked.clone();
    ui.visual.update(|_, cx| {
        cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
            if matches!(event, ExplorerEvent::Request(Request::EveryKind)) {
                heard.set(heard.get() + 1);
            }
        })
        .detach();
    });
    ui.visual.update(|window, cx| window.click("show-every-file", cx));
    ui.frame();
    assert_eq!(asked.get(), 1);
    // Files are no way to a folder, so there is nothing to press.
    act(&mut ui, &|e, cx| e.set_choosing(Choosing::Folder, cx));
    assert_eq!(ui.role_of("No folders here"), Some(Role::Status));
    assert_eq!(ui.role_of("Show every file"), None);
    // Words that match nothing say that, and an empty folder is empty.
    act(&mut ui, &|e, cx| e.set_filter("zz", None, cx));
    assert_eq!(ui.role_of("No folders here"), None);
    assert_eq!(ui.role_of("Nothing in this folder matches “zz”."), Some(Role::Status));
    disk.folder("C:\\e", vec![]);
    act(&mut ui, &|e, cx| {
        e.navigate(Location::parse("C:\\e"), NavOptions::default(), cx);
    });
    until(&mut ui, "the empty folder", |ui| {
        ui.role_of("This folder is empty").is_some()
    });
}

#[gpui_kit::test]
fn a_folder_windows_keeps_closed_says_why_and_offers_to_get_access(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.deny("C:\\locked");
    let mut ui = open(cx, &disk, "C:\\locked");
    assert_eq!(
        ui.role_of("You don't have permission to open “locked”"),
        Some(Role::Group)
    );
    assert_eq!(ui.role_of("Get access"), Some(Role::Button));
    assert_eq!(ui.role_of("Open in File Explorer"), Some(Role::Button));
    // Granting access opens it (the fake disk lets the folder open, and it is empty).
    disk.folder("C:\\locked", vec![file("C:\\locked", "inside.txt", 1, 0)]);
    ui.visual.update(|window, cx| window.click("file-list-get-access", cx));
    for _ in 0..20 {
        ui.frame();
        if !ui.labels().is_empty() {
            break;
        }
    }
    assert_eq!(ui.labels(), ["inside.txt"]);
}

#[gpui_kit::test]
fn a_closed_folder_whose_name_is_not_valid_unicode_goes_to_file_explorer_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder("C:\\h", vec![]);
    // The fake files its folders by their paths as text.
    disk.deny("C:\\locked\u{FFFD}");
    let odd = Location::from_path(path_with_unit("C:\\locked", 0xD800, ""));
    let mut ui = open(cx, &disk, "C:\\h");
    ui.explorer.update(&mut ui.visual, |e, cx| {
        e.navigate(odd.clone(), NavOptions::default(), cx);
    });
    ui.frame();
    ui.visual
        .update(|window, cx| window.click("file-list-open-in-file-explorer", cx));
    ui.frame();
    assert!(
        matches!(ui.events.borrow().last(), Some(FileListEvent::OpenInFileExplorer { folder }) if *folder == odd),
        "{:?}",
        ui.events.borrow()
    );
}

#[gpui_kit::test]
fn a_share_that_wants_a_password_offers_a_sign_in_right_there(cx: &mut TestAppContext) {
    use glint_core::remote::smb::Trouble;
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let share = "\\\\nas\\photos";
    disk.refuse_share(share, Trouble::SignIn);
    let mut ui = open(cx, &disk, share);
    assert_eq!(ui.role_of("Sign in to nas"), Some(Role::Group));
    assert_eq!(ui.role_of("Sign in…"), Some(Role::Button));
    assert_eq!(ui.role_of("Open in File Explorer"), Some(Role::Button));
    ui.visual
        .update(|window, cx| window.click("file-list-share-sign-in", cx));
    ui.frame();
    assert!(
        matches!(ui.events.borrow().last(), Some(FileListEvent::SignInToShare { path }) if path == share),
        "Sign in… asks for the share's connection dialog"
    );
    // A refused password, an account Windows won't let in: what fits is offered.
    disk.refuse_share(share, Trouble::WrongPassword);
    ui.explorer.update(&mut ui.visual, |e, cx| e.reload(None, cx).detach());
    ui.frame();
    assert_eq!(ui.role_of("nas didn't take the password"), Some(Role::Group));
    assert_eq!(ui.role_of("Sign in again…"), Some(Role::Button));
    // Signed in, it opens.
    disk.accept_share(share);
    disk.folder(share, vec![file(share, "beach.jpg", 1, 0)]);
    ui.explorer.update(&mut ui.visual, |e, cx| e.reload(None, cx).detach());
    for _ in 0..20 {
        ui.frame();
        if !ui.labels().is_empty() {
            break;
        }
    }
    assert_eq!(ui.labels(), ["beach.jpg"]);
}

#[gpui_kit::test]
fn a_server_that_wants_a_password_is_signed_in_to_for_all_it_shares(cx: &mut TestAppContext) {
    use glint_core::remote::smb::Trouble;
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let server = "\\\\nas-alone-for-glint";
    disk.refuse_share(server, Trouble::SignIn);
    let mut ui = open(cx, &disk, server);
    // It names no share: it is the server that is signed in to.
    assert_eq!(
        ui.described("Sign in to nas-alone-for-glint").as_deref(),
        Some(
            "nas-alone-for-glint wants a user name and password. Glint keeps them in Windows Credential Manager and signs in by itself from then on."
        )
    );
    ui.visual
        .update(|window, cx| window.click("file-list-share-sign-in", cx));
    ui.frame();
    assert!(
        matches!(ui.events.borrow().last(), Some(FileListEvent::SignInToShare { path }) if path == server),
        "{:?}",
        ui.events.borrow()
    );
    disk.refuse_share(server, Trouble::Asleep { wakeable: false });
    ui.explorer.update(&mut ui.visual, |e, cx| e.reload(None, cx).detach());
    ui.frame();
    assert_eq!(
        ui.described("nas-alone-for-glint isn't answering").as_deref(),
        Some("It may be asleep, switched off, or on another network. What it shares shows as soon as it answers.")
    );
}

/// A connection from another PC's settings has its user name and no password: that is said, not that the password was
/// refused. A portable copy, which has a password kept until its person signs out of Windows, says so where it asks for
/// one, unless passwords are to be kept on this PC.
#[gpui_kit::test]
fn a_share_without_a_password_on_this_pc_asks_for_it(cx: &mut TestAppContext) {
    use glint_core::remote::smb::Trouble;
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let share = "\\\\nas\\photos";
    disk.refuse_share(share, Trouble::NoPassword);
    let mut ui = open(cx, &disk, share);
    assert_eq!(
        ui.described("Sign in to nas").as_deref(),
        Some("Glint knows your user name for “photos”, but no password is kept on this PC. Type it to sign in.")
    );
    assert_eq!(ui.role_of("Sign in…"), Some(Role::Button));
    let folder = std::env::temp_dir().join(format!("glint-share-portable-{}", std::process::id()));
    let _pretended = glint_core::portable::testing::as_portable(&folder);
    let mut said = |trouble| {
        disk.refuse_share(share, trouble);
        ui.explorer.update(&mut ui.visual, |e, cx| e.reload(None, cx).detach());
        ui.frame();
        ui.described("Sign in to nas").unwrap_or_default()
    };
    for trouble in [Trouble::NoPassword, Trouble::SignIn] {
        assert_eq!(
            said(trouble),
            "nas wants a user name and password for “photos”. A portable Glint keeps the password until you sign out of Windows, and never in its folder.",
            "{trouble:?}"
        );
    }
    glint_core::portable::choose(|choices| choices.keep_passwords = true).expect("the folder can be written");
    assert!(said(Trouble::NoPassword).contains("no password is kept on this PC"));
    assert!(said(Trouble::SignIn).contains("signs in by itself from then on"));
    std::fs::remove_dir_all(&folder).expect("deleted");
}

#[gpui_kit::test]
fn a_share_whose_kept_password_cannot_be_read_says_so_and_offers_a_new_one(cx: &mut TestAppContext) {
    use glint_core::remote::smb::Trouble;
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let share = "\\\\nas\\photos";
    disk.refuse_share(share, Trouble::PasswordUnreadable);
    let mut ui = open(cx, &disk, share);
    assert_eq!(
        ui.role_of("Glint couldn't read the password for “photos”"),
        Some(Role::Group)
    );
    assert_eq!(ui.role_of("Sign in again…"), Some(Role::Button));
    assert_eq!(ui.role_of("Try again"), Some(Role::Button));
}

#[gpui_kit::test]
fn a_share_windows_wont_sign_in_to_says_why_and_what_helps(cx: &mut TestAppContext) {
    use glint_core::remote::smb::Trouble;
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let share = "\\\\192.168.1.6\\share";
    disk.refuse_share(share, Trouble::GuestOnly);
    let mut ui = open(cx, &disk, share);
    assert_eq!(
        ui.role_of("Windows won't sign in to 192.168.1.6 as a guest"),
        Some(Role::Group)
    );
    assert_eq!(ui.role_of("Sign in with an account…"), Some(Role::Button));
    for (trouble, heading) in [
        (Trouble::Unsigned, "Windows won't sign in to 192.168.1.6"),
        (
            Trouble::OtherAccount,
            "Windows is signed in to 192.168.1.6 as someone else",
        ),
    ] {
        disk.refuse_share(share, trouble);
        ui.explorer.update(&mut ui.visual, |e, cx| e.reload(None, cx).detach());
        ui.frame();
        assert_eq!(ui.role_of(heading), Some(Role::Group), "{trouble:?}");
        assert_eq!(ui.role_of("Try again"), Some(Role::Button), "{trouble:?}");
    }
}

#[gpui_kit::test]
fn a_sleeping_nas_says_so_and_wakes_when_asked(cx: &mut TestAppContext) {
    use glint_core::remote::smb::Trouble;
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let share = "\\\\nas-asleep-for-glint\\photos";
    disk.refuse_share(share, Trouble::Asleep { wakeable: true });
    let mut ui = open(cx, &disk, share);
    assert_eq!(ui.role_of("nas-asleep-for-glint isn't answering"), Some(Role::Group));
    assert_eq!(ui.role_of("Try again"), Some(Role::Button));
    ui.visual.update(|window, cx| window.click("file-list-share-wake", cx));
    ui.frame();
    assert!(
        matches!(ui.events.borrow().last(), Some(FileListEvent::WakeServer { path }) if path == share),
        "Wake sends the packet"
    );
    assert_eq!(
        ui.role_of("Waking nas-asleep-for-glint…"),
        Some(Role::Button),
        "and says it's waking"
    );
    // Up again, Try again opens it.
    disk.accept_share(share);
    disk.folder(share, vec![file(share, "a.jpg", 1, 0)]);
    ui.visual
        .update(|window, cx| window.click("file-list-share-try-again", cx));
    for _ in 0..20 {
        ui.frame();
        if !ui.labels().is_empty() {
            break;
        }
    }
    assert_eq!(ui.labels(), ["a.jpg"]);
    // One Glint doesn't know the network card of: nothing to wake, only Try again.
    let other = "\\\\nas-unknown-for-glint\\x";
    disk.refuse_share(other, Trouble::Asleep { wakeable: false });
    ui.explorer.update(&mut ui.visual, |e, cx| {
        e.navigate(Location::from_path(other), NavOptions::default(), cx);
    });
    ui.frame();
    assert_eq!(ui.role_of("nas-unknown-for-glint isn't answering"), Some(Role::Group));
    assert_eq!(ui.role_of("Try again"), Some(Role::Button));
    assert!(ui.role_of("Wake nas-unknown-for-glint").is_none());
}

#[gpui_kit::test]
fn a_folder_that_could_not_be_listed_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &FakeDisk::new(), "C:\\nope");
    assert_eq!(ui.role_of("Can't open this folder"), Some(Role::Alert));
}

#[gpui_kit::test]
fn a_filter_that_matches_nothing_says_so(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.explorer
        .update(&mut ui.visual, |e, cx| e.set_filter("zzz", None, cx));
    ui.frame();
    assert_eq!(ui.role_of("Nothing in this folder matches “zzz”."), Some(Role::Status));
    // Escape leaves the filter.
    ui.focus();
    ui.press("escape");
    assert_eq!(ui.labels().len(), 4);
}

#[gpui_kit::test]
fn group_headers_sit_between_the_rows_and_the_rows_keep_their_places(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.group_by = GroupBy::Kind));
    ui.frame();
    // The rows are the four items; the headers are named groups with their counts.
    assert_eq!(ui.labels().len(), 4);
    ui.visual.update(|window, _| {
        let headers = window.find_all_by_role(Role::Group);
        assert!(!headers.is_empty());
        let folders = window.find_by_label("Folders");
        assert_eq!(folders.description(), Some("1 item"));
    });
    // Arrow keys step over the headers: Down from the folder lands on the next item.
    ui.press("down");
    assert_eq!(ui.selected().len(), 1);
    let first = ui.selected();
    ui.press("down");
    assert_ne!(ui.selected(), first);
}

#[gpui_kit::test]
fn cloud_files_and_locked_archive_items_carry_their_marks(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let with = |name: &str, attrs: u32| {
        with_details(
            RawEntry {
                name: name.into(),
                size: 10,
                attrs,
                ..Default::default()
            },
            "C:\\c",
        )
    };
    disk.folder(
        "C:\\c",
        vec![
            with("online.txt", attr::OFFLINE),
            with("kept.txt", attr::PINNED),
            with("secret.zip", attr::IN_ARCHIVE | attr::ENCRYPTED),
            file("C:\\c", "x.the-long-extension-of-some-program", 10, 1_700_000_000_000),
            with("z.txt", attr::LINK),
        ],
    );
    let mut ui = open(cx, &disk, "C:\\c");
    assert_eq!(ui.role_of("Available when online"), Some(Role::Image));
    assert_eq!(ui.role_of("Always available on this device"), Some(Role::Image));
    assert_eq!(ui.role_of("Password-protected"), Some(Role::Image));
    assert_eq!(ui.role_of("A link to another file"), Some(Role::Image));
    // Bug: only a screen reader learned what the marks mean, a type that was cut stayed so, and where there is no date an
    // empty box came up at the pointer.
    for (id, i, has_one) in [
        ("file-list-cloud", 0_usize, true),
        ("file-list-lock", 2, true),
        ("file-list-link", 4, true),
        ("file-list-type", 0, false),
        ("file-list-type", 3, true),
        ("file-list-date", 0, false),
        ("file-list-date", 3, true),
    ] {
        let at = testing::by_id(&mut ui.visual, (id, i)).bounds().center();
        assert_eq!(testing::has_a_tip(&mut ui.visual, at), has_one, "{id} {i}");
    }
}

#[gpui_kit::test]
fn dragging_a_column_edge_resizes_it_and_the_width_is_kept_in_the_settings(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let (from, to, before) = ui.visual.update(|window, _| {
        let edge = window.find("file-list-edge-size").bounds().center();
        let size = window.find("file-list-sort-Size").bounds().size.width;
        (edge, point(edge.x - px(30.), edge.y), size)
    });
    assert_eq!(f32::from(before), 88., "5.5rem");
    ui.visual.update(|window, cx| window.drag(from, to, cx));
    ui.frame();
    let kept = ui.visual.update(|_, cx| state::settings(cx).columns.size);
    assert_eq!(kept, Some(118.));
    let after = ui
        .visual
        .update(|window, _| window.find("file-list-sort-Size").bounds().size.width);
    assert_eq!(f32::from(after), 118.);
    // A double-click on the edge gives the usual width back, when both clicks were on it.
    let edge = testing::bounds_of(&mut ui.visual, "file-list-edge-size").center();
    testing::second_click_at(&mut ui.visual, edge);
    ui.frame();
    assert_eq!(ui.visual.update(|_, cx| state::settings(cx).columns.size), kept);
    ui.visual
        .update(|window, cx| window.double_click("file-list-edge-size", cx));
    ui.frame();
    assert_eq!(ui.visual.update(|_, cx| state::settings(cx).columns.size), None);
}

/// Where the header's cells start, and how wide they are: the name, the date, the type and the size.
fn header_cells(ui: &mut Ui) -> [(f32, f32); 4] {
    ui.visual.update(|window, _| {
        ["Name", "Modified", "Type", "Size"].map(|key| {
            let cell = window.find(format!("file-list-sort-{key}")).bounds();
            (f32::from(cell.left()), f32::from(cell.size.width))
        })
    })
}

/// Drags the edge where `column` starts `by` pixels to the right, or to the left when that is negative.
fn drag_edge(ui: &mut Ui, column: &str, by: f32) {
    ui.visual.update(|window, cx| {
        let edge = window.find(format!("file-list-edge-{column}")).bounds().center();
        window.drag(edge, point(edge.x + px(by), edge.y), cx);
    });
    ui.frame();
}

/// What one of the two columns gets the other gives. It used to be taken from the names, beside a column as wide and as
/// empty as before (#42).
#[gpui_kit::test]
fn the_edge_between_two_columns_moves_no_other(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let [name, date, kind, size] = header_cells(&mut ui);
    let kept = |ui: &mut Ui| {
        ui.visual.update(|_, cx| {
            let columns = &state::settings(cx).columns;
            (columns.date, columns.r#type, columns.size)
        })
    };

    // Towards the names: the type narrows, the size widens.
    drag_edge(&mut ui, "size", -30.);
    let narrower = (kind.0, kind.1 - 30.);
    assert_eq!(
        header_cells(&mut ui),
        [name, date, narrower, (size.0 - 30., size.1 + 30.)]
    );
    assert_eq!(kept(&mut ui), (None, Some(98.), Some(118.)));
    // Away from them, past where it began.
    drag_edge(&mut ui, "size", 50.);
    let wider = (kind.0, kind.1 + 20.);
    assert_eq!(header_cells(&mut ui), [name, date, wider, (size.0 + 20., size.1 - 20.)]);
    // As far as it goes.
    drag_edge(&mut ui, "size", -400.);
    assert_eq!(kept(&mut ui), (None, Some(40.), Some(176.)));
    assert_eq!(header_cells(&mut ui)[..2], [name, date]);

    // A double-click: both as they were.
    ui.visual
        .update(|window, cx| window.double_click("file-list-edge-size", cx));
    ui.frame();
    assert_eq!(kept(&mut ui), (None, None, None));
    assert_eq!(header_cells(&mut ui), [name, date, kind, size]);

    // The first edge is the names' own: they give, and the columns after it stay.
    drag_edge(&mut ui, "modified", -30.);
    assert_eq!(
        header_cells(&mut ui),
        [(name.0, name.1 - 30.), (date.0 - 30., date.1 + 30.), kind, size]
    );
}

/// The same in the Arabic interface, where the columns run the other way.
#[gpui_kit::test]
fn the_edge_between_two_columns_follows_the_pointer_from_right_to_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    testing::set_rtl(true);
    ui.list.update(&mut ui.visual, |_, cx| cx.notify());
    ui.frame();
    let before = header_cells(&mut ui);
    drag_edge(&mut ui, "size", 30.);
    let after = header_cells(&mut ui);
    testing::set_rtl(false);
    let [name, date, kind, size] = before;
    assert!(size.0 < kind.0 && kind.0 < date.0 && date.0 < name.0, "mirrored");
    assert_eq!(
        after,
        [name, date, (kind.0 + 30., kind.1 - 30.), (size.0, size.1 + 30.)]
    );
}

/// The line stops and the pointer goes on, over the headings: the line stays lit, and they don't offer to sort.
#[gpui_kit::test]
fn only_the_edge_that_is_held_answers_the_pointer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let [edge, heading] = ui
        .visual
        .update(|window, _| ["file-list-edge-size", "file-list-sort-Name"].map(|id| window.find(id).bounds().center()));
    // Rests the pointer on the heading: whether a tooltip came, and whether a line is lit.
    let rest = |ui: &mut Ui, held: Option<MouseButton>| {
        ui.visual.simulate_mouse_move(heading, held, Modifiers::default());
        ui.frame();
        let at_once = ui.visual.update(|window, _| window.painted_quads().len());
        ui.visual.executor().advance_clock(Duration::from_secs(1));
        ui.frame();
        ui.visual.update(|window, cx| {
            let lit = theme::tokens(cx).primary.opacity(0.4).into();
            let quads = window.painted_quads();
            (quads.len() > at_once, quads.iter().any(|quad| quad.background == lit))
        })
    };
    assert_eq!(rest(&mut ui, None), (true, false));
    ui.visual
        .simulate_mouse_down(edge, MouseButton::Left, Modifiers::default());
    ui.frame();
    let left = Some(MouseButton::Left);
    ui.visual
        .simulate_mouse_move(edge - point(px(5.), px(0.)), left, Modifiers::default());
    ui.frame();
    assert_eq!(rest(&mut ui, left), (false, true));
    ui.visual
        .simulate_mouse_up(heading, MouseButton::Left, Modifiers::default());
    ui.frame();
    assert_eq!(rest(&mut ui, None), (true, false));
}

#[gpui_kit::test]
fn a_narrow_list_leaves_columns_out_as_the_web_did(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    // 1000 px is wide: date, type and size.
    assert!(
        ui.visual
            .update(|window, _| window.try_find("file-list-sort-Type").is_some())
    );
    ui.visual.simulate_resize(size(px(290.), px(700.)));
    ui.frame();
    ui.frame();
    // 290 px is 18rem: names and sizes only.
    ui.visual.update(|window, _| {
        assert!(window.try_find("file-list-sort-Type").is_none());
        assert!(window.try_find("file-list-sort-Modified").is_none());
        assert!(window.try_find("file-list-sort-Size").is_some());
    });
}

/// The first frame that draws the list in less room has the columns that fit it. It is not drawn once with the
/// columns it had, and the names squeezed out between them.
#[gpui_kit::test]
fn a_list_given_less_room_at_once_has_the_columns_for_it_in_its_first_frame(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    // The columns of the frame drawn last, after the name's.
    let columns = |ui: &Ui| {
        ui.list.read_with(&ui.visual, |list, _| {
            let column = |track: &Track| match track {
                Track::Column { id, .. } => Some(*id),
                _ => None,
            };
            list.frame.tracks.iter().filter_map(column).collect::<Vec<_>>()
        })
    };
    ui.frame();
    let all = columns(&ui);
    assert!(
        all.contains(&ColumnId::Modified) && all.contains(&ColumnId::Type),
        "{all:?}"
    );
    // The resize draws one frame: no other is asked for here.
    ui.visual.simulate_resize(size(px(290.), px(700.)));
    assert_eq!(columns(&ui), [ColumnId::Size]);
    // Issue #68: with a little more, the date is there without its time rather than not at all.
    ui.visual.simulate_resize(size(px(400.), px(700.)));
    assert_eq!(columns(&ui), [ColumnId::Modified, ColumnId::Size]);
    let dates = ui.list.read_with(&ui.visual, |list, _| list.frame.dates);
    assert_eq!(dates, layout::Dates::Short);
    // With its room back, so are they.
    ui.visual.simulate_resize(size(px(1000.), px(700.)));
    assert_eq!(columns(&ui), all);
}

/// `C:\big` with this many files, named so they sort in order.
fn big_disk(n: usize) -> FakeDisk {
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\big",
        (0..n)
            .map(|i| file("C:\\big", &format!("file{i:06}.txt"), i as u64, 0))
            .collect(),
    );
    disk.folder("C:\\big\\sub", vec![]);
    disk
}

#[gpui_kit::test]
fn a_hundred_thousand_rows_draw_only_the_ones_on_screen(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let started = Instant::now();
    let mut ui = open(cx, &big_disk(100_000), "C:\\big");
    let drawn = ui.labels().len();
    assert!(drawn > 10 && drawn < 80, "{drawn} rows drawn");
    // The last row is a key away, and scrolled to.
    ui.press("end");
    assert_eq!(ui.focused().as_deref(), Some("file099999.txt"));
    ui.frame();
    ui.visual.update(|window, _| {
        let last = window.find(("file-row", 99_999usize));
        assert_eq!(last.selected(), Some(true));
        assert!(last.visible());
    });
    assert!(ui.labels().len() < 80);
    eprintln!(
        "100k rows: opened, drawn and scrolled to the end in {:?}",
        started.elapsed()
    );
}

#[gpui_kit::test]
fn where_the_list_is_scrolled_is_kept_for_the_folder_and_comes_back(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = big_disk(500);
    let mut ui = open(cx, &disk, "C:\\big");
    ui.press("end");
    ui.frame();
    ui.frame();
    let (tab, place) = ui.explorer.read_with(&ui.visual, |e, _| {
        let tab = e.active_tab().map(|t| (t.id, format!("{}:list", t.view_key())));
        tab.unwrap_or((TabId(0), String::new()))
    });
    let kept = ui.explorer.read_with(&ui.visual, |e, _| e.saved_scroll(tab, &place));
    assert!(kept > 1000., "scrolled to the end, kept {kept}");
    // Into a subfolder and back: the list is where it was left.
    let go = ui.explorer.update(&mut ui.visual, |e, cx| {
        e.navigate_task(Location::from_path("C:\\big\\sub"), NavOptions::default(), cx)
    });
    ui.visual.foreground_executor().block_test(go);
    ui.frame();
    assert_eq!(ui.labels(), Vec::<String>::new());
    let back = ui.explorer.update(&mut ui.visual, Explorer::go_back);
    ui.visual.foreground_executor().block_test(back);
    ui.frame();
    ui.frame();
    let offset = ui.list.read_with(&ui.visual, |l, _| {
        -f32::from(l.scroll.0.borrow().base_handle.offset().y)
    });
    assert!((offset - kept).abs() < 30., "restored {offset}, kept {kept}");
    assert!(ui.labels().iter().any(|l| l == "file000499.txt"));
}

/// Another program asks for an item in a folder that a tab shows already.
#[gpui_kit::test]
fn an_item_asked_for_comes_into_view_wherever_the_list_was_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &big_disk(500), "C:\\big");
    let sees = |ui: &mut Ui| {
        ui.frame();
        ui.labels().contains(&"file000499.txt".to_string())
    };
    let ask = |ui: &mut Ui| {
        let item = LaunchTarget {
            path: Location::parse("C:\\big"),
            select: Some("C:\\big\\file000499.txt".into()),
        };
        ui.explorer.update(&mut ui.visual, |e, cx| {
            e.open_requested(&[item], cx);
        });
        ui.frame();
    };
    let leave_at = |ui: &mut Ui, top: f32| {
        ui.list.update(&mut ui.visual, |list, _| {
            list.scroll.0.borrow().base_handle.set_offset(point(px(0.), px(-top)));
        });
        ui.frame();
    };
    ask(&mut ui);
    assert!(sees(&mut ui));
    // The keyboard is on it still, and the list elsewhere.
    leave_at(&mut ui, 0.);
    assert!(!sees(&mut ui));
    ask(&mut ui);
    assert!(sees(&mut ui));
    // And from another tab, whose folder's list comes back where it was left.
    leave_at(&mut ui, 1000.);
    ui.explorer.update(&mut ui.visual, |e, cx| {
        e.new_tab(Some(Location::parse("C:\\big\\sub")), cx);
    });
    ui.frame();
    ask(&mut ui);
    assert!(sees(&mut ui));
}

#[gpui_kit::test]
fn the_arrow_keys_resting_on_a_folder_read_it_ahead(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    assert!(!disk.listed().iter().any(|p| p == "C:\\x\\docs"));
    ui.press("down");
    assert_eq!(ui.focused().as_deref(), Some("docs"));
    ui.visual.executor().advance_clock(Duration::from_millis(300));
    ui.frame();
    assert!(disk.listed().iter().any(|p| p == "C:\\x\\docs"), "{:?}", disk.listed());
}

#[gpui_kit::test]
fn more_than_ten_files_ask_before_they_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\m",
        (0..12).map(|i| file("C:\\m", &format!("f{i:02}.txt"), 1, 0)).collect(),
    );
    let mut ui = open(cx, &disk, "C:\\m");
    let asked = Rc::new(Cell::new(0));
    let heard = asked.clone();
    let _watch = ui.visual.update(|_, cx| {
        cx.subscribe(&ui.explorer, move |_, event: &ExplorerEvent, _| {
            if let ExplorerEvent::Request(Request::OpenMany { files }) = event {
                heard.set(files.len());
            }
        })
    });
    ui.press("ctrl-a");
    ui.press("enter");
    assert_eq!(asked.get(), 12);
}

#[gpui_kit::test]
fn arabic_names_are_named_as_they_are_and_the_arabic_interface_mirrors(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\ar",
        vec![
            folder("C:\\ar", "مجلد"),
            file("C:\\ar", "تقرير الربع 1.pdf", 2048, 0),
            file("C:\\ar", "report.txt", 5, 0),
        ],
    );
    let mut ui = open(cx, &disk, "C:\\ar");
    // The name reaches a screen reader as the file has it, without the layout-only isolates.
    assert_eq!(ui.labels(), ["مجلد", "report.txt", "تقرير الربع 1.pdf"]);
    let left_to_right = ui.visual.update(|window, _| {
        let name = window.find("file-list-sort-Name").bounds().origin.x;
        let size = window.find("file-list-sort-Size").bounds().origin.x;
        name < size
    });
    assert!(left_to_right);

    testing::set_rtl(true);
    ui.list.update(&mut ui.visual, |_, cx| cx.notify());
    ui.frame();
    let mirrored = ui.visual.update(|window, _| {
        let name = window.find("file-list-sort-Name").bounds().origin.x;
        let size = window.find("file-list-sort-Size").bounds().origin.x;
        name > size
    });
    assert!(mirrored, "in Arabic the name is at the right and the size at the left");
    // Keys and presses work the same.
    ui.click(2);
    assert_eq!(ui.selected(), ["تقرير الربع 1.pdf"]);
    ui.press("up");
    assert_eq!(ui.selected(), ["report.txt"]);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn each_pane_has_its_own_list_and_a_click_in_one_makes_it_the_active_pane(cx: &mut TestAppContext) {
    struct Two {
        left: Entity<FileList>,
        right: Entity<FileList>,
    }
    impl Render for Two {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            row()
                .size_full()
                .child(div().w(px(500.)).h_full().child(self.left.clone()))
                .child(div().w(px(500.)).h_full().child(self.right.clone()))
        }
    }
    let _guard = testing::lock();
    let disk = small_disk();
    cx.update(testing::init);
    cx.update(|cx| explorer::init_with(cx, disk.source()));
    let explorer = cx.update(|cx| explorer::explorer(cx));
    let task = explorer.update(cx, |e, cx| {
        e.navigate_task(Location::from_path("C:\\x"), NavOptions::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    explorer.update(cx, Explorer::toggle_dual);
    let (mut visual, _) = testing::open_window(cx, |window, cx| {
        let left = cx.new(|cx| FileList::new(0, window, cx));
        let right = cx.new(|cx| FileList::new(1, window, cx));
        cx.new(|_| Two { left, right })
    });
    visual.run_until_parked();
    visual.update(TestWindowExt::render_frame);
    assert_eq!(
        explorer.read_with(&visual, |e, _| e.active_pane()),
        1,
        "toggling dual makes the right pane active"
    );
    let rows = visual.update(|window, _| window.find_all_by_role(Role::ListBoxOption).len());
    assert_eq!(rows, 8);
    visual.update(|window, cx| {
        let both = window.find_all(("file-row", 1usize));
        assert_eq!(both.len(), 2);
        let on_the_left = both[0].bounds().center();
        window.pointer_down(on_the_left, MouseButton::Left, cx);
        window.pointer_up(on_the_left, MouseButton::Left, cx);
    });
    visual.run_until_parked();
    assert_eq!(explorer.read_with(&visual, |e, _| e.active_pane()), 0);
    let selected = explorer.read_with(&visual, |e, _| e.pane_tab(0).map(|t| t.selection.len()));
    assert_eq!(selected, Some(1));
    let other = explorer.read_with(&visual, |e, _| e.pane_tab(1).map(|t| t.selection.len()));
    assert_eq!(other, Some(0));
}

#[gpui_kit::test]
fn in_the_columns_view_left_goes_up_and_right_goes_into_the_focused_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    disk.folder("C:\\", vec![folder("C:\\", "x")]);
    let mut ui = open(cx, &disk, "C:\\x");
    ui.explorer
        .update(&mut ui.visual, |e, cx| e.set_view(ViewMode::Columns, None, cx));
    ui.frame();
    ui.press("down");
    assert_eq!(ui.focused().as_deref(), Some("docs"));
    ui.press("right");
    assert_eq!(ui.path(), "C:\\x\\docs");
    ui.press("left");
    assert_eq!(ui.path(), "C:\\x");
    // In the list view they do nothing.
    ui.explorer
        .update(&mut ui.visual, |e, cx| e.set_view(ViewMode::List, None, cx));
    ui.frame();
    ui.press("right");
    assert_eq!(ui.path(), "C:\\x");
}

impl Ui {
    /// Right-clicks the header and chooses the menu's row named by `path` (a submenu's name, then the row's).
    fn header_menu(&mut self, path: &[&str]) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.right_click("file-list-header", cx);
        });
        self.frame();
        self.choose_in_header_menu(path);
    }

    /// Chooses the row named by `path` of the header's menu, which is open.
    fn choose_in_header_menu(&mut self, path: &[&str]) {
        // The menu is capped and scrolls, so a row far down isn't on screen to click: choose it as a click would.
        let menu = self
            .list
            .read_with(&self.visual, |list, _| list.header_menu_view().cloned());
        let menu = menu.expect("the header's menu opened");
        let run = menu.read_with(&self.visual, |menu, _| {
            use crate::components::menus::Node;
            let mut nodes = menu.nodes().to_vec();
            for name in &path[..path.len() - 1] {
                nodes = nodes
                    .into_iter()
                    .find_map(|node| match node {
                        Node::Menu { label, items, .. } if label == *name => Some(items),
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("no submenu {name}"));
            }
            let last = path[path.len() - 1];
            nodes
                .into_iter()
                .find_map(|node| match node {
                    Node::Item(entry) if entry.label == last => Some(entry.run),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("no row {last}"))
        });
        self.visual.update(|_, cx| {
            menu.update(cx, |_, cx| cx.emit(crate::components::menus::MenuViewEvent::Chose(run)));
        });
        self.frame();
    }
}

#[gpui_kit::test]
fn the_headers_menu_is_a_menu_view_that_closes_after_a_choice(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        window.right_click("file-list-header", cx);
    });
    ui.frame();
    let open = ui
        .list
        .read_with(&ui.visual, |list, _| list.header_menu_view().cloned());
    let menu = open.expect("the menu opened");
    // The columns inline under their heading, then Sort by and Group by as submenus: a short list.
    let nodes = menu.read_with(&ui.visual, |menu, _| menu.nodes().to_vec());
    let shape: Vec<_> = nodes
        .iter()
        .filter_map(|n| match n {
            crate::components::menus::Node::Heading(h) => Some(format!("heading {h}")),
            crate::components::menus::Node::Menu { label, .. } => Some(format!("submenu {label}")),
            _ => None,
        })
        .collect();
    assert_eq!(shape, vec!["heading Columns", "submenu Sort by", "submenu Group by"]);
    // (Thirteen columns since the pictures' sides.)
    assert!(nodes.len() <= 17, "{} rows", nodes.len());
    ui.visual.update(|window, cx| window.click(("menu-row", 1usize), cx));
    ui.frame();
    assert!(
        ui.list
            .read_with(&ui.visual, |list, _| list.header_menu_view().is_none())
    );
}

#[gpui_kit::test]
fn the_headers_menu_chooses_columns_group_by_and_what_to_sort_by(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    // The columns come first, a check by those shown. Date modified is item 1: taking it out asks for the
    // folder's columns without it.
    ui.header_menu(&["Date modified"]);
    assert_eq!(
        ui.events().last(),
        Some(&FileListEvent::SetColumns {
            columns: vec![ColumnId::Type, ColumnId::Size]
        })
    );
    // Date taken (item 2) isn't shown: choosing it adds it, in its place in the order.
    ui.header_menu(&["Date taken"]);
    assert_eq!(
        ui.events().last(),
        Some(&FileListEvent::SetColumns {
            columns: vec![ColumnId::Modified, ColumnId::Taken, ColumnId::Type, ColumnId::Size]
        })
    );
    // Group by Kind (item 11).
    ui.header_menu(&["Group by", "Kind"]);
    let group = ui
        .explorer
        .read_with(&ui.visual, |e, _| e.active_tab().map(|t| t.group));
    assert_eq!(group, Some(GroupBy::Kind));
    let shared = ui.visual.update(|_, cx| state::settings(cx).group_by);
    assert_eq!(shared, GroupBy::None, "this folder's, not every one's");
    // Sort by Type (item 20), which isn't a column of the descending kind.
    ui.header_menu(&["Sort by", "Type"]);
    let sort = ui.explorer.read_with(&ui.visual, |e, _| e.active_tab().map(|t| t.sort));
    assert_eq!(sort.map(|s| (s.key, s.desc)), Some((SortKey::Type, false)));
    // One side of the pictures: its column shows, as any that is sorted by does.
    ui.header_menu(&["Sort by", "Width"]);
    let sort = ui.explorer.read_with(&ui.visual, |e, _| e.active_tab().map(|t| t.sort));
    assert_eq!(sort.map(|s| (s.key, s.desc)), Some((SortKey::Width, true)));
    let columns = vec![ColumnId::Modified, ColumnId::Type, ColumnId::Width, ColumnId::Size];
    assert_eq!(ui.events().last(), Some(&FileListEvent::SetColumns { columns }));
    // Under what to sort by: where the folders are.
    ui.header_menu(&["Sort by", "Files first"]);
    let place = ui
        .explorer
        .read_with(&ui.visual, |e, _| e.active_tab().map(|t| t.folders_at));
    assert_eq!(place, Some(FoldersAt::Last));
}

#[gpui_kit::test]
fn the_headers_group_by_is_for_its_own_pane(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    disk.folder("C:\\y", vec![file("C:\\y", "other.txt", 1, 1)]);
    let mut ui = open(cx, &disk, "C:\\x");
    ui.explorer.update(&mut ui.visual, Explorer::toggle_dual);
    let there = ui.explorer.update(&mut ui.visual, |e, cx| {
        e.navigate_task(Location::parse("C:\\y"), NavOptions::default(), cx)
    });
    ui.visual.foreground_executor().block_test(there);
    let panes = |ui: &Ui| {
        ui.explorer.read_with(&ui.visual, |e, _| {
            (e.active_pane(), [0, 1].map(|pane| e.pane_tab(pane).map(|t| t.group)))
        })
    };
    assert_eq!(panes(&ui), (1, [Some(GroupBy::None); 2]));
    ui.header_menu(&["Group by", "Kind"]);
    assert_eq!(panes(&ui), (0, [Some(GroupBy::Kind), Some(GroupBy::None)]));
}

#[test]
fn every_icon_the_list_draws_is_in_the_embedded_assets() {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::AllAssets;
    // A missing icon draws nothing and says nothing (kit.rs lists the shared ones; these are the list's own).
    for name in [
        IconName::Cloud,
        IconName::CircleCheck,
        IconName::RefreshCw,
        IconName::KeyRound,
        IconName::FileX,
        IconName::ChevronUp,
        IconName::ChevronDown,
        IconName::FolderLock,
        IconName::FolderOpen,
        IconName::FolderSearch,
        IconName::Trash,
        IconName::Images,
        IconName::Clock,
        IconName::SearchX,
        IconName::ShieldCheck,
        IconName::Info,
        IconName::Search,
        IconName::TriangleAlert,
        IconName::RotateCcw,
    ] {
        let path = name.path();
        assert!(matches!(AllAssets.load(&path), Ok(Some(_))), "{path} is not embedded");
    }
}

#[gpui_kit::test]
fn the_pointer_resting_on_a_folder_reads_it_ahead_and_leaving_stops_that(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        window.hover(("file-row", 0usize), cx);
    });
    ui.visual.executor().advance_clock(Duration::from_millis(1000));
    ui.frame();
    assert!(disk.listed().iter().any(|p| p == "C:\\x\\docs"), "{:?}", disk.listed());
}

#[gpui_kit::test]
fn a_folder_being_read_shows_a_bar_over_the_one_on_screen_and_a_state_when_there_is_none(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    assert_eq!(ui.role_of("Loading…"), None);
    // Into a folder that takes a while: the old list stays, with the bar over it.
    let gate = disk.hold("C:\\x\\docs");
    ui.explorer.update(&mut ui.visual, |e, cx| {
        e.navigate(Location::from_path("C:\\x\\docs"), NavOptions::default(), cx);
    });
    ui.frame();
    assert_eq!(ui.role_of("Loading…"), Some(Role::ProgressIndicator));
    assert_eq!(ui.labels().len(), 4, "the folder being left is still there");
    gate.send_blocking(()).ok();
    ui.frame();
    ui.frame();
    assert_eq!(ui.role_of("Loading…"), None);
    assert_eq!(ui.labels(), ["inner.txt"]);

    // The very first folder, still being read: a state, and no bar.
    let slow = FakeDisk::new();
    slow.folder("C:\\slow", vec![file("C:\\slow", "a.txt", 1, 0)]);
    let gate = slow.hold("C:\\slow");
    cx.update(|cx| explorer::init_with(cx, slow.source()));
    let explorer = cx.update(|cx| explorer::explorer(cx));
    explorer.update(cx, |e, cx| {
        e.navigate(Location::from_path("C:\\slow"), NavOptions::default(), cx);
    });
    let (mut visual, _) = testing::open_window(cx, |window, cx| cx.new(|cx| FileList::new(0, window, cx)));
    visual.run_until_parked();
    let role = visual.update(|window, cx| {
        window.render_frame(cx);
        window.try_find_by_label("Loading…").and_then(|e| e.role())
    });
    assert_eq!(role, Some(Role::Status));
    gate.send_blocking(()).ok();
    visual.run_until_parked();
}

#[gpui_kit::test]
fn the_time_to_show_a_folder_is_reported_to_the_explorer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.frame();
    ui.frame();
    let shown_in = ui
        .explorer
        .read_with(&ui.visual, |e, _| e.active_tab().map(|t| t.shown_in));
    assert!(shown_in.is_some_and(|ms| ms > 0.), "{shown_in:?}");
}

#[gpui_kit::test]
fn the_recycle_bin_says_where_each_item_was_deleted_from(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let deleted = |name: &str, origin: &str| {
        with_details(
            RawEntry {
                name: name.into(),
                size: 5,
                modified: 1_000,
                attrs: attr::RECYCLED,
                origin: Some(origin.into()),
                ..Default::default()
            },
            "C:\\$Recycle.Bin",
        )
    };
    disk.folder(
        "shell:RecycleBinFolder",
        vec![
            deleted("old.txt", "C:\\Users\\me\\Docs"),
            deleted("older.txt", "D:\\Work"),
        ],
    );
    let mut ui = open(cx, &disk, "shell:RecycleBinFolder");
    assert_eq!(ui.role_of("Recycle Bin"), Some(Role::ListBox));
    assert_eq!(ui.role_of("Deleted from"), Some(Role::ColumnHeader));
    assert_eq!(ui.role_of("Date deleted"), Some(Role::Button));
    assert_eq!(ui.labels(), ["old.txt", "older.txt"]);
    // The name and the place share the free width.
    ui.visual.update(|window, _| {
        let name = window.find("file-list-sort-Name").bounds().size.width;
        let place = window.find("file-list-where").bounds().size.width;
        assert!(place < name && place > name * 0.8, "{place:?} {name:?}");
    });
}

use crate::components::file_grid::thumbnail::{Ask, Fut, ThumbSource};
use crate::platform::dragdrop::{Answer, DropAnswers, DropEffect, DropEvent, DropPlace, Offer};
use gpui_kit::MouseButton;

impl Ui {
    /// Where row `i` is in the window.
    fn row_at(&mut self, i: usize) -> Bounds<Pixels> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.find(("file-row", i)).bounds()
        })
    }

    /// The list's area under the header, in the window.
    fn area(&mut self) -> Bounds<Pixels> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.find("file-list-area").bounds()
        })
    }

    fn down(&mut self, at: Point<Pixels>) {
        self.visual
            .update(|window, cx| window.pointer_down(at, MouseButton::Left, cx));
        self.frame();
    }

    fn drag_to(&mut self, at: Point<Pixels>) {
        self.visual
            .update(|window, cx| window.pointer_move(at, Some(MouseButton::Left), cx));
        self.frame();
    }

    fn up(&mut self, at: Point<Pixels>) {
        self.visual
            .update(|window, cx| window.pointer_up(at, MouseButton::Left, cx));
        self.frame();
    }

    fn anchor(&mut self) -> Option<String> {
        self.explorer.read_with(&self.visual, |e, _| {
            e.active_tab().and_then(|t| t.selection.anchor().map(testing::name_of))
        })
    }

    /// What the last frame was drawn from.
    fn frame_of(&mut self) -> Rc<Frame> {
        self.frame();
        self.list.read_with(&self.visual, |list, _| list.frame.clone())
    }

    fn lane(&mut self) -> String {
        self.explorer
            .read_with(&self.visual, |e, _| e.active_tab_id().to_string())
    }
}

#[gpui_kit::test]
fn ctrl_and_the_arrows_move_the_focus_without_touching_the_selection(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.click(1);
    ui.press("ctrl-down");
    ui.press("ctrl-down");
    assert_eq!(ui.selected(), ["alpha.txt"], "the selection stays");
    assert_eq!(ui.focused().as_deref(), Some("beta.md"), "the focus moved two rows");
    // Ctrl+Space then adds the focused item.
    ui.press("ctrl-space");
    assert_eq!(ui.selected(), ["alpha.txt", "beta.md"]);
    ui.press("ctrl-up");
    assert_eq!(ui.focused().as_deref(), Some("berry.png"));
    assert_eq!(ui.selected(), ["alpha.txt", "beta.md"]);
}

#[gpui_kit::test]
fn pressing_one_item_of_a_selection_moves_the_focus_and_anchor_and_narrows_on_release(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.click(1);
    ui.click_with(3, shift());
    assert_eq!(ui.selected(), ["alpha.txt", "berry.png", "beta.md"]);
    let at = ui.row_at(2).center();
    ui.down(at);
    assert_eq!(ui.selected(), ["alpha.txt", "berry.png", "beta.md"], "kept for a drag");
    assert_eq!(ui.focused().as_deref(), Some("berry.png"));
    assert_eq!(ui.anchor().as_deref(), Some("berry.png"));
    ui.up(at);
    assert_eq!(ui.selected(), ["berry.png"]);
}

#[gpui_kit::test]
fn a_drag_on_empty_space_selects_the_rows_it_crosses_and_ctrl_or_shift_adds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let last = ui.row_at(3);
    let below = point(last.center().x, last.bottom() + px(40.));
    let second = ui.row_at(1).center();
    // Nothing shows until the pointer has moved.
    ui.down(below);
    ui.visual
        .update(|window, _| assert!(window.try_find("file-list-marquee").is_none()));
    ui.drag_to(second);
    // The rectangle is drawn from where it began to the pointer.
    ui.visual.update(|window, _| {
        let rect = window.find("file-list-marquee").bounds();
        assert_eq!(rect.origin.y, second.y);
        assert_eq!(rect.bottom(), below.y);
    });
    // From below the last row up to the second: alpha, berry, beta. The first covered is the anchor, the last
    // has the focus.
    assert_eq!(ui.selected(), ["alpha.txt", "berry.png", "beta.md"]);
    assert_eq!(ui.anchor().as_deref(), Some("alpha.txt"));
    assert_eq!(ui.focused().as_deref(), Some("beta.md"));
    // Dragged back down to the third, fewer are covered.
    let third = ui.row_at(2).center();
    ui.drag_to(third);
    assert_eq!(ui.selected(), ["berry.png", "beta.md"]);
    ui.up(third);
    ui.visual
        .update(|window, _| assert!(window.try_find("file-list-marquee").is_none()));
    assert_eq!(
        ui.selected(),
        ["berry.png", "beta.md"],
        "kept when the button is let go"
    );

    // With Ctrl or Shift, what was selected stays.
    for held in [ctrl(), shift()] {
        ui.click(0);
        ui.visual.update(|window, cx| window.change_modifiers(held, cx));
        ui.down(below);
        ui.drag_to(third);
        ui.up(third);
        ui.visual
            .update(|window, cx| window.change_modifiers(Modifiers::default(), cx));
        assert_eq!(ui.selected(), ["docs", "berry.png", "beta.md"]);
    }
    // A press on empty space that never moves just clears the selection.
    ui.down(below);
    ui.up(below);
    assert_eq!(ui.selected(), Vec::<String>::new());
}

#[gpui_kit::test]
fn a_marquee_over_a_grouped_list_selects_the_rows_between_its_headers(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.group_by = GroupBy::Kind));
    ui.frame();
    let rows = ui.explorer.read_with(&ui.visual, |e, _| {
        let tab = e.active_tab().expect("a tab");
        tab.rows.iter().map(|row| row.name.clone()).collect::<Vec<_>>()
    });
    let last = ui.row_at(3);
    let below = point(last.center().x, last.bottom() + px(40.));
    ui.down(below);
    // Up into the header of the two text files, on to the picture above it, and back to the last file.
    let header = point(last.center().x, ui.row_at(2).top() - px(4.));
    ui.drag_to(header);
    assert_eq!(ui.selected(), ["alpha.txt", "beta.md"]);
    for first in [1, 3] {
        let to = ui.row_at(first).center();
        ui.drag_to(to);
        assert_eq!(ui.selected(), rows[first..]);
        assert_eq!(ui.anchor().as_ref(), Some(&rows[first]));
        assert_eq!(ui.focused().as_ref(), Some(&rows[3]));
    }
    ui.up(below);
}

#[gpui_kit::test]
fn a_marquee_held_beyond_the_bottom_scrolls_the_list_and_covers_what_comes_into_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &big_disk(300), "C:\\big");
    let area = ui.area();
    // Started the way a press on the empty part would (a long list has none on screen).
    let from = point(area.center().x, area.origin.y + px(40.));
    ui.list
        .update(&mut ui.visual, |list, cx| list.begin_marquee(from, false, cx));
    let held = point(area.center().x, area.bottom() - px(4.));
    ui.drag_to(held);
    // (The last row covered has the focus, which keeps it in view: a few pixels.)
    let before = ui.list.read_with(&ui.visual, |list, _| list.scroll_top());
    assert!(before < 28., "{before}");
    let covered = ui.selected().len();
    for _ in 0..10 {
        testing::frame_after(&mut ui.visual, Duration::from_millis(32));
        ui.frame();
    }
    // Sixteen rows a second, and more as the focus follows the last row covered.
    let after = ui.list.read_with(&ui.visual, |list, _| list.scroll_top());
    assert!(after >= before + 140., "{before} -> {after}");
    assert!(ui.selected().len() > covered, "more rows are covered after the scroll");
    ui.up(held);
    // It stops once the marquee is over.
    let stopped = ui.list.read_with(&ui.visual, |list, _| list.scroll_top());
    for _ in 0..10 {
        testing::frame_after(&mut ui.visual, Duration::from_millis(32));
    }
    let still = ui.list.read_with(&ui.visual, |list, _| list.scroll_top());
    assert!((still - stopped).abs() < 0.5, "{stopped} -> {still}");
}

#[gpui_kit::test]
fn the_middle_button_scrolls_the_list_held_or_clicked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &big_disk(300), "C:\\big");
    let top = |ui: &Ui| ui.list.read_with(&ui.visual, |list, _| list.scroll_top());
    let ticks = |ui: &mut Ui| {
        for _ in 0..10 {
            testing::frame_after(&mut ui.visual, Duration::from_millis(16));
        }
        ui.frame();
    };
    let row = ui.row_at(1);
    let (at, below) = (row.center(), row.center() + point(px(0.), px(150.)));
    // Held and moved down, the list scrolls toward the pointer; let go, it stops.
    ui.visual.update(|window, cx| {
        window.pointer_down(at, MouseButton::Middle, cx);
        window.pointer_move(below, Some(MouseButton::Middle), cx);
    });
    ticks(&mut ui);
    let held = top(&ui);
    assert!(held > 100., "{held}");
    ui.visual
        .update(|window, cx| window.pointer_up(below, MouseButton::Middle, cx));
    ticks(&mut ui);
    assert!((top(&ui) - held).abs() < 0.5, "{held} -> {}", top(&ui));
    // Clicked on a file, it scrolls with the pointer alone until the next click, which selects nothing.
    ui.visual.update(|window, cx| {
        window.pointer_down(at, MouseButton::Middle, cx);
        window.pointer_up(at, MouseButton::Middle, cx);
        window.pointer_move(below, None, cx);
    });
    ticks(&mut ui);
    let free = top(&ui);
    assert!(free > held + 100., "{held} -> {free}");
    ui.down(at);
    ui.up(at);
    ticks(&mut ui);
    assert!((top(&ui) - free).abs() < 0.5, "{free} -> {}", top(&ui));
    assert!(ui.selected().is_empty(), "{:?}", ui.selected());
}

/// A move names one held button, the left one before the middle one. Read as the middle one's release, it left the
/// list scrolling after the button was let go.
#[gpui_kit::test]
fn the_middle_buttons_scrolling_ends_at_its_release_with_another_button_held_too(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &big_disk(300), "C:\\big");
    let scrolling = |ui: &Ui| ui.list.read_with(&ui.visual, |list, _| list.autoscroll.is_some());
    let row = ui.row_at(1);
    let (at, below) = (row.center(), row.center() + point(px(0.), px(150.)));
    ui.visual.update(|window, cx| {
        window.pointer_down(at, MouseButton::Middle, cx);
        window.pointer_move(below, Some(MouseButton::Left), cx);
    });
    ui.frame();
    assert!(scrolling(&ui));
    ui.visual
        .update(|window, cx| window.pointer_up(below, MouseButton::Middle, cx));
    ui.frame();
    assert!(!scrolling(&ui));
}

#[gpui_kit::test]
fn the_middle_buttons_scrolling_ends_when_the_folder_changes_or_the_list_is_put_away(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &big_disk(300), "C:\\big");
    let scrolling = |ui: &Ui| ui.list.read_with(&ui.visual, |list, _| list.autoscroll.is_some());
    let at = ui.row_at(1).center();
    // Clicked on a file: the pointer steers from now on.
    let click = |ui: &mut Ui| {
        ui.visual.update(|window, cx| {
            window.pointer_down(at, MouseButton::Middle, cx);
            window.pointer_up(at, MouseButton::Middle, cx);
        });
        ui.frame();
    };
    click(&mut ui);
    assert!(scrolling(&ui));
    // Another folder opens in the tab, as the keyboard can make it while the pointer steers.
    ui.explorer.update(&mut ui.visual, |e, cx| {
        e.navigate(Location::from_path("C:\\big\\sub"), NavOptions::default(), cx);
    });
    ui.frame();
    assert!(!scrolling(&ui), "it was for the folder before");
    ui.explorer.update(&mut ui.visual, |e, cx| {
        e.navigate(Location::from_path("C:\\big"), NavOptions::default(), cx);
    });
    ui.frame();
    click(&mut ui);
    assert!(scrolling(&ui));
    // The tab goes to the grid: the list is kept, and takes no Esc for a mark nobody sees.
    ui.list.update(&mut ui.visual, FileList::pause);
    assert!(!scrolling(&ui));
}

/// Issue #14: the list's scrollbar lies over the list (as a plain child of the area it was laid out below the rows,
/// never seen), and shows while the pointer moves over the rows.
#[gpui_kit::test]
fn the_scrollbar_shows_while_the_pointer_moves_over_the_list(cx: &mut TestAppContext) {
    use gpui_kit::base::ScrollbarMode;
    use gpui_kit::component::Theme;
    let _guard = testing::lock();
    let mut ui = open(cx, &big_disk(300), "C:\\big");
    // As with Windows' "Always show scrollbars" off (`theme::sync_scrollbars_with_windows`).
    ui.visual
        .update(|_, cx| Theme::set_scrollbar_mode(ScrollbarMode::Scrolling, cx));
    ui.frame();
    let top = |ui: &Ui| ui.list.read_with(&ui.visual, |list, _| list.scroll_top());
    let area = ui.area();
    let track = point(area.right() - px(5.), area.bottom() - px(30.));
    // Hidden, the bar takes no press: the row under it does.
    ui.down(track);
    ui.up(track);
    assert!(top(&ui) < 0.5, "{}", top(&ui));
    assert_eq!(ui.selected().len(), 1, "{:?}", ui.selected());
    // The pointer moves over the rows, away from the bar: it shows, and a press on its track scrolls the list.
    ui.visual
        .update(|window, cx| window.pointer_move(area.center(), None, cx));
    ui.frame();
    let selected = ui.selected();
    ui.down(track);
    ui.up(track);
    assert!(top(&ui) > 100., "{}", top(&ui));
    // The press was the bar's alone: the row now under it isn't picked.
    assert_eq!(ui.selected(), selected);
}

#[gpui_kit::test]
fn cut_items_are_dimmed_until_pasted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    assert!(ui.frame_of().cut.is_empty());
    ui.explorer.update(&mut ui.visual, |e, cx| {
        e.copy_to_clipboard(vec!["C:\\x\\beta.md".into()], ClipboardMode::Cut, cx)
            .detach();
    });
    let frame = ui.frame_of();
    assert!(frame.cut.contains(Path::new("C:\\x\\beta.md")));
    assert_eq!(cells::dimness(true, false), Some(0.55));
    assert_eq!(cells::dimness(false, true), Some(0.45), "dragging is dimmer still");
    assert_eq!(cells::dimness(true, true), Some(0.45));
    assert_eq!(cells::dimness(false, false), None);
}

/// Pictures for the thumbnail service: every ask is answered with a 4 x 2 red picture.
#[derive(Default)]
struct Pictures {
    asked: RefCell<Vec<Ask>>,
}

impl ThumbSource for Rc<Pictures> {
    fn thumbnail(&self, ask: Ask) -> Fut<Result<glint_core::thumbs::Thumbnail, crate::core_bridge::CallError>> {
        let shows = if ask.path.contains("setup") {
            thumbnail::Shows::Icon
        } else {
            thumbnail::Shows::Contents
        };
        self.asked.borrow_mut().push(ask);
        let pixels = glint_core::thumbs::Pixels {
            width: 4,
            height: 2,
            bgra: [0, 0, 255, 255].iter().copied().cycle().take(4 * 2 * 4).collect(),
        };
        let answer = glint_core::thumbs::Thumbnail {
            pixels: Some(Arc::new(pixels)),
            lasting: true,
            from: glint_core::thumbs::ThumbFrom::Cache,
            ms: 1.5,
            shows,
        };
        Box::pin(async move { Ok(answer) })
    }

    fn cancel(&self, _: &str, _: Option<Vec<String>>, _: u32) {}
}

#[gpui_kit::test]
fn pictures_videos_and_programs_show_their_own_in_the_icon_cell_and_nothing_else_does(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\x",
        vec![
            folder("C:\\x", "docs"),
            file("C:\\x", "alpha.txt", 100, 0),
            file("C:\\x", "berry.png", 20_000, 0),
            file("C:\\x", "clip.mp4", 9_000, 0),
            file("C:\\x", "setup.exe", 70_000, 0),
            file("C:\\x", "to a page.lnk", 900, 0),
        ],
    );
    let pictures = Rc::new(Pictures::default());
    let mut ui = open_with(cx, &disk, "C:\\x", Some(Rc::new(pictures.clone())));
    // The service is asked for all but the folder and the text, in the list's one-rem square.
    until(&mut ui, "the pictures and the icons asked for", |_| {
        pictures.asked.borrow().len() >= 4
    });
    let mut asked: Vec<String> = pictures.asked.borrow().iter().map(|a| a.path.clone()).collect();
    asked.sort();
    let names = ["berry.png", "clip.mp4", "setup.exe", "to a page.lnk"];
    assert_eq!(asked, names.map(|name| format!("C:\\x\\{name}")));
    let lane = ui.lane();
    assert!(pictures.asked.borrow().iter().all(|a| a.lane == lane && a.size >= 16));
    // Once decoded, the cell draws the picture or the program's icon in the place of its kind's.
    for (row, is_icon) in [(2, false), (4, true)] {
        testing::until(
            &mut ui,
            "the picture in the cell",
            |ui| ui.visual.run_until_parked(),
            |ui| {
                let frame = ui.frame_of();
                let picture = ui.list.read_with(&ui.visual, |list, cx| {
                    let entry = frame.rows.get(row).cloned();
                    entry.and_then(|entry| list.look_of(&frame, &entry, cx))
                });
                matches!(picture, Some(thumbnail::Look::Picture(drawn)) if drawn.icon == is_icon)
            },
        );
    }
    let text_has_none = ui.list.read_with(&ui.visual, |list, cx| {
        let frame = list.frame.clone();
        let text = frame.rows.get(1).cloned();
        text.and_then(|entry| list.look_of(&frame, &entry, cx)).is_none()
    });
    assert!(text_has_none, "a text file keeps its icon");
}

#[gpui_kit::test]
fn with_list_thumbnails_off_nothing_is_asked(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let pictures = Rc::new(Pictures::default());
    let mut ui = open_setting(cx, &small_disk(), "C:\\x", Some(Rc::new(pictures.clone())), false);
    ui.frame();
    assert!(pictures.asked.borrow().is_empty());
    assert!(!ui.frame_of().thumbnails);
}

fn started() -> Vec<(Vec<PathBuf>, Offer)> {
    pointer::STARTED.with(|started| std::mem::take(&mut *started.borrow_mut()))
}

#[gpui_kit::test]
fn a_press_on_the_selection_that_moves_six_pixels_drags_it_out_of_the_window(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    started();
    ui.click(1);
    ui.click_with(2, shift());
    let start = ui.row_at(1).center();
    ui.down(start);
    // Less than the threshold is not a drag.
    ui.drag_to(point(start.x + px(3.), start.y + px(3.)));
    assert_eq!(started(), Vec::<(Vec<PathBuf>, Offer)>::new());
    ui.drag_to(point(start.x + px(6.), start.y + px(2.)));
    assert_eq!(
        started(),
        [(
            vec![PathBuf::from("C:\\x\\alpha.txt"), PathBuf::from("C:\\x\\berry.png")],
            Offer::Any
        )]
    );
    // Further moves don't start it again, and the release doesn't narrow the selection.
    ui.drag_to(point(start.x + px(60.), start.y));
    ui.up(start);
    assert_eq!(started(), Vec::<(Vec<PathBuf>, Offer)>::new());
    assert_eq!(ui.selected(), ["alpha.txt", "berry.png"]);
}

#[gpui_kit::test]
fn the_items_being_dragged_are_dimmed_only_while_the_drag_lasts(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    started();
    ui.click(1);
    let start = ui.row_at(1).center();
    ui.down(start);
    ui.drag_to(point(start.x + px(10.), start.y));
    assert_eq!(started().len(), 1);
    // The test's drag ends at once, as "copy": the dimming is over.
    assert!(ui.frame_of().dragging.is_empty());
    ui.list.update(&mut ui.visual, |list, _| {
        list.dragging = Arc::new([PathBuf::from("C:\\x\\alpha.txt")].into_iter().collect());
    });
    assert!(ui.frame_of().dragging.contains(Path::new("C:\\x\\alpha.txt")));
}

#[gpui_kit::test]
fn items_in_an_archive_are_extracted_first_and_those_in_the_recycle_bin_cannot_be_dragged(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let mut inside = file("C:\\x\\pack.zip", "readme.txt", 10, 0);
    inside.attrs |= attr::IN_ARCHIVE;
    disk.folder("C:\\x\\pack.zip", vec![inside]);
    let mut ui = open(cx, &disk, "C:\\x\\pack.zip");
    started();
    let asked = Rc::new(RefCell::new(Vec::new()));
    let sink = asked.clone();
    ui.visual.update(|_, cx| {
        cx.subscribe(&ui.list, move |_, event: &DragFromArchive, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    ui.click(0);
    let start = ui.row_at(0).center();
    ui.down(start);
    ui.drag_to(point(start.x + px(20.), start.y));
    ui.up(start);
    assert_eq!(
        *asked.borrow(),
        [DragFromArchive {
            paths: vec!["C:\\x\\pack.zip\\readme.txt".to_string()]
        }]
    );
    assert!(started().is_empty(), "the archive part drags the extracted copies");

    let disk = FakeDisk::new();
    let mut deleted = file("C:\\$Recycle.Bin", "old.txt", 5, 1_000);
    deleted.attrs |= attr::RECYCLED;
    disk.folder("shell:RecycleBinFolder", vec![deleted]);
    let mut ui = open(cx, &disk, "shell:RecycleBinFolder");
    started();
    ui.click(0);
    let start = ui.row_at(0).center();
    ui.down(start);
    ui.drag_to(point(start.x + px(20.), start.y));
    ui.up(start);
    assert_eq!(started(), Vec::<(Vec<PathBuf>, Offer)>::new());
}

impl Ui {
    fn dispatch(&mut self, answers: &DropAnswers, event: DropEvent) {
        self.visual
            .update(|window, cx| crate::drops::dispatch(event, answers, window, cx));
        self.frame();
    }

    /// Files come over `at`, and what the list answered.
    fn over(&mut self, answers: &DropAnswers, paths: &[impl AsRef<Path>], at: Point<Pixels>) -> Answer {
        let paths: Vec<PathBuf> = paths.iter().map(|path| path.as_ref().to_path_buf()).collect();
        // Each drag starts anew: GPUI keeps the files of the first one entered until the drag exits.
        self.dispatch(answers, DropEvent::Leave);
        self.dispatch(
            answers,
            DropEvent::Enter {
                paths,
                x: f32::from(at.x),
                y: f32::from(at.y),
            },
        );
        self.dispatch(
            answers,
            DropEvent::Over {
                x: f32::from(at.x),
                y: f32::from(at.y),
            },
        );
        answers.get()
    }
}

#[gpui_kit::test]
fn files_dragged_over_a_folder_row_go_into_it_and_elsewhere_into_the_folder_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    let answers = DropAnswers::default();
    let outside = ["D:\\Work\\report.docx"];
    // Over the folder row: "Copy to docs", and the row is lit.
    let docs = ui.row_at(0).center();
    assert_eq!(ui.over(&answers, &outside, docs), under("docs"));
    assert_eq!(ui.frame_of().drop_row.as_deref(), Some(Path::new("C:\\x\\docs")));
    // Over a file row, and the empty part: the folder shown.
    let file_row = ui.row_at(1).center();
    assert_eq!(ui.over(&answers, &outside, file_row), under("x"));
    assert_eq!(ui.frame_of().drop_row, None);
    let area = ui.area();
    let empty = point(area.center().x, area.bottom() - px(20.));
    assert_eq!(ui.over(&answers, &outside, empty), under("x"));
    // The header is part of the list too.
    let header = ui
        .visual
        .update(|window, _| window.find("file-list-header").bounds().center());
    assert_eq!(ui.over(&answers, &outside, header), under("x"));
    ui.dispatch(&answers, DropEvent::Leave);
    assert_eq!(ui.frame_of().drop_row, None, "nothing is lit once the drag has left");
}

#[gpui_kit::test]
fn a_drop_copies_or_moves_into_the_folder_under_the_pointer(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    let answers = DropAnswers::default();
    let files = vec![
        PathBuf::from("D:\\Work\\report.docx"),
        PathBuf::from("D:\\Work\\ملف.txt"),
    ];
    let docs = ui.row_at(0).center();
    ui.over(&answers, &files, docs);
    ui.dispatch(
        &answers,
        DropEvent::Drop {
            paths: files.clone(),
            x: f32::from(docs.x),
            y: f32::from(docs.y),
            drag: testing::drag_for(DropEffect::Copy),
        },
    );
    ui.frame();
    assert!(
        disk.ops()
            .iter()
            .any(|op| matches!(op, explorer::FileOp::Copy { sources, dest }
            if *sources == files && dest == "C:\\x\\docs")),
        "{:?}",
        disk.ops()
    );
    // Shift moves; on a file row it is the folder shown.
    let beta = ui.row_at(2).center();
    ui.over(&answers, &files, beta);
    ui.dispatch(
        &answers,
        DropEvent::Drop {
            paths: files.clone(),
            x: f32::from(beta.x),
            y: f32::from(beta.y),
            drag: testing::drag_for(DropEffect::Move),
        },
    );
    ui.frame();
    assert!(
        disk.ops()
            .iter()
            .any(|op| matches!(op, explorer::FileOp::Move { sources, dest }
            if *sources == files && dest == "C:\\x")),
        "{:?}",
        disk.ops()
    );
}

/// Bug: a drop with Alt or Ctrl+Shift showed Windows' link cursor, then copied the files.
#[gpui_kit::test]
fn a_link_drop_makes_links_not_copies(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    let answers = DropAnswers::default();
    let files = vec![PathBuf::from("D:\\Work\\report.docx")];
    let docs = ui.row_at(0).center();
    ui.over(&answers, &files, docs);
    ui.dispatch(
        &answers,
        DropEvent::Drop {
            paths: files.clone(),
            x: f32::from(docs.x),
            y: f32::from(docs.y),
            drag: testing::drag_for(DropEffect::Link),
        },
    );
    ui.frame();
    assert_eq!(disk.linked(), [(files, PathBuf::from("C:\\x\\docs"))]);
    assert_eq!(disk.ops(), [], "nothing was copied");
}

#[gpui_kit::test]
fn a_dropped_name_with_an_unpaired_surrogate_reaches_the_copy_as_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    let answers = DropAnswers::default();
    let lone = vec![path_with_unit("D:\\Work\\a", 0xDC00, "b.txt")];
    let docs = ui.row_at(0).center();
    assert_eq!(ui.over(&answers, &lone, docs), under("docs"));
    ui.dispatch(
        &answers,
        DropEvent::Drop {
            paths: lone.clone(),
            x: f32::from(docs.x),
            y: f32::from(docs.y),
            drag: testing::drag_for(DropEffect::Copy),
        },
    );
    ui.frame();
    assert!(
        disk.ops()
            .iter()
            .any(|op| matches!(op, explorer::FileOp::Copy { sources, dest }
            if *sources == lone && dest == "C:\\x\\docs")),
        "{:?}",
        disk.ops()
    );
}

#[gpui_kit::test]
fn a_drop_is_refused_where_the_files_already_are_and_into_themselves(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    let answers = DropAnswers::default();
    let docs = ui.row_at(0).center();
    let file_row = ui.row_at(1).center();
    // A folder over itself.
    assert_eq!(ui.over(&answers, &["C:\\x\\docs"], docs), Answer::Refuse);
    assert_eq!(ui.frame_of().drop_row, None);
    // Files from this folder over this folder.
    assert_eq!(ui.over(&answers, &["C:\\x\\alpha.txt"], file_row), Answer::Refuse);
    // A folder into one of its own subfolders.
    assert_eq!(
        ui.over(&answers, &["C:\\x"], docs),
        Answer::Refuse,
        "a folder can't go into one of its own"
    );
    // But a file of this folder into the folder row is fine.
    assert_eq!(ui.over(&answers, &["C:\\x\\alpha.txt"], docs), under("docs"));
}

#[gpui_kit::test]
fn nothing_is_dropped_into_a_closed_folder_and_a_closed_row_means_the_folder_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let answers = DropAnswers::default();
    let outside = ["D:\\Work\\report.docx"];

    // A folder Windows keeps closed.
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![]);
    disk.deny("C:\\x");
    let mut ui = open(cx, &disk, "C:\\x");
    let area = ui.area();
    assert_eq!(ui.over(&answers, &outside, area.center()), Answer::Refuse);

    // A closed folder's row isn't a place for files; it falls through to the folder shown.
    let disk = FakeDisk::new();
    let mut closed = folder("C:\\x", "locked");
    closed.attrs |= attr::CLOSED;
    disk.folder("C:\\x", vec![closed]);
    let mut ui = open(cx, &disk, "C:\\x");
    let row = ui.row_at(0).center();
    assert_eq!(ui.over(&answers, &outside, row), under("x"));
}

#[gpui_kit::test]
fn the_recycle_bin_takes_files_to_recycle_them_and_the_words_are_arabic_in_the_arabic_interface(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let mut deleted = file("C:\\$Recycle.Bin", "old.txt", 5, 1_000);
    deleted.attrs |= attr::RECYCLED;
    disk.folder("shell:RecycleBinFolder", vec![deleted]);
    let mut ui = open(cx, &disk, "shell:RecycleBinFolder");
    let answers = DropAnswers::default();
    let area = ui.area();
    let at = point(area.center().x, area.bottom() - px(20.));
    let got = ui.over(&answers, &["D:\\Work\\report.docx"], at);
    let Answer::Accept(into) = got else {
        panic!("the Recycle Bin takes files: {got:?}")
    };
    assert_eq!(into.place, DropPlace::RecycleBin, "a drop there always deletes");

    // The Arabic interface: the words, and a folder with an Arabic name.
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\ar",
        vec![folder("C:\\ar", "مجلد"), file("C:\\ar", "report.txt", 5, 0)],
    );
    let mut ui = open(cx, &disk, "C:\\ar");
    testing::set_rtl(true);
    ui.list.update(&mut ui.visual, |_, cx| cx.notify());
    ui.frame();
    let row = ui.row_at(0).center();
    let got = ui.over(&answers, &["D:\\Work\\ملف.txt"], row);
    testing::set_rtl(false);
    let Answer::Accept(into) = got else {
        panic!("a folder row takes files: {got:?}")
    };
    assert_eq!(into.name, "مجلد");
    assert_eq!(into.copy, "Copy to %1");
    assert_eq!(into.moves, "Move to %1");
}

#[gpui_kit::test]
fn the_menu_key_asks_for_the_menu_at_the_focused_rows_bottom_corner(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.click(2);
    ui.press("shift-f10");
    let row = ui.row_at(2);
    let area = ui.area();
    let events = ui.events();
    let Some(FileListEvent::ContextMenu { target, at, shift }) = events.last() else {
        panic!("{events:?}")
    };
    assert_eq!(target.as_deref(), Some(Path::new("C:\\x\\berry.png")));
    assert!(!shift);
    // 1.5 rem in from the start edge, on the row's bottom edge.
    assert_eq!(*at, Some(point(area.origin.x + px(24.), row.bottom())));

    // In the Arabic interface the corner is the other one.
    testing::set_rtl(true);
    ui.list.update(&mut ui.visual, |_, cx| cx.notify());
    ui.frame();
    ui.press("shift-f10");
    let events = ui.events();
    testing::set_rtl(false);
    let Some(FileListEvent::ContextMenu { at: Some(at), .. }) = events.last() else {
        panic!("{events:?}")
    };
    assert_eq!(at.x, area.right() - px(24.));
    assert_eq!(at.y, row.bottom());

    // With nothing focused it is the folder's menu, near the list's top.
    ui.press("escape");
    ui.press("shift-f10");
    let events = ui.events();
    let Some(FileListEvent::ContextMenu {
        target: None,
        at: Some(at),
        ..
    }) = events.last()
    else {
        panic!("{events:?}")
    };
    assert_eq!(at.y, area.origin.y + px(8.));
}

#[gpui_kit::test]
fn the_menu_key_follows_the_focused_row_when_the_list_is_scrolled(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &big_disk(300), "C:\\big");
    ui.click(0);
    ui.press("end");
    ui.press("menu");
    ui.frame();
    let area = ui.area();
    let events = ui.events();
    let Some(FileListEvent::ContextMenu { at: Some(at), .. }) = events.last() else {
        panic!("{events:?}")
    };
    assert!(at.y > area.origin.y && at.y <= area.bottom(), "{at:?} in {area:?}");
    // On the last row, at the end of the list.
    let last = ui.row_at(299);
    assert!(at.y > last.top() && at.y <= last.bottom(), "{at:?} in {last:?}");
}

impl Ui {
    /// Draws until what the rows asked for has landed: a frame asks for the facts its rows show (read on core's
    /// threads), and the next comes once they are read.
    fn settle(&mut self) {
        let reading = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| row_facts::try_shared(cx).is_some_and(|facts| facts.read(cx).reading()))
        };
        loop {
            self.frame();
            self.visual.run_until_parked();
            if !reading(&mut self.visual) {
                return;
            }
            testing::settle(&mut self.visual, "the rows' facts read", |cx| !reading(cx));
        }
    }

    /// What the row `i` says besides its name.
    fn said(&mut self, i: usize) -> Option<String> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find(("file-row", i))
                .and_then(|row| row.description().map(str::to_string))
        })
    }
}

/// A folder whose subfolder is measured: `C:\x\docs` holds `inner.txt` (1 byte).
#[gpui_kit::test]
fn a_folder_row_shows_its_measured_size_and_an_ellipsis_while_it_is_measured(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    // Nothing has measured the folder yet: no size, no ellipsis.
    assert_eq!(ui.said(0).as_deref(), Some("File folder"));
    let gate = disk.hold_sizes();
    let explorer = ui.explorer.clone();
    ui.visual.update(|_, cx| explorer.update(cx, Explorer::calc_sizes));
    ui.frame();
    assert_eq!(ui.said(0).as_deref(), Some("File folder, …"), "while it is measured");
    // Files keep their sizes meanwhile.
    assert_eq!(ui.said(1).as_deref(), Some("TXT file, 100 B"));
    drop(gate);
    until(&mut ui, "the folder measured", |ui| {
        ui.said(0).as_deref() == Some("File folder, 1 B")
    });
}

mod added;
mod facts;
mod find_states;
mod folds;
mod held;
mod into_archive;
mod marks;
mod name_click;
mod name_line;
mod on_disk;
mod open_in;
mod order;
mod rename_ideas;
mod rest;
mod shown_name;
mod sideways;
mod sweep;
mod titles;
mod whereabouts;

#[gpui_kit::test]
fn a_folder_read_ahead_says_what_it_holds_in_its_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    let said = |ui: &mut Ui, row: usize| -> Option<String> {
        ui.visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find(("file-list-peek", row))
                .and_then(|peek| peek.label().map(str::to_string))
        })
    };
    // Not read yet: its row says nothing of what is in it.
    assert_eq!(said(&mut ui, 0), None);
    // The keyboard comes to rest on the folder: it is read ahead, and its row says what Enter will show.
    ui.press("down");
    assert_eq!(ui.focused().as_deref(), Some("docs"));
    ui.visual.executor().advance_clock(Duration::from_millis(300));
    ui.frame();
    let words = said(&mut ui, 0).expect("the folder's row says what it holds");
    assert!(words.starts_with("1 file"), "{words}");
    // Only its own row, and never a file's.
    assert_eq!(said(&mut ui, 1), None);
    // Opened, it is the folder shown: nothing is left to say of it in a row.
    ui.press("enter");
    assert_eq!(ui.path(), "C:\\x\\docs");
    assert_eq!(said(&mut ui, 0), None);
}

#[gpui_kit::test]
fn hidden_items_count_in_a_folders_row_only_while_they_are_shown(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![folder("C:\\x", "docs"), file("C:\\x", "a.txt", 5, 0)]);
    disk.folder("C:\\x\\docs", vec![hidden("C:\\x\\docs", "desktop.ini")]);
    let mut ui = open(cx, &disk, "C:\\x");
    let said = |ui: &mut Ui| -> Option<String> {
        ui.visual.update(|window, cx| {
            window.render_frame(cx);
            let peek = window.try_find(("file-list-peek", 0_usize))?;
            peek.label().map(str::to_string)
        })
    };
    ui.press("down");
    ui.visual.executor().advance_clock(Duration::from_millis(300));
    ui.frame();
    assert_eq!(said(&mut ui).as_deref(), Some("Empty"));
    ui.visual
        .update(|_, cx| state::update(cx, |settings| settings.show_hidden = true));
    ui.settle();
    let words = said(&mut ui).expect("the folder's row says what it holds");
    assert!(words.starts_with("1 file"), "{words}");
}

/// Of what a folder holds the words say more than the band of its kinds.
#[gpui_kit::test]
fn in_a_narrow_column_the_words_of_what_a_folder_holds_are_whole_as_long_as_its_band_is_there(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.press("down");
    ui.visual.executor().advance_clock(Duration::from_millis(300));
    let mut widths = |wide: f32| {
        ui.visual.simulate_resize(size(px(wide), px(600.)));
        ui.visual.update(|window, cx| {
            window.render_frame(cx);
            let width = |id: &'static str| window.find((id, 0usize)).bounds().size.width;
            (width("file-list-peek"), width("file-list-peek-band"))
        })
    };
    let (whole, full_band) = widths(1200.);
    let words = whole - full_band;
    let mut given_way = 0;
    for wide in (200..700).rev().step_by(5) {
        let (all, band) = widths(nearest_f32(wide));
        if band > px(1.) {
            assert!(
                (all - band - words).abs() < px(1.),
                "{wide}: {all} with a band of {band}"
            );
        }
        given_way += usize::from(band < full_band - px(1.));
    }
    assert!(given_way > 0, "no column was narrow");
}

/// Bug: "2 folders · 13 files" was cut to "2 folders · 1…".
#[gpui_kit::test]
fn a_narrow_column_leaves_out_whole_facts_of_what_a_folder_holds(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (disk, docs) = (small_disk(), "C:\\x\\docs");
    let mut items = vec![folder(docs, "a"), folder(docs, "b")];
    items.extend((0..13).map(|n| file(docs, &format!("{n}.txt"), 1_024, 0)));
    disk.folder(docs, items);
    let mut ui = open(cx, &disk, "C:\\x");
    ui.press("down");
    ui.visual.executor().advance_clock(Duration::from_millis(300));
    let mut said = Vec::new();
    for wide in (200..900).rev().step_by(5) {
        ui.visual.simulate_resize(size(px(nearest_f32(wide)), px(600.)));
        let now = drawn_instead(&mut ui.visual, ("file-list-peek", 0_usize));
        // The columns beside the names leave one after another, which gives the words more room again each time.
        if !said.contains(&now) {
            said.push(now);
        }
    }
    let said = Vec::from_iter(said.iter().map(Option::as_deref));
    assert_eq!(
        said,
        [None, Some("2 folders · 13 files…"), Some("2 folders…"), Some("")]
    );
}

#[gpui_kit::test]
fn a_folder_being_renamed_gives_its_names_whole_cell_to_the_box(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    let peek = |ui: &mut Ui| -> bool {
        ui.visual.update(|window, cx| {
            window.render_frame(cx);
            window.try_find(("file-list-peek", 0usize)).is_some()
        })
    };
    // The keyboard is on the folder: its row says what it holds, after the name.
    ui.press("down");
    ui.visual.executor().advance_clock(Duration::from_millis(300));
    ui.frame();
    assert!(peek(&mut ui));
    // Its name is typed: the words would leave the box a third of the cell, and are not there.
    ui.begin_rename("C:\\x\\docs");
    ui.frame();
    assert!(!peek(&mut ui), "the box shares its cell with what the folder holds");
    // The typing is over: they are back.
    ui.press("escape");
    ui.frame();
    assert!(peek(&mut ui));
}

impl Ui {
    /// Where the box for a name ends, and where the head of the column that sorts by `key` begins.
    fn box_and_head(&mut self, key: &str) -> (Pixels, Pixels) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            let head = window.find(SharedString::from(format!("file-list-sort-{key}")));
            (window.find_by_label("New name").bounds().right(), head.bounds().left())
        })
    }
}

/// [#211](https://github.com/shadijhade/glint/issues/211)
#[gpui_kit::test]
fn the_box_of_a_long_name_lies_over_the_columns_it_needs(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let long = format!("{}.txt", "long ".repeat(40));
    disk.folder(
        "C:\\x",
        vec![file("C:\\x", "alpha.txt", 100, 0), file("C:\\x", &long, 100, 0)],
    );
    let mut ui = open(cx, &disk, "C:\\x");
    // A short name's box is in its own column, and grows once more is typed than that has room for.
    ui.begin_rename("C:\\x\\alpha.txt");
    let (end, modified) = ui.box_and_head("Modified");
    assert!(end <= modified, "{end:?} {modified:?}");
    ui.visual.update(|window, cx| window.input(&"wide ".repeat(40), cx));
    ui.frame();
    let (far, modified) = ui.box_and_head("Modified");
    assert!(far > modified && far > end, "{far:?} {modified:?}");
    // It gives nothing back while it is open.
    ui.press("ctrl-a");
    ui.visual.update(|window, cx| window.input("b", cx));
    ui.frame();
    assert_eq!(ui.box_and_head("Modified").0, far);
    ui.press("escape");
    ui.settle_rename(None);
    // The next one begins anew, and one that is long from the start has its room at once.
    ui.begin_rename("C:\\x\\alpha.txt");
    assert_eq!(ui.box_and_head("Modified").0, end);
    ui.press("escape");
    ui.settle_rename(None);
    ui.begin_rename(&format!("C:\\x\\{long}"));
    assert_eq!(ui.box_and_head("Modified").0, far);
}

#[gpui_kit::test]
fn a_folder_row_builds_its_words_only_while_the_pointer_or_the_keyboard_is_on_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    let said = |ui: &mut Ui| -> Option<String> {
        ui.visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find(("file-list-peek", 0usize))
                .and_then(|peek| peek.label().map(str::to_string))
        })
    };
    // The folder is read ahead, but nothing is on its row: the words are known and not built (they were built
    // clear, to be shown by the row's hover).
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.prefetch_folder("C:\\x\\docs", cx)));
    ui.frame();
    assert!(
        ui.list
            .read_with(&ui.visual, |list, _| list.peeks.has(Path::new("C:\\x\\docs")))
    );
    assert_eq!(said(&mut ui), None);
    // The pointer comes onto the row: it says what is in the folder, and gives it back when it leaves. A file's
    // row, or a folder with nothing read, is not drawn again for it.
    let list = ui.list.clone();
    ui.visual
        .update(|_, cx| list.update(cx, |list, cx| list.hover_folder_row(Path::new("C:\\x\\docs"), true, cx)));
    let words = said(&mut ui).expect("the pointer is on the folder");
    assert!(words.starts_with("1 file"), "{words}");
    ui.visual.update(|_, cx| {
        list.update(cx, |list, cx| {
            list.hover_folder_row(Path::new("C:\\x\\elsewhere"), false, cx);
        });
    });
    assert!(said(&mut ui).is_some(), "leaving another folder changes nothing");
    ui.visual.update(|_, cx| {
        list.update(cx, |list, cx| {
            list.hover_folder_row(Path::new("C:\\x\\docs"), false, cx);
        });
    });
    assert_eq!(said(&mut ui), None);
}

/// `C:\x` searched for "needle": `big.rs` holds it on four lines (three are listed, then "1 more matching line").
fn searched_inside(cx: &mut TestAppContext) -> (Ui, FakeDisk) {
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![folder("C:\\x", "docs"), file("C:\\x", "big.rs", 100, 0)]);
    disk.live_inside();
    let mut ui = open(cx, &disk, "C:\\x");
    let explorer = ui.explorer.clone();
    let task = ui.visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            e.set_filter("needle", None, cx);
            e.run_find("needle", &explorer::Wider::default(), cx)
        })
    });
    cx.foreground_executor().block_test(task);
    ui.frame();
    let id = disk
        .inside_searches()
        .last()
        .map(|request| request.id.clone())
        .expect("asked");
    let event = inside_event(
        &id,
        glint_core::TextSaid::Matches(vec![
            inside_match("C:\\x\\big.rs", "let needle = 1;\n", 3, 4, 10),
            inside_match("C:\\x\\big.rs", "needle();\n", 9, 0, 6),
            inside_match("C:\\x\\big.rs", "// needle\n", 12, 3, 9),
            inside_match("C:\\x\\big.rs", "end of needle\n", 20, 7, 13),
        ]),
    );
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.inside_heard(&event, cx)));
    ui.settle();
    (ui, disk)
}

#[gpui_kit::test]
fn the_more_line_of_a_file_lists_the_rest_of_its_matching_lines_where_it_stands(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, _disk) = searched_inside(cx);
    let said = |ui: &mut Ui, line: usize| -> Option<String> {
        ui.visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find(("file-hit", line))
                .and_then(|hit| hit.label().map(str::to_string))
        })
    };
    // The header, the file, three of its lines, then the count of the rest.
    assert_eq!(said(&mut ui, 4).as_deref(), Some("Line 12: // needle"));
    assert_eq!(said(&mut ui, 5).as_deref(), Some("1 more matching line"));
    assert_eq!(said(&mut ui, 6), None);
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(("file-hit", 5usize), cx);
    });
    ui.frame();
    // The fourth line takes its place, and nothing is left to count; the file stays selected, its preview not told
    // to show a line of the "more" line.
    assert_eq!(said(&mut ui, 5).as_deref(), Some("Line 20: end of needle"));
    assert_eq!(said(&mut ui, 6), None);
    let selected = ui.explorer.read_with(&ui.visual, |e, _| {
        e.active_tab().map(|t| t.selection.contains(Path::new("C:\\x\\big.rs")))
    });
    assert_eq!(selected, Some(true));
}

/// Bug: a press with Ctrl that took the file out of the selection left its line waiting, and a click on the file's own row
/// went to that line.
#[gpui_kit::test]
fn a_line_is_shown_only_while_its_file_is_selected(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, _disk) = searched_inside(cx);
    let mut waits = |modifiers: Modifiers| {
        ui.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click_with_modifiers(("file-hit", 3usize), modifiers, cx);
        });
        ui.frame();
        ui.visual.read(App::has_global::<Spot>)
    };
    assert!(waits(Modifiers::default()));
    assert!(!waits(ctrl()));
    assert!(waits(ctrl()), "it is selected again");
}

/// The "Inside files" header says how many lines matched in how many files, in a whole sentence for one line, for
/// several in one file and for several in several. A file the search's filters refuse counts for nothing, its lines
/// in later batches too.
#[gpui_kit::test]
fn the_inside_files_header_says_how_many_lines_matched_in_how_many_files(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\x",
        vec![
            file("C:\\x", "big.rs", 100, 0),
            file("C:\\x", "small.rs", 10, 0),
            file("C:\\x", "notes.md", 10, 0),
        ],
    );
    disk.live_inside();
    let mut ui = open(cx, &disk, "C:\\x");
    let explorer = ui.explorer.clone();
    let task = ui.visual.update(|_, cx| {
        explorer.update(cx, |e, cx| {
            e.set_filter("needle ext:rs", None, cx);
            e.run_find("needle ext:rs", &explorer::Wider::default(), cx)
        })
    });
    cx.foreground_executor().block_test(task);
    ui.frame();
    let id = disk
        .inside_searches()
        .last()
        .map(|request| request.id.clone())
        .expect("asked");
    // The search says it found `found`; then what the header says.
    let hear = |ui: &mut Ui, found: Vec<glint_core::TextMatch>| {
        let event = inside_event(&id, glint_core::TextSaid::Matches(found));
        ui.visual
            .update(|_, cx| explorer.update(cx, |e, cx| e.inside_heard(&event, cx)));
        ui.settle();
        ui.visual.update(|window, cx| {
            window.render_frame(cx);
            window
                .try_find_by_label("Inside files")
                .and_then(|header| header.description().map(str::to_string))
        })
    };
    let first = hear(
        &mut ui,
        vec![
            inside_match("C:\\x\\big.rs", "let needle = 1;\n", 3, 4, 10),
            inside_match("C:\\x\\notes.md", "a needle\n", 1, 2, 8),
        ],
    );
    assert_eq!(first.as_deref(), Some("1 line in 1 file"), "notes.md isn't a .rs file");
    let more = hear(
        &mut ui,
        vec![
            inside_match("C:\\x\\big.rs", "needle();\n", 9, 0, 6),
            inside_match("C:\\x\\notes.md", "another needle\n", 4, 8, 14),
            inside_match("C:\\x\\big.rs", "// needle\n", 12, 3, 9),
        ],
    );
    assert_eq!(more.as_deref(), Some("3 lines in 1 file"));
    let other = hear(&mut ui, vec![inside_match("C:\\x\\small.rs", "needle\n", 1, 0, 6)]);
    assert_eq!(other.as_deref(), Some("4 lines in 2 files"));
}

#[gpui_kit::test]
fn a_matching_line_shows_in_the_preview_when_pressed_and_opens_the_editor_at_it_when_double_pressed(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let (mut ui, disk) = searched_inside(cx);
    // One press: the file's preview is asked for that line, and nothing is opened.
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        window.click(("file-hit", 3usize), cx);
    });
    ui.frame();
    let spot = ui
        .visual
        .update(|_, cx| cx.try_global::<Spot>().map(|spot| spot.found.clone()));
    let found = Found {
        path: "C:\\x\\big.rs".into(),
        at: FoundAt::Line {
            line: 9,
            first: Some(0..6),
        },
    };
    assert_eq!(spot, Some(found));
    assert_eq!(disk.opened(), Vec::<(PathBuf, OpenHow)>::new());
    // Two presses, with an editor named in Settings: the editor opens the file at the line.
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.editor_path = "C:\\Code\\code.exe".into()));
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        window.double_click(("file-hit", 4usize), cx);
    });
    ui.frame();
    assert_eq!(
        disk.opened(),
        [(
            PathBuf::from("C:\\x\\big.rs"),
            OpenHow::EditorAt {
                editor: "C:\\Code\\code.exe".into(),
                line: 12
            }
        )]
    );
}

/// Bug: the editor for code was given the PDF, at a line that it hasn't.
/// A search for "needle" that found it in the document `name`, in lines with these labels and numbers.
fn found_in_a_document(cx: &mut TestAppContext, name: &str, lines: &[(&str, u64)]) -> (Ui, FakeDisk) {
    let disk = FakeDisk::new();
    disk.folder("C:\\x", vec![file("C:\\x", name, 100, 0)]);
    disk.live_inside();
    let mut ui = open(cx, &disk, "C:\\x");
    let explorer = ui.explorer.clone();
    let task = explorer.update(&mut ui.visual, |e, cx| {
        e.run_find("needle", &explorer::Wider::default(), cx)
    });
    cx.foreground_executor().block_test(task);
    ui.frame();
    let searches = disk.inside_searches();
    let id = &searches.last().expect("it is looked into").id;
    let found = lines.iter().map(|&(label, line)| glint_core::TextMatch {
        label: Some(label.into()),
        ..inside_match(&format!("C:\\x\\{name}"), "  a needle here\n", line, 4, 10)
    });
    let event = inside_event(id, glint_core::TextSaid::Matches(found.collect()));
    explorer.update(&mut ui.visual, |e, cx| e.inside_heard(&event, cx));
    ui.settle();
    (ui, disk)
}

impl Ui {
    /// What the preview is asked to show by a press on a matching line.
    fn asked_by(&mut self, line: usize) -> Option<Found> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.click(("file-hit", line), cx);
        });
        self.frame();
        self.visual
            .update(|_, cx| cx.has_global::<Spot>().then(|| cx.remove_global::<Spot>().found))
    }
}

#[gpui_kit::test]
fn a_passage_of_a_pdf_shows_in_the_preview_when_pressed_and_opens_the_pdf_in_its_own_app_when_double_pressed(
    cx: &mut TestAppContext,
) {
    let _guard = testing::lock();
    let (mut ui, disk) = found_in_a_document(cx, "report.pdf", &[("p. 3", 4), ("line 3", 4)]);
    // What opens it in its own app is told by the folder that comes up, as with a shortcut to one.
    disk.folder("C:\\opened", Vec::new());
    disk.on_open("C:\\x\\report.pdf", Some("C:\\opened"));
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.editor_path = "C:\\Code\\code.exe".into()));
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(("file-hit", 2usize)).label(), Some("Page 3: a needle here"));
    });
    let passage = Passage {
        page: 3,
        line: 4,
        first: 4..10,
        words: "needle".into(),
    };
    let found = Found {
        path: "C:\\x\\report.pdf".into(),
        at: FoundAt::Page(passage),
    };
    assert_eq!(ui.asked_by(2), Some(found));
    assert_eq!(ui.asked_by(3), None, "the text in a picture has no page to go to");
    assert_eq!(ui.path(), "C:\\x");
    ui.visual.update(|window, cx| {
        window.render_frame(cx);
        window.double_click(("file-hit", 2usize), cx);
    });
    ui.frame();
    assert_eq!(ui.path(), "C:\\opened");
    assert_eq!(disk.opened(), Vec::<(PathBuf, OpenHow)>::new(), "not by the editor");
}

/// What a press on the lines of [`found_in_a_document`] asks for in a document that is shown as one text.
fn quoted(name: &str, slide: Option<usize>, same_before: usize) -> Option<Found> {
    let parts = [("a ", false), ("needle", true), (" here", false)];
    let parts = parts.map(|(text, hit)| Segment { text: text.into(), hit });
    let line = Quote::new(&parts, same_before)?;
    Some(Found {
        path: format!("C:\\x\\{name}"),
        at: FoundAt::Quote(Quoted { slide, line }),
    })
}

/// The preview doesn't number a document's lines as the search does. It is told what the line says, and how many say the
/// same before it.
#[gpui_kit::test]
fn a_line_of_a_word_document_shows_in_the_preview_when_pressed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let name = "letter.docx";
    let (mut ui, _disk) = found_in_a_document(cx, name, &[("¶ 2", 1), ("¶ 7", 1)]);
    assert_eq!(ui.asked_by(2), quoted(name, None, 0));
    assert_eq!(ui.asked_by(3), quoted(name, None, 1));
}

#[gpui_kit::test]
fn a_line_of_a_slide_shows_in_the_preview_when_pressed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let name = "deck.pptx";
    let (mut ui, _disk) = found_in_a_document(cx, name, &[("slide 1", 1), ("slide 4", 1), ("slide 4", 6)]);
    assert_eq!(ui.asked_by(2), quoted(name, Some(1), 0));
    assert_eq!(
        ui.asked_by(3),
        quoted(name, Some(4), 0),
        "the same line before it is on another slide"
    );
    assert_eq!(ui.asked_by(4), quoted(name, Some(4), 1));
}

#[gpui_kit::test]
fn a_matching_line_opens_the_editor_only_when_both_clicks_were_on_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (mut ui, disk) = searched_inside(cx);
    ui.visual
        .update(|_, cx| state::update(cx, |s| s.editor_path = "C:\\Code\\code.exe".into()));
    ui.click_a_question_away();
    let line = testing::by_id(&mut ui.visual, ("file-hit", 4usize)).bounds().center();
    testing::press_at(&mut ui.visual, line, 2);
    ui.frame();
    assert_eq!(disk.opened(), Vec::<(PathBuf, OpenHow)>::new());
}

#[gpui_kit::test]
fn the_peeks_are_walked_again_only_when_a_folder_was_read_ahead_or_let_go(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    let walks = |ui: &Ui| ui.list.read_with(&ui.visual, |list, _| list.peeks.walks);
    ui.frame();
    let start = walks(&ui);
    for _ in 0..5 {
        ui.frame();
    }
    assert_eq!(walks(&ui), start, "frames that change nothing walk nothing");
    let explorer = ui.explorer.clone();
    ui.visual
        .update(|_, cx| explorer.update(cx, |e, cx| e.prefetch_folder("C:\\x\\docs", cx)));
    ui.frame();
    let read = walks(&ui);
    assert!(read > start, "a folder read ahead is looked at");
    for _ in 0..5 {
        ui.frame();
    }
    assert_eq!(walks(&ui), read);
}

/// What a frame asks of the folders read ahead when eight of them are (the most there are): the explorer's peeks
/// walked, sorted and rebuilt (what every frame did before, forced here by forgetting the generation) against the
/// one number a frame asks now. Run with --ignored --nocapture, in release.
#[gpui_kit::test]
#[ignore = "a timing run for release builds, read by hand with --nocapture"]
fn eight_folders_read_ahead_cost_a_frame_nothing_while_they_stay_as_they_are(cx: &mut TestAppContext) {
    const FRAMES: u32 = 20_000;
    /// What one frame's asking costs: nanoseconds and allocations.
    fn a_frame(mut ask: impl FnMut()) -> (f64, f64) {
        let started = Instant::now();
        let (allocations, ()) = allocations_of(|| (0..FRAMES).for_each(|_| ask()));
        let frames = f64::from(FRAMES);
        (
            nearest_f64(started.elapsed().as_nanos()) / frames,
            nearest_f64(allocations) / frames,
        )
    }
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let names: Vec<String> = (0..8).map(|i| format!("folder{i}")).collect();
    disk.folder("C:\\x", names.iter().map(|name| folder("C:\\x", name)).collect());
    for name in &names {
        let at = format!("C:\\x\\{name}");
        disk.folder(
            &at,
            (0..30).map(|i| file(&at, &format!("f{i}.txt"), 10 + i, 0)).collect(),
        );
    }
    let mut ui = open(cx, &disk, "C:\\x");
    let explorer = ui.explorer.clone();
    for name in &names {
        let at = format!("C:\\x\\{name}");
        ui.visual
            .update(|_, cx| explorer.update(cx, |e, cx| e.prefetch_folder(&at, cx)));
    }
    ui.settle();
    let mut peeks = Peeks::default();
    let ((walked_ns, walked_allocs), (steady_ns, steady_allocs)) = ui.explorer.read_with(&ui.visual, |e, _| {
        assert_eq!(peeks.read(e, false).len(), 8);
        let walked = a_frame(|| {
            peeks.made_of = None;
            std::hint::black_box(peeks.read(e, false));
        });
        let steady = a_frame(|| {
            std::hint::black_box(peeks.read(e, false));
        });
        (walked, steady)
    });
    println!(
        "a frame's peeks: {steady_ns:.0} ns and {steady_allocs:.1} allocations now; {walked_ns:.0} ns and {walked_allocs:.1} before"
    );
}

impl Ui {
    /// The middle of row `i`, in the window.
    fn middle_of(&mut self, i: usize) -> Point<Pixels> {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.find(("file-row", i)).bounds().center()
        })
    }

    /// The wheel turned over `at` with Ctrl held: three lines is a notch, away from you above zero.
    fn zoom_at(&mut self, at: Point<Pixels>, lines: f32) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.dispatch_event(
                ScrollEvent {
                    position: at,
                    delta: ScrollDelta::Lines(point(0., lines)),
                    modifiers: ctrl(),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        });
        self.frame();
    }

    /// Two fingers on a touchpad over `at`, going `delta` further apart (together below zero).
    fn pinch_at(&mut self, at: Point<Pixels>, delta: f32) {
        self.visual.update(|window, cx| {
            window.render_frame(cx);
            window.dispatch_event(
                PinchEvent {
                    position: at,
                    delta,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        });
        self.frame();
    }
}

/// Somebody wants another size and never another view ([#232](https://github.com/shadijhade/glint/issues/232)).
#[gpui_kit::test]
fn ctrl_and_the_wheel_leave_the_list_alone_for_whoever_keeps_the_view(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.visual.update(|_, cx| {
        state::update(cx, |settings| settings.grid.zoom_keeps_view = true);
    });
    let docs = ui.middle_of(0);
    ui.zoom_at(docs, 3.);
    ui.zoom_at(docs, 3.);
    assert_eq!(ui.events(), [FileListEvent::Limit { inward: true }]);
}

#[gpui_kit::test]
fn ctrl_and_the_wheel_ask_for_the_grid_and_never_change_the_folder(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let docs = ui.middle_of(0);
    let list = ui.list.clone();
    let top = ui.visual.update(|_, cx| list.read(cx).area.get().origin.y);
    // A notch toward you over a folder's row: the grid is asked for, with that row where the pointer is. The
    // folder is the same one (the zoom lays it out another way; it goes nowhere).
    ui.zoom_at(docs, 3.);
    assert_eq!(ui.path(), "C:\\x");
    assert_eq!(
        ui.events(),
        [FileListEvent::ZoomIn {
            anchor: Some((PathBuf::from("C:\\x\\docs"), Some(f32::from(docs.y - top))))
        }]
    );
    // A notch back: the list is as far out as the zoom goes, and says so once a spin.
    ui.events.borrow_mut().clear();
    ui.zoom_at(docs, -3.);
    ui.zoom_at(docs, -3.);
    assert_eq!(ui.path(), "C:\\x");
    assert_eq!(ui.events(), [FileListEvent::Limit { inward: false }]);
    ui.events.borrow_mut().clear();
    // Without Ctrl the wheel scrolls, as ever.
    ui.visual.update(|window, cx| {
        window.dispatch_event(
            ScrollEvent {
                position: docs,
                delta: ScrollDelta::Lines(point(0., 3.)),
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
    });
    ui.frame();
    assert_eq!(ui.path(), "C:\\x");
    assert!(ui.events().is_empty(), "{:?}", ui.events());
}

/// Issue #67: a notch went three rows and an eighth, and the header cut the row at the top.
#[gpui_kit::test]
fn the_wheel_never_leaves_the_row_at_the_top_cut(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &big_disk(300), "C:\\big");
    let area = ui.area();
    let row = ui
        .visual
        .update(|window, _| f32::from(ROW_HEIGHT.to_pixels(window.rem_size())));
    let part = f32::from(area.size.height) % row;
    assert!(part > 1. && part < row - 1., "whole rows in view: {part} px over");
    // Turns the wheel, and says how many rows are above the ones in view then.
    let mut turn = |delta: ScrollDelta| {
        ui.visual.update(|window, cx| {
            let event = ScrollEvent {
                position: area.center(),
                delta,
                ..Default::default()
            };
            window.dispatch_event(event.to_platform_input(), cx);
        });
        ui.frame();
        ui.list.read_with(&ui.visual, |list, _| list.scroll_top()) / row
    };
    let notches = |notches: f32| ScrollDelta::Lines(point(0., notches * 3.));
    let near = |rows: f32, to: f32| (rows - to).abs() < 0.01;
    let once = turn(notches(-1.));
    assert!(near(once, 3.), "{once}");
    let twice = turn(notches(-1.));
    assert!(near(twice, 6.), "{twice}");
    // At the end too, where the last row is whole as well.
    let end = turn(notches(-1000.));
    assert!(near(end, end.round()) && end > 200., "{end}");
    let up = turn(notches(1.));
    assert!(near(up, end - 3.), "{end} -> {up}");
    // A touchpad goes as far as the fingers do, and the next notch ends on a row's edge again.
    let touched = turn(ScrollDelta::Pixels(point(px(0.), px(-10.))));
    assert!(near(touched, up + 10. / row), "{up} -> {touched}");
    let back = turn(notches(1.));
    assert!(near(back, up - 3.), "{touched} -> {back}");
    // The End key goes as far as the wheel, with the last row in view.
    ui.press("end");
    ui.frame();
    let by_key = ui.list.read_with(&ui.visual, |list, _| list.scroll_top()) / row;
    assert!(near(by_key, end), "{by_key}, the wheel {end}");
    // A rectangle held at the bottom edge leaves it there.
    let list = ui.list.clone();
    let from = point(area.center().x, area.origin.y + px(40.));
    list.update(&mut ui.visual, |list, cx| list.begin_marquee(from, false, cx));
    let edge = point(from.x, area.bottom() - px(4.));
    ui.drag_to(edge);
    testing::frame_after(&mut ui.visual, Duration::from_millis(32));
    ui.frame();
    let held = list.read_with(&ui.visual, |list, _| list.scroll_top()) / row;
    assert!(near(held, end), "{held}, the end {end}");
    ui.up(edge);
    ui.visual.update(|window, _| {
        let bottom = window.find(("file-row", 299usize)).bounds().bottom();
        assert!(bottom <= area.bottom(), "{bottom:?} in {area:?}");
    });
}

/// Windows' wheel can be set to "one screen at a time", which took a list to its end in one notch.
#[gpui_kit::test]
fn a_wheel_that_goes_by_screens_goes_by_what_the_list_shows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &big_disk(300), "C:\\big");
    let area = ui.area();
    let row = ui
        .visual
        .update(|window, _| f32::from(ROW_HEIGHT.to_pixels(window.rem_size())));
    let mut turn = |screens: f32| {
        ui.visual.update(|window, cx| {
            let event = ScrollEvent {
                position: area.center(),
                delta: ScrollDelta::Lines(point(0., screens * WHEEL_SCREEN)),
                ..Default::default()
            };
            window.dispatch_event(event.to_platform_input(), cx);
        });
        ui.frame();
        ui.list.read_with(&ui.visual, |list, _| list.scroll_top()) / row
    };
    let shows = f32::from(area.size.height) / row;
    let once = turn(-1.);
    assert!(
        (once - once.round()).abs() < 0.01 && once > shows - 2.5 && once <= shows,
        "{once} rows of the {shows} in view"
    );
    let twice = turn(-1.);
    assert!((twice - once * 2.).abs() < 0.01, "{twice} after {once}");
    let back = turn(1.);
    assert!((back - once).abs() < 0.01, "{back}");
}

#[gpui_kit::test]
fn a_touchpads_pinch_asks_for_the_grid_once_the_fingers_are_a_notch_apart(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let docs = ui.middle_of(0);
    // The fingers a little apart: not yet a notch.
    ui.pinch_at(docs, 0.1);
    assert!(ui.events().is_empty(), "{:?}", ui.events());
    // Half as far again in all: the grid is asked for, on the row under the fingers.
    ui.pinch_at(docs, 0.4);
    assert!(
        matches!(
            ui.events().as_slice(),
            [FileListEvent::ZoomIn { anchor: Some((path, Some(_))) }] if path == "C:\\x\\docs"
        ),
        "{:?}",
        ui.events()
    );
    // Together again: the list has nowhere further out to go.
    ui.pinch_at(docs, -0.4);
    assert_eq!(ui.events().last(), Some(&FileListEvent::Limit { inward: false }));
    assert_eq!(ui.path(), "C:\\x");
}

#[gpui_kit::test]
fn a_dialog_in_front_of_the_list_takes_the_ctrl_wheel_and_the_pinch(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let docs = ui.middle_of(0);
    // Quick Look is such a dialog: over its picture they zoom the picture, and the list behind stays as it is.
    ui.visual
        .update(|window, cx| window.open_dialog(cx, |dialog, _, _| dialog));
    ui.frame();
    ui.zoom_at(docs, 3.);
    ui.pinch_at(docs, 0.5);
    assert!(ui.events().is_empty(), "{:?}", ui.events());
    // Once it is closed, they zoom the list again.
    ui.visual.update(WindowExt::close_dialog);
    ui.frame();
    ui.zoom_at(docs, 3.);
    assert!(
        matches!(ui.events().as_slice(), [FileListEvent::ZoomIn { .. }]),
        "{:?}",
        ui.events()
    );
}

#[gpui_kit::test]
fn a_rows_picture_is_where_it_is_drawn_and_the_grid_is_asked_to_show_what_the_list_did(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let (row, rem) = ui.visual.update(|window, cx| {
        window.render_frame(cx);
        (window.find(("file-row", 2usize)).bounds(), window.rem_size())
    });
    let list = ui.list.clone();
    let picture = ui
        .visual
        .update(|_, cx| list.read(cx).picture_of(Path::new("C:\\x\\berry.png"), rem))
        .expect("the row is drawn");
    // A square in the middle of its row's height, a little in from the row's start.
    assert!(picture.size.width == picture.size.height && picture.size.width > px(12.));
    assert!(
        (f32::from(picture.center().y) - f32::from(row.center().y)).abs() < 1.5,
        "{picture:?} in {row:?}"
    );
    assert!(
        picture.left() >= row.left() && picture.right() < row.left() + px(60.),
        "{picture:?} in {row:?}"
    );
    assert_eq!(
        ui.visual
            .update(|_, cx| list.read(cx).picture_of(Path::new("C:\\x\\nothing.txt"), rem)),
        None
    );
    // With no pointer on a row, the first row on screen is what the next view shows first.
    let anchor = ui.visual.update(|window, cx| list.read(cx).anchor_at(None, window));
    assert_eq!(anchor, Some((PathBuf::from("C:\\x\\docs"), None)));
    // The grid gave way to the list on an item: the list is told, and takes it on its next frame.
    ui.visual.update(|_, cx| {
        list.update(cx, |list, cx| {
            list.arrive(Some((PathBuf::from("C:\\x\\berry.png"), None)), None, cx);
        });
    });
    ui.frame();
    assert!(ui.visual.update(|_, cx| list.read(cx).landing.is_none()));
}

#[gpui_kit::test]
fn a_rows_spot_is_the_start_of_its_row_where_it_is_drawn(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    let row = ui.visual.update(|window, cx| {
        window.render_frame(cx);
        window.find(("file-row", 2usize)).bounds()
    });
    let list = ui.list.clone();
    let spot_of = |ui: &mut Ui, path: &str| {
        ui.visual
            .update(|window, cx| list.read(cx).spot_of(Path::new(path), window))
    };
    let spot = spot_of(&mut ui, "C:\\x\\berry.png").expect("the row is drawn");
    // On the row's own line, from its start edge, and no wider than the row.
    assert!(
        (f32::from(spot.origin.y) - f32::from(row.origin.y)).abs() < 1.5,
        "{spot:?} in {row:?}"
    );
    assert!(
        (f32::from(spot.size.height) - f32::from(row.size.height)).abs() < 1.5,
        "{spot:?} in {row:?}"
    );
    assert!(
        spot.size.width <= row.size.width + px(1.) && spot.size.width > px(40.),
        "{spot:?} in {row:?}"
    );
    // Spelled another way it is the same row; what the list doesn't show has no spot.
    assert_eq!(spot_of(&mut ui, "c:\\X\\BERRY.png\\"), Some(spot));
    assert_eq!(spot_of(&mut ui, "C:\\x\\nothing.txt"), None);
    assert_eq!(spot_of(&mut ui, "C:\\x\\.secret"), None);
}

#[gpui_kit::test]
fn tab_in_the_rename_box_renames_and_opens_the_box_on_the_next_row(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.begin_rename("C:\\x\\alpha.txt");
    ui.visual.update(|window, cx| window.input("gamma", cx));
    ui.press("tab");
    // The row after it in the list (berry sorts before beta), with its name selected in a box of its own.
    ui.settle_rename(Some("C:\\x\\berry.png"));
    assert_eq!(ui.role_of("New name"), Some(Role::TextInput));
    assert!(ui.labels().iter().any(|l| l.contains("gamma.txt")), "{:?}", ui.labels());
    assert_eq!(
        ui.events(),
        [],
        "the explorer was asked directly, not through the list's events"
    );
    // Shift+Tab with nothing typed: back one row in the order shown, with no rename.
    ui.press("shift-tab");
    ui.settle_rename(Some("C:\\x\\docs"));
    // Tab on the last row closes the box.
    ui.press("tab");
    ui.settle_rename(Some("C:\\x\\berry.png"));
    for _ in 0..3 {
        ui.press("tab");
        ui.frame();
    }
    ui.settle_rename(None);
}

#[gpui_kit::test]
fn a_tab_rename_that_fails_leaves_the_box_where_it_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    let said = Rc::new(RefCell::new(Vec::new()));
    let sink = said.clone();
    ui.visual.update(|_, cx| {
        cx.subscribe(&ui.explorer, move |_, event: &ExplorerEvent, _| {
            sink.borrow_mut().push(event.clone());
        })
        .detach();
    });
    ui.begin_rename("C:\\x\\alpha.txt");
    ui.press("ctrl-a");
    ui.visual.update(|window, cx| window.input("beta.md", cx));
    ui.press("tab");
    for _ in 0..40 {
        ui.frame();
    }
    // The name is taken: it is told, and the box is on the same item with what was typed.
    assert!(said.borrow().iter().any(|e| matches!(
        e,
        ExplorerEvent::Operation(explorer::OpNotice::Failed {
            what: explorer::Failing::Rename { .. },
            ..
        })
    )));
    ui.settle_rename(Some("C:\\x\\alpha.txt"));
    assert!(
        !ui.explorer
            .read_with(&ui.visual, |e, _| e.rename_busy(e.active_tab_id()))
    );
    assert_eq!(ui.role_of("New name"), Some(Role::TextInput));
    // The box is not stuck: Enter renames to what is typed (taken still, so it is told again), and Escape closes it.
    ui.press("enter");
    ui.frame();
    assert_eq!(ui.box_text().as_deref(), Some("beta.md"));
    ui.press("escape");
    ui.settle_rename(None);
    assert_eq!(
        renames(&disk),
        [
            renamed("C:\\x\\alpha.txt", "beta.md"),
            renamed("C:\\x\\alpha.txt", "beta.md")
        ],
        "Tab's try, then Enter's"
    );
}

impl Ui {
    /// Starts the box as the explorer does on F2, and gives the frames it needs.
    fn begin_rename(&mut self, path: &str) {
        self.explorer
            .update(&mut self.visual, |e, cx| e.begin_rename(Some(Path::new(path)), cx));
        self.frame();
        self.frame();
    }

    /// Waits until the explorer says `path` is being renamed (or nothing when `None`).
    fn settle_rename(&mut self, path: Option<&str>) {
        until(self, &format!("the rename at {path:?}"), |ui| {
            let now = ui
                .explorer
                .read_with(&ui.visual, |e, _| e.active_tab().and_then(|t| t.renaming.clone()));
            now.as_deref() == path.map(Path::new)
        });
        self.frame();
    }
}

#[gpui_kit::test]
fn file_lego_hover_dwell_lights_target_and_emits_compare(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(
        "C:\\notes",
        vec![file("C:\\notes", "a.txt", 10, 2), file("C:\\notes", "b.txt", 20, 1)],
    );
    let mut ui = open(cx, &disk, "C:\\notes");
    let answers = DropAnswers::default();
    let row0 = ui.row_at(0).center();
    let dragged = ["C:\\notes\\b.txt"];

    // Before 250 ms dwell, dragging within the same folder does not activate Lego.
    assert_eq!(ui.over(&answers, &dragged, row0), Answer::Refuse);
    assert_eq!(ui.frame_of().drop_pill, None);

    // Advance the simulated clock past the dwell so the hover timer fires.
    ui.visual.background_executor.advance_clock(Duration::from_millis(260));
    ui.frame();

    let answer = answers.get();
    assert!(
        matches!(&answer, Answer::Accept(u) if u.copy == "Compare with “a.txt”"),
        "expected Compare with “a.txt”, got {answer:?}"
    );
    assert_eq!(
        ui.frame_of().drop_pill,
        Some((PathBuf::from("C:\\notes\\a.txt"), "Compare with “a.txt”".to_string()))
    );

    // Dropping executes the File Lego event rather than regular file copy.
    ui.dispatch(
        &answers,
        DropEvent::Drop {
            paths: vec![PathBuf::from("C:\\notes\\b.txt")],
            x: f32::from(row0.x),
            y: f32::from(row0.y),
            drag: testing::drag_for(DropEffect::Copy),
        },
    );
    ui.frame();
    // The one that was dropped is the older one, which is on the left.
    let compare = LegoAction::CompareFiles {
        left: "C:\\notes\\b.txt".into(),
        right: "C:\\notes\\a.txt".into(),
    };
    assert!(ui.events().contains(&FileListEvent::FileLego(compare)));
}

/// Bug: of two files of a search's results the one that was dropped was on the left, whatever their dates.
#[gpui_kit::test]
fn of_two_results_that_a_drop_compares_the_older_one_is_on_the_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    let (old, new) = ("C:\\notes\\2024", "C:\\notes\\2025");
    disk.folder(
        "C:\\notes",
        vec![folder("C:\\notes", "2024"), folder("C:\\notes", "2025")],
    );
    disk.folder(old, vec![file(old, "plan.txt", 10, 1)]);
    disk.folder(new, vec![file(new, "plan.txt", 20, 2)]);
    let mut ui = open(cx, &disk, "C:\\notes");
    let search = ui.explorer.update(&mut ui.visual, |e, cx| {
        e.run_find("plan", &explorer::Wider::default(), cx)
    });
    cx.foreground_executor().block_test(search);
    ui.frame();
    let paths = [old, new].map(|folder| PathBuf::from(folder).join("plan.txt"));
    let answers = DropAnswers::default();
    for (dragged, onto) in [(&paths[1], &paths[0]), (&paths[0], &paths[1])] {
        let row = ui.explorer.read_with(&ui.visual, |e, _| {
            e.active_tab()
                .and_then(|tab| tab.rows.position_of(onto))
                .expect("it is among the results")
        });
        let at = ui.row_at(row).center();
        ui.over(&answers, &[&glint_model::paths::into_text(dragged)], at);
        ui.visual.background_executor.advance_clock(Duration::from_millis(260));
        ui.frame();
        ui.dispatch(
            &answers,
            DropEvent::Drop {
                paths: vec![dragged.clone()],
                x: f32::from(at.x),
                y: f32::from(at.y),
                drag: testing::drag_for(DropEffect::Copy),
            },
        );
        ui.frame();
    }
    let compared = LegoAction::CompareFiles {
        left: paths[0].clone(),
        right: paths[1].clone(),
    };
    let events = ui.events();
    let drops: Vec<_> = events
        .iter()
        .filter(|event| matches!(event, FileListEvent::FileLego(_)))
        .collect();
    assert_eq!(
        drops,
        [
            &FileListEvent::FileLego(compared.clone()),
            &FileListEvent::FileLego(compared)
        ]
    );
}

#[gpui_kit::test]
fn file_lego_dwell_fills_a_ring_then_arms_with_the_cue_and_names_what_it_fills(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = FakeDisk::new();
    disk.folder(
        r"C:\pack",
        vec![
            file(r"C:\pack", "bundle.zip", 10, 0),
            file(r"C:\pack", "notes.txt", 20, 0),
        ],
    );
    let mut ui = open(cx, &disk, r"C:\pack");
    let answers = DropAnswers::default();
    let archive = ui.row_at(0).center();
    let dragged = [r"C:\pack\notes.txt"];
    lego::SNAPS.with(|snaps| snaps.set(0));

    // The pointer comes to rest on the archive: the ring starts filling around the badge, and nothing is armed.
    assert_eq!(ui.over(&answers, &dragged, archive), Answer::Refuse);
    let arming = ui.frame_of().lego_arming.clone();
    assert_eq!(
        arming.as_ref().map(|(path, _)| path.as_path()),
        Some(Path::new(r"C:\pack\bundle.zip"))
    );
    assert_eq!(ui.frame_of().drop_pill, None);
    assert_eq!(lego::SNAPS.with(Cell::get), 0);
    // A move within the dwell doesn't restart it, nor arm it early.
    ui.visual.background_executor.advance_clock(Duration::from_millis(100));
    assert_eq!(ui.over(&answers, &dragged, archive), Answer::Refuse);
    assert_eq!(ui.frame_of().lego_arming, arming);
    assert_eq!(lego::SNAPS.with(Cell::get), 0);

    // After the dwell: armed, the cue fires once, and the pill names the archive the pack goes into.
    ui.visual.background_executor.advance_clock(Duration::from_millis(200));
    ui.frame();
    assert_eq!(lego::SNAPS.with(Cell::get), 1);
    assert_eq!(ui.frame_of().lego_arming, None);
    let words = "Add to “bundle.zip”";
    assert_eq!(
        ui.frame_of().drop_pill,
        Some((PathBuf::from(r"C:\pack\bundle.zip"), words.to_string()))
    );
    assert!(
        matches!(&answers.get(), Answer::Accept(u) if u.copy == "Add to %1" && u.name == "bundle.zip"),
        "{:?}",
        answers.get()
    );
    // Moving on over the same file keeps it armed without firing the cue again.
    ui.dispatch(
        &answers,
        DropEvent::Over {
            x: f32::from(archive.x) + 1.,
            y: f32::from(archive.y),
        },
    );
    assert_eq!(lego::SNAPS.with(Cell::get), 1);

    // Bug: a folder called as many call a list of checksums was one, and the archive was to be checked against it.
    let real = testing::Scratch::new("lego-folder");
    let sums = real.join("checksums");
    std::fs::create_dir(&sums).expect("a folder");
    let sums = glint_model::paths::into_text(&sums);
    ui.over(&answers, &[&sums], archive);
    ui.visual.run_until_parked();
    ui.visual.background_executor.advance_clock(Duration::from_millis(300));
    ui.over(&answers, &[&sums], archive);
    assert_eq!(
        ui.frame_of().drop_pill,
        Some((PathBuf::from(r"C:\pack\bundle.zip"), words.to_string()))
    );
}

#[gpui_kit::test]
fn a_row_selected_just_now_eases_its_fill_in_until_it_has_eased(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.visual.update(|_, cx| cx.set_reduce_motion(false));
    ui.frame();
    // Nothing is selected: no row is easing in (what the folder opened with doesn't ease either).
    assert!(ui.frame_of().fresh.is_empty());
    ui.click(0);
    ui.frame();
    let frame = ui.frame_of();
    let first = frame.rows.get(0).map(|entry| entry.path.clone()).expect("a row");
    assert!(frame.fresh.contains(&first), "the row just clicked eases in");
    assert_eq!(frame.fresh.len(), 1);
    // The frame after, with the same selection, is the same set (nothing is worked out again).
    let again = ui.frame_of();
    assert!(Arc::ptr_eq(&frame.fresh, &again.fresh));
    // Time passes: the overlay is gone, the row's own fill is the same colour.
    ui.visual.executor().advance_clock(Duration::from_millis(400));
    ui.frame();
    assert!(ui.frame_of().fresh.is_empty());
}

/// The folder `C:\\x` holds `names` now (and its folder), and the list has read it again: `names` in the order
/// the list shows them.
fn now_holds(ui: &mut Ui, disk: &FakeDisk, names: &[&str]) {
    let mut entries = vec![folder("C:\\x", "docs")];
    entries.extend(names.iter().map(|name| file("C:\\x", name, 100, 0)));
    disk.folder("C:\\x", entries);
    ui.explorer.update(&mut ui.visual, |e, cx| e.reload(None, cx).detach());
    let mut want = vec!["docs".to_string()];
    want.extend(names.iter().map(ToString::to_string));
    until(ui, "the folder read again", |ui| ui.labels() == want);
}

/// How line `line` is drawn in this frame, while the rows are on their way to their places.
fn way_of(ui: &mut Ui, line: usize) -> Option<settle::Way> {
    let frame = ui.frame_of();
    frame
        .settle
        .as_ref()
        .and_then(|(settle, along)| settle.way(line, *along))
}

/// How many lines that went are drawn on their way out in this frame.
fn going_out(ui: &mut Ui) -> usize {
    let frame = ui.frame_of();
    frame.settle.as_ref().map_or(0, |(settle, _)| settle.gone().len())
}

#[gpui_kit::test]
fn the_rows_under_a_file_that_went_come_up_and_one_that_came_is_uncovered(cx: &mut TestAppContext) {
    use settle::Way;
    let _guard = testing::lock();
    let disk = small_disk();
    let mut ui = open(cx, &disk, "C:\\x");
    ui.visual.update(|_, cx| cx.set_reduce_motion(false));
    now_holds(&mut ui, &disk, &["alpha.txt", "berry.png", "beta.md"]);
    ui.visual.executor().advance_clock(Duration::from_millis(400));
    assert!(ui.frame_of().settle.is_none(), "nothing came or went");
    // A file goes: the rows that were under it are drawn where they were, and come up.
    now_holds(&mut ui, &disk, &["berry.png", "beta.md"]);
    assert_eq!(way_of(&mut ui, 0), None, "the folder over it stays");
    for line in [1, 2] {
        let way = way_of(&mut ui, line);
        assert!(
            matches!(way, Some(Way::Off(off)) if off > 0. && off <= 1.),
            "line {line}: {way:?}"
        );
    }
    assert_eq!(
        going_out(&mut ui),
        1,
        "the file that went is drawn while they come up over it"
    );
    // They get there, and the list is still.
    ui.visual.executor().advance_clock(Duration::from_millis(400));
    assert!(ui.frame_of().settle.is_none());
    // One comes: the rows under its place go down, and uncover it as they do.
    now_holds(&mut ui, &disk, &["apple.txt", "berry.png", "beta.md"]);
    let (came, under) = (way_of(&mut ui, 1), way_of(&mut ui, 2));
    assert!(
        matches!(came, Some(Way::Shown(from, to)) if from == 0. && to < 0.5),
        "{came:?}"
    );
    assert!(
        matches!(under, Some(Way::Off(off)) if (-1. ..0.).contains(&off)),
        "{under:?}"
    );
    assert_eq!(going_out(&mut ui), 0, "no file went");
    ui.visual.executor().advance_clock(Duration::from_millis(400));
    assert!(ui.frame_of().settle.is_none());
    // The last one goes: nothing in view has another place, and it is still seen to go.
    now_holds(&mut ui, &disk, &["apple.txt", "berry.png"]);
    assert_eq!((way_of(&mut ui, 2), going_out(&mut ui)), (None, 1));
    ui.visual.executor().advance_clock(Duration::from_millis(400));
    assert!(ui.frame_of().settle.is_none());
    // Another order is another list: it is simply shown.
    ui.explorer.update(&mut ui.visual, |e, cx| {
        e.set_sort(
            Sort {
                key: SortKey::Name,
                desc: true,
            },
            cx,
        );
    });
    assert!(ui.frame_of().settle.is_none(), "sorted the other way");
    // And so is every change with motion reduced.
    ui.visual.update(|_, cx| cx.set_reduce_motion(true));
    now_holds(&mut ui, &disk, &["beta.md", "apple.txt"]);
    assert!(ui.frame_of().settle.is_none());
}

#[gpui_kit::test]
fn at_its_end_the_list_stays_there_and_the_rows_over_a_file_that_went_come_down(cx: &mut TestAppContext) {
    use settle::Way;
    let _guard = testing::lock();
    let disk = big_disk(60);
    let mut ui = open(cx, &disk, "C:\\big");
    ui.visual.update(|_, cx| cx.set_reduce_motion(false));
    ui.press("end");
    ui.frame();
    ui.visual.executor().advance_clock(Duration::from_millis(600));
    ui.frame();
    let row = ui
        .visual
        .update(|window, _| f32::from(ROW_HEIGHT.to_pixels(window.rem_size())));
    let top = |ui: &Ui| ui.list.read_with(&ui.visual, |list, _| list.scroll_top()) / row;
    let end = top(&ui);
    assert!(end > 20., "at the end: {end}");
    // The file six from the end goes.
    let left = (0..60u64)
        .filter(|i| *i != 54)
        .map(|i| file("C:\\big", &format!("file{i:06}.txt"), i, 0))
        .collect();
    disk.folder("C:\\big", left);
    ui.explorer.update(&mut ui.visual, |e, cx| e.reload(None, cx).detach());
    until(&mut ui, "the folder read again", |ui| {
        let rows = ui
            .explorer
            .read_with(&ui.visual, |e, _| e.active_tab().map(|t| t.rows.len()));
        rows == Some(59)
    });
    // The rows under it are where they were: the list is a line shorter and still at its end. The rows over it
    // were a line higher up, and come down.
    let (over, under) = (way_of(&mut ui, 53), way_of(&mut ui, 54));
    assert!(
        matches!(over, Some(Way::Off(off)) if (-1. ..0.).contains(&off)),
        "{over:?}"
    );
    assert_eq!(under, None);
    assert_eq!(way_of(&mut ui, 58), None);
    assert_eq!(going_out(&mut ui), 1);
    let now = top(&ui);
    assert!((now - (end - 1.)).abs() < 0.01, "{end} -> {now}");
}

#[gpui_kit::test]
fn nothing_eases_in_under_reduced_motion(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut ui = open(cx, &small_disk(), "C:\\x");
    ui.visual.update(|_, cx| cx.set_reduce_motion(true));
    ui.frame();
    ui.click(0);
    ui.frame();
    assert!(ui.frame_of().fresh.is_empty());
}

/// Bug: only "Costs…" was read of it, in each of a sheet's rows.
#[gpui_kit::test]
fn a_row_of_a_workbook_is_named_whole_and_shown_in_the_preview_when_pressed(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let lines = [("Costs 2026, row 9", 1), ("Costs 2026, row 43", 2)];
    let (mut ui, _disk) = found_in_a_document(cx, "budget.xlsx", &lines);
    let (places, whole) = ui.visual.update(|window, cx| {
        window.render_frame(cx);
        let places = [2_usize, 3].map(|line| window.find(("file-hit-place", line)).bounds().size.width);
        (places, width_at(theme::size::XS, "Costs 2026, row 43", window))
    });
    assert!(places == [places[0]; 2] && places[0] >= whole, "{places:?}, {whole:?}");
    let row = |row, first| Found {
        path: "C:\\x\\budget.xlsx".into(),
        at: FoundAt::Row(SheetRow {
            sheet: "Costs 2026".into(),
            row,
            first,
            words: "needle".into(),
        }),
    };
    assert_eq!(ui.asked_by(2), Some(row(9, Some(4..10))));
    // A later part of a row that is too long for one line, where the places aren't those in the row.
    assert_eq!(ui.asked_by(3), Some(row(43, None)));
}
