//! The files pinned in the sidebar: how they are drawn, opened, ordered and dropped on.

use super::*;
use crate::components::file_grid::thumbnail::{self, Ask, Fut, Look, Shows, ThumbSource};
use crate::components::sidebar::order::Movable;
use crate::core_bridge::CallError;
use crate::explorer::ExplorerEvent;
use glint_core::thumbs::{Pixels as Bits, ThumbFrom, Thumbnail};

const PAINT: &str = r"D:\Tools\paint.exe";
const PLAN: &str = r"D:\Docs\plan.docx";
const TOOLS: &str = r"D:\Desk\To tools.lnk";

/// Has a red picture for every file.
#[derive(Default)]
struct Pictures {
    asked: RefCell<Vec<String>>,
}

impl ThumbSource for Rc<Pictures> {
    fn thumbnail(&self, ask: Ask) -> Fut<Result<Thumbnail, CallError>> {
        self.asked.borrow_mut().push(ask.path);
        let pixels = Bits {
            width: 4,
            height: 4,
            bgra: [0, 0, 255, 255].iter().copied().cycle().take(4 * 4 * 4).collect(),
        };
        let answer = Thumbnail {
            pixels: Some(Arc::new(pixels)),
            lasting: true,
            from: ThumbFrom::Cache,
            ms: 1.,
            shows: Shows::Icon,
        };
        Box::pin(async move { Ok(answer) })
    }

    fn cancel(&self, _: &str, _: Option<Vec<String>>, _: u32) {}
}

impl World {
    fn pin_files(&mut self, files: &[&str]) {
        let files: Vec<_> = files
            .iter()
            .map(|file| (Location::from_path(*file), PinKind::File))
            .collect();
        self.cx.update(|window, cx| pins::set(&files, true, window, cx));
        self.cx.run_until_parked();
        self.frame();
    }

    /// The pinned files, in the order they are kept.
    fn pinned_files(&mut self) -> Vec<String> {
        let files = self
            .cx
            .update(|_, cx| persistence::app(cx).expect("a saved state").pinned_files.clone());
        files.iter().map(|file| file.text().into_owned()).collect()
    }

    /// The key of the row of a pinned place.
    fn key(place: &str) -> String {
        format!("p:{place}")
    }

    fn picture_of(&mut self, file: &str) -> Look {
        self.sidebar
            .read_with(&self.cx, |s, cx| s.picture(&Location::from_path(file), cx))
    }
}

/// [#80](https://github.com/shadijhade/glint/issues/80)
#[gpui_kit::test]
fn a_pinned_program_has_its_own_icon_and_a_document_that_of_its_type(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let pictures = Rc::new(Pictures::default());
    let source = pictures.clone();
    let mut w = world_with(cx, |cx| {
        thumbnail::init_with(cx, Rc::new(source));
    });
    w.pin_files(&[PAINT, PLAN]);
    assert_eq!(w.names()[5..8], ["# Pinned", "paint.exe", "plan.docx"]);
    w.settle(|w| {
        w.frame();
        matches!(w.picture_of(PAINT), Look::Picture(drawn) if drawn.icon)
    });
    assert!(matches!(w.picture_of(PLAN), Look::Icon));
    assert_eq!(*pictures.asked.borrow(), [PAINT], "it is asked for once");
    w.frame();
    assert_eq!(pictures.asked.borrow().len(), 1);
}

/// Issue #98.
#[gpui_kit::test]
fn a_pinned_file_has_the_switch_to_tiles_too_and_stands_beside_the_folders_as_one(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = world(cx);
    w.pin_files(&[PAINT]);
    w.click("Show Pinned as tiles");
    w.pin("D:\\Work");
    w.cx.run_until_parked();
    w.frame();
    let [folder, program] = ["D:\\Work", PAINT].map(|place| w.drawn("place", &World::key(place)));
    assert_eq!(folder.top(), program.top());
    assert!(program.left() >= folder.right(), "side by side: {folder:?} {program:?}");
}

