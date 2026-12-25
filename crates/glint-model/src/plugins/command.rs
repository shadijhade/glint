//! The commands that a plugin adds to the right-click menus and the palette, and which menu has one.

use super::{Problem, check_call, extensions};
use crate::custom::{
    CustomCommand, Kinds, LONGEST_LABEL, Menu, Repeat, Scope, hidden_in, label_beside, read_plugin_line,
};
use crate::file_dialog::can_name_a_file;
use crate::text::shortened;
use serde::Deserialize;
use std::cell::LazyCell;
use std::collections::HashSet;
use std::num::NonZeroUsize;
use std::ops::RangeInclusive;

/// The most names that a command is only for the surroundings of ([`PluginCommand::within`]). Each is looked for in every
/// folder above the one that a menu is of.
pub const MOST_NAMES: usize = 10;

/// A command of a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCommand {
    /// What it is called and which menus have it, and the line it runs, if it runs one. Its label is its id, as no other
    /// command of the plugin has it.
    pub command: CustomCommand,
    /// The function of the plugin's code that it calls, in place of running a line.
    pub call: Option<String>,
    /// The extensions of the files it is for, in lower case and without the dot. Without any, it is for whatever its
    /// command says.
    pub types: Vec<String>,
    /// Without any, it is for items anywhere. Else one of these files and folders has to lie beside them or in a folder
    /// above, as a `.git` does in a repository.
    pub within: Vec<String>,
    /// How many items it is for.
    pub count: RangeInclusive<usize>,
    /// Whether its page is shown beside the files that are open, and not in a dialog over them.
    pub is_beside: bool,
}

/// A command as it is written.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Written {
    label: String,
    run: Option<String>,
    call: Option<String>,
    #[serde(default)]
    types: Vec<String>,
    scope: Option<Scope>,
    kinds: Option<Kinds>,
    #[serde(default)]
    within: Vec<String>,
    at_least: Option<NonZeroUsize>,
    at_most: Option<NonZeroUsize>,
    #[serde(default)]
    repeat: Repeat,
    icon: Option<String>,
    #[serde(default)]
    beside: bool,
}

impl Written {
    /// The command it is, after the commands `before` it in its plugin. `has_code` is whether that has any.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in it.
    pub(super) fn read(self, before: &[PluginCommand], has_code: bool) -> Result<PluginCommand, Problem> {
        let label =
            label_beside(before.iter().map(|other| &*other.command.label), &self.label).map_err(Problem::Command)?;
        let (program, args) = match (&self.run, &self.call) {
            (Some(run), None) => read_plugin_line(run).map_err(Problem::Command)?,
            (None, Some(call)) => {
                check_call(call, has_code)?;
                Default::default()
            }
            _ => return Err(Problem::NotOneWay),
        };
        let types = extensions(&self.types)?;
        let is_for_types = !types.is_empty();
        if is_for_types && self.kinds == Some(Kinds::Folders) {
            return Err(Problem::TypesOfFolders);
        }
        if self.within.len() > MOST_NAMES {
            return Err(Problem::TooManyNames);
        }
        if let Some(strange) = self.within.iter().find(|name| !is_name(name)) {
            return Err(Problem::NotAName(shortened(strange, LONGEST_LABEL).into_owned()));
        }
        let count = self.at_least.map_or(1, NonZeroUsize::get)..=self.at_most.map_or(usize::MAX, NonZeroUsize::get);
        if count.is_empty() {
            return Err(Problem::NoCount);
        }
        let by_itself = if is_for_types { Kinds::Files } else { Kinds::default() };
        let kinds = self.kinds.unwrap_or(by_itself);
        // The empty space of a folder is no file, and has no type.
        let by_itself = if is_for_types || kinds == Kinds::Files {
            Scope::Items
        } else {
            Scope::default()
        };
        Ok(PluginCommand {
            command: CustomCommand {
                id: label.clone(),
                label,
                program,
                args,
                scope: self.scope.unwrap_or(by_itself),
                kinds,
                icon: self.icon,
                repeat: self.repeat,
                enabled: true,
            },
            call: self.call,
            types,
            within: self.within,
            count,
            is_beside: self.beside,
        })
    }
}

/// Whether a file or a folder can be called `name`, and whoever reads it sees what it is.
fn is_name(name: &str) -> bool {
    can_name_a_file(name) && !name.ends_with(['.', ' ']) && hidden_in(name).is_none()
}

