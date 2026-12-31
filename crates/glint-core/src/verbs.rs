//! File Explorer's "Open in Glint" (on the right-click menu of folders, of the empty space in a
//! folder, and of drives) and, when asked, the app as what a double-click opens folders with:
//! per-user shell verbs under HKCU\Software\Classes, so no administrator rights. They run this
//! copy's exe, so only an installed copy adds them: one the setup program installed (its uninstaller
//! takes them out again: installer/hooks.nsh), or one Scoop installed, run through the app's
//! `current` link (`scoop uninstall` takes them out: the manifest from scripts/package-manifests.mjs).
//! Any copy that starts and finds them running an exe that's gone points them at itself or removes
//! them, except a portable one, which leaves them alone: they are never its own. File Explorer is never left
//! running a missing program. Turning an option off removes exactly what turning it on added, and puts back
//! what folders opened with before.
//!
//! A portable copy has verbs of its own beside those, and only while it runs: it adds what was turned on for this PC
//! ([`crate::portable::choices`]) as it starts and takes it out as it quits ([`leave`]). They are keys that Windows
//! drops when the user signs out, for a copy that was killed. The folders' default names its verb before the one that
//! was there, which Windows takes when the first is gone. It has no entry for Win+E, whose keys it takes itself
//! (`win_e.rs`).

use crate::host::AppHandle;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use crate::said;
use glint_model::english;
use serde::{Deserialize, Serialize};
use std::io;

/// How File Explorer's entries stand, as whether this copy may change them and which are on.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Integration {
    /// Whether this copy can turn them on: the setup program or Scoop installed it, or it is portable.
    pub available: bool,
    /// This copy is the Microsoft Store's, which Windows keeps out of File Explorer's settings.
    pub store: bool,
    /// What is on now.
    pub on: Entries,
}

/// What File Explorer and other programs do with Glint, each on or off.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
#[expect(clippy::struct_excessive_bools, reason = "each is a switch of its own")]
pub struct Entries {
    /// "Open in Glint" is on File Explorer's menu.
    pub menu: bool,
    /// Double-clicking a folder opens it here.
    pub by_default: bool,
    /// Programs that ask Windows to "open" a folder get Glint too. Only with `by_default`.
    pub open: bool,
    /// Pressing Win+E opens Glint instead of File Explorer.
    pub win_e: bool,
}

