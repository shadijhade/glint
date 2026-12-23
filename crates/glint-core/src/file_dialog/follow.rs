//! What becomes of the dialog while a window of Glint's is in its place.

use glint_win::window::{Hwnd, foreground};
use std::time::Duration;

/// How often it is looked at. The window is up for as long as a person chooses a file, so this costs nothing to speak of.
const EVERY: Duration = Duration::from_millis(50);

/// What the window in a dialog's place hears of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    /// The dialog is in front, or the window of its program that waits for it, as when that one comes back from the
    /// taskbar. The window that stands in for the dialog belongs there.
    InFront,
    /// It has gone: it has its answer, or its program closed it or ended. The last thing heard.
    Gone,
}

/// Tells `tell` what becomes of the dialog at `dialog`, on a thread of its own that ends once it is told that the dialog
/// has gone.
pub fn follow(dialog: Hwnd, tell: impl Fn(Heard) + Send + 'static) {
    let program = dialog.owner();
    crate::spawn_or_note("file-dialog-follow", move || {
        while dialog.is_window() {
            // A program may let its window be used while the dialog is up: that one is in front for good reason.
            let waits = |front: Hwnd| front == dialog || (Some(front) == program && !front.is_enabled());
            if foreground().is_some_and(waits) {
                tell(Heard::InFront);
            }
            std::thread::sleep(EVERY);
        }
        tell(Heard::Gone);
    });
}
