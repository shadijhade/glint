//! What more than one part of the dialog draws with: the form's lines, the diff text and the placeholders.

use crate::kit::prelude::*;
use crate::{t, theme};
use glint_model::chardiff;
use glint_model::chardiff::Edit;
use glint_model::text::trim;
use std::ops::Range;

/// A part of the form: its lines under one another.
pub(super) fn part() -> Div {
    col().w_full().gap(space(3.))
}

/// A line of the form: what it is about, and what is chosen for it. The lines' boxes start under one another.
pub(super) fn field(label: SharedString, boxes: impl IntoElement, t: &theme::Tokens) -> Div {
    row_start()
        .w_full()
        .items_start()
        .gap(space(3.))
        .child(
            row_start()
                .w(space(20.))
                .h(space(6.))
                .flex_none()
                .text_color(t.muted_foreground)
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(boxes))
}

/// A name's pieces as the text that is drawn and the runs `style` lays over the pieces it gives one for (byte ranges
/// into that text). A name that starts right to left is isolated first, which moves the runs past the mark.
pub(in super::super) fn edit_runs(
    pieces: &[chardiff::Piece],
    style: impl Fn(Edit) -> Option<HighlightStyle>,
) -> (SharedString, Vec<(Range<usize>, HighlightStyle)>) {
    let mut text = String::new();
    let mut runs: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for piece in pieces {
        let start = text.len();
        text.push_str(&piece.text);
        if let Some(style) = style(piece.edit) {
            runs.push((start..text.len(), style));
        }
    }
    let shown = isolate(text.clone());
    let shift = if shown.len() == text.len() {
        0
    } else {
        '\u{2067}'.len_utf8()
    };
    let runs = runs
        .into_iter()
        .map(|(range, style)| (range.start + shift..range.end + shift, style))
        .collect();
    (shown, runs)
}

/// The name as text with `style` laid over its pieces through text runs: the text system places each run, so
/// right-to-left names (Arabic, Hebrew) read as they should and no x position is ever worked out here.
pub(super) fn edit_text(pieces: &[chardiff::Piece], style: impl Fn(Edit) -> Option<HighlightStyle>) -> StyledText {
    let (shown, runs) = edit_runs(pieces, style);
    StyledText::new(shown).with_highlights(runs)
}

pub(super) fn find_placeholder(regex: bool) -> SharedString {
    if regex {
        t!("Regex (e.g. ^IMG_(\\d+))")
    } else {
        t!("Find text…")
    }
}

pub(super) fn replace_placeholder(regex: bool) -> SharedString {
    if regex {
        t!("Replace (e.g. Photo_$1)")
    } else {
        t!("Replace with…")
    }
}

/// A whole number as typed: nothing, or nothing readable, is `fallback`; a fraction loses its fraction ("2.5" is 2).
pub(in super::super) fn whole_number(text: &str, fallback: i64) -> i64 {
    let text = trim(text);
    if let Ok(n) = text.parse::<i64>() {
        return n;
    }
    match text.parse::<f64>() {
        Ok(f) if f.is_finite() && f.abs() < 9.0e15 => glint_model::num::saturating_i64(f.trunc()),
        _ => fallback,
    }
}
