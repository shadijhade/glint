//! Work that takes long, such as making sense of a large file, on threads of its own: the plugin's pages go on meanwhile,
//! and two files are read at once. What waits for nothing is done [`elsewhere`]. What needs something of Glint on its way,
//! such as the next part of a file, is done [`apart`]: it has the plugin's own thread ask for that.

use super::fault::{Done, Fault};
use super::now::{self, App};
use super::run;
use super::words::{self, Languages};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::task::{Poll, Waker};
use std::thread;

/// The most threads: what comes of the work has to fit into the memory too.
const MOST: usize = 8;

/// The most bytes of a thread's stack: what is nested deeply is read in as many steps into one another. It takes no memory
/// before that is needed.
const STACK: usize = 32 << 20;

type Job = Box<dyn FnOnce() + Send>;

/// The threads, which wait for what there is to do.
struct Pool {
    jobs: Mutex<Jobs>,
    comes: Condvar,
}

#[derive(Default)]
struct Jobs {
    waiting: VecDeque<Job>,
    /// How many threads there are, and how many of them have nothing to do.
    count: usize,
    idle: usize,
}

static POOL: OnceLock<Pool> = OnceLock::new();

thread_local! {
    /// Whether somebody waits still for what this thread does.
    static WANTED: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
    /// The plugin's own thread, for the work that this one does right now.
    static HERE: RefCell<Option<Home>> = const { RefCell::new(None) };
    /// For each work that other threads do for this one, whether it goes on right now.
    static WORKS: RefCell<Vec<Arc<AtomicBool>>> = const { RefCell::new(Vec::new()) };
}

/// Whether another thread does something for this one that goes on right now. One that waits for an answer of Glint's
/// doesn't.
#[must_use]
pub fn is_busy() -> bool {
    WORKS.with(|works| works.borrow().iter().any(|goes_on| goes_on.load(Ordering::SeqCst)))
}

/// A work is among those that other threads do for this one, until nobody has this any more.
struct Listed(Arc<AtomicBool>);

impl Listed {
    fn new(goes_on: Arc<AtomicBool>) -> Self {
        WORKS.with(|works| works.borrow_mut().push(Arc::clone(&goes_on)));
        Self(goes_on)
    }
}

impl Drop for Listed {
    fn drop(&mut self) {
        // At the end of the thread there is nothing left to be listed in.
        let _ = WORKS.try_with(|works| works.borrow_mut().retain(|work| !Arc::ptr_eq(work, &self.0)));
    }
}

impl Pool {
    fn jobs(&self) -> MutexGuard<'_, Jobs> {
        self.jobs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has one of the threads do the `job`, a new one if all of them have something to do.
    ///
    /// # Panics
    ///
    /// When there is none yet, and Windows gives none: nobody would do the job.
    fn does(&'static self, job: Job) {
        let most = thread::available_parallelism().map_or(1, usize::from).min(MOST);
        let mut jobs = self.jobs();
        jobs.waiting.push_back(job);
        if jobs.idle >= jobs.waiting.len() || jobs.count >= most {
            self.comes.notify_one();
            return;
        }
        match thread::Builder::new().stack_size(STACK).spawn(move || self.works()) {
            Ok(_) => jobs.count += 1,
            // Those that there are do it later.
            Err(fault) => assert!(jobs.count > 0, "Windows gives the plugin no thread: {fault}"),
        }
    }

    fn works(&self) -> ! {
        loop {
            let mut jobs = self.jobs();
            let job = loop {
                if let Some(job) = jobs.waiting.pop_front() {
                    break job;
                }
                jobs.idle += 1;
                jobs = self.comes.wait(jobs).unwrap_or_else(PoisonError::into_inner);
                jobs.idle -= 1;
            };
            drop(jobs);
            job();
        }
    }
}

/// What has come of the work, and whom to wake for it.
struct Slot<T> {
    end: Option<Result<T, String>>,
    waits: Option<Waker>,
}

/// Says to the thread that does the work that nobody waits for it any more.
struct Wanted(Arc<AtomicBool>);

