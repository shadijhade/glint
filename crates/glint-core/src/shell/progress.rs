//! What Windows' copy engine does for Glint at the moment, for a window of Glint's own that shows how far each copy, move and
//! delete is, holds it and stops it. The engine tells it in the place of Windows' progress window, once [`show_in`] has said
//! that there is such a window. What it does for other programs is read from their windows and joins the list
//! ([`crate::operation_window`]).

use super::file_op::{Back, Deleting, FileOp};
use crate::host::async_runtime;
use crate::host::{AppHandle, Event};
use crate::operation_window::{self, Wish};
use glint_model::num::nearest_f64;
use glint_model::paths::{into_text, name_there};
use glint_win::message;
pub use glint_win::operation_window::Answer;
use glint_win::power::Awake;
pub use glint_win::shell::copy_engine::Progress;
use glint_win::shell::copy_engine::{Phase, Watch};
use glint_win::window::Hwnd;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// An operation is told of once the engine has been at it this long, as long as Windows waits with its own window: most are
/// over by then.
const TOLD_AFTER: Duration = Duration::from_secs(1);
/// The least time between two reports.
const REPORT_EVERY: Duration = Duration::from_millis(150);
/// How often a held operation answers the messages that its thread's windows get.
const ANSWER_EVERY: Duration = Duration::from_millis(50);

/// What is done to the items.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    /// They are copied.
    Copying,
    /// They are moved.
    Moving,
    /// They go to the Recycle Bin.
    Recycling,
    /// They are deleted for good.
    Deleting,
    /// They come back from the Recycle Bin.
    Restoring,
}

/// Where an operation is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    /// What there is to do is counted.
    #[default]
    Counting,
    /// It goes on.
    Going,
    /// Someone paused it.
    Paused,
    /// Windows asks something about it, in a window of its own or through Glint's ([`Theirs::question`]).
    Asking,
    /// Someone cancelled it, and it stops as soon as the engine asks.
    Stopping,
}

/// What someone had Glint do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Own {
    /// What is done to the items.
    pub doing: Doing,
    /// How many items were asked for.
    pub count: usize,
    /// The first one's name, as text. None when only the Recycle Bin's own name for it is known.
    pub name: Option<String>,
    /// The folder they go into, as text. None when they go into several, or none.
    pub dest: Option<String>,
    /// Windows' window that asks something about it. Once the operation isn't at [`Stage::Asking`] that window has gone.
    pub asks_in: Option<Hwnd>,
}

/// What someone had another program do, in the words of Windows' window for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theirs {
    /// The program. None when Windows doesn't say.
    pub program: Option<PathBuf>,
    /// What the program calls itself, such as "Google Chrome". Empty when that isn't known.
    pub called: String,
    /// What is done, such as "Copying 60 items from Pictures to Backup".
    pub title: String,
    /// How long the rest takes, such as "Time remaining: About 5 seconds". Empty when Windows doesn't say.
    pub time: String,
    /// How much is left, such as "Items remaining: 51 (9.72 MB)". Empty when Windows doesn't say.
    pub items: String,
    /// What Windows asks about it, for Glint's window to ask. Once the operation isn't at [`Stage::Asking`] this has had its
    /// answer, and stays until the operation goes on or asks the next. None as well while Windows' window asks something
    /// itself.
    pub question: Option<Asked>,
    /// Windows' window, which is hidden while Glint's shows this.
    pub window: Hwnd,
}

/// What Windows asks about another program's operation, in its own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// Its number, unique while Glint runs. What is asked once more has another.
    pub id: u64,
    /// Such as "The destination has 3 files with the same names".
    pub text: String,
    /// What the item is called that it is about. Empty when the text says it.
    pub item: String,
    /// What Windows knows of that item, such as "Size: 195 KB".
    pub details: Vec<String>,
    /// Whether that item is a folder.
    pub is_folder: bool,
    /// The answers that there are, in the order of Windows' buttons.
    pub answers: Vec<Answer>,
    /// Whether one answer can be given for everything that the same will be asked about.
    pub for_all: bool,
}

/// What an operation is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// Glint does it.
    Own(Own),
    /// Another program does it.
    Theirs(Theirs),
}

