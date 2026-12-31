//! Windows' own context menu, File Explorer's "Show more options": the shell's verbs and every app's (7-Zip,
//! Git, an editor, an antivirus…) for what's chosen or for a folder's empty space, drawn by Windows and run by the shell,
//! as there.
//!
//! [`AloneMenu`] shows it alone, on the UI thread. [`SideMenu`] shows it beside a menu of Glint's, on a thread of its
//! own.
//!
//! The commands that packaged apps have for File Explorer's own menu are in both, since Windows leaves them out of the
//! menu it makes for a program (`packaged`).

mod alone;
mod packaged;
mod side;

pub use alone::{AloneMenu, Chose, Opening};
pub use glint_win::menu::{MenuKey, has_pointer};
pub use side::{Area, Place, Said, SideMenu};

use crate::newmenu::{self, NewKind};
use crate::remote::smb::Refusal;
use crate::shell::{self, Error};
use glint_win::menu::{Entry, Look};
use glint_win::shell::{Chosen, ContextMenu, FilledMenu, MenuItems, ShellItems};
use glint_win::window::Hwnd;
use packaged::{Commands, Reading};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

/// How long the commands of packaged apps get once the shell has its own items. An app that isn't running yet takes a few
/// hundred milliseconds.
const PATIENCE: Duration = Duration::from_secs(1);

/// The number of the row that a menu ends with ([`WholeMenu::end_with`]). The commands of packaged apps count from zero, and
/// no menu has this many.
const LAST: u32 = 0x7FFF;

/// What Windows' menu is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    /// The items, all in one folder, or the folder alone.
    paths: Arc<[PathBuf]>,
    kind: Kind,
}

/// What the paths of a [`Subject`] are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// Items chosen in a list. Glint renames and deletes them itself.
    Chosen,
    /// A folder or a drive that isn't in the list shown, such as one in the sidebar. The shell does all with it.
    Place,
    /// The folder that is shown, for the empty space in it. Glint makes what is new there itself.
    Space,
}

impl Subject {
    /// Items chosen in a list, all of them in one folder.
    #[must_use]
    pub fn chosen(paths: Arc<[PathBuf]>) -> Self {
        Self {
            paths,
            kind: Kind::Chosen,
        }
    }

    /// The folder or drive at `path`, which isn't in the list shown.
    #[must_use]
    pub fn place(path: PathBuf) -> Self {
        Self {
            paths: [path].into(),
            kind: Kind::Place,
        }
    }

    /// The empty space in `folder`, the one that is shown.
    #[must_use]
    pub fn space(folder: PathBuf) -> Self {
        Self {
            paths: [folder].into(),
            kind: Kind::Space,
        }
    }

    /// Whether it is several items.
    #[must_use]
    pub fn is_several(&self) -> bool {
        self.paths.len() > 1
    }

    /// The paths of the items, or of the folder.
    #[must_use]
    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    /// The one item that was chosen in a list. None for several, and for a folder.
    #[must_use]
    pub fn chosen_item(&self) -> Option<&Path> {
        match &*self.paths {
            [only] if self.kind == Kind::Chosen => Some(only),
            _ => None,
        }
    }

    /// This with its paths as Windows reaches them ([`shell::reached`]).
    ///
    /// # Errors
    ///
    /// As [`shell::reached`].
    fn reached(self) -> Result<Self, Refusal> {
        let paths = shell::reached(self.paths.to_vec())?.into();
        Ok(Self { paths, ..self })
    }
}

/// What was chosen in Windows' menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Rename, which is left to Glint's own, with Undo.
    Rename,
    /// Delete, which is left to Glint's own, with Undo.
    Delete,
    /// A new folder, which is left to Glint's own, with Undo.
    NewFolder,
    /// A new text document, which is left to Glint's own, with Undo.
    NewTextDocument,
    /// A new file of a kind that Glint makes too, which is left to its own, with Undo.
    NewFile(NewKind),
    /// The row that a menu shown in place of Glint's ends with: Glint's menu for the same.
    GlintsMenu,
    /// Any other item, which the shell runs.
    Run,
}

/// The shell's menu with the commands of packaged apps in it.
#[derive(Debug)]
struct WholeMenu {
    /// What it is for.
    kind: Kind,
    filled: FilledMenu,
    packaged: Commands,
}

impl WholeMenu {
    /// Adds a row that says `title` at the end, after a line. It is [`Choice::GlintsMenu`].
    fn end_with(&mut self, title: String) {
        // The menu is Windows' own without it.
        let _ = self.filled.add_last(Entry::Command(Look::plain(title), LAST));
    }

    /// What `chosen` is.
    fn choice(&self, chosen: Chosen) -> Choice {
        if chosen.added() == Some(LAST) {
            return Choice::GlintsMenu;
        }
        let verb = self.filled.verb(chosen).unwrap_or_default();
        match (self.kind, verb.as_str()) {
            (Kind::Chosen, "rename") => Choice::Rename,
            (Kind::Chosen, "delete") => Choice::Delete,
            (Kind::Space, "newfolder") => Choice::NewFolder,
            (Kind::Space, ".txt") => Choice::NewTextDocument,
            // The New menu names each kind of file by its extension.
            (Kind::Space, ext) if ext.starts_with('.') => newmenu::kind(ext).map_or(Choice::Run, Choice::NewFile),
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

/// The shell's menu for `subject` in the window `owner`, with every app's items in it, which can take a second or two.
/// `extended` adds the items that File Explorer has while Shift is held (Copy as path, Open in Terminal…).
///
/// # Errors
///
/// When the items can't be found, or Windows can't make the menu.
fn read(subject: &Subject, owner: Hwnd, extended: bool) -> Result<WholeMenu, Error> {
    let Subject { paths, kind } = subject;
    let first = paths.first().ok_or(Error::ItemsNotFound)?;
    // Both at once: each waits for programs to start.
    let packaged = Reading::begin(subject.clone(), picture_size(owner));
    let mut items = MenuItems::NORMAL;
    if *kind == Kind::Chosen {
        // Rename as File Explorer has it: it comes back for Glint's own.
        items = items | MenuItems::RENAME;
    }
    if extended {
        items = items | MenuItems::EXTENDED;
    }
    let menu = match kind {
        Kind::Chosen | Kind::Place => ContextMenu::of(&ShellItems::from_paths(paths)?)?,
        Kind::Space => ContextMenu::of_space(first)?,
    };
    let mut filled = menu.shown_in(owner).fill(items)?;
    let packaged = packaged.add_to(&mut filled, PATIENCE);
    Ok(WholeMenu {
        kind: *kind,
        filled,
        packaged,
    })
}

/// How large the pictures of a menu in `owner` are, in pixels on a side: 16 at a scale of 100 %.
fn picture_size(owner: Hwnd) -> u16 {
    u16::try_from(16 * owner.dpi().max(96) / 96).unwrap_or(16)
}
