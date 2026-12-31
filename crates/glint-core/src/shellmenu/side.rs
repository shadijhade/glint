//! Windows' menu beside a menu of Glint's, on a thread of its own.
//!
//! Reading the menu loads what every app adds to it, which can take a second, and the call that shows it returns only once
//! it has closed. On the UI thread either would stop Glint's menu. So a thread of its own reads the menu, shows it and
//! runs what is chosen, and the window goes on: it stays in front, with the keyboard and the pointer's moves over it,
//! says through a [`SideMenu`] what Windows' menu is to do, and hears how that goes ([`Said`]).
//!
//! The thread ([`ShellThread`]) lasts as long as the app, so what a chosen command started on it goes on working, as it
//! would on File Explorer's. One that an app's extension holds up is left behind, and the next menu gets a new one.

use super::{Choice, Subject, WholeMenu, read};
use crate::host::Window;
use crate::host::ipc::Channel;
use crate::shell::thread::{self, ShellThread, WAKE};
use crate::shell::{self, Error};
use glint_model::num::saturating_i32;
use glint_win::input;
use glint_win::menu::{self, Beside, MenuKey};
use glint_win::message::Window as MessageWindow;
use glint_win::shell::Chosen;
use glint_win::window::{self, FrontHook, Hwnd, Point, Rect};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A rectangle of a window's client area, in its logical pixels. It may reach past the window.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Area {
    /// The left edge.
    pub x: f64,
    /// The top edge.
    pub y: f64,
    /// How wide it is.
    pub width: f64,
    /// How tall it is.
    pub height: f64,
}

/// Where Windows' menu opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// What it opens beside and keeps clear of: Glint's menu.
    pub beside: Area,
    /// The top and the bottom of what it is level with: the row it hangs from.
    pub level: (f64, f64),
    /// Whether it is laid out for a right-to-left language, and opens to the left.
    pub right_to_left: bool,
}

/// What Windows' menu beside Glint's says as it goes.
#[derive(Debug)]
pub enum Said {
    /// It has been read, and is shown as soon as it is asked for.
    Read,
    /// It is on the screen, here.
    Shown(Area),
    /// It closed with nothing chosen: by Escape or the arrow back in it, or because another program came to the front.
    /// Not said when Glint had it close.
    Closed,
    /// This was chosen, and it has closed for good. The shell runs it now, unless it is Glint's own to do.
    Chose(Choice),
    /// It couldn't be read, or what was chosen couldn't be run.
    Failed(Error),
}

/// Windows' menu, for as long as a menu of Glint's is open beside it. Dropped, it closes, and nothing more is heard of it but
/// how the command that was chosen went.
#[derive(Debug)]
pub struct SideMenu {
    thread: Arc<ShellThread>,
    asked: Arc<Mutex<Asked>>,
}

impl SideMenu {
    /// Begins to read the menu of `subject` for `window`, with the items File Explorer adds while Shift is held when it is
    /// held now or they are always wanted (`extended`). Never waits: `heard` gets what there is to say, on the menu's
    /// thread.
    #[must_use]
    pub fn read(window: Window, subject: Subject, extended: bool, heard: Channel<Said>) -> Self {
        let extended = extended || input::shift_held();
        let owner = shell::owner(&window);
        let read = move || read(&subject.reached()?, Hwnd::from_raw(owner), extended);
        Self::begin(window, Box::new(read), heard)
    }

    /// Has a thread read the menu by `read`.
    fn begin(window: Window, read: Read, heard: Channel<Said>) -> Self {
        let asked = Arc::<Mutex<Asked>>::default();
        let job = Job {
            window,
            heard,
            asked: asked.clone(),
        };
        let thread = ShellThread::give(Box::new(move |own| {
            match own.map_err(Error::from).and_then(|own| Ok((own, read()?))) {
                Ok((own, menu)) => job.serve(&menu, own),
                Err(error) => job.say(Said::Failed(error)),
            }
        }));
        Self { thread, asked }
    }