/// An operation, as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Operation {
    /// Its number, unique while Glint runs.
    pub id: u64,
    /// What it is.
    pub what: What,
    /// Where it is.
    pub stage: Stage,
    /// How far the engine is.
    pub progress: Progress,
    /// The name of the item that it is at.
    pub current: Option<String>,
    /// Bytes a second, lately. 0 until it is known, for what copies no bytes, and for another program's.
    pub speed: f64,
    /// How long the rest takes at the pace that it has lately. None until that is known, and for another program's.
    pub left: Option<Duration>,
}

impl Operation {
    /// What `op` is, before anything of it is done. None for a rename, which has no progress to show.
    pub(super) fn of(op: &FileOp) -> Option<Self> {
        let named = |path: &Path| name_there(path).map(into_text);
        let common = |items: &[Back]| {
            let first = &items.first()?.folder;
            items.iter().all(|item| item.folder == *first).then(|| into_text(first))
        };
        let by_path = |paths: &[PathBuf]| (paths.len(), paths.first().and_then(|path| named(path)));
        let by_name = |items: &[Back]| (items.len(), items.first().map(|item| into_text(&item.name)));
        let (doing, (count, name), dest) = match op {
            FileOp::Copy { sources, dest } => (Doing::Copying, by_path(sources), Some(into_text(dest))),
            FileOp::Move { sources, dest } => (Doing::Moving, by_path(sources), Some(into_text(dest))),
            FileOp::CopyInto { items } | FileOp::Sync { items } => (Doing::Copying, by_name(items), common(items)),
            FileOp::MoveBack { items } => (Doing::Moving, by_name(items), common(items)),
            FileOp::Restore { items, .. } => (Doing::Restoring, by_name(items), None),
            FileOp::Delete {
                paths,
                how: Deleting::ForGood,
                ..
            } => (Doing::Deleting, by_path(paths), None),
            FileOp::Delete { paths, .. } => (Doing::Recycling, by_path(paths), None),
            // By their paths in the Recycle Bin.
            FileOp::Purge { paths } => (Doing::Deleting, (paths.len(), None), None),
            FileOp::Rename { .. } => return None,
        };
        Some(Operation {
            id: 0,
            what: What::Own(Own {
                doing,
                count,
                name,
                dest,
                asks_in: None,
            }),
            stage: Stage::Counting,
            progress: Progress::default(),
            current: None,
            speed: 0.0,
            left: None,
        })
    }
}

/// How far the engine was when its pace was last measured, and when that was.
struct Pace {
    at: Instant,
    progress: Progress,
    /// Points a second.
    points: f64,
    /// Bytes a second.
    bytes: f64,
}

/// An operation that the engine is at.
struct Running {
    id: u64,
    state: Mutex<State>,
    /// Woken by every word to it, which `state` has.
    wake: Condvar,
}

struct State {
    seen: Operation,
    /// When the engine began with it. None while Windows asks whether to.
    began: Option<Instant>,
    /// What the engine says that it is at.
    phase: Phase,
    paused: bool,
    cancelled: bool,
    pace: Option<Pace>,
    /// Held while it goes on, so that the PC doesn't go to sleep in the middle of it. Where Windows refuses, it goes on after
    /// the sleep.
    awake: Option<Awake>,
}

impl State {
    /// The operation with its stage: what it was told and what the engine is at, in one word.
    fn told(&self) -> Operation {
        let stage = match self.phase {
            _ if self.cancelled => Stage::Stopping,
            Phase::Asking => Stage::Asking,
            _ if self.paused => Stage::Paused,
            Phase::Counting => Stage::Counting,
            Phase::Working => Stage::Going,
        };
        Operation {
            stage,
            ..self.seen.clone()
        }
    }

