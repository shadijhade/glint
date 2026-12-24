//! What Paste would paste, in words.
//!
//! The words are plain functions of what is on the clipboard, so the bar and its tests read them the same way.

use crate::kit::prelude::*;
use crate::t;
use glint_model::aware::{Clip, ClipboardMode};
use glint_model::format::plural_sentence;
use glint_model::paths::base_name;

/// How many names Paste's tooltip lists before it says how many more there are.
const NAMES: usize = 3;

/// What Paste would do with what is on the clipboard: "Paste 3 files", "Move 1 file here", "Paste picture". None
/// when the clipboard holds nothing to say it for. The clipboard may hold folders too; "files" is said for both, as
/// Windows does, and without a number for those that another program has yet to hand over. Text is explained in the tooltip only: a button that says "Paste text" would shout at every copy.
#[must_use]
pub fn paste_words(clip: &Clip) -> Option<SharedString> {
    let (count, mode) = match clip {
        Clip::Files { count, mode, .. } => (count, mode),
        // For translators: files that were copied in Outlook or in a Remote Desktop window. How many isn't known.
        Clip::Promised => return Some(t!("Paste files")),
        Clip::Picture => return Some(t!("Paste picture")),
        _ => return None,
    };
    let said = match mode {
        ClipboardMode::Copy => plural_sentence(*count, "Paste {n} file", "Paste {n} files", &[]),
        ClipboardMode::Cut => plural_sentence(*count, "Move {n} file here", "Move {n} files here", &[]),
    };
    Some(said.into())
}

/// The Paste button's tooltip while something is on the clipboard. `keys` is Paste's key as text ("Ctrl+V").
#[must_use]
pub fn paste_tip(clip: &Clip, keys: &str) -> SharedString {
    let Clip::Files {
        count,
        mode,
        from,
        names,
    } = clip
    else {
        return match clip {
            Clip::Picture => t!("Paste picture as a new PNG file ({keys})", keys = keys),
            Clip::Path(_) | Clip::Text(_) => t!("Paste text as a new .txt file ({keys})", keys = keys),
            _ => t!("Paste ({keys})", keys = keys),
        };
    };
    let listed = crate::i18n::list_with_more(&names[..names.len().min(NAMES)], *count);
    // A drive's root has no name of its own besides its letter: it is said whole ("C:\\").
    let folder = from.as_deref().map(|from| match base_name(from) {
        name if name.ends_with(':') => from,
        name => name,
    });
    match (mode, folder) {
        (ClipboardMode::Copy, Some(folder)) => t!(
            "Paste ({keys}): {names}, from {folder}",
            keys = keys,
            names = listed,
            folder = folder
        ),
        (ClipboardMode::Copy, None) => t!("Paste ({keys}): {names}", keys = keys, names = listed),
        (ClipboardMode::Cut, Some(folder)) => t!(
            "Move here ({keys}): {names}, from {folder}",
            keys = keys,
            names = listed,
            folder = folder
        ),
        (ClipboardMode::Cut, None) => t!("Move here ({keys}): {names}", keys = keys, names = listed),
    }
}
