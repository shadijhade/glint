//! The registry, and the values the service reads there.

use super::{os_error, wide};
use crate::Names;
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY, REG_ROUTINE_FLAGS, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_MULTI_SZ, RRF_RT_REG_SZ, RegGetValueW,
};
use windows::core::PCWSTR;
use windows_registry::LOCAL_MACHINE;

/// An open HKLM key, closed when dropped.
pub(crate) struct Key(windows_registry::Key);

/// A registry status as a result.
///
/// # Errors
///
/// A `WIN32_ERROR` other than success, as its OS error.
fn reg(result: windows::Win32::Foundation::WIN32_ERROR) -> io::Result<()> {
    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(result.0.cast_signed()))
    }
}

impl Key {
    /// Opens (creating if needed) `HKLM\{path}`.
    ///
    /// # Errors
    ///
    /// Any error from Windows for creating or opening the key.
    pub(crate) fn create(path: &str, write: bool) -> io::Result<Key> {
        let mut options = LOCAL_MACHINE.options();
        options.read().create();
        if write {
            options.write();
        }
        options.open(path).map(Key).map_err(os_error)
    }

    /// Opens `HKLM\{path}` to read, without creating it.
    ///
    /// # Errors
    ///
    /// `NotFound` when there is no such key, and any other error from Windows for opening it.
    pub(crate) fn open(path: &str) -> io::Result<Key> {
        LOCAL_MACHINE.open(path).map(Key).map_err(os_error)
    }

    /// Reads a value of one of the types in `types`.
    ///
    /// # Errors
    ///
    /// `NotFound` when the key has no such value, and any other error from reading it.
    fn get(&self, name: &str, types: REG_ROUTINE_FLAGS) -> io::Result<Vec<u16>> {
        let name = wide(name);
        let read = |buf: Option<&mut [u16]>| {
            let mut len = buf
                .as_deref()
                .map_or(0, |buf| u32::try_from(size_of_val(buf)).unwrap_or(u32::MAX));
            let buf = buf.map(|buf| buf.as_mut_ptr().cast());
            // SAFETY: the key is open as long as `self`, and `name` ends in a NUL and outlives the call. `len` is the
            // buffer's size in bytes. Without a buffer, the call only writes the value's size to `len`.
            reg(unsafe {
                RegGetValueW(
                    HKEY(self.0.as_raw()),
                    None,
                    PCWSTR(name.as_ptr()),
                    types,
                    None,
                    buf,
                    Some(&raw mut len),
                )
            })
            .map(|()| len as usize)
        };
        let mut buf = vec![0u16; read(None)?.div_ceil(2)];
        let len = read(Some(&mut buf))?;
        buf.truncate(len / 2);
        Ok(buf)
    }

    /// A `REG_SZ` or `REG_EXPAND_SZ` value (expanded), up to its first NUL.
    ///
    /// # Errors
    ///
    /// `NotFound` when the key has no such value, and any other error from reading it, as `get` gives.
    fn units(&self, name: &str) -> io::Result<Vec<u16>> {
        let mut buf = self.get(name, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ)?;
        // Windows expands a value in place, which can leave characters of the original after the NUL.
        let end = buf.iter().position(|&unit| unit == 0).unwrap_or(buf.len());
        buf.truncate(end);
        Ok(buf)
    }

