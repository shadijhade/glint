//! Why something came to nothing, and what stops it.

use super::programs::Exited;
use super::run;
use super::wire::Failure;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::fmt;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

/// Why something came to nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// For a reason that the person reads, in their language: "It has no colors".
    Said(String),
    /// Glint didn't do what was asked for, as that isn't among the plugin's permissions.
    Refused(String),
    /// Nobody waits for it any more: the page was closed, or the person stopped it.
    Stopped,
    /// There isn't enough memory for it.
    Full,
    /// A program that it takes ended with a code that says it failed.
    Exited(Box<Exited>),
    /// Something is wrong in the plugin itself. The words are for who writes it.
    Broken(String),
}

/// What something comes to that can come to nothing.
pub type Done<T = ()> = Result<T, Fault>;

impl Fault {
    /// What the person reads, in their language.
    pub fn said(why: impl Into<String>) -> Self {
        Self::Said(why.into())
    }

    /// A fault in the plugin itself, with words for who writes it.
    pub fn broken(why: impl Into<String>) -> Self {
        Self::Broken(why.into())
    }

    /// Whether it has words for the person. It tells of no fault then, and of nothing that was stopped.
    #[must_use]
    pub const fn is_for_person(&self) -> bool {
        matches!(self, Self::Said(_) | Self::Full | Self::Exited(_))
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Said(why) | Self::Refused(why) | Self::Broken(why) => f.write_str(why),
            Self::Stopped => f.write_str("stopped"),
            Self::Full => f.write_str("The plugin ran out of memory"),
            Self::Exited(exited) => exited.fmt(f),
        }
    }
}

impl std::error::Error for Fault {}

impl From<Failure> for Fault {
    /// What a failure on Glint's side is here.
    fn from(failure: Failure) -> Self {
        match failure {
            Failure::Said(why) => Self::Said(why),
            Failure::Refused(why) => Self::Refused(why),
            Failure::Cancelled => Self::Stopped,
            Failure::Full => Self::Full,
            Failure::Broken(why) => Self::Broken(why),
        }
    }
}

impl From<Fault> for Failure {
    /// How a fault goes to Glint.
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::Said(why) => Self::Said(why),
            Fault::Refused(why) => Self::Refused(why),
            Fault::Stopped => Self::Cancelled,
            Fault::Full => Self::Full,
            Fault::Exited(exited) => Self::Said(exited.to_string()),
            Fault::Broken(why) => Self::Broken(why),
        }
    }
}

/// Says when nobody waits any more for what goes on. Who has one can look at it, wait for it, and be told.
#[derive(Clone, Default)]
pub struct Stop {
    held: Rc<Held>,
}

#[derive(Default)]
struct Held {
    is_stopped: Cell<bool>,
    hears: RefCell<Vec<Box<dyn FnOnce()>>>,
    /// Those that wait for it, by the numbers that they have here.
    waits: RefCell<BTreeMap<u64, Waker>>,
    last: Cell<u64>,
}

impl fmt::Debug for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Stop({})", self.is_stopped())
    }
}

impl Stop {
    /// One that nothing has stopped yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Nobody waits any more from now on.
    pub fn stop(&self) {
        if self.held.is_stopped.replace(true) {
            return;
        }
        for hears in self.held.hears.take() {
            hears();
        }
        for waker in self.held.waits.take().into_values() {
            waker.wake();
        }
    }

    /// Whether nobody waits any more.
    #[must_use]
    pub fn is_stopped(&self) -> bool {
        self.held.is_stopped.get()
    }

    /// Goes on only while somebody waits.
    ///
    /// # Errors
    ///
    /// [`Fault::Stopped`] when nobody does.
    pub fn check(&self) -> Done {
        if self.is_stopped() { Err(Fault::Stopped) } else { Ok(()) }
    }

    /// Has `does` called when it stops. One that has stopped already never calls it.
    pub fn on_stop(&self, does: impl FnOnce() + 'static) {
        if !self.is_stopped() {
            self.held.hears.borrow_mut().push(Box::new(does));
        }
    }

