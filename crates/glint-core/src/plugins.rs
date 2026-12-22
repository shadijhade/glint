//! The plugins on this PC: the folders in Glint's own `plugins` folder with a `plugin.json` in them
//! (`glint_model::plugins`, docs/plugins.md), and running their commands.
//!
//! What a command starts is a program like any other, which can do all that the person can, so Glint asks before a
//! plugin runs. What is allowed is the plugin as it is then: every file in its folder is hashed before each run, and once
//! any of them has changed, by an update or by another program, Glint asks again. That keeps changes from going unseen.
//! It is no sandbox.

use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::{self, PathResolver};
use crate::xray::{INTERNET, zone_of};
use crate::{said, shell};
use glint_model::collate::compare_base_numeric;
use glint_model::custom::{CustomCommand, Target};
use glint_model::english;
use glint_model::format::{format_count, format_size};
use glint_model::paths::into_text;
use glint_model::plugins::{Fault, MANIFEST, Plugin};
use glint_win::files::is_on_disk;
use glint_win::text::exact_path;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::os::windows::fs::FileTypeExt as _;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Arc;
use windows::Win32::Foundation::{ERROR_CANT_ACCESS_FILE, ERROR_CANT_RESOLVE_FILENAME};

/// The most plugins read: menus read them all.
const MOST_PLUGINS: usize = 100;

/// The longest manifest read, in bytes.
pub const LONGEST_MANIFEST: u64 = 256 << 10;

/// The most files and folders a plugin has in its folder, and the most bytes: all of them are read before each run.
const MOST_FILES: usize = 2_000;
const MOST_BYTES: u64 = 512 << 20;

/// Git's own folder in a plugin's, which changes with every fetch. No other folder is left out of what is allowed, and no
/// command leads into this one (`glint_model::custom::Problem::Unread`).
const GIT: &str = ".git";

/// Why the plugins couldn't be listed, or a command of one didn't run. The window shows the text.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// What a plugin starts would have an administrator's rights too.
    #[error("{}", said(english!("Plugins don't run while Glint runs as administrator."), &[]))]
    Administrator,
    /// The plugin's manifest is gone, or something is wrong in it. [`list`] says what.
    #[error("{}", said(english!("Glint can't use its {file} as it is now. Settings → Right-click menu says why."), &[("file", MANIFEST)]))]
    NotRead,
    /// The plugin has no command of this name since the menu was made.
    #[error("{}", said(english!("The plugin doesn't have this command anymore."), &[]))]
    NoCommand,
    /// There is too much in its folder to read all of it before each run.
    #[error(
        "{}",
        said(
            english!(
                "There are more than {count} files and folders or {size} in its folder, too much to check before each run."
            ),
            &[("count", &format_count(MOST_FILES)), ("size", &format_size(MOST_BYTES))]
        )
    )]
    TooMuch,
    /// A file or a folder of a plugin's couldn't be read.
    #[error("{path}: {error}", path = into_text(.path))]
    File {
        /// Where it is.
        path: PathBuf,
        /// What Windows answered.
        error: io::Error,
    },
    /// Glint has no data folder.
    #[error(transparent)]
    Host(#[from] host::Error),
    /// The command couldn't be started.
    #[error(transparent)]
    Run(#[from] shell::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

impl Error {
    /// What Windows answered about the file or the folder at `path`.
    fn file(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Self {
        move |error| Self::File {
            path: path.into(),
            error,
        }
    }

    /// As [`Self::file`], for what is inside a plugin's folder. A link there to a folder around it goes on without end,
    /// and Windows follows only so many links in one path.
    fn inside(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Self {
        move |error| match error.raw_os_error() {
            Some(code) if code == ERROR_CANT_RESOLVE_FILENAME.0.cast_signed() => Self::TooMuch,
            _ => Self::file(path)(error),
        }
    }
}

/// A folder in the plugins' [`folder`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Its name.
    pub id: String,
    /// The plugin in it, or why there is none.
    pub plugin: Result<Plugin, NotRead>,
}

impl Found {
    /// What the plugin is called, or the folder while it can't be read.
    #[must_use]
    pub fn name(&self) -> &str {
        self.plugin.as_ref().map_or(&self.id, |plugin| &plugin.name)
    }
}

/// Why a folder is no plugin. Settings words it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotRead {
    /// It has no [`MANIFEST`].
    NoManifest,
    /// Its manifest is over [`LONGEST_MANIFEST`].
    TooLong,
    /// Its manifest isn't text in UTF-8.
    NotUtf8,
    /// Windows couldn't read its manifest, and says why.
    Unreadable(String),
    /// Something is wrong in its manifest.
    Fault(Fault),
}

/// What came of choosing a command of a plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It was started.
    Started,
    /// Nothing was started: the person has to be asked first.
    Ask(Box<Question>),
}

/// What the person is asked before a plugin runs for the first time, or as other files than they allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The plugin as it is now. All of its commands are allowed together.
    pub plugin: Plugin,
    /// Where its files are.
    pub folder: PathBuf,
    /// Whether some of them came from the internet, by the mark that Windows puts on what is downloaded.
    pub is_downloaded: bool,
    /// Whether it was allowed before, with other files.
    pub is_changed: bool,
    /// What its files are now: to allow it is to run it with this.
    pub fingerprint: String,
}

