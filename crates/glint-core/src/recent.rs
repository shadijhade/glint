//! Recent, a place Glint opens like a folder (`shell:Recent`, File Explorer's name for Windows' Recent
//! Items): the files and folders opened lately, in any app, as Windows keeps them (a shortcut each in the
//! Recent folder), newest first. Each item is the file itself, at its own path, dated when it was last
//! opened; one that's gone, or on a drive that isn't there, is left out. When Windows is set not to keep
//! recently opened items, there are none. Forgetting one deletes its shortcut, as File Explorer's Remove
//! from Recent does.

use crate::fsx::{self, Entry, expand_vars_os};
use crate::host::async_runtime::spawn_blocking;
use crate::shell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Recent's path in Glint, as File Explorer's address bar takes it.
pub const PLACE: &str = "shell:Recent";

/// The most it lists: the latest.
const MOST: usize = 300;

#[must_use]
pub fn is_place(path: &str) -> bool {
    path.eq_ignore_ascii_case(PLACE)
}

/// Windows' "Show recently opened items in Start, Jump Lists and File Explorer".
fn kept() -> bool {
    let value = crate::verbs::reg::get(
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
        "Start_TrackDocs",
    );
    value.is_none_or(|v| v.data.get(..4) != Some(&[0, 0, 0, 0][..]))
}

/// The Recent Items folder, where Windows keeps a shortcut to each.
fn folder() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Recent"))
}

/// The shortcuts there, newest first: each with when it was last written (when its file was last opened).
fn shortcuts() -> Vec<(PathBuf, i64)> {
    let Some(folder) = folder() else { return Vec::new() };
    let mut found: Vec<(PathBuf, i64)> = fsx::read_dir(&folder)
        .unwrap_or_default()
        .into_iter()
        .filter(|e| {
            !e.dir
                && Path::new(&e.name)
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
        })
        .map(|e| (folder.join(&e.name), e.modified))
        .collect();
    found.sort_by_key(|(_, at)| std::cmp::Reverse(*at));
    found
}

/// Whether Windows keeps recently opened items (Recent is empty when it doesn't).
#[must_use]
pub fn recent_kept() -> bool {
    kept()
}

/// Where a shortcut (.lnk) points: a file's or a folder's path; None for one to something else, or one that
/// can't be read. Asked in an apartment of its own, as the shell wants; a probe lane's thread has COM already (the
/// multithreaded apartment, which Windows' shortcut object takes), so a selection of shortcuts starts no thread and
/// no apartment for each.
#[must_use]
pub fn link_target(shortcut: &std::path::Path) -> Option<PathBuf> {
    if crate::aware::pool::in_mta() {
        return imp::target(shortcut);
    }
    let shortcut = shortcut.to_path_buf();
    shell::in_sta(move || imp::target(&shortcut)).ok().flatten()
}

/// Recent as a listing: each item at its own path, newest first.
///
/// # Errors
///
/// When the shell can't list Recent.
pub fn listing(started: Instant) -> Result<fsx::Listing, shell::Error> {
    let entries = if kept() {
        shell::in_sta(|| imp::items(&shortcuts()))?
    } else {
        Vec::new()
    };
    Ok(fsx::Listing::Items {
        location: PLACE.into(),
        entries,
        origins: Vec::new(),
        elapsed: fsx::ms_since(started),
    })
}

/// Takes items out of Recent (their shortcuts deleted, as File Explorer's Remove from Recent does): the
/// files themselves stay where they are.
///
/// # Errors
///
/// When the shortcuts can't be deleted, or the task fails.
pub async fn recent_forget(paths: Vec<String>) -> Result<(), shell::Error> {
    spawn_blocking(move || {
        shell::in_sta(move || {
            let wanted: std::collections::HashSet<String> = paths.iter().map(|p| p.to_lowercase()).collect();
            imp::forget(&shortcuts(), &wanted);
        })
    })
    .await?
}

mod imp {
    use super::{Entry, MOST, OsString};
    use std::collections::HashSet;
    use std::os::windows::ffi::OsStringExt;
    use std::path::{Path, PathBuf};
    use windows::Win32::System::Com::{IPersistFile, STGM_READ};
    use windows::Win32::UI::Shell::{IShellLinkW, SLGP_RAWPATH, ShellLink};
    use windows::core::{HSTRING, Interface, create_instance};

