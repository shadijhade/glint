//! The commands that packaged apps add to File Explorer's own menu: an antivirus's scan, Notepad's and an editor's, a
//! terminal's. The menu that Windows makes for a program is without them, so they are read here and added to it.
//!
//! A package's manifest says which commands it has and what for. The command itself is in a process of the app's, and says
//! for the items at hand what it is called, or that it isn't there. Starting that process takes a moment, so every
//! command has a thread of its own, which holds it for as long as the menu is there and runs it when it is chosen. One
//! that says nothing in time is left out.

mod manifest;

use super::{Kind, Subject};
use crate::threads::spawn_or_note;
use glint_win::gdi::Pixels;
use glint_win::icon::Icon;
use glint_win::menu::{Entry, Look};
use glint_win::process::package_path;
use glint_win::shell::{
    CommandClass, CommandFace, CommandItem, ExplorerCommand, FilledMenu, SharedItems, ShellItems, indirect_string,
};
use glint_win::{CallError, com};
use manifest::{App, Item};
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Component, Path, Prefix};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows_registry::{CLASSES_ROOT, CURRENT_USER, LOCAL_MACHINE};

/// Where Windows keeps the packages with classes that other programs may use, each under its full name.
const PACKAGES: &str = r"PackagedCom\Package";

/// Where the user, or an administrator, blocks classes from File Explorer's menus.
const BLOCKED: &str = r"Software\Microsoft\Windows\CurrentVersion\Shell Extensions\Blocked";

/// A package.
#[derive(Debug)]
struct Package {
    /// Its full name, with its version in it.
    name: String,
    /// Its apps with commands.
    apps: Vec<App>,
}

impl Package {
    /// The installed package called `name`. `None` when its manifest can't be read.
    fn read(name: String) -> Option<Self> {
        let manifest = package_path(&name)?.join("AppxManifest.xml");
        let apps = manifest::apps(&std::fs::read_to_string(manifest).ok()?);
        Some(Self { name, apps })
    }

    /// What `app` is called, in this PC's language.
    fn title_of(&self, app: &App) -> String {
        let identity = self.name.split('_').next().unwrap_or_default();
        let Some(name) = app.name.as_deref() else {
            return identity.to_owned();
        };
        let Some(resource) = name.strip_prefix("ms-resource:") else {
            return name.to_owned();
        };
        let resource = if resource.starts_with("//") {
            format!("ms-resource:{resource}")
        } else if let Some(path) = resource.strip_prefix('/') {
            format!("ms-resource://{identity}/{path}")
        } else {
            format!("ms-resource://{identity}/Resources/{resource}")
        };
        indirect_string(&format!("@{{{}?{resource}}}", self.name))
            .ok()
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| identity.to_owned())
    }
}

/// The packages installed for the user that have commands. A package's manifest is read once: a new version of it has
/// another name.
fn installed() -> Vec<Arc<Package>> {
    // Process-wide, as the packages are the user's, whichever window asks.
    static READ: Mutex<Option<HashMap<String, Arc<Package>>>> = Mutex::new(None);

    let Ok(names) = CLASSES_ROOT
        .open(PACKAGES)
        .and_then(|packages| Ok(packages.keys()?.collect::<Vec<String>>()))
    else {
        return Vec::new();
    };
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    let mut known = read.take().unwrap_or_default();
    let mut now = HashMap::new();
    let mut packages = Vec::new();
    for name in names {
        let package = known.remove(&name);
        if let Some(package) = package.or_else(|| Package::read(name.clone()).map(Arc::new)) {
            if !package.apps.is_empty() {
                packages.push(package.clone());
            }
            now.insert(name, package);
        }
    }
    *read = Some(now);
    packages
}

/// The classes blocked from File Explorer's menus.
fn blocked() -> HashSet<CommandClass> {
    let names = [CURRENT_USER, LOCAL_MACHINE].into_iter().filter_map(|root| {
        let blocked = root.open(BLOCKED).ok()?;
        Some(blocked.values().ok()?.map(|(name, _)| name).collect::<Vec<_>>())
    });
    names
        .flatten()
        .filter_map(|name| CommandClass::from_id(&name))
        .collect()
}

impl Item {
    /// What the item at `path` is.
    fn at(path: &Path) -> Self {
        let mut parts = path.components();
        if let Some(Component::Prefix(prefix)) = parts.next()
            && matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
            && parts.all(|part| part == Component::RootDir)
        {
            return Self::Drive;
        }
        if path.is_dir() {
            return Self::Folder;
        }
        let name = path.file_name().and_then(OsStr::to_str).unwrap_or_default();
        Self::File(
            name.rsplit_once('.')
                .map(|(_, extension)| format!(".{}", extension.to_lowercase())),
        )
    }
}

