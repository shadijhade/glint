//! Makes a plugin: a folder among the others with a small one that works, and what its maker's editor has to know
//! (`.glint`). There is nothing to install and nothing to build.

use super::engine::{self, text_of, write};
use super::running::Engine;
use super::{Error, PAGE, folder, market, real};
use crate::fsx::tidy;
use crate::host::async_runtime::spawn_blocking;
use glint_model::paths::into_text;
use glint_model::plugins::MANIFEST;
use glint_model::plugins::make::{Begins, manifest, page};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The folder in a plugin's own that is Glint's, for who makes it.
const FOR_MAKER: &str = ".glint";

/// The file in there that looks at the plugin.
const CHECK: &str = "check.cmd";

/// Files of `plugin-sdk/begin`, by their paths there.
macro_rules! begins {
    ($($path:literal)*) => {
        &[$(($path, include_str!(concat!("../../plugin-sdk/begin/", $path)))),*]
    };
}

/// What plugins begin with.
static BEGINS: &[(&str, &str)] = begins![
    "AGENTS.md" "gitignore" "tsconfig.json"
    "column/README.md" "column/main.ts" "column/plugin.json"
    "command/README.md" "command/main.ts" "command/plugin.json"
    "marks/README.md" "marks/main.ts" "marks/plugin.json"
    "place/README.md" "place/main.ts" "place/plugin.json"
    "preview/README.md" "preview/main.ts" "preview/plugin.json"
    "search/README.md" "search/main.ts" "search/plugin.json"
];

/// What there is of the module for who writes a plugin: the file's name in [`FOR_MAKER`], and its path in the module.
const KNOWN: [(&str, &str); 5] = [
    ("glint.d.ts", "glint.d.ts"),
    ("signs.d.ts", "signs.d.ts"),
    ("test.d.ts", "test.d.ts"),
    ("node.d.ts", "check/node.d.ts"),
    ("plugin.schema.json", "plugin.schema.json"),
];

/// A plugin that somebody wants to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct New {
    /// What its folder is to be called.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// Who makes it.
    pub author: String,
    /// What it begins with.
    pub begins: Begins,
    /// Its icon, as SVG.
    pub icon: String,
}

/// Makes a plugin. The answer is where its folder really is, for other programs.
///
/// # Errors
///
/// When there is a folder that is called so, or Windows can't write the files.
pub async fn make(new: New) -> Result<PathBuf, Error> {
    spawn_blocking(move || {
        let made = make_in(&folder()?, &new)?;
        // Its maker's editor isn't worth losing the plugin for.
        if let Err(error) = renew_in(&made, engine::for_checks().ok().as_ref()) {
            crate::crash::note(format_args!(
                "couldn't write what the editor knows of {}: {error}",
                new.id
            ));
        }
        Ok(made)
    })
    .await?
}

/// Writes what Glint puts beside the plugin called `id` for who makes it, where another Glint has written it or some of it
/// is gone. A plugin without it is left as it is: its maker has no need for that.
///
/// # Errors
///
/// When Windows can't.
pub async fn renew(id: String) -> Result<(), Error> {
    spawn_blocking(move || {
        let place = folder()?.join(id);
        let renewed = real(&place).and_then(|folder| {
            if folder.join(FOR_MAKER).is_dir() {
                renew_in(&folder, engine::for_checks().ok().as_ref())
            } else {
                Ok(())
            }
        });
        renewed.map_err(Error::file(place))
    })
    .await?
}

/// [`make`] in the plugins' folder at `plugins`.
///
/// # Errors
///
/// As [`make`].
fn make_in(plugins: &Path, new: &New) -> Result<PathBuf, Error> {
    let place = plugins.join(&new.id);
    if fs::symlink_metadata(&place).is_ok() {
        return Err(Error::Taken(new.id.clone()));
    }
    let fresh = market::fresh(plugins, &new.id);
    let made = put(&fresh, new)
        // In one step: Glint would tell of half a plugin as a broken one.
        .and_then(|()| fs::rename(&fresh, &place))
        .and_then(|()| real(&place));
    made.map_err(|error| {
        tidy(fs::remove_dir_all(&fresh));
        Error::file(place)(error)
    })
}

/// Writes the files of a `new` plugin into the folder at `folder`.
///
/// # Errors
///
/// When Windows can't.
fn put(folder: &Path, new: &New) -> io::Result<()> {
    let begins = |name: &str| begin(&format!("{}/{name}", new.begins.id()));
    let files = [
        (MANIFEST, manifest(begins(MANIFEST), &new.name, &new.author)),
        ("main.ts", begins("main.ts").to_owned()),
        (PAGE, page(begins(PAGE), &new.name)),
        ("icon.svg", new.icon.clone()),
        ("AGENTS.md", begin("AGENTS.md").to_owned()),
        ("tsconfig.json", begin("tsconfig.json").to_owned()),
        (".gitignore", begin("gitignore").to_owned()),
    ];
    fs::create_dir_all(folder.join(FOR_MAKER))?;
    for (name, text) in files {
        fs::write(folder.join(name), text)?;
    }
    Ok(())
}

