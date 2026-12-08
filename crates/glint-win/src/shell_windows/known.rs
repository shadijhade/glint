//! Known folders, such as Downloads and the user's profile, wherever the user or an administrator put them. File
//! Explorer's `shell:` names, such as `shell:Downloads`, stand for them.

use crate::com::CoTaskString;
use crate::error::{CallError, Named};
use std::path::PathBuf;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Profile, FOLDERID_ProgramFiles, FOLDERID_Recent, FOLDERID_RoamingAppData, FOLDERID_Startup,
    FOLDERID_Videos, FOLDERID_Windows, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows::core::GUID;

/// A folder Windows knows by an id rather than by its path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum KnownFolder {
    /// The user's profile folder, such as `C:\Users\Name`.
    Profile,
    /// The user's desktop.
    Desktop,
    /// The user's documents.
    Documents,
    /// The user's downloads.
    Downloads,
    /// The user's pictures.
    Pictures,
    /// The user's music.
    Music,
    /// The user's videos.
    Videos,
    /// Shortcuts to the items the user opened lately.
    Recent,
    /// The data of apps that roams with the user (`%APPDATA%`).
    RoamingAppData,
    /// The data of apps that stays on this PC (`%LOCALAPPDATA%`).
    LocalAppData,
    /// The programs that start when the user signs in.
    Startup,
    /// Where programs are installed (`Program Files`).
    ProgramFiles,
    /// The Windows folder.
    Windows,
}

impl KnownFolder {
    /// The id Windows knows the folder by.
    fn id(self) -> GUID {
        match self {
            Self::Profile => FOLDERID_Profile,
            Self::Desktop => FOLDERID_Desktop,
            Self::Documents => FOLDERID_Documents,
            Self::Downloads => FOLDERID_Downloads,
            Self::Pictures => FOLDERID_Pictures,
            Self::Music => FOLDERID_Music,
            Self::Videos => FOLDERID_Videos,
            Self::Recent => FOLDERID_Recent,
            Self::RoamingAppData => FOLDERID_RoamingAppData,
            Self::LocalAppData => FOLDERID_LocalAppData,
            Self::Startup => FOLDERID_Startup,
            Self::ProgramFiles => FOLDERID_ProgramFiles,
            Self::Windows => FOLDERID_Windows,
        }
    }
}

/// Where `folder` is, for the user this process runs as.
///
/// # Errors
///
/// When Windows can't say, as for a folder that was never made.
pub fn known_folder(folder: KnownFolder) -> Result<PathBuf, CallError> {
    let id = folder.id();
    // SAFETY: `id` lives until the call returns. Without a token the folder is the calling user's.
    let path = unsafe { SHGetKnownFolderPath(&raw const id, KF_FLAG_DEFAULT, None) }.named("SHGetKnownFolderPath")?;
    // SAFETY: SHGetKnownFolderPath allocated the path with CoTaskMemAlloc, and nothing else frees it.
    let path = unsafe { CoTaskString::new(path) };
    Ok(PathBuf::from(path.to_os_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_folders_are_folders_on_this_pc() {
        let windows = known_folder(KnownFolder::Windows).expect("the Windows folder");
        assert!(windows.join("System32").is_dir());
        let profile = known_folder(KnownFolder::Profile).expect("the profile folder");
        assert!(profile.is_absolute() && profile.is_dir());
    }
}
