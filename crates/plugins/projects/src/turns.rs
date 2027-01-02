//! Does the same for many things, a few of them at once.

use glint_plugin::fault::Done;
use std::cell::{Cell, RefCell};
use std::future::poll_fn;
use std::pin::Pin;
use std::task::Poll;

/// Each program and each folder that is measured keeps the disk busy, so more at once wouldn't be faster.
const AT_ONCE: usize = 4;

/// Calls `work` for each of the `things`. `done` says before each how many are behind it. What goes wrong first ends all of it.
pub async fn in_turns<Thing>(
    things: &[Thing],
    work: impl AsyncFn(&Thing) -> Done,
    done: impl AsyncFn(usize, &Thing) -> Done,
) -> Done {
    let (left, count) = (RefCell::new(things.iter()), Cell::new(0));
    let goes = async || {
        loop {
            let next = left.borrow_mut().next();
            let Some(thing) = next else { return Ok(()) };
            done(count.get(), thing).await?;
            work(thing).await?;
            count.set(count.get() + 1);
        }
    };
    let mut works: Vec<Pin<Box<dyn Future<Output = Done> + '_>>> = Vec::new();
    for _ in 0..AT_ONCE {
        works.push(Box::pin(goes()));
    }
    poll_fn(move |context| {
        let mut at = 0;
        while let Some(work) = works.get_mut(at) {
            match work.as_mut().poll(context) {
                Poll::Ready(Ok(())) => drop(works.remove(at)),
                Poll::Ready(fault) => return Poll::Ready(fault),
                Poll::Pending => at += 1,
            }
        }
        if works.is_empty() {
            Poll::Ready(Ok(()))
        } else {
            Poll::Pending
        }
    })
    .await
}