/// The file at `path` among what plugins begin with.
///
/// # Panics
///
/// When there is none.
fn begin(path: &str) -> &'static str {
    let found = BEGINS.iter().find(|(there, _)| *there == path);
    found.map_or_else(|| panic!("no plugin begins with {path}"), |(_, text)| *text)
}

/// [`renew`] for the plugin in the folder at `folder`. What looks at plugins comes with what runs them, so there may be no
/// `engine` for it yet.
///
/// # Errors
///
/// When Windows can't write a file.
fn renew_in(folder: &Path, engine: Option<&Engine>) -> io::Result<()> {
    let ours = folder.join(FOR_MAKER);
    for (name, path) in KNOWN {
        write(&ours.join(name), text_of(path))?;
    }
    engine.map_or(Ok(()), |engine| write(&ours.join(CHECK), &script(engine)))
}

/// A script that has `engine` look at the plugin in the folder above it, and says what is wrong for people.
fn script(engine: &Engine) -> String {
    // In a script a `%` begins the name of something.
    let text = |text: &OsStr| into_text(text).replace('%', "%%");
    let mut lines = String::from(
        "@echo off\nrem Looks at the plugin in the folder above, as the marketplace does. Glint writes this file.\nsetlocal\n",
    );
    let program = text(engine.program.as_os_str());
    let arguments: Vec<_> = engine.arguments.iter().map(|argument| text(argument)).collect();
    // The command prompt reads a script in a console's old encoding, unless it is told another.
    if !program.is_ascii() || !arguments.iter().all(|argument| argument.is_ascii()) {
        lines.push_str("chcp 65001 >nul\n");
    }
    for (name, value) in &engine.environment {
        // Writing into a text can't fail.
        let _ = writeln!(lines, "set \"{}={}\"", text(name), text(value));
    }
    let _ = write!(lines, "\"{program}\"");
    for argument in arguments {
        let _ = write!(lines, " \"{argument}\"");
    }
    lines.push_str(" \"%~dp0..\" --plain %*\n");
    lines.replace('\n', "\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugins::engine::checks_in;
    use crate::plugins::running::Patience;
    use crate::plugins::{Found, list_in, market::is_off};
    use crate::testing::Scratch;
    use glint_model::plugins::make::{Ground, icon};
    use glint_model::plugins::market::Origin;
    use std::collections::BTreeSet;
    use std::os::windows::process::CommandExt as _;
    use std::process::Command;

    /// A plugin called `name`, which begins with `begins`.
    fn new(id: &str, name: &str, begins: Begins) -> New {
        let sign = r#"<svg width="24"><path d="M4 6h16" /></svg>"#;
        New {
            id: id.to_owned(),
            name: name.to_owned(),
            author: "Ada".to_owned(),
            begins,
            icon: icon("menu", sign, &Ground::ALL[0]).unwrap(),
        }
    }

    #[test]
    fn a_plugin_of_each_kind_is_there_at_once() {
        let plugins = Scratch::new("plugins made");
        for begins in Begins::ALL {
            let name = format!("Ada's {}", begins.id());
            let made = make_in(plugins.path(), &new(begins.id(), &name, begins)).unwrap();
            assert_eq!(made.file_name().unwrap(), begins.id());
        }
        let found = list_in(plugins.path()).unwrap();
        assert_eq!(found.len(), Begins::ALL.len());
        for Found { id, plugin, origin, .. } in &found {
            let plugin = plugin.as_ref().unwrap_or_else(|why| panic!("{id}: {why:?}"));
            assert_eq!(plugin.name, format!("Ada's {id}"));
            assert_eq!(plugin.about.author.as_deref(), Some("Ada"));
            assert_eq!(plugin.adds().count(), 1, "{id}");
            assert_eq!(*origin, Origin::Folder);
            assert!(!is_off(plugins.path(), id));
            let folder = plugins.path().join(id);
            let page = fs::read_to_string(folder.join(PAGE)).unwrap();
            assert!(page.starts_with(&format!("# Ada's {id}\n")), "{page}");
            let files: BTreeSet<_> = fs::read_dir(&folder)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            let all = [
                ".gitignore",
                ".glint",
                "AGENTS.md",
                "README.md",
                "icon.svg",
                "main.ts",
                "plugin.json",
                "tsconfig.json",
            ];
            assert_eq!(files, all.map(str::to_owned).into());
        }
        // Nothing is left of how they came there.
        assert_eq!(fs::read_dir(plugins.path().join(".market")).unwrap().count(), 0);
    }

    #[test]
    fn a_folder_that_is_there_is_left_alone() {
        let plugins = Scratch::new("plugins taken");
        fs::create_dir(plugins.path().join("notes")).unwrap();
        let made = make_in(plugins.path(), &new("notes", "Notes", Begins::Command));
        assert!(matches!(&made, Err(Error::Taken(id)) if id == "notes"), "{made:?}");
        assert_eq!(fs::read_dir(plugins.path().join("notes")).unwrap().count(), 0);
    }

    #[test]
    fn all_that_a_plugin_can_begin_with_is_in_glint() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk/begin");
        let mut there = BTreeSet::new();
        for entry in fs::read_dir(&root).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name().into_string().unwrap();
            if entry.path().is_dir() {
                let files = fs::read_dir(entry.path()).unwrap();
                there.extend(files.map(|file| format!("{name}/{}", file.unwrap().file_name().into_string().unwrap())));
            } else {
                there.insert(name);
            }
        }
        let here: BTreeSet<_> = BEGINS.iter().map(|(path, _)| (*path).to_owned()).collect();
        assert_eq!(here, there);
    }

    #[test]
    fn what_the_editor_knows_is_put_right_again() {
        let plugins = Scratch::new("plugins renewed");
        let made = make_in(plugins.path(), &new("notes", "Notes", Begins::Place)).unwrap();
        renew_in(&made, None).unwrap();
        let ours = made.join(FOR_MAKER);
        let types = fs::read_to_string(ours.join("glint.d.ts")).unwrap();
        fs::write(ours.join("glint.d.ts"), "of another Glint").unwrap();
        fs::remove_file(ours.join("plugin.schema.json")).unwrap();
        renew_in(&made, None).unwrap();
        assert_eq!(fs::read_to_string(ours.join("glint.d.ts")).unwrap(), types);
        assert!(ours.join("plugin.schema.json").exists());
    }

    #[test]
    fn the_script_starts_what_looks_at_the_plugin() {
        let scratch = Scratch::new("plugin 100% scrîpt");
        let ours = scratch.path().join("notes & co").join(FOR_MAKER);
        fs::create_dir_all(&ours).unwrap();
        // It stands for Deno, and says what it was told.
        let says = scratch.path().join("says.cmd");
        fs::write(&says, "@echo %DENO_DIR%\r\n@echo %*\r\n").unwrap();
        let engine = Engine {
            program: "cmd.exe".into(),
            arguments: vec!["/d".into(), "/c".into(), says.into_os_string(), "main.js".into()],
            environment: vec![("DENO_DIR".into(), scratch.path().join("cache").into())],
            patience: Patience::default(),
            _held: None,
        };
        let check = ours.join(CHECK);
        fs::write(&check, script(&engine)).unwrap();
        // As a prompt starts it: std starts no script with a `%` in its path.
        let line = format!(r#"/d /s /c ""{}" "code,types"""#, into_text(&check));
        let ran = Command::new("cmd.exe").raw_arg(line).output().unwrap();
        let said = String::from_utf8(ran.stdout).unwrap();
        let lines: Vec<_> = said.lines().collect();
        assert_eq!(lines[0], scratch.path().join("cache").to_str().unwrap(), "{said}");
        assert!(
            lines[1].contains("\"main.js\"") && lines[1].contains(r#"notes & co\.glint\..""#),
            "{said}"
        );
        // The command prompt that stands for Deno here takes a last quote away.
        assert!(lines[1].ends_with(r#" --plain "code,types"#), "{said}");
    }

    #[test]
    #[ignore = "needs Deno, which GLINT_PLUGIN_ENGINE says"]
    fn the_marketplace_would_take_what_a_plugin_begins_with_and_a_picture_of_it() {
        let deno = std::env::var_os("GLINT_PLUGIN_ENGINE").expect("where Deno is");
        let scratch = Scratch::new("plugins as they are made");
        let engine = checks_in(&scratch.path().join("engine"), deno.into()).unwrap();
        for begins in Begins::ALL {
            let id = format!("my-{}", begins.id());
            let made = make_in(scratch.path(), &new(&id, "Café & Co", begins)).unwrap();
            renew_in(&made, Some(&engine)).unwrap();
            let pictures = made.join("pictures");
            fs::create_dir(&pictures).unwrap();
            fs::write(pictures.join("1.jpg"), b"\xff\xd8\xff").unwrap();
            let ran = Command::new(made.join(FOR_MAKER).join(CHECK)).output().unwrap();
            let said = String::from_utf8(ran.stdout).unwrap();
            assert!(ran.status.success(), "{id}: {said}");
            assert!(said.ends_with("All of it is as it should be.\n"), "{id}: {said}");
        }
    }
}
