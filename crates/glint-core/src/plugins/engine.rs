//! What runs the code of plugins: Deno, which Glint downloads with the first plugin that has some ([`ENGINE`]).
//!
//! Deno gives the code no right but to read the plugin's folder and the module `glint`, and the module takes away what is
//! Deno's own: whatever a plugin does, it asks Glint for (`running`). Glint has the module in it (`plugin-sdk`), and writes
//! it beside the tools for Deno to read.

use super::running::{Engine, Patience};
use super::{Error, real};
use crate::fsx::{self, tidy};
use crate::tools::{self, ENGINE, older, recorded_version};
use serde_json::{Value as Json, json};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;
use url::Url;

/// The oldest version of Deno that this Glint has run plugins in.
const OLDEST: &str = "2.9.10";

/// What Deno is told before it hears what to run. The code has a part of the memory that the process may take, so that it
/// hears itself when there is no more.
const FLAGS: [&str; 7] = [
    "run",
    "--quiet",
    "--no-prompt",
    "--no-remote",
    "--no-npm",
    "-P=plugin",
    "--v8-flags=--max-old-space-size=384",
];

/// What Deno finds in its environment, beside where it keeps what it has read once. Nothing but the config of
/// [`in_place`] says how it runs, and it leaves no copy of itself anywhere.
const ENVIRONMENT: [(&str, &str); 3] = [
    ("DENO_NO_UPDATE_CHECK", "1"),
    ("DENO_NO_PACKAGE_JSON", "1"),
    ("DENO_DISABLE_NODE_SHIM", "1"),
];

/// The most bytes that Deno may keep of what it has read, before it begins anew.
const MOST_KEPT: u64 = 50 << 20;

/// How long another Glint's module is left alone.
const SETTLED: Duration = Duration::from_hours(7 * 24);

/// What Deno is told before it hears of what looks at plugins. That is Glint's own code, which reads and starts what it
/// likes, and starts the plugin's shut in as Glint does.
const FLAGS_FOR_CHECKS: [&str; 7] = [
    "run",
    "--quiet",
    "--no-prompt",
    "--no-remote",
    "--no-npm",
    "--no-config",
    "-A",
];

/// Files of `plugin-sdk`, by their paths there.
macro_rules! module {
    ($($path:literal)*) => {
        &[$(($path, include_str!(concat!("../../plugin-sdk/", $path)))),*]
    };
}

/// The module `glint`: what a plugin imports, what its tests do, and what looks at a plugin while it is being made
/// (`check`).
static MODULE: &[(&str, &str)] = module![
    "agents.js" "bare.js" "bytes.js" "files.js" "glint.d.ts" "glint.js" "imports.json" "inflate.js" "looks.js" "net.js"
    "now.js" "page.js" "person.js" "picture.js" "place.js" "plugin.schema.json" "run.js" "schema.js" "serve.js"
    "sides.js" "signs.d.ts" "signs.json" "start.js" "talk.js" "test.d.ts" "test.js" "there.js" "words.js"
    "check/assert.js" "check/card.js" "check/check.js" "check/code.js" "check/deno.js" "check/deno.json"
    "check/folder.js" "check/functions.js" "check/icon.js" "check/imports.json" "check/lint.js" "check/main.js"
    "check/manifest.js" "check/node.d.ts" "check/run.js" "check/signs.js" "check/test.js" "check/tests.js"
    "check/text.js"
    "stand-in/agents.js" "stand-in/files.js" "stand-in/list.js" "stand-in/looks.js" "stand-in/net.js" "stand-in/page.js"
    "stand-in/person.js" "stand-in/pictures.js" "stand-in/programs.js"
];

/// The file of the module called `path`.
///
/// # Panics
///
/// When there is none.
pub(super) fn text_of(path: &str) -> &'static str {
    let found = MODULE.iter().find(|(there, _)| *there == path);
    found.map_or_else(|| panic!("the module has no {path}"), |(_, text)| *text)
}

/// What tells this Glint's module from another's.
static VERSION: LazyLock<String> = LazyLock::new(|| {
    let mut all = blake3::Hasher::new();
    for (path, text) in MODULE {
        all.update(blake3::hash(path.as_bytes()).as_bytes());
        all.update(blake3::hash(text.as_bytes()).as_bytes());
    }
    let mut version = all.finalize().to_hex().to_string();
    version.truncate(16);
    version
});

/// Whether Deno is here, and not too old.
pub(super) fn is_here() -> bool {
    program().is_some()
}

