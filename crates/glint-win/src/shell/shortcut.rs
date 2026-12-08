//! Shortcuts (`.lnk` files) and where they point.

use crate::error::{CallError, Named};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::Path;
use windows::Win32::System::Com::{IPersistFile, STGM_READ};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface, create_instance};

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

    /// The path the shortcut points to: empty when it points to something other than a file or folder, such as This
    /// PC, and `None` when Windows can't say.
    #[must_use]
    pub fn target(&self) -> Option<OsString> {
        let mut target = vec![0u16; 32_768];
        // SAFETY: a method of a live object, given a local buffer as a slice, which carries its length, and no find
        // data to fill.
        unsafe { self.0.GetPath(&mut target, std::ptr::null_mut(), 0) }.ok()?;
        target.truncate(target.iter().position(|&c| c == 0)?);
        Some(OsString::from_wide(&target))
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
        let link: IShellLinkW = create_instance(&ShellLink).expect("COM makes a shell link object");
        // SAFETY: methods of a live object made on this thread, given NUL-terminated `HSTRING`s that outlive each call.
        unsafe {
            link.SetPath(&HSTRING::from(folder.as_os_str()))
                .expect("the shortcut points to the folder");
            link.cast::<IPersistFile>()
                .expect("a shell link object saves to a file")
                .Save(&HSTRING::from(file.as_os_str()), true)
                .expect("the shortcut is saved");
        }
        let shortcut = Shortcut::new().expect("COM makes a shell link object");
        let loaded = shortcut.load(&file);
        let target = shortcut.target().map(PathBuf::from);
        let missing = shortcut.load(&folder.join("no such.lnk"));
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
        loaded.expect("the shortcut loads");
        assert_eq!(target, Some(folder));
        assert!(missing.is_err());
    }
}
