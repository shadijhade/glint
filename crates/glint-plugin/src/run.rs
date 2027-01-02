//! Runs what a plugin does on one thread, one piece at a time: a function goes on until it waits for something, and
//! only then another one does. So nothing finds a page halfway through a change, and nothing needs a lock. What takes long
//! and waits for nothing goes to another thread: [`super::threads`].
//!
//! It is what the engine of a script does, and Glint's plugins were scripts before they were programs: their pages still
//! reckon with exactly that. Nothing here knows of Glint: [`super::talk`] does.

use super::fault::{Done, Fault};
use glint_num::{nearest_f64, saturating_i64, saturating_u64};
use glint_win::time::{local_time, utc_time};
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Something that goes on by itself until it has ended.
type Work = Pin<Box<dyn Future<Output = ()>>>;

/// What tells the thread of the works that one of them can go on, while it waits for Glint.
type Bell = Box<dyn Fn() + Send>;

/// The works that can go on.
struct Ready {
    /// Their numbers, in the order in which they were woken.
    works: Mutex<VecDeque<u64>>,
    /// The thread that they go on in, and what is rung when another one has woken one of them.
    home: ThreadId,
    bell: Mutex<Option<Bell>>,
}

impl Ready {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            works: Mutex::default(),
            home: thread::current().id(),
            bell: Mutex::default(),
        })
    }

    fn works<Of>(&self, of: impl FnOnce(&mut VecDeque<u64>) -> Of) -> Of {
        of(&mut self.works.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Wakes one work.
struct Woken {
    work: u64,
    ready: Arc<Ready>,
}

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.ready.works(|works| {
            if !works.contains(&self.work) {
                works.push_back(self.work);
            }
        });
        if thread::current().id() != self.ready.home
            && let Some(rings) = &*self.ready.bell.lock().unwrap_or_else(PoisonError::into_inner)
        {
            rings();
        }
    }
}

/// What time it is: the real one, or the one that a test says.
enum Clock {
    Real { began: Instant },
    Told { now: f64, date: f64 },
}

/// All that runs on this thread.
struct Runs {
    /// The works that wait, by their numbers. One that goes on right now isn't among them.
    works: RefCell<BTreeMap<u64, Work>>,
    last: Cell<u64>,
    ready: Arc<Ready>,
    /// Whom to wake when, by the milliseconds on the clock and a number that no other has.
    timers: RefCell<BTreeMap<(u64, u64), Waker>>,
    clock: RefCell<Clock>,
}

thread_local! {
    static RUNS: Runs = Runs {
        works: RefCell::default(),
        last: Cell::new(0),
        ready: Ready::new(),
        timers: RefCell::default(),
        clock: RefCell::new(Clock::Real { began: Instant::now() }),
    };
}

/// Whether this thread is at its end, so that nothing goes on here any more.
pub(crate) fn has_ended() -> bool {
    RUNS.try_with(|_| ()).is_err()
}

/// From now on `bell` is rung whenever another thread has woken a work of this one.
pub fn ring(bell: impl Fn() + Send + 'static) {
    RUNS.with(|runs| *runs.ready.bell.lock().unwrap_or_else(PoisonError::into_inner) = Some(Box::new(bell)));
}

/// Whether other threads can wake the works of this one. In a test they can't: nobody would wait for them.
#[must_use]
pub fn has_bell() -> bool {
    RUNS.with(|runs| runs.ready.bell.lock().unwrap_or_else(PoisonError::into_inner).is_some())
}

/// Begins `work`, which goes on whenever what it waits for is there. It has gone as far as it can by itself once
/// [`until_idle`] has returned.
pub fn spawn(work: impl Future<Output = ()> + 'static) {
    RUNS.with(|runs| {
        let number = runs.takes(Box::pin(work));
        runs.ready.works(|works| works.push_back(number));
    });
}

/// The same, and `work` has gone on already as far as it can by itself when this returns: what it asks for first is asked
/// for before whoever began it does anything else.
pub fn spawn_at_once(work: impl Future<Output = ()> + 'static) {
    RUNS.with(|runs| {
        let number = runs.takes(Box::pin(work));
        runs.goes_on(number);
    });
}

impl Runs {
    /// Takes a new work. Its number.
    fn takes(&self, work: Work) -> u64 {
        let number = self.last.get() + 1;
        self.last.set(number);
        self.works.borrow_mut().insert(number, work);
        number
    }

