//! The plugins on this PC: the folders in Glint's own `plugins` folder with a `plugin.json` in them
//! (`glint_model::plugins`, docs/plugins.md), and running their commands.
//!
//! A command either starts a program or is a function of the plugin's own code. A program can do all that the person can,
//! so a plugin that starts any is agreed to as it is: every file in its folder is hashed before each run, and once one
//! of them has changed, by an update or by another program, Glint asks again. That keeps changes from going unseen. It is
//! no sandbox. The code of a plugin has a process of its own (`running`), which gets no more than the person agreed to.
//! Glint asks again when it wants more.

use crate::fsx::file_error;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::host::{self, PathResolver};
use crate::tools::ENGINE;
use crate::xray::{INTERNET, zone_of};
use crate::{said, shell};
use glint_model::collate::compare_base_numeric;
use glint_model::english;
use glint_model::format::{format_count, format_size};
use glint_model::paths::into_text;
use glint_model::plugins::market::Origin;
use glint_model::plugins::{Agreed, Fault, MANIFEST, Plugin};
use glint_win::files::is_on_disk;
use glint_win::text::exact_path;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::os::windows::fs::{FileTypeExt as _, MetadataExt as _};
use std::path::{Component, Path, PathBuf, Prefix};
use windows::Win32::Foundation::{ERROR_CANT_ACCESS_FILE, ERROR_CANT_RESOLVE_FILENAME};

mod agents;
mod around;
mod begun;
mod calls;
mod check;
mod edit;
mod engine;
mod files;
mod finds;
mod given;
mod input;
mod make;
pub mod market;
mod native;
mod net;
mod pack;
mod passwords;
mod pictures;
mod plans;
mod programs;
mod running;
mod signs;
mod stored;
mod talk;
mod thumbnails;
mod walk;
mod watch;
mod wish;

pub use agents::serves_an_agent;
pub(crate) use agents::{ticket, worker};
pub use around::around;
pub use calls::{Answer, Leads, columns, given, marks, open, question, search, take_back};
pub use check::check;
pub use edit::edit;
pub use engine::sweep;
pub use files::is_opened;
pub use given::{Given, Kind};
pub use make::{New, make, renew};
pub use native::{LARGEST as LARGEST_PROGRAM, Unsigned};
pub use pack::pack;
pub use pictures::{Drawing, Drawn, Frame, draw, read_svgs_by};
pub use plans::{Carried, Change, carry_out, remove_made};
pub(crate) use running::end_idle;
pub use running::{Act, Event, Function, News, Session, Shows, Stopped, log};
pub use signs::{Signs, signs};
pub use thumbnails::thumbnail;
pub use watch::{Watch, watch};
pub use wish::{AskedLook, Deed, Picks, Reply, Step, Wish};

/// The most plugins read: menus read them all.
const MOST_PLUGINS: usize = 100;

/// The longest manifest read, in bytes.
pub const LONGEST_MANIFEST: u64 = 256 << 10;

/// The most files and folders a plugin has in its folder, and the most bytes: all of them are read before each run.
const MOST_FILES: usize = 2_000;
const MOST_BYTES: u64 = 512 << 20;

/// The files that a plugin's icon can be, the one that is taken first in front, and the one that says more about it.
const ICONS: [&str; 2] = ["icon.svg", "icon.png"];
const PAGE: &str = "README.md";

/// The most bytes of one of these.
const MOST_SHOWN: u64 = 1 << 20;

/// Git's own folder in a plugin's, which changes with every fetch. No other folder is left out of what is allowed, and no
/// command leads into this one (`glint_model::custom::Problem::Unread`).
const GIT: &str = ".git";

