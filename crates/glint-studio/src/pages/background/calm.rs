//! Small windows are too much to make at every step of a drag, so they wait for the hand to rest.

use crate::sdk::fault::{Done, Stop};
use crate::sdk::now;
use crate::sdk::run;
use crate::sdk::serve::Stay;
use std::cell::{Cell, RefCell};

/// How long nothing may have been asked for, for the hand to be at rest, in milliseconds.
const RESTS: f64 = 300.0;

/// Does something at once, or where that was asked for a moment ago, as in a drag, once the hand rests. The page is
/// shown anew then.
pub struct Calm {
    given: Stay,
    last: Cell<f64>,
    rests: RefCell<Option<Stop>>,
}

impl Calm {
    /// For something on the page that is `given`.
    #[must_use]
    pub fn new(given: &Stay) -> Self {
        Self {
            given: given.clone(),
            last: Cell::new(f64::NEG_INFINITY),
            rests: RefCell::default(),
        }
    }

    /// Has `work` be done now, or once the hand rests.
    pub async fn does(&self, work: impl Future<Output = Done> + 'static) -> Done {
        let is_going_on = run::now() - self.last.get() < RESTS;
        self.last.set(run::now());
        if let Some(before) = self.rests.take() {
            before.stop();
        }
        if !is_going_on {
            return work.await;
        }
        let (given, dropped) = (self.given.clone(), Stop::new());
        *self.rests.borrow_mut() = Some(dropped.clone());
        now::goes_on(async move {
            if !after(RESTS, &dropped).await || given.signal.is_stopped() {
                return Ok(());
            }
            work.await?;
            given.renew()
        });
        Ok(())
    }
}

/// Waits so many milliseconds. Says whether nobody has `dropped` meanwhile what waits for them.
pub async fn after(milliseconds: f64, dropped: &Stop) -> bool {
    let rested = async {
        run::sleep(milliseconds).await;
        true
    };
    let is_newer = async {
        dropped.stopped().await;
        false
    };
    // Asked first: at the end of the time it may have been dropped just before.
    run::first_of(is_newer, rested).await
}
