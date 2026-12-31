//! Tests of Windows' own menu beside a menu of Glint's: when it is asked for, what of the pointer and the keyboard goes to
//! it, and what comes of what it says. Windows' menu itself is played by the test.

use super::tests::*;
use super::view::side::SAID_AFTER;
use super::view::{GRACE, OPEN_AFTER};
use super::windows::GIVE_UP;
use super::*;
use crate::explorer::fake::FakeDisk;
use crate::testing;
use glint_core::host::ipc::Channel;
use glint_core::newmenu::NewKind;
use glint_core::shellmenu::{Area, Choice, MenuKey, Place, Said, Subject};
use gpui_kit::TestAppContext;
use gpui_kit::test::TestQueryExt as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const BETA: &str = "C:\\x\\beta.md";
const MORE: &str = "Show more options";

/// The menu of alpha.txt.
fn of_alpha() -> Subject {
    Subject::chosen([PathBuf::from(ALPHA)].into())
}

/// What Windows' menu was asked.
#[derive(Clone, Debug, PartialEq)]
enum Asked {
    Read(Subject),
    Show { enter: bool },
    Hide,
    Press(MenuKey),
    Gone,
}

/// Windows' menu as a test plays it.
#[derive(Clone, Default)]
struct Played {
    asked: Arc<Mutex<Vec<Asked>>>,
    /// Whether it was last to have what Shift adds, without Shift.
    extended: Arc<AtomicBool>,
    /// Where it was last to be shown.
    place: Arc<Mutex<Option<Place>>>,
    heard: Arc<Mutex<Option<Channel<Said>>>>,
    /// Whether the pointer is on it.
    pointer: Arc<AtomicBool>,
}

impl Played {
    fn note(&self, asked: Asked) {
        self.asked.lock().unwrap().push(asked);
    }

    /// What it was asked since the last time.
    fn asked(&self) -> Vec<Asked> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }

    fn place(&self) -> Place {
        self.place.lock().unwrap().expect("it was shown")
    }
}

impl WindowsMenu for Played {
    fn show(&self, place: Place, enter: bool) {
        *self.place.lock().unwrap() = Some(place);
        self.note(Asked::Show { enter });
    }

    fn hide(&self) {
        self.note(Asked::Hide);
    }

    fn press(&self, key: MenuKey) {
        self.note(Asked::Press(key));
    }

    fn has_pointer(&self) -> bool {
        self.pointer.load(Ordering::Relaxed)
    }
}

/// [`Played`] as the view holds it, which drops it when it is done with it.
struct Held(Played);

impl WindowsMenu for Held {
    fn show(&self, place: Place, enter: bool) {
        self.0.show(place, enter);
    }

    fn hide(&self) {
        self.0.hide();
    }

    fn press(&self, key: MenuKey) {
        self.0.press(key);
    }

    fn has_pointer(&self) -> bool {
        self.0.has_pointer()
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.note(Asked::Gone);
    }
}

struct Rig {
    ui: Ui,
    windows: Played,
}

/// The item menu of `paths` open at (100, 10), with Windows' menu played.
fn rig(cx: &mut TestAppContext, paths: &[&str]) -> Rig {
    let mut rig = rig_on(cx, &disk());
    rig.open_on(paths);
    rig
}

/// The window on `disk` with Windows' menu played, and no menu open.
fn rig_on(cx: &mut TestAppContext, disk: &FakeDisk) -> Rig {
    let mut ui = open(cx, disk, "C:\\x");
    let windows = Played::default();
    let played = windows.clone();
    let menus = ui.menus.clone();
    ui.visual.update(|_, cx| {
        menus.update(cx, |host, _| {
            host.sources.windows_menu = Arc::new(move |subject, extended, heard, _| {
                played.note(Asked::Read(subject));
                played.extended.store(extended, Ordering::Relaxed);
                *played.heard.lock().unwrap() = Some(heard);
                Some(Box::new(Held(played.clone())))
            });
        });
    });
    Rig { ui, windows }
}

impl Rig {
    fn open_on(&mut self, paths: &[&str]) {
        self.ui.select(paths);
        self.ui.open_menu(Some(paths[0]), Some(at(100., 10.)), false);
    }