/// Why the plugins couldn't be listed, or a command of one didn't run. The window shows the text.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Glint was started as administrator, and what a plugin starts would have these rights too, or could get them.
    #[error("{}", said(english!("Plugins don't run while Glint runs as administrator."), &[]))]
    Administrator,
    /// The plugin's manifest is gone, or something is wrong in it. [`list`] says what.
    #[error("{}", said(english!("Glint can't use its {file} as it is now. Plugin marketplace → Installed says why."), &[("file", MANIFEST)]))]
    NotRead,
    /// The plugin doesn't have this part any more, since the menu was made that it was in.
    #[error("{}", said(english!("The plugin doesn't have this command anymore."), &[]))]
    NoCommand,
    /// There is no such plugin any more, as in a tab that was at a page of its.
    #[error("{}", said(english!("The plugin isn't here anymore."), &[]))]
    Gone,
    /// The person switched it off.
    #[error("{}", said(english!("The plugin is switched off."), &[]))]
    Off,
    /// The marketplace took the plugin back, for this reason.
    #[error("{}", said(english!("This plugin was taken out of the marketplace, so it doesn't run anymore: {why}"), &[("why", .0)]))]
    TakenBack(String),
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
    /// The command's program couldn't be started.
    #[error(transparent)]
    Run(#[from] shell::Error),
    /// What runs the code of plugins is gone, though it was here a moment ago.
    #[error("{}", said(english!("{name} is missing, which runs the code of plugins."), &[("name", ENGINE.name)]))]
    NoEngine,
    /// What looks at plugins ended before it had seen all of one. The last that it said.
    #[error("{}", said(english!("Glint couldn't check the plugin: {error}"), &[("error", .0)]))]
    NotLooked(String),
    /// There is something in the plugins' folder already that is called so.
    #[error("{}", said(english!("There is a folder called “{name}” among your plugins already."), &[("name", .0)]))]
    Taken(String),
    /// There is a link in it, called so, which could lead to anything on this PC. It isn't sent anywhere.
    #[error("{}", said(english!("“{name}” in the plugin's folder leads elsewhere, so the plugin can't be sent."), &[("name", .0)]))]
    Leads(String),
    /// The program that its maker writes it in couldn't be started.
    #[error("{}", said(english!("Couldn't start {name}: {error}"), &[("name", .name), ("error", &.error.to_string())]))]
    Editor {
        /// What it is called.
        name: String,
        /// What Windows says of it.
        error: io::Error,
    },
    /// The process for the plugin's code couldn't be started.
    #[error("{}", said(english!("Couldn't start the plugin: {error}"), &[("error", &file_error(.0))]))]
    Start(io::Error),
    /// One of the items has a name that no text can have, so the plugin's code couldn't ask for it.
    #[error("{}", said(english!("Plugins can't use an item with a name like this: {name}"), &[("name", .0)]))]
    OddName(String),
    /// Its code couldn't say what it was asked for.
    #[error(transparent)]
    Stopped(#[from] Stopped),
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
    /// Who put it there.
    pub origin: Origin,
    /// Why the marketplace took it back, if it did. It doesn't run then.
    pub taken_back: Option<String>,
    /// Whether its commands are in the menus: the person can switch that off.
    pub is_on: bool,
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
    /// Its code is a program, and not one that Glint runs.
    Unsigned(Unsigned),
}

/// What came of [`open`].
#[derive(Debug)]
pub enum Outcome {
    /// Its program was started.
    Started,
    /// The plugin's code runs it.
    Runs {
        /// The plugin, as it was agreed to.
        plugin: Box<Plugin>,
        /// What is under way.
        session: Session,
    },
    /// Nothing runs: the person has to be asked first.
    Ask(Box<Question>),
}

/// What the person is asked before a plugin runs for the first time, or with more than they agreed to, or while what runs
/// its code isn't here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The plugin as it is now. All of its commands are agreed to together.
    pub plugin: Plugin,
    /// Where its files are.
    pub folder: PathBuf,
    /// Whether some of them came from the internet, by the mark that Windows puts on what is downloaded.
    pub is_downloaded: bool,
    /// What it is about: to agree is to run it with this.
    pub now: Agreed,
    /// What the person agreed to before, if they did.
    pub before: Option<Agreed>,
    /// Whether it needs [`ENGINE`], which isn't here yet.
    pub needs_engine: bool,
}