    /// Shows the menu at `place` as soon as it has been read. With `enter` its first item is selected, for the keyboard.
    pub fn show(&self, place: Place, enter: bool) {
        self.ask(|asked| {
            asked.turn += 1;
            asked.up = Some(Up { place, enter });
            asked.keys.clear();
        });
    }

    /// Closes the menu, or has it stay closed once it has been read. It can be shown again.
    pub fn hide(&self) {
        self.ask(|asked| asked.up = None);
    }

    /// Gives the menu `key`, as if it had been pressed there.
    pub fn press(&self, key: MenuKey) {
        self.ask(|asked| asked.keys.push_back(key));
    }

    /// Changes what is asked of the menu, and tells its thread.
    fn ask(&self, change: impl FnOnce(&mut Asked)) {
        change(&mut lock(&self.asked));
        self.thread.wake();
    }
}

impl Drop for SideMenu {
    fn drop(&mut self) {
        self.ask(|asked| asked.over = true);
    }
}

/// What is asked of a menu, as it is now. Its thread looks at it whenever it is woken.
#[derive(Debug, Default)]
struct Asked {
    /// How the menu is to be up. None while it isn't to be.
    up: Option<Up>,
    /// Which showing `up` is, so that being shown again is told from still being shown.
    turn: u64,
    /// The keys it hasn't got yet.
    keys: VecDeque<MenuKey>,
    /// Glint's menu has closed: nothing more is asked.
    over: bool,
}

/// How a menu is to be up.
#[derive(Clone, Copy, Debug)]
struct Up {
    place: Place,
    enter: bool,
}

/// Reads a menu, on the thread that shows it.
type Read = Box<dyn FnOnce() -> Result<WholeMenu, Error> + Send>;

/// One menu for a thread to show and run, once it has been read.
struct Job {
    window: Window,
    heard: Channel<Said>,
    asked: Arc<Mutex<Asked>>,
}

/// What `held` holds, after a panic elsewhere too.
fn lock<T>(held: &Mutex<T>) -> MutexGuard<'_, T> {
    held.lock().unwrap_or_else(PoisonError::into_inner)
}

thread_local! {
    /// The showing that is up on this thread, and what is asked of it.
    static UP: RefCell<Option<(u64, Arc<Mutex<Asked>>)>> = const { RefCell::new(None) };
}

/// Has the menu that is up on this thread do what is asked of it now: closes it when it isn't to be up any more, and gives
/// it its keys. Nothing without a menu: the thread looks by itself then.
fn follow() {
    let Some((turn, asked)) = UP.with_borrow(Clone::clone) else {
        return;
    };
    let keys = {
        let mut asked = lock(&asked);
        let still = asked.up.is_some() && asked.turn == turn && !asked.over;
        still.then(|| std::mem::take(&mut asked.keys))
    };
    match keys {
        Some(keys) => keys.into_iter().for_each(menu::press),
        None => menu::end(),
    }
}

/// `front` has come to the front. The menu closes when that is another program's window, as any menu does. A press on the
/// menu brings one of this process's there, and that is no reason.
fn left_for(front: Hwnd) {
    if front.process_id() != std::process::id() {
        menu::end();
    }
}

impl Job {
    fn say(&self, said: Said) {
        // Whoever asked may have gone, and then there is nobody to tell.
        let _ = self.heard.send(said);
    }

    /// Shows the menu whenever it is asked to be up, and runs what is chosen. Returns once something was, or once Glint's
    /// menu has closed.
    fn serve(&self, menu: &WholeMenu, own: &MessageWindow) {
        thread::on_wake(follow);
        self.say(Said::Read);
        loop {
            let (turn, up) = {
                let asked = lock(&self.asked);
                if asked.over {
                    return;
                }
                (asked.turn, asked.up)
            };
            let Some(up) = up else {
                thread::wait();
                continue;
            };
            if let Some(chosen) = self.show(menu, own, turn, up) {
                self.run(menu, chosen);
                return;
            }
            let mut asked = lock(&self.asked);
            // Still asked for, so it wasn't Glint that had it close.
            if asked.turn == turn && asked.up.take().is_some() && !asked.over {
                drop(asked);
                self.say(Said::Closed);
            }
        }
    }