    /// Has the work with this number go on, until it waits for something or has ended.
    fn goes_on(&self, number: u64) {
        // Taken out while it goes on: it may begin others, and wake itself.
        let Some(mut work) = self.works.borrow_mut().remove(&number) else {
            return;
        };
        let waker = Waker::from(Arc::new(Woken {
            work: number,
            ready: Arc::clone(&self.ready),
        }));
        let mut context = Context::from_waker(&waker);
        // One that has a fault ends, and the others go on. The fault is in the log by then: `start::run` has it told.
        let far = catch_unwind(AssertUnwindSafe(|| work.as_mut().poll(&mut context)));
        if matches!(far, Ok(Poll::Pending)) {
            self.works.borrow_mut().insert(number, work);
        }
    }
}

/// Has every work go on that can, until all of them wait for something or have ended.
pub fn until_idle() {
    while step() {}
}

/// Has the work go on that was woken first, until it waits for something or has ended. Whether there was one.
#[must_use]
pub fn step() -> bool {
    RUNS.with(|runs| {
        let next = runs.ready.works(VecDeque::pop_front);
        if let Some(number) = next {
            runs.goes_on(number);
        }
        next.is_some()
    })
}

/// How many works have not ended yet.
#[must_use]
pub fn running() -> usize {
    RUNS.with(|runs| runs.works.borrow().len())
}

/// Milliseconds on a clock that only goes forward, from some beginning on. It is for how long something took.
#[must_use]
pub fn now() -> f64 {
    RUNS.with(|runs| match &*runs.clock.borrow() {
        Clock::Real { began } => began.elapsed().as_secs_f64() * 1000.0,
        Clock::Told { now, .. } => *now,
    })
}

/// What is always the same on a thread though its clock goes on: in a comparison, and in what is done for a test.
#[derive(Clone, Copy)]
pub(crate) struct Fixed {
    date: Option<f64>,
    /// Whether the clock stands still of the thread that this one works for.
    is_still: bool,
}

thread_local! {
    static FIXED: Cell<Fixed> = const {
        Cell::new(Fixed {
            date: None,
            is_still: false,
        })
    };
}

/// What is to be fixed on another thread that works for this one.
pub(crate) fn fixed() -> Fixed {
    let is_still = stands_still();
    Fixed {
        date: if is_still { Some(date()) } else { FIXED.get().date },
        is_still,
    }
}

/// Has the same be fixed here as on the thread that this one works for. Gives what was before.
pub(crate) fn fix(fixed: Fixed) -> Fixed {
    FIXED.replace(fixed)
}

/// From now on it is always this [`date`], while the clock goes on, and what nobody can foresee is always the same. Two programs
/// that are compared write the same then.
#[cfg(feature = "test-support")]
pub fn is_always(date: f64) {
    FIXED.set(Fixed {
        date: Some(date),
        ..FIXED.get()
    });
}

/// Bytes that nobody can foresee. In a test and in a comparison they are always the same.
///
/// # Errors
///
/// When Windows has none.
pub fn unforeseen<const COUNT: usize>() -> Done<[u8; COUNT]> {
    if stands_still() || FIXED.get().date.is_some() {
        return Ok([b'A'; COUNT]);
    }
    let bytes = glint_win::security::cryptography::random();
    bytes.map_err(|error| Fault::broken(error.to_string()))
}

/// Milliseconds since 1970, as the person's clock has them. It is for when something was.
#[must_use]
pub fn date() -> f64 {
    if let Some(date) = FIXED.get().date {
        return date;
    }
    RUNS.with(|runs| match &*runs.clock.borrow() {
        Clock::Real { .. } => SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |since| since.as_secs_f64() * 1000.0)
            .floor(),
        Clock::Told { now, date } => (date + now).floor(),
    })
}

/// The month from 0 on, the hour and the minute that it is for the person. By a clock that stands still they are those
/// of Greenwich, wherever the PC is.
#[must_use]
pub fn local() -> Option<(usize, u16, u16)> {
    let date = saturating_i64(date());
    let time = if stands_still() {
        utc_time(date)
    } else {
        local_time(date)
    }
    .ok()?;
    Some((usize::from(time.wMonth.checked_sub(1)?), time.wHour, time.wMinute))
}