#[gpui_kit::test]
fn back_at_the_window_only_pinned_files_in_sight_that_are_quick_to_ask_are_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (setup, on_share) = (r"C:\Tools\setup.exe", r"\\nas\tools\setup.exe");
    let pictures = Rc::new(Pictures::default());
    let source = pictures.clone();
    let mut w = world_with(cx, |cx| {
        thumbnail::init_with(cx, Rc::new(source));
    });
    let changed_at = |w: &mut World, at: i64| {
        for folder in [r"C:\Tools", r"\\nas\tools"] {
            w.disk.folder(folder, vec![file(folder, "setup.exe", 1, at)]);
        }
    };
    let asked = |file: &str| pictures.asked.borrow().iter().filter(|path| *path == file).count();
    let back = |w: &mut World| {
        w.cx.deactivate_window();
        w.cx.update(|window, _| window.activate_window());
        w.cx.run_until_parked();
        w.frame();
    };
    changed_at(&mut w, 1);
    w.pin_files(&[setup, on_share]);
    w.settle(|w| {
        w.frame();
        asked(setup) == 1 && asked(on_share) == 1
    });
    changed_at(&mut w, 2);
    back(&mut w);
    w.settle(|w| {
        w.frame();
        asked(setup) == 2
    });
    assert_eq!(asked(on_share), 1);
    // Its disk stands still, and isn't started for it.
    *w.fakes.asleep.lock().unwrap() = Some('C');
    changed_at(&mut w, 3);
    back(&mut w);
    assert_eq!(asked(setup), 2);
    *w.fakes.asleep.lock().unwrap() = None;
    // In a folded section there is nothing to see of them.
    w.cx.update(|_, cx| state::update(cx, |s| s.sidebar_folded = vec!["Pinned".into()]));
    back(&mut w);
    assert_eq!(asked(setup), 2);
}

/// Nobody asked for what was pinned before: a share isn't asked for it, and a disk that stands still isn't started.
#[gpui_kit::test]
fn a_drive_that_comes_has_only_pinned_files_read_that_are_quick_to_ask(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let (setup, on_share) = (r"C:\Tools\setup.exe", r"\\nas\tools\setup.exe");
    let pictures = Rc::new(Pictures::default());
    let source = pictures.clone();
    let mut w = world_with(cx, |cx| {
        thumbnail::init_with(cx, Rc::new(source));
        let files = [setup, on_share].map(Location::from_path).to_vec();
        persistence::update_app(cx, |app| app.pinned_files = files);
    });
    let asked_by = |w: &mut World, times: usize| {
        w.settle(|w| {
            w.frame();
            pictures.asked.borrow().len() >= times
        });
        pictures.asked.borrow().clone()
    };
    // As the window opened its disk was awake. It changes then, and has another picture once it is read again.
    assert_eq!(asked_by(&mut w, 1), [setup]);
    for folder in [r"C:\Tools", r"\\nas\tools"] {
        w.disk.folder(folder, vec![file(folder, "setup.exe", 1, 1)]);
    }
    let comes = |w: &mut World, letter: char| {
        let mut drives = w.explorer.read_with(&w.cx, |e, _| e.drives().to_vec());
        let path = format!("{letter}:\\");
        drives.push(Drive {
            path,
            ..drives[1].clone()
        });
        w.disk.set_drives(drives);
        let read = w.explorer.update(&mut w.cx, Explorer::refresh_drives);
        w.cx.foreground_executor().block_test(read);
        w.cx.run_until_parked();
        w.frame();
    };
    *w.fakes.asleep.lock().unwrap() = Some('C');
    comes(&mut w, 'F');
    assert_eq!(asked_by(&mut w, 1), [setup]);
    *w.fakes.asleep.lock().unwrap() = None;
    comes(&mut w, 'G');
    assert_eq!(asked_by(&mut w, 2), [setup, setup]);
}

#[gpui_kit::test]
fn a_click_on_a_pinned_file_opens_it_once_as_a_list_would(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // Nothing opens this one, which is said each time.
    let tried = Rc::new(Cell::new(0));
    let count = tried.clone();
    let explorer = w.explorer.clone();
    let _said = w.cx.update(|_, cx| {
        cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
            if matches!(event, ExplorerEvent::Notice(_)) {
                count.set(count.get() + 1);
            }
        })
    });
    w.pin_files(&[PAINT, TOOLS]);
    let paint = w.row_of(&World::key(PAINT));
    w.cx.update(|window, cx| {
        window.click_with_options(("place", paint), ClickOptions::new().with_count(2), cx);
    });
    w.cx.run_until_parked();
    assert_eq!(tried.get(), 1, "a double click is one");
    assert_eq!(w.path(), HOME);
    // The middle button opens a folder in a tab of its own: there is none here.
    w.middle_click("paint.exe");
    w.cx.run_until_parked();
    assert_eq!(tried.get(), 1);
    assert_eq!(w.explorer.read_with(&w.cx, |e, _| e.panes()[0].tabs.len()), 1);
    // Enter does as a click does.
    w.cursor_on(&World::key(PAINT));
    w.press("enter");
    w.cx.run_until_parked();
    assert_eq!(tried.get(), 2);

    // A shortcut to a folder leads there.
    w.disk.on_open(TOOLS, Some(DOCS));
    w.click("To tools.lnk");
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
    assert_eq!(
        w.names()[6..8],
        ["paint.exe", "To tools.lnk"],
        "one that is gone stays pinned"
    );
}

