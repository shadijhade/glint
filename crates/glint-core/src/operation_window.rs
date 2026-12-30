//! Glint's window in the place of the one in which Windows shows how far other programs' copies, moves and deletes are.
//!
//! Nothing is loaded into the other program and nothing is changed in Windows. Windows makes its window in the program as
//! always, and shows it about a second after an operation began. A thread of the main Glint stays with each such window
//! (`Follower`): it has the window come unseen, hides it, and from then on tells Glint's own window what the hidden one
//! says ([`crate::shell::progress`]) and presses the hidden one's buttons (`ask`). A hidden window works as one that is
//! seen does.
//!
//! What Glint doesn't know it leaves to Windows. A question, such as what to do with a file whose name is taken, is asked
//! in the same window, which the program then shows by itself, or Glint does where the program doesn't. It is hidden again
//! once there is an answer. Only the question before a delete, which has a dialog box of its own, Glint asks as well
//! (`question`).
//!
//! No window stays hidden without Glint: a process of its own gives it back when this Glint ends, in whichever way it does
//! (`guard`). Each window that Glint holds is marked with this process, too, so that a Glint that starts later finds one
//! that both have left behind.

use crate::host::AppHandle;
use crate::shell::progress::{self, Operation, Progress, Stage, Theirs, What};
use crate::{crash, dialogs};
use glint_model::paths::into_text;
use glint_win::dialogs::is_dialog_box;
use glint_win::operation_window::{Bar, Press, Tile, Tiles, bars, is_operation_window};
use glint_win::process::image_path;
use glint_win::shell::associations::program_title;
use glint_win::sync::NamedMutex;
use glint_win::window::{ChangeHook, Hwnd, Show, each_top_level};
use glint_win::{delete_question, message};
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

mod guard;
mod question;
#[cfg(test)]
mod tests;

pub(crate) use guard::worker;
pub use question::{Question, answer, stands_in};

/// The mark on a window that a Glint holds: the id of its process, or [`LEFT`].
const MARK: &str = "Glint.ShowsInstead";
/// The mark on a window that is left to Windows, as Glint can't read it. No process has this id.
const LEFT: usize = 1;
/// The mark on a window that was on the screen before Glint hid it, or belongs there. Any other is still its program's to
/// show, which does so by itself, or never does.
const SEEN: &str = "Glint.WasSeen";

/// How long an operation has gone on when its window is made to come unseen. Windows shows it about a second after the
/// beginning. Most operations are over before this, and their windows are left alone.
const READY_AFTER: Duration = Duration::from_millis(400);
/// How long an operation has gone on when Windows' window is there for certain. From then on what is in it is read also when
/// the program hasn't shown it.
const HERE_AFTER: Duration = Duration::from_millis(1500);
/// How often a window is looked at while something goes on in it.
const LOOK_EVERY: Duration = Duration::from_millis(150);
/// How often what Windows says in it is read, which takes its program 10 to 50 ms.
const READ_EVERY: Duration = Duration::from_millis(500);
/// How often a window is looked at in which nothing goes on, to find that it has gone with its program. Whatever begins in
/// it wakes the thread at once.
const IDLE: Duration = Duration::from_secs(60);
/// How long the window has to draw the operations in it once it is shown, until what isn't drawn is taken for a question.
const DRAWN_WITHIN: Duration = Duration::from_millis(100);
/// How often it is looked at for that, and until it is hidden.
const SOON: Duration = Duration::from_millis(5);
/// How long its program has to hide it.
const HIDDEN_WITHIN: Duration = Duration::from_secs(2);

/// What someone asks of another program's operation in Glint's window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wish {
    Pause,
    GoOn,
    Cancel,
}

/// What the threads that stay with the windows go by.
struct Watch {
    /// Whom to tell what other programs ask.
    app: Option<AppHandle>,
    on: bool,
    /// The windows that a thread stays with.
    in_hand: Vec<Hwnd>,
    /// What was asked of the operations by their numbers, until the thread that has the operation takes it.
    wishes: Vec<(u64, Wish)>,
}