/// Whether the clock is one that stands still, as [tests](stand_still) have it.
pub(crate) fn stands_still() -> bool {
    FIXED.get().is_still || RUNS.with(|runs| matches!(&*runs.clock.borrow(), Clock::Told { .. }))
}

/// From now on the clock of this thread is one that stands still until [`pass`] moves it, at `date` milliseconds since
/// 1970. Tests have it, so that nothing in them takes its time. It also forgets every work and timer there was.
pub fn stand_still(date: f64) {
    RUNS.with(|runs| {
        *runs.clock.borrow_mut() = Clock::Told { now: 0.0, date };
        // What goes with one of them can begin another, as what ends a program does.
        while !runs.works.borrow().is_empty() {
            let works = runs.works.take();
            drop(works);
        }
        runs.timers.borrow_mut().clear();
        runs.ready.works(VecDeque::clear);
    });
}

/// Moves a clock that stands still by `milliseconds`, and has all go on that waited for a time within them, each when
/// it is due.
pub fn pass(milliseconds: f64) {
    let end = now() + milliseconds;
    until_idle();
    while let Some(due) = next_due().filter(|due| *due <= end) {
        tell_time(due.max(now()));
        wake_due();
        until_idle();
    }
    tell_time(end);
    until_idle();
}

/// Moves a clock that stands still on to the next time that somebody waits for, unless that is after `end`, and wakes
/// that one alone: of two that wait for the same time, the one that has waited longer. Whether there was one.
#[must_use]
pub fn wake_next(end: f64) -> bool {
    let Some(due) = next_due().filter(|due| *due <= end) else {
        return false;
    };
    tell_time(due.max(now()));
    let first = RUNS.with(|runs| runs.timers.borrow_mut().pop_first());
    if let Some((_, waker)) = first {
        waker.wake();
    }
    true
}

fn tell_time(to: f64) {
    RUNS.with(|runs| {
        if let Clock::Told { now, .. } = &mut *runs.clock.borrow_mut() {
            *now = to;
        }
    });
}

/// Wakes whoever waited for a time that has come.
pub fn wake_due() {
    let now = micros_of(now());
    RUNS.with(|runs| {
        let mut timers = runs.timers.borrow_mut();
        let later = timers.split_off(&(now + 1, 0));
        let due = std::mem::replace(&mut *timers, later);
        drop(timers);
        for waker in due.into_values() {
            waker.wake();
        }
    });
}

/// When somebody who waits for a time has to be woken next, by the clock of [`now`]. `None` when nobody does.
fn next_due() -> Option<f64> {
    RUNS.with(|runs| runs.timers.borrow().keys().next().map(|(due, _)| millis_of(*due)))
}

/// How long it is until then.
#[must_use]
pub fn until_due() -> Option<Duration> {
    let now = now();
    next_due().map(|due| Duration::from_secs_f64((due - now).max(0.0) / 1000.0))
}

/// Whether anything can go on right now.
#[must_use]
pub fn is_ready() -> bool {
    RUNS.with(|runs| runs.ready.works(|works| !works.is_empty()))
}

/// A time as the timers are kept by it: whole microseconds.
fn micros_of(milliseconds: f64) -> u64 {
    saturating_u64((milliseconds * 1000.0).ceil())
}

fn millis_of(micros: u64) -> f64 {
    nearest_f64(micros) / 1000.0
}

/// Waits for `milliseconds`.
#[must_use]
pub fn sleep(milliseconds: f64) -> Sleep {
    Sleep {
        due: micros_of(now() + milliseconds.max(0.0)),
        key: None,
    }
}

/// What [`sleep`] gives.
pub struct Sleep {
    due: u64,
    key: Option<(u64, u64)>,
}

impl Future for Sleep {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        if micros_of(now()) >= self.due {
            self.forget();
            return Poll::Ready(());
        }
        RUNS.with(|runs| {
            let key = self.key.unwrap_or_else(|| {
                let number = runs.last.get() + 1;
                runs.last.set(number);
                (self.due, number)
            });
            self.key = Some(key);
            runs.timers.borrow_mut().insert(key, context.waker().clone());
        });
        Poll::Pending
    }
}

impl Sleep {
    fn forget(&mut self) {
        if let Some(key) = self.key.take() {
            // At the end of the thread all that runs goes, and this with it: then there is nothing to forget.
            let _ = RUNS.try_with(|runs| runs.timers.borrow_mut().remove(&key));
        }
    }
}

