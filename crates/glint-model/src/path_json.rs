//! Paths in Glint's JSON files. A path is a string when it is valid Unicode, and `{"wide": [units]}` when it holds
//! an unpaired surrogate, which Windows allows in a name and JSON text can't hold. A map key must be text, so a path
//! used as a key is its text, or `wide:` followed by its UTF-16 units in hex.
//!
//! `#[serde(with = "glint_model::path_json")]` gives a `PathBuf` or `OsString` field the value form.

use serde::de::{Error as _, IgnoredAny, MapAccess, Visitor};
use serde::ser::SerializeMap as _;
use serde::{Deserializer, Serializer};
use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::os::windows::ffi::{OsStrExt as _, OsStringExt as _};

/// The field of the object that holds a path's UTF-16 units.
pub(crate) const WIDE: &str = "wide";

/// The start of a map key that holds a path's UTF-16 units in hex.
const KEY_PREFIX: &str = "wide:";

/// The digits of a unit in a map key.
const HEX_DIGITS: [char; 16] = [
    '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
];

/// Writes `path` as its text, or as `{"wide": [units]}` when it isn't valid Unicode.
///
/// # Errors
///
/// When the serializer fails.
pub fn serialize<P, S>(path: &P, serializer: S) -> Result<S::Ok, S::Error>
where
    P: AsRef<OsStr> + ?Sized,
    S: Serializer,
{
    let path = path.as_ref();
    if let Some(text) = path.to_str() {
        return serializer.serialize_str(text);
    }
    let units: Vec<u16> = path.encode_wide().collect();
    let mut object = serializer.serialize_map(Some(1))?;
    object.serialize_entry(WIDE, &units)?;
    object.end()
}

/// Reads a path in either form [`serialize`] writes.
///
/// # Errors
///
/// When the value is neither a string nor an object with a `wide` list of UTF-16 units.
pub fn deserialize<'de, D, P>(deserializer: D) -> Result<P, D::Error>
where
    D: Deserializer<'de>,
    P: From<OsString>,
{
    deserializer.deserialize_any(PathVisitor).map(P::from)
}

/// Reads a path from a string or from an object with its UTF-16 units.
struct PathVisitor;

impl<'de> Visitor<'de> for PathVisitor {
    type Value = OsString;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(r#"a path as a string, or {"wide": [UTF-16 units]}"#)
    }

    fn visit_str<E: serde::de::Error>(self, text: &str) -> Result<OsString, E> {
        Ok(text.into())
    }

    fn visit_string<E: serde::de::Error>(self, text: String) -> Result<OsString, E> {
        Ok(text.into())
    }

    fn visit_map<A: MapAccess<'de>>(self, mut object: A) -> Result<OsString, A::Error> {
        let mut units: Option<Vec<u16>> = None;
        while let Some(field) = object.next_key::<String>()? {
            if field == WIDE {
                units = Some(object.next_value()?);
            } else {
                object.next_value::<IgnoredAny>()?;
            }
        }
        units
            .map(|units| OsString::from_wide(&units))
            .ok_or_else(|| A::Error::missing_field(WIDE))
    }
}

/// `path` as a map key. Text that is valid Unicode and doesn't start with `wide:` is the key itself. Anything else is
/// `wide:` followed by its UTF-16 units, four lowercase hex digits each, so that [`from_key`] reads every key back.
#[must_use]
pub fn to_key(path: &OsStr) -> Cow<'_, str> {
    match path.to_str() {
        Some(text) if !text.starts_with(KEY_PREFIX) => Cow::Borrowed(text),
        _ => {
            let mut key = String::from(KEY_PREFIX);
            for unit in path.encode_wide() {
                for shift in [12, 8, 4, 0] {
                    key.push(HEX_DIGITS[usize::from((unit >> shift) & 0xF)]);
                }
            }
            Cow::Owned(key)
        }
    }
}

