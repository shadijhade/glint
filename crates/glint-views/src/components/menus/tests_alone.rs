//! Tests of Windows' own menu alone, in place of a menu of Glint's: which right-click brings it, what it waits for, what calls
//! it off, and what comes of what is chosen in it. Windows' menu itself is played by the test.

use super::alone::LOOK_EVERY;
use super::alone::fake::{Asked, Played};
use super::tests::*;
use super::*;
use crate::explorer::NavOptions;
use crate::explorer::fake::FakeDisk;
use crate::testing;
use glint_core::shell::Error;
use glint_core::shellmenu::{Choice, Chose, Opening, Subject};
use gpui_kit::TestAppContext;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

const BETA: &str = "C:\\x\\beta.md";
const ZIP: &str = "C:\\x\\pack.zip";

/// Where the tests click.
const X: f32 = 210.;
const Y: f32 = 40.;

struct Rig {
    ui: Ui,
    windows: Played,
}

/// Something that a test does in more than one way, each with its name.
type Way = (&'static str, fn(&mut Rig));

/// The window with alpha.txt selected and Windows' menus played. With `first`, those are what a right-click opens.
fn rig(cx: &mut TestAppContext, first: bool) -> Rig {
    rig_on(cx, &disk(), first)
}

fn rig_on(cx: &mut TestAppContext, disk: &FakeDisk, first: bool) -> Rig {
    let mut ui = open(cx, disk, "C:\\x");
    let windows = Played::new();
    let (menus, played) = (ui.menus.clone(), Arc::new(windows.clone()));
    ui.visual
        .update(|_, cx| menus.update(cx, |host, _| host.sources.alone = played));
    ui.select(&[ALPHA]);
    let mut rig = Rig { ui, windows };
    rig.set_first(first);
    rig
}

impl Rig {
    fn set_first(&mut self, first: bool) {
        self.ui
            .visual
            .update(|_, cx| crate::state::update(cx, |s| s.right_click.windows_first = first));
    }

    /// The right-click that asks for alpha.txt's menu, with Shift held or not.
    fn ask(&mut self, shift: bool) {
        self.ui.open_menu(Some(ALPHA), Some(at(X, Y)), shift);
    }

    /// The menu of a tile of This PC, or the like.
    fn ask_for_place(&mut self, path: &str, shift: bool) {
        let menus = self.ui.menus.clone();
        self.ui.visual.update(|window, cx| {
            menus.update(cx, |m, cx| {
                m.open_place_menu(&Location::parse(path), at(X, Y), shift, window, cx);
            });
        });
        self.ui.frame();
    }

    fn is_showing(&mut self) -> bool {
        self.ui.visual.update(|_, cx| showing(cx))
    }

    /// What Windows' menu that is on screen now was for. Nothing is chosen in it.
    fn was_for(&mut self) -> Subject {
        assert!(!self.ui.is_open(), "no menu of Glint's");
        assert!(self.is_showing());
        let asked = self.windows.asked();
        let [Asked::Find(subject), Asked::Show(_)] = asked.as_slice() else {
            panic!("{asked:?}");
        };
        self.closes(None);
        assert!(!self.is_showing());
        subject.clone()
    }

    /// How the menu opened that is on screen now.
    fn opened(&self) -> Opening {
        match self.windows.asked().pop() {
            Some(Asked::Show(opening)) => opening,
            other => panic!("{other:?}"),
        }
    }

    fn closes(&mut self, choice: Option<Choice>) {
        self.windows
            .chose(Ok(choice.map(|choice| Chose::played(choice, Ok(())))));
        self.ui.frame();
    }

    /// Glint's menu is on screen, and Windows' wasn't asked for. It closes.
    fn has_glints(&mut self) -> bool {
        let is_open = self.ui.is_open();
        if is_open {
            self.ui.press("escape");
        }
        is_open && self.windows.asked().is_empty()
    }

    /// The window comes to the front, if another one was there.
    fn come_to_front(&mut self) {
        self.ui.visual.update(|window, _| window.activate_window());
        self.ui.frame();
    }

    fn wait(&mut self, time: Duration) {
        self.ui.visual.executor().advance_clock(time);
        self.ui.frame();
    }

    fn notices(&mut self) -> usize {
        testing::notices(&mut self.ui.visual)
    }
}

fn subject_of(paths: &[&str]) -> Subject {
    Subject::chosen(paths.iter().map(PathBuf::from).collect())
}

fn space() -> Subject {
    Subject::space(PathBuf::from("C:\\x"))
}

#[gpui_kit::test]
fn shift_brings_windows_menu_or_glints_where_windows_was_chosen_to_come_first(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false);
    for first in [false, true] {
        rig.set_first(first);
        rig.ui.select(&[ALPHA]);
        rig.ask(!first);
        assert_eq!(rig.was_for(), subject_of(&[ALPHA]));
        rig.ask(first);
        assert!(rig.has_glints());
        rig.ui.select(&[ALPHA, BETA]);
        rig.ask(!first);
        assert_eq!(rig.was_for(), subject_of(&[ALPHA, BETA]));
        // A zip on disk is an ordinary file for Windows.
        rig.ui.select(&[ZIP]);
        rig.ui.open_menu(Some(ZIP), Some(at(X, Y)), !first);
        assert_eq!(rig.was_for(), subject_of(&[ZIP]));
        // On empty space it is the folder's own: the grid keeps what is chosen, and in the list nothing is.
        rig.ui.ask_on_background(at(X, Y), !first);
        assert_eq!(rig.was_for(), space());
        rig.ui.ask_on_background(at(X, Y), first);
        assert!(rig.has_glints());
        rig.ui.select(&[]);
        rig.ui.open_menu(None, Some(at(X, Y)), !first);
        assert_eq!(rig.was_for(), space());
        rig.ui.open_menu(None, Some(at(X, Y)), first);
        assert!(rig.has_glints());
        // A folder or a drive that isn't the one shown.
        for place in [DOCS, "C:\\"] {
            rig.ask_for_place(place, !first);
            assert_eq!(rig.was_for(), Subject::place(PathBuf::from(place)));
            rig.ask_for_place(place, first);
            assert!(rig.has_glints());
        }
        // The sidebar's and a path's stay Glint's.
        rig.ui.open_folder(DOCS, at(X, Y));
        assert!(rig.has_glints());
    }
}