/// Process-wide, as the thread that hears windows come is started apart from Glint's window, whose settings it goes by.
static WATCH: Mutex<Watch> = Mutex::new(Watch {
    app: None,
    on: false,
    in_hand: Vec::new(),
    wishes: Vec::new(),
});

fn watching() -> MutexGuard<'static, Watch> {
    WATCH.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether Glint's windows show the operations of other programs from now on, those that go on already included, and ask
/// before their deletes, which `app` hears of as [`Event::DeleteQuestions`](crate::host::Event::DeleteQuestions). Once they
/// don't, Windows' windows are seen again.
pub fn set_on(app: &AppHandle, on: bool) {
    let was = {
        let mut watch = watching();
        watch.app = Some(app.clone());
        std::mem::replace(&mut watch.on, on)
    };
    if on && !was {
        look_around();
    }
}

/// Glint hears from now on of the windows that come ([`noticed`]). It has looked before for those that are there
/// ([`set_on`]), so it looks once more for those that came in between.
pub(crate) fn listening() {
    if watching().on {
        look_around();
    }
}

/// Has a thread stay with each window that shows operations now, and gives back a question that another Glint left behind.
fn look_around() {
    crate::spawn_or_note("operation-windows", || {
        let (mut operations, mut left_behind) = (Vec::new(), Vec::new());
        each_top_level(|window| {
            if is_operation_window(window) {
                operations.push(window);
            } else if is_dialog_box(window) && window.mark(MARK).is_some() {
                left_behind.push(window);
            }
            ControlFlow::Continue(())
        });
        operations.into_iter().for_each(take);
        // Someone has waited for it, so it is Windows' that is seen.
        for window in left_behind {
            drop(claim(window));
        }
    });
}

/// Another window came to the front: when it is one that shows operations or asks before a delete, a thread stays with it
/// from now on. Called for every window that comes there, on the thread that hears it, so it never waits.
pub(crate) fn noticed(front: Hwnd) {
    if !watching().on {
        return;
    }
    if is_operation_window(front) {
        take(front);
    } else if let Some(about) = delete_question::about(front) {
        question::take(front, about);
    }
}

/// Asks `wish` of the operation `id` of another program. The thread that stays with its window presses the button there.
pub(crate) fn ask(id: u64, wish: Wish) {
    let there = progress::operations();
    let goes_on = |id: u64| there.iter().any(|one| one.id == id);
    let mut watch = watching();
    // No thread takes what was asked of an operation that has ended.
    watch.wishes.retain(|(of, _)| *of != id && goes_on(*of));
    if goes_on(id) {
        watch.wishes.push((id, wish));
    }
}

/// Has a thread stay with `window`, unless one does.
fn take(window: Hwnd) {
    let Some(turn) = InHand::take(window) else { return };
    crate::spawn_or_note("operation-window", move || stay_with(turn.0));
}

/// A window that one thread has in hand: no other takes it until this is dropped.
struct InHand(Hwnd);

impl InHand {
    fn take(window: Hwnd) -> Option<Self> {
        let mut watch = watching();
        if watch.in_hand.contains(&window) {
            return None;
        }
        watch.in_hand.push(window);
        Some(Self(window))
    }
}

impl Drop for InHand {
    fn drop(&mut self) {
        watching().in_hand.retain(|window| *window != self.0);
    }
}

