//! Small pieces the panes draw with: the sides' colors, the find color and the toolbar pill.

use super::{Div, Hsla, Styled, row, space, theme};

/// The color of a side: red for the left file, green for the right (`bg-red-500`, `bg-emerald-500`).
pub(in super::super) fn side_tone(side: usize, t: &theme::Tokens) -> Hsla {
    if side == 0 {
        theme::tailwind("red-500").unwrap_or(t.destructive)
    } else {
        theme::tailwind("emerald-500").unwrap_or(t.success)
    }
}

/// What a hit of the find box is drawn on (`bg-amber-400/55`, 40 in the dark).
pub(super) fn find_tone(t: &theme::Tokens) -> Hsla {
    theme::tailwind("amber-400")
        .unwrap_or(t.warning)
        .opacity(if t.dark { 0.40 } else { 0.55 })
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

/// A pill-shaped group of options in the toolbar (`bg-foreground/[0.05] p-0.5`).
pub(in super::super) fn pill(t: &theme::Tokens) -> Div {
    row()
        .gap(space(0.5))
        .p(space(0.5))
        .rounded(theme::size::RADIUS)
        .bg(t.foreground.opacity(0.05))
}
