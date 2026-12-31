//! The commands of plugins (`glint_core::plugins`), as rows after the commands the person added.

use super::custom::ICONS;
use super::event::MenuEvent;
use super::parts::Parts;
use super::spec::{Entry, Glyph, Node};
use crate::i18n;
use crate::kit::prelude::*;
use glint_core::plugins::signs;
use glint_model::custom::{Menu, Target};
use glint_model::entries::FileEntry;
use glint_model::plugins::signs::turned;
use glint_model::plugins::{MenuOf, Plugin, PluginCommand, in_menu};
use std::collections::{HashMap, HashSet};
use std::iter;
use std::sync::{Arc, LazyLock};

/// Whether the menu `menu`, of `chosen`, has a command. `around` is what lies around them (`crate::plugins::look_around`).
pub(crate) fn in_menu_of(
    menu: Menu,
    chosen: &[FileEntry],
    around: &HashSet<String>,
) -> impl Fn(&PluginCommand) -> bool {
    let count = chosen.len();
    in_menu(MenuOf { menu, count, around }, || {
        chosen.iter().map(|entry| (!entry.dir).then(|| entry.ext()))
    })
}

/// Whether the menu of a folder has a command. `around` is what lies around the folder.
pub(crate) fn in_folder_menu(around: &HashSet<String>) -> impl Fn(&PluginCommand) -> bool {
    let of = MenuOf {
        menu: Menu::Folder,
        count: 1,
        around,
    };
    in_menu(of, iter::empty)
}

/// The icon a plugin calls `name`: one of those Settings offers for a command, or one of Lucide's, by the name it has there
/// or had once. Where the interface is read from the right, an arrow or a chevron points to the other side.
pub(crate) fn icon_named(name: &str) -> Option<IconName> {
    static BEFORE: LazyLock<HashMap<String, String>> = LazyLock::new(|| signs().before);
    static LUCIDE: LazyLock<HashMap<String, IconName>> = LazyLock::new(|| {
        let named = IconName::ALL.iter().filter_map(|&icon| {
            let path = icon.path();
            let name = path.strip_prefix("icons/")?.strip_suffix(".svg")?;
            Some((name.to_owned(), icon))
        });
        named.collect()
    });
    if let Some(offered) = ICONS.iter().find(|icon| icon.key == name) {
        return Some(offered.icon);
    }
    let name = BEFORE.get(name).map_or(name, String::as_str);
    let other = i18n::is_rtl().then(|| turned(name)).flatten();
    other
        .and_then(|other| LUCIDE.get(&other))
        .or_else(|| LUCIDE.get(name))
        .copied()
}

/// The icon of `command`: the one it names, or that of a terminal.
pub(crate) fn icon_of(command: &PluginCommand) -> IconName {
    let named = command.command.icon.as_deref().and_then(icon_named);
    named.unwrap_or(IconName::SquareTerminal)
}

/// What the row of `command` says.
pub(crate) fn title_of(plugin: &Plugin, command: &PluginCommand) -> SharedString {
    plugin.say(&command.command.label).to_owned().into()
}

/// What choosing `command` of `plugin` asks of the window.
pub(crate) fn event(plugin: &Plugin, command: &PluginCommand, targets: &Arc<[Target]>) -> MenuEvent {
    MenuEvent::PluginCommand {
        plugin: plugin.id.clone(),
        label: command.command.label.clone(),
        title: title_of(plugin, command),
        targets: targets.clone(),
    }
}

/// The rows a menu has for `plugins`, whose commands `is_in` it: a plugin's one command, or a menu of its commands. The
/// targets are only asked for when there are any (`custom::rows`).
pub(super) fn rows(
    plugins: &[Plugin],
    is_in: impl Fn(&PluginCommand) -> bool,
    targets: impl Fn() -> Arc<[Target]>,
) -> Parts {
    let of_one = |plugin: &Plugin| {
        let row = |command: &PluginCommand| {
            let ask = event(plugin, command, &targets());
            Some(Entry::ask(title_of(plugin, command), icon_of(command), ask).node())
        };
        let mut rows: Vec<_> = plugin
            .commands
            .iter()
            .filter(|command| is_in(command))
            .map(row)
            .collect();
        if rows.len() > 1 {
            let name = plugin.title().to_owned();
            Some(Node::menu(name.into(), Glyph::Plugin(plugin.id.clone().into()), rows))
        } else {
            rows.pop().flatten()
        }
    };
    let mut all = Parts::default();
    for plugin in plugins {
        if let Some(node) = of_one(plugin) {
            all.plugin(&plugin.id, node);
        }
    }
    all
}