/// What a menu is of, for the commands that ask.
#[derive(Debug, Clone, Copy)]
pub struct MenuOf<'a> {
    /// Which menu it is.
    pub menu: Menu,
    /// How many items it is of. The menu of a folder itself is of one.
    pub count: usize,
    /// Those of the names in [`PluginCommand::within`] that lie around all of them.
    pub around: &'a HashSet<String>,
}

/// Tells which commands the menu has. `extensions` gives that of each file in lower case, and `None` for a folder. It is
/// only asked for by the first command that is for some types: a menu can be of a hundred thousand files.
pub fn in_menu<'e, E>(of: MenuOf<'_>, extensions: impl FnOnce() -> E) -> impl Fn(&PluginCommand) -> bool
where
    E: Iterator<Item = Option<&'e str>>,
{
    let extensions = LazyCell::new(|| extensions().flatten().collect::<HashSet<_>>());
    move |command| {
        // Whether it is for folders too is in its kinds.
        let is_type = |extension: &&str| command.types.iter().any(|of| of == extension);
        command.command.is_in(of.menu)
            && command.count.contains(&of.count)
            && (command.within.is_empty() || command.within.iter().any(|name| of.around.contains(name)))
            && (of.menu == Menu::Folder || command.types.is_empty() || extensions.iter().all(is_type))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Fault, Part, Plugin};
    use super::*;
    use std::iter;

    /// A plugin with `commands`, the inside of its list.
    ///
    /// # Errors
    ///
    /// As [`Plugin::read`].
    fn read(commands: &str) -> Result<Plugin, Fault> {
        Plugin::read("desk", &format!(r#"{{"main": "main.js", "commands": [{commands}]}}"#))
    }

    fn plugin(commands: &str) -> Plugin {
        read(commands).unwrap_or_else(|fault| panic!("{commands}: {fault:?}"))
    }

    /// What is wrong in a command that has these `keys` beside its label and its function.
    fn problem(keys: &str) -> Problem {
        match read(&format!(r#"{{"label": "A", "call": "a", {keys}}}"#)) {
            Err(Fault::In {
                part: Part::Command,
                number: 1,
                problem,
            }) => problem,
            other => panic!("{keys}: {other:?}"),
        }
    }

    /// The commands in the `menu` of the items with these `extensions`, where these names lie `around` them.
    fn shown<'a>(plugin: &'a Plugin, menu: Menu, extensions: &[Option<&str>], around: &[&str]) -> Vec<&'a str> {
        let around = around.iter().map(|&name| name.to_owned()).collect();
        let count = if menu == Menu::Folder { 1 } else { extensions.len() };
        let is_in = in_menu(
            MenuOf {
                menu,
                count,
                around: &around,
            },
            || extensions.iter().copied(),
        );
        let commands = plugin.commands.iter().filter(|command| is_in(command));
        commands.map(|command| command.command.label.as_str()).collect()
    }

    /// The commands in the menu of these items.
    fn on<'a>(plugin: &'a Plugin, items: &[Option<&str>]) -> Vec<&'a str> {
        shown(
            plugin,
            Menu::Items(Kinds::of(items.iter().map(Option::is_none))),
            items,
            &[],
        )
    }

    #[test]
    fn a_command_for_some_types_is_in_the_menu_of_files_of_those_types_alone() {
        let read = plugin(
            r#"{"label": "Pictures", "call": "a", "types": ["png", "jpg"]},
               {"label": "Pictures and this folder", "call": "a", "types": ["png"], "scope": "both"},
               {"label": "Pictures and folders", "call": "a", "types": ["png"], "kinds": "any"},
               {"label": "Anything", "call": "a"},
               {"label": "Folders", "call": "a", "scope": "items", "kinds": "folders"}"#,
        );
        let (png, jpg, txt, folder) = (Some("png"), Some("jpg"), Some("txt"), None);
        let of_png = [
            "Pictures",
            "Pictures and this folder",
            "Pictures and folders",
            "Anything",
        ];
        assert_eq!(on(&read, &[png, png]), of_png);
        assert_eq!(on(&read, &[png, jpg]), ["Pictures", "Anything"]);
        assert_eq!(on(&read, &[png, txt]), ["Anything"]);
        assert_eq!(on(&read, &[folder]), ["Pictures and folders", "Anything", "Folders"]);
        assert_eq!(on(&read, &[png, folder]), ["Pictures and folders", "Anything"]);
        // A file whose name has no end isn't a folder.
        assert_eq!(on(&read, &[Some("")]), ["Anything"]);
        assert_eq!(on(&read, &[Some(""), folder]), ["Anything"]);
        assert_eq!(
            shown(&read, Menu::Folder, &[], &[]),
            ["Pictures and this folder", "Anything"]
        );
        assert_eq!(
            problem(r#""types": ["png"], "kinds": "folders""#),
            Problem::TypesOfFolders
        );
    }

    #[test]
    fn a_command_for_files_is_not_in_the_menu_of_a_folder_itself() {
        let read = plugin(
            r#"{"label": "Files", "call": "a", "kinds": "files"},
               {"label": "Files and this folder", "call": "a", "kinds": "files", "scope": "both"},
               {"label": "Folders", "call": "a", "kinds": "folders"}"#,
        );
        let (file, folder) = (Some("rs"), None);
        assert_eq!(on(&read, &[file]), ["Files", "Files and this folder"]);
        assert_eq!(on(&read, &[folder]), ["Folders"]);
        assert_eq!(on(&read, &[file, folder]), Vec::<&str>::new());
        assert_eq!(
            shown(&read, Menu::Folder, &[], &[]),
            ["Files and this folder", "Folders"]
        );
    }

    #[test]
    fn the_extensions_are_only_asked_for_when_a_command_is_for_some_types() {
        let read = plugin(r#"{"label": "Anything", "call": "a"}"#);
        let of = MenuOf {
            menu: Menu::Items(Kinds::Files),
            count: 1,
            around: &HashSet::new(),
        };
        let is_in = in_menu(of, || -> iter::Empty<Option<&str>> { panic!("nothing asks for them") });
        assert!(is_in(&read.commands[0]));
    }

    #[test]
    fn a_command_can_be_for_so_many_items() {
        let desk = plugin(
            r#"{"label": "Look", "call": "a", "atMost": 1},
               {"label": "Compare", "call": "a", "atLeast": 2, "atMost": 2},
               {"label": "Join", "call": "a", "atLeast": 2}"#,
        );
        let file = Some("png");
        assert_eq!(on(&desk, &[file]), ["Look"]);
        assert_eq!(on(&desk, &[file; 2]), ["Compare", "Join"]);
        assert_eq!(on(&desk, &[file; 3]), ["Join"]);
        assert_eq!(
            shown(&desk, Menu::Folder, &[], &[]),
            ["Look"],
            "a folder's own menu is of one"
        );
        assert_eq!(problem(r#""atLeast": 3, "atMost": 2"#), Problem::NoCount);
        for keys in [r#""atMost": 0"#, r#""atLeast": 1.5"#, r#""atLeast": "2""#] {
            let written = read(&format!(r#"{{"label": "A", "call": "a", {keys}}}"#));
            assert!(matches!(written, Err(Fault::Json(_))), "{keys}: {written:?}");
        }
    }

    #[test]
    fn a_command_can_be_for_what_lies_beside_a_file_or_below_it() {
        let read = plugin(
            r#"{"label": "Commit", "call": "a", "within": [".git"]},
               {"label": "Build", "call": "a", "within": ["package.json", "Cargo.toml"]},
               {"label": "Anything", "call": "a"}"#,
        );
        for (around, has) in [
            (&[] as &[_], &["Anything"] as &[_]),
            (&[".git"], &["Commit", "Anything"]),
            (&["Cargo.toml"], &["Build", "Anything"]),
            (&["Cargo.toml", ".git"], &["Commit", "Build", "Anything"]),
        ] {
            assert_eq!(shown(&read, Menu::Items(Kinds::Files), &[Some("rs")], around), has);
            assert_eq!(shown(&read, Menu::Folder, &[], around), has);
        }
        for written in ["", ".", "..", "a/b", "*.git", ".git ", "con", "\u{200b}.git"] {
            let keys = format!(r#""within": [".git", "{written}"]"#);
            assert_eq!(problem(&keys), Problem::NotAName(written.to_owned()));
        }
        let names = |count| format!(r#""within": [{}]"#, vec![r#"".git""#; count].join(", "));
        assert_eq!(problem(&names(MOST_NAMES + 1)), Problem::TooManyNames);
        let read = plugin(&format!(r#"{{"label": "A", "call": "a", {}}}"#, names(MOST_NAMES)));
        assert_eq!(read.commands[0].within.len(), MOST_NAMES);
    }
}