/// The folder that plugins are put in. It isn't there until somebody makes it.
///
/// # Errors
///
/// When Glint has no data folder.
pub fn folder() -> Result<PathBuf, host::Error> {
    Ok(PathResolver.app_data_dir()?.join("plugins"))
}

/// Makes the plugins' [`folder`] when it isn't there, and answers where it really is: what a plugin is written with is
/// another program, which doesn't find it by the path that a copy of Glint from the Microsoft Store goes by.
///
/// # Errors
///
/// When Glint has no data folder, or Windows can't make the folder.
pub async fn made_folder() -> Result<PathBuf, Error> {
    spawn_blocking(|| {
        let folder = folder()?;
        fs::create_dir_all(&folder)
            .and_then(|()| real(&folder))
            .map_err(Error::file(&folder))
    })
    .await?
}

/// What is in the plugins' [`folder`], by name.
///
/// # Errors
///
/// When Glint has no data folder, or the plugins' folder can't be read.
pub async fn list() -> Result<Vec<Found>, Error> {
    spawn_blocking(|| list_in(&folder()?)).await?
}

/// The plugins that can be used, by name: those of [`list`] with a manifest that nothing is wrong in.
///
/// # Errors
///
/// As [`list`].
pub async fn usable() -> Result<Vec<Plugin>, Error> {
    Ok(list()
        .await?
        .into_iter()
        .filter_map(|found| found.plugin.ok())
        .collect())
}

/// Runs the command called `label` of the plugin in the folder called `id` on `targets`, when its files are those that
/// it was `allowed` with (a [`Question::fingerprint`]). Otherwise nothing runs, and the answer is what to ask.
///
/// # Errors
///
/// When Glint runs as administrator, the plugin or the command is gone, its files can't be read or are too many, or the
/// command can't be started.
pub async fn run(id: String, label: String, targets: Arc<[Target]>, allowed: Option<String>) -> Result<Outcome, Error> {
    spawn_blocking(move || {
        if glint_win::process::is_admin() {
            return Err(Error::Administrator);
        }
        let start = |command: &CustomCommand, plugin: &Path| shell::run_plugin_command(command, &targets, plugin);
        run_in(&folder()?, &id, &label, allowed.as_deref(), start)
    })
    .await?
}

/// What is in the folder at `plugins`, by name: nothing when it isn't there.
///
/// # Errors
///
/// When it can't be read.
fn list_in(plugins: &Path) -> Result<Vec<Found>, Error> {
    let entries = match fs::read_dir(plugins) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(Error::file(plugins)(error)),
    };
    let mut ids = Vec::new();
    for entry in entries {
        let entry = entry.map_err(Error::file(plugins))?;
        // The saved state has the plugins that are allowed by this name, as text: one that isn't Unicode can't be there.
        let Ok(id) = entry.file_name().into_string() else {
            continue;
        };
        // A plugin can be a link to the folder it is written in. One that leads to nothing is told of in Settings.
        let is_folder = || entry.path().is_dir() || entry.file_type().is_ok_and(|kind| kind.is_symlink_dir());
        if !id.starts_with('.') && is_folder() {
            ids.push(id);
        }
    }
    // So that it is the same ones that are left out each time.
    ids.sort_unstable();
    ids.truncate(MOST_PLUGINS);
    let read = |id: String| Found {
        plugin: read(&plugins.join(&id), &id).map(|(plugin, _)| plugin),
        id,
    };
    let mut found: Vec<Found> = ids.into_iter().map(read).collect();
    found.sort_by(|a, b| compare_base_numeric(a.name(), b.name()));
    Ok(found)
}

