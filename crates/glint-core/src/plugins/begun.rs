//! What a plugin's code has begun and Glint goes on with: a search, a program, a request. The code knows each by a
//! number, and it ends with the call of Glint's that it is for, so that nothing goes on for a page that is closed.

use glint_model::plugins::wire::Failure;
use std::collections::HashMap;
use std::future::poll_fn;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::Poll;
use tokio::sync::Semaphore;

/// The things of one kind that the code has begun.
#[derive(Debug)]
pub(super) struct Begun<T> {
    /// What one of them is, in words for who wrote the code.
    kind: &'static str,
    /// How many there can be at once.
    most: usize,
    now: Mutex<Now<T>>,
}

#[derive(Debug)]
struct Now<T> {
    by_number: HashMap<u64, Arc<One<T>>>,
    /// The number of the last one.
    last: u64,
}

/// One of them.
#[derive(Debug)]
pub(super) struct One<T> {
    /// What it is.
    pub(super) it: T,
    /// The number of the call that it is for. Without one it is for all of them, and ends with the last.
    call: Option<u64>,
    /// Closed when it is over.
    over: Semaphore,
}

impl<T> Begun<T> {
    /// None yet of what is called a `kind`, of which there can be so many.
    pub(super) fn new(kind: &'static str, most: usize) -> Self {
        let now = Now {
            by_number: HashMap::new(),
            last: 0,
        };
        Self {
            kind,
            most,
            now: Mutex::new(now),
        }
    }

    /// Goes on with `it` for the call `call`, and gives its number.
    ///
    /// # Errors
    ///
    /// When there are too many.
    pub(super) fn add(&self, call: Option<u64>, it: T) -> Result<u64, Failure> {
        let mut now = self.now();
        self.has_room(&now)?;
        now.last += 1;
        let number = now.last;
        let over = Semaphore::new(0);
        now.by_number.insert(number, Arc::new(One { it, call, over }));
        Ok(number)
    }

    /// Checks that there is room for one more, for whoever would begin it before it is [added](Self::add).
    ///
    /// # Errors
    ///
    /// As [`add`](Self::add).
    pub(super) fn takes_more(&self) -> Result<(), Failure> {
        self.has_room(&self.now())
    }

    /// Checks that there is room for one more as things stand `now`.
    ///
    /// # Errors
    ///
    /// As [`add`](Self::add).
    fn has_room(&self, now: &Now<T>) -> Result<(), Failure> {
        let Self { kind, most, .. } = self;
        let is_full = now.by_number.len() >= *most;
        let too_many = || Failure::Broken(format!("over {most} of these at once: a {kind}"));
        if is_full { Err(too_many()) } else { Ok(()) }
    }

    /// The one with this `number`.
    ///
    /// # Errors
    ///
    /// When there is none, or none any more.
    pub(super) fn get(&self, number: u64) -> Result<Arc<One<T>>, Failure> {
        let found = self.now().by_number.get(&number).cloned();
        found.ok_or_else(|| Failure::Broken(format!("no {} has the number {number}", self.kind)))
    }

    /// Ends the one with this `number`, if it is there.
    pub(super) fn end(&self, number: u64) {
        let one = self.now().by_number.remove(&number);
        if let Some(one) = one {
            one.over.close();
        }
    }

    /// Ends those that are for the call `call`, and with the `last` of the calls those that are for none in particular.
    pub(super) fn over(&self, call: u64, last: bool) {
        self.end_those(|one| one.call == Some(call) || last && one.call.is_none());
    }

    /// Ends those that are over for another reason.
    pub(super) fn end_if(&self, is_over: impl Fn(&T) -> bool) {
        self.end_those(|one| is_over(&one.it));
    }

    /// Ends all there are.
    pub(super) fn end_all(&self) {
        self.end_those(|_| true);
    }

    fn end_those(&self, is_over: impl Fn(&One<T>) -> bool) {
        let mut now = self.now();
        let over: Vec<_> = now.by_number.extract_if(|_, one| is_over(one)).collect();
        // What they do as they end takes its time.
        drop(now);
        for (_, one) in over {
            one.over.close();
        }
    }

    fn now(&self) -> MutexGuard<'_, Now<T>> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T> One<T> {
    /// What comes of `work`, unless this is over first.
    ///
    /// # Errors
    ///
    /// When it is.
    pub(super) async fn until_over<A>(&self, work: impl Future<Output = A>) -> Result<A, Failure> {
        unless_closed(&self.over, work).await.ok_or(Failure::Cancelled)
    }
}

/// What comes of `work`, unless `over`, which has no permits, is closed first.
pub(super) async fn unless_closed<A>(over: &Semaphore, work: impl Future<Output = A>) -> Option<A> {
    let (mut work, mut over) = (pin!(work), pin!(over.acquire()));
    poll_fn(|cx| match over.as_mut().poll(cx) {
        Poll::Ready(_) => Poll::Ready(None),
        Poll::Pending => work.as_mut().poll(cx).map(Some),
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::async_runtime::{block_on, spawn};
    use std::future::{pending, ready};

    #[test]
    fn each_has_a_number_and_ends_with_its_call() {
        let begun = Begun::new("search", 3);
        assert_eq!(begun.add(Some(7), "a"), Ok(1));
        assert_eq!(begun.add(Some(8), "b"), Ok(2));
        assert_eq!(begun.add(None, "c"), Ok(3));
        assert!(matches!(begun.add(None, "d"), Err(Failure::Broken(_))), "there are 3");
        assert!(begun.takes_more().is_err());
        assert_eq!(begun.get(2).map(|one| one.it), Ok("b"));
        begun.over(7, false);
        assert!(begun.get(1).is_err());
        assert_eq!(begun.takes_more(), Ok(()));
        assert!(begun.get(2).is_ok() && begun.get(3).is_ok());
        begun.end(2);
        assert!(begun.get(2).is_err());
        assert_eq!(begun.add(Some(9), "e"), Ok(4), "no number is used twice");
        // What is for no call in particular ends with the last. Another one can have begun meanwhile.
        begun.over(10, true);
        assert!(begun.get(3).is_err() && begun.get(4).is_ok());
        assert_eq!(begun.add(None, "f"), Ok(5));
        begun.end_if(|it| *it == "e");
        assert!(begun.get(4).is_err() && begun.get(5).is_ok());
        begun.end_all();
        assert!(begun.get(5).is_err());
    }

    #[test]
    fn whoever_waits_for_one_that_ends_hears_so() {
        let begun = Begun::new("search", 3);
        let number = begun.add(Some(7), ()).expect("there is room");
        let one = begun.get(number).expect("it is there");
        assert_eq!(block_on(one.until_over(ready(5))), Ok(5));
        let waiting = {
            let one = one.clone();
            spawn(async move { one.until_over(pending::<()>()).await })
        };
        begun.over(7, false);
        assert_eq!(block_on(waiting).expect("it ran"), Err(Failure::Cancelled));
        assert_eq!(block_on(one.until_over(ready(5))), Err(Failure::Cancelled));
    }
}