/// [#120](https://github.com/shadijhade/glint/issues/120)
#[gpui_kit::test]
fn a_pinned_program_that_is_open_comes_to_the_front_and_starts_again_with_shift(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    // Nothing opens in the test, which is said each time it is tried.
    let tried = Rc::new(Cell::new(0));
    let count = tried.clone();
    let explorer = w.explorer.clone();
    let _said = w.cx.update(|_, cx| {
        cx.subscribe(&explorer, move |_, event: &ExplorerEvent, _| {
            if matches!(event, ExplorerEvent::Notice(_)) {
                count.set(count.get() + 1);
            }
        })
    });
    w.pin_files(&[PAINT, PLAN]);
    w.fakes.running.lock().unwrap().push(PathBuf::from(PAINT));
    let shown = |w: &World| w.fakes.shown.lock().unwrap().len();
    w.click("paint.exe");
    w.cx.run_until_parked();
    assert_eq!((shown(&w), tried.get()), (1, 0));
    w.cursor_on(&World::key(PAINT));
    w.press("enter");
    w.cx.run_until_parked();
    assert_eq!((shown(&w), tried.get()), (2, 0));

    let paint = w.row_of(&World::key(PAINT));
    w.cx.update(|window, cx| {
        let with_shift = ClickOptions::new().with_modifiers(Modifiers::shift());
        window.click_with_options(("place", paint), with_shift, cx);
    });
    w.cx.run_until_parked();
    assert_eq!((shown(&w), tried.get()), (2, 1), "another one starts");
    w.press("shift-enter");
    w.cx.run_until_parked();
    assert_eq!((shown(&w), tried.get()), (2, 2));

    // A document has no window to look for, and a program without one starts.
    w.click("plan.docx");
    w.cx.run_until_parked();
    assert_eq!((shown(&w), tried.get()), (2, 3));
    w.fakes.running.lock().unwrap().clear();
    w.click("paint.exe");
    w.cx.run_until_parked();
    assert_eq!((shown(&w), tried.get()), (3, 4));
}

#[gpui_kit::test]
fn a_pinned_files_menu_shows_it_in_its_folder_and_unpins_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let file = format!(r"{DOCS}\a.txt");
    w.pin_files(&[&file]);
    let row = w.row_of(&World::key(&file));
    let rows = |w: &mut World| w.title_rows().into_iter().map(|(_, name, _)| name).collect::<Vec<_>>();
    w.right_click(("place", row));
    assert_eq!(
        rows(&mut w),
        [
            "Open",
            "Open file location",
            "Rename in sidebar…",
            "Move to Quick access",
            "Unpin from sidebar"
        ]
    );
    assert!(w.requests.borrow().is_empty(), "it isn't a folder's menu");
    w.choose("Open file location");
    w.settle(|w| w.path() == DOCS && !w.tab_loading());
    w.right_click(("place", row));
    w.choose("Unpin from sidebar");
    w.cx.run_until_parked();
    assert_eq!(w.pinned_files(), [""; 0]);
    assert!(!w.names().contains(&"# Pinned".to_string()));
}

/// What a drag does is in reach of the keyboard, as it is for a pinned folder.
#[gpui_kit::test]
fn a_pinned_files_menu_puts_it_elsewhere_in_the_sidebar(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.pin_files(&[PAINT, PLAN]);
    let choose = |w: &mut World, file: &str, choice: &str| {
        let row = w.row_of(&World::key(file));
        w.right_click(("place", row));
        w.choose(choice);
        w.cx.run_until_parked();
        w.frame();
    };
    choose(&mut w, PLAN, "Move up in sidebar");
    assert_eq!(w.pinned_files(), [PLAN, PAINT]);
    choose(&mut w, PLAN, "Move down in sidebar");
    assert_eq!(w.pinned_files(), [PAINT, PLAN]);
    choose(&mut w, PLAN, "Move to Quick access");
    assert_eq!(w.names()[4..8], ["Documents", "plan.docx", "# Pinned", "paint.exe"]);
    choose(&mut w, PLAN, "Move to Pinned");
    assert_eq!(w.names()[4..8], ["Documents", "# Pinned", "paint.exe", "plan.docx"]);
}