/// The commands of `packages` for `items`, each with what its app is called when there are several of it. Those of one
/// app follow each other, and share that text.
fn wanted(packages: &[Arc<Package>], blocked: &HashSet<CommandClass>, items: &[Item]) -> Vec<(Arc<str>, CommandClass)> {
    let mut wanted = Vec::new();
    for package in packages {
        for app in &package.apps {
            let classes: Vec<CommandClass> = app
                .commands
                .iter()
                .filter(|command| command.is_for(items) && !blocked.contains(&command.class))
                .map(|command| command.class)
                .collect();
            // Only a menu of several says whose they are, and Windows takes a while to find what an app is called.
            let title = if classes.len() > 1 {
                package.title_of(app)
            } else {
                String::new()
            };
            let title: Arc<str> = title.into();
            wanted.extend(classes.into_iter().map(|class| (title.clone(), class)));
        }
    }
    wanted
}

/// The commands for some items while they are read.
#[derive(Debug)]
pub(super) struct Reading(Receiver<Vec<Asked>>);

/// A command that was asked what it is.
#[derive(Debug)]
struct Asked {
    /// What its app is called, shared by the app's commands.
    app: Arc<str>,
    /// Hears the command, unless it isn't there for the items.
    answer: Receiver<Command>,
}

/// A command that is there for the items, held by its thread.
#[derive(Debug)]
struct Command {
    shape: Shape,
    /// Has the thread run it. The thread ends when this is dropped.
    run: Sender<Run>,
}

/// What a command puts in the menu.
#[derive(Debug)]
enum Shape {
    /// An item that runs it.
    Item(Look),
    /// An item with a menu of its commands and the lines between them (`None`).
    Menu(Look, Vec<Option<Look>>),
}

impl Shape {
    fn title(&self) -> &str {
        match self {
            Self::Item(look) | Self::Menu(look, _) => &look.title,
        }
    }
}

/// What a command's thread is to run.
struct Run {
    /// Which command of its menu, or the command itself.
    inner: Option<usize>,
    /// Told when it fails.
    failed: Box<dyn FnOnce(CallError) + Send>,
}

impl Reading {
    /// Begins to read the commands for `subject`, with pictures of `size` pixels on a side. Never waits.
    pub(super) fn begin(subject: Subject, size: u16) -> Self {
        let (tell, told) = channel();
        spawn_or_note("glint-commands", move || {
            let Subject { paths, kind } = subject;
            let items: Vec<Item> = match kind {
                Kind::Chosen | Kind::Place => paths.iter().map(|path| Item::at(path)).collect(),
                // Its commands are given the folder itself, as File Explorer gives it to them.
                Kind::Space => vec![Item::Space],
            };
            let wanted = wanted(&installed(), &blocked(), &items);
            if wanted.is_empty() {
                return;
            }
            // The commands' threads are in the multithreaded apartment. A command calls back while one waits for it, and
            // may do so afterwards: there that needs no messages.
            com::mta();
            let Ok(Ok(items)) = ShellItems::from_paths(&paths).map(|items| items.shared()) else {
                return;
            };
            let makes = wanted
                .into_iter()
                .map(|(app, class)| (app, move || ExplorerCommand::of(class)));
            // Whoever asked may have gone.
            let _ = tell.send(ask(makes, &items, size));
        });
        Self(told)
    }

    /// The commands that have answered, or do so within `patience`.
    fn answered(self, patience: Duration) -> Vec<(Arc<str>, Command)> {
        let until = Instant::now() + patience;
        let left = || until.saturating_duration_since(Instant::now());
        let asked = self.0.recv_timeout(left()).unwrap_or_default();
        asked
            .into_iter()
            .filter_map(|Asked { app, answer }| Some((app, answer.recv_timeout(left()).ok()?)))
            .collect()
    }

    /// Adds the commands that have answered, or do so within `patience`, to `menu`. Those that it has already, as an
    /// older way of the same app's to add them, are left out.
    pub(super) fn add_to(self, menu: &mut FilledMenu, patience: Duration) -> Commands {
        let mut answered = self.answered(patience);
        answered.retain(|(_, command)| !menu.says(command.shape.title()));
        let (entries, commands) = laid_out(answered);
        // The menu is Windows' own without those that can't be added.
        let _ = menu.add(entries);
        commands
    }
}