/// Says that this Glint has `window` for as long as the result is kept, and gives the window back first if a Glint that has
/// ended left it behind. None for one that another Glint has, and for one that is Windows' to show.
fn claim(window: Hwnd) -> Option<NamedMutex> {
    let process = window.process_id();
    // What Glint does itself it shows by itself, or has Windows show, as Settings says. In tests the other program is this
    // one, too.
    let ours = process == std::process::id() || !cfg!(test) && dialogs::is_glint(process);
    if ours || window.mark(MARK) == Some(LEFT) {
        return None;
    }
    // There can be another Glint, as a portable one beside the installed one.
    let name = format!(r"Local\{MARK}.{:x}", window.raw());
    let only = NamedMutex::create(&name).ok().filter(|only| !only.existed())?;
    if window.mark(MARK).is_some() {
        give_back(window, Show::Behind);
    }
    Some(only)
}

/// Stays with `window` until it has gone, it is left to Windows, or [`set_on`] says so.
fn stay_with(window: Hwnd) {
    let Some(_only) = claim(window) else { return };
    let Some(_changes) = ChangeHook::of(window) else { return };
    let mut follower = Follower::new(window);
    while let Some(next) = follower.look() {
        if message::wait(next).is_err() {
            return;
        }
    }
}

/// An operation that Glint's window shows.
struct Shown {
    /// Its bar in Windows' window.
    bar: Hwnd,
    id: u64,
    /// What Windows' window said of it last.
    said: Tile,
    /// What was asked of it and isn't done yet.
    wish: Option<Wish>,
    /// Whether it was cancelled.
    stops: bool,
}

/// What a thread knows of the window that it stays with. Dropped, it gives the window back if that is held.
struct Follower {
    window: Hwnd,
    /// What only a window is worth that something goes on in for longer than a moment.
    known: Option<Known>,
    /// The bar of each operation that goes on, and when it was first seen.
    began: Vec<(Hwnd, Instant)>,
    /// Those that Glint's window shows.
    shown: Vec<Shown>,
    /// Whether the window is marked, and the guard gives it back if Glint ends.
    held: bool,
    /// Whether the window is transparent and off the taskbar.
    unseen: bool,
    /// Since when the window is shown and doesn't draw all of the operations in it.
    undrawn: Option<Instant>,
    /// Whether that is a question, which is for Windows' window to ask.
    asks: bool,
    /// Since when a question has been read in the window while that is hidden.
    asks_unseen: Option<Instant>,
    /// When what the window says was last read.
    read_at: Option<Instant>,
}

/// The program whose window it is, and what reads the window.
struct Known {
    program: Option<PathBuf>,
    /// What the program calls itself.
    called: String,
    tiles: Tiles,
}

impl Known {
    /// None when Windows can't start reading.
    fn of(window: Hwnd) -> Option<Self> {
        let (program, called) = program_of(window);
        Some(Self {
            program,
            called,
            tiles: Tiles::new().ok()?,
        })
    }
}

/// The program that `window` is in, and what it calls itself.
fn program_of(window: Hwnd) -> (Option<PathBuf>, String) {
    let program = image_path(window.process_id());
    let called = program.as_deref().map(|program| {
        let name = || program.file_stem().map(into_text).unwrap_or_default();
        program_title(program).unwrap_or_else(name)
    });
    (program, called.unwrap_or_default())
}

impl Follower {
    fn new(window: Hwnd) -> Self {
        Self {
            window,
            known: None,
            began: Vec::new(),
            shown: Vec::new(),
            held: false,
            unseen: false,
            undrawn: None,
            asks: false,
            asks_unseen: None,
            read_at: None,
        }
    }

    /// Looks at the window and does what is to be done with it now. Gives how long the next look can wait, unless the
    /// window's thread does something before. None once there is nothing more to do with it.
    fn look(&mut self) -> Option<Duration> {
        if !self.window.is_window() || !watching().on {
            return None;
        }
        let bars = bars(self.window);
        self.keep_track_of(&bars);
        if !self.window.is_visible() {
            return self.is_hidden(&bars);
        }
        if !bars.is_empty() && bars.iter().all(|bar| bar.drawn) {
            return self.hide(&bars);
        }
        self.is_undrawn(&bars)
    }

