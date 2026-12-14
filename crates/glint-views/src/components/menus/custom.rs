//! The icons of the commands a person added to the right-click menus (Settings → Files → Right-click menu).

use crate::i18n;
use crate::kit::prelude::*;
use glint_model::custom::CustomCommand;
use glint_model::english;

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
