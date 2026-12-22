//! Plugins: folders that add commands to the right-click menus. The `plugin.json` in one says what it is called, what
//! its commands are for and what they run (docs/plugins.md).
//!
//! That file is read here, and what a menu has of the commands is chosen. `glint_core::plugins` finds the folders and
//! runs the commands, once the person has allowed the files that are in the plugin's folder.

use crate::custom::{
    CustomCommand, Kinds, LONGEST_LABEL, MOST_COMMANDS, Menu, Problem, Repeat, Scope, label_beside, read_plugin_line,
};
use crate::store::clean_name;
use crate::text::shortened;
use serde::Deserialize;
use std::cell::LazyCell;
use std::collections::HashSet;

/// The file that makes a folder a plugin.
pub const MANIFEST: &str = "plugin.json";

/// The most characters that are said of what is wrong in a [`MANIFEST`]. The parser quotes a word of it whole.
const LONGEST_FAULT: usize = 200;

/// A plugin, as its [`MANIFEST`] has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    /// The name of its folder, which no other plugin has.
    pub id: String,
    /// What it is called: as its folder is, when it doesn't say.
    pub name: String,
    /// Its commands, in its own order. There is at least one.
    pub commands: Vec<PluginCommand>,
}

/// A command of a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginCommand {
    /// What it runs, and which menus have it. Its label is its id, as no other command of the plugin has it.
    pub command: CustomCommand,
    /// The extensions of the files it is for, in lower case and without the dot. Without any, it is for whatever its
    /// command says.
    pub types: Vec<String>,
}

/// What is wrong in a [`MANIFEST`]. Settings words it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// It isn't JSON, or not the JSON of a plugin: what and where, as the parser says it.
    Json(String),
    /// It has no commands.
    NoCommands,
    /// It has over [`MOST_COMMANDS`].
    TooManyCommands,
    /// A command can't be kept as it is written.
    Command {
        /// Which one, counted from 1.
        number: usize,
        /// Why.
        problem: Problem,
    },
}

/// A [`MANIFEST`] as it is written. Keys that aren't here are for a later version of Glint, or a mistake.
#[derive(Deserialize)]
struct Written {
    name: Option<String>,
    #[serde(default)]
    commands: Vec<WrittenCommand>,
}

/// A command as it is written.
#[derive(Deserialize)]
struct WrittenCommand {
    label: String,
    run: String,
    #[serde(default)]
    types: Vec<String>,
    scope: Option<Scope>,
    #[serde(default)]
    kinds: Kinds,
    #[serde(default)]
    repeat: Repeat,
    icon: Option<String>,
}

impl Plugin {
    /// The plugin in the folder called `id`, whose [`MANIFEST`] has `text`.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in it.
    pub fn read(id: &str, text: &str) -> Result<Self, Fault> {
        // Some editors start a file with a mark of its encoding.
        let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
        let written: Written = serde_json::from_str(text)
            .map_err(|error| Fault::Json(shortened(&error.to_string(), LONGEST_FAULT).into_owned()))?;
        if written.commands.is_empty() {
            return Err(Fault::NoCommands);
        }
        if written.commands.len() > MOST_COMMANDS {
            return Err(Fault::TooManyCommands);
        }
        let mut commands = Vec::with_capacity(written.commands.len());
        for (before, command) in written.commands.into_iter().enumerate() {
            let command = command.read(&commands).map_err(|problem| Fault::Command {
                number: before + 1,
                problem,
            })?;
            commands.push(command);
        }
        let name = written.name.map(|name| clean_name(&name, LONGEST_LABEL));
        Ok(Self {
            id: id.to_owned(),
            name: name.filter(|name| !name.is_empty()).unwrap_or_else(|| id.to_owned()),
            commands,
        })
    }

    /// The command called `label`.
    #[must_use]
    pub fn command(&self, label: &str) -> Option<&PluginCommand> {
        self.commands.iter().find(|command| command.command.label == label)
    }
}

