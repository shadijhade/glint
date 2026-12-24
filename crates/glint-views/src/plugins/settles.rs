//! Keeps a press that was meant for something else from answering what came up by itself.
//!
//! What a plugin shows comes up once its files are read or its code has something to show, perhaps right under a click.

use crate::kit::prelude::*;
use std::cell::Cell;
use std::time::{Duration, Instant};

/// How long after a dialog came into sight nothing answers it.
pub(crate) const SETTLES: Duration = Duration::from_millis(500);

/// Whether the click that the platform counts as `click` was meant for what is called `id`. The second one of a double
/// click was not, where the first went to something else and has brought this into its place. Ask at every click on it.
pub(super) fn is_meant(id: impl Into<ElementId>, click: usize, window: &mut Window) -> bool {
    window.clicks_on(id, click) == click
}

/// When what a dialog shows came into sight, with the window in front, or a press last came too soon after that.
#[derive(Default)]
pub(crate) struct Settles(Cell<Option<Instant>>);

impl Settles {
    /// Whether it came into sight only now, and a press may have been meant for what was there. One that comes so soon
    /// starts the time again: it may be the first of a double click.
    pub(crate) fn is_new(&self, cx: &App) -> bool {
        let now = cx.background_executor().now();
        let is_new = self.0.get().is_none_or(|since| now.duration_since(since) < SETTLES);
        if is_new {
            self.0.set(Some(now));
        }
        is_new
    }

    /// Starts the time once it is drawn with the window in front: behind another window it is drawn as well.
    pub(crate) fn comes_into_sight(&self, window: &Window, cx: &App) {
        if window.is_window_active() && self.0.get().is_none() {
            self.0.set(Some(cx.background_executor().now()));
        }
    }

    /// It comes into sight again: another window was in front, or something else is shown.
    pub(crate) fn start_again(&self) {
        self.0.set(None);
    }
}
