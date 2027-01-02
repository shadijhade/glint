//! Glint's window in the place of the one in which Windows shows how far other programs' copies, moves and deletes are.
//!
//! Nothing is loaded into the other program and nothing is changed in Windows. Windows makes its window in the program as
//! always, and shows it about a second after an operation began. A thread of the main Glint stays with each such window
//! (`Follower`): it has the window come unseen, hides it, and from then on tells Glint's own window what the hidden one
//! says ([`crate::shell::progress`]) and presses the hidden one's buttons (`ask`). A hidden window works as one that is
//! seen does.
//!
//! A program that asks in a dialog box of its own before an operation begins, as before a delete, has a bar for it in the
//! window by then, and nothing else. That one isn't there yet for Glint (`Follower::waiting`), so nothing that is empty is
//! taken for a question and shown over the one that is asked.
//!
//! A question, such as what to do with a file whose name is taken, is asked in the same window, which the program shows
//! again for it. The window shows nothing then either. Those about taken names and about something in use Glint's window
//! asks in its place (`asked`), and so it does with the question before a delete, which has a dialog box of its own
//! (`question`). What Glint doesn't know it leaves to Windows: the window is seen for any other question, and is hidden
//! again once that has its answer.
//!
//! No window stays hidden without Glint: a process of its own gives it back when this Glint ends, in whichever way it does
//! (`guard`). Each window that Glint holds is marked with this process, too, so that a Glint that starts later finds one
//! that both have left behind.

use crate::host::AppHandle;
use crate::shell::progress::{self, Asked, Operation, Progress, Stage, Theirs, What};
use crate::{crash, dialogs};
use glint_model::paths::into_text;
use glint_win::dialogs::is_dialog_box;
use glint_win::operation_window::{
    self as of_windows, Answer, Bar, Press, Said, Tile, Tiles, Titled, bars, is_operation_window, titled,
};
use glint_win::process::image_path;
use glint_win::shell::associations::program_title;
use glint_win::sync::NamedMutex;
use glint_win::window::{ChangeHook, Hwnd, Show, allow_to_front, each_top_level, foreground};
use glint_win::{delete_question, message};
use std::ffi::OsString;
use std::ops::ControlFlow;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

mod asked;
mod guard;
mod question;
#[cfg(test)]
mod tests;

use asked::Open;
pub use asked::is_asked_in;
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
/// beginning, and after some 300 ms when it asks something at once. Many operations are over before this, and their windows
/// are left alone.
const READY_AFTER: Duration = Duration::from_millis(200);
/// How long an operation has gone on when Windows' window is there for certain. From then on what is in it is read also when
/// the program hasn't shown it.
const HERE_AFTER: Duration = Duration::from_millis(1500);
/// How often a window is looked at while something goes on in it.
const LOOK_EVERY: Duration = Duration::from_millis(150);
/// How often what Windows says in it is read, which takes its program 10 to 50 ms.
const READ_EVERY: Duration = Duration::from_millis(500);
/// How long after the first look a second one has to find the same, before a window that Glint can't read for certain is
/// given back.
const SURE_AFTER: Duration = Duration::from_millis(100);
/// How long an operation has gone on when Windows' window has drawn it for certain, unless it asks something.
const DRAWN_AFTER: Duration = Duration::from_secs(3);
/// How often a window is looked at in which nothing goes on, to find that it has gone with its program. Whatever begins in
/// it wakes the thread at once.
const IDLE: Duration = Duration::from_secs(60);
/// How long the window has to draw the operations in it once it is shown, until what isn't drawn is taken for a question.
const DRAWN_WITHIN: Duration = Duration::from_millis(100);
/// How long a question is still in the window after its answer.
const ANSWERED_WITHIN: Duration = Duration::from_secs(1);
/// How long after another try the same can be asked again. The operation goes on with other items for a moment before.
const AGAIN_WITHIN: Duration = Duration::from_secs(1);
/// How often a window is looked at that is about to do something, such as to be hidden.
const SOON: Duration = Duration::from_millis(5);
/// How long its program has to hide it, or to show it.
const DONE_WITHIN: Duration = Duration::from_secs(2);
/// How long a window that shows nothing is waited for to be hidden, too, before it is read. It is quicker to go before.
const GONE_WITHIN: Duration = Duration::from_millis(50);
/// How long after it was given back a window is looked after that isn't seen yet. Its program shows it about a second after
/// an operation began.
const SEEN_WITHIN: Duration = Duration::from_millis(2500);
/// How long after a window is shown its program can still bring it to the front. File Explorer does so before, and often once
/// more up to 35 ms after.
const FRONT_WITHIN: Duration = Duration::from_millis(50);
/// How often a hidden window is made to give the keyboard away after its program has shown it. One that takes it again each
/// time is left with it.
const GIVES: u8 = 3;

