//! Glint: what a drag selects of text with right-to-left letters in it, or of text in a row that is read from the
//! right: what is read from where the drag begins to where it ends, as in every other program.
//!
//! The tests are `rtl_wrap_tests` in glint-ui, with text that DirectWrite has laid out.
use super::{GlyphBox, boxes_of_lines};
use crate::text::utils::first_strong_rtl;
use gpui::{Pixels, Point, TextAlign, WrappedLineLayout, px};
use std::{ops::Range, sync::Arc};

/// How far a caret's place may be from the edge of its letter, after it was measured from elsewhere.
const EDGE: Pixels = px(0.01);

/// Text as it is laid out, to find what is dragged over.
pub struct DraggedText<'a> {
    pub text: &'a str,
    pub lines: &'a [Arc<WrappedLineLayout>],
    pub row_height: Pixels,
    /// Where the rows are set in `width`.
    pub align: TextAlign,
    pub width: Pixels,
    /// The direction of the paragraph that the text is a part of. Without one each line has the direction of its
    /// first letter.
    pub reads_from_right: Option<bool>,
}

/// A row of the text.
struct Row {
    /// Where its line begins in the text. The places below are from there on.
    line_start: usize,
    text: Range<usize>,
    /// Sorted by the text they draw.
    glyphs: Vec<GlyphBox>,
    from_right: bool,
}

impl DraggedText<'_> {
    /// The text that a drag between two points selects, in either direction. The points are from the top left of the
    /// text on.
    pub fn range(&self, from: Point<Pixels>, to: Point<Pixels>) -> Option<Range<usize>> {
        let (from, to) = (self.index_at(from, to), self.index_at(to, from));
        (from != to).then(|| from.min(to)..from.max(to))
    }

    /// The place in the text that is at `point`, which is one end of a drag, and `other` the other one.
    fn index_at(&self, point: Point<Pixels>, other: Point<Pixels>) -> usize {
        if point.y < Pixels::ZERO {
            return 0;
        }
        let row_ix = (point.y / self.row_height) as usize;
        let Some(row) = self.row(row_ix) else {
            return self.text.len();
        };
        let on_one_row = other.y >= Pixels::ZERO && (other.y / self.row_height) as usize == row_ix;
        let is_first = match (on_one_row, row.from_right) {
            (false, _) => point.y < other.y,
            (true, false) => point.x < other.x,
            (true, true) => point.x > other.x,
        };
        row.line_start + row.index_at(point.x, is_first == row.from_right)
    }

    fn row(&self, row_ix: usize) -> Option<Row> {
        let mut first_row = 0;
        let mut start = 0;
        for line in self.lines {
            let end = start + line.len();
            let row_in_line = row_ix - first_row;
            let rows = line.wrap_boundaries.len() + 1;
            if row_in_line >= rows {
                first_row += rows;
                start = end + 1;
                continue;
            }
            let mut glyphs = boxes_of_lines([line.clone()], self.align, self.width);
            glyphs.retain(|glyph| glyph.row == row_in_line);
            let first = glyphs.iter().map(|glyph| glyph.text.start).min();
            let last = glyphs.iter().map(|glyph| glyph.text.end).max();
            return Some(Row {
                line_start: start,
                text: Range {
                    start: first.filter(|_| row_in_line > 0).unwrap_or(0),
                    end: last.filter(|_| row_in_line + 1 < rows).unwrap_or(line.len()),
                },
                glyphs,
                from_right: self.reads_from_right.unwrap_or_else(|| {
                    let line = self.text.get(start..end).unwrap_or_default();
                    first_strong_rtl(line.chars()) == Some(true)
                }),
            });
        }
        None
    }
}

impl Row {
    /// The place in the text at `x`: before or after the letter there, whichever is nearer.
    ///
    /// Where text of one direction ends and text of the other begins, two places in the text are at one `x`. The
    /// letter at the right of it says which is meant, or the one at its left. It has to be the one that is not in the
    /// selection, as the carets around a word are such places.
    fn index_at(&self, x: Pixels, is_left_of_letter: bool) -> usize {
        // Glyphs that draw the same text are one letter, and marks have no room of their own.
        let mut letters: Vec<GlyphBox> = Vec::with_capacity(self.glyphs.len());
        for glyph in &self.glyphs {
            match letters.last_mut() {
                Some(last) if last.text == glyph.text => {
                    last.left = last.left.min(glyph.left);
                    last.right = last.right.max(glyph.right);
                }
                _ => letters.push(glyph.clone()),
            }
        }
        letters.retain(|letter| letter.right > letter.left);

        // The letters from left to right, each with its place in the order they are read in.
        let mut seen: Vec<(usize, &GlyphBox)> = letters.iter().enumerate().collect();
        seen.sort_by_key(|(_, letter)| letter.left);
        let (Some((_, first)), Some((_, last))) = (seen.first(), seen.last()) else {
            return self.text.start;
        };
        if x < first.left - EDGE || x > last.right + EDGE {
            let is_before = (x < first.left) != self.from_right;
            return if is_before { self.text.start } else { self.text.end };
        }

        let edge = if is_left_of_letter { x + EDGE } else { x - EDGE };
        let at = seen
            .partition_point(|(_, letter)| letter.left <= edge)
            .saturating_sub(1);
        let (order, letter) = seen[at];
        // Which way it is read is seen by the letter that is next to it in the text too.
        let left = at.checked_sub(1).map(|at| seen[at].0);
        let right = seen.get(at + 1).map(|(order, _)| *order);
        let (next, previous) = (Some(order + 1), order.checked_sub(1));
        let from_right = if left == next {
            true
        } else if right == next {
            false
        } else if previous.is_some() && right == previous {
            true
        } else if previous.is_some() && left == previous {
            false
        } else {
            self.from_right
        };
        let is_in_left_half = x < letter.left + (letter.right - letter.left) / 2.;
        if is_in_left_half != from_right {
            letter.text.start
        } else {
            letter.text.end
        }
    }
}
