//! Windows' own context menu, File Explorer's "Show more options": the shell's verbs and every app's (7-Zip,
//! Git, an editor, an antivirus…) for what's chosen, drawn by Windows and run by the shell, as there.
//!
//! [`shell_menu`] shows it alone, on the UI thread. [`SideMenu`] shows it beside a menu of Glint's, on a thread of its
//! own.

mod side;

pub use glint_win::menu::{MenuKey, has_pointer};
pub use side::{Area, Place, Said, SideMenu};

use crate::host::Window;
use crate::shell::{self, Error};
use glint_model::num::saturating_i32;
use glint_win::input;
use glint_win::shell::{Chosen, ContextMenu, FilledMenu, MenuItems, ShellItems};
use glint_win::window::{Hwnd, Point};
use std::path::PathBuf;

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

impl Choice {
    /// What `chosen` in `menu` is.
    fn of(menu: &FilledMenu, chosen: Chosen) -> Self {
        match menu.verb(chosen).as_deref() {
            Some("rename") => Self::Rename,
            Some("delete") => Self::Delete,
            _ => Self::Run,
        }
    }
}

/// Windows' context menu for `paths` (in one folder) at a point in the window, in logical pixels. The shell runs what's
/// chosen, except what is Glint's own. `None` when nothing was chosen.
///
/// # Errors
///
/// When the shell can't make the menu or run what was chosen, or the window's thread fails.
pub async fn shell_menu(window: Window, paths: Vec<PathBuf>, x: f64, y: f64) -> Result<Option<Choice>, Error> {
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
/// When the items can't be found, or Windows can't make or show the menu or run its command.
fn show(owner: Hwnd, paths: &[PathBuf], at: Point) -> Result<Option<Choice>, Error> {
    let (shift, control) = (input::shift_down(), input::control_down());
    let filled = read(paths, shift)?;
    let Some(chosen) = filled.choose(owner, at) else {
        return Ok(None);
    };
    let choice = Choice::of(&filled, chosen);
    if choice == Choice::Run {
        filled.run(owner, chosen, shift, control)?;
    }
    Ok(Some(choice))
}

/// The shell's menu for `paths`, with every app's items in it, which can take a second. `extended` adds the items that
/// File Explorer has while Shift is held (Copy as path, Open in Terminal…).
///
/// # Errors
///
/// When the items can't be found, or Windows can't make the menu.
fn read(paths: &[PathBuf], extended: bool) -> Result<FilledMenu, Error> {
    if paths.is_empty() {
        return Err(Error::ItemsNotFound);
    }
    // Rename as File Explorer has it: it comes back for Glint's own.
    let mut items = MenuItems::NORMAL | MenuItems::RENAME;
    if extended {
        items = items | MenuItems::EXTENDED;
    }
    Ok(ContextMenu::of(&ShellItems::from_paths(paths)?)?.fill(items)?)
}