    /// Notes that the engine is as far as `progress`, and measures its pace once a second.
    fn is_at(&mut self, progress: Progress, now: Instant) {
        self.seen.progress = progress;
        let pace = self.pace.get_or_insert(Pace {
            at: now,
            progress,
            points: 0.0,
            bytes: 0.0,
        });
        let seconds = now.saturating_duration_since(pace.at).as_secs_f64();
        if seconds < 1.0 {
            return;
        }
        let a_second = |now: u64, then: u64| nearest_f64(now.saturating_sub(then)) / seconds;
        // The second before counts too, so that the time left doesn't jump about.
        let evened = |before: f64, now: f64| if before > 0.0 { f64::midpoint(before, now) } else { now };
        pace.points = evened(pace.points, a_second(progress.points.0, pace.progress.points.0));
        pace.bytes = evened(pace.bytes, a_second(progress.bytes.0, pace.progress.bytes.0));
        (pace.at, pace.progress) = (now, progress);
        // What is deleted isn't read, so that its bytes go fast says nothing.
        if matches!(&self.seen.what, What::Own(own) if matches!(own.doing, Doing::Copying | Doing::Moving)) {
            self.seen.speed = pace.bytes;
        }
        let left = nearest_f64(progress.points.1.saturating_sub(progress.points.0)) / pace.points;
        self.seen.left = Duration::try_from_secs_f64(left).ok();
    }
}

fn lock<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps the PC awake for an operation.
fn awake() -> Option<Awake> {
    Awake::new("Glint is working on files").ok()
}

impl Running {
    fn new(id: u64, operation: Operation) -> Self {
        Running {
            id,
            state: Mutex::new(State {
                seen: Operation { id, ..operation },
                began: None,
                phase: Phase::default(),
                paused: false,
                cancelled: false,
                pace: None,
                awake: awake(),
            }),
            wake: Condvar::new(),
        }
    }

    /// Changes what it is told, and wakes it to look.
    fn tell_it(&self, change: impl FnOnce(&mut State)) {
        change(&mut lock(&self.state));
        self.wake.notify_all();
        tell(true);
    }

    /// Waits for as long as it is paused, and says whether it is to go on.
    fn goes_on(&self) -> bool {
        let mut state = lock(&self.state);
        if !state.paused || state.cancelled {
            return !state.cancelled;
        }
        // The PC may go to sleep meanwhile.
        state.awake = None;
        while state.paused && !state.cancelled {
            let woken = self.wake.wait_timeout(state, ANSWER_EVERY);
            drop(woken.unwrap_or_else(PoisonError::into_inner));
            // This thread has windows of COM's. A program that sends every window a message, as an installer does, waits
            // for the answer of each.
            message::pump();
            state = lock(&self.state);
        }
        state.awake = awake();
        // The time that it stood still isn't part of its pace.
        state.pace = None;
        !state.cancelled
    }
}

/// What the engine is given to tell how an operation goes.
struct Listener(Arc<Running>);

impl Watch for Listener {
    fn enters(&self, phase: Phase) {
        let mut state = lock(&self.0.state);
        state.phase = phase;
        // Neither the counting nor the wait for an answer is part of its pace.
        state.pace = None;
        drop(state);
        tell(true);
    }

    fn is_at(&self, progress: Progress) {
        let now = Instant::now();
        let mut state = lock(&self.0.state);
        let begins = state.began.is_none();
        state.began.get_or_insert(now);
        state.is_at(progress, now);
        drop(state);
        if begins {
            // By then it is worth a word, also when the engine is silent.
            async_runtime::spawn(async {
                tokio::time::sleep(TOLD_AFTER).await;
                tell(true);
            });
        }
        tell(false);
    }

    fn comes_to(&self, name: OsString) {
        lock(&self.0.state).seen.current = Some(into_text(name));
        tell(false);
    }

    fn goes_on(&self) -> bool {
        self.0.goes_on()
    }
}

/// The operations the engine is at, and the app that hears of them.
#[derive(Default)]
struct Shown {
    running: Vec<Arc<Running>>,
    /// Those of other programs, by Windows' window that each is in.
    theirs: Vec<(Hwnd, Vec<Operation>)>,
    next: u64,
    app: Option<AppHandle>,
    /// Whether a window of the app's shows those that begin now.
    shows: bool,
}

static SHOWN: LazyLock<Mutex<Shown>> = LazyLock::new(Mutex::default);
/// When the operations were last told, and whether there were any. Held from the look to the word, so that the app hears
/// reports in the order they were taken.
static TOLD: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// Tells the app how the operations are, every [`REPORT_EVERY`] at most, or at once when `now`. Nothing is said for as long
/// as there is none to tell of.
fn tell(now: bool) {
    let mut told = lock(&TOLD);
    if !now && told.is_some_and(|(at, _)| at.elapsed() < REPORT_EVERY) {
        return;
    }
    let operations = operations();
    let had_any = told.is_some_and(|(_, any)| any);
    *told = Some((Instant::now(), !operations.is_empty()));
    if operations.is_empty() && !had_any {
        return;
    }
    let app = lock(&SHOWN).app.clone();
    if let Some(app) = app {
        app.emit(Event::Operations(operations));
    }
}