/// Asks the commands that `makes` make what they are for `items`, each on a thread of its own that holds it.
fn ask<M>(makes: impl IntoIterator<Item = (Arc<str>, M)>, items: &SharedItems, size: u16) -> Vec<Asked>
where
    M: FnOnce() -> Result<ExplorerCommand, CallError> + Send + 'static,
{
    let ask = |(app, make): (Arc<str>, M)| {
        let (tell, answer) = channel();
        let items = items.clone();
        spawn_or_note("glint-command", move || {
            com::mta();
            // One whose app doesn't start isn't there.
            if let (Ok(items), Ok(command)) = (items.get(), make()) {
                hold(&command, &items, size, &tell);
            }
        });
        Asked { app, answer }
    };
    makes.into_iter().map(ask).collect()
}

/// Tells `answer` what `command` is for `items`, and runs it when that is asked. Returns once it has, or once the menu
/// has gone, or at once when the command isn't there.
fn hold(command: &ExplorerCommand, items: &ShellItems, size: u16, answer: &Sender<Command>) {
    let look = |item: CommandItem| Look {
        picture: item.icon.and_then(|location| picture(&location, size)),
        title: item.title,
        enabled: item.enabled,
        checked: item.checked,
    };
    let CommandFace::Item(item) = command.face(items) else {
        return;
    };
    let mut inner = Vec::new();
    let shape = if item.opens {
        let mut looks = Vec::new();
        for command in command.commands() {
            looks.push(match command.face(items) {
                CommandFace::Hidden => continue,
                CommandFace::Line => None,
                CommandFace::Item(item) => Some(look(item)),
            });
            inner.push(command);
        }
        if looks.iter().all(Option::is_none) {
            return;
        }
        Shape::Menu(look(item), looks)
    } else {
        Shape::Item(look(item))
    };
    let (run, runs) = channel::<Run>();
    if answer.send(Command { shape, run }).is_err() {
        return;
    }
    let Ok(Run { inner: which, failed }) = runs.recv() else {
        return;
    };
    let chosen = which.map_or(Some(command), |place| inner.get(place));
    if let Some(Err(error)) = chosen.map(|command| command.run(items)) {
        failed(error);
    }
}

/// The picture at `location`, `size` pixels on a side.
fn picture(location: &OsStr, size: u16) -> Option<Pixels> {
    Icon::at(location, size)?.pixels()
}

/// The commands in a menu, by their numbers there: whose each is, and which of its menu.
#[derive(Debug, Default)]
pub(super) struct Commands(Vec<(Sender<Run>, Option<usize>)>);

impl Commands {
    /// Has the command with `number` run on its own thread. `failed` is told when it fails, and dropped when it is done,
    /// however long that takes.
    pub(super) fn run(&self, number: u32, failed: impl FnOnce(CallError) + Send + 'static) {
        let Some((run, inner)) = self.0.get(number as usize) else {
            return;
        };
        // Its thread waits for this, and for nothing else.
        let _ = run.send(Run {
            inner: *inner,
            failed: Box::new(failed),
        });
    }

    /// Numbers what `command` puts in the menu.
    fn enter(&mut self, Command { shape, run }: Command) -> Entry {
        let mut number = |inner| {
            let number = u32::try_from(self.0.len()).unwrap_or(u32::MAX);
            self.0.push((run.clone(), inner));
            number
        };
        match shape {
            Shape::Item(look) => Entry::Command(look, number(None)),
            Shape::Menu(look, inner) => {
                let inner = inner.into_iter().enumerate().map(|(place, look)| match look {
                    Some(look) => Entry::Command(look, number(Some(place))),
                    None => Entry::Line,
                });
                Entry::Menu(look, inner.collect())
            }
        }
    }
}

