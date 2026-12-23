//! The keys that press a button of a page, as in `Ctrl+Shift+Z`.

use serde::Deserialize;
use std::fmt;

/// A key, and those that are held with it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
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

impl TryFrom<String> for Keys {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let mut keys = Self {
            ctrl: false,
            alt: false,
            shift: false,
            key: String::new(),
        };
        let mut parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let key = parts.pop().unwrap_or_default().to_lowercase();
        for part in parts {
            let held = match part.to_lowercase().as_str() {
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
        let is_typed = key.chars().count() == 1 && !keys.ctrl && !keys.alt;
        if key.is_empty() || is_typed || matches!(key.as_str(), "ctrl" | "alt" | "shift") {
            return Err(format!("`{text}` are no keys for a button: \"Ctrl+Z\" would be some"));
        }
        keys.key = key;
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
        let mut chars = self.key.chars();
        let first = chars.next().into_iter().flat_map(char::to_uppercase);
        write!(f, "{}{}", first.collect::<String>(), chars.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_as_they_stand_in_a_menu() {
        let read = |text: &str| Keys::try_from(text.to_owned());
        for text in ["Ctrl+Z", "Ctrl+Shift+Z", "Alt+Enter", "Delete", "F2", "Shift+F10"] {
            assert_eq!(read(text).map(|keys| keys.to_string()), Ok(text.to_owned()));
        }
        assert_eq!(
            read("shift + ctrl + z").map(|keys| keys.to_string()),
            Ok("Ctrl+Shift+Z".to_owned())
        );
        for none in ["", "Z", "Shift+Z", "Ctrl", "Ctrl+", "Win+Z", "Ctrl+K+S"] {
            assert!(read(none).is_err(), "{none}");
        }
    }
}
