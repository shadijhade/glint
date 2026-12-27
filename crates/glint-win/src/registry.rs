//! Keys and values under `HKEY_CURRENT_USER`, each key named by its path there, and values read under any root key.
//!
//! A call that changes the registry fails with an `io::Error`, so that callers can tell a missing key by its kind.

use std::io;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, REG_VALUE_TYPE, RRF_NOEXPAND, RRF_RT_ANY,
    RegGetValueW, RegQueryInfoKeyW,
};
use windows::core::HSTRING;
use windows_registry::{CURRENT_USER, Key, Type};

/// A value as stored: its type and bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    /// Its type, such as `REG_SZ`.
    pub kind: REG_VALUE_TYPE,
    /// Its bytes.
    pub data: Vec<u8>,
}

impl Value {
    /// A string, as [`get`] reads one.
    #[must_use]
    pub fn string(text: &str) -> Self {
        Self {
            kind: REG_SZ,
            data: text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect(),
        }
    }

    /// The text of a string, up to its first NUL.
    #[must_use]
    #[expect(
        clippy::disallowed_methods,
        reason = "a text value, as `set_string` writes it, and one that may be a path is read whole from `data`"
    )]
    pub fn text(&self) -> String {
        let (units, _) = self.data.as_chunks::<2>();
        let units: Vec<u16> = units.iter().map(|b| u16::from_le_bytes(*b)).collect();
        let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
        String::from_utf16_lossy(&units[..end])
    }
}

/// Missing is fine for deleting.
///
/// # Errors
///
/// When `result` is an error other than the key or value being missing.
fn gone(result: windows::core::Result<()>) -> io::Result<()> {
    match result {
        Err(e) if e.code() != ERROR_FILE_NOT_FOUND.to_hresult() => Err(e.into()),
        _ => Ok(()),
    }
}

/// Opens the registry key `path` with `access` only.
///
/// # Errors
///
/// When the key can't be opened.
fn open(path: &str, access: u32) -> windows::core::Result<Key> {
    CURRENT_USER.options().access(access).open(path)
}

/// Whether the key `path` is there to read.
#[must_use]
pub fn exists(path: &str) -> bool {
    open(path, KEY_QUERY_VALUE.0).is_ok()
}

/// The value as stored, except that string data always ends in a NUL: `RegGetValueW` adds one where the
/// stored value has none, which `set` needs to write it back.
#[must_use]
pub fn get(path: &str, name: &str) -> Option<Value> {
    let (path, name) = (HSTRING::from(path), HSTRING::from(name));
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let flags = RRF_RT_ANY | RRF_NOEXPAND;
    // SAFETY: `path` and `name` are NUL-terminated `HSTRING`s that outlive the call; with no data buffer it
    // only writes the type and the size, into two locals.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &path,
            &name,
            flags,
            Some(&raw mut kind),
            None,
            Some(&raw mut size),
        )
    }
    .ok()
    .ok()?;
    let mut data = vec![0u8; size as usize];
    // SAFETY: as above, and `data` is `size` bytes long, as `size` tells the call.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &path,
            &name,
            flags,
            Some(&raw mut kind),
            Some(data.as_mut_ptr().cast()),
            Some(&raw mut size),
        )
    }
    .ok()
    .ok()?;
    data.truncate(size as usize);
    Some(Value { kind, data })
}

/// The value `name` of the key `path` under `root`, with the environment variables in its strings filled in. A string
/// ends at its first NUL, since filling it in can leave bytes after that.
#[must_use]
pub fn get_expanded(root: &Key, path: &str, name: &str) -> Option<Value> {
    let key = root.options().access(KEY_QUERY_VALUE.0).open(path).ok()?;
    let name = HSTRING::from(name);
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    // SAFETY: `key` is open and the value's name is a NUL-terminated `HSTRING`, both outliving the call; with no data
    // buffer the call only writes the type and the size, into two locals.
    if unsafe {
        RegGetValueW(
            HKEY(key.as_raw()),
            None,
            &name,
            RRF_RT_ANY,
            Some(&raw mut kind),
            None,
            Some(&raw mut size),
        )
    } != ERROR_SUCCESS
    {
        return None;
    }
    for _ in 0..3 {
        let mut data = vec![0u8; size as usize + 2];
        size = u32::try_from(data.len()).unwrap_or(u32::MAX);
        // SAFETY: as above, and the data pointer goes with `size`, set to the buffer's own length just before.
        match unsafe {
            RegGetValueW(
                HKEY(key.as_raw()),
                None,
                &name,
                RRF_RT_ANY,
                Some(&raw mut kind),
                Some(data.as_mut_ptr().cast()),
                Some(&raw mut size),
            )
        } {
            ERROR_SUCCESS => {
                data.truncate(size as usize);
                return Some(Value { kind, data });
            }
            ERROR_MORE_DATA => {}
            _ => return None,
        }
    }
    None
}

/// The value `name` of the key `path` as text, up to its first NUL.
#[must_use]
pub fn get_string(path: &str, name: &str) -> Option<String> {
    get(path, name).map(|value| value.text())
}

/// Opens the key to write values, making it (and any above it) if needed.
///
/// # Errors
///
/// When the key can't be created or opened.
pub fn create(path: &str) -> io::Result<Key> {
    Ok(CURRENT_USER.options().access(KEY_SET_VALUE.0).create().open(path)?)
}

/// Writes the registry value `name` of the key `path`.
///
/// # Errors
///
/// When the key can't be created or the value can't be written.
pub fn set(path: &str, name: &str, value: &Value) -> io::Result<()> {
    Ok(create(path)?.set_bytes(name, Type::from(value.kind.0), &value.data)?)
}