/// What someone asks of another program's operation in Glint's window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Wish {
    Pause,
    GoOn,
    Cancel,
    /// This answer to the question with this number, for all that the same is asked about if that is set.
    Answer(u64, Answer, bool),
}

impl Wish {
    /// Whether the operation doesn't go on after it.
    fn stops(self) -> bool {
        matches!(self, Self::Cancel | Self::Answer(_, Answer::Cancel, _))
    }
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
    /// Glint's window that asks a question by the number of that, until the same thread takes it.
    asked_in: Vec<(u64, Hwnd)>,
}

/// Process-wide, as the thread that hears windows come is started apart from Glint's window, whose settings it goes by.
static WATCH: Mutex<Watch> = Mutex::new(Watch {
    app: None,
    on: false,
    in_hand: Vec::new(),
    wishes: Vec::new(),
    asked_in: Vec::new(),
});

fn watching() -> MutexGuard<'static, Watch> {
    WATCH.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether Glint's windows show the operations of other programs from now on, those that go on already included, and ask
/// what Windows asks about them and before their deletes, which `app` hears of as
/// [`Event::DeleteQuestions`](crate::host::Event::DeleteQuestions). Once they don't, Windows' windows are seen again.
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
    crate::spawn_or_note("operation-window", move || {
        stay_with(turn.0);
        // Another thread may take it.
        drop(turn);
        see_to(&[window]);
    });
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
    /// What Windows asks about it, while Glint's window does.
    open: Option<Open>,
    /// The last question that was answered, and when that was.
    answered: Option<(of_windows::Question, Instant)>,
    /// What Glint's window showed of that, and until when it does so also while the operation goes on. It shows it until the
    /// next question otherwise, so that nothing goes and comes again in between.
    last: Option<(Asked, Instant)>,
    /// What was asked of it and isn't done yet.
    wish: Option<Wish>,
    /// Whether it was cancelled.
    stops: bool,
}

impl Shown {
    fn new(bar: Hwnd, said: Tile) -> Self {
        Self {
            bar,
            id: progress::next_id(),
            said,
            open: None,
            answered: None,
            last: None,
            wish: None,
            stops: false,
        }
    }

    /// What it asked has had this answer.
    fn is_answered(&mut self, answer: Answer) {
        if let Some(Open { asked, said, .. }) = self.open.take() {
            let now = Instant::now();
            let until = if answer == Answer::TryAgain {
                now + AGAIN_WITHIN
            } else {
                now
            };
            (self.answered, self.last) = (Some((said, now)), Some((asked, until)));
        }
    }

    /// It goes on.
    fn goes_on(&mut self) {
        (self.open, self.answered) = (None, None);
        self.last.take_if(|(_, until)| *until <= Instant::now());
    }

    /// Glint's window asks nothing about it any more, and shows nothing that it has asked.
    fn asks_nothing(&mut self) {
        (self.open, self.answered, self.last) = (None, None, None);
    }

    /// Whether what its tile asks may still be what was answered last.
    fn was_just_answered(&self) -> bool {
        let answered = self.answered.as_ref();
        answered.is_some_and(|(_, at)| at.elapsed() < ANSWERED_WITHIN)
    }