impl Drop for Wanted {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

/// Whether somebody waits still for what this thread does [`elsewhere`]. A long calculation can look at it now and then,
/// and end early.
#[must_use]
pub fn is_wanted() -> bool {
    WANTED.with(|wanted| {
        let wanted = wanted.borrow();
        wanted.as_ref().is_none_or(|wanted| wanted.load(Ordering::Relaxed))
    })
}

/// What a thread has to know to speak as the plugin does.
fn speaks(app: Arc<App>, languages: Languages) {
    now::set_app(app);
    words::speak(languages);
}

/// Does `work` on another thread while this one goes on, and gives what comes of it. Where nothing can wake this one, it is
/// done here.
///
/// # Errors
///
/// [`Fault::Stopped`] when nobody waits any more for the call that this is for, and [`Fault::Broken`] for a fault in the
/// work.
pub async fn elsewhere<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Done<T> {
    now::check()?;
    if !run::has_bell() {
        return Ok(work());
    }
    does(Arc::new(AtomicBool::new(true)), work).await
}

/// Has one of the threads do `work`, which says with `goes_on` whether it does so right now.
async fn does<T: Send + 'static>(goes_on: Arc<AtomicBool>, work: impl FnOnce() -> T + Send + 'static) -> Done<T> {
    let _listed = Listed::new(goes_on);
    let slot = Arc::new(Mutex::new(Slot { end: None, waits: None }));
    let wanted = Wanted(Arc::new(AtomicBool::new(true)));
    let (gives, is_wanted) = (Arc::clone(&slot), Arc::clone(&wanted.0));
    let (app, languages, fixed) = (now::app(), words::languages(), run::fixed());
    let job = move || {
        if !is_wanted.load(Ordering::Relaxed) {
            return;
        }
        speaks(app, languages);
        // It can be this same thread, whose clock goes on then as it did.
        let own = run::fix(fixed);
        WANTED.with(|wanted| *wanted.borrow_mut() = Some(is_wanted));
        let end = catch_unwind(AssertUnwindSafe(work)).map_err(|panic| run::words_of(&*panic));
        run::fix(own);
        WANTED.with(|wanted| *wanted.borrow_mut() = None);
        let mut slot = gives.lock().unwrap_or_else(PoisonError::into_inner);
        slot.end = Some(end);
        if let Some(waits) = slot.waits.take() {
            waits.wake();
        }
    };
    let pool = POOL.get_or_init(|| Pool {
        jobs: Mutex::default(),
        comes: Condvar::new(),
    });
    pool.does(Box::new(job));
    let comes = std::future::poll_fn(|context| {
        let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(end) = slot.end.take() {
            return Poll::Ready(Some(end));
        }
        slot.waits = Some(context.waker().clone());
        Poll::Pending
    });
    let end = match now::signal() {
        Some(signal) => {
            let stopped = async {
                signal.stopped().await;
                None
            };
            run::first_of(comes, stopped).await
        }
        None => comes.await,
    };
    match end {
        Some(Ok(value)) => Ok(value),
        Some(Err(why)) => Err(Fault::Broken(why)),
        None => Err(Fault::Stopped),
    }
}

/// Something that the plugin's own thread does for a work on another one.
type Errand = Box<dyn FnOnce() -> Pin<Box<dyn Future<Output = ()>>> + Send>;

/// What a work and the plugin's own thread have between them.
struct Between {
    held: Mutex<Held>,
    /// Wakes the work once something has come that it waits for.
    comes: Condvar,
    goes_on: Arc<AtomicBool>,
}

#[derive(Default)]
struct Held {
    errands: VecDeque<Errand>,
    /// How far the work is: so much of so much.
    far: Option<(f64, f64)>,
    /// Whom to wake for these two.
    waits: Option<Waker>,
    /// The number of the last errand, and of the one that the work waits for.
    last: u64,
    wanted: Option<u64>,
    is_over: bool,
}