impl Question {
    /// Whether it wants no more than the person has agreed to: all it needs then is what runs it.
    #[must_use]
    pub fn is_agreed(&self) -> bool {
        self.before.as_ref().is_some_and(|before| before.covers(&self.now))
    }
}

/// A plugin that the person agreed to, and `what` it is to do.
#[derive(Debug)]
struct Ready<T> {
    plugin: Plugin,
    what: T,
    /// Where the plugin's files are.
    folder: PathBuf,
    parts: Vec<Part>,
}

/// A file that a plugin is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Part {
    /// Its path from the plugin's folder on.
    path: PathBuf,
    size: u64,
    /// When it was written last, as Windows has it.
    written: u64,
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

/// What there is to use of plugins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Usable {
    /// The plugins, by name: those of [`list`] with a manifest that nothing is wrong in, but for those that are switched
    /// off and those that the marketplace took back.
    pub plugins: Vec<Plugin>,
    /// Whether [`ENGINE`] is here, which runs their code.
    pub has_engine: bool,
}

/// The plugins that can be used, and whether their code can run.
///
/// # Errors
///
/// As [`list`].
pub async fn usable() -> Result<Usable, Error> {
    let found = list().await?.into_iter();
    let on = found.filter(|found| found.is_on && found.taken_back.is_none());
    Ok(Usable {
        plugins: on.filter_map(|found| found.plugin.ok()).collect(),
        has_engine: spawn_blocking(engine::is_here).await?,
    })
}

/// Switches the plugin in the folder called `id` on or off.
///
/// # Errors
///
/// When that can't be written down, or Glint has no data folder.
pub async fn switch(id: String, on: bool) -> Result<(), Error> {
    spawn_blocking(move || {
        let plugins = folder()?;
        market::switch(&plugins, &id, on).map_err(Error::file(plugins))
    })
    .await?
}

/// The icon in the folder of the plugin called `id`: an SVG or a PNG. `None` when it has none that can be read.
pub async fn icon(id: String) -> Option<Vec<u8>> {
    spawn_blocking(move || shown_in(&folder().ok()?.join(id), &ICONS))
        .await
        .ok()?
}

/// What the plugin called `id` says of itself in its folder, in Markdown. `None` when it says nothing that can be read.
pub async fn page(id: String) -> Option<String> {
    let read = spawn_blocking(move || shown_in(&folder().ok()?.join(id), &[PAGE]));
    String::from_utf8(read.await.ok()??).ok()
}