    fn says(&mut self, said: Said) {
        let heard = self.windows.heard.lock().unwrap().clone().expect("it was asked for");
        // Whoever listened may have gone, as it may have in the app.
        let _ = heard.send(said);
        self.ui.frame();
    }

    fn row(&mut self, label: &str) -> Bounds<Pixels> {
        self.ui.menu_bounds(label)
    }

    fn point(&mut self, at: Point<Pixels>) {
        self.ui.visual.simulate_mouse_move(at, None, Modifiers::default());
        self.ui.frame();
    }

    /// The pointer goes on to another window from where it is.
    fn leave(&mut self) {
        let view = self.ui.view();
        self.ui.visual.update(|_, cx| {
            view.update(cx, |view, cx| {
                // The test's window never says that the pointer is over it.
                view.heed_window(true);
                view.heed_window(false);
                cx.notify();
            });
        });
        self.ui.frame();
    }

    fn rest_on(&mut self, label: &str) {
        let middle = self.row(label).center();
        self.point(middle);
    }

    fn wait(&mut self, time: Duration) {
        self.ui.visual.executor().advance_clock(time);
        self.ui.frame();
        self.ui.frame();
    }

    /// Rests on the row until Windows' menu is asked for, and has it be up beside the menu.
    fn up(&mut self) {
        self.rest_on(MORE);
        self.wait(OPEN_AFTER);
        self.says(Said::Read);
        let beside = self.beside();
        self.says(Said::Shown(beside));
        self.windows.asked();
    }

    /// A place for Windows' menu beside the menu.
    fn beside(&mut self) -> Area {
        let menu = self.row("Item menu");
        Area {
            x: f64::from(f32::from(menu.right())) - 2.,
            y: 20.,
            width: 220.,
            height: 400.,
        }
    }

    fn expanded(&mut self) -> Option<bool> {
        self.ui.visual.update(|window, _| window.find_by_label(MORE).expanded())
    }

    fn says_loading(&mut self) -> bool {
        self.ui
            .visual
            .update(|window, _| window.find_by_label(MORE).description() == Some(crate::t!("Loading…").as_ref()))
    }

    /// Whether the row or button `label` is painted as one that the pointer is on.
    fn lights_up(&mut self, label: &str) -> bool {
        let row = self.row(label);
        self.ui.visual.update(|window, _| {
            let row = row.scale(window.scale_factor());
            let mut painted = window.painted_quads().into_iter();
            painted.any(|quad| quad.bounds == row && !quad.background.is_transparent())
        })
    }

    fn notices(&mut self) -> usize {
        self.ui.visual.update(|window, cx| window.notifications(cx).len())
    }
}

#[gpui_kit::test]
fn the_pointer_resting_on_the_row_has_windows_menu_read_and_shown_beside_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    rig.rest_on(MORE);
    rig.wait(OPEN_AFTER * 4 / 5);
    assert_eq!(rig.windows.asked(), [], "not before the wait is over");
    rig.wait(OPEN_AFTER / 5);
    assert_eq!(
        rig.windows.asked(),
        [Asked::Read(of_alpha()), Asked::Show { enter: false }]
    );
    assert_eq!(rig.expanded(), Some(true));
    let (menu, row, place) = (rig.row("Item menu"), rig.row(MORE), rig.windows.place());
    let right = place.beside.x + place.beside.width;
    assert!(
        (right - f64::from(f32::from(menu.right()))).abs() < 4.,
        "{place:?} {menu:?}"
    );
    assert!(place.level.0 < f64::from(f32::from(row.top())) && place.level.1 > f64::from(f32::from(row.bottom())));
    assert!(!place.right_to_left);
    // Glint's menu is still there, and nothing was chosen.
    assert!(rig.ui.is_open());
    assert_eq!(rig.ui.logged(), Vec::<&str>::new());
}

#[gpui_kit::test]
fn a_pointer_that_only_crosses_the_row_starts_nothing(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    rig.rest_on(MORE);
    rig.wait(Duration::from_millis(60));
    rig.rest_on("Properties");
    rig.wait(OPEN_AFTER * 3);
    // Out of the menu, where there is no other row to say that it left this one.
    rig.rest_on(MORE);
    rig.wait(Duration::from_millis(60));
    rig.point(at(900., 600.));
    rig.wait(OPEN_AFTER * 3);
    assert_eq!(rig.windows.asked(), []);
}

