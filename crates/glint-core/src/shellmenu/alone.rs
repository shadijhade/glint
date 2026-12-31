//! Windows' menu alone, in place of one of Glint's, on the UI thread: the window that owns the menu gets its messages there.

use super::{Choice, Subject, read};
use crate::host::Window;
use crate::host::async_runtime::spawn_blocking;
use crate::shell::{self, Error};
use glint_model::num::saturating_i32;
use glint_win::input;
use glint_win::window::{Hwnd, Point, foreground};
use tokio::sync::oneshot;

/// Windows' menu for what Windows has found, ready to be shown alone.
#[derive(Debug)]
pub struct AloneMenu {
    window: Window,
    /// What it is for, with its paths as Windows reaches them.
    subject: Subject,
}

/// How a menu opens alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Opening {
    /// Where its corner goes in the window, in the window's logical pixels.
    pub x: f64,
    /// As [`x`](Self::x), from the top.
    pub y: f64,
    /// Whether it has the items that File Explorer adds while Shift is held (Copy as path, Open in Terminal…).
    pub extended: bool,
    /// What a row at its end says that chooses [`Choice::GlintsMenu`]. None for the menu without that row.
    pub last: Option<String>,
}

/// What was chosen in a menu that was shown alone. It may still be under way.
#[derive(Debug)]
pub struct Chose {
    /// What it is.
    pub choice: Choice,
    /// Hears why it failed, and nothing when it didn't.
    failure: oneshot::Receiver<Error>,
}

impl Chose {
    /// Waits until what was chosen is done, which for some is when their window closes.
    ///
    /// # Errors
    ///
    /// When it couldn't be run.
    pub async fn ran(self) -> Result<(), Error> {
        // With nobody left to say that it failed, it didn't.
        self.failure.await.map_or(Ok(()), Err)
    }

    /// `choice` as a test's menu gives it, whose command came to `ran`.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub fn played(choice: Choice, ran: Result<(), Error>) -> Self {
        let (failed, failure) = oneshot::channel();
        if let Err(error) = ran {
            // Its receiver is right here.
            let _ = failed.send(error);
        }
        Self { choice, failure }
    }
}

impl AloneMenu {
    /// The menu of `subject` for `window`, once Windows has found what it is for. On a network that can take most of a
    /// minute.
    ///
    /// # Errors
    ///
    /// When a server doesn't answer, or Windows doesn't let this account into a share.
    pub async fn find(window: Window, subject: Subject) -> Result<Self, Error> {
        // The UI thread would stand still while Windows looks for what isn't there.
        let subject = spawn_blocking(move || subject.reached()).await??;
        Ok(Self { window, subject })
    }

    /// Shows it until it closes. The shell runs what is chosen, except what is Glint's own. `None` when nothing was chosen.
    ///
    /// # Errors
    ///
    /// When the shell can't make the menu, or the window's thread fails.
    pub async fn show(self, opening: Opening) -> Result<Option<Chose>, Error> {
        let Self { window, subject } = self;
        let owner = shell::owner(&window);
        let scale = window.scale_factor().unwrap_or(1.0);
        shell::on_main(&window, move || show(Hwnd::from_raw(owner), scale, &subject, opening)).await?
    }
}

/// Runs on the UI thread, where COM is set up. `scale` is the window's.
///
/// # Errors
///
/// When the items can't be found, or Windows can't make the menu.
fn show(owner: Hwnd, scale: f64, subject: &Subject, opening: Opening) -> Result<Option<Chose>, Error> {
    let Opening { x, y, extended, last } = opening;
    let mut menu = read(subject, owner, extended)?;
    if let Some(title) = last {
        menu.end_with(title);
    }
    // Whoever asked may have gone to another program while it was read. Over that one's window it wouldn't close when
    // something else is clicked.
    if foreground().is_some_and(|front| front.process_id() != std::process::id()) {
        return Ok(None);
    }
    let at = Point {
        x: saturating_i32((x * scale).round()),
        y: saturating_i32((y * scale).round()),
    };
    let Some(chosen) = menu.filled.choose(owner, at) else {
        return Ok(None);
    };
    // As they are now: Shift that was held only to ask for this menu makes no Delete a permanent one.
    let (shift, control) = (input::shift_down(), input::control_down());
    let choice = menu.choice(chosen);
    let (failed, failure) = oneshot::channel();
    if choice == Choice::Run {
        menu.run(owner, chosen, shift, control, move |error| {
            // Whoever asked may be gone.
            let _ = failed.send(error);
        });
    }
    Ok(Some(Chose { choice, failure }))
}
