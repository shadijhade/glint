//! How the page of the agents gets in front of the person: it is drawn anew whenever something happens there, and what
//! matters is told in a corner of the window while they look at another page of the studio, or have closed it.

use crate::sdk::now;
use crate::sdk::run;
use crate::sdk::serve::Stay;
use std::cell::Cell;
use std::rc::Rc;

/// How long it takes at most until a page that has changed is drawn, in milliseconds.
const DRAWN: f64 = 300.0;

/// What the person sees of the agents.
pub struct Sight {
    given: Stay,
    /// Whether the page was drawn since this is false.
    is_seen: Rc<Cell<bool>>,
}

impl Sight {
    /// That on the page that is `given`.
    #[must_use]
    pub fn new(given: &Stay) -> Self {
        Self {
            given: given.clone(),
            is_seen: Rc::default(),
        }
    }

    /// The page of the agents is drawn.
    pub fn sees(&self) {
        self.is_seen.set(true);
    }

    /// Has the page be drawn as it is now.
    pub fn show(&self) {
        // Where nobody waits any more for what this is a part of, the page is drawn without it too.
        let _ = self.given.renew();
    }

    /// Shows it, and tells the person if they don't look at it.
    pub fn tell(&self, text: String) {
        self.is_seen.set(false);
        self.show();
        let (given, is_seen) = (self.given.clone(), Rc::clone(&self.is_seen));
        now::goes_on(async move {
            run::sleep(DRAWN).await;
            let is_looking = is_seen.get() && given.is_in_sight();
            if !is_looking && !given.signal.is_stopped() {
                given.notify(&text);
            }
            Ok(())
        });
    }
}