#[gpui_kit::test]
fn what_shift_adds_is_there_without_it_once_that_is_always_wanted(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, true);
    for extended in [false, true] {
        rig.ui
            .visual
            .update(|_, cx| crate::state::update(cx, |s| s.right_click.extended = extended));
        rig.ask(false);
        assert_eq!(rig.opened().extended, extended);
        rig.closes(None);
    }
}

#[gpui_kit::test]
fn where_windows_has_no_menu_glints_opens(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let disk = disk();
    disk.archive_folder(ZIP, ZIP, vec![]);
    let mut rig = rig_on(cx, &disk, true);
    rig.ask_for_place(glint_model::paths::THIS_PC, false);
    assert!(rig.has_glints());
    rig.ui.explorer.clone().update(&mut rig.ui.visual, |e, cx| {
        e.navigate(Location::parse(ZIP), NavOptions::default(), cx);
    });
    rig.ui.frame();
    rig.ui.ask_on_background(at(X, Y), false);
    assert!(rig.has_glints());
}

#[gpui_kit::test]
fn it_opens_once_the_button_is_let_go_and_where_that_is(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, true);
    rig.windows.hold_button(true);
    let before = rig.ui.visual.update(|window, _| window.tooltip_epoch());
    rig.ask(false);
    let after = rig.ui.visual.update(|window, _| window.tooltip_epoch());
    assert!(after > before, "a tooltip that is up goes");
    rig.wait(Duration::from_secs(1));
    // The pointer slips while the button is down. On Windows' menu, its release would choose what it is on.
    rig.ui
        .visual
        .simulate_mouse_move(at(X + 24., Y + 16.), None, Modifiers::default());
    rig.wait(LOOK_EVERY);
    assert_eq!(rig.windows.asked(), [Asked::Find(subject_of(&[ALPHA]))]);
    assert!(rig.is_showing(), "as good as open");
    rig.windows.hold_button(false);
    rig.wait(LOOK_EVERY);
    let opening = rig.opened();
    assert_eq!((opening.x, opening.y), (f64::from(X) + 24., f64::from(Y) + 16.));
    rig.closes(None);
    // The grid asks when the button is let go, and the keyboard with none.
    rig.ask(false);
    let opening = rig.opened();
    assert_eq!((opening.x, opening.y), (f64::from(X), f64::from(Y)));
}

