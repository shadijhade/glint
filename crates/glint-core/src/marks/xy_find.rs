//! XYplorer's program folder, and reading its `tag.dat`. XYplorer's files are never written, moved or locked: they are
//! opened with sharing that lets XYplorer write, read whole and closed.

use std::io::Read;
use std::path::{Path, PathBuf};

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
pub(crate) fn read_shared(path: &Path, cap: usize) -> std::io::Result<Vec<u8>> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE.
        options.share_mode(7);
    }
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
#[cfg(windows)]
fn programs() -> Vec<PathBuf> {
    use windows::Win32::Foundation::{ERROR_NO_MORE_ITEMS, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegCloseKey,
        RegEnumKeyExW, RegGetValueW, RegOpenKeyExW,
    };
    use windows::core::{HSTRING, PWSTR};

    /// A string value (environment variables filled in) of `key` under `root`; the key's own when `name` is empty.
    fn string(root: HKEY, key: &str, name: &str) -> Option<String> {
        let (key, name) = (HSTRING::from(key), HSTRING::from(name));
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        // SAFETY: `buf` holds `size` bytes; the call writes at most that many and says how many it wrote.
        let got = unsafe {
            RegGetValueW(
                root,
                &key,
                &name,
                RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ,
                None,
                Some(buf.as_mut_ptr().cast()),
                Some(&mut size),
            )
        };
        if got != ERROR_SUCCESS {
            return None;
        }
        let units = buf.get(..(size as usize / 2))?;
        let text = String::from_utf16_lossy(&units[..units.iter().position(|&u| u == 0).unwrap_or(units.len())]);
        Some(text).filter(|t| !t.trim().is_empty())
    }

    /// The names of `key`'s subkeys (at most 2,000).
    fn subkeys(root: HKEY, key: &str) -> Vec<String> {
        let mut opened = HKEY::default();
        // SAFETY: `opened` is a valid out-parameter; it is closed below.
        if unsafe { RegOpenKeyExW(root, &HSTRING::from(key), None, KEY_READ, &mut opened) } != ERROR_SUCCESS {
            return Vec::new();
        }
        let mut names = Vec::new();
        for i in 0..2000 {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            // SAFETY: `buf` holds `len` units; the call writes at most that many.
            let got = unsafe {
                RegEnumKeyExW(
                    opened,
                    i,
                    Some(PWSTR(buf.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if got == ERROR_NO_MORE_ITEMS {
                break;
            }
            if got == ERROR_SUCCESS {
                names.push(String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]));
            }
        }
        // SAFETY: `opened` was opened above and is closed once.
        let _ = unsafe { RegCloseKey(opened) };
        names
    }

    /// A program path as a registry holds it: quoted, with arguments or an icon number after it.
    fn exe_folder(value: &str) -> Option<PathBuf> {
        let v = value.trim();
        let v = match v.strip_prefix('"') {
            Some(rest) => rest.split('"').next().unwrap_or(""),
            None => v.split(',').next().unwrap_or(""),
        };
        Path::new(v.trim()).parent().map(Path::to_path_buf)
    }

    let mut found: Vec<PathBuf> = Vec::new();
    let paths = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\XYplorer.exe";
    let paths32 = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths\XYplorer.exe";
    let uninstall = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
    let uninstall32 = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for key in [paths, paths32] {
            found.extend(string(root, key, "").and_then(|v| exe_folder(&v)));
        }
        for base in [uninstall, uninstall32] {
            for sub in subkeys(root, base) {
                let key = format!(r"{base}\{sub}");
                let named = string(root, &key, "DisplayName").is_some_and(|n| n.to_lowercase().starts_with("xyplorer"));
                if !named {
                    continue;
                }
                found.extend(string(root, &key, "InstallLocation").map(PathBuf::from));
                found.extend(string(root, &key, "DisplayIcon").and_then(|v| exe_folder(&v)));
            }
        }
    }
    let mut seen: Vec<String> = Vec::new();
    found.retain(|p| {
        let key = p.to_string_lossy().to_lowercase();
        let new = !seen.contains(&key) && p.join("XYplorer.exe").is_file();
        seen.push(key);
        new
    });
    found
}

#[cfg(not(windows))]
fn programs() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!(
            "{}/../../tests/fixtures/marks/{name}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap_or_default()
    }

    /// A folder of the test's own, empty.
    fn folder() -> PathBuf {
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

    fn put(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
        let p = name.split('/').fold(dir.to_path_buf(), |p, part| p.join(part));
        let _ = std::fs::create_dir_all(p.parent().unwrap_or(dir));
        std::fs::write(&p, bytes).unwrap();
        p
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
    fn a_portable_copys_folder_is_xyplorers_own() {
        let dir = folder();
        let tag = put(&dir, "app/Data/tag.dat", &fixture("v5-storage2.dat"));
        put(&dir, "app/XYplorer.exe", b"MZ");
        assert_eq!(base_of(&tag), Some(dir.join("app")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
