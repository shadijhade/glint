//! Runs what the studio does on one thread, one piece at a time: a function goes on until it waits for something, and
//! only then another one does. So nothing finds a look halfway through a change, and nothing needs a lock.
//!
//! It is what the engine of a script does, and the studio was a script before it was this program: its pages still
//! reckon with exactly that. Nothing here knows of Glint: [`super::talk`] does.

use glint_model::calendar::civil_from_days;
use glint_model::num::saturating_i64;
use glint_win::time::local_time;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll, Wake, Waker};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The milliseconds of a day.
const DAY: i64 = 86_400_000;

/// Something that goes on by itself until it has ended.
type Work = Pin<Box<dyn Future<Output = ()>>>;

/// The numbers of the works that can go on, in the order in which they were woken.
type Ready = Arc<Mutex<VecDeque<u64>>>;

/// Wakes one work.
struct Woken {
    work: u64,
    ready: Ready,
}

impl Wake for Woken {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        if !ready.contains(&self.work) {
            ready.push_back(self.work);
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
    ready: Ready,
    /// Whom to wake when, by the milliseconds on the clock and a number that no other has.
    timers: RefCell<BTreeMap<(u64, u64), Waker>>,
    clock: RefCell<Clock>,
}

thread_local! {
    static RUNS: Runs = Runs {
        works: RefCell::default(),
        last: Cell::new(0),
        ready: Ready::default(),
        timers: RefCell::default(),
        clock: RefCell::new(Clock::Real { began: Instant::now() }),
    };
}

/// Begins `work`, which goes on whenever what it waits for is there. It has gone as far as it can by itself once
/// [`until_idle`] has returned.
pub fn spawn(work: impl Future<Output = ()> + 'static) {
    RUNS.with(|runs| {
        let number = runs.takes(Box::pin(work));
        runs.ready
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push_back(number);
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
        if work.as_mut().poll(&mut Context::from_waker(&waker)).is_pending() {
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
        let next = runs.ready.lock().unwrap_or_else(PoisonError::into_inner).pop_front();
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

/// Milliseconds since 1970, as the person's clock has them. It is for when something was.
#[must_use]
pub fn date() -> f64 {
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
    let is_real = RUNS.with(|runs| matches!(&*runs.clock.borrow(), Clock::Real { .. }));
    let date = saturating_i64(date());
    if is_real {
        let time = local_time(date).ok()?;
        return Some((usize::from(time.wMonth.checked_sub(1)?), time.wHour, time.wMinute));
    }
    let (_, month, _) = civil_from_days(date.div_euclid(DAY));
    let minute = date.rem_euclid(DAY) / 60_000;
    let [hour, minute] = [minute / 60, minute % 60].map(|number| u16::try_from(number).ok());
    Some((usize::try_from(month.checked_sub(1)?).ok()?, hour?, minute?))
}

/// From now on the clock of this thread is one that stands still until [`pass`] moves it, at `date` milliseconds since
/// 1970. Tests have it, so that nothing in them takes its time. It also forgets every work and timer there was.
pub fn stand_still(date: f64) {
    RUNS.with(|runs| {
        *runs.clock.borrow_mut() = Clock::Told { now: 0.0, date };
        runs.works.borrow_mut().clear();
        runs.timers.borrow_mut().clear();
        runs.ready.lock().unwrap_or_else(PoisonError::into_inner).clear();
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
    RUNS.with(|runs| !runs.ready.lock().unwrap_or_else(PoisonError::into_inner).is_empty())
}

/// A time as the timers are kept by it: whole microseconds.
fn micros_of(milliseconds: f64) -> u64 {
    glint_model::num::saturating_u64((milliseconds * 1000.0).ceil())
}

fn millis_of(micros: u64) -> f64 {
    glint_model::num::nearest_f64(micros) / 1000.0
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