/// The first of the files called `names` in the folder at `folder` that can be shown.
fn shown_in(folder: &Path, names: &[&str]) -> Option<Vec<u8>> {
    names.iter().find_map(|name| {
        let mut bytes = Vec::new();
        let file = open_file(&folder.join(name)).ok()?;
        let length = file.take(MOST_SHOWN + 1).read_to_end(&mut bytes).ok()?;
        (length as u64 <= MOST_SHOWN).then_some(bytes)
    })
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
    let read = |id: String| {
        let record = market::Record::of(plugins, &id);
        let version = record.as_ref().and_then(market::Record::version);
        Found {
            plugin: read(&plugins.join(&id), &id).map(|(plugin, _)| plugin),
            origin: version.map_or(Origin::Folder, Origin::Market),
            taken_back: record.and_then(|record| record.taken_back),
            is_on: !market::is_off(plugins, &id),
            id,
        }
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
    let file = match open_file(&folder.join(MANIFEST)) {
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
    native::holds(folder, &plugin).map_err(NotRead::Unsigned)?;
    Ok((plugin, text))
}

/// Opens the file at `path` to read all of it.
///
/// # Errors
///
/// When Windows can't, or a link leads to a pipe or a device there: whoever reads one may wait for ever.
fn open_file(path: &Path) -> io::Result<File> {
    let file = File::open(path)?;
    if is_on_disk(&file) {
        Ok(file)
    } else {
        Err(io::Error::from_raw_os_error(ERROR_CANT_ACCESS_FILE.0.cast_signed()))
    }
}

/// What `find` finds in the plugin in the folder called `id` in `plugins`, when that takes no more than was `agreed` to and
/// doesn't need what runs code first ([`Question::needs_engine`]). Otherwise what to ask.
///
/// # Errors
///
/// As [`open`], but for starting it.
fn ready<T>(
    plugins: &Path,
    id: &str,
    agreed: Option<Agreed>,
    find: impl FnOnce(&Plugin) -> Option<T>,
    needs_engine: impl FnOnce(&T) -> bool,
) -> Result<Result<Ready<T>, Box<Question>>, Error> {
    if let Some(why) = market::Record::of(plugins, id).and_then(|record| record.taken_back) {
        return Err(Error::TakenBack(why));
    }
    let folder = plugins.join(id);
    let folder = real(&folder).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => Error::Gone,
        _ => Error::file(folder)(error),
    })?;
    if market::is_off(plugins, id) {
        return Err(Error::Off);
    }
    let (plugin, manifest) = read(&folder, id).map_err(|_| Error::NotRead)?;
    let what = find(&plugin).ok_or(Error::NoCommand)?;
    let parts = parts_in(&folder, MOST_FILES, MOST_BYTES)?;
    // What its code can do is the same whatever is in it. A program can do anything.
    let files = plugin
        .starts_programs()
        .then(|| fingerprint(&folder, &parts, &manifest));
    let now = Agreed {
        in_making: agreed.as_ref().is_some_and(|agreed| agreed.in_making),
        ..Agreed::to(&plugin.may, files.transpose()?)
    };
    // A program of its own runs by itself.
    let needs_engine = plugin.native.is_none() && needs_engine(&what);
    if !needs_engine && agreed.as_ref().is_some_and(|agreed| agreed.covers(&now)) {
        return Ok(Ok(Ready {
            plugin,
            what,
            folder,
            parts,
        }));
    }
    let exact = exact(&folder);
    // A mark that can't be read may be one of the internet.
    let is_downloaded = |part: &Part| !matches!(zone_of(&exact.join(&part.path)), Ok(None | Some(..INTERNET)));
    Ok(Err(Box::new(Question {
        is_downloaded: parts.iter().any(is_downloaded),
        plugin,
        folder,
        now,
        before: agreed,
        needs_engine,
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
    Ok(common(&real))
}

/// `path` as every program takes one: Windows PowerShell and Command Prompt don't know `\\?\C:\…` and
/// `\\?\UNC\server\share\…`.
fn common(path: &Path) -> PathBuf {
    let mut parts = path.components();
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
            _ => return path.to_path_buf(),
        },
        _ => return path.to_path_buf(),
    };
    root.join(parts.as_path())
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
fn parts_in(folder: &Path, most_files: usize, most_bytes: u64) -> Result<Vec<Part>, Error> {
    let mut parts = Vec::new();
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
                parts.push(Part {
                    path,
                    size: found.len(),
                    written: found.last_write_time(),
                });
            }
            if count > most_files || bytes > most_bytes {
                return Err(Error::TooMuch);
            }
        }
    }
    parts.sort_unstable_by(|a, b| a.path.cmp(&b.path));
    Ok(parts)
}