impl Drop for Sleep {
    fn drop(&mut self) {
        self.forget();
    }
}

/// Lets everything else go on that can, and whatever has come from Glint meanwhile, before the work that waits for
/// this does.
#[must_use]
pub fn pause() -> Pause {
    Pause { is_done: false }
}

/// What [`pause`] gives.
pub struct Pause {
    is_done: bool,
}

impl Future for Pause {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        if self.is_done {
            return Poll::Ready(());
        }
        self.is_done = true;
        context.waker().wake_by_ref();
        Poll::Pending
    }
}

/// Something that is there at some time, for whoever waits for it: one side [`Later::give`]s it, the other waits.
pub struct Later<T> {
    held: Rc<Held<T>>,
}

struct Held<T> {
    value: RefCell<Option<T>>,
    waits: RefCell<Vec<Waker>>,
}

impl<T> Clone for Later<T> {
    fn clone(&self) -> Self {
        Self {
            held: Rc::clone(&self.held),
        }
    }
}

impl<T> Default for Later<T> {
    fn default() -> Self {
        Self {
            held: Rc::new(Held {
                value: RefCell::new(None),
                waits: RefCell::default(),
            }),
        }
    }
}

impl<T> Later<T> {
    /// One that nobody has given anything yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// From now on `value` is there. What was there before is gone.
    pub fn give(&self, value: T) {
        *self.held.value.borrow_mut() = Some(value);
        self.wake();
    }

    /// Whether something is there.
    #[must_use]
    pub fn is_there(&self) -> bool {
        self.held.value.borrow().is_some()
    }

    /// Wakes those who wait, though nothing is there: they look whether they still have to.
    pub fn wake(&self) {
        for waker in self.held.waits.take() {
            waker.wake();
        }
    }

    /// Looks whether it is there, and has the work of `context` woken when it comes if it isn't.
    pub fn poll_taken(&self, context: &mut Context<'_>) -> Poll<T> {
        if let Some(value) = self.held.value.borrow_mut().take() {
            return Poll::Ready(value);
        }
        self.held.waits.borrow_mut().push(context.waker().clone());
        Poll::Pending
    }
}

impl<T: Clone> Later<T> {
    /// Waits until it is there, and leaves it there for the others who wait.
    pub async fn seen(&self) -> T {
        std::future::poll_fn(|context| {
            if let Some(value) = &*self.held.value.borrow() {
                return Poll::Ready(value.clone());
            }
            self.held.waits.borrow_mut().push(context.waker().clone());
            Poll::Pending
        })
        .await
    }
}

impl<T> Future for Later<T> {
    type Output = T;

    /// Waits until it is there, and takes it.
    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<T> {
        self.poll_taken(context)
    }
}

/// A work that several wait for. It goes on for as long as one of them does: when nobody waits any more, it is given up.
pub struct Shared<T> {
    ends: Later<T>,
    waiting: Rc<Waiting>,
}

/// Who waits for a work.
#[derive(Default)]
struct Waiting {
    count: Cell<usize>,
    /// Is there once nobody does any more.
    nobody: Later<()>,
}

/// One who waits, until this is dropped.
struct Waits(Rc<Waiting>);

impl Drop for Waits {
    fn drop(&mut self) {
        let left = self.0.count.get() - 1;
        self.0.count.set(left);
        if left == 0 {
            self.0.nobody.give(());
        }
    }
}

impl<T> Clone for Shared<T> {
    fn clone(&self) -> Self {
        Self {
            ends: self.ends.clone(),
            waiting: Rc::clone(&self.waiting),
        }
    }
}

impl<T: Clone + 'static> Shared<T> {
    /// Begins `work`. It belongs to none of those who wait, so that what stops one of them doesn't stop it.
    #[must_use]
    pub fn begin(work: impl Future<Output = T> + 'static) -> Self {
        let begun = Self {
            ends: Later::new(),
            waiting: Rc::default(),
        };
        let (ends, waiting) = (begun.ends.clone(), Rc::clone(&begun.waiting));
        spawn(async move {
            let nobody = async {
                waiting.nobody.seen().await;
                None
            };
            if let Some(end) = first_of(async { Some(work.await) }, nobody).await {
                ends.give(end);
            }
        });
        begun
    }

    /// Whether the work has ended.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        self.ends.is_there()
    }

    /// Whether it goes on, and ends sometime.
    #[must_use]
    pub fn goes_on(&self) -> bool {
        !self.has_ended() && !self.waiting.nobody.is_there()
    }

    /// Waits for the end of the work. One that was given up has none.
    pub fn seen(&self) -> impl Future<Output = T> + use<T> {
        // From here on somebody waits, and not only from the first look on.
        self.waiting.count.set(self.waiting.count.get() + 1);
        let (ends, waits) = (self.ends.clone(), Waits(Rc::clone(&self.waiting)));
        async move {
            let end = ends.seen().await;
            drop(waits);
            end
        }
    }
}

