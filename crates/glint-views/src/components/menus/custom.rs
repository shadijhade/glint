//! The commands a person added to the right-click menus (Settings → Right-click menu), as rows.

use super::event::MenuEvent;
use super::parts::Parts;
use super::spec::Entry;
use crate::i18n;
use crate::kit::prelude::*;
use glint_model::custom::{CustomCommand, Kinds, Menu, Target};
use glint_model::english;
use glint_model::entries::FileEntry;
use glint_model::menu_rows::MenuRow;
use std::path::PathBuf;
use std::sync::Arc;

/// An icon a command's row can have.
pub(crate) struct RowIcon {
    /// What the settings file calls it.
    pub(crate) key: &'static str,
    pub(crate) icon: IconName,
    /// What it shows, in English.
    shows: &'static str,
}

impl RowIcon {
    const fn new(key: &'static str, icon: IconName, shows: &'static str) -> RowIcon {
        RowIcon { key, icon, shows }
    }

    /// What it shows, as a screen reader names it.
    pub(crate) fn name(&self) -> SharedString {
        i18n::translate(self.shows)
    }
}

/// The icons Settings offers for a command.
pub(crate) const ICONS: [RowIcon; 10] = [
    // For translators: what an icon shows, for a screen reader: one of those a command in the right-click menu can have.
    RowIcon::new("terminal", IconName::SquareTerminal, english!("Terminal")),
    RowIcon::new("code", IconName::CodeXml, english!("Code")),
    RowIcon::new("folder", IconName::Folder, english!("Folder")),
    RowIcon::new("file", IconName::File, english!("File")),
    RowIcon::new("play", IconName::Play, english!("Play")),
    RowIcon::new("wrench", IconName::Wrench, english!("Wrench")),
    // For translators: an icon of a branch as Git has them.
    RowIcon::new("git", IconName::GitBranch, english!("Branch")),
    RowIcon::new("globe", IconName::Globe, english!("Globe")),
    RowIcon::new("archive", IconName::Archive, english!("Archive")),
    RowIcon::new("star", IconName::Star, english!("Star")),
];

/// The icon of `command`: the first for one that has none, or one this version doesn't know.
pub(crate) fn icon_of(command: &CustomCommand) -> &'static RowIcon {
    const FIRST: &RowIcon = &ICONS[0];
    let key = command.icon.as_deref();
    ICONS.iter().find(|icon| Some(icon.key) == key).unwrap_or(FIRST)
}

/// The menu of `chosen`, some files and folders, as the commands know it.
pub(crate) fn menu_of(chosen: &[FileEntry]) -> Menu {
    Menu::Items(Kinds::of(chosen.iter().map(|entry| entry.dir)))
}

/// What a command chosen in the menu of `chosen` runs on.
pub(crate) fn items(chosen: &[FileEntry]) -> Arc<[Target]> {
    let target = |entry: &FileEntry| Target {
        path: entry.path.clone(),
        is_folder: entry.dir,
    };
    chosen.iter().map(target).collect()
}

/// What a command chosen in the menu of the folder at `path` runs on.
pub(crate) fn folder(path: PathBuf) -> Arc<[Target]> {
    Arc::new([Target { path, is_folder: true }])
}

/// What choosing `command` asks of the window.
pub(crate) fn event(command: &CustomCommand, targets: &Arc<[Target]>) -> MenuEvent {
    MenuEvent::CustomCommand {
        id: command.id.clone(),
        targets: targets.clone(),
    }
}

/// The rows `menu` has for `commands`, in the person's order. `targets` is only asked for when there are any: a menu
/// can be of a hundred thousand files, which the rows share.
pub(super) fn rows(commands: &[CustomCommand], menu: Menu, targets: impl FnOnce() -> Arc<[Target]>) -> Parts {
    let mut rows = Parts::default();
    let mut shown = commands.iter().filter(|command| command.is_in(menu)).peekable();
    if shown.peek().is_none() {
        return rows;
    }
    let targets = targets();
    for command in shown {
        let label = command.label.clone().into();
        let row = Entry::ask(label, icon_of(command).icon, event(command, &targets));
        rows.row(MenuRow::Commands, row.node());
    }
    rows
}