#[gpui_kit::test]
fn back_from_another_window_the_pointer_is_heard_on_the_row_it_left_by(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    rig.rest_on(MORE);
    rig.leave();
    rig.wait(OPEN_AFTER * 3);
    assert_eq!(rig.windows.asked(), [], "it only crossed the row");
    rig.rest_on(MORE);
    rig.wait(OPEN_AFTER);
    assert!(matches!(
        rig.windows.asked().as_slice(),
        [Asked::Read(_), Asked::Show { enter: false }]
    ));
    rig.says(Said::Read);
    let beside = rig.beside();
    rig.says(Said::Shown(beside));
    // Into Windows' menu by way of another row, and back by that one.
    let row = rig.row("Properties");
    rig.point(point(row.right() - px(20.), row.center().y));
    rig.windows.pointer.store(true, Ordering::Relaxed);
    rig.leave();
    rig.wait(GRACE * 2);
    assert_eq!(rig.windows.asked(), [], "it is in Windows' menu");
    rig.windows.pointer.store(false, Ordering::Relaxed);
    rig.rest_on("Properties");
    rig.wait(GRACE);
    assert_eq!(rig.windows.asked(), [Asked::Hide]);
    assert_eq!(rig.ui.selected().as_deref(), Some("Properties"));
}

#[gpui_kit::test]
fn another_row_closes_it_and_it_comes_back_without_being_read_again(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    rig.up();
    rig.rest_on("Quick Look");
    assert_eq!(rig.windows.asked(), [Asked::Hide]);
    assert_eq!(rig.expanded(), Some(false));
    assert!(rig.ui.is_open());
    assert_eq!(rig.ui.selected().as_deref(), Some("Quick Look"));
    rig.rest_on(MORE);
    rig.wait(OPEN_AFTER);
    assert_eq!(rig.windows.asked(), [Asked::Show { enter: false }]);
    // With the menu gone, so is Windows'.
    rig.ui.press("escape");
    rig.ui.press("escape");
    assert!(!rig.ui.is_open());
    assert_eq!(rig.windows.asked().last(), Some(&Asked::Gone));
}

#[gpui_kit::test]
fn on_its_way_across_other_rows_the_pointer_keeps_it_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    rig.up();
    // Up and toward the end, over Properties, then into Windows' menu, which only Windows knows.
    let row = rig.row("Properties");
    rig.point(point(row.right() - px(20.), row.center().y));
    assert_eq!(rig.windows.asked(), [], "on its way");
    rig.windows.pointer.store(true, Ordering::Relaxed);
    rig.wait(GRACE * 2);
    assert_eq!(rig.windows.asked(), [], "it got there");
    assert_eq!(rig.expanded(), Some(true));
    assert_eq!(rig.ui.selected().as_deref(), Some(MORE), "the row it crossed is left");
    // One that stays on the way there without getting there.
    rig.windows.pointer.store(false, Ordering::Relaxed);
    rig.rest_on(MORE);
    let row = rig.row("Properties");
    rig.point(point(row.right() - px(20.), row.center().y));
    rig.wait(GRACE * 2);
    assert_eq!(rig.windows.asked(), [Asked::Hide]);
}

#[gpui_kit::test]
fn a_press_in_a_submenu_over_the_menu_isnt_heard_by_the_row_under_it(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    rig.up();
    rig.windows.pointer.store(true, Ordering::Relaxed);
    rig.leave();
    // The press takes the front from the window for a moment, and GPUI looks where the pointer is: on a row, on one that
    // opens a flyout, on a button.
    for under in ["Quick Look", "Compress to", "Cut"] {
        rig.rest_on(under);
        rig.wait(OPEN_AFTER.max(GRACE) * 2);
        assert_eq!(rig.windows.asked(), [], "the button is still down over {under}");
        assert_eq!(rig.expanded(), Some(true));
        assert_eq!(rig.ui.selected().as_deref(), Some(MORE));
        assert!(!rig.lights_up(under), "{under}");
    }
    // From Windows' menu onto the one that GPUI took it to be on all along.
    rig.windows.pointer.store(false, Ordering::Relaxed);
    rig.rest_on("Cut");
    assert_eq!(rig.windows.asked(), [Asked::Hide]);
    assert_eq!(rig.ui.selected().as_deref(), Some("Cut"));
    rig.wait(OPEN_AFTER);
    assert!(rig.lights_up("Cut"));
    rig.rest_on("Quick Look");
    rig.wait(OPEN_AFTER);
    assert!(rig.lights_up("Quick Look") && !rig.lights_up("Cut"));
}

