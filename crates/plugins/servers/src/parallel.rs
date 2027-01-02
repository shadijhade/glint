//! Several things at once, as each of them mostly waits for a server, and what is done behind the page.

use crate::reasons::{Came, Wrong};
use glint_plugin::fault::Fault;
use glint_plugin::now::{self, Call, Within, within};
use glint_plugin::run::{self, Later, Turns};
use std::cell::{Cell, RefCell};
use std::future::{Future, ready};
use std::pin::Pin;
use std::rc::Rc;

/// Gives one thing after another, each once what it is made of is there.
pub trait Source {
    /// What it gives.
    type One;

    /// The next one, and `None` after the last.
    fn next(&mut self) -> impl Future<Output = Came<Option<Self::One>>>;
}

/// Gives what is there already.
pub struct Each<I>(pub I);

impl<I: Iterator> Source for Each<I> {
    type One = I::Item;

    fn next(&mut self) -> impl Future<Output = Came<Option<I::Item>>> {
        ready(Ok(self.0.next()))
    }
}

/// Does `work` with each that `source` gives, so many `at_once`. Once one fails, no other is begun, and those under way end
/// first.
///
/// # Errors
///
/// Why one failed.
pub async fn in_parallel<S, F>(source: S, at_once: usize, work: impl Fn(S::One) -> F) -> Came
where
    S: Source,
    F: Future<Output = Came>,
{
    let (source, turns, is_over) = (Cell::new(Some(source)), Turns::default(), Cell::new(false));
    let next = || async {
        let _turn = turns.turn().await;
        let Some(mut given) = source.take().filter(|_| !is_over.get()) else {
            return Ok(None);
        };
        let one = given.next().await;
        source.set(Some(given));
        one
    };
    let worker = || async {
        let does = async {
            while let Some(one) = next().await? {
                work(one).await?;
            }
            Ok(())
        };
        let end = does.await;
        is_over.set(true);
        end
    };
    let workers = (0..at_once).map(|_| Box::pin(worker()) as Pin<Box<dyn Future<Output = Came>>>);
    run::all(workers.collect()).await.into_iter().collect()
}

/// Something that is made once for all who ask for it.
pub struct Once<T> {
    state: RefCell<State<T>>,
}

enum State<T> {
    Nothing,
    UnderWay(Later<Came<T>>),
    Made(T),
}

impl<T> Default for Once<T> {
    fn default() -> Self {
        Self {
            state: RefCell::new(State::Nothing),
        }
    }
}

impl<T: Clone> Once<T> {
    /// Has `make` make it for the first who asks, and gives the others what came of that. When it has failed, the next one
    /// tries anew.
    ///
    /// # Errors
    ///
    /// Why it can't be made.
    pub async fn get<F: Future<Output = Came<T>>>(&self, make: impl FnOnce() -> F) -> Came<T> {
        let under_way = match &*self.state.borrow() {
            State::Nothing => None,
            State::UnderWay(end) => Some(end.clone()),
            State::Made(thing) => return Ok(thing.clone()),
        };
        if let Some(end) = under_way {
            return end.seen().await;
        }
        let end = Later::new();
        *self.state.borrow_mut() = State::UnderWay(end.clone());
        let came = make().await;
        *self.state.borrow_mut() = match &came {
            Ok(thing) => State::Made(thing.clone()),
            Err(_) => State::Nothing,
        };
        end.give(came.clone());
        came
    }
}

/// What `work` comes to, or that the person has stopped it, as soon as they do. It is for what isn't asked of Glint, which
/// would hear of that by itself.
pub async fn stoppable<T>(work: impl Future<Output = Came<T>>) -> Came<T> {
    let Some(signal) = now::signal() else {
        return work.await;
    };
    let stopped = async {
        signal.stopped().await;
        Err(Wrong::Here(Fault::Stopped))
    };
    // The person's word comes first.
    run::first_of(stopped, work).await
}

/// The ends of what is under way, each with the server that it is for.
type UnderWay = Vec<(Rc<str>, Later<()>)>;

/// How long it takes until something is done behind the page, in milliseconds. A server has to notice first that something was
/// cut off.
const MOMENT: f64 = 500.0;

/// What tidies up after the person has stopped something. Glint ends all that a button's function asks for then, and what
/// would tidy up in it, too. So this is done in the name of the page itself, which goes on.
#[derive(Clone)]
pub struct Behind {
    page: Call,
    /// The server that is tidied up, by its id.
    server: Rc<str>,
    /// What goes on behind the page on each server.
    under_way: Rc<RefCell<UnderWay>>,
}