    /// Shows the menu as `up` says, its showing number `turn`, until it closes: what was chosen in it, if anything.
    fn show(&self, menu: &WholeMenu, own: &MessageWindow, turn: u64, up: Up) -> Option<Chosen> {
        let space = Space::of(&self.window);
        let Area { x, y, width, height } = up.place.beside;
        let (start, end) = (space.on_screen(x, y), space.on_screen(x + width, y + height));
        let beside = Beside {
            of: Rect {
                left: start.x,
                top: start.y,
                right: end.x,
                bottom: end.y,
            },
            level: (
                space.on_screen(x, up.place.level.0).y,
                space.on_screen(x, up.place.level.1).y,
            ),
            right_to_left: up.place.right_to_left,
        };
        // The menu is drawn for the monitor its owner is on. A window that stays where it is leaves it on another's scale.
        let _ = own.handle().move_corner_to(start);
        let _front = FrontHook::new(left_for);
        UP.set(Some((turn, self.asked.clone())));
        let (heard, bell) = (self.heard.clone(), own.poster());
        let chosen = menu.filled.choose_beside(own, beside, move |rect| {
            let _ = heard.send(Said::Shown(space.in_window(rect)));
            if up.enter {
                menu::press(MenuKey::Down);
            }
            // What was asked while the menu was on its way up found no menu to do it.
            let _ = bell.post(WAKE, 0, 0);
        });
        UP.set(None);
        chosen
    }

    /// Says what was chosen, and has the shell run it unless it is Glint's own to do.
    fn run(&self, menu: &WholeMenu, chosen: Chosen) {
        let (shift, control) = (input::shift_held(), input::control_held());
        let choice = menu.choice(chosen);
        let is_glints = choice != Choice::Run;
        self.say(Said::Chose(choice));
        if is_glints {
            return;
        }
        let main = Hwnd::from_raw(shell::owner(&self.window));
        // The click on the menu took the front from the window for a moment. What the command opens comes to the front
        // only from there.
        if window::foreground().is_none_or(|front| front.process_id() == std::process::id()) {
            main.bring_to_front();
        }
        let heard = self.heard.clone();
        menu.run(main, chosen, shift, control, move |error| {
            // Whoever asked may have gone, and then there is nobody to tell.
            let _ = heard.send(Said::Failed(error));
        });
    }
}

/// Between a window's logical pixels and the screen's.
#[derive(Clone, Copy)]
struct Space {
    window: Hwnd,
    scale: f64,
}

impl Space {
    fn of(window: &Window) -> Self {
        Self {
            window: Hwnd::from_raw(shell::owner(window)),
            scale: window.scale_factor().unwrap_or(1.0),
        }
    }

    /// Where the point at `x`, `y` of the window is on the screen.
    fn on_screen(self, x: f64, y: f64) -> Point {
        let at = Point {
            x: saturating_i32((x * self.scale).round()),
            y: saturating_i32((y * self.scale).round()),
        };
        // A point that can't be put on the screen is used as it is.
        self.window.client_to_screen(at).unwrap_or(at)
    }

