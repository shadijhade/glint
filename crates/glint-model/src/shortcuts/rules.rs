//! Which keys a person can give a command, and which of them a text box needs for itself.

use crate::keys::Keys;

/// Why a command can't have some keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A letter, a digit or a sign with neither Ctrl nor Alt: typed in the files, it finds one by its name.
    Typed,
    /// An arrow, Home, End or a page key without Alt: they move through the files.
    Moves,
    /// Glint has them for going around with the keyboard: Escape, Shift+Tab, Ctrl+Space, and Alt+Shift with the up or the
    /// down arrow, which move a row of the sidebar.
    Glints,
    /// Windows has them for itself, and they don't come to the window or do something else there too.
    Windows,
    /// They edit text or move through it, and the command is for a part of the window with a text box.
    Edits,
}

/// Why no command at all can have `keys`.
pub(super) fn refused(keys: &Keys) -> Option<Refusal> {
    let Keys { ctrl, alt, shift, .. } = *keys;
    let is_held = ctrl || alt;
    match keys.key.as_str() {
        "escape" if is_held => Some(Refusal::Windows),
        "escape" => Some(Refusal::Glints),
        "tab" if alt => Some(Refusal::Windows),
        "tab" if shift && !ctrl => Some(Refusal::Glints),
        "f4" | "space" if alt && !ctrl => Some(Refusal::Windows),
        "delete" if ctrl && alt => Some(Refusal::Windows),
        "space" if ctrl && !alt => Some(Refusal::Glints),
        "up" | "down" if alt && shift && !ctrl => Some(Refusal::Glints),
        key if moves(key) && !alt => Some(Refusal::Moves),
        "space" if shift && !is_held => Some(Refusal::Typed),
        key if key.chars().count() == 1 && !is_held => Some(Refusal::Typed),
        _ => None,
    }
}

/// Whether a text box has `keys` for its text: they type, delete, copy or go through it, or they end it. The window
/// doesn't have them then, and the files can.
#[must_use]
pub fn is_for_text(keys: &Keys) -> bool {
    let key = keys.key.as_str();
    match (keys.ctrl, keys.alt) {
        (false, false) => !is_function_key(key),
        (true, false) => {
            moves(key)
                || matches!(key, "backspace" | "delete" | "z")
                || !keys.shift && matches!(key, "a" | "c" | "v" | "x" | "y" | "enter")
        }
        (false, true) => keys.shift && matches!(key, "left" | "right"),
        (true, true) => false,
    }
}

fn moves(key: &str) -> bool {
    matches!(
        key,
        "left" | "right" | "up" | "down" | "home" | "end" | "pageup" | "pagedown"
    )
}

/// F1 to F24, and the keys that some keyboards have for going back and forward.
fn is_function_key(key: &str) -> bool {
    let number = key.strip_prefix('f').and_then(|number| number.parse::<u8>().ok());
    number.is_some() || matches!(key, "back" | "forward")
}
