//! File Explorer's "Open in Glint" (on the right-click menu of folders, of the empty space in a
//! folder, and of drives) and, when asked, the app as what a double-click opens folders with:
//! per-user shell verbs under HKCU\Software\Classes, so no administrator rights. They run this
//! copy's exe, so only an installed copy adds them: one the setup program installed (its uninstaller
//! takes them out again: installer/hooks.nsh), or one Scoop installed, run through the app's
//! `current` link (`scoop uninstall` takes them out: the manifest from scripts/package-manifests.mjs).
//! Any copy that starts and finds them running an exe that's gone points them at itself or removes
//! them. File Explorer is never left running a missing program. Turning an option off removes
//! exactly what turning it on added, and puts back what folders opened with before.

use crate::host::AppHandle;
use crate::host::async_runtime::{JoinError, spawn_blocking};
use std::io;

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Integration {
    /// Whether this copy can turn them on: the setup program or Scoop installed it.
    pub available: bool,
    /// This copy is the Microsoft Store's, which Windows keeps out of File Explorer's settings.
    pub store: bool,
    /// What is on now.
    pub on: Entries,
}

/// The three things File Explorer can do with Glint, each on or off.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Entries {
    /// "Open in Glint" is on File Explorer's menu.
    pub menu: bool,
    /// Double-clicking a folder opens it here.
    pub by_default: bool,
    /// Pressing Win+E opens Glint instead of File Explorer.
    pub win_e: bool,
}