    /// Where `rect` of the screen is in the window.
    fn in_window(self, rect: Rect) -> Area {
        let corner = Point {
            x: rect.left,
            y: rect.top,
        };
        let corner = self.window.screen_to_client(corner).unwrap_or(corner);
        Area {
            x: f64::from(corner.x) / self.scale,
            y: f64::from(corner.y) / self.scale,
            width: f64::from(rect.right.saturating_sub(rect.left)) / self.scale,
            height: f64::from(rect.bottom.saturating_sub(rect.top)) / self.scale,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::AppHandle;
    use crate::shellmenu::Kind;
    use crate::shellmenu::packaged::Commands;
    use crate::shellmenu::packaged::tests::{Of, reading};
    use glint_win::shell::command_stage::Played;
    use glint_win::shell::{MenuItems, menu_stage};
    use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
    use std::time::Duration;

    /// How long a test waits for what has to come, and for what mustn't.
    const COMES: Duration = Duration::from_secs(10);
    const DOESNT: Duration = Duration::from_millis(80);

    const ITEMS: [menu_stage::Item; 4] = [
        menu_stage::Item {
            name: "Open",
            verb: "open",
        },
        menu_stage::Item {
            name: "Rename",
            verb: "rename",
        },
        menu_stage::Item {
            name: "Delete",
            verb: "delete",
        },
        menu_stage::Item {
            name: "Fails",
            verb: "",
        },
    ];

    const PLACE: Place = Place {
        beside: Area {
            x: 100.,
            y: 50.,
            width: 200.,
            height: 300.,
        },
        level: (60., 90.),
        right_to_left: false,
    };

    /// A menu of [`ITEMS`] beside nothing, on a desktop nobody sees, and what it says.
    struct Rig {
        menu: SideMenu,
        says: Receiver<Said>,
        ran: Receiver<&'static str>,
    }

    /// The menu of items that were chosen, read once `first` has run on its thread.
    fn rig(first: impl FnOnce() + Send + 'static) -> Rig {
        rig_of(Kind::Chosen, &ITEMS, first)
    }

    /// A menu of `items` for what is of `kind`, read once `first` has run on its thread.
    fn rig_of(kind: Kind, items: &'static [menu_stage::Item], first: impl FnOnce() + Send + 'static) -> Rig {
        let (ran_in, ran) = channel();
        begin(
            move || {
                first();
                Ok(WholeMenu {
                    kind,
                    filled: menu_stage::menu(items, ran_in).fill(MenuItems::NORMAL)?,
                    packaged: Commands::default(),
                })
            },
            ran,
        )
    }

    fn begin(read: impl FnOnce() -> Result<WholeMenu, Error> + Send + 'static, ran: Receiver<&'static str>) -> Rig {
        let app = AppHandle::new(|_| {}, |_| {}, |_| {});
        // No window: a point of it is the same point of the screen.
        let window = Window::new(app, "test", 0, || 1.);
        let (heard, says) = channel();
        let heard = Mutex::new(heard);
        let heard = Channel::new(move |said| {
            // The test may have all it wanted.
            let _ = lock(&heard).send(said);
            Ok(())
        });
        let menu = SideMenu::begin(window, Box::new(read), heard);
        Rig { menu, says, ran }
    }

    impl Rig {
        fn next(&self) -> Said {
            self.says.recv_timeout(COMES).expect("the menu says something")
        }

        fn nothing(&self) {
            let said = self.says.recv_timeout(DOESNT);
            assert!(matches!(said, Err(RecvTimeoutError::Timeout)), "{said:?}");
        }

        /// Shows it, and waits until it is up.
        fn up(&self, enter: bool) -> Area {
            self.menu.show(PLACE, enter);
            match self.next() {
                Said::Shown(area) => area,
                other => panic!("{other:?}"),
            }
        }

        fn press(&self, keys: &[MenuKey]) {
            for key in keys {
                self.menu.press(*key);
            }
        }
    }

    #[test]
    fn it_is_read_shown_beside_glints_menu_and_runs_what_is_chosen() {
        let rig = rig(|| {});
        assert!(matches!(rig.next(), Said::Read));
        rig.nothing();
        let area = rig.up(false);
        assert_eq!((area.x, area.y), (300., 60.), "at the end side, level with the row");
        rig.press(&[MenuKey::Down, MenuKey::Enter]);
        assert!(matches!(rig.next(), Said::Chose(Choice::Run)));
        assert_eq!(rig.ran.recv_timeout(COMES), Ok("Open"));
        // It has nothing more to say, and whoever listens learns that.
        assert!(matches!(
            rig.says.recv_timeout(COMES),
            Err(RecvTimeoutError::Disconnected)
        ));
    }

    const NEW: [menu_stage::Item; 4] = [
        menu_stage::Item {
            name: "Folder",
            verb: "NewFolder",
        },
        menu_stage::Item {
            name: "Text Document",
            verb: ".txt",
        },
        menu_stage::Item {
            name: "A kind Glint can't make",
            verb: ".glint-has-none",
        },
        menu_stage::Item {
            name: "Delete",
            verb: "delete",
        },
    ];

    #[test]
    fn what_glint_does_itself_is_left_to_it() {
        for (kind, items, downs, choice) in [
            (Kind::Chosen, &ITEMS[..], 2, Choice::Rename),
            (Kind::Chosen, &ITEMS, 3, Choice::Delete),
            (Kind::Space, &NEW, 1, Choice::NewFolder),
            (Kind::Space, &NEW, 2, Choice::NewTextDocument),
            (Kind::Space, &NEW, 3, Choice::Run),
            // Glint's own are about what is chosen in the list, or the folder shown.
            (Kind::Place, &ITEMS, 2, Choice::Run),
            (Kind::Place, &ITEMS, 3, Choice::Run),
            (Kind::Space, &NEW, 4, Choice::Run),
            (Kind::Chosen, &NEW, 1, Choice::Run),
            (Kind::Chosen, &NEW, 2, Choice::Run),
        ] {
            let rig = rig_of(kind, items, || {});
            assert!(matches!(rig.next(), Said::Read));
            rig.up(false);
            rig.press(&vec![MenuKey::Down; downs]);
            rig.press(&[MenuKey::Enter]);
            let said = rig.next();
            assert!(matches!(&said, Said::Chose(chosen) if *chosen == choice), "{said:?}");
            let ran = if choice == Choice::Run {
                Ok(items[downs - 1].name)
            } else {
                Err(RecvTimeoutError::Disconnected)
            };
            assert_eq!(rig.ran.recv_timeout(COMES), ran, "{choice:?} of {kind:?}");
        }
    }

    #[test]
    fn for_the_keyboard_its_first_item_is_selected() {
        let rig = rig(|| {});
        assert!(matches!(rig.next(), Said::Read));
        rig.up(true);
        rig.press(&[MenuKey::Enter]);
        assert!(matches!(rig.next(), Said::Chose(Choice::Run)));
        assert_eq!(rig.ran.recv_timeout(COMES), Ok("Open"));
    }

    #[test]
    fn it_closes_when_asked_without_a_word_comes_back_and_says_when_a_key_closes_it() {
        let rig = rig(|| {});
        assert!(matches!(rig.next(), Said::Read));
        rig.up(false);
        rig.menu.hide();
        rig.nothing();
        rig.up(false);
        rig.press(&[MenuKey::Escape]);
        assert!(matches!(rig.next(), Said::Closed));
        rig.up(false);
        rig.press(&[MenuKey::Down, MenuKey::Left]);
        assert!(matches!(rig.next(), Said::Closed));
        // Shown again while it is up, it moves there.
        rig.up(false);
        rig.up(false);
    }

    #[test]
    fn one_nobody_waits_for_any_more_when_it_is_read_is_not_shown() {
        let (go, wait) = channel::<()>();
        let rig = rig(move || {
            let _ = wait.recv();
        });
        rig.menu.show(PLACE, false);
        rig.menu.hide();
        rig.nothing();
        drop(go);
        assert!(matches!(rig.next(), Said::Read));
        rig.nothing();
        rig.up(false);
    }

    #[test]
    fn it_closes_with_glints_menu() {
        let rig = rig(|| {});
        assert!(matches!(rig.next(), Said::Read));
        rig.up(false);
        let Rig { menu, says, .. } = rig;
        drop(menu);
        assert!(matches!(says.recv_timeout(COMES), Err(RecvTimeoutError::Disconnected)));
    }

    #[test]
    fn what_goes_wrong_is_said() {
        let unread = begin(|| Err(Error::ItemsNotFound), channel().1);
        assert!(matches!(unread.next(), Said::Failed(Error::ItemsNotFound)));
        let rig = rig(|| {});
        assert!(matches!(rig.next(), Said::Read));
        rig.up(false);
        rig.press(&[MenuKey::Up, MenuKey::Enter]);
        assert!(matches!(rig.next(), Said::Chose(Choice::Run)));
        assert!(matches!(rig.next(), Said::Failed(_)), "the command's error");
        assert_eq!(rig.ran.recv_timeout(COMES), Ok("Fails"));
    }

    #[test]
    fn a_packaged_apps_command_runs_as_the_shells_own_do() {
        for title in ["Scan", "Fails"] {
            let (ran_in, ran) = channel();
            let read = move || {
                let mut filled = menu_stage::menu(&[], channel().0).fill(MenuItems::NORMAL)?;
                let scan = Of::Command(Played::new(title, ran_in));
                let packaged = reading(vec![("", scan)]).add_to(&mut filled, COMES);
                let kind = Kind::Chosen;
                Ok(WholeMenu { kind, filled, packaged })
            };
            let rig = begin(read, channel().1);
            assert!(matches!(rig.next(), Said::Read));
            rig.up(false);
            rig.press(&[MenuKey::Down, MenuKey::Enter]);
            assert!(matches!(rig.next(), Said::Chose(Choice::Run)));
            assert_eq!(ran.recv_timeout(COMES).as_deref(), Ok(title));
            match rig.says.recv_timeout(COMES) {
                Err(RecvTimeoutError::Disconnected) => assert_eq!(title, "Scan", "it has nothing more to say"),
                Ok(Said::Failed(_)) => assert_eq!(title, "Fails"),
                other => panic!("{title}: {other:?}"),
            }
        }
    }

    #[test]
    fn the_row_it_ends_with_is_glints_menu_and_no_app_is_run_for_it() {
        // An app's command is in the menu too, and is numbered as that row is.
        for (keys, choice, runs) in [
            (&[MenuKey::Up, MenuKey::Enter][..], Choice::GlintsMenu, None),
            (&[MenuKey::Up, MenuKey::Up, MenuKey::Enter], Choice::Run, Some("Scan")),
        ] {
            let (ran_in, ran) = channel();
            let read = move || {
                let mut filled = menu_stage::menu(&ITEMS, channel().0).fill(MenuItems::NORMAL)?;
                let scan = Of::Command(Played::new("Scan", ran_in));
                let packaged = reading(vec![("", scan)]).add_to(&mut filled, COMES);
                let kind = Kind::Chosen;
                let mut menu = WholeMenu { kind, filled, packaged };
                menu.end_with("Show Glint's menu".into());
                Ok(menu)
            };
            let rig = begin(read, channel().1);
            assert!(matches!(rig.next(), Said::Read));
            rig.up(false);
            rig.press(keys);
            let said = rig.next();
            assert!(matches!(&said, Said::Chose(chosen) if *chosen == choice), "{said:?}");
            assert_eq!(ran.recv_timeout(COMES).ok().as_deref(), runs);
        }
    }

    #[test]
    fn an_extension_that_asks_its_thread_to_quit_ends_nothing() {
        let rig = rig(glint_win::message::quit);
        assert!(matches!(rig.next(), Said::Read));
        rig.nothing();
        rig.up(false);
        rig.press(&[MenuKey::Down, MenuKey::Enter]);
        assert!(matches!(rig.next(), Said::Chose(Choice::Run)));
        assert_eq!(rig.ran.recv_timeout(COMES), Ok("Open"));
    }

    #[test]
    fn one_that_is_held_up_holds_up_no_other() {
        let (go, wait) = channel::<()>();
        let stuck = rig(move || {
            let _ = wait.recv();
        });
        let next = rig(|| {});
        assert!(matches!(next.next(), Said::Read));
        next.up(false);
        stuck.nothing();
        drop(go);
        assert!(matches!(stuck.next(), Said::Read));
    }
}