#[gpui_kit::test]
fn a_pinned_file_is_dragged_among_the_files_and_to_quick_access(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    testing::set_rtl(false);
    let mut w = world(cx);
    w.pin(r"D:\Work");
    w.pin_files(&[PAINT, PLAN]);
    let (work, paint, plan) = (World::key(r"D:\Work"), World::key(PAINT), World::key(PLAN));
    let sides = |w: &mut World, key: &str| {
        let ix = w.row_of(key);
        w.sidebar.read_with(&w.cx, |s, _| s.beside(ix))
    };
    // Neither makes room for the other kind.
    assert_eq!(sides(&mut w, &work), (None, None));
    assert_eq!(
        sides(&mut w, &paint),
        (None, Some(Movable::File(Location::from_path(PLAN))))
    );
    let drag = |w: &mut World, from: &str, to: (&'static str, &str)| {
        let (from, to) = (w.drawn("place", from).center(), w.drawn(to.0, to.1).center());
        w.cx.update(|window, cx| window.drag(from, to, cx));
        w.cx.run_until_parked();
        w.frame();
    };
    drag(&mut w, &plan, ("place", &paint));
    assert_eq!(w.pinned_files(), [PLAN, PAINT]);
    drag(&mut w, &paint, ("place", &work));
    assert_eq!(w.names()[5..9], ["# Pinned", "Work", "plan.docx", "paint.exe"]);

    // The folder that comes after it is before it, as in every section.
    drag(&mut w, &plan, ("heading", "h:Quick access"));
    assert_eq!(w.names()[4..8], ["Documents", "plan.docx", "# Pinned", "Work"]);
    drag(&mut w, &work, ("heading", "h:Quick access"));
    assert_eq!(w.names()[4..8], ["Documents", "Work", "plan.docx", "# Pinned"]);
    assert_eq!(
        (w.pinned(), w.pinned_files()),
        (vec![r"D:\Work".to_string()], vec![PAINT.to_string(), PLAN.to_string()])
    );
}

#[gpui_kit::test]
fn files_dropped_on_a_pinned_program_open_in_it_and_nothing_else_takes_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    w.pin_files(&[PAINT, PLAN]);
    let answers = DropAnswers::default();
    let photo = [PathBuf::from(r"C:\a\photo.png")];
    let (paint, plan) = (w.row_of(&World::key(PAINT)), w.row_of(&World::key(PLAN)));
    w.drag_over(&answers, &photo, ("place", plan));
    assert_eq!((answers.get(), w.lit()), (Answer::Refuse, None));
    w.drag_over(&answers, &photo, ("place", paint));
    assert!(matches!(answers.get(), Answer::Accept(says) if says.copy == "Open in paint" && says.moves == says.copy));
    assert_eq!(w.lit(), Some(World::key(PAINT)));
    w.drop_at(&answers, &photo, ("place", paint), DropEffect::Copy);
    assert_eq!(
        *w.fakes.opened_in.lock().unwrap(),
        [(PathBuf::from(PAINT), photo.to_vec())]
    );
}

/// Issue #148.
#[gpui_kit::test]
fn files_dropped_on_a_pinned_zip_are_added_to_it_and_a_pinned_rar_refuses_them(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut w = world(cx);
    let (zip, rar) = (r"D:\Docs\photos.zip", r"D:\Docs\old.rar");
    w.pin_files(&[zip, rar]);
    let answers = DropAnswers::default();
    let photo = [PathBuf::from(r"C:\a\photo.png")];
    let row = w.row_of(&World::key(rar));
    w.drag_over(&answers, &photo, ("place", row));
    assert_eq!((answers.get(), w.lit()), (Answer::Refuse, None));
    w.drop_at(&answers, &photo, ("place", row), DropEffect::Copy);
    let row = w.row_of(&World::key(zip));
    w.drag_over(&answers, &photo, ("place", row));
    assert!(matches!(answers.get(), Answer::Accept(says) if says.name == "photos.zip" && says.copy == "Add to %1"));
    assert_eq!(w.lit(), Some(World::key(zip)));
    w.drop_at(&answers, &photo, ("place", row), DropEffect::Copy);
    let added = w.disk.additions();
    let added: Vec<_> = added
        .iter()
        .map(|(add, _)| (&add.archive, add.folder.as_str()))
        .collect();
    assert_eq!(added, [(&PathBuf::from(zip), "")]);
}
