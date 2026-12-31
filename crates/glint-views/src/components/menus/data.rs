//! What the menus read that isn't in the explorer: the editors and terminals found on this PC, the kinds File
//! Explorer's New menu has, the plugins, the tags on the items, the next Undo, the paired PCs.
//!
//! The first two come from glint-core, read in the background ([`Sources`]) when the host is made and again each time
//! a menu opens, so a menu never waits: it shows what was last read. Windows' own menu comes from there too, when it is
//! asked for ([`windows`](super::windows)). Tests give [`Sources`] fakes. The plugins are those of `crate::plugins`, which
//! are read again then as well.

use super::alone::{Engine, MenusAlone};
use super::windows::ReadMenu;
use crate::components::row_facts;
use crate::dialogs::action_run::CoreError;
use crate::explorer::UndoWhat;
use glint_core::newmenu::NewKind;
use glint_core::openers::Opener;
use glint_model::custom::CustomCommand;
use glint_model::marks::{Label, Marks};
use glint_model::menu_rows::MenuRows;
use glint_model::plugins::Plugin;
use gpui_kit::App;
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// Everything the menus need that no service of the app holds yet.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuData {
    /// Editors and terminals on this PC, for "Open in".
    pub openers: Vec<Opener>,
    /// The kinds of file Windows' New menu has.
    pub new_kinds: Vec<NewKind>,
    /// The plugins that can be used, whose commands the menus have.
    pub plugins: Arc<[Plugin]>,
    /// What lies around all that the menu is for, of the names that some of those commands are only for
    /// (`crate::plugins::look_around`). The host looks each time a menu is asked for.
    pub around: HashSet<String>,
    /// The tags each item has, by its path in lower case: what the rows read, for the items the menu is about. An item
    /// not read yet is missing.
    pub tags: HashMap<String, Vec<String>>,
    /// What each item is marked with, by its path in lower case (`RowFacts::marks_among`). An item not read yet is
    /// missing, and counts as having no marks: nothing is read from the disk to open a menu.
    pub marks: HashMap<String, Marks>,
    /// The labels of Settings (`state::settings(cx).labels`), in their order: the row of dots.
    pub labels: Vec<Label>,
    /// What Undo would take back, or None when there is nothing to undo.
    /// The host fills it from the explorer each time a folder menu opens.
    pub undo: Option<UndoWhat>,
    /// What Redo would do again, filled as `undo` is.
    pub redo: Option<UndoWhat>,
    /// The patterns of "Rename as" and the names of New's quick folders, from Settings (`quick_renames`,
    /// `quick_folders`): the host fills them each time a menu opens.
    pub quick_renames: Vec<String>,
    pub quick_folders: Vec<String>,
    /// The commands the person added to the menus, from Settings (`custom_commands`), filled with them.
    pub custom: Vec<CustomCommand>,
    /// What the person changed about the menus' rows, from Settings (`menu_rows`), filled with them.
    pub rows: MenuRows,
    /// When the menu opened, Unix milliseconds: what `{now}` in their rows stands for, so a row does what it says.
    pub now: i64,
}

impl MenuData {
    /// Takes the marks (and so the tags) read so far for `paths` as [`MenuData::marks`] and [`MenuData::tags`], and the
    /// labels of Settings. The file list reads the marks of the rows it shows and of what is selected
    /// (`components::row_facts`), so by the time a menu opens they are there; `MenuHost` calls this on the data of
    /// the item menu it is making, with the paths the menu is about. An item not read yet is left out and counts as
    /// having no marks. Nothing is read from the disk.
    pub fn read_tags<'a>(&mut self, cx: &App, paths: impl IntoIterator<Item = &'a str>) {
        self.marks = row_facts::try_shared(cx)
            .map(|facts| facts.read(cx).marks_among(paths))
            .unwrap_or_default();
        self.tags = self
            .marks
            .iter()
            .map(|(path, marks)| (path.clone(), marks.tags.clone()))
            .collect();
        self.labels = crate::state::try_settings(cx)
            .map(|s| s.labels.clone())
            .unwrap_or_default();
    }

    /// Takes the quick renames, the quick folders, the person's own commands and their choice of rows from Settings, and
    /// the time now for the rows of the first two.
    pub fn read_quick(&mut self, cx: &App) {
        if let Some(settings) = crate::state::try_settings(cx) {
            self.quick_renames.clone_from(&settings.quick_renames);
            self.quick_folders.clone_from(&settings.quick_folders);
            self.custom.clone_from(&settings.custom_commands);
            self.rows.clone_from(&settings.menu_rows);
        }
        self.now = glint_model::format::now_ms();
    }
}

/// A boxed async read.
pub(super) type Fut<T> = Pin<Box<dyn Future<Output = Result<T, CoreError>> + Send>>;

/// Where the two lists and Windows' own menu come from: glint-core in the app, fakes in tests.
#[derive(Clone)]
pub struct Sources {
    /// `openers::openers`.
    pub openers: Arc<dyn Fn() -> Fut<Vec<Opener>> + Send + Sync>,
    /// `newmenu::new_kinds`.
    pub new_kinds: Arc<dyn Fn() -> Fut<Vec<NewKind>> + Send + Sync>,
    /// `shellmenu::SideMenu`.
    pub windows_menu: ReadMenu,
    /// `shellmenu::AloneMenu`.
    pub alone: Arc<dyn MenusAlone>,
    /// `desktop::has_screen_reader`.
    pub has_screen_reader: fn() -> bool,
}

impl Sources {
    /// glint-core.
    #[must_use]
    pub fn core() -> Sources {
        Sources {
            openers: Arc::new(|| {
                Box::pin(async {
                    glint_core::openers::openers()
                        .await
                        .map_err(|e| CoreError::Lost(e.to_string()))
                })
            }),
            new_kinds: Arc::new(|| {
                Box::pin(async { glint_core::newmenu::new_kinds().await.map_err(CoreError::failed) })
            }),
            windows_menu: Self::core_menu(),
            alone: Arc::new(Engine),
            has_screen_reader: glint_win::desktop::has_screen_reader,
        }
    }

    /// Nothing found anywhere (a PC with no editors and no New kinds).
    #[cfg(test)]
    #[must_use]
    pub fn empty() -> Sources {
        Sources {
            openers: Arc::new(|| Box::pin(async { Ok(Vec::new()) })),
            new_kinds: Arc::new(|| Box::pin(async { Ok(Vec::new()) })),
            windows_menu: Self::core_menu(),
            alone: Arc::new(Engine),
            has_screen_reader: || false,
        }
    }
}