/// The operations that have taken longer than a moment and go on, in the order they began.
#[must_use]
pub fn operations() -> Vec<Operation> {
    let (running, theirs) = {
        let shown = lock(&SHOWN);
        let theirs: Vec<Operation> = shown.theirs.iter().flat_map(|(_, all)| all).cloned().collect();
        (shown.running.clone(), theirs)
    };
    let states = running.iter().map(|operation| lock(&operation.state));
    let is_long = |state: &MutexGuard<'_, State>| state.began.is_some_and(|began| began.elapsed() >= TOLD_AFTER);
    let own = states.filter(is_long).map(|state| state.told());
    let mut all: Vec<Operation> = own.chain(theirs).collect();
    all.sort_by_key(|operation| operation.id);
    all
}

/// A number for an operation of another program.
pub(crate) fn next_id() -> u64 {
    let mut shown = lock(&SHOWN);
    shown.next += 1;
    shown.next
}

/// The operations in Windows' window `window` are `operations` now, which takes the place of what was said of them before.
pub(crate) fn theirs_are(window: Hwnd, operations: Vec<Operation>) {
    let mut shown = lock(&SHOWN);
    let known = shown.theirs.iter().position(|(of, _)| *of == window);
    match known.and_then(|at| shown.theirs.get_mut(at)) {
        Some((_, before)) if *before == operations => return,
        Some((_, before)) => *before = operations,
        None if operations.is_empty() => return,
        None => shown.theirs.push((window, operations)),
    }
    shown.theirs.retain(|(_, all)| !all.is_empty());
    drop(shown);
    tell(true);
}

/// Whether `app` shows the progress of the operations that begin from now on, and hears of them as
/// [`Event::Operations`]. Where it doesn't, Windows shows it in its own window.
pub fn show_in(app: &AppHandle, shows: bool) {
    let mut told = lock(&SHOWN);
    told.app = Some(app.clone());
    told.shows = shows;
}

fn running(id: u64) -> Option<Arc<Running>> {
    lock(&SHOWN).running.iter().find(|one| one.id == id).cloned()
}

/// Pauses the operation `id`, in the middle of a file too, or lets it go on. One that has ended is left as it is. That of
/// another program pauses once the file that it is at is done.
pub fn pause(id: u64, paused: bool) {
    match running(id) {
        Some(operation) => operation.tell_it(|state| state.paused = paused),
        None => operation_window::ask(id, if paused { Wish::Pause } else { Wish::GoOn }),
    }
}

/// Stops the operation `id`. What it has done stays done. One that has ended is left as it is.
pub fn cancel(id: u64) {
    match running(id) {
        Some(operation) => operation.tell_it(|state| state.cancelled = true),
        None => operation_window::ask(id, Wish::Cancel),
    }
}

/// Gives `answer` to what is asked about another program's operation `id` under the number `question`, and with `for_all` to
/// everything that the same will be asked about. A question that has had its answer is left as it is.
pub fn answer(id: u64, question: u64, answer: Answer, for_all: bool) {
    operation_window::ask(id, Wish::Answer(question, answer, for_all));
}

/// An operation that the window hears of for as long as this is kept.
pub(super) struct Told(Arc<Running>);

impl Told {
    /// What the engine tells how it goes.
    pub(super) fn watch(&self) -> Box<dyn Watch> {
        Box::new(Listener(self.0.clone()))
    }

    /// Is given each window that Windows opens meanwhile, and says whether the engine asks there about an item that it is at.
    pub(super) fn asks(&self) -> impl Fn(Hwnd) -> bool + Send + use<> {
        let running = self.0.clone();
        move |window| {
            let mut state = lock(&running.state);
            if state.phase != Phase::Asking {
                return false;
            }
            if let What::Own(own) = &mut state.seen.what {
                own.asks_in = Some(window);
            }
            drop(state);
            tell(true);
            true
        }
    }
}

