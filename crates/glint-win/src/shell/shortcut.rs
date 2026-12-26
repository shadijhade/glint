//! Shortcuts (`.lnk` files), where they point and which icon they name.

use crate::error::{CallError, Named};
use crate::shell::ShellItem;
use crate::shell::id_list::IdList;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, WIN32_FIND_DATAW};
use windows::Win32::System::Com::{IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
use windows::core::{HSTRING, Interface, create_instance};

/// The longest path Windows has, in UTF-16 units with its NUL: a target read into a buffer this long is never cut.
const LONGEST_PATH: usize = 32_768;

/// The shell's name for the folder that Windows has its apps in.
const APPS: &str = "shell:AppsFolder";

/// A shell link object, which holds a shortcut's contents.
#[derive(Clone, Debug)]
pub struct Shortcut(IShellLinkW);

impl Shortcut {
    /// An empty one. COM must be initialized on this thread.
    ///
    /// # Errors
    ///
    /// When COM can't make the object.
    pub fn new() -> Result<Self, CallError> {
        create_instance(&ShellLink).map(Self).named("CoCreateInstance")
    }

    /// Reads the shortcut file at `path` into this one.
    ///
    /// # Errors
    ///
    /// When the file can't be read as a shortcut.
    pub fn load(&self, path: &Path) -> Result<(), CallError> {
        let file = self.0.cast::<IPersistFile>().named("IShellLinkW::QueryInterface")?;
        // SAFETY: a method of a live object, given a NUL-terminated `HSTRING` that lives until the call returns.
        unsafe { file.Load(&HSTRING::from(path.as_os_str()), STGM_READ) }.named("IPersistFile::Load")
    }

    /// Writes this one to the shortcut file at `path`.
    ///
    /// # Errors
    ///
    /// When the file can't be written.
    pub fn save(&self, path: &Path) -> Result<(), CallError> {
        let file = self.0.cast::<IPersistFile>().named("IShellLinkW::QueryInterface")?;
        // SAFETY: as in `load`.
        unsafe { file.Save(&HSTRING::from(path.as_os_str()), true) }.named("IPersistFile::Save")
    }

    /// Points this one at `target`.
    ///
    /// # Errors
    ///
    /// When the object refuses the path.
    pub fn set_target(&self, target: &Path) -> Result<(), CallError> {
        // SAFETY: as in `load`.
        unsafe { self.0.SetPath(&HSTRING::from(target.as_os_str())) }.named("IShellLinkW::SetPath")
    }

    /// Sets the folder the target starts in.
    ///
    /// # Errors
    ///
    /// When the object refuses the path.
    pub fn set_working_folder(&self, folder: &Path) -> Result<(), CallError> {
        // SAFETY: as in `load`.
        unsafe { self.0.SetWorkingDirectory(&HSTRING::from(folder.as_os_str())) }
            .named("IShellLinkW::SetWorkingDirectory")
    }

    /// The path the shortcut points to: empty when it points to something other than a file or folder, such as This
    /// PC, and `None` when Windows can't say.
    #[must_use]
    pub fn target(&self) -> Option<OsString> {
        Some(self.path(0)?.0)
    }

    /// The path the shortcut points to as it is stored, with any environment variables in it unexpanded, and `None`
    /// when Windows can't say.
    #[must_use]
    pub fn raw_target(&self) -> Option<OsString> {
        Some(self.path(SLGP_RAWPATH.0.cast_unsigned())?.0)
    }

    /// What the shortcut starts its program with: empty for nothing, and `None` when Windows can't say.
    #[must_use]
    pub fn arguments(&self) -> Option<OsString> {
        let mut arguments = vec![0u16; LONGEST_PATH];
        // SAFETY: a method of a live object, given a local buffer as a slice, which carries its length.
        unsafe { self.0.GetArguments(&mut arguments) }.ok()?;
        until_nul(&arguments)
    }

    /// Whether what the shortcut points to was a folder when it was made: that is noted in it, so nothing is looked for
    /// on a drive or on another computer.
    #[must_use]
    pub fn leads_to_folder(&self) -> bool {
        self.path(SLGP_RAWPATH.0.cast_unsigned())
            .is_some_and(|(_, noted)| noted.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0)
    }

    /// The app the shortcut starts, if it is one that has no path, such as one from the Store: Windows has those in its
    /// Apps folder.
    #[must_use]
    pub fn app(&self) -> Option<ShellItem> {
        // SAFETY: a method of a live object, which gives null or an ID list that is the caller's to free.
        let target = unsafe { IdList::from_raw(self.0.GetIDList().ok()?) }?;
        let apps = IdList::parse(Path::new(APPS)).ok()?;
        if apps.is_parent_of(&target) {
            ShellItem::from_id_list(&target).ok()
        } else {
            None
        }
    }

    /// The icon the shortcut names: the file it is in, as it is stored, with any environment variables in it
    /// unexpanded, and which one it is there, by its place from 0 on, or below 0 by its resource's ID. The path is
    /// empty when it names none, and this is `None` when Windows can't say.
    #[must_use]
    pub fn icon(&self) -> Option<(OsString, i32)> {
        let mut path = vec![0u16; LONGEST_PATH];
        let mut index = 0;
        // SAFETY: as in `path`, with a local that the call writes the index to.
        unsafe { self.0.GetIconLocation(&mut path, &raw mut index) }.ok()?;
        Some((until_nul(&path)?, index))
    }

    /// Has it start its program with `arguments`, for the tests of what reads it.
    ///
    /// # Errors
    ///
    /// When the object refuses them.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_arguments(&self, arguments: &str) -> Result<(), CallError> {
        // SAFETY: as in `load`.
        unsafe { self.0.SetArguments(&HSTRING::from(arguments)) }.named("IShellLinkW::SetArguments")
    }

    /// Has it name icon `index` of the file at `path`, for the tests of what reads it.
    ///
    /// # Errors
    ///
    /// When the object refuses the path.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_icon(&self, path: &Path, index: i32) -> Result<(), CallError> {
        // SAFETY: as in `load`.
        unsafe { self.0.SetIconLocation(&HSTRING::from(path.as_os_str()), index) }.named("IShellLinkW::SetIconLocation")
    }

    /// Points it at the app that has the name `id` in Windows' Apps folder, for the tests of what reads it.
    ///
    /// # Errors
    ///
    /// When there is no such app, or the object refuses it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_app(&self, id: &str) -> Result<(), CallError> {
        let app = IdList::parse(Path::new(&format!(r"{APPS}\{id}")))?;
        // SAFETY: a method of a live object, given a valid ID list, which it takes a copy of.
        unsafe { self.0.SetIDList(app.as_ptr()) }.named("IShellLinkW::SetIDList")
    }

    /// The path `GetPath` gives with `flags`, and what the shortcut notes of the file or folder there.
    fn path(&self, flags: u32) -> Option<(OsString, WIN32_FIND_DATAW)> {
        let mut path = vec![0u16; LONGEST_PATH];
        let mut noted = WIN32_FIND_DATAW::default();
        // SAFETY: a method of a live object, given a local buffer as a slice, which carries its length, and a local that
        // it fills.
        unsafe { self.0.GetPath(&mut path, &raw mut noted, flags) }.ok()?;
        Some((until_nul(&path)?, noted))
    }
}