    /// Waits until it stops.
    #[must_use]
    pub fn stopped(&self) -> Stopped {
        Stopped {
            held: Rc::clone(&self.held),
            number: None,
        }
    }

    /// One that stops when the first of `others` does.
    #[must_use]
    pub fn any(others: &[Self]) -> Self {
        let any = Self::new();
        for other in others {
            if other.is_stopped() {
                any.stop();
            } else {
                let any = any.clone();
                other.on_stop(move || any.stop());
            }
        }
        any
    }

    /// One that stops after `milliseconds`.
    #[must_use]
    pub fn after(milliseconds: f64) -> Self {
        let stop = Self::new();
        let late = stop.clone();
        run::spawn(async move {
            run::sleep(milliseconds).await;
            late.stop();
        });
        stop
    }
}

/// What [`Stop::stopped`] gives. A page can be there for hours, and much waits for its end and for something else: what
/// has ended otherwise is forgotten here.
pub struct Stopped {
    held: Rc<Held>,
    number: Option<u64>,
}

impl Future for Stopped {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<()> {
        if self.held.is_stopped.get() {
            return Poll::Ready(());
        }
        let number = self.number.unwrap_or_else(|| {
            let next = self.held.last.get() + 1;
            self.held.last.set(next);
            next
        });
        self.number = Some(number);
        self.held.waits.borrow_mut().insert(number, context.waker().clone());
        Poll::Pending
    }
}

impl Drop for Stopped {
    fn drop(&mut self) {
        if let Some(number) = self.number {
            self.held.waits.borrow_mut().remove(&number);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_waits_for_something_else_too_is_forgotten_once_that_is_there() {
        run::stand_still(0.0);
        let stop = Stop::new();
        for wait in [1.0, 2.0, 3.0] {
            let stop = stop.clone();
            run::spawn(async move { run::first_of(stop.stopped(), run::sleep(wait)).await });
        }
        run::until_idle();
        assert_eq!(stop.held.waits.borrow().len(), 3);
        run::pass(2.0);
        assert_eq!(stop.held.waits.borrow().len(), 1);
        stop.stop();
        run::until_idle();
        assert_eq!((stop.held.waits.borrow().len(), run::running()), (0, 0));
    }

    #[test]
    fn a_stop_tells_who_listens_once_and_whoever_waits() {
        run::stand_still(0.0);
        let stop = Stop::new();
        let heard = Rc::new(Cell::new(0));
        let counts = Rc::clone(&heard);
        stop.on_stop(move || counts.set(counts.get() + 1));
        let (waits, woken) = (stop.clone(), Rc::clone(&heard));
        run::spawn(async move {
            waits.stopped().await;
            woken.set(woken.get() + 10);
        });
        run::until_idle();
        assert_eq!((heard.get(), stop.check()), (0, Ok(())));
        let any = Stop::any(&[Stop::new(), stop.clone()]);
        stop.stop();
        stop.stop();
        run::until_idle();
        assert_eq!(
            (heard.get(), stop.check(), any.is_stopped()),
            (11, Err(Fault::Stopped), true)
        );
        // One that has stopped tells nobody who comes later, as an `AbortSignal` doesn't.
        let late = Rc::clone(&heard);
        stop.on_stop(move || late.set(99));
        assert_eq!(heard.get(), 11);
        assert!(Stop::any(&[stop]).is_stopped());

        let timed = Stop::after(40.0);
        run::pass(39.0);
        assert!(!timed.is_stopped());
        run::pass(1.0);
        assert!(timed.is_stopped());
    }

    #[test]
    fn a_fault_goes_to_glint_and_comes_from_it_as_what_it_is() {
        for fault in [
            Fault::Said("It has no colors".into()),
            Fault::Refused("looks".into()),
            Fault::Stopped,
            Fault::Full,
            Fault::broken("no such tab"),
        ] {
            assert_eq!(Fault::from(Failure::from(fault.clone())), fault);
        }
        assert!(Fault::from(Failure::Full).is_for_person());
        assert!(!Fault::Stopped.is_for_person());
    }
}