/// Where Deno is.
fn program() -> Option<PathBuf> {
    // For who works on Glint: any other one.
    #[cfg(debug_assertions)]
    if let Some(program) = std::env::var_os("GLINT_PLUGIN_ENGINE") {
        return Some(program.into());
    }
    let (program, _) = ENGINE.located()?;
    let is_old = recorded_version(&program).is_some_and(|version| older(&version, OLDEST));
    // To check a plugin, Deno starts itself once more. By the path that a copy from the Microsoft Store goes by, it
    // doesn't find itself.
    (!is_old).then(|| real(&program).unwrap_or(program))
}

/// The folder with all that is written for Deno.
fn root() -> Option<PathBuf> {
    Some(tools::data_dir()?.join("plugin-engine"))
}

/// Deno with the code of the plugin called `id`, which is in `folder` and begins in the file there that `main` names.
///
/// # Errors
///
/// When Deno isn't here, or what it reads can't be written.
pub(super) fn for_code(id: &str, folder: &Path, main: &str) -> Result<Engine, Error> {
    let (program, root) = program().zip(root()).ok_or(Error::NoEngine)?;
    in_place(&root, program, id, folder, main).map_err(Error::Start)
}

/// As [`for_code`], with the `program` that Deno is, and with what it reads in the folder `root`.
///
/// # Errors
///
/// When that can't be written.
pub(super) fn in_place(root: &Path, program: PathBuf, id: &str, folder: &Path, main: &str) -> io::Result<Engine> {
    let (module, environment) = written(root)?;
    let start = module.join("start.js");
    let rights = json!({
        "importMap": address(&module.join("imports.json"))?,
        "lock": false,
        "nodeModulesDir": "none",
        "permissions": { "plugin": { "read": [as_json(folder)?, as_json(&module)?] } },
    });
    // On the command line, a list of folders would come apart at the commas in their names.
    let config = root.join(&*VERSION).join("rights").join(format!("{id}.json"));
    write(&config, &rights.to_string())?;
    let mut flag = OsString::from("--config=");
    flag.push(real(&config)?);
    let mut home = address(folder)?;
    if !home.ends_with('/') {
        home.push('/');
    }
    let told = [flag, start.into(), home.into(), address(&folder.join(main))?.into()];
    Ok(Engine {
        program,
        arguments: FLAGS.iter().map(OsString::from).chain(told).collect(),
        environment,
        patience: Patience::default(),
        _held: None,
    })
}

/// Deno with what looks at a plugin that is being made (`check`). The plugin's folder comes behind what it is told.
///
/// # Errors
///
/// As [`for_code`].
pub(super) fn for_checks() -> Result<Engine, Error> {
    let (program, root) = program().zip(root()).ok_or(Error::NoEngine)?;
    checks_in(&root, program).map_err(Error::Start)
}

/// As [`for_checks`], with the `program` that Deno is, and with what it reads in the folder `root`.
///
/// # Errors
///
/// When that can't be written.
pub(super) fn checks_in(root: &Path, program: PathBuf) -> io::Result<Engine> {
    let (module, environment) = written(root)?;
    let main = module.join("check").join("main.js");
    Ok(Engine {
        program,
        arguments: FLAGS_FOR_CHECKS
            .iter()
            .map(OsString::from)
            .chain([main.into()])
            .collect(),
        environment,
        patience: Patience::default(),
        _held: None,
    })
}

/// Writes the module into the folder `root`, where that isn't done yet. The answer is where it is, and what Deno finds in
/// its environment.
///
/// # Errors
///
/// When Windows can't.
fn written(root: &Path) -> io::Result<(PathBuf, Vec<(OsString, OsString)>)> {
    let (module, kept) = (root.join(&*VERSION).join("module"), root.join("cache"));
    for (path, text) in MODULE {
        write(&module.join(path), text)?;
    }
    fs::create_dir_all(&kept)?;
    // Deno is another program, which doesn't find these by the paths that a copy from the Microsoft Store goes by.
    let (module, kept) = (real(&module)?, real(&kept)?);
    let environment = ENVIRONMENT.iter().map(|(name, value)| (name.into(), value.into()));
    let environment = environment.chain([("DENO_DIR".into(), kept.into())]);
    Ok((module, environment.collect()))
}

/// The address of the file or the folder at `path`.
///
/// # Errors
///
/// When there is none.
fn address(path: &Path) -> io::Result<String> {
    let address = Url::from_file_path(path).map_err(|()| io::Error::from(io::ErrorKind::InvalidFilename))?;
    Ok(address.into())
}

/// `path` as JSON has it.
///
/// # Errors
///
/// When it is no text.
fn as_json(path: &Path) -> io::Result<Json> {
    let text = path.to_str().ok_or(io::ErrorKind::InvalidFilename)?;
    Ok(text.into())
}