impl Drop for Told {
    fn drop(&mut self) {
        lock(&SHOWN).running.retain(|one| !Arc::ptr_eq(one, &self.0));
        tell(true);
    }
}

/// Takes note that the engine begins with `operation`. None when no window of Glint's shows it, so Windows' own does.
pub(super) fn begin(operation: Operation) -> Option<Told> {
    let mut shown = lock(&SHOWN);
    if !shown.shows {
        return None;
    }
    shown.next += 1;
    let running = Arc::new(Running::new(shown.next, operation));
    shown.running.push(running.clone());
    Some(Told(running))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::file_op::Confirmation;
    use crate::shell::imp;
    use crate::testing::Scratch;
    use std::sync::mpsc;

    fn back(name: &str, folder: &str) -> Back {
        Back {
            path: PathBuf::from(r"C:\from").join(name),
            folder: PathBuf::from(folder),
            name: name.into(),
        }
    }

    fn copying(name: &str) -> Operation {
        let sources = vec![PathBuf::from(r"C:\from").join(name)];
        Operation::of(&FileOp::Copy {
            sources,
            dest: r"D:\to".into(),
        })
        .expect("a copy is shown")
    }

    #[test]
    fn an_operation_says_what_is_done_to_what_and_where_to() {
        let paths = || vec![PathBuf::from(r"C:\a\one.txt"), PathBuf::from(r"C:\a\two.txt")];
        let delete = |how| FileOp::Delete {
            paths: paths(),
            how,
            confirm: Confirmation::Skip,
        };
        let one = Some("one.txt");
        for (op, doing, name, dest) in [
            (
                FileOp::Move {
                    sources: paths(),
                    dest: r"D:\to".into(),
                },
                Doing::Moving,
                one,
                Some(r"D:\to"),
            ),
            (delete(Deleting::ToRecycleBin), Doing::Recycling, one, None),
            (delete(Deleting::ToRecycleBinAlone), Doing::Recycling, one, None),
            (delete(Deleting::ForGood), Doing::Deleting, one, None),
            // In the Recycle Bin a file is called $R… and nothing that anybody knows.
            (FileOp::Purge { paths: paths() }, Doing::Deleting, None, None),
            (
                FileOp::CopyInto {
                    items: vec![back("one.txt", r"D:\to"), back("two.txt", r"D:\to")],
                },
                Doing::Copying,
                one,
                Some(r"D:\to"),
            ),
            (
                FileOp::MoveBack {
                    items: vec![back("one.txt", r"D:\to"), back("two.txt", r"D:\other")],
                },
                Doing::Moving,
                one,
                None,
            ),
        ] {
            let said = Own {
                doing,
                count: 2,
                name: name.map(str::to_owned),
                dest: dest.map(str::to_owned),
                asks_in: None,
            };
            assert_eq!(Operation::of(&op).map(|one| one.what), Some(What::Own(said)), "{op:?}");
        }
        let rename = FileOp::Rename {
            path: r"C:\a".into(),
            name: "b".into(),
        };
        assert_eq!(Operation::of(&rename), None);
    }

    #[test]
    fn the_pace_is_measured_once_a_second_and_goes_by_the_second_before_too() {
        let running = Running::new(1, copying("big.bin"));
        let mut state = lock(&running.state);
        let start = Instant::now();
        let mut at = |seconds: f64, done: u64| {
            let progress = Progress {
                points: (done, 1000),
                bytes: (done * 10, 10_000),
                items: (0, 1),
            };
            state.is_at(progress, start + Duration::from_secs_f64(seconds));
            (state.seen.speed, state.seen.left)
        };
        assert_eq!(at(0.0, 0), (0.0, None), "nothing is known yet");
        assert_eq!(at(0.5, 80), (0.0, None));
        assert_eq!(at(1.0, 100), (1000.0, Some(Duration::from_secs(9))));
        assert_eq!(at(1.9, 290), (1000.0, Some(Duration::from_secs(9))));
        // 300 points in the second before, 200 on the average of the two: 600 are left.
        assert_eq!(at(2.0, 400), (2000.0, Some(Duration::from_secs(3))));
        // It stands still.
        let (_, left) = at(4.0, 400);
        assert_eq!(left, Some(Duration::from_secs(6)));
    }

    #[test]
    fn what_is_deleted_has_no_speed() {
        let delete = FileOp::Purge {
            paths: vec![r"C:\$Recycle.Bin\$R1".into()],
        };
        let running = Running::new(1, Operation::of(&delete).expect("it is shown"));
        let mut state = lock(&running.state);
        let start = Instant::now();
        for second in 0..3 {
            let progress = Progress {
                points: (second, 10),
                bytes: (second * 1_000_000, 10_000_000),
                items: (second, 10),
            };
            state.is_at(progress, start + Duration::from_secs(second));
        }
        assert!(state.seen.speed.abs() < f64::EPSILON);
        assert_eq!(state.seen.left, Some(Duration::from_secs(8)));
    }

    #[test]
    fn a_paused_operation_waits_until_it_is_let_go_on_or_cancelled() {
        for cancels in [false, true] {
            let running = Arc::new(Running::new(1, copying("a.txt")));
            assert!(running.goes_on());
            lock(&running.state).paused = true;
            let (tell, told) = mpsc::channel();
            let waits = running.clone();
            let waiting = std::thread::spawn(move || tell.send(waits.goes_on()));
            let waits = told.recv_timeout(Duration::from_millis(200));
            assert_eq!(waits, Err(mpsc::RecvTimeoutError::Timeout));
            assert!(lock(&running.state).awake.is_none(), "the PC may sleep");
            running.tell_it(|state| {
                state.paused = cancels;
                state.cancelled = cancels;
            });
            assert_eq!(told.recv_timeout(Duration::from_secs(5)), Ok(!cancels));
            waiting.join().expect("it ends").expect("the test hears it");
        }
    }

    #[test]
    fn the_stage_is_what_matters_most_to_whoever_looks() {
        let running = Running::new(1, copying("a.txt"));
        let mut state = lock(&running.state);
        let mut told = |phase, paused, cancelled| {
            (state.phase, state.paused, state.cancelled) = (phase, paused, cancelled);
            state.told().stage
        };
        assert_eq!(told(Phase::Counting, false, false), Stage::Counting);
        assert_eq!(told(Phase::Working, false, false), Stage::Going);
        assert_eq!(told(Phase::Working, true, false), Stage::Paused);
        assert_eq!(told(Phase::Counting, true, false), Stage::Paused);
        // Paused or not, it waits for the answer.
        assert_eq!(told(Phase::Asking, true, false), Stage::Asking);
        assert_eq!(told(Phase::Working, true, true), Stage::Stopping);
    }

    /// An app that keeps what it is told of the operations. The tests of this process share it.
    fn hearing() -> &'static Mutex<Vec<Vec<Operation>>> {
        static HEARD: Mutex<Vec<Vec<Operation>>> = Mutex::new(Vec::new());
        let hear = |event| {
            if let Event::Operations(operations) = event {
                lock(&HEARD).push(operations);
            }
        };
        show_in(&AppHandle::new(hear, |_| (), |_| ()), true);
        &HEARD
    }

    /// The last that was told of the operation `id`, and whether it has gone since.
    fn last_of(id: u64, heard: &Mutex<Vec<Vec<Operation>>>) -> Option<(Operation, bool)> {
        let heard = lock(heard);
        let of = |all: &Vec<Operation>| all.iter().find(|one| one.id == id).cloned();
        let at = heard.iter().rposition(|all| of(all).is_some())?;
        Some((of(&heard[at])?, at + 1 < heard.len()))
    }

    #[test]
    fn an_operation_is_told_of_once_it_takes_longer_than_a_moment_and_until_it_ends() {
        let heard = hearing();
        let told = begin(copying("told.txt")).expect("there is a window");
        let id = told.0.id;
        let watch = told.watch();
        watch.enters(Phase::Counting);
        watch.is_at(Progress::default());
        watch.enters(Phase::Working);
        assert_eq!(last_of(id, heard), None, "most are over by then");

        let since = Instant::now().checked_sub(TOLD_AFTER).expect("the PC runs longer");
        lock(&told.0.state).began = Some(since);
        watch.comes_to("told.txt".into());
        watch.enters(Phase::Working);
        let (seen, gone) = last_of(id, heard).expect("it is told of");
        assert_eq!((seen.stage, gone), (Stage::Going, false));
        assert_eq!(seen.current.as_deref(), Some("told.txt"));

        pause(id, true);
        assert_eq!(last_of(id, heard).map(|(seen, _)| seen.stage), Some(Stage::Paused));
        pause(id, false);
        cancel(id);
        assert_eq!(last_of(id, heard).map(|(seen, _)| seen.stage), Some(Stage::Stopping));
        assert!(!watch.goes_on());
        drop(told);
        assert!(last_of(id, heard).is_some_and(|(_, gone)| gone));
        // Too late, which is nothing to say.
        cancel(id);
    }

    #[test]
    fn the_operations_of_other_programs_are_in_the_list_until_they_are_said_to_be_over() {
        let heard = hearing();
        let theirs = |id: u64, title: &str| Operation {
            id,
            what: What::Theirs(Theirs {
                program: None,
                called: "A program".into(),
                title: title.into(),
                time: String::new(),
                items: String::new(),
                question: None,
                window: Hwnd::from_raw(0x1234),
            }),
            stage: Stage::Going,
            progress: Progress::default(),
            current: None,
            speed: 0.0,
            left: None,
        };
        let (first, second) = (next_id(), next_id());
        assert!(first < second);
        let (window, other) = (Hwnd::from_raw(0x1234), Hwnd::from_raw(0x5678));
        theirs_are(other, vec![theirs(second, "Deleting 5 items")]);
        theirs_are(window, vec![theirs(first, "Copying 2 items")]);
        let ids = |all: Vec<Operation>| -> Vec<u64> { all.into_iter().map(|one| one.id).collect() };
        let ours = |ids: Vec<u64>| -> Vec<u64> { ids.into_iter().filter(|id| [first, second].contains(id)).collect() };
        assert_eq!(ours(ids(operations())), [first, second], "in the order they began");
        theirs_are(window, vec![theirs(first, "Copying 3 items")]);
        let last = last_of(first, heard).expect("it is told of").0;
        assert_eq!(last, theirs(first, "Copying 3 items"));
        theirs_are(window, Vec::new());
        assert!(last_of(first, heard).is_some_and(|(_, gone)| gone));
        assert_eq!(ours(ids(operations())), [second]);
        theirs_are(other, Vec::new());
        // Said of one that isn't there, which is nothing to tell.
        theirs_are(other, Vec::new());
    }

    #[test]
    fn the_engine_is_held_and_stopped_where_it_is() {
        const FILES: usize = 300;
        hearing();
        let dir = Scratch::new("held-and-stopped");
        let from = dir.path().join("from");
        std::fs::create_dir(&from).expect("a folder to copy");
        for number in 0..FILES {
            std::fs::write(from.join(format!("{number}.txt")), [b'g'; 2000]).expect("a file");
        }
        for cancels in [false, true] {
            let to = dir.path().join(if cancels { "stopped" } else { "held" });
            std::fs::create_dir(&to).expect("a folder to copy into");
            let copies = || std::fs::read_dir(to.join("from")).map_or(0, Iterator::count);
            let op = FileOp::Copy {
                sources: vec![from.clone()],
                dest: to.clone(),
            };
            let copying = std::thread::spawn(move || imp::file_op(0, op));
            let dest = into_text(&to);
            let id = loop {
                let running = lock(&SHOWN).running.clone();
                let here = |one: &&Arc<Running>| matches!(&lock(&one.state).seen.what, What::Own(own) if own.dest.as_deref() == Some(dest.as_str()));
                if let Some(running) = running.iter().find(here) {
                    break running.id;
                }
                assert!(!copying.is_finished(), "it was not held in time");
                std::thread::yield_now();
            };
            pause(id, true);
            // The file that it is at is copied first.
            std::thread::sleep(Duration::from_millis(200));
            let held_at = copies();
            assert!(held_at < FILES, "it was not held in time");
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(copies(), held_at);
            if cancels {
                cancel(id);
            } else {
                pause(id, false);
            }
            let performed = copying.join().expect("it ends").expect("the engine works");
            assert_eq!((performed.completed, performed.cancelled), (!cancels, cancels));
            assert_eq!(copies() == FILES, !cancels, "{} were copied", copies());
        }
    }
}