/// What the plugin in the folder at `folder` is: a hash of the names and contents of all its `parts`, and of
/// `manifest`, the text its commands were read from. That one is among the files as well. If it changes between the two
/// readings, the hash is that of neither plugin, so nobody agrees to a line they weren't shown.
///
/// # Errors
///
/// When a file can't be read.
fn fingerprint(folder: &Path, parts: &[Part], manifest: &str) -> Result<String, Error> {
    let mut all = blake3::Hasher::new();
    all.update(blake3::hash(manifest.as_bytes()).as_bytes());
    let exact = exact(folder);
    for Part { path: file, .. } in parts {
        let mut contents = blake3::Hasher::new();
        open_file(&exact_path(&exact.join(file)))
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
    use glint_model::custom;
    use glint_model::plugins::{Part, PluginCommand, Problem};
    use glint_win::files::make_junction;

    /// The command "Copy" of the plugin `id`, as [`ready`] has it.
    ///
    /// # Errors
    ///
    /// As [`ready`].
    fn copy_of(
        plugins: &Path,
        id: &str,
        agreed: Option<Agreed>,
    ) -> Result<Result<Ready<PluginCommand>, Box<Question>>, Error> {
        ready(plugins, id, agreed, |plugin| plugin.command("Copy").cloned(), |_| false)
    }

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
        fn question(&self, id: &str, agreed: Option<&Agreed>) -> Question {
            match copy_of(&self.0, id, agreed.cloned()) {
                Ok(Err(question)) => *question,
                other => panic!("{other:?}"),
            }
        }

        /// What somebody agrees to with the plugin `id` as it is now.
        fn agree(&self, id: &str) -> Agreed {
            self.question(id, None).now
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
            NotRead::Fault(Fault::In {
                part: Part::Command,
                number: 1,
                problem: Problem::Command(custom::Problem::UnknownToken("nam".into()))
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
        assert!(question.before.is_none() && !question.is_downloaded);
        // As every program takes it: a folder that is there, without the prefix that some don't know.
        assert!(question.folder.is_dir() && !into_text(&question.folder).starts_with(r"\\?\"));
        assert_eq!(
            fs::canonicalize(&question.folder).unwrap(),
            fs::canonicalize(plugins.0.join("copier")).unwrap()
        );
        let ready = copy_of(&plugins.0, "copier", Some(question.now)).unwrap().unwrap();
        assert_eq!(ready.what.command.label, "Copy");
        assert_eq!(ready.folder, question.folder);
    }

    /// Its code can do what was agreed to and no more, whatever is in it.
    #[test]
    fn a_plugin_that_starts_no_programs_is_asked_about_again_only_when_it_wants_more() {
        let plugins = Plugins::new("code");
        let manifest = |may: &str| {
            let command = r#"{"label": "Copy", "call": "copy"}"#;
            let text = format!(r#"{{"main": "main.js", "may": [{may}], "commands": [{command}]}}"#);
            plugins.file("copier/plugin.json", &text);
        };
        plugins.file("copier/main.js", "one");
        manifest(r#"{"read": "chosen", "why": "To copy"}"#);
        let first = plugins.question("copier", None);
        assert_eq!(first.now.files, None);
        let agreed = |now: &Agreed| copy_of(&plugins.0, "copier", Some(now.clone())).unwrap();
        plugins.file("copier/main.js", "two, and longer");
        let ready = agreed(&first.now).expect("it wants no more");
        assert_eq!(ready.what.call.as_deref(), Some("copy"));
        assert_eq!(ready.parts.len(), 2);
        let more = r#"{"read": "chosen", "why": "To copy"}, {"write": "beside", "why": "To write the copy"}"#;
        manifest(more);
        let second = agreed(&first.now).expect_err("it wants more");
        assert_eq!(second.before.as_ref(), Some(&first.now));
        let is_new: Vec<bool> = second.plugin.may.iter().map(|one| !first.now.has(one)).collect();
        assert_eq!(is_new, [false, true]);
        assert!(agreed(&second.now).is_ok());
        manifest("");
        assert!(agreed(&second.now).is_ok(), "it wants less");
        // From here on a file that changes may be a program that it starts.
        let program = r#"{"commands": [{"label": "Copy", "run": "copy.exe"}]}"#;
        plugins.file("copier/plugin.json", program);
        assert!(agreed(&second.now).is_err());
    }

    /// Whoever agreed to it before is asked too: Glint downloads nothing by itself.
    #[test]
    fn a_plugin_without_what_runs_its_code_asks_for_that() {
        let plugins = Plugins::new("engine");
        plugins.copier("copier");
        let ask = |agreed: Option<&Agreed>, is_missing: bool| {
            let find = |plugin: &Plugin| plugin.command("Copy").map(|_| ());
            ready(&plugins.0, "copier", agreed.cloned(), find, |()| is_missing).unwrap()
        };
        let first = ask(None, true).unwrap_err();
        assert!(first.needs_engine && !first.is_agreed());
        let second = ask(Some(&first.now), true).unwrap_err();
        assert!(second.needs_engine && second.is_agreed());
        assert!(ask(Some(&first.now), false).is_ok());
        assert!(!ask(None, false).unwrap_err().needs_engine);
    }

    /// Whoever makes it changes its files all the time, and reads the question about more all the same.
    #[test]
    fn a_plugin_in_the_making_stays_so_when_it_wants_more() {
        let plugins = Plugins::new("making");
        plugins.copier("copier");
        let agreed = Agreed {
            in_making: true,
            ..plugins.agree("copier")
        };
        plugins.file("copier/copy.cmd", "@echo another");
        assert!(copy_of(&plugins.0, "copier", Some(agreed.clone())).unwrap().is_ok());
        plugins.file(
            "copier/plugin.json",
            r#"{"main": "a.js", "may": [{"read": "chosen", "why": "To copy"}], "commands": [{"label": "Copy", "call": "a"}]}"#,
        );
        let question = plugins.question("copier", Some(&agreed));
        assert!(question.now.in_making);
        assert!(copy_of(&plugins.0, "copier", Some(question.now)).unwrap().is_ok());
    }

    #[test]
    fn any_change_to_its_files_asks_again() {
        let plugins = Plugins::new("changes");
        plugins.copier("copier");
        plugins.file("copier/lib/part.txt", "one");
        let allowed = plugins.agree("copier");
        assert_eq!(plugins.agree("copier"), allowed, "nothing changed");
        let asks = |what: &str| {
            let question = plugins.question("copier", Some(&allowed));
            assert_eq!(question.before.as_ref(), Some(&allowed), "{what}");
            assert_ne!(question.now, allowed, "{what}");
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
        assert_eq!(plugins.agree("copier"), allowed, "all is as it was");
        // A fetch changes this, and none of the plugin.
        plugins.file("copier/.git/FETCH_HEAD", "x");
        assert_eq!(plugins.agree("copier"), allowed);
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
            fingerprint(&folder, &parts_in(&folder, 9, 9).unwrap(), manifest).unwrap()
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
        let allowed = plugins.agree("copier");
        for file in [r"copier\notes.", r"copier\lib.\part ", r"copier\nul"] {
            write(file, "two");
            assert_ne!(plugins.agree("copier"), allowed, "{file}");
            write(file, "one");
        }
        assert_eq!(plugins.agree("copier"), allowed);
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
        assert_ne!(plugins.agree("copier"), allowed.now);
        fs::remove_dir_all(&written).unwrap();
        let gone = Found {
            id: "copier".into(),
            plugin: Err(NotRead::NoManifest),
            origin: Origin::Folder,
            taken_back: None,
            is_on: true,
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
        assert_eq!(downloaded.now, local.now, "a mark is no part of the file");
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
        let allowed = plugins.agree("copier");
        let find = |plugin: &Plugin| plugin.command("Move").cloned();
        let none = ready(&plugins.0, "copier", Some(allowed.clone()), find, |_| false);
        assert!(matches!(none, Err(Error::NoCommand)));
        let run = |id: &str| copy_of(&plugins.0, id, Some(allowed.clone())).unwrap_err();
        assert!(matches!(run("gone"), Error::Gone));
        market::switch(&plugins.0, "copier", false).unwrap();
        assert!(matches!(run("copier"), Error::Off));
        market::switch(&plugins.0, "copier", true).unwrap();
        assert!(copy_of(&plugins.0, "copier", Some(allowed.clone())).unwrap().is_ok());
        plugins.file("copier/plugin.json", "{");
        assert!(matches!(run("copier"), Error::NotRead));
    }

    #[test]
    fn a_folder_with_too_much_in_it_is_refused() {
        let plugins = Plugins::new("much");
        for file in ["a", "lib/b", "lib/c"] {
            plugins.file(&format!("copier/{file}"), "1234");
        }
        let files = |most_files, most_bytes| parts_in(&plugins.0.join("copier"), most_files, most_bytes);
        // The folder counts, and has no bytes of its own.
        assert_eq!(files(4, 12).unwrap().len(), 3);
        assert!(matches!(files(3, 12), Err(Error::TooMuch)));
        assert!(matches!(files(4, 11), Err(Error::TooMuch)));
        // It leads back to the folder around it. Windows stops at 63 links, before there are too many files.
        make_junction(&plugins.0.join("copier/lib/all"), &plugins.0.join("copier")).unwrap();
        assert!(matches!(files(100, 1 << 20), Err(Error::TooMuch)));
        assert!(matches!(files(MOST_FILES, MOST_BYTES), Err(Error::TooMuch)));
    }

    #[test]
    fn a_plugin_whose_code_is_a_program_is_one_while_glints_makers_signed_that() {
        use super::native::tests::{HELD, PROGRAM};
        let plugins = Plugins::new("native");
        let manifest = format!(
            r#"{{"version": "1.2.3", "native": {{"exe": "studio.exe", "sig": "{HELD}"}},
                "places": [{{"label": "Studio", "call": "studio"}}]}}"#
        );
        plugins.file("theme-test/plugin.json", &manifest);
        plugins.file("theme-test/studio.exe", PROGRAM);
        assert!(plugins.list()[0].plugin.is_ok());
        // Nothing has to be downloaded to run it, whether or not what runs the code of others is here.
        let place = |agreed| {
            let find = |plugin: &Plugin| plugin.places.first().cloned();
            ready(&plugins.0, "theme-test", agreed, find, |_| true)
        };
        let question = match place(None) {
            Ok(Err(question)) => *question,
            other => panic!("{other:?}"),
        };
        assert!(!question.needs_engine && !question.is_agreed());
        assert!(matches!(place(Some(question.now.clone())), Ok(Ok(_))));

        // The same manifest with another program beside it is no plugin, wherever it came from.
        plugins.file("theme-test/studio.exe", "MZ: another program");
        let found = plugins.list().remove(0).plugin;
        assert_eq!(found, Err(NotRead::Unsigned(Unsigned::DoesNotHold)));
        assert!(matches!(place(Some(question.now.clone())), Err(Error::NotRead)));
        // And one of somebody else, who names a program and has no signature of Glint's makers for it.
        plugins.file("theme-test/plugin.json", &manifest.replace(HELD, "RWQ="));
        let found = plugins.list().remove(0).plugin;
        assert_eq!(found, Err(NotRead::Unsigned(Unsigned::DoesNotHold)));
        assert!(matches!(place(Some(question.now)), Err(Error::NotRead)));
    }

    /// A link can lead to one, and to a pipe where nobody ever says anything.
    #[test]
    fn a_device_is_not_read() {
        let refused = open_file(Path::new("NUL")).unwrap_err();
        assert_eq!(refused.raw_os_error(), Some(ERROR_CANT_ACCESS_FILE.0.cast_signed()));
    }
}