/// Lets one after another do something: who asks for a turn gets it once all who asked before have ended theirs.
#[derive(Default)]
pub struct Turns {
    /// The end of the last turn that was asked for.
    last: RefCell<Option<Later<()>>>,
}

/// A turn. It ends when this is dropped.
pub struct Turn {
    ends: Later<()>,
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.ends.give(());
    }
}

impl Turns {
    /// Waits for the turn.
    pub async fn turn(&self) -> Turn {
        let ends = Later::new();
        let before = self.last.replace(Some(ends.clone()));
        if let Some(before) = before {
            before.seen().await;
        }
        Turn { ends }
    }

    /// Whether anybody has a turn or waits for one.
    #[must_use]
    pub fn is_taken(&self) -> bool {
        self.last.borrow().as_ref().is_some_and(|last| !last.is_there())
    }
}

/// Waits for all of `works`, which go on side by side, and gives what each has come to, in their order.
pub async fn all<T>(works: Vec<Pin<Box<dyn Future<Output = T> + '_>>>) -> Vec<T> {
    let mut works: Vec<Option<Pin<Box<dyn Future<Output = T> + '_>>>> = works.into_iter().map(Some).collect();
    let mut ends: Vec<Option<T>> = works.iter().map(|_| None).collect();
    std::future::poll_fn(move |context| {
        for (work, end) in works.iter_mut().zip(&mut ends) {
            if let Some(going) = work
                && let Poll::Ready(value) = going.as_mut().poll(context)
            {
                *end = Some(value);
                *work = None;
            }
        }
        if works.iter().all(Option::is_none) {
            Poll::Ready(ends.iter_mut().filter_map(Option::take).collect())
        } else {
            Poll::Pending
        }
    })
    .await
}

/// Does `work` for each of `items`, with as many as `at_once` under way at a time, and gives what each has come to, in their
/// order. It is for what waits for Glint most of the time, as reading many files does.
pub async fn each<I, T, F>(items: Vec<I>, at_once: usize, work: impl Fn(usize, I) -> F) -> Vec<T>
where
    F: Future<Output = T>,
{
    let count = items.len();
    let left = RefCell::new(items.into_iter().enumerate());
    let ends: RefCell<Vec<Option<T>>> = RefCell::new((0..count).map(|_| None).collect());
    let goes = || async {
        loop {
            let next = left.borrow_mut().next();
            let Some((number, item)) = next else { return };
            let end = work(number, item).await;
            ends.borrow_mut()[number] = Some(end);
        }
    };
    let works = (0..at_once.clamp(1, count.max(1))).map(|_| Box::pin(goes()) as Pin<Box<dyn Future<Output = ()>>>);
    all(works.collect()).await;
    ends.into_inner().into_iter().flatten().collect()
}

/// Waits for both `first` and `second`, which go on side by side.
pub async fn both<A, B>(first: impl Future<Output = A>, second: impl Future<Output = B>) -> (A, B) {
    let mut first = Box::pin(first);
    let mut second = Box::pin(second);
    let (mut a, mut b) = (None, None);
    std::future::poll_fn(move |context| {
        if a.is_none()
            && let Poll::Ready(value) = first.as_mut().poll(context)
        {
            a = Some(value);
        }
        if b.is_none()
            && let Poll::Ready(value) = second.as_mut().poll(context)
        {
            b = Some(value);
        }
        if a.is_some() && b.is_some() {
            match (a.take(), b.take()) {
                (Some(a), Some(b)) => Poll::Ready((a, b)),
                _ => Poll::Pending,
            }
        } else {
            Poll::Pending
        }
    })
    .await
}

/// What a fault in the code says that ended something halfway, as whatever has caught it got it.
#[must_use]
pub fn words_of(panic: &(dyn Any + Send)) -> String {
    let words = panic.downcast_ref::<&str>().map(|words| (*words).to_owned());
    words
        .or_else(|| panic.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "a fault without words".to_owned())
}