#[gpui_kit::test]
fn whatever_is_pressed_next_calls_off_one_that_isnt_there_yet(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, true);
    rig.windows.take_long();
    let passed_on = Rc::new(Cell::new(0));
    let count = passed_on.clone();
    let _heard = rig.ui.visual.update(|_, cx| {
        cx.observe_keystrokes(move |_, _, _| {
            count.set(count.get() + 1);
        })
    });
    let ways: [Way; 5] = [
        ("Escape", |rig| rig.ui.press("escape")),
        ("another key", |rig| rig.ui.press("f2")),
        ("a press", |rig| {
            rig.ui
                .visual
                .simulate_mouse_down(at(300., 300.), MouseButton::Left, Modifiers::default());
            rig.ui.frame();
        }),
        ("a menu of Glint's", |rig| rig.ask(true)),
        ("another window", |rig| {
            rig.ui.visual.deactivate_window();
            rig.ui.frame();
        }),
    ];
    for (way, press) in ways {
        rig.ask(false);
        assert_eq!(rig.windows.asked().len(), 1, "{way}: it is looked for");
        assert!(rig.is_showing());
        press(&mut rig);
        assert_eq!(rig.is_showing(), rig.ui.is_open(), "{way}");
        // Nobody waits for it any more, nor for why it can't be shown.
        rig.windows.found(Ok(()));
        rig.come_to_front();
        assert_eq!(rig.windows.asked(), [], "{way}: it isn't shown");
        rig.ask(false);
        rig.windows.asked();
        press(&mut rig);
        rig.windows.found(Err(Error::ItemsNotFound));
        rig.ui.frame();
        assert_eq!((rig.windows.asked(), rig.notices()), (vec![], 0), "{way}");
        // Escape has done what it is for. Another key is the window's too.
        assert_eq!(passed_on.take(), if way == "another key" { 2 } else { 0 }, "{way}");
        rig.come_to_front();
        if rig.ui.is_open() {
            rig.ui.press("escape");
        }
        passed_on.take();
    }
}

#[gpui_kit::test]
fn one_on_screen_closes_by_itself_and_only_then_nothing_shows(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, true);
    rig.ask(false);
    rig.opened();
    let menus = rig.ui.menus.clone();
    rig.ui.visual.update(|_, cx| menus.update(cx, MenuHost::close));
    assert!(rig.is_showing(), "what is under it says nothing");
    // The click that closes it asks for the next one, before the first says that it has closed.
    rig.ui.ask_on_background(at(300., 300.), false);
    rig.closes(None);
    assert!(rig.is_showing());
    assert_eq!(rig.was_for(), space());
}

