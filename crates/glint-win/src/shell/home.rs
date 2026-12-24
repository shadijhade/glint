//! File Explorer's Home, or Quick access in Windows 10: the folders and files pinned there, and those used lately.

use crate::error::{CallError, Named};
use crate::shell::{items_in, path_of, paths_in};
use std::path::PathBuf;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::IBindCtx;
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Shell::{IShellItem, IShellItem2, SHCreateItemFromParsingName};
use windows::core::{BOOL, GUID, Interface as _, w};

/// `System.Home.IsPinned`: an item is in Home because somebody pinned it, and not for being used lately. Windows'
/// headers leave the key out, and `PSGetPropertyKeyFromName` gives it for the name.
const IS_PINNED: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x30c8_eef4_a832_41e2_ab32_e3c3_ca28_fd29),
    pid: 4,
};

/// The path of each item that Home lists. An item without a path in the file system is left out. This takes about
/// 10 ms, and a pin on a share that doesn't answer holds nothing up.
///
/// # Errors
///
/// When the shell can't give the list, as on a thread without COM.
pub fn items() -> Result<Vec<PathBuf>, CallError> {
    paths_in(&home()?)
}

/// The path of each folder pinned in Home, in its order. Left out are the folders used lately, files, and a pin without
/// a path in the file system, such as This PC.
///
/// # Errors
///
/// As [`items`].
pub fn pinned_folders() -> Result<Vec<PathBuf>, CallError> {
    let items = items_in(&home()?)?;
    let pinned = items.iter().filter(|item| is_pinned(item) && is_folder(item));
    Ok(pinned.filter_map(path_of).collect())
}

/// Home itself.
///
/// # Errors
///
/// As [`items`].
fn home() -> Result<IShellItem, CallError> {
    // The list has no known folder's ID, only its class, which Windows 11 kept from Quick access.
    // SAFETY: the name is a literal, and no bind context is passed.
    unsafe { SHCreateItemFromParsingName(w!("shell:::{679f85cb-0220-4080-b29b-5540cc05aab6}"), None::<&IBindCtx>) }
        .named("SHCreateItemFromParsingName")
}

/// Whether `item`, one of Home's, is pinned there. Any other item has no answer, which is no.
fn is_pinned(item: &IShellItem) -> bool {
    let Ok(item) = item.cast::<IShellItem2>() else {
        return false;
    };
    // SAFETY: a method of a live item, with the key by reference for the call.
    unsafe { item.GetBool(&IS_PINNED) }.is_ok_and(BOOL::as_bool)
}

/// Whether `item` is a folder. A zip archive is none, though the shell opens it like one.
fn is_folder(item: &IShellItem) -> bool {
    let asked = SFGAO_FOLDER | SFGAO_STREAM;
    // SAFETY: a method of a live item, with flags by value.
    unsafe { item.GetAttributes(asked) }.is_ok_and(|has| has & asked == SFGAO_FOLDER)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com::Sta;
    use crate::shell::ShellItem;

    #[test]
    fn home_gives_the_paths_of_what_it_lists() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let paths = items().expect("Home is listed");
        assert!(paths.iter().all(|path| path.is_absolute()));
    }

    #[test]
    fn the_folders_pinned_in_home_are_some_of_what_it_lists() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let all = items().expect("Home is listed");
        let pinned = pinned_folders().expect("and so are its pins");
        assert!(pinned.iter().all(|path| all.contains(path)), "{pinned:?} of {all:?}");
    }

    #[test]
    fn a_folder_is_told_from_a_file_and_an_archive_and_none_is_pinned_outside_home() {
        let _apartment = Sta::enter().expect("the test thread enters an apartment");
        let folder = std::env::temp_dir().join(format!("glint-win home {}", std::process::id()));
        let (file, archive) = (folder.join("a.txt"), folder.join("a.zip"));
        std::fs::create_dir_all(&folder).expect("the folder is made");
        for path in [&file, &archive] {
            std::fs::write(path, "").expect("the file is made");
        }
        let told = [&folder, &file, &archive].map(|path| {
            let item = ShellItem::from_path(path).expect("an item for the path");
            (is_folder(item.get()), is_pinned(item.get()))
        });
        std::fs::remove_dir_all(&folder).expect("the folder is removed");
        assert_eq!(told, [(true, false), (false, false), (false, false)]);
    }
}
