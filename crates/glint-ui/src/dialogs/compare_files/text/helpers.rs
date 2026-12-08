//! Small pieces the panes draw with: the sides' colors, the find color, a paged scroll and the toolbar pill.

use super::{Div, Hsla, Styled, UniformListScrollHandle, point, px, row, space, theme};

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

/// Scrolls a list a page (0.85 of what shows), as Page Down and Page Up do. Returns whether it moved.
// As the text preview's own (private to it).
pub(in super::super) fn page_list(handle: &UniformListScrollHandle, down: bool) -> bool {
    let base = handle.0.borrow().base_handle.clone();
    let max = base.max_offset().y;
    let viewport = base.bounds().size.height;
    if max <= px(0.) {
        return false;
    }
    let offset = base.offset();
    let step = viewport * 0.85;
    let top = if down { offset.y - step } else { offset.y + step }.clamp(-max, px(0.));
    if top == offset.y {
        return false;
    }
    base.set_offset(point(offset.x, top));
    true
}

/// A pill-shaped group of options in the toolbar (`bg-foreground/[0.05] p-0.5`).
pub(in super::super) fn pill(t: &theme::Tokens) -> Div {
    row()
        .gap(space(0.5))
        .p(space(0.5))
        .rounded(theme::size::RADIUS)
        .bg(t.foreground.opacity(0.05))
}
