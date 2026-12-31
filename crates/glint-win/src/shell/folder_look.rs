//! The icon of a folder, as *Change Icon* in File Explorer has it chosen and keeps it.

use super::IdList;
use super::item::ShellItem;
use crate::com::Sta;
use crate::error::{CallError, Named};
use crate::window::Hwnd;
use glint_num::size_u32;
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::MAX_PATH;
use windows::Win32::UI::Shell::{
    FCS_FORCEWRITE, FCSM_ICONFILE, PickIconDlg, SHCNE_UPDATEITEM, SHCNF_FLUSHNOWAIT, SHCNF_IDLIST, SHChangeNotify,
    SHFOLDERCUSTOMSETTINGS, SHGetSetFolderCustomSettings,
};
use windows::core::{HSTRING, PWSTR};

/// Shows Windows' own window with the icons that are in `file`, the one at `index` marked, and waits: the file and the
/// index of the one that was chosen, or `None` when it was closed. Its *Browse* button goes to other files. A path can
/// come back with environment variables in it, as `%SystemRoot%`.
///
/// The window runs a modal message loop on the calling thread, which is put in a single-threaded apartment for that time.
///
/// # Errors
///
/// When the calling thread is in the multithreaded apartment.
pub fn choose_icon(owner: Option<Hwnd>, file: &Path, index: i32) -> Result<Option<(PathBuf, i32)>, CallError> {
    let mut text = [0u16; MAX_PATH as usize];
    // The window has no room for a longer one, and opens with no file then.
    let units: Vec<u16> = file.as_os_str().encode_wide().collect();
    if let Some(room) = text[..MAX_PATH as usize - 1].get_mut(..units.len()) {
        room.copy_from_slice(&units);
    }
    let mut index = index;
    Sta::run(|| {
        // SAFETY: `text` is a buffer of the length that is passed with it, ends in a zero and outlives the call, as `index`
        // does. The owner is a window handle, which Windows checks.
        let chosen = unsafe { PickIconDlg(owner.map(Hwnd::get), &mut text, Some(&raw mut index)) };
        let length = text.iter().position(|unit| *unit == 0).unwrap_or(text.len());
        Ok((chosen != 0 && length > 0).then(|| (PathBuf::from(OsString::from_wide(&text[..length])), index)))
    })
}

/// Has Windows write into the `desktop.ini` of `folder` that its icon is the one at `index` of the file, or with `None`
/// that it has none, and mark the folder for it. What else the file says stays.
///
/// Windows says that it did this when it wasn't let. It writes in the script that the file is in, and a new one in the
/// PC's code page: what has no letters there becomes question marks.
///
/// # Errors
///
/// When Windows says that it couldn't, as for a folder that isn't there.
pub fn set_folder_icon(folder: &Path, icon: Option<(&Path, i32)>) -> Result<(), CallError> {
    let mut settings = SHFOLDERCUSTOMSETTINGS {
        dwSize: size_u32::<SHFOLDERCUSTOMSETTINGS>(),
        dwMask: FCSM_ICONFILE,
        ..Default::default()
    };
    let mut file: Vec<u16> = Vec::new();
    if let Some((path, index)) = icon {
        file.extend(path.as_os_str().encode_wide().chain([0]));
        settings.pszIconFile = PWSTR(file.as_mut_ptr());
        settings.cchIconFile = u32::try_from(file.len()).unwrap_or(u32::MAX);
        settings.iIconIndex = index;
    }
    let folder = HSTRING::from(folder.as_os_str());
    // SAFETY: `settings` has its size set, and says in its mask that only the icon's fields count. These are null, or point
    // to `file`, which ends in a zero and outlives the call.
    unsafe { SHGetSetFolderCustomSettings(&raw mut settings, &folder, FCS_FORCEWRITE) }
        .named("SHGetSetFolderCustomSettings")
}

/// Tells File Explorer that the item at `path` looks another way now.
///
/// # Errors
///
/// When there is no such item.
pub fn item_changed(path: &Path) -> Result<(), CallError> {
    let ids = IdList::of(ShellItem::from_path(path)?.get())?;
    // SAFETY: with `SHCNF_IDLIST` the first item is an ID list, which outlives the call; there is no second one.
    unsafe {
        SHChangeNotify(
            SHCNE_UPDATEITEM,
            SHCNF_IDLIST | SHCNF_FLUSHNOWAIT,
            Some(ids.as_ptr().cast()),
            None,
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_writes_an_icon_and_takes_it_out_again() {
        let folder = std::env::temp_dir().join(format!("glint-win-folder-icon-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let ini = folder.join("desktop.ini");
        set_folder_icon(&folder, Some((Path::new(r"C:\Icons\a.dll"), -4))).unwrap();
        let text = std::fs::read_to_string(&ini).unwrap();
        assert!(text.contains(r"IconResource=C:\Icons\a.dll,-4"), "{text}");
        item_changed(&folder).unwrap();
        set_folder_icon(&folder, None).unwrap();
        assert!(!ini.exists());
        assert!(set_folder_icon(&folder.join("gone"), None).is_err());
        crate::files::set_attributes(&folder, 0x10).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