/// The plugin in the folder at `folder`, which is called `id`, and the text of its manifest.
///
/// # Errors
///
/// Why there is none.
fn read(folder: &Path, id: &str) -> Result<(Plugin, String), NotRead> {
    let file = match open(&folder.join(MANIFEST)) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(NotRead::NoManifest),
        Err(error) => return Err(NotRead::Unreadable(error.to_string())),
    };
    let mut text = Vec::new();
    let length = file
        .take(LONGEST_MANIFEST + 1)
        .read_to_end(&mut text)
        .map_err(|error| NotRead::Unreadable(error.to_string()))?;
    if length as u64 > LONGEST_MANIFEST {
        return Err(NotRead::TooLong);
    }
    let text = String::from_utf8(text).map_err(|_| NotRead::NotUtf8)?;
    let plugin = Plugin::read(id, &text).map_err(NotRead::Fault)?;
    Ok((plugin, text))
}

/// Opens the file at `path` to read all of it.
///
/// # Errors
///
/// When Windows can't, or a link leads to a pipe or a device there: whoever reads one may wait for ever.
fn open(path: &Path) -> io::Result<File> {
    let file = File::open(path)?;
    if is_on_disk(&file) {
        Ok(file)
    } else {
        Err(io::Error::from_raw_os_error(ERROR_CANT_ACCESS_FILE.0.cast_signed()))
    }
}

/// [`run`] for the plugins in the folder at `plugins`. `start` starts a command of the plugin in the folder it is given.
///
/// # Errors
///
/// As [`run`].
fn run_in(
    plugins: &Path,
    id: &str,
    label: &str,
    allowed: Option<&str>,
    start: impl FnOnce(&CustomCommand, &Path) -> Result<(), shell::Error>,
) -> Result<Outcome, Error> {
    let folder = plugins.join(id);
    let folder = real(&folder).map_err(Error::file(folder))?;
    let (plugin, manifest) = read(&folder, id).map_err(|_| Error::NotRead)?;
    let Some(command) = plugin.command(label) else {
        return Err(Error::NoCommand);
    };
    let files = files_in(&folder, MOST_FILES, MOST_BYTES)?;
    let fingerprint = fingerprint(&folder, &files, &manifest)?;
    if allowed == Some(&*fingerprint) {
        start(&command.command, &folder)?;
        return Ok(Outcome::Started);
    }
    let exact = exact(&folder);
    // A mark that can't be read may be one of the internet.
    let is_downloaded = |file: &PathBuf| !matches!(zone_of(&exact.join(file)), Ok(None | Some(..INTERNET)));
    Ok(Outcome::Ask(Box::new(Question {
        is_downloaded: files.iter().any(is_downloaded),
        is_changed: allowed.is_some(),
        plugin,
        folder,
        fingerprint,
    })))
}

