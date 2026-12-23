//! Small pieces the panes draw with: the sides' colors, and a line's text for a screen reader.

use super::{Hsla, theme};

/// The color of a side: red for the left file, green for the right.
pub(in super::super) fn side_tone(side: usize) -> Hsla {
    if side == 0 {
        theme::Tailwind::Red500.hsla()
    } else {
        theme::Tailwind::Emerald500.hsla()
    }
}

/// A short text for a screen reader: at most `max` characters of `text`.
pub(super) fn clipped(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        let mut cut: String = text.chars().take(max).collect();
        cut.push('…');
        cut
    }
}