impl Behind {
    /// Behind the page that is shown by the function in which this is called.
    #[must_use]
    pub fn this_page() -> Self {
        Self {
            page: now::call().map(|call| (*call).clone()).unwrap_or_default(),
            server: "".into(),
            under_way: Rc::default(),
        }
    }

    /// The same, for what is tidied up on the server with this `id`.
    #[must_use]
    pub fn on(&self, id: &str) -> Self {
        Self {
            server: id.into(),
            ..self.clone()
        }
    }

    /// Does `work` in the name of the page.
    pub fn here<T>(&self, work: impl Future<Output = T> + 'static) -> Within<T> {
        within(self.page.clone(), work)
    }

    /// Does `work` in a moment. When it fails, nobody is left to hear why.
    pub fn later(&self, work: impl Future<Output = Came> + 'static) {
        let end = Later::new();
        {
            let mut under_way = self.under_way.borrow_mut();
            under_way.retain(|(_, end)| !end.is_there());
            under_way.push((Rc::clone(&self.server), end.clone()));
        }
        run::spawn(self.here(async move {
            run::sleep(MOMENT).await;
            let _ = work.await;
            end.give(());
        }));
    }

    /// Waits until all is tidied up on the server with this `id` that was begun there until now.
    pub fn tidied(&self, id: &str) -> impl Future<Output = ()> + use<> {
        let under_way = self.under_way.borrow();
        let ends = under_way.iter().filter(|(server, _)| **server == *id);
        let ends: Vec<Later<()>> = ends.map(|(_, end)| end.clone()).collect();
        async move {
            for end in ends {
                end.seen().await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `work` comes to, which takes no longer than a minute.
    fn ends<T: 'static>(work: impl Future<Output = T> + 'static) -> T {
        run::stand_still(0.0);
        let end = Rc::new(RefCell::new(None));
        let gives = Rc::clone(&end);
        run::spawn(async move { *gives.borrow_mut() = Some(work.await) });
        run::pass(60_000.0);
        let end = end.borrow_mut().take();
        end.expect("it ends")
    }

    #[test]
    fn so_many_are_under_way_at_once_and_all_are_done() {
        let (most, done) = ends(async {
            let (now, most, done) = (Cell::new(0), Cell::new(0), RefCell::new(Vec::new()));
            in_parallel(Each(0..10), 3, |one| {
                let (now, most, done) = (&now, &most, &done);
                async move {
                    now.set(now.get() + 1);
                    most.set(most.get().max(now.get()));
                    run::sleep(f64::from(10 - one)).await;
                    now.set(now.get() - 1);
                    done.borrow_mut().push(one);
                    Ok(())
                }
            })
            .await
            .expect("all go well");
            let mut done = done.into_inner();
            done.sort_unstable();
            (most.get(), done)
        });
        assert_eq!((most, done), (3, (0..10).collect()));
    }

    #[test]
    fn after_a_failure_no_other_is_begun_and_those_under_way_end() {
        let (end, begun, done) = ends(async {
            let (begun, done) = (RefCell::new(Vec::new()), RefCell::new(Vec::new()));
            let end = in_parallel(Each(0..10), 3, |one| {
                let (begun, done) = (&begun, &done);
                async move {
                    begun.borrow_mut().push(one);
                    run::sleep(if one == 1 { 1.0 } else { 5.0 }).await;
                    if one == 1 {
                        return Err(Wrong::no("no"));
                    }
                    done.borrow_mut().push(one);
                    Ok(())
                }
            })
            .await;
            (end, begun.into_inner(), done.into_inner())
        });
        assert_eq!((end, begun, done), (Err(Wrong::no("no")), vec![0, 1, 2], vec![0, 2]));
    }

    #[test]
    fn what_is_made_once_is_made_anew_only_after_a_failure() {
        let (tries, ends) = ends(async {
            let (once, tries) = (Once::default(), Cell::new(0));
            let make = || async {
                tries.set(tries.get() + 1);
                run::sleep(5.0).await;
                if tries.get() == 1 {
                    Err(Wrong::no("no"))
                } else {
                    Ok(tries.get())
                }
            };
            let first = run::both(once.get(make), once.get(make)).await;
            let then = run::both(once.get(make), once.get(make)).await;
            (tries.get(), [first.0, first.1, then.0, then.1, once.get(make).await])
        });
        let no = || Err(Wrong::no("no"));
        assert_eq!((tries, ends), (2, [no(), no(), Ok(2), Ok(2), Ok(2)]));
    }
}