#[gpui_kit::test]
fn the_arrow_and_enter_open_it_for_the_keyboard_whose_keys_are_handed_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    rig.ui.press("end");
    assert_eq!(rig.ui.selected().as_deref(), Some(MORE));
    rig.ui.press("right");
    assert_eq!(
        rig.windows.asked(),
        [Asked::Read(of_alpha()), Asked::Show { enter: true }]
    );
    rig.says(Said::Read);
    let beside = rig.beside();
    rig.says(Said::Shown(beside));
    for key in ["down", "enter", "left", "r", "escape"] {
        rig.ui.press(key);
    }
    assert_eq!(
        rig.windows.asked(),
        [
            Asked::Press(MenuKey::Down),
            Asked::Press(MenuKey::Enter),
            Asked::Press(MenuKey::Left),
            Asked::Press(MenuKey::Letter('r')),
            Asked::Press(MenuKey::Escape),
        ]
    );
    assert!(rig.ui.is_open(), "a key of Windows' menu does nothing in this one");
    // It closes by such a key, and the keyboard goes on from the row.
    rig.says(Said::Closed);
    assert_eq!(rig.expanded(), Some(false));
    assert_eq!(rig.ui.selected().as_deref(), Some(MORE));
    rig.windows.asked();
    rig.ui.press("enter");
    assert_eq!(rig.windows.asked(), [Asked::Show { enter: true }]);
    rig.says(Said::Closed);
    rig.ui.press("up");
    assert_eq!(rig.ui.selected().as_deref(), Some("Properties"));
}

#[gpui_kit::test]
fn with_the_pointer_on_it_the_keys_are_its_own_and_without_they_are_not(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    rig.up();
    rig.windows.pointer.store(true, Ordering::Relaxed);
    rig.ui.press("down");
    assert_eq!(rig.windows.asked(), [Asked::Press(MenuKey::Down)]);
    rig.windows.pointer.store(false, Ordering::Relaxed);
    // Escape closes Windows' menu and leaves Glint's, as it does with a flyout.
    rig.ui.press("escape");
    assert_eq!(rig.windows.asked(), [Asked::Hide]);
    assert!(rig.ui.is_open());
    // The arrow goes into the one the pointer opened.
    rig.rest_on("Properties");
    rig.rest_on(MORE);
    rig.wait(OPEN_AFTER);
    rig.windows.asked();
    rig.ui.press("right");
    assert_eq!(rig.windows.asked(), [Asked::Press(MenuKey::Down)], "to its first item");
}

#[gpui_kit::test]
fn while_it_is_read_the_row_says_so_and_the_menu_goes_on(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    rig.ui.press("end");
    rig.ui.press("enter");
    assert!(!rig.says_loading(), "nobody notices the first moment");
    let width = rig.row("Item menu").size;
    rig.wait(SAID_AFTER);
    assert!(rig.says_loading());
    assert_eq!(rig.row("Item menu").size, width, "nothing moves");
    // The arrows are the menu's own meanwhile.
    rig.windows.asked();
    rig.ui.press("up");
    assert_eq!(rig.ui.selected().as_deref(), Some("Properties"));
    assert_eq!(rig.windows.asked(), [Asked::Hide]);
    assert!(!rig.says_loading());
    rig.says(Said::Read);
    rig.rest_on(MORE);
    rig.wait(OPEN_AFTER + SAID_AFTER);
    assert!(!rig.says_loading(), "it is there at once now");
}

#[gpui_kit::test]
fn a_click_opens_it_at_once_and_another_leaves_it_open(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    let row = rig.row(MORE).center();
    rig.ui.visual.simulate_click(row, Modifiers::default());
    rig.ui.frame();
    assert_eq!(
        rig.windows.asked(),
        [Asked::Read(of_alpha()), Asked::Show { enter: false }]
    );
    rig.ui.visual.simulate_click(row, Modifiers::default());
    rig.ui.frame();
    rig.wait(OPEN_AFTER * 2);
    assert_eq!(rig.windows.asked(), []);
    assert!(rig.ui.is_open());
}