impl WrittenCommand {
    /// The command it is, after the commands `before` it in its plugin.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong in it.
    fn read(self, before: &[PluginCommand]) -> Result<PluginCommand, Problem> {
        let label = label_beside(before.iter().map(|other| &other.command), &self.label)?;
        let (program, args) = read_plugin_line(&self.run)?;
        let types = self
            .types
            .iter()
            .map(|of| extension(of))
            .collect::<Result<Vec<_>, _>>()?;
        let is_for_types = !types.is_empty();
        Ok(PluginCommand {
            command: CustomCommand {
                id: label.clone(),
                label,
                program,
                args,
                // The empty space of a folder has no type.
                scope: self
                    .scope
                    .unwrap_or(if is_for_types { Scope::Items } else { Scope::Both }),
                kinds: if is_for_types { Kinds::Files } else { self.kinds },
                icon: self.icon,
                repeat: self.repeat,
                enabled: true,
            },
            types,
        })
    }
}

/// The extension that `written` stands for: "png", ".PNG" and "*.png" are one.
///
/// # Errors
///
/// When no file's name can end like it.
fn extension(written: &str) -> Result<String, Problem> {
    let of = written.trim().trim_start_matches(['*', '.']).to_lowercase();
    // What comes after the last dot of a name has none, and a name has none of the others.
    if of.is_empty() || of.contains(['.', '*', '?', '/', '\\', ':', '|', '<', '>', '"', ',', ';', ' ']) {
        return Err(Problem::NotAnExtension(shortened(written, LONGEST_LABEL).into_owned()));
    }
    Ok(of)
}