/// The text in `buffer` up to its NUL, and `None` when it has none.
fn until_nul(buffer: &[u16]) -> Option<OsString> {
    let end = buffer.iter().position(|&c| c == 0)?;
    Some(OsString::from_wide(buffer.get(..end)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;
    use crate::shell::PictureKind;
    use std::path::PathBuf;

    /// A folder of its own in the temp folder, by its long path, as the shell gives paths back.
    fn scratch(name: &str) -> PathBuf {
        let temp = std::fs::canonicalize(std::env::temp_dir()).expect("the temp folder exists");
        let temp = temp.to_str().expect("the temp folder's path is Unicode");
        let temp = Path::new(temp.trim_start_matches(r"\\?\"));
        let folder = temp.join(format!("glint-win-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        folder
    }

    #[test]
    fn a_shortcut_gives_the_folder_it_points_to() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let folder = scratch("shortcut");
        let file = folder.join("to itself.lnk");
        let made = Shortcut::new().expect("COM makes a shell link object");
        made.set_target(&folder).expect("the shortcut points to the folder");
        made.set_working_folder(&folder)
            .expect("the shortcut starts in the folder");
        let no_icon = made.icon();
        made.set_icon(Path::new(r"%SystemRoot%\explorer.exe"), -107)
            .expect("the shortcut names an icon");
        made.save(&file).expect("the shortcut is saved");
        let shortcut = Shortcut::new().expect("COM makes a shell link object");
        let loaded = shortcut.load(&file);
        let target = shortcut.target().map(PathBuf::from);
        let raw = shortcut.raw_target().map(PathBuf::from);
        let icon = shortcut.icon();
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
        // As noted in the shortcut: the folder is gone.
        assert!(shortcut.leads_to_folder());
        let missing = shortcut.load(&folder.join("no such.lnk"));
        loaded.expect("the shortcut loads");
        assert_eq!(target, Some(folder.clone()));
        assert_eq!(raw, Some(folder));
        assert_eq!(no_icon, Some((OsString::new(), 0)));
        assert_eq!(icon, Some((OsString::from(r"%SystemRoot%\explorer.exe"), -107)));
        assert!(missing.is_err());
    }

    #[test]
    fn only_an_app_of_windows_apps_folder_is_an_app() {
        let _apartment = Sta::enter().expect("COM starts on the test's thread");
        let shortcut = Shortcut::new().expect("COM makes a shell link object");
        assert!(shortcut.app().is_none());
        // Neither is in a folder of files, and both have no path either.
        for name in ["shell:MyComputerFolder", APPS] {
            let ids = IdList::parse(Path::new(name)).expect("the shell has the folder");
            // SAFETY: as in `set_app`.
            unsafe { shortcut.0.SetIDList(ids.as_ptr()) }.expect("the shortcut points to the folder");
            assert_eq!(shortcut.raw_target(), Some(OsString::new()), "{name}");
            assert!(shortcut.app().is_none(), "{name}");
        }
        // File Explorer is one of the apps, wherever there is a Start menu.
        if shortcut.set_app("Microsoft.Windows.Explorer").is_ok() {
            assert_eq!(shortcut.raw_target(), Some(OsString::new()));
            let app = shortcut.app().expect("it is an app");
            assert!(app.picture(32, PictureKind::ICON_ONLY).is_ok());
        }
        shortcut
            .set_target(Path::new(r"C:\Windows\explorer.exe"))
            .expect("the shortcut points to the program");
        assert!(shortcut.app().is_none());
    }
}