#[gpui_kit::test]
fn what_is_chosen_there_closes_both_and_rename_and_delete_are_glints_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    for (choice, command) in [
        (Choice::Run, None),
        (Choice::Rename, Some("Rename")),
        (Choice::Delete, Some("Delete")),
    ] {
        rig.up();
        rig.says(Said::Chose(choice.clone()));
        assert!(!rig.ui.is_open(), "{choice:?}");
        assert!(rig.ui.list_has_keyboard(), "{choice:?}");
        assert_eq!(rig.ui.log.borrow_mut().pop(), command, "{choice:?}");
        rig.open_on(&[ALPHA]);
    }
    rig.ui.press("escape");
    rig.open_on(&[ALPHA, BETA]);
    rig.up();
    rig.says(Said::Chose(Choice::Rename));
    assert_eq!(rig.ui.logged(), ["BatchRename"], "several are renamed together");
}

#[gpui_kit::test]
fn the_empty_space_of_the_folder_shown_has_it_and_what_is_new_there_is_glints_own(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let word = NewKind {
        ext: ".docx".into(),
        name: "Word Document".into(),
        icon: None,
        by_app: false,
    };
    let disk = disk();
    disk.set_new_kinds(vec![word.clone()]);
    let mut rig = rig_on(cx, &disk);
    let space = Subject::space(PathBuf::from("C:\\x"));
    for (choice, command, event) in [
        (Choice::NewFolder, Some("NewFolder"), None),
        (Choice::NewTextDocument, None, Some(MenuEvent::NewTextDocument)),
        (Choice::Run, None, None),
        (Choice::NewFile(word), None, None),
    ] {
        rig.windows.asked();
        rig.ui.open_background(at(100., 10.));
        rig.rest_on(MORE);
        rig.wait(OPEN_AFTER);
        assert_eq!(rig.windows.asked().first(), Some(&Asked::Read(space.clone())));
        rig.says(Said::Chose(choice.clone()));
        assert!(!rig.ui.is_open(), "{choice:?}");
        assert_eq!(rig.ui.log.borrow_mut().pop(), command, "{choice:?}");
        assert_eq!(rig.ui.events.borrow_mut().pop(), event, "{choice:?}");
    }
    let made = rig.ui.explorer.read_with(&rig.ui.visual, |e, _| {
        let tab = e.pane_tab(0).expect("the pane has a tab");
        tab.rows
            .chosen(&tab.selection)
            .iter()
            .map(|e| e.name.clone())
            .collect::<Vec<_>>()
    });
    assert_eq!(
        made,
        ["New Word Document.docx"],
        "it is selected as Glint's own New does"
    );
    // Any other folder is an item of the one it is in.
    rig.windows.asked();
    rig.ui.open_folder("C:\\x\\docs", at(100., 10.));
    rig.rest_on(MORE);
    rig.wait(OPEN_AFTER);
    let docs = Subject::place(PathBuf::from("C:\\x\\docs"));
    assert_eq!(rig.windows.asked().first(), Some(&Asked::Read(docs)));
}

#[gpui_kit::test]
fn a_menu_that_cant_be_read_is_said_to_whom_waits_for_it_and_read_afresh(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    let failed = || Said::Failed(glint_core::shell::Error::ItemsNotFound);
    rig.rest_on(MORE);
    rig.wait(OPEN_AFTER);
    rig.says(failed());
    assert_eq!(rig.notices(), 1);
    assert_eq!(rig.expanded(), Some(false));
    assert!(rig.ui.is_open(), "Glint's menu stays");
    rig.windows.asked();
    rig.rest_on("Properties");
    rig.rest_on(MORE);
    rig.wait(OPEN_AFTER);
    assert_eq!(
        rig.windows.asked(),
        [Asked::Read(of_alpha()), Asked::Show { enter: false }]
    );
    // Nobody is told about one that nobody waits for any more.
    rig.rest_on("Properties");
    rig.says(failed());
    assert_eq!(rig.notices(), 1);
}