#[gpui_kit::test]
fn one_in_place_of_glints_ends_with_a_row_for_that(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, false);
    rig.ask(true);
    assert_eq!(rig.opened().last, None, "Shift asked for Windows'");
    rig.closes(None);

    rig.set_first(true);
    let asks: [Way; 3] = [
        ("Open", |rig| rig.ask(false)),
        ("Paste", |rig| rig.ui.ask_on_background(at(X, Y), false)),
        ("Open in new tab", |rig| rig.ask_for_place(DOCS, false)),
    ];
    for (row, ask) in asks {
        ask(&mut rig);
        assert_eq!(rig.opened().last.as_deref(), Some("Show Glint's menu"));
        rig.closes(Some(Choice::GlintsMenu));
        rig.wait(LOOK_FIRST);
        assert!(find(&rig.ui.nodes(), row).is_some(), "{row}");
        assert_eq!(
            rig.ui
                .menus
                .read_with(&rig.ui.visual, |host, _| host.open.as_ref().map(|open| open.at)),
            Some(at(X, Y))
        );
        rig.ui.press("escape");
        assert!(rig.ui.list_has_keyboard());
    }
}

#[gpui_kit::test]
fn what_glint_does_itself_is_done_by_its_commands(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, true);
    let on_items: [(&[&str], Choice, &str); 4] = [
        (&[ALPHA], Choice::Rename, "Rename"),
        (&[ALPHA], Choice::Delete, "Delete"),
        (&[ALPHA, BETA], Choice::Rename, "BatchRename"),
        (&[ALPHA, BETA], Choice::Delete, "Delete"),
    ];
    let mut commands = Vec::new();
    for (paths, choice, command) in on_items {
        rig.ui.select(paths);
        rig.ask(false);
        rig.closes(Some(choice));
        commands.push(command);
        assert_eq!(rig.ui.logged(), commands);
    }
    rig.ui.ask_on_background(at(X, Y), false);
    rig.closes(Some(Choice::NewFolder));
    commands.push("NewFolder");
    assert_eq!(rig.ui.logged(), commands);
    rig.ui.ask_on_background(at(X, Y), false);
    rig.closes(Some(Choice::NewTextDocument));
    assert_eq!(rig.ui.events(), [MenuEvent::NewTextDocument]);
    rig.ask(false);
    rig.closes(Some(Choice::Run));
    assert_eq!((rig.ui.logged(), rig.notices()), (commands, 0), "the shell did it");
}

#[gpui_kit::test]
fn what_goes_wrong_is_said_and_that_windows_looks_for_long(cx: &mut TestAppContext) {
    let _guard = testing::lock();
    let mut rig = rig(cx, true);
    rig.windows.take_long();
    rig.ask(false);
    rig.windows.found(Err(Error::ItemsNotFound));
    rig.ui.frame();
    assert_eq!((rig.notices(), rig.is_showing()), (1, false));
    rig.ask(false);
    rig.windows.found(Ok(()));
    rig.ui.frame();
    rig.windows.chose(Err(Error::ItemsNotFound));
    rig.ui.frame();
    assert_eq!((rig.notices(), rig.is_showing()), (2, false));
    rig.ask(false);
    rig.windows.found(Ok(()));
    rig.ui.frame();
    let failed = Chose::played(Choice::Run, Err(Error::ItemsNotFound));
    rig.windows.chose(Ok(Some(failed)));
    rig.ui.frame();
    assert_eq!((rig.notices(), rig.is_showing()), (3, false));

    // Three notices leave.
    rig.wait(Duration::from_secs(20));
    testing::settle_notifications(&mut rig.ui.visual);
    let before = rig.notices();
    let connects = |rig: &mut Rig| {
        rig.ask_for_place(r"\\nas\photos", false);
        rig.wait(Duration::from_secs(3));
        assert_eq!(rig.notices(), before + 1, "it connects");
    };
    connects(&mut rig);
    rig.ui.press("escape");
    testing::settle_notifications(&mut rig.ui.visual);
    assert_eq!(rig.notices(), before, "nobody waits for it");
    // The one that was called off.
    rig.windows.found(Ok(()));
    connects(&mut rig);
    rig.windows.found(Ok(()));
    rig.ui.frame();
    testing::settle_notifications(&mut rig.ui.visual);
    assert_eq!(rig.notices(), before);
}