/// Waits for `work`, or for the fault in the code that ends it halfway: what that says is the error then.
///
/// # Errors
///
/// What the fault says.
pub async fn caught<T>(work: impl Future<Output = T>) -> Result<T, String> {
    let mut work = Box::pin(work);
    std::future::poll_fn(
        move |context| match catch_unwind(AssertUnwindSafe(|| work.as_mut().poll(context))) {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(value)) => Poll::Ready(Ok(value)),
            Err(panic) => Poll::Ready(Err(words_of(&*panic))),
        },
    )
    .await
}

/// Waits for the first of `first` and `second` to end, and gives up the other.
pub async fn first_of<T>(first: impl Future<Output = T>, second: impl Future<Output = T>) -> T {
    let mut first = Box::pin(first);
    let mut second = Box::pin(second);
    std::future::poll_fn(move |context| {
        if let Poll::Ready(value) = first.as_mut().poll(context) {
            return Poll::Ready(value);
        }
        second.as_mut().poll(context)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn works_go_on_in_turn_and_wait_for_their_time() {
        stand_still(1_000.0);
        let said = Rc::new(RefCell::new(Vec::new()));
        for (name, waits) in [("late", 30.0), ("early", 10.0), ("at once", 0.0)] {
            let said = Rc::clone(&said);
            spawn(async move {
                sleep(waits).await;
                said.borrow_mut().push((name, now()));
            });
        }
        until_idle();
        assert_eq!(*said.borrow(), [("at once", 0.0)]);
        assert_eq!(until_due(), Some(Duration::from_millis(10)));
        pass(20.0);
        assert_eq!(*said.borrow(), [("at once", 0.0), ("early", 10.0)]);
        pass(20.0);
        assert_eq!(said.borrow().last(), Some(&("late", 30.0)));
        assert_eq!((running(), until_due(), date()), (0, None, 1_040.0));
    }

    #[test]
    fn one_has_its_turn_after_another_and_all_are_waited_for() {
        stand_still(0.0);
        let turns = Rc::new(Turns::default());
        let said = Rc::new(RefCell::new(Vec::new()));
        for (name, takes) in [("first", 20.0), ("second", 5.0), ("third", 1.0)] {
            let (turns, said) = (Rc::clone(&turns), Rc::clone(&said));
            spawn(async move {
                let _turn = turns.turn().await;
                sleep(takes).await;
                said.borrow_mut().push(name);
            });
        }
        pass(21.0);
        assert_eq!(*said.borrow(), ["first"]);
        assert!(turns.is_taken());
        pass(10.0);
        assert_eq!(*said.borrow(), ["first", "second", "third"]);
        assert!(!turns.is_taken());

        let ends = Rc::new(RefCell::new(None));
        let got = Rc::clone(&ends);
        spawn(async move {
            let slow = async {
                sleep(9.0).await;
                1
            };
            let fast = async { 2 };
            let (a, b) = both(slow, fast).await;
            let rest = all(vec![Box::pin(async { 3 }), Box::pin(async { 4 })]).await;
            let first = first_of(
                async {
                    sleep(50.0).await;
                    5
                },
                async {
                    pause().await;
                    6
                },
            )
            .await;
            *got.borrow_mut() = Some((a, b, rest, first));
        });
        pass(10.0);
        assert_eq!(*ends.borrow(), Some((1, 2, vec![3, 4], 6)));
    }

    #[test]
    fn a_work_goes_on_for_as_long_as_somebody_waits_for_it() {
        stand_still(0.0);
        let steps = Rc::new(Cell::new(0));
        let counts = Rc::clone(&steps);
        let begin = move || {
            let counts = Rc::clone(&counts);
            Shared::begin(async move {
                for _ in 0..10 {
                    sleep(10.0).await;
                    counts.set(counts.get() + 1);
                }
                counts.get()
            })
        };
        let said = Rc::new(RefCell::new(Vec::new()));
        // One who waits for the end of it, unless that takes longer than `patience`.
        let waits = |work: &Shared<i32>, patience: f64| {
            let (said, seen) = (Rc::clone(&said), work.seen());
            spawn(async move {
                let late = async {
                    sleep(patience).await;
                    -1
                };
                let end = first_of(seen, late).await;
                said.borrow_mut().push((end, now()));
            });
        };
        let work = begin();
        waits(&work, 35.0);
        waits(&work, 500.0);
        pass(50.0);
        assert!(work.goes_on() && !work.has_ended());
        pass(100.0);
        assert_eq!(*said.borrow(), [(-1, 35.0), (10, 100.0)]);
        assert!(work.has_ended() && !work.goes_on());
        waits(&work, 500.0);
        until_idle();
        assert_eq!(said.borrow().last(), Some(&(10, 150.0)));

        // Nobody waits for the end of the next one.
        let work = begin();
        waits(&work, 25.0);
        pass(200.0);
        assert!(!work.goes_on() && !work.has_ended());
        assert_eq!((steps.get(), running()), (12, 0));
    }

    #[test]
    fn several_of_many_are_under_way_at_a_time_and_end_in_their_order() {
        stand_still(0.0);
        let (most, now) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let ends = Rc::new(RefCell::new(Vec::new()));
        let (sees, counts, gives) = (Rc::clone(&most), Rc::clone(&now), Rc::clone(&ends));
        spawn(async move {
            // The first ones take longest.
            let all = each((0..10).rev().collect(), 3, |number, takes: u32| {
                let (sees, counts) = (Rc::clone(&sees), Rc::clone(&counts));
                async move {
                    counts.set(counts.get() + 1);
                    sees.set(sees.get().max(counts.get()));
                    sleep(f64::from(takes)).await;
                    counts.set(counts.get() - 1);
                    (number, takes)
                }
            });
            *gives.borrow_mut() = all.await;
            assert_eq!(each(Vec::<u32>::new(), 3, |_, _| async {}).await, []);
        });
        pass(100.0);
        assert_eq!(*ends.borrow(), (0..10).zip((0..10).rev()).collect::<Vec<_>>());
        assert_eq!((most.get(), now.get(), running()), (3, 0, 0));
    }

    #[test]
    fn a_fault_ends_the_work_that_has_it_and_no_other() {
        stand_still(0.0);
        let said = Rc::new(RefCell::new(Vec::new()));
        for name in ["broken", "whole"] {
            let said = Rc::clone(&said);
            spawn(async move {
                let work = async {
                    sleep(5.0).await;
                    assert_ne!(name, "broken", "it is {name}");
                    7
                };
                let end = caught(work).await;
                said.borrow_mut()
                    .push((name, end.map_err(|why| why.contains("it is broken"))));
            });
        }
        spawn(async { panic!("nobody catches it") });
        pass(5.0);
        assert_eq!(*said.borrow(), [("broken", Err(true)), ("whole", Ok(7))]);
        assert_eq!(running(), 0);
    }

    #[test]
    fn another_thread_wakes_a_work_and_rings_for_it() {
        stand_still(0.0);
        let (rings, rung) = std::sync::mpsc::channel();
        ring(move || rings.send(()).expect("somebody waits"));
        let (slot, is_there) = (Arc::new(Mutex::new(None::<Waker>)), Arc::new(Mutex::new(false)));
        let (waits, comes) = (Arc::clone(&slot), Arc::clone(&is_there));
        let ended = Rc::new(Cell::new(false));
        let ends = Rc::clone(&ended);
        spawn(async move {
            std::future::poll_fn(|context| {
                *waits.lock().expect("a lock") = Some(context.waker().clone());
                let is_there = *comes.lock().expect("a lock");
                if is_there { Poll::Ready(()) } else { Poll::Pending }
            })
            .await;
            ends.set(true);
        });
        until_idle();
        let other = thread::spawn(move || {
            *is_there.lock().expect("a lock") = true;
            let waker = slot.lock().expect("a lock").take();
            waker.expect("somebody waits").wake();
        });
        rung.recv_timeout(Duration::from_secs(20)).expect("it is rung");
        other.join().expect("it ends");
        until_idle();
        assert!(ended.get());
    }

    #[test]
    fn what_comes_later_is_taken_by_who_waits_for_it() {
        stand_still(0.0);
        let later = Later::new();
        let heard = Rc::new(Cell::new(0));
        let (waits, takes) = (later.clone(), Rc::clone(&heard));
        spawn(async move { takes.set(waits.await) });
        until_idle();
        assert_eq!((heard.get(), later.is_there()), (0, false));
        later.give(7);
        until_idle();
        assert_eq!((heard.get(), later.is_there(), is_ready()), (7, false, false));
    }
}