/// Where the folder at `folder` really is, as programs take a path. A copy of Glint from the Microsoft Store has its data
/// folder where Windows keeps it for that copy alone, and what it starts finds nothing at the path that Glint goes by.
///
/// # Errors
///
/// When it isn't there or can't be read.
fn real(folder: &Path) -> io::Result<PathBuf> {
    // Windows has no such answer for a drive that its Mount Manager doesn't know of, as some RAM disks are, nor on a
    // share where a folder above this one can't be read. Its path is the one there is then.
    let real = fs::canonicalize(folder).or_else(|_| fs::metadata(folder).map(|_| folder.to_path_buf()))?;
    // `\\?\C:\…` and `\\?\UNC\server\share\…`, which Windows PowerShell and Command Prompt don't take.
    let mut parts = real.components();
    let root = match parts.next() {
        Some(Component::Prefix(prefix)) => match prefix.kind() {
            Prefix::VerbatimDisk(letter) => PathBuf::from(format!("{}:", char::from(letter))),
            Prefix::VerbatimUNC(server, share) => {
                let mut root = std::ffi::OsString::from(r"\\");
                root.push(server);
                root.push(r"\");
                root.push(share);
                root.into()
            }
            _ => return Ok(real),
        },
        _ => return Ok(real),
    };
    Ok(root.join(parts.as_path()))
}

/// The folder at `folder` with the `\\?\` prefix. Without it Windows takes a file called `nul` for a device.
fn exact(folder: &Path) -> PathBuf {
    fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
}

/// Every file in the folder at `folder` and in those under it, by its path from there, in an order that doesn't depend
/// on how the drive lists them. Links are followed: what they lead to is what would run.
///
/// # Errors
///
/// When a folder can't be read, or there are more than `most_files` files and folders or `most_bytes` in it.
fn files_in(folder: &Path, most_files: usize, most_bytes: u64) -> Result<Vec<PathBuf>, Error> {
    let mut files = Vec::new();
    let mut folders = vec![PathBuf::new()];
    // Folders count too: there could be any number of empty ones.
    let (mut count, mut bytes) = (0, 0);
    let exact = exact(folder);
    while let Some(inside) = folders.pop() {
        let place = folder.join(&inside);
        for entry in fs::read_dir(exact_path(&exact.join(&inside))).map_err(Error::inside(&place))? {
            let name = entry.map_err(Error::file(&place))?.file_name();
            if inside.as_os_str().is_empty() && name == GIT {
                continue;
            }
            let path = inside.join(&name);
            // Not the entry's own, which are the link's.
            let found = fs::metadata(exact_path(&exact.join(&path))).map_err(Error::inside(place.join(&name)))?;
            count += 1;
            if found.is_dir() {
                folders.push(path);
            } else {
                bytes += found.len();
                files.push(path);
            }
            if count > most_files || bytes > most_bytes {
                return Err(Error::TooMuch);
            }
        }
    }
    files.sort_unstable();
    Ok(files)
}

/// What the plugin in the folder at `folder` is: a hash of the names and contents of all its `files`, and of
/// `manifest`, the text its commands were read from. That one is among the files as well. If it changes between the two
/// readings, the hash is that of neither plugin, so nobody allows a line they weren't shown.
///
/// # Errors
///
/// When a file can't be read.
fn fingerprint(folder: &Path, files: &[PathBuf], manifest: &str) -> Result<String, Error> {
    let mut all = blake3::Hasher::new();
    all.update(blake3::hash(manifest.as_bytes()).as_bytes());
    let exact = exact(folder);
    for file in files {
        let mut contents = blake3::Hasher::new();
        open(&exact_path(&exact.join(file)))
            .and_then(|file| contents.update_reader(file).map(drop))
            .map_err(Error::file(folder.join(file)))?;
        let name = file.as_os_str().as_encoded_bytes();
        // Its length first, so that no name can be read as one name, the hash after it and another name.
        all.update(&(name.len() as u64).to_le_bytes());
        all.update(name);
        all.update(contents.finalize().as_bytes());
    }
    Ok(all.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::name_with;
    use glint_model::custom::Problem;
    use glint_win::files::make_junction;

    /// A folder for plugins, of one test's own, removed when dropped.
    struct Plugins(PathBuf);

    impl Plugins {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("glint-plugins & {name} {}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        /// Puts `text` in the file at `path` in the folder.
        fn file(&self, path: &str, text: &str) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }

        /// A plugin in the folder `id` whose one command, "Copy", runs the script beside it.
        fn copier(&self, id: &str) {
            self.file(
                &format!("{id}/plugin.json"),
                r#"{"commands": [{"label": "Copy", "run": "{plugin}/copy.cmd {path}"}]}"#,
            );
            self.file(&format!("{id}/copy.cmd"), "@copy %1 copied.txt");
        }

        fn list(&self) -> Vec<Found> {
            list_in(&self.0).expect("the folder is there")
        }

        /// The question that choosing "Copy" of the plugin `id` asks.
        fn question(&self, id: &str, allowed: Option<&str>) -> Question {
            match run_in(&self.0, id, "Copy", allowed, |_, _| panic!("it isn't allowed")) {
                Ok(Outcome::Ask(question)) => *question,
                other => panic!("{other:?}"),
            }
        }

        /// What the files of the plugin `id` are now.
        fn fingerprint(&self, id: &str) -> String {
            self.question(id, None).fingerprint
        }
    }

    impl Drop for Plugins {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn plugins_are_the_folders_with_a_manifest_and_the_others_say_what_is_wrong() {
        let plugins = Plugins::new("list");
        let manifest = |name: &str| format!(r#"{{"name": "{name}", "commands": [{{"label": "A", "run": "a.exe"}}]}}"#);
        plugins.file("zip/plugin.json", &manifest("Archive 10"));
        plugins.file("seven/plugin.json", &manifest("archive 9"));
        plugins.file(
            "broken/plugin.json",
            r#"{"commands": [{"label": "A", "run": "a.exe {nam}"}]}"#,
        );
        plugins.file("no manifest/readme.md", "");
        plugins.file("long/plugin.json", &" ".repeat(1 + (1 << 20)));
        plugins.file(".hidden/plugin.json", &manifest("Hidden"));
        plugins.file("a file.txt", "");
        fs::create_dir_all(plugins.0.join("folder/plugin.json")).unwrap();
        fs::create_dir(plugins.0.join(name_with("odd", 0xD800, ""))).unwrap();
        plugins.file("utf-16/plugin.json", "");
        let utf16: Vec<u8> = "\u{FEFF}{}".encode_utf16().flat_map(u16::to_le_bytes).collect();
        fs::write(plugins.0.join("utf-16/plugin.json"), utf16).unwrap();

        let found = plugins.list();
        let names: Vec<_> = found.iter().map(|found| (found.name(), &*found.id)).collect();
        assert_eq!(
            names,
            [
                ("archive 9", "seven"),
                ("Archive 10", "zip"),
                ("broken", "broken"),
                ("folder", "folder"),
                ("long", "long"),
                ("no manifest", "no manifest"),
                ("utf-16", "utf-16"),
            ]
        );
        let wrong = |id: &str| {
            let found = found.iter().find(|found| found.id == id).expect("it is listed");
            found.plugin.clone().expect_err(id)
        };
        assert_eq!(
            wrong("broken"),
            NotRead::Fault(Fault::Command {
                number: 1,
                problem: Problem::UnknownToken("nam".into())
            })
        );
        assert_eq!(wrong("no manifest"), NotRead::NoManifest);
        assert_eq!(wrong("long"), NotRead::TooLong);
        assert_eq!(wrong("utf-16"), NotRead::NotUtf8);
        assert!(matches!(wrong("folder"), NotRead::Unreadable(_)));
    }

    #[test]
    fn without_the_folder_there_are_no_plugins() {
        let plugins = Plugins::new("none");
        assert_eq!(list_in(&plugins.0.join("not there")).unwrap(), []);
        assert_eq!(plugins.list(), []);
    }

    #[test]
    fn a_command_runs_once_its_plugin_is_allowed_and_nothing_runs_before() {
        let plugins = Plugins::new("run");
        plugins.copier("copier");
        let question = plugins.question("copier", None);
        assert_eq!(question.plugin.name, "copier");
        assert!(!question.is_changed && !question.is_downloaded);
        // As every program takes it: a folder that is there, without the prefix that some don't know.
        assert!(question.folder.is_dir() && !into_text(&question.folder).starts_with(r"\\?\"));
        assert_eq!(
            fs::canonicalize(&question.folder).unwrap(),
            fs::canonicalize(plugins.0.join("copier")).unwrap()
        );
        let mut started = Vec::new();
        let outcome = run_in(
            &plugins.0,
            "copier",
            "Copy",
            Some(&question.fingerprint),
            |command, plugin| {
                started.push((command.label.clone(), plugin.to_path_buf()));
                Ok(())
            },
        );
        assert_eq!(outcome.unwrap(), Outcome::Started);
        assert_eq!(started, [("Copy".to_owned(), question.folder)]);
    }

    #[test]
    fn why_a_command_was_not_started_is_passed_on() {
        let plugins = Plugins::new("refused");
        plugins.copier("copier");
        let allowed = plugins.fingerprint("copier");
        let refused = run_in(&plugins.0, "copier", "Copy", Some(&allowed), |_, _| {
            Err(shell::Error::TooManyRuns)
        });
        assert!(matches!(refused, Err(Error::Run(shell::Error::TooManyRuns))));
    }

    #[test]
    fn any_change_to_its_files_asks_again() {
        let plugins = Plugins::new("changes");
        plugins.copier("copier");
        plugins.file("copier/lib/part.txt", "one");
        let allowed = plugins.fingerprint("copier");
        assert_eq!(plugins.fingerprint("copier"), allowed, "nothing changed");
        let asks = |what: &str| {
            let question = plugins.question("copier", Some(&allowed));
            assert!(question.is_changed, "{what}");
            assert_ne!(question.fingerprint, allowed, "{what}");
        };
        plugins.file("copier/lib/part.txt", "two");
        asks("a file under it, as long as it was");
        plugins.file("copier/lib/part.txt", "one");
        plugins.file("copier/new.txt", "");
        asks("a new file, with nothing in it");
        fs::remove_file(plugins.0.join("copier/new.txt")).unwrap();
        fs::rename(
            plugins.0.join("copier/lib/part.txt"),
            plugins.0.join("copier/lib/parts.txt"),
        )
        .unwrap();
        asks("another name");
        fs::rename(
            plugins.0.join("copier/lib/parts.txt"),
            plugins.0.join("copier/lib/part.txt"),
        )
        .unwrap();
        assert_eq!(plugins.fingerprint("copier"), allowed, "all is as it was");
        // A fetch changes this, and none of the plugin.
        plugins.file("copier/.git/FETCH_HEAD", "x");
        assert_eq!(plugins.fingerprint("copier"), allowed);
        // Python reads these before the files they were made of.
        plugins.file("copier/__pycache__/part.pyc", "x");
        asks("what another program made");
    }

    #[test]
    fn a_plugin_is_the_same_wherever_it_is_and_in_whatever_order_it_was_written() {
        let plugins = Plugins::new("order");
        let hash = |id: &str, files: &[&str], manifest: &str| {
            for file in files {
                plugins.file(&format!("{id}/{file}"), "");
            }
            let folder = plugins.0.join(id);
            fingerprint(&folder, &files_in(&folder, 9, 9).unwrap(), manifest).unwrap()
        };
        let one = hash("one", &["b/c", "a"], "{}");
        assert_eq!(hash("two", &["a", "b/c"], "{}"), one);
        assert_ne!(hash("three", &["a", "b/d"], "{}"), one);
        assert_ne!(hash("one", &[], "{ }"), one, "its manifest changed after it was read");
    }

    /// Given the path as it stands, Windows drops the dot and finds the other file or none, and `nul` is a device to it,
    /// though `2>nul` in Git Bash makes a file of that name.
    #[test]
    fn a_file_with_a_name_that_windows_misreads_is_read_as_well() {
        let plugins = Plugins::new("names");
        plugins.copier("copier");
        let exact = fs::canonicalize(&plugins.0).unwrap();
        let write = |file: &str, text: &str| fs::write(exact.join(file), text).unwrap();
        fs::create_dir(exact.join(r"copier\lib.")).unwrap();
        for file in [r"copier\notes", r"copier\notes.", r"copier\lib.\part ", r"copier\nul"] {
            write(file, "one");
        }
        let allowed = plugins.fingerprint("copier");
        for file in [r"copier\notes.", r"copier\lib.\part ", r"copier\nul"] {
            write(file, "two");
            assert_ne!(plugins.fingerprint("copier"), allowed, "{file}");
            write(file, "one");
        }
        assert_eq!(plugins.fingerprint("copier"), allowed);
    }

    /// Whoever writes a plugin can leave it where they write it.
    #[test]
    fn a_plugin_can_be_a_link_to_its_folder() {
        let (plugins, elsewhere) = (Plugins::new("link"), Plugins::new("link to"));
        elsewhere.copier("written");
        let written = elsewhere.0.join("written");
        make_junction(&plugins.0.join("copier"), &written).unwrap();
        assert!(plugins.list()[0].plugin.is_ok());
        let allowed = plugins.question("copier", None);
        let place = |folder: &Path| fs::canonicalize(folder).unwrap();
        assert_eq!(place(&allowed.folder), place(&written));
        assert_ne!(allowed.folder, plugins.0.join("copier"), "it runs where its files are");
        elsewhere.file("written/copy.cmd", "@del %1");
        let changed = plugins.question("copier", Some(&allowed.fingerprint));
        assert!(changed.is_changed);
        fs::remove_dir_all(&written).unwrap();
        let gone = Found {
            id: "copier".into(),
            plugin: Err(NotRead::NoManifest),
        };
        assert_eq!(plugins.list(), [gone], "it is still listed");
    }

    #[test]
    fn a_question_says_when_a_file_came_from_the_internet() {
        let plugins = Plugins::new("internet");
        plugins.copier("copier");
        let exact = fs::canonicalize(&plugins.0).unwrap();
        let mark = |file: &str, zone: u32| {
            let mut stream = exact.join(file).into_os_string();
            stream.push(":Zone.Identifier");
            fs::write(stream, format!("[ZoneTransfer]\r\nZoneId={zone}\r\n")).unwrap();
        };
        mark(r"copier\copy.cmd", 1);
        let local = plugins.question("copier", None);
        assert!(!local.is_downloaded, "from the local network");
        mark(r"copier\copy.cmd", 3);
        let downloaded = plugins.question("copier", None);
        assert!(downloaded.is_downloaded);
        assert_eq!(
            downloaded.fingerprint, local.fingerprint,
            "a mark is no part of the file"
        );
        mark(r"copier\copy.cmd", 1);
        // Windows drops the dot of the path as it stands, and finds no such file.
        fs::create_dir(exact.join(r"copier\lib.")).unwrap();
        mark(r"copier\lib.\part", 3);
        assert!(plugins.question("copier", None).is_downloaded);
    }

    #[test]
    fn a_plugin_that_changed_since_the_menu_was_made_says_so() {
        let plugins = Plugins::new("gone");
        plugins.copier("copier");
        let allowed = plugins.fingerprint("copier");
        let run = |id: &str, label: &str| {
            run_in(&plugins.0, id, label, Some(&allowed), |_, _| panic!("it can't run")).unwrap_err()
        };
        assert!(matches!(run("copier", "Move"), Error::NoCommand));
        assert!(matches!(run("gone", "Copy"), Error::File { error, .. } if error.kind() == io::ErrorKind::NotFound));
        plugins.file("copier/plugin.json", "{");
        assert!(matches!(run("copier", "Copy"), Error::NotRead));
    }

    #[test]
    fn a_folder_with_too_much_in_it_is_refused() {
        let plugins = Plugins::new("much");
        for file in ["a", "lib/b", "lib/c"] {
            plugins.file(&format!("copier/{file}"), "1234");
        }
        let files = |most_files, most_bytes| files_in(&plugins.0.join("copier"), most_files, most_bytes);
        // The folder counts, and has no bytes of its own.
        assert_eq!(files(4, 12).unwrap().len(), 3);
        assert!(matches!(files(3, 12), Err(Error::TooMuch)));
        assert!(matches!(files(4, 11), Err(Error::TooMuch)));
        // It leads back to the folder around it. Windows stops at 63 links, before there are too many files.
        make_junction(&plugins.0.join("copier/lib/all"), &plugins.0.join("copier")).unwrap();
        assert!(matches!(files(100, 1 << 20), Err(Error::TooMuch)));
        assert!(matches!(files(MOST_FILES, MOST_BYTES), Err(Error::TooMuch)));
    }

    /// A link can lead to one, and to a pipe where nobody ever says anything.
    #[test]
    fn a_device_is_not_read() {
        let refused = open(Path::new("NUL")).unwrap_err();
        assert_eq!(refused.raw_os_error(), Some(ERROR_CANT_ACCESS_FILE.0.cast_signed()));
    }
}