/// Writes a string value.
///
/// # Errors
///
/// When the key can't be created or the value can't be written.
pub fn set_string(path: &str, name: &str, text: &str) -> io::Result<()> {
    Ok(create(path)?.set_string(name, text)?)
}

/// Writes a string value. The key and those above it that aren't there yet are made as ones that Windows drops when the
/// user signs out. Nothing that lasts can be made under them.
///
/// # Errors
///
/// When the key can't be created or the value can't be written.
pub fn set_passing_string(path: &str, name: &str, text: &str) -> io::Result<()> {
    let mut options = CURRENT_USER.options();
    let key = options.access(KEY_SET_VALUE.0).create().volatile().open(path)?;
    Ok(key.set_string(name, text)?)
}

/// Deletes a registry value; one that isn't there is fine.
///
/// # Errors
///
/// When the value can't be deleted.
pub fn delete_value(path: &str, name: &str) -> io::Result<()> {
    match open(path, KEY_SET_VALUE.0) {
        Ok(key) => gone(key.remove_value(name)),
        Err(e) => gone(Err(e)),
    }
}

/// Deletes a registry key and everything under it.
///
/// # Errors
///
/// When the key can't be deleted.
pub fn delete_tree(path: &str) -> io::Result<()> {
    gone(CURRENT_USER.remove_tree(path))
}

/// Deletes the key if it has no subkeys and no values (a default value counts).
///
/// # Errors
///
/// When the key can't be opened, read or deleted.
pub fn delete_if_empty(path: &str) -> io::Result<()> {
    let key = match open(path, KEY_QUERY_VALUE.0) {
        Ok(key) => key,
        Err(e) if io::Error::from(e.clone()).kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };
    let (mut subkeys, mut values) = (0u32, 0u32);
    // SAFETY: `key` is open (it drops below); the two counts are locals the call writes.
    unsafe {
        RegQueryInfoKeyW(
            HKEY(key.as_raw()),
            None,
            None,
            None,
            Some(&raw mut subkeys),
            None,
            None,
            Some(&raw mut values),
            None,
            None,
            None,
            None,
        )
    }
    .ok()?;
    drop(key);
    if subkeys == 0 && values == 0 {
        delete_tree(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{REG_EXPAND_SZ, REG_SZ};

    #[test]
    fn a_value_is_written_read_and_deleted_with_its_empty_key() {
        // Not under glint-core's Software\GlintTests, which its tests delete when the last of them ends.
        let key = format!(r"Software\GlintWinTests\registry-{}", std::process::id());
        let inner = format!(r"{key}\inner");
        set_string(&inner, "name", "text").expect("a value written");
        assert!(exists(&inner));
        assert_eq!(get_string(&inner, "name").as_deref(), Some("text"));
        let value = get(&inner, "name").expect("the value as stored");
        assert_eq!(value.data.len(), "text\0".len() * 2, "with its closing NUL");
        delete_if_empty(&key).expect("a key with a subkey is kept");
        assert!(exists(&key));
        delete_value(&inner, "name").expect("the value deleted");
        delete_value(&inner, "name").expect("a value that isn't there is fine");
        assert_eq!(get(&inner, "name"), None);
        delete_if_empty(&inner).expect("an empty key deleted");
        assert!(!exists(&inner));
        delete_tree(&key).expect("the test key deleted");
        delete_tree(&key).expect("a key that isn't there is fine");
        assert!(!exists(&key));
        delete_if_empty(r"Software\GlintWinTests").expect("the parent deleted when no other test uses it");
    }

    #[test]
    fn nothing_that_lasts_can_be_made_under_a_passing_key() {
        // Not under Software\GlintWinTests, which the test above deletes whole once it looks empty.
        let key = format!(r"Software\GlintWinTests-passing-{}", std::process::id());
        create(&key).expect("a key that lasts");
        let passing = format!(r"{key}\passing\command");
        set_passing_string(&passing, "", "text").expect("a value written");
        let read = get_string(&passing, "");
        let lasting = create(&format!(r"{key}\passing\lasting"));
        let beside = create(&format!(r"{key}\beside"));
        delete_tree(&key).expect("the test key deleted");
        assert_eq!(read.as_deref(), Some("text"));
        assert!(lasting.is_err(), "which tells that the key above it goes");
        assert!(beside.is_ok(), "the key above that one stays as it is");
    }

    /// `text` as the registry stores a string: UTF-16 with a closing NUL, in little-endian bytes.
    fn stored(text: &str) -> Vec<u8> {
        text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn a_value_read_under_any_root_has_its_variables_filled_in() {
        // Not under Software\GlintWinTests, which the test above deletes whole once it looks empty.
        let key = format!(r"Software\GlintWinTests-expanded-{}", std::process::id());
        let unexpanded = Value {
            kind: REG_EXPAND_SZ,
            data: stored(r"%SystemRoot%\Glint"),
        };
        set(&key, "path", &unexpanded).expect("a value written");
        let expanded = get_expanded(CURRENT_USER, &key, "path");
        let missing = get_expanded(CURRENT_USER, &key, "missing");
        delete_tree(&key).expect("the test key deleted");
        let expanded = expanded.expect("the value, filled in");
        let windows = std::env::var("SystemRoot").expect("SystemRoot is set");
        assert_eq!(expanded.kind, REG_SZ);
        assert!(
            expanded.data.starts_with(&stored(&format!(r"{windows}\Glint"))),
            "{expanded:?}"
        );
        assert_eq!(missing, None);
    }
}