#[gpui_kit::test]
fn one_that_hangs_is_given_up(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    rig.rest_on(MORE);
    rig.wait(OPEN_AFTER);
    rig.wait(GIVE_UP * 4 / 5);
    assert_eq!((rig.notices(), rig.expanded()), (0, Some(true)));
    rig.wait(GIVE_UP / 5);
    assert_eq!((rig.notices(), rig.expanded()), (1, Some(false)));
    assert_eq!(rig.windows.asked().last(), Some(&Asked::Gone));
    assert!(rig.ui.is_open());
}

#[gpui_kit::test]
fn a_command_that_fails_is_said_after_the_menus_are_gone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    rig.up();
    rig.says(Said::Chose(Choice::Run));
    assert!(!rig.ui.is_open());
    rig.says(Said::Failed(glint_core::shell::Error::ItemsNotFound));
    assert_eq!(rig.notices(), 1);
}

#[gpui_kit::test]
fn it_has_what_shift_adds_once_that_is_always_wanted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    for extended in [false, true] {
        rig.ui
            .visual
            .update(|_, cx| crate::state::update(cx, |s| s.right_click.extended = extended));
        rig.open_on(&[ALPHA]);
        rig.up();
        assert_eq!(rig.windows.extended.load(Ordering::Relaxed), extended);
        rig.ui.press("escape");
    }
}

#[gpui_kit::test]
fn typing_closes_it_and_the_row_found_shows_it_alone(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    rig.up();
    let alone = alone_fake::Played::new();
    let (menus, played) = (rig.ui.menus.clone(), Arc::new(alone.clone()));
    rig.ui
        .visual
        .update(|_, cx| menus.update(cx, |host, _| host.sources.alone = played));
    for letter in ["m", "o", "r", "e", " ", "o"] {
        rig.ui.press(letter);
    }
    assert_eq!(rig.windows.asked(), [Asked::Hide]);
    assert_eq!(rig.ui.selected().as_deref(), Some(MORE));
    rig.ui.press("enter");
    assert!(!rig.ui.is_open());
    let opening = glint_core::shellmenu::Opening {
        x: 100.,
        y: 10.,
        extended: false,
        last: None,
    };
    let asked = [alone_fake::Asked::Find(of_alpha()), alone_fake::Asked::Show(opening)];
    assert_eq!(alone.asked(), asked);
}

#[gpui_kit::test]
fn in_arabic_it_opens_to_the_left_by_the_arrow_to_the_left(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, &[ALPHA]);
    testing::set_rtl(true);
    rig.ui.frame();
    rig.ui.press("end");
    rig.ui.press("left");
    assert!(matches!(
        rig.windows.asked().as_slice(),
        [Asked::Read(_), Asked::Show { enter: true }]
    ));
    assert!(rig.windows.place().right_to_left);
    testing::set_rtl(false);
}

#[gpui_kit::test]
fn beside_a_menu_in_a_window_of_its_own_it_takes_the_front_for_a_moment(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig_on(cx, &disk());
    rig.ui.visual.update(|_, cx| {
        crate::state::update(cx, |s| s.right_click.past_window = true);
        sheet::prepare(cx);
    });
    rig.open_on(&[ALPHA]);
    rig.ui.frame();
    let view = rig.ui.view();
    let row = view.read_with(&rig.ui.visual, |view, _| {
        let hangs = |node: &Node| matches!(node, Node::Item(entry) if entry.label == MORE);
        view.nodes().iter().position(hangs).expect(MORE)
    });
    view.update(&mut rig.ui.visual, |view, cx| view.open_windows(0, row, false, cx));
    rig.says(Said::Read);
    assert!(view.read_with(&rig.ui.visual, |view, _| view.has_windows_menu()));

    // A press in Windows' menu, and the front is back.
    rig.ui.visual.deactivate_window();
    rig.ui.visual.update(|window, _| window.activate_window());
    rig.wait(Duration::from_millis(150));
    assert!(rig.ui.is_open());
    // Another program comes to the front, for which Windows' menu closes.
    rig.ui.visual.deactivate_window();
    rig.wait(Duration::from_millis(150));
    assert!(rig.ui.is_open(), "it may still be a press");
    rig.says(Said::Closed);
    rig.wait(Duration::from_millis(150));
    assert!(!rig.ui.is_open());
}