    /// Forgets the operations that have ended, and notes those that are new.
    fn keep_track_of(&mut self, bars: &[Bar]) {
        let goes_on = |bar: Hwnd| bars.iter().any(|one| one.window == bar);
        self.began.retain(|(bar, _)| goes_on(*bar));
        self.shown.retain(|one| goes_on(one.bar));
        for bar in bars {
            if !self.began.iter().any(|(known, _)| *known == bar.window) {
                self.began.push((bar.window, Instant::now()));
            }
        }
    }

    /// The window isn't on the screen, as its program hasn't shown it yet, or as Glint hides it.
    fn is_hidden(&mut self, bars: &[Bar]) -> Option<Duration> {
        (self.undrawn, self.asks) = (None, false);
        if bars.is_empty() {
            // Its program keeps it for the next operation, or is about to destroy it.
            self.asks_unseen = None;
            self.let_go();
            self.tell(bars);
            return Some(IDLE);
        }
        // The program shows the window about a second after an operation began, also when it was hidden, and draws the
        // operation then. What was drawn before and isn't now is a question. The window is left alone for that: a program
        // that is about to show it doesn't always do so when it is changed just then.
        let is_known = |bar: &Bar| self.shown.iter().any(|one| one.bar == bar.window);
        let age = |bar: &Bar| self.began.iter().find(|(known, _)| *known == bar.window);
        let new = bars.iter().filter(|bar| !bar.drawn && !is_known(bar)).filter_map(age);
        let oldest = new.map(|(_, began)| began.elapsed()).max();
        if !self.unseen && oldest.is_some_and(|age| age >= READY_AFTER) {
            if !self.hold() || self.window.set_faded(true).is_err() {
                // A program with more rights than Glint has keeps its window as it is.
                return None;
            }
            self.window.set_tool(true);
            self.unseen = true;
        }
        if !self.shown.is_empty() || oldest.is_some_and(|age| age >= HERE_AFTER) {
            self.obey(bars);
            self.read(bars);
            if self.asks_unseen.is_some_and(|since| since.elapsed() >= READ_EVERY) {
                self.ask();
            }
            self.tell(bars);
        } else if let Some(early) = oldest.and_then(|age| READY_AFTER.checked_sub(age)) {
            return Some(early.max(SOON));
        }
        Some(LOOK_EVERY)
    }

    /// Has Windows' window ask what is asked in it.
    fn ask(&mut self) {
        (self.asks, self.asks_unseen) = (true, None);
        if self.unseen || !self.window.is_visible() {
            // It fails only for a window that has gone.
            let _ = self.window.set_mark(SEEN, Some(1));
            give_back(self.window, Show::AsItWas);
            self.unseen = false;
        }
        self.let_go();
        // Glint's window may be where it is.
        self.window.raise();
    }

    /// The window is on the screen and shows how far its operations are, so Glint's window does from here.
    fn hide(&mut self, bars: &[Bar]) -> Option<Duration> {
        (self.undrawn, self.asks) = (None, false);
        if !self.hold() || self.window.set_mark(SEEN, Some(1)).is_err() {
            return None;
        }
        self.window.show_soon(Show::Hidden);
        if !is_hidden_soon(self.window) {
            self.leave();
            return None;
        }
        self.make_plain();
        self.read_at = None;
        if !self.read(bars) {
            self.leave();
            return None;
        }
        self.tell(bars);
        Some(LOOK_EVERY)
    }

    /// The window is on the screen and doesn't say how far each operation in it is. It asks something, unless it is about to
    /// draw an operation, or to go with the last.
    fn is_undrawn(&mut self, bars: &[Bar]) -> Option<Duration> {
        if self.undrawn.get_or_insert_with(Instant::now).elapsed() < DRAWN_WITHIN {
            return Some(SOON);
        }
        if !self.asks {
            // An operation that has just begun has a bar and no tile yet. One that was drawn before and isn't now asks
            // something, also while its tile still says how far it was.
            let is_new = |bar: &Bar| !self.shown.iter().any(|one| one.bar == bar.window);
            let said = if bars.iter().all(|bar| bar.drawn || is_new(bar)) {
                self.tiles()
            } else {
                Vec::new()
            };
            if !said.is_empty() && said.iter().all(Option::is_some) {
                return self.hide(bars);
            }
            self.ask();
        }
        self.tell(bars);
        Some(READ_EVERY)
    }