/// Tells which commands `menu` has. `extensions` gives those of the menu's items, in lower case, and is only asked for
/// by the first command that is for some types: a menu can be of a hundred thousand files.
pub fn in_menu<'e, E>(menu: Menu, extensions: impl FnOnce() -> E) -> impl Fn(&PluginCommand) -> bool
where
    E: Iterator<Item = &'e str>,
{
    let extensions = LazyCell::new(|| extensions().collect::<HashSet<_>>());
    move |command| {
        let is_type = |extension: &&str| command.types.iter().any(|of| of == extension);
        command.command.is_in(menu)
            && (menu == Menu::Folder || command.types.is_empty() || extensions.iter().all(is_type))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::custom::{LONGEST_LINE, Target, runs};
    use std::iter;
    use std::path::Path;

    /// A manifest with `commands`, the inside of its list.
    fn manifest(commands: &str) -> String {
        format!(r#"{{"commands": [{commands}]}}"#)
    }

    fn plugin(commands: &str) -> Plugin {
        Plugin::read("picture-tools", &manifest(commands)).unwrap_or_else(|fault| panic!("{commands}: {fault:?}"))
    }

    fn fault(commands: &str) -> Fault {
        Plugin::read("picture-tools", &manifest(commands)).expect_err(commands)
    }

    /// What is wrong with the one command `command`.
    fn problem(command: &str) -> Problem {
        match fault(command) {
            Fault::Command { number: 1, problem } => problem,
            other => panic!("{command}: {other:?}"),
        }
    }

    fn labels(plugin: &Plugin) -> Vec<&str> {
        plugin.commands.iter().map(|of| of.command.label.as_str()).collect()
    }

    #[test]
    fn a_manifest_is_read_as_the_docs_have_it() {
        let text = r#"{
            "name": "Picture  tools",
            "commands": [{
                "label": "Resize to half",
                "types": ["png", ".JPG", "*.jpeg"],
                "run": "powershell.exe -NoProfile -File {plugin}/half.ps1 {paths}",
                "repeat": "once",
                "icon": "wrench"
            }, {
                "label": "Open a prompt here",
                "scope": "folders",
                "run": "cmd.exe /K cd {folder}"
            }]
        }"#;
        // As Windows' Notepad saves it, with a mark before the text.
        let read = Plugin::read("picture-tools", &format!("\u{FEFF}{text}")).expect("a manifest without a fault");
        assert_eq!(
            (read.id.as_str(), read.name.as_str()),
            ("picture-tools", "Picture tools")
        );
        assert_eq!(labels(&read), ["Resize to half", "Open a prompt here"]);
        let resize = read.command("Resize to half").expect("it was read");
        assert_eq!(resize.types, ["png", "jpg", "jpeg"]);
        assert_eq!(
            resize.command,
            CustomCommand {
                id: "Resize to half".into(),
                label: "Resize to half".into(),
                program: "powershell.exe".into(),
                args: ["-NoProfile", "-File", "{plugin}/half.ps1", "{paths}"]
                    .map(Into::into)
                    .into(),
                scope: Scope::Items,
                kinds: Kinds::Files,
                icon: Some("wrench".into()),
                repeat: Repeat::Once,
                enabled: true,
            }
        );
        assert_eq!(read.commands[1].command.scope, Scope::Folders);
        assert!(
            read.command("resize to half").is_none(),
            "a command goes by its exact label"
        );
    }

    /// The plugin people start from, which docs/plugins.md shows whole.
    #[test]
    fn the_example_in_the_docs_is_a_plugin() {
        let example = include_str!("../../../docs/plugins/picture-tools/plugin.json");
        let read = Plugin::read("picture-tools", example).expect("a manifest without a fault");
        assert_eq!(
            (read.name.as_str(), labels(&read)),
            ("Picture tools", vec!["Resize to half"])
        );
        let page = include_str!("../../../docs/plugins.md");
        assert!(page.contains(example.trim_end()), "the page shows another one");
    }

    #[test]
    fn a_plugin_that_says_no_name_is_called_as_its_folder_is() {
        for name in ["", r#""name": null,"#, r#""name": "  ","#] {
            let text = format!(r#"{{{name} "commands": [{{"label": "A", "run": "a.exe"}}]}}"#);
            assert_eq!(
                Plugin::read("tools", &text).map(|plugin| plugin.name),
                Ok("tools".into())
            );
        }
    }

    #[test]
    fn keys_of_a_later_version_are_left_alone() {
        let text = r#"{"previews": [{"types": ["psd"]}], "commands": [{"label": "A", "run": "a.exe", "column": 1}]}"#;
        assert_eq!(Plugin::read("a", text).map(|plugin| plugin.commands.len()), Ok(1));
        assert_eq!(
            Plugin::read("a", r#"{"previews": []}"#),
            Err(Fault::NoCommands),
            "it has nothing for this version"
        );
    }

    #[test]
    fn what_is_wrong_in_the_json_is_said_with_its_place() {
        let said = |text: &str| match Plugin::read("a", text) {
            Err(Fault::Json(said)) => said,
            other => panic!("{text}: {other:?}"),
        };
        assert_eq!(said("{\n  \"name\": \"A\",\n}"), "trailing comma at line 3 column 1");
        assert_eq!(
            said(r#"{"commands": [{"run": "a.exe"}]}"#),
            "missing field `label` at line 1 column 30"
        );
        let scope = said(r#"{"commands": [{"label": "A", "run": "a.exe", "scope": "files"}]}"#);
        assert!(
            scope.starts_with("unknown variant `files`, expected one of `items`"),
            "{scope}"
        );
    }

    #[test]
    fn a_command_that_cannot_be_kept_is_named_by_its_place() {
        let two = r#"{"label": "Convert", "run": "a.exe"}, {"label": " CONVERT", "run": "b.exe"}"#;
        assert_eq!(
            fault(two),
            Fault::Command {
                number: 2,
                problem: Problem::DuplicateLabel
            }
        );
        assert_eq!(problem(r#"{"label": " ", "run": "a.exe"}"#), Problem::EmptyLabel);
        assert_eq!(problem(r#"{"label": "A", "run": ""}"#), Problem::EmptyProgram);
        assert_eq!(
            problem(r#"{"label": "A", "run": "a.exe {plugins}"}"#),
            Problem::UnknownToken("plugins".into())
        );
        assert_eq!(
            problem(r#"{"label": "A", "run": "{plugins}/a.exe"}"#),
            Problem::UnknownToken("plugins".into())
        );
        assert_eq!(
            problem(r#"{"label": "A", "run": "{path} {plugin}"}"#),
            Problem::ProgramHasToken("path".into())
        );
        assert_eq!(fault(""), Fault::NoCommands);
        let many = iter::repeat_n(r#"{"label": "A", "run": "a.exe"}"#, MOST_COMMANDS + 1);
        assert_eq!(fault(&many.collect::<Vec<_>>().join(",")), Fault::TooManyCommands);
    }

    /// The person is asked to allow the line as it is drawn.
    #[test]
    fn a_line_that_would_draw_as_another_is_refused() {
        for (written, hidden) in [
            ("\\u202E", '\u{202E}'),
            ("\\u2066", '\u{2066}'),
            ("\\u200F", '\u{200F}'),
            ("\\n", '\n'),
            ("\\u2028", '\u{2028}'),
            ("\\u0000", '\0'),
            // Drawn as nothing at all, some of them written as two units.
            ("\\u200B", '\u{200B}'),
            ("\\u00AD", '\u{AD}'),
            ("\\u034F", '\u{34F}'),
            ("\\uFEFF", '\u{FEFF}'),
            ("\\uFE0F", '\u{FE0F}'),
            ("\\uDB40\\uDC41", '\u{E0041}'),
            // No characters.
            ("\\uFFFF", '\u{FFFF}'),
            ("\\u1CBB", '\u{1CBB}'),
            // Drawn as a space, and no space for whoever parts the line.
            ("\\u00A0", '\u{A0}'),
            ("\\u3000", '\u{3000}'),
            ("\\u3164", '\u{3164}'),
            ("\\u2800", '\u{2800}'),
        ] {
            assert_eq!(
                problem(&format!(r#"{{"label": "A", "run": "a.exe {written} b"}}"#)),
                Problem::HiddenCharacter(hidden)
            );
        }
        assert_eq!(
            plugin(r#"{"label": "A", "run": "a.exe\tb.png größe.png 大小.png हिंदी.png gro\u0308ße.png 𞤀.png 🖼.png"}"#)
                .commands[0]
                .command
                .args,
            [
                "b.png",
                "größe.png",
                "大小.png",
                "हिंदी.png",
                "gro\u{308}ße.png",
                "𞤀.png",
                "🖼.png"
            ],
            "letters, marks and pictures"
        );
    }

    /// What comes after a gap as wide as the question would be on another row of it, out of sight.
    #[test]
    fn a_wide_gap_in_a_line_is_refused() {
        let command = |gap: &str| format!(r#"{{"label": "A", "run": "cmd.exe /C a.cmd{gap}& b.cmd"}}"#);
        let widest = plugin(&command(&" ".repeat(8)));
        assert_eq!(widest.commands[0].command.args, ["/C", "a.cmd        & b.cmd"]);
        for gap in [" ".repeat(9), "\\t".repeat(9), " \\t".repeat(5)] {
            assert_eq!(problem(&command(&gap)), Problem::WideGap, "{gap:?}");
        }
    }

    /// Nobody would be asked again once such a file has changed.
    #[test]
    fn a_line_that_leads_to_what_is_not_checked_is_refused() {
        let command = |run: &str| format!(r#"{{"label": "A", "run": "{run}"}}"#);
        for (run, path) in [
            ("{plugin}/readme.txt:tool.exe {path}", "{plugin}/readme.txt:tool.exe"),
            ("{plugin}:tool.exe", "{plugin}:tool.exe"),
            (
                r#"\"{plugin}/my notes.txt:tool.exe\" {path}"#,
                "{plugin}/my notes.txt:tool.exe",
            ),
            ("a.exe --with={plugin}/lib/../.git/a.dll", "{plugin}/lib/../.git/a.dll"),
            (r"{plugin}\\.GIT. \\a.exe", r"{plugin}\.GIT."),
            ("{plugin}/git~1/a.exe", "{plugin}/git~1/a.exe"),
            (
                r#"cmd.exe /C echo a:b & \"{plugin}\\.g^it\\a.cmd\" {path}"#,
                r"{plugin}\.git\a.cmd",
            ),
        ] {
            assert_eq!(problem(&command(run)), Problem::Unread(path.into()), "{run}");
        }
        for run in [
            "{plugin}/a.exe C:/b.txt https://example.com",
            "{plugin}/.github/a.exe {plugin}/git/~1 .git",
            "docker.exe run --rm -v {plugin}:/plugin -v {folder}:/work python:3 python /plugin/tag.py",
            r"cmd.exe /C {plugin}\\a.cmd D:\\b",
        ] {
            assert_eq!(plugin(&command(run)).commands.len(), 1, "{run}");
        }
    }

    /// A quote inside a word is gone from the line that is drawn. Here it hides the switch after which Command Prompt
    /// keeps names whole.
    #[test]
    fn a_line_runs_as_it_is_drawn() {
        for run in [
            r#"cmd.exe /\"\"Cecho {path}"#,
            r#"C:/Windows/\"cmd\".exe /Cecho {path}"#,
        ] {
            let read = plugin(&format!(r#"{{"label": "A", "run": "{run}"}}"#));
            let command = &read.commands[0].command;
            assert_eq!(command.args, ["/C", "echo {path}"], "{run}");
            assert!(command.command_line().ends_with("cmd.exe /C echo {path}"), "{run}");
        }
    }

    #[test]
    fn a_line_has_an_end_and_so_has_what_is_wrong_with_it() {
        let line = |length: usize| format!(r#"{{"label": "A", "run": "a.exe {}"}}"#, "ב".repeat(length - 6));
        assert_eq!(plugin(&line(LONGEST_LINE)).commands.len(), 1);
        assert_eq!(problem(&line(LONGEST_LINE + 1)), Problem::LongLine);
        let long = "x".repeat(10_000);
        let Problem::NotAnExtension(said) =
            problem(&format!(r#"{{"label": "A", "run": "a.exe", "types": ["{long}."]}}"#))
        else {
            panic!("it is no extension")
        };
        assert_eq!(said.chars().count(), LONGEST_LABEL);
        let Fault::Json(said) = fault(&format!(r#"{{"label": "A", "run": "a.exe", "scope": "{long}"}}"#)) else {
            panic!("it is no scope")
        };
        assert_eq!(said.chars().count(), LONGEST_FAULT);
        assert!(said.contains(" at line 1 column "), "{said}");
    }

    #[test]
    fn a_type_is_what_comes_after_the_last_dot_of_a_name() {
        for written in ["", ".", "*", "*.*", "tar.gz", "png, jpg", "png;jpg", "a/b"] {
            assert_eq!(
                problem(&format!(r#"{{"label": "A", "run": "a.exe", "types": ["{written}"]}}"#)),
                Problem::NotAnExtension(written.into())
            );
        }
        let read = plugin(r#"{"label": "A", "run": "a.exe", "types": [" .ÄÖ ", "7Z", "c++"]}"#);
        assert_eq!(read.commands[0].types, ["äö", "7z", "c++"]);
    }

    #[test]
    fn a_command_for_some_types_is_in_the_menu_of_files_of_those_types_alone() {
        let read = plugin(
            r#"{"label": "Pictures", "run": "a.exe", "types": ["png", "jpg"]},
               {"label": "Pictures and folders", "run": "a.exe", "types": ["png"], "scope": "both"},
               {"label": "Anything", "run": "a.exe"},
               {"label": "Folders", "run": "a.exe", "scope": "items", "kinds": "folders"}"#,
        );
        let shown = |menu: Menu, extensions: &[&str]| -> Vec<&str> {
            let is_in = in_menu(menu, || extensions.iter().copied());
            let commands = read.commands.iter().filter(|command| is_in(command));
            commands.map(|command| command.command.label.as_str()).collect()
        };
        let files = Menu::Items(Kinds::Files);
        assert_eq!(
            shown(files, &["png", "png"]),
            ["Pictures", "Pictures and folders", "Anything"]
        );
        assert_eq!(shown(files, &["png", "jpg"]), ["Pictures", "Anything"]);
        assert_eq!(shown(files, &["png", "txt"]), ["Anything"]);
        assert_eq!(shown(files, &[""]), ["Anything"], "a file without an extension");
        // A folder's name can end like a file's.
        assert_eq!(shown(Menu::Items(Kinds::Folders), &[""]), ["Anything", "Folders"]);
        assert_eq!(shown(Menu::Items(Kinds::Any), &["png", ""]), ["Anything"]);
        assert_eq!(shown(Menu::Folder, &[]), ["Pictures and folders", "Anything"]);
    }

    #[test]
    fn the_extensions_are_only_asked_for_when_a_command_is_for_some_types() {
        let read = plugin(r#"{"label": "Anything", "run": "a.exe"}"#);
        let is_in = in_menu(Menu::Items(Kinds::Files), || -> iter::Empty<&str> {
            panic!("nothing asks for them")
        });
        assert!(is_in(&read.commands[0]));
    }

    /// Whatever the folder is called, it stays inside the argument or the program it was written in.
    #[test]
    fn a_plugins_folder_is_filled_in_in_its_program_and_its_arguments() {
        let read = plugin(
            r#"{"label": "Own", "run": "{plugin}/tool.exe --in {plugin}/a.txt {path}"},
               {"label": "Prompt", "run": "cmd.exe /C \"{plugin}\\run.cmd\" {name}"},
               {"label": "Terminal", "run": "wt.exe -d {plugin}"}"#,
        );
        let folder = Path::new(r"C:\my {path}; plugins\R&D");
        let target = [Target {
            path: r"D:\a b.txt".into(),
            is_folder: false,
        }];
        let run = |label: &str| {
            let command = &read.command(label).expect("it was read").command;
            let mut runs = runs(command, &target, Some(folder)).expect("few enough runs");
            assert_eq!(runs.len(), 1, "{label}");
            (command.program_in(Some(folder)), runs.remove(0))
        };
        let (program, own) = run("Own");
        assert_eq!(program, r"C:\my {path}; plugins\R&D/tool.exe");
        assert_eq!(own.args, ["--in", r"C:\my {path}; plugins\R&D/a.txt", r"D:\a b.txt"]);
        let (program, prompt) = run("Prompt");
        assert_eq!(program, "cmd.exe");
        // Command Prompt takes the outer quotes off a line that starts with one.
        assert_eq!(prompt.prompt_line, r#"""C:\my {path}; plugins\R&D\run.cmd" "a b.txt"""#);
        let (_, terminal) = run("Terminal");
        assert_eq!(terminal.args, ["-d", r"C:\my {path}\; plugins\R&D"]);
    }

    /// A command of the person's own has no plugin: the word in braces is what it was before there were any.
    #[test]
    fn a_persons_own_command_has_no_plugin_to_fill_in() {
        assert_eq!(
            crate::custom::read_command_line("a.exe {plugin}"),
            Err(Problem::UnknownToken("plugin".into()))
        );
        let by_hand = CustomCommand {
            program: "{plugin}.exe".into(),
            args: vec!["{plugin}".into()],
            ..CustomCommand::default()
        };
        let target = [Target {
            path: r"D:\a.txt".into(),
            is_folder: false,
        }];
        let runs = runs(&by_hand, &target, None).expect("few enough runs");
        assert_eq!(runs[0].args, ["{plugin}"]);
        assert_eq!(by_hand.program_in(None), "{plugin}.exe");
    }
}
