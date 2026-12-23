//! The keys that a tile's rename box refuses.

use crate::components::file_list::INVALID_NAME_CHARS;
use crate::kit::prelude::Keystroke;

/// Whether the rename box refuses this key: a character no Windows name can hold (`\ / : * ? " < > |`; with
/// Ctrl it is a shortcut, not a character).
pub(super) fn refuses_in_name(keystroke: &Keystroke) -> bool {
    let mut chars = keystroke.key_char.as_deref().unwrap_or("").chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => INVALID_NAME_CHARS.contains(&c) && !keystroke.modifiers.control,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(text: &'static str) -> Keystroke {
        Keystroke::parse(text).expect("a keystroke written in the tests")
    }

    #[test]
    fn the_rename_box_refuses_what_no_name_can_hold() {
        for refused in ["?", "*", "<", ">", "|", "\\", "/", ":", "\""] {
            let mut stroke = key(refused);
            if stroke.key_char.is_none() && refused.len() == 1 {
                stroke.key_char = Some(refused.to_string());
            }
            assert!(refuses_in_name(&stroke), "{refused}");
        }
        for allowed in ["a", "enter", "escape", "left", "ctrl-a", "shift-a"] {
            assert!(!refuses_in_name(&key(allowed)), "{allowed}");
        }
        // With Ctrl it is a shortcut (Ctrl+/ is not a typed slash).
        let mut shortcut = key("ctrl-/");
        shortcut.key_char = Some("/".to_string());
        assert!(!refuses_in_name(&shortcut));
    }
}
