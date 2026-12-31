//! What an agent is at, in a few words for the person who watches it: by the tool that it uses, and what it gives that.

use super::names::{Use, named_by};
use crate::english;
use crate::making::drawn::dressed::Side;
use serde_json::Value as Json;

/// What is drawn, by what the drawing is for.
const fn draws(used: Use) -> &'static str {
    match used {
        Use::Scene => english!("Draws the background"),
        Use::Head => english!("Draws the header"),
        Use::Pattern => english!("Draws a pattern"),
        Use::Folder => english!("Draws the folders"),
        Use::File | Use::Ending => english!("Draws the files"),
        Use::Place => english!("Draws the icons in the sidebar"),
        Use::Frame => english!("Draws the frames"),
        Use::Button => english!("Draws the window's buttons"),
        Use::Sticker => english!("Draws a sticker"),
    }
}

/// What is looked at: a part of the window, or all of it on one of its sides.
fn looks_at(what: &str) -> Option<&'static str> {
    match what {
        "head" => Some(english!("Looks at the header")),
        "icons" => Some(english!("Looks at the folders and files")),
        "light" => Some(english!("Looks at it in the light")),
        "dark" => Some(english!("Looks at it in the dark")),
        "both" => Some(english!("Looks at it in the light and in the dark")),
        _ => None,
    }
}

/// What an agent does with this `tool`, to which it has `given` that, while the person sees the side that is `seen`. It
/// is in English: whoever shows it has it said in the person's language.
#[must_use]
pub fn deed_of(tool: &str, given: &Json, seen: Side) -> &'static str {
    let word = |key: &str| given.get(key).and_then(Json::as_str);
    match tool {
        "read_guide" => english!("Reads how a theme is made"),
        "see_picture" => english!("Looks at what you show it"),
        "see_theme" => word("what")
            .and_then(looks_at)
            .or_else(|| looks_at(word("side")?))
            .or_else(|| looks_at(seen.name()))
            .unwrap_or_default(),
        "get_theme" => english!("Looks through the colors and shapes"),
        "get_drawing" => english!("Looks at a drawing again"),
        "change_theme" => english!("Changes colors and shapes"),
        "draw" => match word("for") {
            // The drawings with a name of their own that are no stickers.
            Some("emblem") => english!("Draws a sign for the title bar"),
            Some("folder_sign") => english!("Draws a sign for the folders"),
            _ => draws(named_by(word("name").unwrap_or_default()).used),
        },
        "begin_with" if given.get("take").is_none() => english!("Looks for ideas"),
        "begin_with" => english!("Takes one of the ideas"),
        "make_drawing" => draws(named_by(word("what").unwrap_or("scene")).used),
        "add_effect" => english!("Lays an effect over everything"),
        "make_other_side" if word("from") == Some("dark") => english!("Makes the light side"),
        "make_other_side" => english!("Makes the dark side"),
        "check_theme" if given.get("mend") == Some(&Json::Bool(true)) => english!("Makes everything easy to read"),
        "check_theme" => english!("Checks that everything can be read"),
        "let_them_choose" => english!("Makes looks for you to choose from"),
        "undo" => english!("Takes back what it did last"),
        "finish" => english!("Gives it a name"),
        _ => english!("Works on the look"),
    }
}