    /// Its tile asks `question`.
    fn is_asked(&mut self, question: of_windows::Question) {
        let is_open = self.open.as_ref().is_some_and(|open| open.said == question);
        let is_old = self.was_just_answered() && self.answered.as_ref().is_some_and(|(old, _)| *old == question);
        if !is_open && !is_old {
            (self.answered, self.last) = (None, None);
            // Cancelled or not, it goes on once this has its answer, too.
            self.stops &= self.wish.is_some();
            self.open = Some(Open::new(question));
        }
    }
}

/// What a thread knows of the window that it stays with. Dropped, it gives the window back if that is held.
struct Follower {
    window: Hwnd,
    /// What only a window is worth that something goes on in for longer than a moment.
    known: Option<Known>,
    /// The bars of the operations that wait for the answer to what their program asks in a dialog box. They are left out of
    /// those that are looked at.
    waiting: Vec<Hwnd>,
    /// The bar of each operation that goes on, and when it was first seen.
    began: Vec<(Hwnd, Instant)>,
    /// Those that Glint's window shows.
    shown: Vec<Shown>,
    /// Whether the window is marked and shows nothing, and the guard gives it back if Glint ends.
    held: bool,
    /// Whether it was told to hide, and hasn't yet.
    goes: bool,
    /// Since when the window is shown and doesn't draw all of the operations in it.
    undrawn: Option<Instant>,
    /// Since when a question is for Windows' window to ask, which is seen for that.
    asks: Option<Instant>,
    /// Whether it is seen only as it said nothing for long. What it asks after that can be Glint's to ask.
    is_silent: bool,
    /// Since when nobody knows what is asked about an operation in the hidden window.
    in_doubt: Option<Instant>,
    /// Since when nothing can be read of the operations that the window has drawn.
    unread: Option<Instant>,
    /// When what the window says was last read.
    read_at: Option<Instant>,
    /// The window that was in front when this one last wasn't.
    before: Option<Hwnd>,
    /// How often it is still made to give the keyboard away.
    gives: u8,
    /// What it was called when nothing went on in it, until its program shows it again. File Explorer keeps its window for
    /// the next operation, and with it the title of what the last one asked.
    old_title: Option<OsString>,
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
            waiting: Vec::new(),
            began: Vec::new(),
            shown: Vec::new(),
            held: false,
            goes: false,
            undrawn: None,
            asks: None,
            is_silent: false,
            in_doubt: None,
            unread: None,
            read_at: None,
            before: None,
            gives: GIVES,
            old_title: None,
        }
    }

    /// Looks at the window and does what is to be done with it now. Gives how long the next look can wait, unless the
    /// window's thread does something before. None once there is nothing more to do with it.
    fn look(&mut self) -> Option<Duration> {
        if !self.window.is_window() || !watching().on {
            return None;
        }
        self.before = foreground().filter(|front| *front != self.window).or(self.before);
        let mut bars = bars(self.window);
        self.leave_out_what_waits(&mut bars);
        self.keep_track_of(&bars);
        if !self.window.is_visible() {
            if std::mem::take(&mut self.goes) {
                self.window.set_tool(true);
            }
            self.give_the_keyboard_away();
            return self.is_hidden(&bars);
        }
        (self.gives, self.old_title) = (GIVES, None);
        if self.goes {
            // Its program can have shown it once more just after it was hidden.
            self.window.show_soon(Show::Hidden);
            return self.is_hidden(&bars);
        }
        // Its program shows it for what it asks next, also when that is the same again.
        self.shown.iter_mut().for_each(|one| one.answered = None);
        // Its program shows it before it asks in a dialog box, too, when that takes long. Nothing is in it then.
        if (!self.waiting.is_empty() || !bars.is_empty()) && bars.iter().all(|bar| bar.drawn) {
            return self.hide(&bars);
        }
        self.is_undrawn(&bars)
    }

    /// Takes out of `bars` the operations that haven't begun, as their program waits for the answer to what it asks about them
    /// in a dialog box. Each such box is about one, of which nothing has been seen yet.
    fn leave_out_what_waits(&mut self, bars: &mut Vec<Bar>) {
        let is_unseen = |bar: &&Bar| !bar.drawn && self.shown(bar).is_none();
        let mut waiting: Vec<Hwnd> = bars.iter().filter(is_unseen).map(|bar| bar.window).collect();
        if !waiting.is_empty() {
            waiting.truncate(boxes_of(self.window));
            bars.retain(|bar| !waiting.contains(&bar.window));
        }
        self.waiting = waiting;
    }

    /// Forgets the operations that have ended and the questions that were answered, and notes the operations that are new.
    fn keep_track_of(&mut self, bars: &[Bar]) {
        let there = |bar: Hwnd| bars.iter().find(|one| one.window == bar);
        self.began.retain(|(bar, _)| there(*bar).is_some());
        self.shown.retain(|one| there(one.bar).is_some());
        for one in &mut self.shown {
            // A question is in the place of the bar.
            if there(one.bar).is_some_and(|bar| bar.drawn) {
                one.goes_on();
            }
        }
        for bar in bars {
            if !self.began.iter().any(|(known, _)| *known == bar.window) {
                self.began.push((bar.window, Instant::now()));
            }
        }
    }

    fn shown(&self, bar: &Bar) -> Option<&Shown> {
        self.shown.iter().find(|one| one.bar == bar.window)
    }

    /// How long the operation with `bar` has gone on.
    fn age(&self, bar: &Bar) -> Duration {
        let began = self.began.iter().find(|(known, _)| *known == bar.window);
        began.map_or(Duration::ZERO, |(_, began)| began.elapsed())
    }

    /// The window isn't on the screen, as its program hasn't shown it yet, or as Glint hides it.
    fn is_hidden(&mut self, bars: &[Bar]) -> Option<Duration> {
        if bars.is_empty() {
            (self.undrawn, self.asks, self.in_doubt, self.unread) = (None, None, None, None);
            if !self.waiting.is_empty() {
                self.tell(bars);
                return Some(LOOK_EVERY);
            }
            // Its program keeps it for the next operation, or is about to destroy it.
            self.old_title = Some(self.window.title());
            self.let_go();
            self.tell(bars);
            return Some(IDLE);
        }
        if self.asks.is_some_and(|since| since.elapsed() < DONE_WITHIN) {
            // It is about to be seen.
            return Some(LOOK_EVERY);
        }
        (self.undrawn, self.asks) = (None, None);
        // The program shows the window about a second after an operation began, also when it was hidden, and draws the
        // operation then. The window is left alone for that once it shows nothing: a program that is about to show it
        // doesn't always do so when it is changed just then.
        let new = bars.iter().filter(|bar| self.shown(bar).is_none());
        let oldest = new.map(|bar| self.age(bar)).max();
        if !self.held && oldest.is_some_and(|age| age >= READY_AFTER) && !self.hold() {
            // A program with more rights than Glint has keeps its window as it is.
            return None;
        }
        let asks = self.titled() != Titled::Progress;
        if !self.shown.is_empty() || asks || oldest.is_some_and(|age| age >= HERE_AFTER) {
            return self.keep(bars);
        }
        let early = oldest.and_then(|age| READY_AFTER.checked_sub(age));
        Some(early.map_or(LOOK_EVERY, |early| early.max(SOON)))
    }

    /// Has Glint's window show and ask what the hidden one does, and the hidden one do what is said in Glint's. Gives what
    /// [`look`](Self::look) does.
    fn keep(&mut self, bars: &[Bar]) -> Option<Duration> {
        let compares = self.obey(bars);
        self.read(bars);
        if self.unread.is_some_and(|since| since.elapsed() >= DONE_WITHIN) {
            self.leave();
            return None;
        }
        let is_unknown = self.in_doubt.is_some_and(|since| since.elapsed() >= SURE_AFTER);
        let is_lost = self
            .shown
            .iter_mut()
            .filter_map(|one| one.open.as_mut())
            .any(Open::is_lost);
        // Whatever there is to be said of one that takes this long.
        let is_silent = |bar: &Bar| !bar.drawn && self.shown(bar).is_none() && self.age(bar) >= DRAWN_AFTER;
        if let Some((bar, question)) = compares {
            self.ask();
            self.compare(bar, &question);
        } else if is_unknown || is_lost {
            self.ask();
        } else if bars.iter().any(is_silent) {
            self.ask();
            self.is_silent = true;
        }
        self.tell(bars);
        let is_quick = self.in_doubt.is_some() || self.unread.is_some();
        Some(if is_quick { SURE_AFTER } else { LOOK_EVERY })
    }

    /// Has Windows' window ask what is asked in it.
    fn ask(&mut self) {
        (self.asks, self.is_silent, self.in_doubt) = (Some(Instant::now()), false, None);
        self.shown.iter_mut().for_each(Shown::asks_nothing);
        if self.held || !self.window.is_visible() {
            // It fails only for a window that has gone.
            let _ = self.window.set_mark(SEEN, Some(1));
            give_back(self.window, Show::AsItWas);
            self.goes = false;
        }
        self.let_go();
        // Glint's window may be where it is.
        self.window.raise();
    }

    /// Has Windows' window, which asks `question` about the operation with `bar`, show the files with the same names beside
    /// each other. Someone has pressed the button for it in Glint's window, so Windows' may come to the front.
    fn compare(&self, bar: Hwnd, question: &of_windows::Question) {
        let Some(known) = &self.known else { return };
        allow_to_front(self.window.process_id());
        is_soon(DONE_WITHIN, || self.window.is_visible());
        self.window.bring_to_front();
        // Where it isn't taken, the question is still there to be answered in Windows' window.
        let _ = known.tiles.answer(self.window, bar, question, (Answer::Compare, false));
    }

    /// The window is on the screen, and Glint's shows and asks from here on what is in it.
    fn hide(&mut self, bars: &[Bar]) -> Option<Duration> {
        (self.undrawn, self.asks) = (None, None);
        if !self.hold() || self.window.set_mark(SEEN, Some(1)).is_err() {
            return None;
        }
        self.window.show_soon(Show::Hidden);
        self.goes = !is_soon(GONE_WITHIN, || !self.window.is_visible());
        if !self.goes {
            self.window.set_tool(true);
            self.keep_the_keyboard();
        }
        self.read_at = None;
        self.keep(bars)
    }

    /// Windows gives the keyboard to another window when the one that has it is hidden, which can be Glint's that shows the
    /// operations. It goes back to the one that had it before then.
    fn keep_the_keyboard(&self) {
        // That takes a moment.
        is_soon(GONE_WITHIN, || foreground().is_some_and(|front| front != self.window));
        let is_ours = |window: Hwnd| window.process_id() == std::process::id();
        if let (Some(before), Some(now)) = (self.before, foreground())
            && now != before
            && is_ours(now)
        {
            before.bring_to_front();
        }
    }

    /// Has the hidden window give the keyboard away if its program brought it to the front once more after it was hidden, as
    /// File Explorer does. What someone types would be lost there, and Enter would answer a question that nobody sees.
    fn give_the_keyboard_away(&mut self) {
        // Until its program has shown it, it can have the keyboard without Glint, too.
        let is_replaced = self.held && (!self.shown.is_empty() || self.window.mark(SEEN).is_some());
        if self.gives > 0 && is_replaced && foreground() == Some(self.window) {
            self.gives -= 1;
            hide_again(self.window);
            self.keep_the_keyboard();
        }
    }

    /// What the title says of what goes on in the window now.
    fn titled(&self) -> Titled {
        if self.old_title.as_ref().is_some_and(|old| *old == self.window.title()) {
            Titled::Progress
        } else {
            titled(self.window)
        }
    }

    /// The window is on the screen and doesn't say how far each operation in it is. It asks something, unless it is about to
    /// draw an operation, or to go with the last.
    fn is_undrawn(&mut self, bars: &[Bar]) -> Option<Duration> {
        let since = self.undrawn.get_or_insert_with(Instant::now).elapsed();
        let title = self.titled();
        if self.asks.is_none() || self.is_silent && title == Titled::Question {
            // An operation that has just begun has a bar and no tile yet.
            let has_just_begun = matches!(bars, [bar] if bar.drawn || self.shown(bar).is_none());
            match title {
                Titled::Question if !bars.is_empty() => return self.hide(bars),
                _ if since < DRAWN_WITHIN => return Some(SOON),
                // It takes its time, as on a busy PC.
                Titled::Progress if has_just_begun && since < DONE_WITHIN => return Some(SOON),
                // One of several can ask what Glint can, which the title doesn't say.
                Titled::Progress if !has_just_begun && !bars.is_empty() => return self.hide(bars),
                Titled::Progress | Titled::Question | Titled::Other => {
                    self.ask();
                    self.is_silent = title == Titled::Progress;
                }
            }
        }
        self.tell(bars);
        Some(READ_EVERY)
    }

    /// What each tile in the window says. Nothing when the window doesn't answer, or Windows can't read it.
    fn tiles(&mut self) -> Vec<Said> {
        if self.known.is_none() {
            self.known = Known::of(self.window);
        }
        let said = self.known.as_ref().map(|known| known.tiles.read(self.window));
        said.and_then(Result::ok).unwrap_or_default()
    }

    /// Marks the window as this Glint's, has it show nothing from now on, and the guard give it back if Glint ends. False
    /// when Glint can't do that.
    fn hold(&mut self) -> bool {
        if self.held {
            return true;
        }
        if self.window.set_mark(MARK, Some(std::process::id() as usize)).is_err() {
            return false;
        }
        // First, as it can be about to be shown. The guard takes a moment to start.
        let is_faded = self.window.set_faded(true).is_ok();
        self.held = is_faded && guard::hold(self.window);
        if !self.held {
            make_plain(self.window);
            unmark(self.window);
        } else if !self.window.is_visible() {
            self.window.set_tool(true);
        }
        self.held
    }

    /// Lets go of the window, which looks from now on as its program made it. It is seen or hidden as it was.
    fn let_go(&mut self) {
        if self.held {
            make_plain(self.window);
            unmark(self.window);
            guard::let_go(self.window);
            self.held = false;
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
        self.let_go();
        // It fails only for a window that has gone.
        let _ = self.window.set_mark(MARK, Some(LEFT));
    }

    /// Whether what the window says is to be read again: from time to time, and soon where an operation isn't drawn and
    /// nobody knows why. Nothing changes while all that it asks waits for an answer.
    fn is_due(&self, bars: &[Bar]) -> bool {
        let waits = |bar: &Bar| self.shown(bar).is_some_and(|one| one.open.is_some());
        if bars.iter().all(waits) {
            return false;
        }
        let asks = |bar: &Bar| {
            let shown = self.shown(bar);
            !bar.drawn && shown.is_some_and(|one| one.open.is_none() && !one.was_just_answered())
        };
        let is_quick = self.in_doubt.is_some() || self.shown.is_empty() || bars.iter().any(asks);
        let every = if is_quick { SURE_AFTER } else { READ_EVERY };
        self.read_at.is_none_or(|at| at.elapsed() >= every)
    }

    /// Reads what the window says of its operations, where that is due, and takes up those that it has drawn since, and
    /// what it asks.
    fn read(&mut self, bars: &[Bar]) {
        if !self.is_due(bars) {
            return;
        }
        self.read_at = Some(Instant::now());
        let title = self.titled();
        // The tiles are in the order of the bars. An operation that has just begun is the last, and has none yet.
        let mut tiles = self.tiles().into_iter();
        let mut in_doubt = false;
        for bar in bars {
            let said = tiles.next();
            let one = self.shown.iter_mut().find(|one| one.bar == bar.window);
            match (said, one) {
                (Some(Said::Goes(said)), Some(one)) if bar.drawn => one.said = said,
                (Some(Said::Goes(said)), None) if bar.drawn => self.shown.push(Shown::new(bar.window, said)),
                (Some(Said::Asks(question)), Some(one)) if !bar.drawn => one.is_asked(question),
                (Some(Said::Asks(question)), None) if !bar.drawn => {
                    let title = question.title.clone();
                    let said = Tile {
                        title,
                        ..Tile::default()
                    };
                    let mut one = Shown::new(bar.window, said);
                    one.is_asked(question);
                    self.shown.push(one);
                }
                // One that was drawn before and isn't now asks something, also while its tile still says how far it was.
                (_, Some(one)) => in_doubt |= !bar.drawn && !one.was_just_answered(),
                (said, None) => in_doubt |= !bar.drawn && (said == Some(Said::Other) || title != Titled::Progress),
            }
        }
        let since = |is_so: bool, since: Option<Instant>| is_so.then(|| since.unwrap_or_else(Instant::now));
        self.in_doubt = since(in_doubt, self.in_doubt);
        let is_drawn = bars.iter().any(|bar| bar.drawn);
        self.unread = since(self.shown.is_empty() && is_drawn, self.unread);
    }

    /// Does what was asked of the operations, by pressing the buttons in Windows' window. What a button doesn't do at the
    /// moment is tried again at the next look. Gives the question whose files are to be compared, and the bar of its
    /// operation: Windows' window does that.
    fn obey(&mut self, bars: &[Bar]) -> Option<(Hwnd, of_windows::Question)> {
        let known = self.known.as_ref()?;
        let (window, mut compares) = (self.window, None);
        let mut asked = std::mem::take(&mut watching().wishes);
        for one in &mut self.shown {
            asked.retain(|(id, wish)| {
                if *id == one.id {
                    one.wish = Some(*wish);
                    one.stops = wish.stops();
                }
                *id != one.id
            });
            let Some(wish) = one.wish else { continue };
            let Some(at) = bars.iter().position(|bar| bar.window == one.bar) else {
                continue;
            };
            let is_done = if let Some(open) = &mut one.open {
                let answer = match wish {
                    Wish::Answer(question, answer, for_all) if question == open.asked.id => (answer, for_all),
                    // It is about one before this.
                    Wish::Answer(..) => {
                        (one.wish, one.stops) = (None, false);
                        continue;
                    }
                    Wish::Cancel if open.said.answers.contains(&Answer::Cancel) => (Answer::Cancel, false),
                    // It can only be closed.
                    Wish::Cancel if bars.len() == 1 => {
                        if message::post_close(window).is_ok() {
                            one.wish = None;
                            one.is_answered(Answer::Cancel);
                        }
                        continue;
                    }
                    // What was asked about is left out, and then there is a button that cancels the rest.
                    Wish::Cancel => (Answer::Skip, false),
                    Wish::Pause | Wish::GoOn => continue,
                };
                if answer.0 == Answer::Compare {
                    one.wish = None;
                    compares = Some((one.bar, open.said.clone()));
                    continue;
                }
                if !open.give(&known.tiles, window, one.bar, answer) {
                    continue;
                }
                one.is_answered(answer.0);
                wish != Wish::Cancel
            } else {
                let paused = bars.get(at).is_some_and(|bar| bar.paused);
                let press = match wish {
                    Wish::Cancel => Press::Cancel,
                    Wish::Pause if !paused => Press::Pause,
                    Wish::GoOn if paused => Press::Pause,
                    // It is as it was asked for, or the question has had its answer.
                    Wish::Pause | Wish::GoOn | Wish::Answer(..) => {
                        (one.wish, one.stops) = (None, false);
                        continue;
                    }
                };
                known.tiles.press(window, at, press).unwrap_or(false)
            };
            if is_done {
                one.wish = None;
            }
            self.read_at = None;
        }
        // Those of the other windows' operations.
        watching().wishes.append(&mut asked);
        compares
    }

    /// Has Glint's window show the operations as they are.
    fn tell(&self, bars: &[Bar]) {
        let operations = self.shown.iter().filter_map(|one| {
            let known = self.known.as_ref()?;
            let bar = bars.iter().find(|bar| bar.window == one.bar)?;
            let last = one.last.as_ref().map(|(asked, _)| asked);
            let asked = one.open.as_ref().map(|open| &open.asked).or(last);
            let stage = if self.asks.is_some() && !bar.drawn {
                Stage::Asking
            } else if one.stops {
                Stage::Stopping
            } else if one.open.is_some() {
                Stage::Asking
            } else if bar.paused {
                Stage::Paused
            } else {
                Stage::Going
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
                    question: asked.cloned(),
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

/// Shows `window`, which is hidden and transparent, and hides it once more. Windows gives the keyboard to another window
/// when one that has it is hidden, but not when that was hidden before it got it.
fn hide_again(window: Hwnd) {
    window.show_soon(Show::Behind);
    is_soon(DONE_WITHIN, || window.is_visible());
    // Its program can bring it to the front for that, too.
    std::thread::sleep(FRONT_WITHIN);
    window.show_soon(Show::Hidden);
    is_soon(DONE_WITHIN, || !window.is_visible());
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
        is_soon(DONE_WITHIN, || !window.is_visible());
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

/// How many questions are open in dialog boxes about the operations that `window` shows, each seen or with Glint's window in its
/// place. They are in the same process, or in another one of the same program that has no such window: File Explorer has one
/// process with the window for all operations, and can have its folders in others.
fn boxes_of(window: Hwnd) -> usize {
    let (mut boxes, mut shows) = (Vec::new(), Vec::new());
    each_top_level(|one| {
        if is_operation_window(one) {
            shows.push(one.process_id());
        } else if one.is_visible() && delete_question::is_question_box(one) {
            boxes.push(one.process_id());
        }
        ControlFlow::Continue(())
    });
    let own = window.process_id();
    let is_the_same = |process: u32| image_path(process).is_some_and(|program| image_path(own) == Some(program));
    boxes.retain(|process| *process == own || !shows.contains(process) && is_the_same(*process));
    boxes.len()
}

/// Stays with `windows` that were given back until each is seen or nothing goes on in it, for a moment at most. A program
/// doesn't always show its window when that is changed just then, and what is asked in a hidden one has nobody to answer it.
fn see_to(windows: &[Hwnd]) {
    let asks = |window: Hwnd| {
        let all = if window.mark(MARK).is_none() {
            bars(window)
        } else {
            Vec::new()
        };
        // The title doesn't say what one of several asks.
        !all.is_empty()
            && (titled(window) != Titled::Progress
                || all.len() > 1
                    && all.iter().any(|bar| !bar.drawn)
                    && Tiles::new()
                        .and_then(|tiles| tiles.read(window))
                        .is_ok_and(|said| said.iter().any(|said| !matches!(said, Said::Goes(_)))))
    };
    let (mut left, since) = (windows.to_vec(), Instant::now());
    while since.elapsed() < SEEN_WITHIN {
        left.retain(|window| !window.is_visible() && !bars(*window).is_empty());
        if left.is_empty() {
            return;
        }
        for window in left.iter().copied().filter(|window| asks(*window)) {
            window.show_soon(Show::Behind);
            window.raise();
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// Waits until `is_done`. False when that takes longer than `within`.
fn is_soon(within: Duration, is_done: impl Fn() -> bool) -> bool {
    let since = Instant::now();
    while !is_done() {
        if since.elapsed() >= within {
            return false;
        }
        std::thread::sleep(SOON);
    }
    true
}
