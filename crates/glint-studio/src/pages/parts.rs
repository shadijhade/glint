//! The parts of a theme, as the person reads them.

use crate::making::theme::Part;
use crate::t;

/// What a part of a theme is called.
#[must_use]
pub fn name_of_part(part: Part) -> String {
    match part {
        Part::Colors => t!("Colors"),
        Part::Background => t!("Background"),
        Part::Shapes => t!("Shapes"),
        Part::Files => t!("Files"),
        Part::Bars => t!("Header and bars"),
        Part::Text => t!("Text"),
        Part::Stickers => t!("Stickers"),
    }
}