/// Writes `text` to the file at `path`, unless that is what is in it.
///
/// # Errors
///
/// When Windows can't.
pub(super) fn write(path: &Path, text: &str) -> io::Result<()> {
    if fs::read(path).is_ok_and(|there| there == text.as_bytes()) {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fsx::write_whole(path, text.as_bytes())
}

/// Deletes what earlier versions of Glint wrote for Deno, and what Deno has kept once that is much. A Glint that still
/// needs some of it writes it again.
pub fn sweep() {
    if let Some(root) = root() {
        sweep_in(&root, SETTLED, MOST_KEPT);
    }
}

/// [`sweep`] in the folder `root`, where what nobody has written to for so long is `settled`.
fn sweep_in(root: &Path, settled: Duration, most_kept: u64) {
    let Ok(entries) = fs::read_dir(root) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let is_over = if *name == **VERSION {
            false
        } else if name == "cache" {
            size_of(&entry.path()) > most_kept
        } else {
            let written = entry.metadata().and_then(|found| found.modified());
            written.is_ok_and(|written| written.elapsed().is_ok_and(|age| age >= settled))
        };
        if is_over {
            tidy(fs::remove_dir_all(entry.path()));
        }
    }
}

/// How many bytes there are in the files below `folder`.
fn size_of(folder: &Path) -> u64 {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let size = |entry: fs::DirEntry| match entry.metadata() {
        Ok(found) if found.is_dir() => size_of(&entry.path()),
        found => found.map_or(0, |found| found.len()),
    };
    entries.map(size).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Scratch;
    use std::collections::BTreeSet;

    /// The paths of the files below `folder`, from there on.
    fn files_in(folder: &Path, inside: &str) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for entry in fs::read_dir(folder.join(inside)).expect("the folder is there") {
            let entry = entry.expect("it can be read");
            let path = format!("{inside}{}", entry.file_name().to_str().expect("a plain name"));
            if entry.path().is_dir() {
                found.extend(files_in(folder, &format!("{path}/")));
            } else {
                found.insert(path);
            }
        }
        found
    }

    #[test]
    fn the_whole_module_is_in_glint() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin-sdk");
        let mut there = files_in(&folder, "");
        there.retain(|path| !path.starts_with("test/") && !path.starts_with("begin/"));
        let here: BTreeSet<String> = MODULE.iter().map(|(path, _)| (*path).to_owned()).collect();
        assert_eq!(here, there);
    }

    #[test]
    fn what_deno_reads_is_written_and_put_right_again() {
        let scratch = Scratch::new("engine");
        let plugin = scratch.path().join("of Ada, (new) ä");
        fs::create_dir(&plugin).unwrap();
        let start = || in_place(scratch.path(), "deno.exe".into(), "copier", &plugin, "src/main.ts").unwrap();
        let engine = start();
        let place = scratch.path().join(&*VERSION);
        let module = place.join("module");
        let written = files_in(&module, "");
        assert_eq!(written.len(), MODULE.len());

        let config: Json = serde_json::from_slice(&fs::read(place.join("rights/copier.json")).unwrap()).unwrap();
        let read = &config["permissions"]["plugin"]["read"];
        assert_eq!(*read, json!([plugin, real(&module).unwrap()]));
        let last: Vec<_> = engine.arguments.iter().rev().take(2).collect();
        let ends = |at: usize, end: &str| last[at].to_str().is_some_and(|text| text.ends_with(end));
        assert!(ends(0, "/of%20Ada,%20(new)%20%C3%A4/src/main.ts"), "{last:?}");
        assert!(ends(1, "/of%20Ada,%20(new)%20%C3%A4/"), "{last:?}");

        // Whatever another program did there.
        fs::write(module.join("start.js"), "changed").unwrap();
        fs::remove_file(module.join("glint.js")).unwrap();
        start();
        for (path, text) in MODULE {
            assert_eq!(fs::read_to_string(module.join(path)).unwrap(), *text, "{path}");
        }
    }

    #[test]
    fn what_no_glint_needs_is_deleted() {
        let scratch = Scratch::new("engine sweep");
        let (ours, theirs, kept) = (VERSION.as_str(), "0123456789abcdef", "cache");
        for folder in [ours, theirs, kept] {
            let deep = scratch.path().join(folder).join("deep");
            fs::create_dir_all(&deep).unwrap();
            fs::write(deep.join("a"), "1234").unwrap();
        }
        let left = |settled, most_kept| {
            sweep_in(scratch.path(), settled, most_kept);
            let is_there = |folder: &&str| scratch.path().join(folder).exists();
            [ours, theirs, kept].into_iter().filter(is_there).collect::<Vec<_>>()
        };
        assert_eq!(left(Duration::from_mins(1), 4), [ours, theirs, kept]);
        assert_eq!(left(Duration::ZERO, 4), [ours, kept]);
        assert_eq!(left(Duration::ZERO, 3), [ours]);
        sweep_in(&scratch.path().join("gone"), Duration::ZERO, 0);
    }
}