    /// What each tile in the window says. Nothing when the window doesn't answer, or Windows can't read it.
    fn tiles(&mut self) -> Vec<Option<Tile>> {
        if self.known.is_none() {
            self.known = Known::of(self.window);
        }
        let said = self.known.as_ref().map(|known| known.tiles.read(self.window));
        said.and_then(Result::ok).unwrap_or_default()
    }

    /// Marks the window as this Glint's, and has the guard give it back if Glint ends. False when Glint can't do either.
    fn hold(&mut self) -> bool {
        if self.known.is_none() {
            self.known = Known::of(self.window);
        }
        if !self.held && self.known.is_some() {
            let ours = std::process::id() as usize;
            self.held = self.window.set_mark(MARK, Some(ours)).is_ok();
            if self.held && !guard::hold(self.window) {
                unmark(self.window);
                self.held = false;
            }
        }
        self.held
    }

    /// Lets go of the window as it is, seen or hidden by its program.
    fn let_go(&mut self) {
        self.make_plain();
        if self.held {
            unmark(self.window);
            guard::let_go(self.window);
            self.held = false;
        }
    }

    /// Has the window look as its program made it. It stays hidden.
    fn make_plain(&mut self) {
        if self.unseen {
            make_plain(self.window);
            self.unseen = false;
        }
    }

    /// Leaves the window to Windows for good.
    fn leave(&mut self) {
        let program = self.known.as_ref().map_or("a program", |known| &known.called);
        crash::note(format_args!(
            "couldn't read the progress window of {program}, so it shows itself"
        ));
        self.shown.clear();
        give_back(self.window, Show::AsItWas);
        self.unseen = false;
        self.let_go();
        // It fails only for a window that has gone.
        let _ = self.window.set_mark(MARK, Some(LEFT));
    }

    /// Reads what the window says of its operations, where that is due, and takes up those that it has drawn since. False
    /// when it says nothing that Glint can show.
    fn read(&mut self, bars: &[Bar]) -> bool {
        if self.read_at.is_some_and(|at| at.elapsed() < READ_EVERY) {
            return true;
        }
        self.read_at = Some(Instant::now());
        let said = self.tiles();
        let mut all = bars.iter().zip(&said);
        let asks = all.any(|(bar, said)| !bar.drawn && said.is_none());
        self.asks_unseen = asks.then(|| self.asks_unseen.unwrap_or_else(Instant::now));
        // The tiles are in the order of the bars. An operation that has just begun is the last, and has none yet.
        for (bar, said) in bars.iter().zip(said) {
            let Some(said) = said else { continue };
            match self.shown.iter_mut().find(|one| one.bar == bar.window) {
                Some(one) => one.said = said,
                None if bar.drawn => self.shown.push(Shown {
                    bar: bar.window,
                    id: progress::next_id(),
                    said,
                    wish: None,
                    stops: false,
                }),
                None => {}
            }
        }
        !self.shown.is_empty()
    }

