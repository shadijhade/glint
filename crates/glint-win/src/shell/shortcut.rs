//! Shortcuts (`.lnk` files) and where they point.

use crate::error::{CallError, Named};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use windows::Win32::System::Com::{IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
use windows::core::{HSTRING, Interface, create_instance};

/// The longest path Windows has, in UTF-16 units with its NUL: a target read into a buffer this long is never cut.
const LONGEST_PATH: usize = 32_768;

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
        self.path(0)
    }

    /// The path the shortcut points to as it is stored, with any environment variables in it unexpanded, and `None`
    /// when Windows can't say.
    #[must_use]
    pub fn raw_target(&self) -> Option<OsString> {
        self.path(SLGP_RAWPATH.0.cast_unsigned())
    }

    /// The path `GetPath` gives with `flags`.
    fn path(&self, flags: u32) -> Option<OsString> {
        let mut path = vec![0u16; LONGEST_PATH];
        // SAFETY: a method of a live object, given a local buffer as a slice, which carries its length, and no find
        // data to fill.
        unsafe { self.0.GetPath(&mut path, std::ptr::null_mut(), flags) }.ok()?;
        path.truncate(path.iter().position(|&c| c == 0)?);
        Some(OsString::from_wide(&path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;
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
        made.save(&file).expect("the shortcut is saved");
        let shortcut = Shortcut::new().expect("COM makes a shell link object");
        let loaded = shortcut.load(&file);
        let target = shortcut.target().map(PathBuf::from);
        let raw = shortcut.raw_target().map(PathBuf::from);
        let missing = shortcut.load(&folder.join("no such.lnk"));
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
        loaded.expect("the shortcut loads");
        assert_eq!(target, Some(folder.clone()));
        assert_eq!(raw, Some(folder));
        assert!(missing.is_err());
    }
}