/// Why File Explorer's entries couldn't be changed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// This copy wasn't installed by the setup program or Scoop, and isn't portable.
    #[error("{}", said(english!("Only a copy installed with the setup program or Scoop can do this."), &[]))]
    NotInstalled,
    /// The path of the running exe couldn't be read.
    #[error("{}", said(english!("Glint can't tell where its program is."), &[]))]
    NoExe,
    /// An entry couldn't be read or changed in the registry, or a portable copy couldn't write down what it is to do.
    #[error(transparent)]
    Registry(#[from] io::Error),
    /// The blocking task panicked or ended without an answer.
    #[error(transparent)]
    Task(#[from] JoinError),
}

/// How File Explorer's entries stand now, after repairing any that point at a missing program.
///
/// # Errors
///
/// When the task that reads the state fails.
pub async fn explorer_integration(app: AppHandle) -> Result<Integration, JoinError> {
    spawn_blocking(move || {
        // As the check at start does (it may still be running): so this tells how things are after it.
        imp::repair(&app);
        imp::status(&app)
    })
    .await
}

/// Has each of them as `on` says. Folders open here by default only with the menu entries on (the default action is the
/// folder's entry), and what programs "open" only when folders do by default.
///
/// # Errors
///
/// [`Error::NotInstalled`] for a copy that isn't installed, [`Error::NoExe`] when the app can't be found, or when a
/// registry entry can't be written.
pub async fn set_explorer_integration(app: AppHandle, on: Entries) -> Result<Integration, Error> {
    spawn_blocking(move || {
        let set = imp::set(&app, on);
        // Also when an entry couldn't be written: Win+E's may have changed before that.
        crate::win_e::follow();
        set?;
        Ok(imp::status(&app))
    })
    .await?
}

/// At start: entries that run an exe that's gone (a copy deleted without its uninstaller, an install that moved) are
/// pointed at this copy if the setup program or Scoop installed it, and removed otherwise. A portable copy leaves them
/// as they are, as the drive with that program may only be unplugged, and adds its own.
pub fn repair(app: &AppHandle) {
    imp::repair(app);
    crate::win_e::follow();
}

/// As the main window of a portable copy quits: what it had from File Explorer goes back. Any other copy keeps it.
pub fn leave() {
    imp::leave();
}

/// The current user's registry and the exe its entries run, for the Run key too (Start with Windows), the Jump
/// List and the tray's File Explorer entries.
pub use imp::{installed_exe, launch_exe};

/// Whether a double-click on a folder opens it in Glint (its entry is the folders' default): then File Explorer's
/// callers reach Glint too, an app's "Show in folder" among them.
#[must_use]
pub fn folders_open_here() -> bool {
    imp::folders_open_here()
}

/// Whether Win+E opens this copy, as its entry in the registry says, or what was turned on for this PC in a portable
/// one. Newer builds of Windows 11 don't read the entry ([`crate::win_e`]).
#[must_use]
pub fn win_e_opens_here() -> bool {
    imp::win_e_opens_here()
}

mod imp {
    use super::{Entries, Error, Integration};
    use crate::host::AppHandle;
    use crate::portable::{self, choices, choose, is_portable};
    use glint_model::paths::into_text;
    use glint_win::registry::{self, Value};
    use std::io;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, PoisonError};

    /// Folders, the empty space in a folder, and drives.
    const PLACES: [&str; 3] = [r"Directory\shell", r"Directory\Background\shell", r"Drive\shell"];
    /// Whose default verb is what a double-click on a file-system folder runs. Only plain folders:
    /// This PC, the Recycle Bin, libraries and other virtual folders are Folder, not Directory.
    const FOLDERS: &str = r"Directory\shell";
    /// The keys above the verbs, children first, removed once nothing is left in them.
    const PARENTS: [&str; 6] = [
        r"Directory\Background\shell",
        r"Directory\Background",
        r"Directory\shell",
        "Directory",
        r"Drive\shell",
        "Drive",
    ];
    /// Kept in the folder verb while folders open here: the default it replaced, to put back.
    const PREVIOUS: &str = "PreviousDefault";
    /// The verb an app names to have a folder shown in a file manager, as Chromium and Electron apps do for their
    /// "Open folder". Windows keeps its own off every menu ([`HIDDEN`]), and so is this one, so taking it while
    /// folders open here changes nothing File Explorer shows.
    const EXPLORE: &str = "explore";
    /// The verb that other programs name to have a folder opened. File Explorer has its own for every kind of folder
    /// (`Folder`), which its menus go on running while this one is off them ([`HIDDEN`]). It is taken only when that was
    /// asked for ([`Entries::open`]). What the app can't open goes round it (`hand_to_explorer`).
    const OPEN: &str = "open";
    /// The value that keeps a verb off the menu: only an app naming the verb runs it.
    const HIDDEN: &str = "ProgrammaticAccessOnly";
    const CLASSES: &str = r"Software\Classes";
    /// Windows 10/11's Win+E launcher CLSID (`OpenNewWindow` shell delegate).
    const WIN_E_CLSID: &str = r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";
    /// Kept under the Win+E command key while it opens here: what it ran before, and its `DelegateExecute` value.
    const PREVIOUS_WIN_E: &str = "PreviousWinECommand";
    const PREVIOUS_WIN_E_DELEGATE: &str = "PreviousWinEDelegate";

    /// The app's verbs: where they go and what they run.
    pub(super) struct Verbs {
        /// Under `HKEY_CURRENT_USER`: Software\Classes, or a scratch key in tests.
        pub classes: String,
        /// The verb's key: the app's name, so a test build's own name keeps its verbs apart.
        pub name: String,
        pub label: String,
        pub exe: PathBuf,
        /// Whether the keys go when the user signs out: a portable copy's.
        pub passing: bool,
    }

    impl Verbs {
        /// A portable copy's own. None for any other.
        fn of_portable() -> Option<Verbs> {
            Some(Verbs {
                classes: CLASSES.into(),
                name: format!("Glint.{}", portable::name()?),
                label: "Open in Glint (portable)".into(),
                exe: std::env::current_exe().ok()?,
                passing: true,
            })
        }

        /// Running the installed exe, or else this one (whose verbs are only ever taken out).
        fn for_app(app: &AppHandle) -> Option<Verbs> {
            Self::named(app.package_info().name)
        }

        /// As [`for_app`](Self::for_app), for the app's `name`.
        fn named(name: String) -> Option<Verbs> {
            let exe = installed_exe().or_else(|| std::env::current_exe().ok())?;
            Some(Verbs {
                classes: CLASSES.into(),
                label: format!("Open in {name}"),
                name,
                exe,
                passing: false,
            })
        }

        fn key(&self, place: &str) -> String {
            format!(r"{}\{place}\{}", self.classes, self.name)
        }

        fn folders(&self) -> String {
            format!(r"{}\{FOLDERS}", self.classes)
        }

        /// %V: the folder, the folder whose empty space was clicked, or the drive.
        fn command(&self) -> String {
            format!(r#""{}" "%V""#, self.exe.display())
        }

        /// Whether folders open with it: a portable copy's verb is the first of all, an installed one's the first after
        /// those of portable copies, which come and go.
        fn is_default(&self) -> bool {
            let (copies, others) = defaults(&self.classes);
            is_first(if self.passing { &copies } else { &others }, &self.name)
        }

        /// (menu, by default)
        pub(super) fn status(&self) -> (bool, bool) {
            let menu = PLACES.iter().any(|place| registry::exists(&self.key(place)));
            (menu, menu && self.is_default())
        }

        /// Whether anything of a portable copy's is there: one that was killed can have left its name in the default.
        fn is_there(&self) -> bool {
            self.status().0 || defaults(&self.classes).0.contains(&self.name)
        }

        /// Writes a string under `key`, which is made if it isn't there.
        ///
        /// # Errors
        ///
        /// When the registry entry can't be written.
        fn write(&self, key: &str, name: &str, text: &str) -> io::Result<()> {
            if self.passing {
                registry::set_passing_string(key, name, text)
            } else {
                registry::set_string(key, name, text)
            }
        }

        /// Turns the folder menu entries and the default action on or off.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be read, written or deleted.
        pub(super) fn set(&self, menu: bool, by_default: bool) -> io::Result<()> {
            if by_default {
                self.add()?;
                self.take_default()?;
            } else {
                self.give_back_default()?;
                if menu {
                    self.add()?;
                } else {
                    self.remove()?;
                }
            }
            // File Explorer finds them without being told, which has it draw the desktop again. A portable copy would
            // do that at every start.
            if self.classes == CLASSES && !self.passing {
                glint_win::shell::associations_changed();
            }
            Ok(())
        }

        /// Adds the menu entries.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be written.
        fn add(&self) -> io::Result<()> {
            for place in PLACES {
                // Where other apps put theirs, which they can't under a key that goes.
                registry::create(&format!(r"{}\{place}", self.classes))?;
                let key = self.key(place);
                // The command first: an entry is never there without it.
                self.write(&format!(r"{key}\command"), "", &self.command())?;
                self.write(&key, "", &self.label)?;
                self.write(&key, "Icon", &format!("{},0", self.exe.display()))?;
            }
            Ok(())
        }

        /// Removes the menu entries.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be deleted.
        fn remove(&self) -> io::Result<()> {
            for place in PLACES {
                registry::delete_tree(&self.key(place))?;
            }
            self.clear_parents()
        }

        /// Makes the folder entry the default, keeping what was the default (if anything) to put back, and takes
        /// "explore" with it. A portable copy's goes before what is there.
        ///
        /// # Errors
        ///
        /// When a registry value can't be read or written.
        fn take_default(&self) -> io::Result<()> {
            if self.is_default() {
                return self.take_verb(EXPLORE);
            }
            let (mut copies, others) = defaults(&self.classes);
            if self.passing {
                copies.retain(|copy| *copy != self.name);
                copies.insert(0, self.name.clone());
                registry::set_string(&self.folders(), "", &[copies, others].concat().join(","))?;
                return self.take_verb(EXPLORE);
            }
            let previous = if copies.is_empty() {
                registry::get(&self.folders(), "")
            } else {
                (!others.is_empty()).then(|| Value::string(&others.join(",")))
            };
            let verb = self.key(FOLDERS);
            match previous {
                Some(previous) => registry::set(&verb, PREVIOUS, &previous)?,
                None => registry::delete_value(&verb, PREVIOUS)?,
            }
            copies.push(self.name.clone());
            registry::set_string(&self.folders(), "", &copies.join(","))?;
            self.take_verb(EXPLORE)
        }

        /// Puts back the default from before, unless something else has changed it since, and gives "explore" and "open"
        /// back. A portable copy's only goes from before what is there.
        ///
        /// # Errors
        ///
        /// When a registry value can't be read, written or deleted.
        fn give_back_default(&self) -> io::Result<()> {
            let (mut copies, others) = defaults(&self.classes);
            let verb = self.key(FOLDERS);
            if self.passing {
                if copies.contains(&self.name) {
                    copies.retain(|copy| *copy != self.name);
                    self.set_default(&[copies, others].concat())?;
                }
            } else if self.is_default() {
                match registry::get(&verb, PREVIOUS) {
                    Some(previous) if copies.is_empty() => registry::set(&self.folders(), "", &previous)?,
                    previous => {
                        let previous = previous.map(|previous| previous.text());
                        copies.extend(previous.filter(|previous| !previous.is_empty()));
                        self.set_default(&copies)?;
                    }
                }
            }
            registry::delete_value(&verb, PREVIOUS)?;
            self.give_back_verb(EXPLORE)?;
            self.give_back_verb(OPEN)
        }

        /// Has the folders' default name `verbs`, or nothing.
        ///
        /// # Errors
        ///
        /// When the registry value can't be written or deleted.
        fn set_default(&self, verbs: &[String]) -> io::Result<()> {
            if verbs.is_empty() {
                registry::delete_value(&self.folders(), "")
            } else {
                registry::set_string(&self.folders(), "", &verbs.join(","))
            }
        }

        /// The key of one of Windows' own verbs for a folder, [`EXPLORE`] or [`OPEN`].
        fn verb_key(&self, verb: &str) -> String {
            format!(r"{}\{verb}", self.folders())
        }

        /// The exe that `verb` runs when it's this app's: another app's isn't Glint's to change or remove.
        fn verb_exe(&self, verb: &str) -> Option<String> {
            self.own_exe(&format!(r"{}\command", self.verb_key(verb)))
        }

        /// Makes `verb` on a folder run this copy, unless another app has taken it. It adds nothing to the folder's menu.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be written.
        fn take_verb(&self, verb: &str) -> io::Result<()> {
            let key = self.verb_key(verb);
            if registry::exists(&key) && self.verb_exe(verb).is_none() {
                return Ok(());
            }
            // The command first: an entry is never there without it.
            self.write(&format!(r"{key}\command"), "", &self.command())?;
            self.write(&key, HIDDEN, "")
        }

        /// Removes `verb` where it runs a Glint, which gives it back to File Explorer.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be deleted.
        fn give_back_verb(&self, verb: &str) -> io::Result<()> {
            if self.verb_exe(verb).is_some() {
                registry::delete_tree(&self.verb_key(verb))?;
            }
            Ok(())
        }

        /// Whether programs that "open" a folder get a Glint.
        pub(super) fn is_open(&self) -> bool {
            self.verb_exe(OPEN).is_some()
        }

        /// Has programs that "open" a folder get this copy, unless another app has taken that, or File Explorer again.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be written or deleted.
        pub(super) fn set_open(&self, on: bool) -> io::Result<()> {
            let was = self.verb_exe(OPEN);
            if on {
                self.take_verb(OPEN)?;
            } else {
                self.give_back_verb(OPEN)?;
                self.clear_parents()?;
            }
            if self.verb_exe(OPEN) != was && self.classes == CLASSES && !self.passing {
                glint_win::shell::associations_changed();
            }
            Ok(())
        }

        /// Removes the keys above the verbs that nothing is left in.
        ///
        /// # Errors
        ///
        /// When one can't be deleted.
        fn clear_parents(&self) -> io::Result<()> {
            for parent in PARENTS {
                registry::delete_if_empty(&format!(r"{}\{parent}", self.classes))?;
            }
            Ok(())
        }

        /// Keeps "explore" and "open" in step with the default. "explore" is taken where folders open here (a copy from
        /// before it was taken has the default without it), and both are given back where they don't (something else
        /// took the default since). Only an installed copy takes it. Whether anything changed.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be written or deleted.
        fn settle(&self, installed: bool) -> io::Result<bool> {
            let has_explore = self.verb_exe(EXPLORE).is_some();
            let (_, by_default) = self.status();
            if by_default && installed && !has_explore {
                self.take_verb(EXPLORE)?;
                return Ok(self.verb_exe(EXPLORE).is_some());
            }
            if !by_default && (has_explore || self.is_open()) {
                self.give_back_verb(EXPLORE)?;
                self.give_back_verb(OPEN)?;
                self.clear_parents()?;
                return Ok(true);
            }
            Ok(false)
        }

        /// The exes the entries run, as their commands name them.
        fn exes(&self) -> Vec<String> {
            PLACES
                .iter()
                .filter_map(|place| exe_of(&format!(r"{}\command", self.key(place))))
                .chain(self.verb_exe(EXPLORE))
                .chain(self.verb_exe(OPEN))
                .chain(self.win_e_exe())
                .collect()
        }

        fn win_e_command_key(&self) -> String {
            format!(r"{}\{WIN_E_CLSID}\shell\opennewwindow\command", self.classes)
        }

        /// The exe Win+E runs when it's this app's: another app's (Files…) isn't Glint's to change or remove.
        fn win_e_exe(&self) -> Option<String> {
            self.own_exe(&self.win_e_command_key())
        }

        /// The exe the command at `key` runs, when it is this app's by its name (so a copy since moved counts
        /// too). Between an installed Glint and a portable one, each has its own.
        fn own_exe(&self, key: &str) -> Option<String> {
            let exe = exe_of(key)?;
            // The command holds this exe as `display` wrote it.
            let name = into_text(self.exe.file_name()?);
            let is_own = if self.passing {
                exe.eq_ignore_ascii_case(&into_text(&self.exe))
            } else {
                let exe = Path::new(&exe);
                exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case(&name)) && !portable::is_copy(exe)
            };
            is_own.then_some(exe)
        }

        pub(super) fn is_win_e(&self) -> bool {
            // The command holds this exe as `display` wrote it.
            self.win_e_exe()
                .is_some_and(|exe| exe.eq_ignore_ascii_case(&into_text(&self.exe)))
        }

        /// Turns the Win+E takeover on or off.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be read, written or deleted.
        pub(super) fn set_win_e(&self, enabled: bool) -> io::Result<()> {
            if enabled {
                self.take_win_e()?;
            } else {
                self.give_back_win_e()?;
            }
            if self.classes == CLASSES {
                glint_win::shell::associations_changed();
            }
            Ok(())
        }

        /// Makes Win+E open Glint, keeping the command and `DelegateExecute` value it replaces.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be read or written.
        fn take_win_e(&self) -> io::Result<()> {
            // Turning it on again, or after a takeover of ours, keeps the first thing replaced: any Glint
            // command is ours, also one a copy that has moved since wrote.
            if self.win_e_exe().is_some() {
                return Ok(());
            }
            let cmd = self.win_e_command_key();
            keep(&cmd, "", PREVIOUS_WIN_E)?;
            keep(&cmd, "DelegateExecute", PREVIOUS_WIN_E_DELEGATE)?;
            registry::set_string(&cmd, "", &format!(r#""{}" "this-pc:""#, self.exe.display()))?;
            registry::set_string(&cmd, "DelegateExecute", "")
        }

        /// Puts back what Win+E ran before, and removes what the takeover left.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be read, written or deleted.
        fn give_back_win_e(&self) -> io::Result<()> {
            // Any Glint copy's, as before: a moved copy's entry is taken out too.
            if self.win_e_exe().is_none() {
                return Ok(());
            }
            let cmd = self.win_e_command_key();
            give_back(&cmd, "", PREVIOUS_WIN_E)?;
            give_back(&cmd, "DelegateExecute", PREVIOUS_WIN_E_DELEGATE)?;
            // Only what the takeover made: another app's entries under the CLSID stay.
            for key in [
                cmd,
                format!(r"{}\{WIN_E_CLSID}\shell\opennewwindow", self.classes),
                format!(r"{}\{WIN_E_CLSID}\shell", self.classes),
                format!(r"{}\{WIN_E_CLSID}", self.classes),
                format!(r"{}\CLSID", self.classes),
            ] {
                registry::delete_if_empty(&key)?;
            }
            Ok(())
        }
    }

    /// Keeps what `name` holds under `key` as `kept`, or notes that it held nothing.
    ///
    /// # Errors
    ///
    /// When the value can't be read, written or deleted.
    fn keep(key: &str, name: &str, kept: &str) -> io::Result<()> {
        match registry::get(key, name) {
            Some(value) => registry::set(key, kept, &value),
            None => registry::delete_value(key, kept),
        }
    }

    /// Puts back what `kept` holds as `name` under `key`, or removes `name` when there was nothing.
    ///
    /// # Errors
    ///
    /// When the value can't be read, written or deleted.
    fn give_back(key: &str, name: &str, kept: &str) -> io::Result<()> {
        match registry::get(key, kept) {
            Some(value) => registry::set(key, name, &value)?,
            None => registry::delete_value(key, name)?,
        }
        registry::delete_value(key, kept)
    }

    /// The exe that the command at `key` runs.
    fn exe_of(key: &str) -> Option<String> {
        let command = registry::get_string(key, "")?;
        Some(command.strip_prefix('"')?.split('"').next()?.to_string())
    }

    /// The verbs that the folders' default names under `classes`, each of which Windows takes when those before it
    /// aren't there: the ones of portable copies, and the others.
    fn defaults(classes: &str) -> (Vec<String>, Vec<String>) {
        let verbs = registry::get_string(&format!(r"{classes}\{FOLDERS}"), "").unwrap_or_default();
        let verbs = verbs.split(',').filter(|verb| !verb.is_empty());
        verbs.map(str::to_owned).partition(|verb| is_a_copys(verb))
    }

    /// Whether `verb` is a portable copy's, by its name ([`Verbs::of_portable`]).
    fn is_a_copys(verb: &str) -> bool {
        verb.starts_with("Glint") && verb.contains(".portable-")
    }

    fn is_first(verbs: &[String], name: &str) -> bool {
        verbs.first().is_some_and(|verb| verb.eq_ignore_ascii_case(name))
    }

    /// Takes out what portable copies left that were killed and haven't run since: their names in the folders' default,
    /// where their entries are gone or run a program that is.
    ///
    /// # Errors
    ///
    /// When a registry entry can't be written or deleted.
    fn clear_gone_copies(classes: &str) -> io::Result<()> {
        for name in defaults(classes).0 {
            let mut copy = Verbs {
                classes: classes.to_owned(),
                name,
                label: String::new(),
                exe: PathBuf::new(),
                passing: true,
            };
            if let Some(exe) = exe_of(&format!(r"{}\command", copy.key(FOLDERS))) {
                copy.exe = exe.into();
                if copy.exe.exists() {
                    continue;
                }
            }
            copy.set(false, false)?;
        }
        Ok(())
    }

    /// The folders' default verb is the app's: its name, as `Verbs::for_app` gives it (`AppHandle::package_info`), or a
    /// portable copy's own.
    pub(super) fn folders_open_here() -> bool {
        if is_portable() {
            return Verbs::of_portable().is_some_and(|verbs| verbs.is_default());
        }
        is_first(&defaults(CLASSES).1, "Glint")
    }

    pub(super) fn win_e_opens_here() -> bool {
        if is_portable() {
            return choices().file_explorer.win_e;
        }
        Verbs::named("Glint".into()).is_some_and(|verbs| verbs.is_win_e())
    }

    pub(super) fn status(app: &AppHandle) -> Integration {
        if is_portable() {
            return Integration {
                available: true,
                store: false,
                on: choices().file_explorer,
            };
        }
        let Some(verbs) = Verbs::for_app(app) else {
            return Integration::default();
        };
        let (menu, by_default) = verbs.status();
        let win_e = verbs.is_win_e();
        let open = by_default && verbs.is_open();
        Integration {
            available: installed_exe().is_some(),
            store: crate::packaged(),
            on: Entries {
                menu,
                by_default,
                open,
                win_e,
            },
        }
    }

    /// Has the menu entries, the default action, the "open" verb and the Win+E takeover as `on` says.
    ///
    /// # Errors
    ///
    /// [`Error::NotInstalled`] for a copy that isn't installed, [`Error::NoExe`] when the app can't be found, or when
    /// a registry entry can't be written.
    pub(super) fn set(app: &AppHandle, on: Entries) -> Result<(), Error> {
        if is_portable() {
            return set_portable(on);
        }
        if installed_exe().is_none() {
            return Err(Error::NotInstalled);
        }
        let verbs = Verbs::for_app(app).ok_or(Error::NoExe)?;
        verbs.set(on.menu, on.by_default)?;
        verbs.set_open(on.open && on.by_default)?;
        Ok(verbs.set_win_e(on.win_e && on.menu)?)
    }

    /// [`set`] for a portable copy, which does it again at each start on this PC.
    ///
    /// # Errors
    ///
    /// [`Error::NoExe`] when the app can't be found, or when what was asked for can't be written down or a registry
    /// entry can't be written.
    fn set_portable(on: Entries) -> Result<(), Error> {
        let before = choices().file_explorer;
        let on = Entries {
            menu: on.menu || on.by_default,
            by_default: on.by_default,
            open: on.open && on.by_default,
            win_e: on.win_e && on.menu,
        };
        choose(|choices| choices.file_explorer = on)?;
        let done = follow_choices();
        if done.is_err() {
            let _ = choose(|choices| choices.file_explorer = before);
        }
        done
    }

    /// Whether this copy is quitting. Its entries aren't added any more then, which a start that was cut short would
    /// do.
    static LEFT: Mutex<bool> = Mutex::new(false);

    /// Adds a portable copy's entries, or takes them out, as was turned on for this PC. A debug build leaves the
    /// registry alone, as at its start.
    ///
    /// # Errors
    ///
    /// [`Error::NoExe`] when the app can't be found, or when a registry entry can't be written.
    fn follow_choices() -> Result<(), Error> {
        let left = LEFT.lock().unwrap_or_else(PoisonError::into_inner);
        if cfg!(debug_assertions) || *left {
            return Ok(());
        }
        let verbs = Verbs::of_portable().ok_or(Error::NoExe)?;
        let on = choices().file_explorer;
        if on.menu || verbs.is_there() {
            verbs.set(on.menu, on.by_default)?;
            verbs.set_open(on.open && on.by_default)?;
        }
        Ok(())
    }

    pub(super) fn leave() {
        let mut left = LEFT.lock().unwrap_or_else(PoisonError::into_inner);
        *left = true;
        if let Some(verbs) = Verbs::of_portable()
            && verbs.is_there()
            && let Err(error) = verbs.set(false, false)
        {
            crate::crash::note(format_args!("File Explorer still has this copy's entries: {error}"));
        }
    }

    pub(super) fn repair(app: &AppHandle) {
        if let Err(error) = clear_gone_copies(CLASSES) {
            crate::crash::note(format_args!(
                "a portable Glint's entries that are left can't be taken out: {error}"
            ));
        }
        if is_portable() {
            if let Err(error) = follow_choices() {
                crate::crash::note(format_args!("File Explorer didn't get this copy's entries: {error}"));
            }
            return;
        }
        let Some(verbs) = Verbs::for_app(app) else { return };
        let installed = installed_exe().is_some();
        if verbs.exes().iter().all(|exe| Path::new(exe).exists()) {
            if verbs.settle(installed).unwrap_or(false) {
                glint_win::shell::associations_changed();
            }
            return;
        }
        let (menu, by_default) = verbs.status();
        // Win+E running a Glint that's gone runs this one, or goes.
        let win_e = verbs.win_e_exe().is_some();
        let open = verbs.is_open();
        let _ = verbs.set(menu && installed, by_default && installed);
        let _ = verbs.set_open(open && by_default && installed);
        if win_e {
            let _ = verbs.set_win_e(installed && menu);
        }
    }

    /// The exe the entries can run for as long as this copy is installed: the one the setup program
    /// installed, or a Scoop copy's through its `current` link. A portable copy, one that was only
    /// unpacked or a dev build has none, as it could be moved or deleted with nothing to take the
    /// entries out. (A portable copy's own entries go by themselves.)
    #[must_use]
    pub fn installed_exe() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        if crate::installed_by_setup() {
            Some(exe)
        } else {
            scoop_current(&exe)
        }
    }

    /// The exe the Jump List starts Glint with: the installed one, or the
    /// Microsoft Store copy's alias, which stays put as updates come (its own exe's folder is named
    /// after its version), or this one.
    pub fn launch_exe() -> Option<PathBuf> {
        installed_exe()
            .or_else(store_alias)
            .or_else(|| std::env::current_exe().ok())
    }

    /// The Microsoft Store copy's `glint.exe` alias (its manifest's windows.appExecutionAlias), in the
    /// package's own folder of aliases, where no other app's can take its name.
    fn store_alias() -> Option<PathBuf> {
        let family = crate::package_family()?;
        let alias = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join(r"Microsoft\WindowsApps")
            .join(family)
            .join("glint.exe");
        // An alias is a link Windows resolves itself, so it's looked at, not through.
        alias.symlink_metadata().is_ok().then_some(alias)
    }

    /// For an exe Scoop installed (`<root>\apps\<app>\<version>\Glint.exe`), the same exe through the
    /// app's `current` link, which `scoop update` points at each new version and which the manifest's
    /// uninstaller takes the entries out for. It's Scoop's when its folder holds Scoop's record of the
    /// install and is the one `current` leads to (not an older version kept until `scoop cleanup`), in
    /// a root that Scoop itself lives in, which is one user's. Apps installed for all users (`--global`)
    /// don't count, as uninstalling them couldn't reach other accounts' entries, and neither do apps
    /// without the link (Scoop's `no_junction` setting).
    fn scoop_current(exe: &Path) -> Option<PathBuf> {
        let name = exe.file_name()?;
        let version = exe.parent()?;
        let app = version.parent()?;
        let apps = app.parent()?;
        let current = app.join("current");
        let scoops = apps.file_name()?.eq_ignore_ascii_case("apps")
            && apps.join(r"scoop\current").is_dir()
            // scoop-install.json since Scoop 0.6, install.json before.
            && ["scoop-install.json", "install.json"].iter().any(|record| version.join(record).is_file())
            && std::fs::canonicalize(&current).ok()? == std::fs::canonicalize(version).ok()?;
        scoops.then(|| current.join(name))
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use glint_model::cut::Cut;
        use windows::Win32::System::Registry::REG_EXPAND_SZ;
        use windows_registry::CURRENT_USER;

        /// Everything under `path` (keys and values, sorted), to compare before and after.
        fn dump(path: &str) -> Vec<String> {
            let mut lines = Vec::new();
            walk(path, path, &mut lines);
            lines.sort();
            lines
        }

        fn walk(root: &str, path: &str, lines: &mut Vec<String>) {
            let Ok(key) = CURRENT_USER.open(path) else { return };
            let relative = path.cut(root.len()..).to_string();
            lines.push(format!("[{relative}]"));
            for name in key.values().into_iter().flatten().map(|(name, _)| name) {
                let value = registry::get(path, &name).unwrap();
                lines.push(format!("[{relative}] {name:?} = {:?} {:?}", value.kind, value.data));
            }
            let children: Vec<String> = key.keys().into_iter().flatten().collect();
            for child in children {
                walk(root, &format!(r"{path}\{child}"), lines);
            }
        }

        /// How many tests hold a `Scratch`: the last one out removes Software\GlintTests, and one that
        /// starts meanwhile waits, so the key isn't deleted under a test making its own (`ERROR_KEY_DELETED`).
        static RUNNING: Mutex<usize> = Mutex::new(0);

        /// A scratch HKCU\Software\GlintTests\… standing in for Software\Classes, removed afterwards.
        struct Scratch(String);

        impl Scratch {
            fn new(test: &str) -> Scratch {
                let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
                let root = format!(r"Software\GlintTests\{}-{test}", std::process::id());
                let _ = registry::delete_tree(&root);
                // Software\Classes is always there.
                registry::create(&format!(r"{root}\Classes")).unwrap();
                *running += 1;
                Scratch(root)
            }

            fn verbs(&self) -> Verbs {
                Verbs {
                    classes: format!(r"{}\Classes", self.0),
                    name: "GlintTest".into(),
                    label: "Open in GlintTest".into(),
                    exe: PathBuf::from(r"C:\Apps\Glint Test\Glint.exe"),
                    passing: false,
                }
            }

            /// A portable copy's, beside those.
            fn portable(&self) -> Verbs {
                Verbs {
                    name: "GlintTest.portable-1".into(),
                    label: "Open in GlintTest (portable)".into(),
                    exe: PathBuf::from(r"D:\Tools\Glint\Glint.exe"),
                    passing: true,
                    ..self.verbs()
                }
            }
        }

        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = registry::delete_tree(&self.0);
                let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
                *running -= 1;
                if *running == 0 {
                    let _ = registry::delete_if_empty(r"Software\GlintTests");
                }
            }
        }

        #[test]
        fn menu_entries_come_and_go_exactly() {
            let scratch = Scratch::new("menu");
            let verbs = verbs_with_neighbours(&scratch);
            let before = dump(&scratch.0);

            verbs.set(true, false).unwrap();
            assert_eq!(verbs.status(), (true, false));
            for place in PLACES {
                let key = verbs.key(place);
                assert_eq!(registry::get_string(&key, "").as_deref(), Some("Open in GlintTest"));
                assert_eq!(
                    registry::get_string(&key, "Icon").as_deref(),
                    Some(r"C:\Apps\Glint Test\Glint.exe,0")
                );
                assert_eq!(
                    registry::get_string(&format!(r"{key}\command"), "").as_deref(),
                    Some(r#""C:\Apps\Glint Test\Glint.exe" "%V""#)
                );
            }
            assert_eq!(verbs.exes(), [r"C:\Apps\Glint Test\Glint.exe"; 3]);
            // On twice changes nothing.
            let on = dump(&scratch.0);
            verbs.set(true, false).unwrap();
            assert_eq!(dump(&scratch.0), on);

            verbs.set(false, false).unwrap();
            assert_eq!(verbs.status(), (false, false));
            assert_eq!(dump(&scratch.0), before);
        }

        /// What Windows and other apps keep there, which must be left alone.
        fn verbs_with_neighbours(scratch: &Scratch) -> Verbs {
            let verbs = scratch.verbs();
            let classes = &verbs.classes;
            registry::set_string(
                &format!(r"{classes}\Directory\background\ShellEx\ContextMenuHandlers\PowerRenameExt"),
                "",
                "{0440049F}",
            )
            .unwrap();
            registry::set_string(
                &format!(r"{classes}\Drive\ShellEx\ContextMenuHandlers\FileLocksmithExt"),
                "",
                "{84D68575}",
            )
            .unwrap();
            registry::set_string(&format!(r"{classes}\Directory"), "AlwaysShowExt", "").unwrap();
            verbs
        }

        #[test]
        fn opening_folders_by_default_puts_back_what_was_there() {
            let scratch = Scratch::new("default");
            let verbs = scratch.verbs();
            let folders = verbs.folders();

            // Nothing there before: nothing there after.
            let before = dump(&scratch.0);
            verbs.set(true, true).unwrap();
            assert_eq!(verbs.status(), (true, true));
            assert_eq!(registry::get_string(&folders, "").as_deref(), Some("GlintTest"));
            verbs.set(true, false).unwrap();
            assert_eq!(verbs.status(), (true, false));
            assert_eq!(registry::get(&folders, ""), None);
            verbs.set(false, false).unwrap();
            assert_eq!(dump(&scratch.0), before);

            // Another default (with another app's verb, and an odd type): back as it was, type and all.
            let other = Value {
                kind: REG_EXPAND_SZ,
                data: "OtherApp\0".encode_utf16().flat_map(u16::to_le_bytes).collect(),
            };
            registry::set(&folders, "", &other).unwrap();
            registry::set_string(&format!(r"{folders}\OtherApp\command"), "", r#""C:\Other.exe" "%1""#).unwrap();
            let before = dump(&scratch.0);
            verbs.set(true, true).unwrap();
            assert_eq!(registry::get_string(&folders, "").as_deref(), Some("GlintTest"));
            // On twice keeps the first default it replaced.
            verbs.set(true, true).unwrap();
            // Turning the menu off turns the default off too.
            verbs.set(false, false).unwrap();
            assert_eq!(registry::get(&folders, ""), Some(other));
            assert_eq!(dump(&scratch.0), before);

            // Something else took the default since: it stays.
            verbs.set(true, true).unwrap();
            registry::set_string(&folders, "", "ThirdApp").unwrap();
            assert_eq!(verbs.status(), (true, false));
            verbs.set(false, false).unwrap();
            assert_eq!(registry::get_string(&folders, "").as_deref(), Some("ThirdApp"));
            assert!(!registry::exists(&verbs.key(FOLDERS)));
        }

        #[test]
        fn explore_goes_with_opening_folders_by_default() {
            let scratch = Scratch::new("explore");
            let verbs = scratch.verbs();
            let command = format!(r"{}\command", verbs.verb_key(EXPLORE));
            let ours = r#""C:\Apps\Glint Test\Glint.exe" "%V""#;
            let before = dump(&scratch.0);

            // The menu alone leaves it File Explorer's.
            verbs.set(true, false).unwrap();
            assert!(!registry::exists(&verbs.verb_key(EXPLORE)));
            // Folders opening here takes it, and "open" stays as it is.
            verbs.set(true, true).unwrap();
            assert_eq!(registry::get_string(&command, "").as_deref(), Some(ours));
            // Off the menu, as Windows' own is.
            assert_eq!(
                registry::get_string(&verbs.verb_key(EXPLORE), HIDDEN).as_deref(),
                Some("")
            );
            assert!(!registry::exists(&format!(r"{}\open", verbs.folders())));
            assert_eq!(verbs.exes(), [r"C:\Apps\Glint Test\Glint.exe"; 4]);
            verbs.set(true, false).unwrap();
            assert!(!registry::exists(&verbs.verb_key(EXPLORE)));
            verbs.set(false, false).unwrap();
            assert_eq!(dump(&scratch.0), before);

            // Another app's stays, on and off.
            let other = r#""C:\Other\Files.exe" "%1""#;
            registry::set_string(&command, "", other).unwrap();
            let before = dump(&scratch.0);
            verbs.set(true, true).unwrap();
            assert_eq!(verbs.status(), (true, true));
            assert_eq!(registry::get_string(&command, "").as_deref(), Some(other));
            verbs.set(false, false).unwrap();
            assert_eq!(dump(&scratch.0), before);
            registry::delete_tree(&verbs.verb_key(EXPLORE)).unwrap();

            // A copy moved since: it runs this one once folders are set to open here again.
            verbs.set(true, true).unwrap();
            registry::set_string(&command, "", r#""D:\Old\Glint.exe" "%V""#).unwrap();
            verbs.set(true, true).unwrap();
            assert_eq!(registry::get_string(&command, "").as_deref(), Some(ours));
            verbs.set(false, false).unwrap();
        }

        /// "open" is taken only when it was asked for, goes back with the default, and stays another app's.
        #[test]
        fn open_is_taken_when_asked_for_and_given_back_with_the_default() {
            let scratch = Scratch::new("open");
            let verbs = scratch.verbs();
            let command = format!(r"{}\command", verbs.verb_key(OPEN));
            let ours = r#""C:\Apps\Glint Test\Glint.exe" "%V""#;
            let before = dump(&scratch.0);
            verbs.set(true, true).unwrap();
            assert!(!verbs.is_open());
            let without = dump(&scratch.0);
            verbs.set_open(true).unwrap();
            assert!(verbs.is_open());
            assert_eq!(registry::get_string(&command, "").as_deref(), Some(ours));
            assert_eq!(registry::get_string(&verbs.verb_key(OPEN), HIDDEN).as_deref(), Some(""));
            assert_eq!(verbs.exes(), [r"C:\Apps\Glint Test\Glint.exe"; 5]);
            // Turning the default on again leaves it.
            verbs.set(true, true).unwrap();
            assert!(verbs.is_open());
            verbs.set_open(false).unwrap();
            assert_eq!(dump(&scratch.0), without);
            verbs.set_open(true).unwrap();
            verbs.set(true, false).unwrap();
            assert!(!verbs.is_open());
            verbs.set(false, false).unwrap();
            verbs.set_open(false).unwrap();
            assert_eq!(dump(&scratch.0), before);

            // Something else took the default since: File Explorer has it back at the next start.
            verbs.set(true, true).unwrap();
            verbs.set_open(true).unwrap();
            registry::set_string(&verbs.folders(), "", "ThirdApp").unwrap();
            assert!(verbs.settle(true).unwrap());
            assert!(!verbs.is_open());
            registry::delete_value(&verbs.folders(), "").unwrap();
            verbs.set(false, false).unwrap();

            // Another app's stays, on and off.
            let other = r#""C:\Other\Files.exe" "%1""#;
            registry::set_string(&command, "", other).unwrap();
            let before = dump(&scratch.0);
            verbs.set(true, true).unwrap();
            verbs.set_open(true).unwrap();
            assert!(!verbs.is_open());
            verbs.set_open(false).unwrap();
            verbs.set(false, false).unwrap();
            assert_eq!(dump(&scratch.0), before);
        }

        #[test]
        fn explore_is_kept_in_step_with_the_default() {
            let scratch = Scratch::new("explore_settle");
            let verbs = scratch.verbs();
            let before = dump(&scratch.0);
            // Nothing on: nothing to do.
            assert!(!verbs.settle(true).unwrap());
            assert_eq!(dump(&scratch.0), before);

            // A copy from before "explore" was taken: the default without it.
            verbs.set(true, true).unwrap();
            let on = dump(&scratch.0);
            registry::delete_tree(&verbs.verb_key(EXPLORE)).unwrap();
            // A copy that isn't installed adds nothing.
            assert!(!verbs.settle(false).unwrap());
            assert!(!registry::exists(&verbs.verb_key(EXPLORE)));
            assert!(verbs.settle(true).unwrap());
            assert_eq!(dump(&scratch.0), on);
            assert!(!verbs.settle(true).unwrap(), "in step already");

            // Something else took the default since: "explore" goes back to File Explorer.
            registry::set_string(&verbs.folders(), "", "ThirdApp").unwrap();
            assert!(verbs.settle(false).unwrap());
            assert!(!registry::exists(&verbs.verb_key(EXPLORE)));
            assert!(registry::exists(&verbs.key(FOLDERS)), "the menu entry stays");
            verbs.set(false, false).unwrap();
            registry::delete_value(&verbs.folders(), "").unwrap();
            registry::delete_if_empty(&verbs.folders()).unwrap();
            registry::delete_if_empty(&format!(r"{}\Directory", verbs.classes)).unwrap();
            assert_eq!(dump(&scratch.0), before);
        }

        /// Drops a portable copy's keys as Windows does when the user signs out, and checks that it does.
        fn sign_out(verbs: &Verbs) {
            for key in PLACES
                .map(|place| verbs.key(place))
                .into_iter()
                .chain([verbs.verb_key(EXPLORE)])
            {
                let lasting = registry::create(&format!(r"{key}\lasting"));
                assert!(lasting.is_err(), "{key} goes when the user signs out");
                registry::delete_tree(&key).unwrap();
            }
        }

        #[test]
        fn a_portable_copys_entries_stand_before_those_of_an_installed_one() {
            let scratch = Scratch::new("portable");
            let (installed, portable) = (scratch.verbs(), scratch.portable());
            let default = || registry::get_string(&installed.folders(), "").unwrap_or_default();
            registry::set_string(&installed.folders(), "", "OtherApp").unwrap();
            let before = dump(&scratch.0);
            installed.set(true, true).unwrap();
            let with_installed = dump(&scratch.0);

            portable.set(true, false).unwrap();
            assert_eq!(portable.status(), (true, false));
            portable.set(true, true).unwrap();
            assert_eq!(default(), "GlintTest.portable-1,GlintTest");
            assert_eq!((portable.status(), installed.status()), ((true, true), (true, true)));
            // On twice changes nothing, and "explore" stays the installed one's.
            portable.set(true, true).unwrap();
            assert_eq!(
                installed.verb_exe(EXPLORE).as_deref(),
                Some(r"C:\Apps\Glint Test\Glint.exe")
            );
            assert_eq!(portable.verb_exe(EXPLORE), None);
            portable.set(false, false).unwrap();
            assert!(!portable.is_there());
            assert_eq!(dump(&scratch.0), with_installed);

            // The installed one is turned off and on while the other runs, which stays before it.
            portable.set(true, true).unwrap();
            installed.set(false, false).unwrap();
            assert_eq!(default(), "GlintTest.portable-1,OtherApp");
            installed.set(true, true).unwrap();
            assert_eq!(default(), "GlintTest.portable-1,GlintTest");
            installed.set(false, false).unwrap();
            portable.set(false, false).unwrap();
            assert_eq!(dump(&scratch.0), before);
        }

        #[test]
        fn a_portable_copy_that_was_killed_leaves_folders_to_what_had_them() {
            let scratch = Scratch::new("portable-killed");
            let portable = scratch.portable();
            let default = || registry::get_string(&portable.folders(), "");
            for had in [None, Some("OtherApp")] {
                if let Some(had) = had {
                    registry::set_string(&portable.folders(), "", had).unwrap();
                }
                let before = dump(&scratch.0);
                portable.set(true, true).unwrap();
                assert!(portable.verb_exe(EXPLORE).is_some());
                sign_out(&portable);
                assert!(portable.is_there(), "its name is still in the default");
                // It runs again.
                portable.set(true, true).unwrap();
                portable.set(false, false).unwrap();
                assert_eq!(default().as_deref(), had);
                assert_eq!(dump(&scratch.0), before);

                // It never does: the next Glint takes the name out, and one that still runs keeps its own.
                portable.set(true, true).unwrap();
                sign_out(&portable);
                let running = Verbs {
                    name: "GlintTest.portable-2".into(),
                    exe: std::env::current_exe().unwrap(),
                    ..scratch.portable()
                };
                running.set(true, true).unwrap();
                clear_gone_copies(&portable.classes).unwrap();
                let rest = had.map_or_else(String::new, |had| format!(",{had}"));
                assert_eq!(default(), Some(format!("GlintTest.portable-2{rest}")));
                running.set(false, false).unwrap();
                assert_eq!(dump(&scratch.0), before);
            }
            // Its program is gone, and its entries aren't yet.
            portable.set(true, true).unwrap();
            clear_gone_copies(&portable.classes).unwrap();
            assert!(!portable.is_there() && portable.verb_exe(EXPLORE).is_none());
        }

        #[test]
        fn a_portable_copy_does_on_a_pc_what_was_turned_on_there() {
            let folder = std::env::temp_dir().join(format!("glint-verbs-portable-{}", std::process::id()));
            let _pretended = portable::testing::as_portable(&folder);
            let on = || choices().file_explorer;
            assert_eq!(on(), Entries::default());
            assert!(!win_e_opens_here());
            // The two below the menu's need it.
            let folders = Entries {
                menu: true,
                by_default: true,
                ..Entries::default()
            };
            set_portable(Entries { menu: false, ..folders }).unwrap();
            assert_eq!(on(), folders);
            let all = Entries {
                open: true,
                win_e: true,
                ..folders
            };
            set_portable(all).unwrap();
            assert!(win_e_opens_here());
            assert_eq!(on(), all);
            // What programs "open" goes with the default, and all of it with the menu.
            set_portable(Entries {
                by_default: false,
                ..all
            })
            .unwrap();
            assert!(on().win_e && !on().open);
            set_portable(Entries {
                by_default: false,
                menu: false,
                ..all
            })
            .unwrap();
            assert_eq!(on(), Entries::default());
            std::fs::remove_dir_all(&folder).unwrap();
        }

        #[test]
        fn status_reads_any_entry() {
            let scratch = Scratch::new("status");
            let verbs = scratch.verbs();
            assert_eq!(verbs.status(), (false, false));
            registry::set_string(
                &format!(r"{}\command", verbs.key(r"Drive\shell")),
                "",
                r#""C:\Gone\Glint.exe" "%V""#,
            )
            .unwrap();
            assert_eq!(verbs.status(), (true, false));
            assert_eq!(verbs.exes(), [r"C:\Gone\Glint.exe"]);
            verbs.set(false, false).unwrap();
            assert_eq!(verbs.status(), (false, false));
            assert_eq!(dump(&scratch.0), [r"[\Classes]", "[]"]);
        }

        #[test]
        fn win_e_override_comes_and_goes_cleanly() {
            let scratch = Scratch::new("win_e");
            let verbs = scratch.verbs();
            let before = dump(&scratch.0);
            assert!(!verbs.is_win_e());
            verbs.set_win_e(true).unwrap();
            assert!(verbs.is_win_e());
            assert_eq!(
                registry::get_string(&verbs.win_e_command_key(), "").as_deref(),
                Some(r#""C:\Apps\Glint Test\Glint.exe" "this-pc:""#)
            );
            assert_eq!(
                registry::get_string(&verbs.win_e_command_key(), "DelegateExecute").as_deref(),
                Some("")
            );
            verbs.set_win_e(false).unwrap();
            assert!(!verbs.is_win_e());
            assert_eq!(dump(&scratch.0), before);
        }

        #[test]
        fn another_apps_win_e_stays() {
            let scratch = Scratch::new("win_e_other");
            let verbs = scratch.verbs();
            let files = r#""C:\Program Files\Files\Files.exe" "%1""#;
            registry::set_string(&verbs.win_e_command_key(), "", files).unwrap();
            assert!(!verbs.is_win_e());
            assert_eq!(verbs.exes(), Vec::<String>::new());
            verbs.set_win_e(false).unwrap();
            assert_eq!(
                registry::get_string(&verbs.win_e_command_key(), "").as_deref(),
                Some(files)
            );
            // A moved copy's is Glint's own: turning it off removes it.
            registry::set_string(&verbs.win_e_command_key(), "", r#""D:\Old\Glint.exe" "this-pc:""#).unwrap();
            assert_eq!(verbs.exes(), [r"D:\Old\Glint.exe"]);
            verbs.set_win_e(false).unwrap();
            assert_eq!(registry::get_string(&verbs.win_e_command_key(), ""), None);
        }

        /// A second takeover by a copy whose exe has moved since the first must not save Glint's own command as
        /// the thing to give back.
        #[test]
        fn a_moved_copys_second_takeover_keeps_the_first_saved_command() {
            let scratch = Scratch::new("win_e_twice");
            let verbs = scratch.verbs();
            let files = r#""C:\Program Files\Files\Files.exe" "%1""#;
            registry::set_string(&verbs.win_e_command_key(), "", files).unwrap();
            verbs.set_win_e(true).unwrap();
            // The exe moved: the command names Glint, at a path it isn't at any more.
            registry::set_string(&verbs.win_e_command_key(), "", r#""D:\Old\Glint.exe" "this-pc:""#).unwrap();
            verbs.set_win_e(true).unwrap();
            verbs.set_win_e(false).unwrap();
            assert_eq!(
                registry::get_string(&verbs.win_e_command_key(), "").as_deref(),
                Some(files),
                "the first command taken over comes back"
            );
        }

        #[test]
        fn another_apps_win_e_command_is_given_back() {
            let scratch = Scratch::new("win_e_give_back");
            let verbs = scratch.verbs();
            let files = r#""C:\Program Files\Files\Files.exe" "%1""#;
            registry::set_string(&verbs.win_e_command_key(), "", files).unwrap();
            registry::set_string(&verbs.win_e_command_key(), "DelegateExecute", "{some-guid}").unwrap();
            let before = dump(&scratch.0);
            verbs.set_win_e(true).unwrap();
            assert!(verbs.is_win_e());
            verbs.set_win_e(false).unwrap();
            assert_eq!(dump(&scratch.0), before, "what was there comes back exactly");
        }

        /// A folder in %TEMP%, removed afterwards (the links in it, not what they lead to).
        struct TempDir(PathBuf);

        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        #[test]
        fn scoop_copies_run_through_current() {
            // A Scoop root: Scoop itself, and an app with two versions, `current` leading to the newer.
            let root = TempDir(std::env::temp_dir().join(format!("GlintTests-{}-scoop", std::process::id())));
            let apps = root.0.join("apps");
            let app = apps.join("glint");
            std::fs::create_dir_all(apps.join(r"scoop\current")).unwrap();
            for version in ["1.0.0", "1.1.0"] {
                std::fs::create_dir_all(app.join(version)).unwrap();
                std::fs::write(app.join(version).join("Glint.exe"), "").unwrap();
                std::fs::write(app.join(version).join("scoop-install.json"), "{}").unwrap();
            }
            let link = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(app.join("current"))
                .arg(app.join("1.1.0"))
                .output()
                .unwrap();
            assert!(link.status.success(), "{link:?}");
            let current = app.join(r"current\Glint.exe");

            // Started from Scoop's shortcut or from the version's folder: through `current` either way.
            assert_eq!(scoop_current(&current), Some(current.clone()));
            assert_eq!(scoop_current(&app.join(r"1.1.0\Glint.exe")), Some(current.clone()));
            // A version that an update left until `scoop cleanup`.
            assert_eq!(scoop_current(&app.join(r"1.0.0\Glint.exe")), None);
            // Scoop's record of the install, as Scoop before 0.6 named it, and none at all.
            std::fs::rename(app.join(r"1.1.0\scoop-install.json"), app.join(r"1.1.0\install.json")).unwrap();
            assert_eq!(scoop_current(&current), Some(current.clone()));
            std::fs::remove_file(app.join(r"1.1.0\install.json")).unwrap();
            assert_eq!(scoop_current(&current), None);
            std::fs::write(app.join(r"1.1.0\scoop-install.json"), "{}").unwrap();
            // Apps installed for all users: Scoop itself isn't in their root.
            std::fs::remove_dir_all(apps.join("scoop")).unwrap();
            assert_eq!(scoop_current(&current), None);
            // A portable copy.
            assert_eq!(scoop_current(Path::new(r"C:\Tools\Glint\Glint.exe")), None);
        }

        /// The Scoop manifest's uninstaller (scripts/package-manifests.mjs), run as Scoop runs it.
        #[test]
        fn scoop_uninstall_takes_out_what_turning_them_on_added() {
            let manifests = std::fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                r"\..\..\scripts\package-manifests.mjs"
            ))
            .unwrap();
            let block = manifests
                .split("const removeExplorerVerbs = String.raw`")
                .nth(1)
                .unwrap()
                .split('`')
                .next()
                .unwrap();
            let scratch = Scratch::new("scoop");
            let verbs = Verbs {
                exe: PathBuf::from(r"C:\Users\Someone\scoop\apps\glint\current\Glint.exe"),
                ..verbs_with_neighbours(&scratch)
            };
            let block = block
                .replace(r"'Software\Classes'", &format!("'{}'", verbs.classes))
                .replace("$verb = 'Glint'", "$verb = 'GlintTest'");
            let scoop = |cmd: &str| {
                // Progress (loading modules) would go to stderr.
                let script = format!(
                    r"$ProgressPreference = 'SilentlyContinue'; $cmd = '{cmd}'; $dir = 'C:\Users\Someone\scoop\apps\glint\1.2.3'; Invoke-Command ([scriptblock]::Create($env:GLINT_UNINSTALLER))"
                );
                let run = std::process::Command::new("powershell")
                    .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                    .env("GLINT_UNINSTALLER", &block)
                    .output()
                    .unwrap();
                assert!(run.status.success() && run.stderr.is_empty(), "{run:?}");
            };

            // With another default, which goes back as it was.
            let folders = verbs.folders();
            registry::set(
                &folders,
                "",
                &Value {
                    kind: REG_EXPAND_SZ,
                    data: "OtherApp\0".encode_utf16().flat_map(u16::to_le_bytes).collect(),
                },
            )
            .unwrap();
            registry::set_string(&format!(r"{folders}\OtherApp\command"), "", r#""C:\Other.exe" "%1""#).unwrap();
            let before = dump(&scratch.0);
            verbs.set(true, true).unwrap();
            verbs.set_open(true).unwrap();
            // The handler of glint:// links that a Scoop copy of 0.15 to 0.18 registered.
            crate::retired::register_link_handler(&verbs.classes, &verbs.exe).unwrap();
            let on = dump(&scratch.0);
            scoop("update");
            assert_eq!(dump(&scratch.0), on);
            scoop("uninstall");
            assert_eq!(dump(&scratch.0), before);

            // Entries that run another copy stay.
            let setup = Verbs {
                exe: PathBuf::from(r"C:\Users\Someone\AppData\Local\Glint\Glint.exe"),
                ..scratch.verbs()
            };
            setup.set(true, true).unwrap();
            crate::retired::register_link_handler(&setup.classes, &setup.exe).unwrap();
            let on = dump(&scratch.0);
            scoop("uninstall");
            assert_eq!(dump(&scratch.0), on);
            setup.set(false, false).unwrap();
            registry::delete_tree(&format!(r"{}\glint", setup.classes)).unwrap();

            // Something else took the default since: it stays.
            verbs.set(true, true).unwrap();
            registry::set_string(&folders, "", "ThirdApp").unwrap();
            scoop("uninstall");
            assert_eq!(verbs.status(), (false, false));
            assert_eq!(registry::get_string(&folders, "").as_deref(), Some("ThirdApp"));
            assert!(!registry::exists(&verbs.key(FOLDERS)));
        }

        /// makensis, where scripts/gpui-installer.mjs looks for it.
        fn makensis() -> Option<PathBuf> {
            let under = |var: &str, rest: &str| std::env::var_os(var).map(|dir| PathBuf::from(dir).join(rest));
            let path = std::env::var_os("PATH").unwrap_or_default();
            std::env::var_os("MAKENSIS")
                .map(PathBuf::from)
                .into_iter()
                .chain(std::env::split_paths(&path).map(|dir| dir.join("makensis.exe")))
                .chain(under("LOCALAPPDATA", r"tauri\NSIS\makensis.exe"))
                .chain(under("ProgramFiles(x86)", r"NSIS\makensis.exe"))
                .chain(under("ProgramFiles", r"NSIS\makensis.exe"))
                .find(|path| path.is_file())
        }

        /// A program in `dir` that does nothing but what `script` says, built by `makensis`.
        fn built(makensis: &Path, dir: &Path, script: &str) -> PathBuf {
            let (source, program) = (dir.join("uninstall.nsi"), dir.join("uninstall.exe"));
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(
                &source,
                format!(
                    "Unicode true\n!include LogicLib.nsh\n!include FileFunc.nsh\nName \"Test\"\nOutFile \"{}\"\n\
                     RequestExecutionLevel user\nSilentInstall silent\n{script}",
                    program.display()
                ),
            )
            .unwrap();
            let built = std::process::Command::new(makensis)
                .arg("/V2")
                .arg(&source)
                .output()
                .unwrap();
            assert!(built.status.success(), "{built:?}");
            program
        }

        /// The setup's uninstaller (installer/installer.nsi) deletes Glint's data by a function of its own, as
        /// `RmDir /r` of NSIS empties what a link leads to. Where makensis isn't installed, this tests nothing.
        #[test]
        fn setup_uninstall_deletes_the_links_in_the_data_and_not_what_they_lead_to() {
            let Some(makensis) = makensis() else {
                eprintln!("makensis wasn't found: the setup's uninstaller isn't tested");
                return;
            };
            let setup = std::fs::read_to_string(concat!(
                env!("CARGO_MANIFEST_DIR"),
                r"\..\glint\installer\installer.nsi"
            ))
            .unwrap();
            assert!(
                !setup.to_lowercase().contains("rmdir /r \""),
                "nothing is deleted the other way"
            );
            let head = "Function un.GlintDeleteFolder";
            let (_, rest) = setup.split_once(head).unwrap();
            let (body, _) = rest.split_once("FunctionEnd").unwrap();
            // Only an uninstaller can call what is named "un.".
            let function = format!("{head}{body}FunctionEnd").replace("un.GlintDeleteFolder", "GlintDeleteFolder");

            let dir = TempDir(std::env::temp_dir().join(format!("GlintTests-{}-setup-data", std::process::id())));
            let (data, mine) = (dir.0.join("data"), dir.0.join("mine"));
            for folder in [
                data.join(r"plugins\copied\node_modules"),
                data.join(r"cache\thumbs"),
                // To NSIS, as to Windows' own comparison, this name is the same as none.
                data.join("plugins\\₿"),
                data.join("plugins\\中文"),
                mine.join("src"),
            ] {
                std::fs::create_dir_all(folder).unwrap();
            }
            let (own, others) = (
                [
                    data.join("state.json"),
                    data.join(r"cache\thumbs\1.png"),
                    data.join("plugins\\₿\\plugin.json"),
                    data.join("plugins\\中文\\plugin.json"),
                ],
                [mine.join("plugin.json"), mine.join(r"src\main.ts")],
            );
            for file in own.iter().chain(&others) {
                std::fs::write(file, "text").unwrap();
            }
            for link in [r"plugins\mine", r"plugins\copied\node_modules\mine"] {
                glint_win::files::make_junction(&data.join(link), &mine).unwrap();
            }
            let script = format!(
                "{function}\nSection\n  Push \"{}\"\n  Call GlintDeleteFolder\nSectionEnd\n",
                data.display()
            );
            let run = std::process::Command::new(built(&makensis, &dir.0, &script))
                .status()
                .unwrap();
            assert!(run.success(), "{run:?}");
            assert!(!data.exists());
            assert!(others.iter().all(|file| file.is_file()));
        }

        /// The setup's uninstaller (installer/hooks.nsh): its macro for these keys, built by makensis into a program
        /// that runs nothing else. Where makensis isn't installed, this tests nothing.
        #[test]
        fn setup_uninstall_takes_out_what_turning_them_on_added() {
            use std::os::windows::process::CommandExt;

            let Some(makensis) = makensis() else {
                eprintln!("makensis wasn't found: the setup's uninstaller isn't tested");
                return;
            };
            let hooks =
                std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), r"\..\glint\installer\hooks.nsh")).unwrap();
            // The two macros, one after the other in the file: from the first one's head to the second one's end.
            let (first, second) = ("!macro GLINT_REMOVE_VERB PLACE", "!macro GLINT_REMOVE_EXPLORER_VERBS");
            let (_, rest) = hooks.split_once(first).unwrap();
            let (first_body, rest) = rest.split_once(second).unwrap();
            let (second_body, _) = rest.split_once("!macroend").unwrap();
            let scratch = Scratch::new("setup");
            let verbs = Verbs {
                exe: PathBuf::from(r"C:\Users\Someone\AppData\Local\Glint Test\Glint.exe"),
                ..verbs_with_neighbours(&scratch)
            };
            let macros = format!("{first}{first_body}{second}{second_body}!macroend")
                .replace(r#""Software\Classes\"#, &format!(r#""{}\"#, verbs.classes));
            let dir = TempDir(std::env::temp_dir().join(format!("GlintTests-{}-setup", std::process::id())));
            let script = format!(
                "!define PRODUCTNAME \"{}\"\n!define MAINBINARYNAME \"Glint\"\n{macros}\n\
                 Section\n  !insertmacro GLINT_REMOVE_EXPLORER_VERBS\nSectionEnd\n",
                verbs.name
            );
            let program = built(&makensis, &dir.0, &script);
            // /D= takes the rest of the command line as it is, so the folder isn't quoted.
            let uninstall = || {
                let run = std::process::Command::new(&program)
                    .raw_arg(r"/S /D=C:\Users\Someone\AppData\Local\Glint Test")
                    .status()
                    .unwrap();
                assert!(run.success(), "{run:?}");
            };

            // With another default, which goes back as it was. (Software\Classes\CLSID is Windows' own.)
            let folders = verbs.folders();
            registry::set_string(&folders, "", "OtherApp").unwrap();
            registry::set_string(&format!(r"{folders}\OtherApp\command"), "", r#""C:\Other.exe" "%1""#).unwrap();
            registry::create(&format!(r"{}\CLSID", verbs.classes)).unwrap();
            let before = dump(&scratch.0);
            verbs.set(true, true).unwrap();
            verbs.set_open(true).unwrap();
            verbs.set_win_e(true).unwrap();
            assert_ne!(dump(&scratch.0), before);
            uninstall();
            assert_eq!(dump(&scratch.0), before);

            // Entries that run another copy stay.
            let scoop = Verbs {
                exe: PathBuf::from(r"C:\Users\Someone\scoop\apps\glint\current\Glint.exe"),
                ..scratch.verbs()
            };
            scoop.set(true, true).unwrap();
            scoop.set_win_e(true).unwrap();
            let on = dump(&scratch.0);
            uninstall();
            assert_eq!(dump(&scratch.0), on);
            scoop.set_win_e(false).unwrap();
            scoop.set(false, false).unwrap();

            // Something else took the default since: it stays.
            verbs.set(true, true).unwrap();
            registry::set_string(&folders, "", "ThirdApp").unwrap();
            uninstall();
            assert_eq!(verbs.status(), (false, false));
            assert_eq!(registry::get_string(&folders, "").as_deref(), Some("ThirdApp"));
            assert!(!registry::exists(&verbs.key(FOLDERS)));
            assert!(!registry::exists(&verbs.verb_key(EXPLORE)));
        }

        /// Why the folder and Explore verbs couldn't be set is said in the interface's language.
        #[test]
        fn why_the_verbs_were_not_set_is_said_in_the_interfaces_language() {
            use glint_model::i18n::{Language, speaking};
            let said = speaking(Language::Pseudo, || {
                [Error::NotInstalled, Error::NoExe].map(|error| error.to_string())
            });
            for text in &said {
                assert!(text.starts_with('[') && text.ends_with(']'), "{text}");
            }
        }
    }
}
