//! XYplorer's program folder, and reading its `tag.dat`. XYplorer's files are never written, moved or locked: they are
//! opened with sharing that lets XYplorer write, read whole and closed.

#![deny(clippy::indexing_slicing)]

use glint_model::paths::into_text;
use std::ffi::{OsStr, OsString};
use std::io::Read;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

/// XYplorer's own folder for storage modes 1 and 2: two folders above a portable copy's `Data\tag.dat`
/// when `XYplorer.exe` is there; else the one Windows knows it by; else None.
pub fn base_of(tag_dat: &Path) -> Option<PathBuf> {
    let portable = tag_dat
        .parent()
        .and_then(Path::parent)
        .filter(|p| p.join("XYplorer.exe").is_file());
    portable
        .map(Path::to_path_buf)
        .or_else(|| programs().into_iter().next())
}

/// A file read whole, at most `cap` bytes plus one (so the caller can tell it was more). Opened for reading with
/// every kind of sharing, so XYplorer can write while this reads; closed when it returns.
///
/// # Errors
///
/// When `path` can't be opened or read.
pub(crate) fn read_shared(path: &Path, cap: usize) -> std::io::Result<Vec<u8>> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut options = std::fs::OpenOptions::new();
    // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE.
    options.read(true).share_mode(7);
    let mut bytes = Vec::new();
    options.open(path)?.take(cap as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// When a file last changed, Unix ms (0 when it can't be told).
pub(crate) fn modified_ms(path: &Path) -> i64 {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// The folders where Windows says an `XYplorer.exe` is (App Paths and the uninstall entries), each with the
/// program in it. Registry reads only.
fn programs() -> Vec<PathBuf> {
    programs_in(&[CURRENT_USER, LOCAL_MACHINE])
}

/// `programs` from the keys under each of `roots`.
fn programs_in(roots: &[&Key]) -> Vec<PathBuf> {
    use glint_win::registry;
    use windows::Win32::System::Registry::{REG_EXPAND_SZ, REG_SZ};

    /// A string value (environment variables filled in) of `key` under `root`; the key's own when `name` is empty.
    /// Every unit is kept, as the value may be a path.
    fn string(root: &Key, key: &str, name: &str) -> Option<OsString> {
        let value =
            registry::get_expanded(root, key, name).filter(|value| [REG_SZ, REG_EXPAND_SZ].contains(&value.kind))?;
        let units: Vec<u16> = value
            .data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes(*b))
            .collect();
        let units = units.split(|&unit| unit == 0).next().unwrap_or_default();
        (!trim(units).is_empty()).then(|| OsString::from_wide(units))
    }

    /// `units` without the white space at either end.
    fn trim(units: &[u16]) -> &[u16] {
        let space = |unit: &u16| char::from_u32(u32::from(*unit)).is_some_and(char::is_whitespace);
        let start = units.iter().position(|unit| !space(unit)).unwrap_or(units.len());
        let end = units
            .iter()
            .rposition(|unit| !space(unit))
            .map_or(start, |last| last + 1);
        units.get(start..end).unwrap_or_default()
    }

    /// The names of `key`'s subkeys (at most 2,000).
    fn subkeys(root: &Key, key: &str) -> Vec<String> {
        root.open(key)
            .and_then(|opened| opened.keys().map(|names| names.take(2000).collect()))
            .unwrap_or_default()
    }

    /// A program path as a registry holds it: quoted, with arguments or an icon number after it.
    fn exe_folder(value: &OsStr) -> Option<PathBuf> {
        let (quote, comma) = (u16::from(b'"'), u16::from(b','));
        let units: Vec<u16> = value.encode_wide().collect();
        let units = trim(&units);
        let program = match units.split_first() {
            Some((&first, rest)) if first == quote => rest.split(|&unit| unit == quote).next(),
            _ => units.split(|&unit| unit == comma).next(),
        };
        let program = OsString::from_wide(trim(program.unwrap_or_default()));
        Path::new(&program).parent().map(Path::to_path_buf)
    }

    let mut found: Vec<PathBuf> = Vec::new();
    let paths = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\XYplorer.exe";
    let paths32 = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths\XYplorer.exe";
    let uninstall = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    let uninstall32 = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    for &root in roots {
        for key in [paths, paths32] {
            found.extend(string(root, key, "").and_then(|v| exe_folder(&v)));
        }
        for base in [uninstall, uninstall32] {
            for sub in subkeys(root, base) {
                let key = format!(r"{base}\{sub}");
                let named = string(root, &key, "DisplayName")
                    .is_some_and(|n| into_text(n).to_lowercase().starts_with("xyplorer"));
                if !named {
                    continue;
                }
                found.extend(string(root, &key, "InstallLocation").map(PathBuf::from));
                found.extend(string(root, &key, "DisplayIcon").and_then(|v| exe_folder(&v)));
            }
        }
    }
    let mut seen: Vec<OsString> = Vec::new();
    found.retain(|p| {
        let key = crate::fsx::lowercase(p.as_os_str());
        let new = !seen.contains(&key) && p.join("XYplorer.exe").is_file();
        seen.push(key);
        new
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marks::testing::{fixture, put};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// A folder of the test's own, empty.
    fn folder() -> PathBuf {
        // Process-wide, as tests run at once on threads of this process.
        static N: AtomicUsize = AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!(
            "glint-xyfind-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::create_dir_all(&d);
        d
    }

    #[test]
    fn reading_it_leaves_its_bytes_and_date_as_they_were() {
        let dir = folder();
        let tag = put(&dir, "XYplorer/tag.dat", &fixture("v5-storage0-bom-crlf.dat"));
        let (bytes, changed) = (std::fs::read(&tag).unwrap(), modified_ms(&tag));
        std::thread::sleep(std::time::Duration::from_millis(30));
        assert_eq!(read_shared(&tag, 1 << 20).unwrap(), bytes);
        assert_eq!((std::fs::read(&tag).unwrap(), modified_ms(&tag)), (bytes, changed));
        // Not held open: it can be removed at once.
        std::fs::remove_file(&tag).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_over_the_cap_is_read_one_byte_past_it_and_no_more() {
        let dir = folder();
        let big = put(&dir, "big.bin", &[b'x'; 5000]);
        assert_eq!(read_shared(&big, 1000).unwrap().len(), 1001);
        assert_eq!(read_shared(&big, 5000).unwrap().len(), 5000);
        assert!(read_shared(&dir.join("missing"), 10).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_program_folder_named_with_an_unpaired_surrogate_is_found_whole() {
        use glint_win::registry::{self, Value};
        use windows::Win32::System::Registry::REG_SZ;
        let dir = folder();
        let program = dir.join(crate::testing::name_with("XY", 0xD800, "plorer"));
        put(&program, "XYplorer.exe", b"MZ");
        let base = format!(r"Software\GlintXyFindTest-{}", std::process::id());
        let key = format!(r"{base}\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\XYplorer");
        registry::set_string(&key, "DisplayName", "XYplorer 27.10").unwrap();
        let data = program
            .as_os_str()
            .encode_wide()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        registry::set(&key, "InstallLocation", &Value { kind: REG_SZ, data }).unwrap();
        let found = CURRENT_USER.open(&base).map(|root| programs_in(&[&root]));
        registry::delete_tree(&base).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found.unwrap(), vec![program]);
    }

    #[test]
    fn a_portable_copys_folder_is_xyplorers_own() {
        let dir = folder();
        let tag = put(&dir, "app/Data/tag.dat", &fixture("v5-storage2.dat"));
        put(&dir, "app/XYplorer.exe", b"MZ");
        assert_eq!(base_of(&tag), Some(dir.join("app")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
