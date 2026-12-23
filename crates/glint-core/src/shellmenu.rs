//! Windows' own context menu, File Explorer's "Show more options": the shell's verbs and every app's (7-Zip,
//! Git, an editor, an antivirus…) for what's chosen, drawn by Windows and run by the shell, as there.
//!
//! [`shell_menu`] shows it alone, on the UI thread. [`SideMenu`] shows it beside a menu of Glint's, on a thread of its
//! own.
//!
//! The commands that packaged apps have for File Explorer's own menu are in both, since Windows leaves them out of the
//! menu it makes for a program (`packaged`).

mod packaged;
mod side;

pub use glint_win::menu::{MenuKey, has_pointer};
pub use side::{Area, Place, Said, SideMenu};

use crate::host::Window;
use crate::shell::{self, Error};
use glint_model::num::saturating_i32;
use glint_win::input;
use glint_win::shell::{Chosen, ContextMenu, FilledMenu, MenuItems, ShellItems};
use glint_win::window::{Hwnd, Point};
use packaged::{Commands, Reading};
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::oneshot;

/// How long the commands of packaged apps get once the shell has its own items. An app that isn't running yet takes a few
/// hundred milliseconds.
const PATIENCE: Duration = Duration::from_secs(1);

/// What was chosen in Windows' menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Rename, which is left to Glint's own, with Undo.
    Rename,
    /// Delete, which is left to Glint's own, with Undo.
    Delete,
    /// Any other item, which the shell runs.
    Run,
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
}

/// The shell's menu with the commands of packaged apps in it.
#[derive(Debug)]
struct WholeMenu {
    filled: FilledMenu,
    packaged: Commands,
}

impl WholeMenu {
    /// What `chosen` is.
    fn choice(&self, chosen: Chosen) -> Choice {
        match self.filled.verb(chosen).as_deref() {
            Some("rename") => Choice::Rename,
            Some("delete") => Choice::Delete,
            _ => Choice::Run,
        }
    }

    /// Runs `chosen` for `owner` as clicking it does, with Shift and Ctrl down as `shift` and `control` say. `failed` is
    /// told when it fails, and dropped when it is done: for a packaged app's command later, on a thread of the command's.
    fn run(
        &self,
        owner: Hwnd,
        chosen: Chosen,
        shift: bool,
        control: bool,
        failed: impl FnOnce(Error) + Send + 'static,
    ) {
        if let Some(command) = chosen.added() {
            self.packaged.run(command, |error| failed(error.into()));
        } else if let Err(error) = self.filled.run(owner, chosen, shift, control) {
            failed(error.into());
        }
    }
}

/// Windows' context menu for `paths` (in one folder) at a point in the window, in logical pixels. The shell runs what's
/// chosen, except what is Glint's own. `None` when nothing was chosen.
///
/// # Errors
///
/// When the shell can't make the menu, or the window's thread fails.
pub async fn shell_menu(window: Window, paths: Vec<PathBuf>, x: f64, y: f64) -> Result<Option<Chose>, Error> {
    let owner = shell::owner(&window);
    let scale = window.scale_factor().unwrap_or(1.0);
    let at = Point {
        x: saturating_i32((x * scale).round()),
        y: saturating_i32((y * scale).round()),
    };
    let paths = shell::reach(paths).await?;
    shell::on_main(&window, move || show(Hwnd::from_raw(owner), &paths, at)).await?
}

/// Runs on the UI thread: the window that owns the menu gets its messages there, and COM is set up.
///
/// # Errors
///
/// When the items can't be found, or Windows can't make the menu.
fn show(owner: Hwnd, paths: &[PathBuf], at: Point) -> Result<Option<Chose>, Error> {
    let (shift, control) = (input::shift_down(), input::control_down());
    let menu = read(paths, owner, shift)?;
    let Some(chosen) = menu.filled.choose(owner, at) else {
        return Ok(None);
    };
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

/// The shell's menu for `paths` in the window `owner`, with every app's items in it, which can take a second or two.
/// `extended` adds the items that File Explorer has while Shift is held (Copy as path, Open in Terminal…).
///
/// # Errors
///
/// When the items can't be found, or Windows can't make the menu.
fn read(paths: &[PathBuf], owner: Hwnd, extended: bool) -> Result<WholeMenu, Error> {
    if paths.is_empty() {
        return Err(Error::ItemsNotFound);
    }
    // Both at once: each waits for programs to start.
    let packaged = Reading::begin(paths.to_vec(), picture_size(owner));
    // Rename as File Explorer has it: it comes back for Glint's own.
    let mut items = MenuItems::NORMAL | MenuItems::RENAME;
    if extended {
        items = items | MenuItems::EXTENDED;
    }
    let mut filled = ContextMenu::of(&ShellItems::from_paths(paths)?)?
        .shown_in(owner)
        .fill(items)?;
    let packaged = packaged.add_to(&mut filled, PATIENCE);
    Ok(WholeMenu { filled, packaged })
}

/// How large the pictures of a menu in `owner` are, in pixels on a side: 16 at a scale of 100 %.
fn picture_size(owner: Hwnd) -> u16 {
    u16::try_from(16 * owner.dpi().max(96) / 96).unwrap_or(16)
}