impl Between {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The plugin's own thread, for a work that is done [`apart`] from it. Only there Glint can be asked for something.
#[derive(Clone)]
pub struct Home(Arc<Between>);

/// The plugin's own thread, for the work that this one does [`apart`] from it right now. What is deep in such a work needn't be
/// handed it by everything above.
///
/// # Errors
///
/// A fault in the code, when this thread does no such work.
pub fn here() -> Done<Home> {
    let here = HERE.with(|here| here.borrow().clone());
    here.ok_or_else(|| Fault::broken("Only a work apart from the plugin's own thread has it do something"))
}

/// Has [`here`] say where the plugin's own thread is, for as long as there is this.
struct Here;

impl Here {
    fn is(home: Home) -> Self {
        HERE.with(|here| *here.borrow_mut() = Some(home));
        Self
    }
}

impl Drop for Here {
    fn drop(&mut self) {
        HERE.with(|here| *here.borrow_mut() = None);
    }
}

/// Something that the plugin's own thread was asked for.
pub struct Coming<T> {
    between: Arc<Between>,
    number: u64,
    end: Arc<Mutex<Option<Done<T>>>>,
}

impl<T> Coming<T> {
    /// Waits for it.
    ///
    /// # Errors
    ///
    /// Why it doesn't come, which is [`Fault::Stopped`] when nobody wants anything of the work any more.
    pub fn wait(self) -> Done<T> {
        let Self { between, number, end } = self;
        let mut held = between.held();
        loop {
            if let Some(end) = end.lock().unwrap_or_else(PoisonError::into_inner).take() {
                return end;
            }
            if held.is_over {
                return Err(Fault::Stopped);
            }
            held.wanted = Some(number);
            between.goes_on.store(false, Ordering::SeqCst);
            held = between.comes.wait(held).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Home {
    /// Has the plugin's own thread do `work`, while this one goes on.
    pub fn begins<T, F>(&self, work: impl FnOnce() -> F + Send + 'static) -> Coming<T>
    where
        T: Send + 'static,
        F: Future<Output = Done<T>> + 'static,
    {
        let end = Arc::new(Mutex::new(None));
        let mut held = self.0.held();
        held.last += 1;
        let number = held.last;
        let (between, gives) = (Arc::clone(&self.0), Arc::clone(&end));
        held.errands.push_back(Box::new(move || {
            Box::pin(async move {
                let came = Comes { between, number };
                let value = work().await;
                *gives.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
                drop(came);
            })
        }));
        if let Some(waits) = held.waits.take() {
            waits.wake();
        }
        drop(held);
        Coming {
            between: Arc::clone(&self.0),
            number,
            end,
        }
    }

    /// Has the plugin's own thread do `work`, and waits for it.
    ///
    /// # Errors
    ///
    /// As [`Coming::wait`].
    pub fn does<T, F>(&self, work: impl FnOnce() -> F + Send + 'static) -> Done<T>
    where
        T: Send + 'static,
        F: Future<Output = Done<T>> + 'static,
    {
        self.begins(work).wait()
    }

    /// Says how far the work is: `done` of `of`. It is a good place to end it, too.
    ///
    /// # Errors
    ///
    /// [`Fault::Stopped`] when nobody wants anything of it any more.
    pub fn says(&self, done: f64, of: f64) -> Done {
        let mut held = self.0.held();
        if held.is_over || !is_wanted() {
            return Err(Fault::Stopped);
        }
        held.far = Some((done, of));
        if let Some(waits) = held.waits.take() {
            waits.wake();
        }
        Ok(())
    }
}

/// Tells a work that an errand has come to its end, whichever that was.
struct Comes {
    between: Arc<Between>,
    number: u64,
}

impl Drop for Comes {
    fn drop(&mut self) {
        let mut held = self.between.held();
        if held.wanted == Some(self.number) {
            held.wanted = None;
            self.between.goes_on.store(true, Ordering::SeqCst);
            self.between.comes.notify_all();
        }
    }
}

/// Ends what a work and the plugin's own thread have between them, when nobody has this any more.
struct Over(Arc<Between>);

impl Drop for Over {
    fn drop(&mut self) {
        let errands = {
            let mut held = self.0.held();
            held.is_over = true;
            std::mem::take(&mut held.errands)
        };
        self.0.comes.notify_all();
        drop(errands);
    }
}

/// Says how far something is: so much of so much.
pub type Says = Rc<dyn Fn(f64, f64) -> Pin<Box<dyn Future<Output = Done>>>>;

/// Does `work` on another thread, which can have the plugin's own one do something for it on its way: [`Home::does`] asks
/// Glint for a part of a file, say. What it tells of how far it is goes to `says`.
///
/// # Errors
///
/// What the work ends with, and as [`elsewhere`].
pub async fn apart<T: Send + 'static>(says: &Says, work: impl FnOnce(&Home) -> Done<T> + Send + 'static) -> Done<T> {
    now::check()?;
    if !run::has_bell() {
        return Err(Fault::broken(
            "Nothing would wake the work: it is done in a plugin, or in a test with its window",
        ));
    }
    let goes_on = Arc::new(AtomicBool::new(true));
    let between = Arc::new(Between {
        held: Mutex::default(),
        comes: Condvar::new(),
        goes_on: Arc::clone(&goes_on),
    });
    let _over = Over(Arc::clone(&between));
    let home = Home(Arc::clone(&between));
    let call = now::call().map(|call| (*call).clone()).unwrap_or_default();
    let serves = async {
        loop {
            let (errands, far) = std::future::poll_fn(|context| {
                let mut held = between.held();
                if held.errands.is_empty() && held.far.is_none() {
                    held.waits = Some(context.waker().clone());
                    return Poll::Pending;
                }
                Poll::Ready((std::mem::take(&mut held.errands), held.far.take()))
            })
            .await;
            for errand in errands {
                run::spawn_at_once(now::within(call.clone(), errand()));
            }
            if let Some((done, of)) = far
                && let Err(fault) = says(done, of).await
            {
                return Err(fault);
            }
        }
    };
    let work = move || {
        let _here = Here::is(home.clone());
        work(&home)
    };
    let works = async { does(goes_on, work).await? };
    run::first_of(works, serves).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fault::Stop;
    use crate::now::{Call, within};
    use std::cell::Cell;
    use std::rc::Rc;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    /// Does `works` with threads, and lets them go on until `is_done`.
    fn goes_on(works: impl Future<Output = ()> + 'static, is_done: impl Fn() -> bool) {
        let (rings, rung) = mpsc::channel();
        run::stand_still(0.0);
        run::ring(move || {
            let _ = rings.send(());
        });
        run::spawn(works);
        let late = Instant::now() + Duration::from_secs(60);
        loop {
            run::until_idle();
            if is_done() {
                return;
            }
            assert!(Instant::now() < late, "it takes too long");
            let _ = rung.recv_timeout(Duration::from_millis(100));
        }
    }

    #[test]
    fn work_is_done_on_other_threads_and_speaks_as_this_one_does() {
        let ends = Rc::new(RefCell::new(Vec::new()));
        let (gives, has) = (Rc::clone(&ends), Rc::clone(&ends));
        let here = thread::current().id();
        let works = async move {
            now::set_app(App {
                language: "de".into(),
                ..App::default()
            });
            let each = (0..20_usize).map(|number| {
                let work = elsewhere(move || (number, now::app().language.clone(), thread::current().id() != here));
                Box::pin(work) as Pin<Box<dyn Future<Output = _>>>
            });
            let all = run::all(each.collect()).await;
            gives.borrow_mut().extend(all);
        };
        goes_on(works, move || has.borrow().len() == 20);
        for (number, end) in ends.borrow().iter().enumerate() {
            assert_eq!(*end, Ok((number, "de".to_owned(), true)));
        }
    }

    #[test]
    fn a_work_goes_by_the_clock_of_the_thread_that_it_is_for() {
        let ends = Rc::new(RefCell::new(Vec::new()));
        let (gives, has) = (Rc::clone(&ends), Rc::clone(&ends));
        let asks = || (run::date(), run::stands_still(), run::unforeseen());
        let works = async move {
            let work = elsewhere(asks).await;
            gives.borrow_mut().push(work);
        };
        goes_on(works, move || !has.borrow().is_empty());
        assert_eq!(*ends.borrow(), [Ok((0.0, true, Ok(*b"AAAA")))]);
        // The thread itself goes on with its own.
        let others = thread::spawn(asks).join().expect("it ends");
        assert!(others.0 > 1.7e12 && !others.1 && others.2 != Ok(*b"AAAA"), "{others:?}");
    }

    #[test]
    fn a_fault_in_the_work_is_told_and_what_nobody_waits_for_is_given_up() {
        let (stop, ended) = (Stop::new(), Rc::new(Cell::new(0)));
        let (begun, begins) = mpsc::channel();
        let (gives, far) = mpsc::channel();
        let (stops, ends, has) = (stop.clone(), Rc::clone(&ended), Rc::clone(&ended));
        let call = Call {
            signal: Some(stop.clone()),
            ..Call::default()
        };
        let works = async move {
            let fault = elsewhere(|| panic!("it broke")).await;
            assert_eq!(fault, Err::<(), _>(Fault::broken("it broke")));
            let waits = elsewhere(move || {
                begun.send(()).expect("the test listens");
                while is_wanted() {
                    thread::yield_now();
                }
                gives.send(()).expect("the test listens");
            });
            let stops = async move {
                while begins.try_recv().is_err() {
                    run::pause().await;
                }
                stops.stop();
            };
            let (end, ()) = run::both(waits, stops).await;
            assert_eq!(end, Err(Fault::Stopped));
            ends.set(1);
        };
        goes_on(within(call, works), move || has.get() == 1);
        far.recv_timeout(Duration::from_secs(20))
            .expect("the thread ends its work");
    }

    /// Says nothing of how far something is.
    fn quiet() -> Says {
        Rc::new(|_, _| Box::pin(async { Ok(()) }))
    }

    #[test]
    fn a_work_asks_on_its_way_for_what_only_the_plugins_own_thread_has() {
        let here = thread::current().id();
        let (ends, far) = (Rc::new(RefCell::new(Vec::new())), Rc::new(RefCell::new(Vec::new())));
        let (gives, has, tells) = (Rc::clone(&ends), Rc::clone(&ends), Rc::clone(&far));
        let says: Says = Rc::new(move |done, of| {
            tells.borrow_mut().push((done, of));
            Box::pin(async { Ok(()) })
        });
        goes_on(
            async move {
                let end = apart(&says, move |home| {
                    assert_ne!(thread::current().id(), here);
                    // What is deep in the work can do the same.
                    assert_eq!(super::here()?.does(|| async { Ok(thread::current().id()) })?, here);
                    let ahead = home.begins(|| async {
                        run::pause().await;
                        Ok(1)
                    });
                    let mut sum = 0;
                    for number in 0..50 {
                        sum += home.does(move || async move {
                            assert_eq!(thread::current().id(), here);
                            Ok(number)
                        })?;
                    }
                    home.says(1.0, 2.0)?;
                    let failed = home.does::<(), _>(|| async { Err(Fault::Said("no".into())) });
                    assert_eq!(failed, Err(Fault::Said("no".into())));
                    Ok(sum + ahead.wait()?)
                });
                let end = end.await;
                gives.borrow_mut().push(end);
            },
            || !has.borrow().is_empty(),
        );
        assert_eq!(*ends.borrow(), [Ok(1_226)]);
        assert_eq!(*far.borrow(), [(1.0, 2.0)]);
        assert!(!is_busy() && super::here().is_err());
    }

    #[test]
    fn a_work_that_nobody_wants_any_more_gets_nothing_and_ends() {
        let stop = Stop::new();
        let (signal, (tells, ended)) = (stop.clone(), mpsc::channel());
        let ends = Rc::new(RefCell::new(Vec::new()));
        let (gives, has) = (Rc::clone(&ends), Rc::clone(&ends));
        let call = Call {
            signal: Some(signal),
            ..Call::default()
        };
        let work = async move {
            let says = quiet();
            let end = apart(&says, move |home| {
                // It would wait for ever.
                let end = home.does::<(), _>(std::future::pending);
                let _ = tells.send((end, home.says(1.0, 1.0)));
                Ok(())
            })
            .await;
            gives.borrow_mut().push(end);
        };
        run::spawn(async {});
        goes_on(
            async move {
                let (waits, stops) = (within(call, work), async {
                    while is_busy() || WORKS.with(|works| works.borrow().is_empty()) {
                        run::pause().await;
                    }
                    stop.stop();
                });
                run::both(waits, stops).await;
            },
            || !has.borrow().is_empty(),
        );
        assert_eq!(*ends.borrow(), [Err(Fault::Stopped)]);
        let ended = ended.recv_timeout(Duration::from_secs(60));
        assert_eq!(ended, Ok((Err(Fault::Stopped), Err(Fault::Stopped))));
    }

    #[test]
    fn a_test_has_it_done_at_once() {
        run::stand_still(0.0);
        let here = thread::current().id();
        let ended = Rc::new(Cell::new(false));
        let ends = Rc::clone(&ended);
        // A thread of the other tests may have a bell of its own.
        if run::has_bell() {
            return;
        }
        run::spawn(async move {
            let is_here = elsewhere(move || thread::current().id() == here).await;
            ends.set(is_here == Ok(true));
        });
        run::until_idle();
        assert!(ended.get());
    }
}