    /// Does what was asked of the operations, by pressing the buttons in Windows' window. What a button doesn't do at the
    /// moment is tried again at the next look.
    fn obey(&mut self, bars: &[Bar]) {
        let Some(known) = &self.known else { return };
        let mut asked = std::mem::take(&mut watching().wishes);
        for one in &mut self.shown {
            asked.retain(|(id, wish)| {
                if *id == one.id {
                    one.wish = Some(*wish);
                    one.stops |= *wish == Wish::Cancel;
                }
                *id != one.id
            });
            let Some(wish) = one.wish else { continue };
            let Some(at) = bars.iter().position(|bar| bar.window == one.bar) else {
                continue;
            };
            let paused = bars.get(at).is_some_and(|bar| bar.paused);
            let press = match wish {
                Wish::Cancel => Press::Cancel,
                Wish::Pause if !paused => Press::Pause,
                Wish::GoOn if paused => Press::Pause,
                Wish::Pause | Wish::GoOn => {
                    one.wish = None;
                    continue;
                }
            };
            if known.tiles.press(self.window, at, press).unwrap_or(false) {
                one.wish = None;
                self.read_at = None;
            }
        }
        // Those of the other windows' operations.
        watching().wishes.append(&mut asked);
    }

    /// Has Glint's window show the operations as they are.
    fn tell(&self, bars: &[Bar]) {
        let operations = self.shown.iter().filter_map(|one| {
            let known = self.known.as_ref()?;
            let bar = bars.iter().find(|bar| bar.window == one.bar)?;
            let stage = match one.wish {
                _ if one.stops => Stage::Stopping,
                _ if self.asks && !bar.drawn => Stage::Asking,
                _ if bar.paused => Stage::Paused,
                _ => Stage::Going,
            };
            let text = |text: &std::ffi::OsStr| into_text(text).trim().to_owned();
            Some(Operation {
                id: one.id,
                what: What::Theirs(Theirs {
                    program: known.program.clone(),
                    called: known.called.clone(),
                    title: text(&one.said.title),
                    time: text(&one.said.time),
                    items: text(&one.said.items),
                    window: self.window,
                }),
                stage,
                progress: Progress {
                    points: (bar.done.0.into(), bar.done.1.into()),
                    ..Progress::default()
                },
                current: Some(text(&one.said.item)).filter(|item| !item.is_empty()),
                speed: 0.0,
                left: None,
            })
        });
        progress::theirs_are(self.window, operations.collect());
    }
}

impl Drop for Follower {
    fn drop(&mut self) {
        if self.held {
            give_back(self.window, Show::Behind);
            self.unseen = false;
            self.let_go();
        }
        progress::theirs_are(self.window, Vec::new());
    }
}

/// Has `window` look as its program made it: not transparent, and on the taskbar once it is shown.
fn make_plain(window: Hwnd) {
    window.set_tool(false);
    // It fails for a window that isn't transparent, and for one that has gone.
    let _ = window.set_faded(false);
}

/// Takes Glint's marks off `window`.
fn unmark(window: Hwnd) {
    // Both fail only for a window that has gone.
    let _ = window.set_mark(MARK, None);
    let _ = window.set_mark(SEEN, None);
}

/// Has `window` as its program made it and without a mark, and on the screen as `show` says if it was there and something
/// goes on in it. A dialog box is where it was all along.
fn give_back(window: Hwnd, show: Show) {
    if is_dialog_box(window) {
        // It fails only for one that has gone.
        let _ = window.set_faded(false);
        unmark(window);
        return;
    }
    let hide = || {
        window.show_soon(Show::Hidden);
        is_hidden_soon(window);
    };
    // The taskbar looks at a window when it comes, so one that is there unseen comes again.
    let mut comes = window.is_visible() || window.mark(SEEN).is_some() && !bars(window).is_empty();
    if comes {
        hide();
    }
    make_plain(window);
    if !comes && window.is_visible() {
        // Its program has just shown it.
        hide();
        comes = true;
    }
    unmark(window);
    if comes {
        window.show_soon(show);
        window.raise();
    }
}

/// Waits until `window`, which was asked to, has gone from the screen. False when that takes too long.
fn is_hidden_soon(window: Hwnd) -> bool {
    let since = Instant::now();
    while window.is_visible() {
        if since.elapsed() >= HIDDEN_WITHIN {
            return false;
        }
        std::thread::sleep(SOON);
    }
    true
}