/// Why File Explorer's entries couldn't be changed.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Only a copy installed with the setup program or Scoop can do this.")]
    NotInstalled,
    #[error("Can't tell where the app is")]
    NoExe,
    /// An entry couldn't be read or changed in the registry.
    #[error(transparent)]
    Registry(#[from] io::Error),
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

/// Turns the menu entries, opening folders by default, and Win+E takeover on or off; folders open
/// here by default only with the menu entries on (the default action is the folder's entry).
///
/// # Errors
///
/// [`Error::NotInstalled`] for a copy that isn't installed, [`Error::NoExe`] when the app can't be found, or when a
/// registry entry can't be written.
pub async fn set_explorer_integration(
    app: AppHandle,
    menu: bool,
    by_default: bool,
    win_e: Option<bool>,
) -> Result<Integration, Error> {
    spawn_blocking(move || {
        imp::set(&app, menu, by_default, win_e)?;
        Ok(imp::status(&app))
    })
    .await?
}

/// At start: entries that run an exe that's gone (a copy deleted without its uninstaller, an install
/// that moved) are pointed at this copy if the setup program or Scoop installed it, and removed
/// otherwise.
pub fn repair(app: &AppHandle) {
    imp::repair(app);
}

pub(crate) use imp::reg;
/// The current user's registry and the exe its entries run, for the Run key too (Start with Windows), the Jump
/// List and the tray's File Explorer entries.
pub use imp::{installed_exe, launch_exe};

/// Whether a double-click on a folder opens it in Glint (its entry is the folders' default): then File Explorer's
/// callers reach Glint too, an app's "Show in folder" among them.
#[must_use]
pub fn folders_open_here() -> bool {
    imp::folders_open_here()
}

mod imp {
    use super::{Entries, Error, Integration};
    use crate::host::AppHandle;
    use std::io;
    use std::path::{Path, PathBuf};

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
    /// folders open here changes nothing File Explorer shows. "open" is never taken: it stays File Explorer's
    /// own, on every folder's menu, and is where the app hands what it can't open (`hand_to_explorer`).
    const EXPLORE: &str = "explore";
    /// The value that keeps a verb off the menu: only an app naming the verb runs it.
    const HIDDEN: &str = "ProgrammaticAccessOnly";
    const CLASSES: &str = r"Software\Classes";
    /// Windows 10/11's Win+E launcher CLSID (`OpenNewWindow` shell delegate).
    const WIN_E_CLSID: &str = r"CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}";

    /// The app's verbs: where they go and what they run.
    pub(super) struct Verbs {
        /// Under `HKEY_CURRENT_USER`: Software\Classes, or a scratch key in tests.
        pub classes: String,
        /// The verb's key: the app's name, so a test build's own name keeps its verbs apart.
        pub name: String,
        pub label: String,
        pub exe: PathBuf,
    }

    impl Verbs {
        /// Running the installed exe, or else this one (whose verbs are only ever taken out).
        fn for_app(app: &AppHandle) -> Option<Verbs> {
            let name = app.package_info().name.clone();
            let exe = installed_exe().or_else(|| std::env::current_exe().ok())?;
            Some(Verbs {
                classes: CLASSES.into(),
                label: format!("Open in {name}"),
                name,
                exe,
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

        fn is_default(&self) -> bool {
            opens_folders(&self.classes, &self.name)
        }

        /// (menu, by default)
        pub fn status(&self) -> (bool, bool) {
            let menu = PLACES.iter().any(|place| reg::exists(&self.key(place)));
            (menu, menu && self.is_default())
        }

        /// Turns the folder menu entries and the default action on or off.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be read, written or deleted.
        pub fn set(&self, menu: bool, by_default: bool) -> io::Result<()> {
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
            if self.classes == CLASSES {
                notify();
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
                let key = self.key(place);
                // The command first: an entry is never there without it.
                reg::set_string(&format!(r"{key}\command"), "", &self.command())?;
                reg::set_string(&key, "", &self.label)?;
                reg::set_string(&key, "Icon", &format!("{},0", self.exe.display()))?;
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
                reg::delete_tree(&self.key(place))?;
            }
            for parent in PARENTS {
                reg::delete_if_empty(&format!(r"{}\{parent}", self.classes))?;
            }
            Ok(())
        }

        /// Makes the folder entry the default, keeping what was the default (if anything) to put back, and takes
        /// "explore" with it.
        ///
        /// # Errors
        ///
        /// When a registry value can't be read or written.
        fn take_default(&self) -> io::Result<()> {
            if !self.is_default() {
                let verb = self.key(FOLDERS);
                match reg::get(&self.folders(), "") {
                    Some(previous) => reg::set(&verb, PREVIOUS, &previous)?,
                    None => reg::delete_value(&verb, PREVIOUS)?,
                }
                reg::set_string(&self.folders(), "", &self.name)?;
            }
            self.take_explore()
        }

        /// Puts back the default from before, unless something else has changed it since, and gives "explore"
        /// back.
        ///
        /// # Errors
        ///
        /// When a registry value can't be read, written or deleted.
        fn give_back_default(&self) -> io::Result<()> {
            let verb = self.key(FOLDERS);
            if self.is_default() {
                match reg::get(&verb, PREVIOUS) {
                    Some(previous) => reg::set(&self.folders(), "", &previous)?,
                    None => reg::delete_value(&self.folders(), "")?,
                }
            }
            reg::delete_value(&verb, PREVIOUS)?;
            self.give_back_explore()
        }

        fn explore_key(&self) -> String {
            format!(r"{}\{EXPLORE}", self.folders())
        }

        /// The exe "explore" runs when it's this app's: another app's isn't Glint's to change or remove.
        fn explore_exe(&self) -> Option<String> {
            self.own_exe(&format!(r"{}\command", self.explore_key()))
        }

        /// Makes "explore" on a folder run this copy, unless another app has taken it. It stays off the folder's
        /// menu, as Windows' own does.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be written.
        fn take_explore(&self) -> io::Result<()> {
            let key = self.explore_key();
            if reg::exists(&key) && self.explore_exe().is_none() {
                return Ok(());
            }
            // The command first: an entry is never there without it.
            reg::set_string(&format!(r"{key}\command"), "", &self.command())?;
            reg::set_string(&key, HIDDEN, "")
        }

        /// Removes "explore" where it runs a Glint, which gives it back to File Explorer.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be deleted.
        fn give_back_explore(&self) -> io::Result<()> {
            if self.explore_exe().is_some() {
                reg::delete_tree(&self.explore_key())?;
            }
            Ok(())
        }

        /// Keeps "explore" in step with the default: taken where folders open here (a copy from before it was
        /// taken has the default without it), given back where they don't (something else took the default
        /// since). Only an installed copy takes it. Whether anything changed.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be written or deleted.
        fn settle_explore(&self, installed: bool) -> io::Result<bool> {
            let ours = self.explore_exe().is_some();
            let (_, by_default) = self.status();
            if by_default && installed && !ours {
                self.take_explore()?;
                return Ok(self.explore_exe().is_some());
            }
            if !by_default && ours {
                self.give_back_explore()?;
                for parent in PARENTS {
                    reg::delete_if_empty(&format!(r"{}\{parent}", self.classes))?;
                }
                return Ok(true);
            }
            Ok(false)
        }

        /// The exes the entries run, as their commands name them.
        fn exes(&self) -> Vec<String> {
            PLACES
                .iter()
                .filter_map(|place| reg::get_string(&format!(r"{}\command", self.key(place)), ""))
                .filter_map(|command| Some(command.strip_prefix('"')?.split('"').next()?.to_string()))
                .chain(self.explore_exe())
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
        /// too).
        fn own_exe(&self, key: &str) -> Option<String> {
            let command = reg::get_string(key, "")?;
            let exe = command.strip_prefix('"')?.split('"').next()?.to_string();
            let name = self.exe.file_name()?.to_string_lossy().into_owned();
            Path::new(&exe)
                .file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&name))
                .then_some(exe)
        }

        pub fn is_win_e(&self) -> bool {
            self.win_e_exe()
                .is_some_and(|exe| exe.eq_ignore_ascii_case(&self.exe.to_string_lossy()))
        }

        /// Turns the Win+E takeover on or off.
        ///
        /// # Errors
        ///
        /// When a registry entry can't be written or deleted.
        pub fn set_win_e(&self, enabled: bool) -> io::Result<()> {
            if enabled {
                let cmd = self.win_e_command_key();
                reg::set_string(&cmd, "", &format!(r#""{}" "this-pc:""#, self.exe.display()))?;
                reg::set_string(&cmd, "DelegateExecute", "")?;
            } else if self.win_e_exe().is_some() {
                reg::delete_tree(&format!(r"{}\{WIN_E_CLSID}", self.classes))?;
                reg::delete_if_empty(&format!(r"{}\CLSID", self.classes))?;
            } else {
                return Ok(());
            }
            if self.classes == CLASSES {
                notify();
            }
            Ok(())
        }
    }

    /// The folders' default verb is the app's: its name, as `Verbs::for_app` gives it (`AppHandle::package_info`).
    pub fn folders_open_here() -> bool {
        opens_folders(CLASSES, "Glint")
    }

    /// The folders' default verb under `classes` is `name`.
    fn opens_folders(classes: &str, name: &str) -> bool {
        reg::get_string(&format!(r"{classes}\{FOLDERS}"), "").is_some_and(|verb| verb.eq_ignore_ascii_case(name))
    }

    pub fn status(app: &AppHandle) -> Integration {
        let Some(verbs) = Verbs::for_app(app) else {
            return Integration::default();
        };
        let (menu, by_default) = verbs.status();
        let win_e = verbs.is_win_e();
        Integration {
            available: installed_exe().is_some(),
            store: crate::packaged(),
            on: Entries {
                menu,
                by_default,
                win_e,
            },
        }
    }

    /// Turns the menu entries, the default action and the Win+E takeover on or off.
    ///
    /// # Errors
    ///
    /// [`Error::NotInstalled`] for a copy that isn't installed, [`Error::NoExe`] when the app can't be found, or when
    /// a registry entry can't be written.
    pub fn set(app: &AppHandle, menu: bool, by_default: bool, win_e: Option<bool>) -> Result<(), Error> {
        if installed_exe().is_none() {
            return Err(Error::NotInstalled);
        }
        let verbs = Verbs::for_app(app).ok_or(Error::NoExe)?;
        verbs.set(menu, by_default)?;
        if let Some(we) = win_e {
            verbs.set_win_e(we && menu)?;
        } else if !menu && verbs.is_win_e() {
            verbs.set_win_e(false)?;
        }
        Ok(())
    }

    pub fn repair(app: &AppHandle) {
        let Some(verbs) = Verbs::for_app(app) else { return };
        let installed = installed_exe().is_some();
        if verbs.exes().iter().all(|exe| Path::new(exe).exists()) {
            if verbs.settle_explore(installed).unwrap_or(false) {
                notify();
            }
            return;
        }
        let (menu, by_default) = verbs.status();
        // Win+E running a Glint that's gone runs this one, or goes.
        let win_e = verbs.win_e_exe().is_some();
        let _ = verbs.set(menu && installed, by_default && installed);
        if win_e {
            let _ = verbs.set_win_e(installed && menu);
        }
    }

    /// The exe the entries can run for as long as this copy is installed: the one the setup program
    /// installed, or a Scoop copy's through its `current` link. A portable copy or a dev build has
    /// none, as it could be moved or deleted with nothing to take the entries out.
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

    /// Tells File Explorer the associations changed.
    fn notify() {
        use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
        // SAFETY: with `SHCNE_ASSOCCHANGED` the call takes no items: both are null.
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    }

    /// The registry under `HKEY_CURRENT_USER`, by path.
    pub(crate) mod reg {
        use std::io;
        use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
        use windows::Win32::System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_VALUE_TYPE, RRF_NOEXPAND, RRF_RT_ANY,
            RegGetValueW, RegQueryInfoKeyW,
        };
        use windows::core::HSTRING;
        use windows_registry::{CURRENT_USER, Key, Type};

        /// A value as stored: its type and bytes.
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct Value {
            pub kind: REG_VALUE_TYPE,
            pub data: Vec<u8>,
        }

        /// Missing is fine for deleting.
        ///
        /// # Errors
        ///
        /// When `result` is an error other than the key or value being missing.
        fn gone(result: windows::core::Result<()>) -> io::Result<()> {
            match result {
                Err(e) if e.code() != ERROR_FILE_NOT_FOUND.to_hresult() => Err(e.into()),
                _ => Ok(()),
            }
        }

        /// Opens the registry key `path` with `access` only.
        ///
        /// # Errors
        ///
        /// When the key can't be opened.
        fn open(path: &str, access: u32) -> windows::core::Result<Key> {
            CURRENT_USER.options().access(access).open(path)
        }

        pub fn exists(path: &str) -> bool {
            open(path, KEY_QUERY_VALUE.0).is_ok()
        }

        /// The value as stored, except that string data always ends in a NUL: `RegGetValueW` adds one where the
        /// stored value has none, which `set` needs to write it back.
        pub fn get(path: &str, name: &str) -> Option<Value> {
            let (path, name) = (HSTRING::from(path), HSTRING::from(name));
            let mut kind = REG_VALUE_TYPE::default();
            let mut size = 0u32;
            let flags = RRF_RT_ANY | RRF_NOEXPAND;
            // SAFETY: `path` and `name` are NUL-terminated `HSTRING`s that outlive the call; with no data buffer it
            // only writes the type and the size, into two locals.
            unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    &path,
                    &name,
                    flags,
                    Some(&raw mut kind),
                    None,
                    Some(&raw mut size),
                )
            }
            .ok()
            .ok()?;
            let mut data = vec![0u8; size as usize];
            // SAFETY: as above, and `data` is `size` bytes long, as `size` tells the call.
            unsafe {
                RegGetValueW(
                    HKEY_CURRENT_USER,
                    &path,
                    &name,
                    flags,
                    Some(&raw mut kind),
                    Some(data.as_mut_ptr().cast()),
                    Some(&raw mut size),
                )
            }
            .ok()
            .ok()?;
            data.truncate(size as usize);
            Some(Value { kind, data })
        }

        pub fn get_string(path: &str, name: &str) -> Option<String> {
            let value = get(path, name)?;
            let units: Vec<u16> = value
                .data
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| u16::from_le_bytes(*b))
                .collect();
            let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
            Some(String::from_utf16_lossy(&units[..end]))
        }

        /// Opens the key to write values, making it (and any above it) if needed.
        ///
        /// # Errors
        ///
        /// When the key can't be created or opened.
        pub fn create(path: &str) -> io::Result<Key> {
            Ok(CURRENT_USER.options().access(KEY_SET_VALUE.0).create().open(path)?)
        }

        /// Writes the registry value `name` of the key `path`.
        ///
        /// # Errors
        ///
        /// When the key can't be created or the value can't be written.
        pub fn set(path: &str, name: &str, value: &Value) -> io::Result<()> {
            Ok(create(path)?.set_bytes(name, Type::from(value.kind.0), &value.data)?)
        }

        /// Writes a string value.
        ///
        /// # Errors
        ///
        /// When the key can't be created or the value can't be written.
        pub fn set_string(path: &str, name: &str, text: &str) -> io::Result<()> {
            Ok(create(path)?.set_string(name, text)?)
        }

        /// Deletes a registry value; one that isn't there is fine.
        ///
        /// # Errors
        ///
        /// When the value can't be deleted.
        pub fn delete_value(path: &str, name: &str) -> io::Result<()> {
            match open(path, KEY_SET_VALUE.0) {
                Ok(key) => gone(key.remove_value(name)),
                Err(e) => gone(Err(e)),
            }
        }

        /// Deletes a registry key and everything under it.
        ///
        /// # Errors
        ///
        /// When the key can't be deleted.
        pub fn delete_tree(path: &str) -> io::Result<()> {
            gone(CURRENT_USER.remove_tree(path))
        }

        /// Deletes the key if it has no subkeys and no values (a default value counts).
        ///
        /// # Errors
        ///
        /// When the key can't be opened, read or deleted.
        pub fn delete_if_empty(path: &str) -> io::Result<()> {
            let key = match open(path, KEY_QUERY_VALUE.0) {
                Ok(key) => key,
                Err(e) if io::Error::from(e.clone()).kind() == io::ErrorKind::NotFound => return Ok(()),
                Err(e) => return Err(e.into()),
            };
            let (mut subkeys, mut values) = (0u32, 0u32);
            // SAFETY: `key` is open (it drops below); the two counts are locals the call writes.
            unsafe {
                RegQueryInfoKeyW(
                    HKEY(key.as_raw()),
                    None,
                    None,
                    None,
                    Some(&raw mut subkeys),
                    None,
                    None,
                    Some(&raw mut values),
                    None,
                    None,
                    None,
                    None,
                )
            }
            .ok()?;
            drop(key);
            if subkeys == 0 && values == 0 {
                delete_tree(path)?;
            }
            Ok(())
        }

        #[cfg(test)]
        pub use test_only::*;

        #[cfg(test)]
        mod test_only {
            use super::*;
            use glint_model::cut::Cut;

            /// Everything under `path` (keys and values, sorted), to compare before and after.
            pub fn dump(path: &str) -> Vec<String> {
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
                    let value = get(path, &name).unwrap();
                    lines.push(format!("[{relative}] {name:?} = {:?} {:?}", value.kind, value.data));
                }
                let children: Vec<String> = key.keys().into_iter().flatten().collect();
                for child in children {
                    walk(root, &format!(r"{path}\{child}"), lines);
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::PoisonError;
        use windows::Win32::System::Registry::REG_EXPAND_SZ;

        /// How many tests hold a `Scratch`: the last one out removes Software\GlintTests, and one that
        /// starts meanwhile waits, so the key isn't deleted under a test making its own (`ERROR_KEY_DELETED`).
        static RUNNING: std::sync::Mutex<usize> = std::sync::Mutex::new(0);

        /// A scratch HKCU\Software\GlintTests\… standing in for Software\Classes, removed afterwards.
        struct Scratch(String);

        impl Scratch {
            fn new(test: &str) -> Scratch {
                let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
                let root = format!(r"Software\GlintTests\{}-{test}", std::process::id());
                let _ = reg::delete_tree(&root);
                // Software\Classes is always there.
                reg::create(&format!(r"{root}\Classes")).unwrap();
                *running += 1;
                Scratch(root)
            }

            fn verbs(&self) -> Verbs {
                Verbs {
                    classes: format!(r"{}\Classes", self.0),
                    name: "GlintTest".into(),
                    label: "Open in GlintTest".into(),
                    exe: PathBuf::from(r"C:\Apps\Glint Test\Glint.exe"),
                }
            }
        }

        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = reg::delete_tree(&self.0);
                let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
                *running -= 1;
                if *running == 0 {
                    let _ = reg::delete_if_empty(r"Software\GlintTests");
                }
            }
        }

        #[test]
        fn menu_entries_come_and_go_exactly() {
            let scratch = Scratch::new("menu");
            let verbs = verbs_with_neighbours(&scratch);
            let before = reg::dump(&scratch.0);

            verbs.set(true, false).unwrap();
            assert_eq!(verbs.status(), (true, false));
            for place in PLACES {
                let key = verbs.key(place);
                assert_eq!(reg::get_string(&key, "").as_deref(), Some("Open in GlintTest"));
                assert_eq!(
                    reg::get_string(&key, "Icon").as_deref(),
                    Some(r"C:\Apps\Glint Test\Glint.exe,0")
                );
                assert_eq!(
                    reg::get_string(&format!(r"{key}\command"), "").as_deref(),
                    Some(r#""C:\Apps\Glint Test\Glint.exe" "%V""#)
                );
            }
            assert_eq!(verbs.exes(), [r"C:\Apps\Glint Test\Glint.exe"; 3]);
            // On twice changes nothing.
            let on = reg::dump(&scratch.0);
            verbs.set(true, false).unwrap();
            assert_eq!(reg::dump(&scratch.0), on);

            verbs.set(false, false).unwrap();
            assert_eq!(verbs.status(), (false, false));
            assert_eq!(reg::dump(&scratch.0), before);
        }

        /// What Windows and other apps keep there, which must be left alone.
        fn verbs_with_neighbours(scratch: &Scratch) -> Verbs {
            let verbs = scratch.verbs();
            let classes = &verbs.classes;
            reg::set_string(
                &format!(r"{classes}\Directory\background\ShellEx\ContextMenuHandlers\PowerRenameExt"),
                "",
                "{0440049F}",
            )
            .unwrap();
            reg::set_string(
                &format!(r"{classes}\Drive\ShellEx\ContextMenuHandlers\FileLocksmithExt"),
                "",
                "{84D68575}",
            )
            .unwrap();
            reg::set_string(&format!(r"{classes}\Directory"), "AlwaysShowExt", "").unwrap();
            verbs
        }

        #[test]
        fn opening_folders_by_default_puts_back_what_was_there() {
            let scratch = Scratch::new("default");
            let verbs = scratch.verbs();
            let folders = verbs.folders();

            // Nothing there before: nothing there after.
            let before = reg::dump(&scratch.0);
            verbs.set(true, true).unwrap();
            assert_eq!(verbs.status(), (true, true));
            assert_eq!(reg::get_string(&folders, "").as_deref(), Some("GlintTest"));
            verbs.set(true, false).unwrap();
            assert_eq!(verbs.status(), (true, false));
            assert_eq!(reg::get(&folders, ""), None);
            verbs.set(false, false).unwrap();
            assert_eq!(reg::dump(&scratch.0), before);

            // Another default (with another app's verb, and an odd type): back as it was, type and all.
            let other = reg::Value {
                kind: REG_EXPAND_SZ,
                data: "OtherApp\0".encode_utf16().flat_map(u16::to_le_bytes).collect(),
            };
            reg::set(&folders, "", &other).unwrap();
            reg::set_string(&format!(r"{folders}\OtherApp\command"), "", r#""C:\Other.exe" "%1""#).unwrap();
            let before = reg::dump(&scratch.0);
            verbs.set(true, true).unwrap();
            assert_eq!(reg::get_string(&folders, "").as_deref(), Some("GlintTest"));
            // On twice keeps the first default it replaced.
            verbs.set(true, true).unwrap();
            // Turning the menu off turns the default off too.
            verbs.set(false, false).unwrap();
            assert_eq!(reg::get(&folders, ""), Some(other.clone()));
            assert_eq!(reg::dump(&scratch.0), before);

            // Something else took the default since: it stays.
            verbs.set(true, true).unwrap();
            reg::set_string(&folders, "", "ThirdApp").unwrap();
            assert_eq!(verbs.status(), (true, false));
            verbs.set(false, false).unwrap();
            assert_eq!(reg::get_string(&folders, "").as_deref(), Some("ThirdApp"));
            assert!(!reg::exists(&verbs.key(FOLDERS)));
        }

        #[test]
        fn explore_goes_with_opening_folders_by_default() {
            let scratch = Scratch::new("explore");
            let verbs = scratch.verbs();
            let command = format!(r"{}\command", verbs.explore_key());
            let ours = r#""C:\Apps\Glint Test\Glint.exe" "%V""#;
            let before = reg::dump(&scratch.0);

            // The menu alone leaves it File Explorer's.
            verbs.set(true, false).unwrap();
            assert!(!reg::exists(&verbs.explore_key()));
            // Folders opening here takes it, and "open" stays as it is.
            verbs.set(true, true).unwrap();
            assert_eq!(reg::get_string(&command, "").as_deref(), Some(ours));
            // Off the menu, as Windows' own is.
            assert_eq!(reg::get_string(&verbs.explore_key(), HIDDEN).as_deref(), Some(""));
            assert!(!reg::exists(&format!(r"{}\open", verbs.folders())));
            assert_eq!(verbs.exes(), [r"C:\Apps\Glint Test\Glint.exe"; 4]);
            verbs.set(true, false).unwrap();
            assert!(!reg::exists(&verbs.explore_key()));
            verbs.set(false, false).unwrap();
            assert_eq!(reg::dump(&scratch.0), before);

            // Another app's stays, on and off.
            let other = r#""C:\Other\Files.exe" "%1""#;
            reg::set_string(&command, "", other).unwrap();
            let before = reg::dump(&scratch.0);
            verbs.set(true, true).unwrap();
            assert_eq!(verbs.status(), (true, true));
            assert_eq!(reg::get_string(&command, "").as_deref(), Some(other));
            verbs.set(false, false).unwrap();
            assert_eq!(reg::dump(&scratch.0), before);
            reg::delete_tree(&verbs.explore_key()).unwrap();

            // A copy moved since: it runs this one once folders are set to open here again.
            verbs.set(true, true).unwrap();
            reg::set_string(&command, "", r#""D:\Old\Glint.exe" "%V""#).unwrap();
            verbs.set(true, true).unwrap();
            assert_eq!(reg::get_string(&command, "").as_deref(), Some(ours));
            verbs.set(false, false).unwrap();
        }

        #[test]
        fn explore_is_kept_in_step_with_the_default() {
            let scratch = Scratch::new("explore_settle");
            let verbs = scratch.verbs();
            let before = reg::dump(&scratch.0);
            // Nothing on: nothing to do.
            assert!(!verbs.settle_explore(true).unwrap());
            assert_eq!(reg::dump(&scratch.0), before);

            // A copy from before "explore" was taken: the default without it.
            verbs.set(true, true).unwrap();
            let on = reg::dump(&scratch.0);
            reg::delete_tree(&verbs.explore_key()).unwrap();
            // A copy that isn't installed adds nothing.
            assert!(!verbs.settle_explore(false).unwrap());
            assert!(!reg::exists(&verbs.explore_key()));
            assert!(verbs.settle_explore(true).unwrap());
            assert_eq!(reg::dump(&scratch.0), on);
            assert!(!verbs.settle_explore(true).unwrap(), "in step already");

            // Something else took the default since: "explore" goes back to File Explorer.
            reg::set_string(&verbs.folders(), "", "ThirdApp").unwrap();
            assert!(verbs.settle_explore(false).unwrap());
            assert!(!reg::exists(&verbs.explore_key()));
            assert!(reg::exists(&verbs.key(FOLDERS)), "the menu entry stays");
            verbs.set(false, false).unwrap();
            reg::delete_value(&verbs.folders(), "").unwrap();
            reg::delete_if_empty(&verbs.folders()).unwrap();
            reg::delete_if_empty(&format!(r"{}\Directory", verbs.classes)).unwrap();
            assert_eq!(reg::dump(&scratch.0), before);
        }

        #[test]
        fn status_reads_any_entry() {
            let scratch = Scratch::new("status");
            let verbs = scratch.verbs();
            assert_eq!(verbs.status(), (false, false));
            reg::set_string(
                &format!(r"{}\command", verbs.key(r"Drive\shell")),
                "",
                r#""C:\Gone\Glint.exe" "%V""#,
            )
            .unwrap();
            assert_eq!(verbs.status(), (true, false));
            assert_eq!(verbs.exes(), [r"C:\Gone\Glint.exe"]);
            verbs.set(false, false).unwrap();
            assert_eq!(verbs.status(), (false, false));
            assert_eq!(reg::dump(&scratch.0), [r"[\Classes]", "[]"]);
        }

        #[test]
        fn win_e_override_comes_and_goes_cleanly() {
            let scratch = Scratch::new("win_e");
            let verbs = scratch.verbs();
            let before = reg::dump(&scratch.0);
            assert!(!verbs.is_win_e());
            verbs.set_win_e(true).unwrap();
            assert!(verbs.is_win_e());
            assert_eq!(
                reg::get_string(&verbs.win_e_command_key(), "").as_deref(),
                Some(r#""C:\Apps\Glint Test\Glint.exe" "this-pc:""#)
            );
            assert_eq!(
                reg::get_string(&verbs.win_e_command_key(), "DelegateExecute").as_deref(),
                Some("")
            );
            verbs.set_win_e(false).unwrap();
            assert!(!verbs.is_win_e());
            assert_eq!(reg::dump(&scratch.0), before);
        }

        #[test]
        fn another_apps_win_e_stays() {
            let scratch = Scratch::new("win_e_other");
            let verbs = scratch.verbs();
            let files = r#""C:\Program Files\Files\Files.exe" "%1""#;
            reg::set_string(&verbs.win_e_command_key(), "", files).unwrap();
            assert!(!verbs.is_win_e());
            assert_eq!(verbs.exes(), Vec::<String>::new());
            verbs.set_win_e(false).unwrap();
            assert_eq!(reg::get_string(&verbs.win_e_command_key(), "").as_deref(), Some(files));
            // A moved copy's is Glint's own: turning it off removes it.
            reg::set_string(&verbs.win_e_command_key(), "", r#""D:\Old\Glint.exe" "this-pc:""#).unwrap();
            assert_eq!(verbs.exes(), [r"D:\Old\Glint.exe"]);
            verbs.set_win_e(false).unwrap();
            assert_eq!(reg::get_string(&verbs.win_e_command_key(), ""), None);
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
            reg::set(
                &folders,
                "",
                &reg::Value {
                    kind: REG_EXPAND_SZ,
                    data: "OtherApp\0".encode_utf16().flat_map(u16::to_le_bytes).collect(),
                },
            )
            .unwrap();
            reg::set_string(&format!(r"{folders}\OtherApp\command"), "", r#""C:\Other.exe" "%1""#).unwrap();
            let before = reg::dump(&scratch.0);
            verbs.set(true, true).unwrap();
            // The handler of glint:// links that a Scoop copy of 0.15 to 0.18 registered.
            crate::retired::register_link_handler(&verbs.classes, &verbs.exe).unwrap();
            let on = reg::dump(&scratch.0);
            scoop("update");
            assert_eq!(reg::dump(&scratch.0), on);
            scoop("uninstall");
            assert_eq!(reg::dump(&scratch.0), before);

            // Entries that run another copy stay.
            let setup = Verbs {
                exe: PathBuf::from(r"C:\Users\Someone\AppData\Local\Glint\Glint.exe"),
                ..scratch.verbs()
            };
            setup.set(true, true).unwrap();
            crate::retired::register_link_handler(&setup.classes, &setup.exe).unwrap();
            let on = reg::dump(&scratch.0);
            scoop("uninstall");
            assert_eq!(reg::dump(&scratch.0), on);
            setup.set(false, false).unwrap();
            reg::delete_tree(&format!(r"{}\glint", setup.classes)).unwrap();

            // Something else took the default since: it stays.
            verbs.set(true, true).unwrap();
            reg::set_string(&folders, "", "ThirdApp").unwrap();
            scoop("uninstall");
            assert_eq!(verbs.status(), (false, false));
            assert_eq!(reg::get_string(&folders, "").as_deref(), Some("ThirdApp"));
            assert!(!reg::exists(&verbs.key(FOLDERS)));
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
            std::fs::create_dir_all(&dir.0).unwrap();
            let (script, program) = (dir.0.join("uninstall.nsi"), dir.0.join("uninstall.exe"));
            std::fs::write(
                &script,
                format!(
                    "Unicode true\n!include LogicLib.nsh\n!define PRODUCTNAME \"{}\"\n!define MAINBINARYNAME \"Glint\"\n\
                     Name \"Test\"\nOutFile \"{}\"\nRequestExecutionLevel user\nSilentInstall silent\n{macros}\n\
                     Section\n  !insertmacro GLINT_REMOVE_EXPLORER_VERBS\nSectionEnd\n",
                    verbs.name,
                    program.display()
                ),
            )
            .unwrap();
            let built = std::process::Command::new(makensis)
                .arg("/V2")
                .arg(&script)
                .output()
                .unwrap();
            assert!(built.status.success(), "{built:?}");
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
            reg::set_string(&folders, "", "OtherApp").unwrap();
            reg::set_string(&format!(r"{folders}\OtherApp\command"), "", r#""C:\Other.exe" "%1""#).unwrap();
            reg::create(&format!(r"{}\CLSID", verbs.classes)).unwrap();
            let before = reg::dump(&scratch.0);
            verbs.set(true, true).unwrap();
            verbs.set_win_e(true).unwrap();
            assert_ne!(reg::dump(&scratch.0), before);
            uninstall();
            assert_eq!(reg::dump(&scratch.0), before);

            // Entries that run another copy stay.
            let scoop = Verbs {
                exe: PathBuf::from(r"C:\Users\Someone\scoop\apps\glint\current\Glint.exe"),
                ..scratch.verbs()
            };
            scoop.set(true, true).unwrap();
            scoop.set_win_e(true).unwrap();
            let on = reg::dump(&scratch.0);
            uninstall();
            assert_eq!(reg::dump(&scratch.0), on);
            scoop.set_win_e(false).unwrap();
            scoop.set(false, false).unwrap();

            // Something else took the default since: it stays.
            verbs.set(true, true).unwrap();
            reg::set_string(&folders, "", "ThirdApp").unwrap();
            uninstall();
            assert_eq!(verbs.status(), (false, false));
            assert_eq!(reg::get_string(&folders, "").as_deref(), Some("ThirdApp"));
            assert!(!reg::exists(&verbs.key(FOLDERS)));
            assert!(!reg::exists(&verbs.explore_key()));
        }
    }
}