    /// Where `shortcut` points, read through a shell link object that is reused from one shortcut to the next.
    ///
    /// # Safety
    /// Must be called on the thread that made `link` and `persist` (COM is initialized there), and `persist` must be
    /// `link`'s own `IPersistFile`.
    unsafe fn target_with(link: &IShellLinkW, persist: &IPersistFile, shortcut: &Path) -> Option<PathBuf> {
        // SAFETY: COM calls on interfaces the caller made on this thread; `path` is a local buffer and GetPath is
        // given its length.
        unsafe {
            persist.Load(&HSTRING::from(shortcut), STGM_READ).ok()?;
            let mut path = [0u16; 1024];
            link.GetPath(&mut path, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
                .ok()?;
            let len = path.iter().position(|&c| c == 0).unwrap_or(0);
            let expanded = super::expand_vars_os(&OsString::from_wide(&path[..len]));
            let bytes = expanded.as_encoded_bytes();
            (bytes.len() > 3 && (bytes.get(1) == Some(&b':') || bytes.starts_with(br"\\"))).then(|| expanded.into())
        }
    }

    /// Where a shortcut points: a file or folder's path (None for one to something else, such as a
    /// control panel or a web page).
    pub fn target(shortcut: &Path) -> Option<PathBuf> {
        let link: IShellLinkW = create_instance(&ShellLink).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        // SAFETY: the two interfaces are made here, on this thread, and `persist` is `link`'s own `IPersistFile`.
        unsafe { target_with(&link, &persist, shortcut) }
    }

    pub fn forget(shortcuts: &[(PathBuf, i64)], wanted: &HashSet<String>) {
        if wanted.is_empty() {
            return;
        }
        let Ok(link) = create_instance::<IShellLinkW>(&ShellLink) else {
            return;
        };
        let Ok(persist) = link.cast::<IPersistFile>() else {
            return;
        };
        for (shortcut, _) in shortcuts {
            // SAFETY: `link` and `persist` were made above on this thread, and `persist` is `link`'s own
            // `IPersistFile`.
            let target = unsafe { target_with(&link, &persist, shortcut) };
            // The paths wanted come as text.
            if target.is_some_and(|t| wanted.contains(&t.to_string_lossy().to_lowercase()))
                && let Err(error) = std::fs::remove_file(shortcut)
            {
                crate::crash::note(format_args!(
                    "couldn't remove {} from Recent: {error}",
                    shortcut.display()
                ));
            }
        }
    }

    /// The items the shortcuts point to, newest first, each once: the ones still there.
    pub fn items(shortcuts: &[(PathBuf, i64)]) -> Vec<Entry> {
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        let mut drive_ok = [None::<bool>; 26];
        let Ok(link) = create_instance::<IShellLinkW>(&ShellLink) else {
            return items;
        };
        let Ok(persist) = link.cast::<IPersistFile>() else {
            return items;
        };
        for (shortcut, opened) in shortcuts {
            if items.len() >= MOST {
                break;
            }
            // SAFETY: `link` and `persist` were made above on this thread, and `persist` is `link`'s own
            // `IPersistFile`.
            let Some(path) = (unsafe { target_with(&link, &persist, shortcut) }) else {
                continue;
            };
            // Each once, in any case: by its text in lower case, or as it is when it holds what a String can't.
            let key: OsString = path
                .to_str()
                .map_or_else(|| path.as_os_str().to_owned(), |text| text.to_lowercase().into());
            if !seen.insert(key) {
                continue;
            }
            // A share or a drive that isn't there now isn't waited for: its items are left out.
            // Cache per drive letter so we probe each drive at most once across the shortcut list.
            let is_reachable = match path.as_os_str().as_encoded_bytes() {
                [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic() => {
                    let idx = (letter.to_ascii_uppercase() - b'A') as usize;
                    *drive_ok[idx].get_or_insert_with(|| super::reachable(&path))
                }
                _ => super::reachable(&path),
            };
            if !is_reachable {
                continue;
            }
            let Some(found) = crate::fsx::stat(&path) else {
                continue;
            };
            items.push(Entry {
                name: path.file_name().unwrap_or(path.as_os_str()).to_os_string(),
                path: Some(path),
                dir: found.dir,
                size: found.size,
                modified: *opened,
                attrs: found.attrs,
            });
        }
        items
    }
}

/// Whether a path's drive is one that answers now: a local drive that's there; a share is taken as
/// reachable only while its computer answers File Explorer's own check (`fsx::on_other_computer`'s
/// shares are left out, as asking one that's gone can take half a minute).
fn reachable(path: &Path) -> bool {
    // Only its drive or its share is read as text.
    let path = path.to_string_lossy();
    if path.starts_with(r"\\") || fsx::on_other_computer(&path) {
        return false;
    }
    path.get(..3).is_some_and(|root| Path::new(root).exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_shortcuts_paths() {
        assert!(is_place("shell:recent") && !is_place(r"C:\Recent"));
        // SAFETY: sound on Windows, the one system this builds for: it keeps the environment behind its own lock, so a
        // test on another thread may read it meanwhile.
        unsafe { std::env::set_var("GLINT_RECENT_TEST", r"D:\Data") };
        let expanded = expand_vars_os(std::ffi::OsStr::new(r"%GLINT_RECENT_TEST%\a.txt"));
        assert_eq!(expanded, r"D:\Data\a.txt");
        assert!(!reachable(Path::new(r"\\server\share\a.txt")));
        assert!(reachable(Path::new(r"C:\Windows")));
    }

    #[test]
    #[ignore = "reads this account's Recent Items"]
    fn lists_this_accounts_recent_items() {
        let items = crate::shell::in_sta(|| imp::items(&shortcuts())).unwrap();
        for item in items.iter().take(10) {
            println!("{} {} {:?}", item.modified, item.dir, item.path);
        }
        assert!(
            items
                .iter()
                .all(|i| i.path.as_ref().is_some_and(|p| Path::new(p).exists()))
        );
    }
}
