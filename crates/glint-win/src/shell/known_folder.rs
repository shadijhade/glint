//! Known folders: the folders Windows keeps by id, such as an account's Documents or Templates, wherever they are.

use crate::com::CoTaskString;
use crate::error::{CallError, Named};
use std::path::PathBuf;
use windows::Win32::UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath};
use windows::core::GUID;

/// Where the known folder `id`, such as `FOLDERID_Templates`, is for this account.
///
/// # Errors
///
/// When `id` names no known folder, or one with no path, such as This PC.
pub fn known_folder(id: &GUID) -> Result<PathBuf, CallError> {
    // SAFETY: `id` outlives the call, and without a token the call reads this account's folders.
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.named("SHGetKnownFolderPath")?;
    // SAFETY: the call allocated the path with `CoTaskMemAlloc` for the caller to free, and nothing else frees it.
    let path = unsafe { CoTaskString::new(path) };
    Ok(PathBuf::from(path.to_os_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::{FOLDERID_ComputerFolder, FOLDERID_Windows};

    #[test]
    fn a_known_folder_is_found_by_its_id_and_one_with_no_path_is_an_error() {
        let windows = std::env::var_os("SystemRoot").expect("SystemRoot is set");
        let found = known_folder(&FOLDERID_Windows).expect("the Windows folder");
        assert!(
            found.as_os_str().eq_ignore_ascii_case(&windows),
            "{found:?} isn't {windows:?}"
        );
        let virtual_folder = known_folder(&FOLDERID_ComputerFolder).expect_err("This PC has no path");
        assert_eq!(virtual_folder.call(), "SHGetKnownFolderPath");
        assert!(
            known_folder(&GUID::zeroed()).is_err(),
            "no known folder has the zero id"
        );
    }
}
