//! The commands of plugins (`glint_core::plugins`), as rows after the commands the person added.

use super::custom::icon_of;
use super::event::MenuEvent;
use super::spec::{Entry, Node};
use crate::kit::prelude::*;
use glint_model::custom::{Menu, Target};
use glint_model::entries::FileEntry;
use glint_model::plugins::{Plugin, PluginCommand, in_menu};
use std::iter;
use std::sync::Arc;

/// Whether the menu `menu`, of `chosen`, has a command.
pub(crate) fn in_menu_of(menu: Menu, chosen: &[FileEntry]) -> impl Fn(&PluginCommand) -> bool {
    in_menu(menu, || chosen.iter().map(FileEntry::ext))
}

/// Whether the menu of a folder has a command.
pub(crate) fn in_folder_menu() -> impl Fn(&PluginCommand) -> bool {
    in_menu(Menu::Folder, iter::empty)
}

/// What choosing `command` of `plugin` asks of the window.
pub(crate) fn event(plugin: &Plugin, command: &PluginCommand, targets: &Arc<[Target]>) -> MenuEvent {
    MenuEvent::PluginCommand {
        plugin: plugin.id.clone(),
        label: command.command.label.clone(),
        targets: targets.clone(),
    }
}

/// The rows a menu has for `plugins`, whose commands `is_in` it: a plugin's one command, or a menu of its commands. The
/// targets are only asked for when there are any (`custom::rows`).
pub(super) fn rows(
    plugins: &[Plugin],
    is_in: impl Fn(&PluginCommand) -> bool,
    targets: impl Fn() -> Arc<[Target]>,
) -> Vec<Option<Node>> {
    let of_one = |plugin: &Plugin| {
        let row = |command: &PluginCommand| {
            let label = command.command.label.clone().into();
            let icon = icon_of(&command.command).icon;
            Some(Entry::ask(label, icon, event(plugin, command, &targets())).node())
        };
        let mut rows: Vec<_> = plugin
            .commands
            .iter()
            .filter(|command| is_in(command))
            .map(row)
            .collect();
        if rows.len() > 1 {
            Some(Node::menu(plugin.name.clone().into(), IconName::Puzzle, rows))
        } else {
            rows.pop().flatten()
        }
    };
    plugins.iter().filter_map(of_one).map(Some).collect()
}
