//! Windows' own context menu, File Explorer's "Show more options": the shell's verbs and every app's (7-Zip,
//! Git, an editor, an antivirus…) for what's chosen, drawn by Windows and run by the shell, as there.

use crate::host::Window;
use crate::shell::{self, Error};
use glint_model::num::saturating_i32;
use std::path::PathBuf;

/// Windows' context menu for `paths` (in one folder) at a point in the window, in logical pixels. The shell runs
/// what's chosen, except Rename and Delete, which come back ("rename", "delete") for Glint's own, with
/// Undo; "none" when nothing was chosen, otherwise the item's verb ("open", "7-zip.extract"…) or "other".
///
/// # Errors
///
/// When the shell can't make the menu or run what was chosen, or the window's thread fails.
pub async fn shell_menu(window: Window, paths: Vec<PathBuf>, x: f64, y: f64) -> Result<String, Error> {
    let owner = shell::owner(&window);
    let scale = window.scale_factor().unwrap_or(1.0);
    let (x, y) = (saturating_i32((x * scale).round()), saturating_i32((y * scale).round()));
    shell::on_main(&window, move || imp::show(owner, &paths, x, y)).await?
}

mod imp {
    use super::Error;
    use glint_win::input;
    use glint_win::shell::{ContextMenu, MenuItems, ShellItems};
    use glint_win::window::{Hwnd, Point};
    use std::path::PathBuf;

    /// Runs on the UI thread: the window that owns the menu gets its messages there, and COM is set up.
    ///
    /// # Errors
    ///
    /// When the items can't be found, or Windows can't make or show the menu or run its command.
    pub(super) fn show(owner: isize, paths: &[PathBuf], x: i32, y: i32) -> Result<String, Error> {
        if paths.is_empty() {
            return Err(Error::ItemsNotFound);
        }
        let owner = Hwnd::from_raw(owner);
        let menu = ContextMenu::of(&ShellItems::from_paths(paths)?)?;
        let (shift, control) = (input::shift_down(), input::control_down());
        // Rename as File Explorer has it (it comes back for Glint's own), and with Shift held, Windows'
        // extended verbs too (Copy as path, Open in Terminal…).
        let items = MenuItems::NORMAL | MenuItems::RENAME | if shift { MenuItems::EXTENDED } else { MenuItems::NORMAL };
        let Some(chosen) = menu.choose(owner, Point { x, y }, items)? else {
            return Ok("none".to_string());
        };
        let verb = menu.verb(&chosen);
        if let Some(own @ ("rename" | "delete")) = verb.as_deref() {
            return Ok(own.to_string());
        }
        menu.run(owner, chosen, shift, control)?;
        Ok(verb.unwrap_or_else(|| "other".into()))
    }
}