/// Whether a path that isn't valid Unicode can be in `json`, as a value or as a key: its text isn't there then.
pub(crate) fn can_be_in(json: &str) -> bool {
    json.contains(&format!(r#""{WIDE}":["#)) || json.contains(&format!(r#""{KEY_PREFIX}"#))
}

/// The path a map key from [`to_key`] names. A key that starts with `wide:` but has no hex units after it is text.
#[must_use]
pub fn from_key(key: &str) -> OsString {
    match key.strip_prefix(KEY_PREFIX).and_then(units_from_hex) {
        Some(units) => OsString::from_wide(&units),
        None => key.into(),
    }
}

/// The UTF-16 units of `hex`, four hex digits each, or `None` when it isn't such a list.
fn units_from_hex(hex: &str) -> Option<Vec<u16>> {
    let (units, []) = hex.as_bytes().as_chunks::<4>() else {
        return None;
    };
    if units.is_empty() || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    units
        .iter()
        .map(|digits| u16::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde::{Deserialize, Serialize};
    use serde_json::json;
    use std::path::PathBuf;

    /// A path field written through the helper.
    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Saved {
        #[serde(with = "crate::path_json")]
        folder: PathBuf,
    }

    fn wide(units: &[u16]) -> OsString {
        OsString::from_wide(units)
    }

    /// `C:\a` followed by an unpaired high surrogate and `b`.
    fn lone_surrogate() -> OsString {
        wide(&[0x43, 0x3A, 0x5C, 0x61, 0xD800, 0x62])
    }

    #[test]
    fn a_path_is_its_text_when_it_is_valid_unicode() {
        let saved = Saved {
            folder: PathBuf::from(r"C:\Users\Dö\公司"),
        };
        let value = serde_json::to_value(&saved).unwrap();
        assert_eq!(value, json!({ "folder": r"C:\Users\Dö\公司" }));
        assert_eq!(serde_json::from_value::<Saved>(value).unwrap(), saved);
    }

    #[test]
    fn a_path_with_an_unpaired_surrogate_keeps_its_units() {
        let saved = Saved {
            folder: lone_surrogate().into(),
        };
        let value = serde_json::to_value(&saved).unwrap();
        assert_eq!(
            value,
            json!({ "folder": { "wide": [0x43, 0x3A, 0x5C, 0x61, 0xD800, 0x62] } })
        );
        assert_eq!(serde_json::from_value::<Saved>(value).unwrap(), saved);
    }

    #[test]
    fn other_values_are_errors() {
        for value in [
            json!({ "folder": 7 }),
            json!({ "folder": null }),
            json!({ "folder": {} }),
            json!({ "folder": { "wide": "C:" } }),
            json!({ "folder": { "wide": [65_536] } }),
        ] {
            assert!(serde_json::from_value::<Saved>(value.clone()).is_err(), "{value}");
        }
        let extra = json!({ "folder": { "wide": [0x43], "more": true } });
        assert_eq!(
            serde_json::from_value::<Saved>(extra).unwrap().folder,
            PathBuf::from("C")
        );
    }

    #[test]
    fn a_key_is_its_text_or_its_units_in_hex() {
        assert_eq!(to_key(OsStr::new(r"C:\Users")), r"C:\Users");
        assert!(matches!(to_key(OsStr::new("D:\\")), Cow::Borrowed(_)));
        assert_eq!(to_key(&lone_surrogate()), "wide:0043003a005c0061d8000062");
        assert_eq!(from_key("wide:0043003a005c0061d8000062"), lone_surrogate());
        assert_eq!(from_key("wide:0043003A005C0061D8000062"), lone_surrogate());
    }

    #[test]
    fn text_that_starts_like_a_wide_key_is_written_in_hex() {
        let text = OsStr::new("wide:x");
        assert_eq!(to_key(text), "wide:0077006900640065003a0078");
        assert_eq!(from_key(&to_key(text)), text);
        for not_hex in ["wide:", "wide:abc", "wide:00zz", "wide:+041", "wide: 041", "WIDE:0041"] {
            assert_eq!(from_key(not_hex), OsStr::new(not_hex), "{not_hex}");
        }
    }

    proptest! {
        #[test]
        fn any_path_comes_back_from_json_and_from_a_key(units in prop::collection::vec(any::<u16>(), 0..24)) {
            let path = wide(&units);
            let saved = Saved { folder: path.clone().into() };
            let value = serde_json::to_value(&saved).unwrap();
            prop_assert_eq!(value["folder"].is_string(), path.to_str().is_some());
            prop_assert_eq!(serde_json::from_value::<Saved>(value).unwrap(), saved);
            prop_assert_eq!(from_key(&to_key(&path)), path);
        }
    }
}