/// How `answered` goes into a menu: the commands of an app with several in a menu under its name, as File Explorer has
/// them, and any other as it is.
fn laid_out(answered: Vec<(Arc<str>, Command)>) -> (Vec<Entry>, Commands) {
    let mut commands = Commands::default();
    let mut entries = Vec::new();
    let mut answered = answered.into_iter().peekable();
    while let Some((app, first)) = answered.next() {
        let mut own = vec![commands.enter(first)];
        while let Some((_, next)) = answered.next_if(|(of, _)| Arc::ptr_eq(of, &app)) {
            own.push(commands.enter(next));
        }
        if own.len() == 1 {
            entries.append(&mut own);
        } else {
            entries.push(Entry::Menu(Look::plain(app.replace('&', "&&")), own));
        }
    }
    (entries, commands)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use glint_win::shell::command_stage::Played;
    use glint_win::shell::{MenuItems, menu_stage};
    use std::path::PathBuf;
    use std::sync::mpsc::RecvTimeoutError;

    /// How long a test waits for what has to come.
    pub(in super::super) const COMES: Duration = Duration::from_secs(10);

    const EDIT: &str = "CA6CC9F1-867A-481E-951E-A28C5E4F01EA";
    const INSIGHT: &str = "898C4767-C038-447C-A4CE-C8605E22D4DC";
    const SCAN: &str = "A85E64E1-BDAF-4F47-956F-078F56069684";
    const NOBODYS: &str = "7D1B3A52-5C0E-4C6B-9C6E-0F6E5A3B2C1D";

    /// A command for a test to read.
    pub(in super::super) enum Of {
        Command(Played),
        /// One whose app doesn't start.
        NoApp,
        /// One that answers once the sender of this has gone.
        Late(Played, Receiver<()>),
    }

    fn windows() -> PathBuf {
        PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot is set"))
    }

    fn class(id: &str) -> CommandClass {
        CommandClass::from_id(id).expect("a class")
    }

    /// `commands` as they are read, each with what its app is called. Those of an app without a name are each of another.
    pub(in super::super) fn reading(commands: Vec<(&'static str, Of)>) -> Reading {
        let (tell, told) = channel();
        crate::named_thread("glint-test-commands", move || {
            com::mta();
            let items = ShellItems::from_paths(&[windows()]).expect("the shell finds Windows' folder");
            let items = items.shared().expect("the items for any thread");
            let mut app: Arc<str> = "".into();
            let makes = commands.into_iter().map(|(name, of)| {
                if name.is_empty() || *app != *name {
                    app = name.into();
                }
                let make = move || match of {
                    Of::Command(played) => Ok(played.command()),
                    Of::NoApp => ExplorerCommand::of(class(NOBODYS)),
                    Of::Late(played, wait) => {
                        let _ = wait.recv();
                        Ok(played.command())
                    }
                };
                (app.clone(), make)
            });
            // The test may have all it wanted.
            let _ = tell.send(ask(makes, &items, 16));
        });
        Reading(told)
    }

    /// What `entries` say and their numbers, a menu's own after it.
    fn said(entries: &[Entry]) -> Vec<String> {
        let one = |entry: &Entry| match entry {
            Entry::Line => "-".to_owned(),
            Entry::Command(look, number) => format!("{} {number}", look.title),
            Entry::Menu(look, inner) => format!("{} [{}]", look.title, said(inner).join(", ")),
        };
        entries.iter().map(one).collect()
    }

    /// Runs the command with `number` until it is done: the call that failed, if one did.
    fn failure(commands: &Commands, number: u32) -> Option<&'static str> {
        let (tell, failed) = channel();
        commands.run(number, move |error| {
            let _ = tell.send(error.call());
        });
        match failed.recv_timeout(COMES) {
            Ok(call) => Some(call),
            Err(RecvTimeoutError::Disconnected) => None,
            Err(RecvTimeoutError::Timeout) => panic!("it isn't done"),
        }
    }

    #[test]
    fn what_an_item_is_is_told_from_its_path() {
        let windows = windows();
        assert_eq!(Item::at(&windows), Item::Folder);
        let drive = windows.ancestors().last().expect("its drive");
        assert_eq!(Item::at(drive), Item::Drive);
        let file = |name: &str| Item::at(&windows.join(name));
        assert_eq!(file("no such item.TXT"), Item::File(Some(".txt".into())));
        assert_eq!(file(".no-such-item"), Item::File(Some(".no-such-item".into())));
        assert_eq!(file("no such item"), Item::File(None));
    }

    /// The package `name` of an app called `app`, which has a command of each of `classes` for any file.
    fn package(name: &str, app: &str, classes: &[&str]) -> Arc<Package> {
        let verb = |id: &&str| format!(r#"<Verb Id="{id}" Clsid="{id}"/>"#);
        let verbs: String = classes.iter().map(verb).collect();
        let xml = format!(
            r#"<Package><Application><VisualElements DisplayName="{app}"/>
            <Extension Category="windows.fileExplorerContextMenus"><ItemType Type="*">{verbs}</ItemType></Extension>
            </Application></Package>"#
        );
        Arc::new(Package {
            name: name.into(),
            apps: manifest::apps(&xml),
        })
    }

    #[test]
    fn the_commands_for_the_items_are_wanted_unless_they_are_blocked() {
        let packages = [
            package("Editor_1.0.0.0_x64__abc", "Editor", &[EDIT]),
            // Its app's name is a text of a package that isn't here, so it goes by the package's own.
            package("Antivirus_1.0.0.0_x64__abc", "ms-resource:Name", &[SCAN, INSIGHT]),
        ];
        let found = |blocked: &[&str], items: &[Item]| -> Vec<(String, CommandClass)> {
            let blocked = blocked.iter().map(|id| class(id)).collect();
            let wanted = wanted(&packages, &blocked, items);
            wanted
                .into_iter()
                .map(|(app, class)| (app.to_string(), class))
                .collect()
        };
        let named = |name: &str, id| (name.to_owned(), class(id));
        let file = [Item::File(None)];
        assert_eq!(
            found(&[], &file),
            [named("", EDIT), named("Antivirus", INSIGHT), named("Antivirus", SCAN)]
        );
        assert_eq!(found(&[SCAN], &file), [named("", EDIT), named("", INSIGHT)]);
        assert_eq!(found(&[SCAN, INSIGHT, EDIT], &file), []);
        assert_eq!(found(&[], &[Item::File(None), Item::Folder]), []);
    }

    #[test]
    fn the_commands_of_an_app_with_several_are_in_a_menu_under_its_name() {
        let (ran, runs) = channel();
        let played = |title: &str| Played::new(title, ran.clone());
        let more = played("More").with(vec![
            played("One"),
            Played::line(ran.clone()),
            // Nothing to show, so it isn't there.
            played(""),
            played("Two"),
        ]);
        let commands = vec![
            ("", Of::Command(played("Edit"))),
            ("Cats & Dogs", Of::Command(played("Scan"))),
            ("Cats & Dogs", Of::Command(played("Fails"))),
            ("Only one of two", Of::Command(played("Open"))),
            ("Only one of two", Of::Command(played(""))),
            ("", Of::NoApp),
            ("", Of::Command(more)),
            ("", Of::Command(played("Empty").with(vec![played("")]))),
        ];
        let (entries, commands) = laid_out(reading(commands).answered(COMES));
        assert_eq!(
            said(&entries),
            [
                "Edit 0",
                "Cats && Dogs [Scan 1, Fails 2]",
                "Open 3",
                "More [One 4, -, Two 5]"
            ]
        );
        for (number, title, failed) in [
            (1, "Scan", None),
            (5, "Two", None),
            (2, "Fails", Some("IExplorerCommand::Invoke")),
        ] {
            assert_eq!(failure(&commands, number), failed, "{title}");
            assert_eq!(runs.try_recv().as_deref(), Ok(title));
        }
        assert_eq!(failure(&commands, 6), None, "there is none");
    }

    #[test]
    fn one_that_says_nothing_in_time_is_left_out() {
        let (go, wait) = channel();
        let late = Of::Late(Played::new("Late", channel().0), wait);
        let answered = reading(vec![("", late)]).answered(Duration::from_millis(50));
        assert!(answered.is_empty(), "{answered:?}");
        drop(go);
    }

    #[test]
    fn what_the_menu_has_already_is_not_added_again() {
        let (ran, runs) = channel();
        let items = ["Open", "Scan with Test..."].map(|name| menu_stage::Item { name, verb: "" });
        let mut menu = menu_stage::menu(&items, channel().0)
            .fill(MenuItems::NORMAL)
            .expect("a menu");
        let commands = ["&Scan with Test...", "Edit"].map(|title| ("", Of::Command(Played::new(title, ran.clone()))));
        let commands = reading(commands.into()).add_to(&mut menu, COMES);
        assert!(menu.says("Edit"));
        assert_eq!(failure(&commands, 0), None);
        assert_eq!(runs.try_recv().as_deref(), Ok("Edit"));
    }

    #[test]
    #[ignore = "starts the apps of this PC that have commands"]
    fn lists_this_pcs_commands() {
        let windows = windows();
        let drive = windows.ancestors().last().expect("its drive").to_owned();
        for subject in [
            Subject::place(windows.join("win.ini")),
            Subject::place(windows.join(r"Web\Screen\img100.jpg")),
            Subject::place(windows.clone()),
            Subject::place(drive),
            Subject::space(windows),
        ] {
            let begun = Instant::now();
            let answered = Reading::begin(subject.clone(), 16).answered(COMES);
            let (entries, _) = laid_out(answered);
            println!("{subject:?} in {:?}: {:#?}", begun.elapsed(), said(&entries));
        }
    }
}