    /// A `REG_SZ` or `REG_EXPAND_SZ` value (expanded), as text.
    ///
    /// # Errors
    ///
    /// As `units`.
    #[expect(
        clippy::disallowed_methods,
        reason = "for values that are names or versions, as a path is read whole by `path`"
    )]
    pub(crate) fn string(&self, name: &str) -> io::Result<String> {
        self.units(name).map(|units| String::from_utf16_lossy(&units))
    }

    /// A `REG_SZ` or `REG_EXPAND_SZ` value (expanded) that is a path, with every unit of its names.
    ///
    /// # Errors
    ///
    /// As `units`.
    pub(crate) fn path(&self, name: &str) -> io::Result<PathBuf> {
        self.units(name).map(|units| PathBuf::from(OsString::from_wide(&units)))
    }

    /// A `REG_MULTI_SZ` value's strings.
    ///
    /// # Errors
    ///
    /// As `string`.
    #[expect(
        clippy::disallowed_methods,
        reason = "for values that list names, such as accounts' SIDs"
    )]
    pub(crate) fn strings(&self, name: &str) -> io::Result<Vec<String>> {
        let buf = self.get(name, RRF_RT_REG_MULTI_SZ)?;
        Ok(buf
            .split(|&u| u == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect())
    }

    /// A `REG_MULTI_SZ` value's strings, none when there is no such value.
    ///
    /// # Errors
    ///
    /// As `strings`, but for a value that isn't there.
    pub(crate) fn listed(&self, name: &str) -> io::Result<Vec<String>> {
        match self.strings(name) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            other => other,
        }
    }

    /// Sets a `REG_SZ` value.
    ///
    /// # Errors
    ///
    /// Any error from writing the value.
    pub(crate) fn set_string(&self, name: &str, value: &str) -> io::Result<()> {
        self.0.set_string(name, value).map_err(os_error)
    }

    /// Deletes a value; one that isn't there is fine. True if there was one.
    ///
    /// # Errors
    ///
    /// Any error from deleting the value other than that there is none.
    pub(crate) fn delete(&self, name: &str) -> io::Result<bool> {
        match self.0.remove_value(name).map_err(os_error) {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Sets a `REG_MULTI_SZ` value.
    ///
    /// # Errors
    ///
    /// Any error from writing the value.
    pub(crate) fn set_strings(&self, name: &str, values: &[String]) -> io::Result<()> {
        self.0.set_multi_string(name.to_owned(), values).map_err(os_error)
    }
}

/// Where the service under `names` keeps its snapshots and log, in LocalSystem's local app data. Only SYSTEM and
/// administrators can open it, because the snapshots list every file name on the drives.
///
/// # Errors
///
/// When LocalSystem's profile list can't be read.
pub(crate) fn data_dir(names: &Names) -> io::Result<PathBuf> {
    let profiles = Key::open(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\S-1-5-18")?;
    Ok(profiles
        .path("ProfileImagePath")?
        .join("AppData")
        .join("Local")
        .join(names.folder)
        .join("Index"))
}

/// Read from the registry, because `GetVersionEx` answers for compatibility and `ProductName` still says
/// "Windows 10" on Windows 11.
pub(crate) fn windows_version() -> String {
    let Ok(key) = Key::create(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", false) else {
        return "Windows".into();
    };
    let get = |name: &str| key.string(name).unwrap_or_default();
    let build = get("CurrentBuild");
    let release = if build.parse::<u32>().is_ok_and(|b| b >= 22000) {
        "11"
    } else {
        "10"
    };
    let product = get("ProductName");
    let edition = product
        .trim_start_matches("Windows 10 ")
        .trim_start_matches("Windows 11 ");
    format!("Windows {release} {edition} {} (build {build})", get("DisplayVersion"))
}

#[cfg(test)]
#[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use windows::Win32::System::Registry::{KEY_READ, KEY_WRITE, REG_PROCESS_APPKEY, RegLoadAppKeyW};
    use windows::core::HSTRING;

    /// The root of a hive loaded from a file in `dir`, so nothing is written to this PC's registry.
    fn app_hive(dir: &Path) -> Key {
        std::fs::create_dir_all(dir).unwrap();
        let file = wide(dir.join("hive"));
        let mut hive = HKEY::default();
        // SAFETY: `file` ends in a NUL and outlives the call, and `hive` is a local.
        reg(unsafe {
            RegLoadAppKeyW(
                PCWSTR(file.as_ptr()),
                &raw mut hive,
                (KEY_READ | KEY_WRITE).0,
                REG_PROCESS_APPKEY,
                None,
            )
        })
        .unwrap();
        // SAFETY: `RegLoadAppKeyW` just opened `hive`; nothing else owns or closes it.
        Key(unsafe { windows_registry::Key::from_raw(hive.0) })
    }

    #[test]
    fn writes_and_reads_registry_values() {
        let dir = std::env::temp_dir().join(format!("glint-index-registry-{}", std::process::id()));
        let key = app_hive(&dir);
        assert_eq!(key.string("Package").unwrap_err().kind(), io::ErrorKind::NotFound);
        assert!(!key.delete("Package").unwrap());
        for text in ["Glint.Tést_4cqh9yg7jc6m4", ""] {
            key.set_string("Package", text).unwrap();
            assert_eq!(key.string("Package").unwrap(), text);
        }
        for users in [
            vec![],
            vec!["S-1-5-18".to_string()],
            vec!["S-1-5-18".into(), "S-1-5-19".into()],
        ] {
            key.set_strings("Users", &users).unwrap();
            assert_eq!(key.strings("Users").unwrap(), users);
        }
        assert!(
            key.string("Users").is_err() && key.strings("Package").is_err(),
            "the wrong type"
        );
        key.0.set_expand_string("Profile", r"%SystemRoot%\config").unwrap();
        let expanded = format!(r"{}\config", std::env::var("SystemRoot").unwrap());
        assert_eq!(key.string("Profile").unwrap(), expanded);
        assert!(key.delete("Package").unwrap());
        assert!(key.string("Package").is_err());
        drop(key);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_path_keeps_every_unit_of_a_folder_named_with_an_unpaired_surrogate() {
        let dir = std::env::temp_dir().join(format!("glint-index-registry-path-{}", std::process::id()));
        let folder = dir.join(OsString::from_wide(&[0x0061, 0xD800, 0x0062]));
        std::fs::create_dir_all(&folder).unwrap();
        let key = app_hive(&dir);
        let units: Vec<u16> = folder.as_os_str().encode_wide().collect();
        key.0.set_hstring("Profile", &HSTRING::from_wide(&units)).unwrap();
        assert!(key.path("Profile").unwrap().is_dir());
        drop(key);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_the_system_profile() {
        for names in Names::ALL {
            let dir = data_dir(names).unwrap();
            let text = dir.to_string_lossy().to_lowercase();
            assert!(text.contains(r"system32\config\systemprofile"), "{}", dir.display());
            assert!(
                dir.ends_with(Path::new(names.folder).join("Index")),
                "{}",
                dir.display()
            );
        }
    }
}
