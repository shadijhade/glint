//! Keys as they stand in a menu: `Ctrl+Shift+Z`.
//!
//! A plugin gives some to the buttons of its pages, and a person to Glint's commands ([`shortcuts`](crate::shortcuts)).

use serde::{Deserialize, Serialize, Serializer};
use std::fmt;

/// A key, and those that are held with it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct Keys {
    /// Whether Ctrl is held.
    pub ctrl: bool,
    /// Whether Alt is held.
    pub alt: bool,
    /// Whether Shift is held.
    pub shift: bool,
    /// The key itself, in lower case: `z`, `delete` or `f2`.
    pub key: String,
}

impl Keys {
    /// `key` alone.
    fn alone(key: String) -> Self {
        Self {
            ctrl: false,
            alt: false,
            shift: false,
            key,
        }
    }

    /// Those of a binding: `ctrl-shift-z`, or `ctrl--` for the minus key.
    #[must_use]
    pub fn of_stroke(stroke: &str) -> Self {
        let mut keys = Self::alone(String::new());
        let mut rest = stroke;
        while let Some((held, after)) = rest.split_once('-').filter(|(_, after)| !after.is_empty()) {
            match held {
                "ctrl" => keys.ctrl = true,
                "alt" => keys.alt = true,
                "shift" => keys.shift = true,
                _ => break,
            }
            rest = after;
        }
        keys.key = rest.to_lowercase();
        keys
    }

    /// As a binding is written ([`of_stroke`](Self::of_stroke)).
    #[must_use]
    pub fn stroke(&self) -> String {
        let mut stroke = String::new();
        for (is_held, name) in [(self.ctrl, "ctrl-"), (self.alt, "alt-"), (self.shift, "shift-")] {
            if is_held {
                stroke.push_str(name);
            }
        }
        stroke.push_str(&self.key);
        stroke
    }
}

impl TryFrom<String> for Keys {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let written: String = text.split_whitespace().collect();
        // The plus can be the key itself, as in "Ctrl++".
        let (held, key) = match written.strip_suffix("++") {
            Some(held) => (Some(held), "+"),
            None => match written.rsplit_once('+') {
                Some((held, key)) => (Some(held), key),
                None => (None, written.as_str()),
            },
        };
        let mut keys = Self::alone(key.to_lowercase());
        for held in held.into_iter().flat_map(|held| held.split('+')) {
            let held = match held.to_lowercase().as_str() {
                "ctrl" => &mut keys.ctrl,
                "alt" => &mut keys.alt,
                "shift" => &mut keys.shift,
                _ => {
                    return Err(format!(
                        "`{text}` has another key than Ctrl, Alt and Shift before the last"
                    ));
                }
            };
            *held = true;
        }
        // A letter by itself is typed into a field.
        let is_typed = keys.key.chars().count() == 1 && !keys.ctrl && !keys.alt;
        if keys.key.is_empty() || is_typed || matches!(keys.key.as_str(), "ctrl" | "alt" | "shift") {
            return Err(format!("`{text}` are no keys for a button: \"Ctrl+Z\" would be some"));
        }
        Ok(keys)
    }
}

/// As they stand in a menu.
impl fmt::Display for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (is_held, name) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift")] {
            if is_held {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(&name_of(&self.key))
    }
}

impl Serialize for Keys {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

/// A key's name as the keyboard has it: `Delete` for `delete`, `PageUp` for `pageup`, `Z` for `z`.
#[must_use]
pub fn name_of(key: &str) -> String {
    match key {
        "pageup" => "PageUp".to_owned(),
        "pagedown" => "PageDown".to_owned(),
        _ => {
            let mut chars = key.chars();
            let Some(first) = chars.next() else {
                return String::new();
            };
            // There is no capital ß on the key, and two letters S would be another name.
            let capital = first.to_uppercase();
            if capital.len() == 1 {
                capital.chain(chars).collect()
            } else {
                key.to_owned()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_as_they_stand_in_a_menu() {
        let read = |text: &str| Keys::try_from(text.to_owned());
        for text in [
            "Ctrl+Z",
            "Ctrl+Shift+Z",
            "Alt+Enter",
            "Delete",
            "F2",
            "Shift+F10",
            "Ctrl++",
            "Ctrl+-",
            "Alt+PageUp",
            "Ctrl+Shift+ß",
            "Ctrl+Ü",
        ] {
            assert_eq!(read(text).map(|keys| keys.to_string()), Ok(text.to_owned()));
        }
        for (typed, meant) in [("shift + ctrl + z", "Ctrl+Shift+Z"), ("ctrl + +", "Ctrl++")] {
            assert_eq!(read(typed).map(|keys| keys.to_string()), Ok(meant.to_owned()));
        }
        for none in ["", "Z", "Shift+Z", "+", "++", "Ctrl", "Ctrl+", "Win+Z", "Ctrl+K+S"] {
            assert!(read(none).is_err(), "{none}");
        }
    }

    #[test]
    fn keys_are_written_as_a_binding_is() {
        for (stroke, shown) in [
            ("ctrl-shift-z", "Ctrl+Shift+Z"),
            ("ctrl--", "Ctrl+-"),
            ("ctrl-shift--", "Ctrl+Shift+-"),
            ("ctrl-+", "Ctrl++"),
            ("alt-left", "Alt+Left"),
            ("f5", "F5"),
            ("space", "Space"),
        ] {
            let keys = Keys::of_stroke(stroke);
            assert_eq!((keys.to_string().as_str(), keys.stroke().as_str()), (shown, stroke));
        }
    }
}
