//! Glint: what a drag selects of text with right-to-left letters in it, or of text in a row that is read from the
//! right: what is read from where the drag begins to where it ends, as in every other program.
//!
//! The tests are `rtl_wrap_tests` in glint-ui, with text that DirectWrite has laid out.
use super::{GlyphBox, boxes_of_lines};
use crate::text::utils::{first_strong_rtl, has_rtl_text};
use gpui::{Pixels, Point, TextAlign, TextLayout, WrappedLineLayout, point, px};
use std::{ops::Range, sync::Arc};
use unicode_segmentation::UnicodeSegmentation as _;

/// How far a place may be from the edge that it is meant to be at, after it was measured from elsewhere.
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

/// A letter as it is seen: all the glyphs that draw it, and the marks on it.
struct Letter {
    /// From where its line begins.
    text: Range<usize>,
    left: Pixels,
    right: Pixels,
    from_right: bool,
}

/// A row of the text.
struct Row {
    /// Where its line begins in the text. The places below are from there on.
    line_start: usize,
    text: Range<usize>,
    /// From left to right.
    letters: Vec<Letter>,
    from_right: bool,
}

/// Whether what a drag selects of a text is found here.
pub(crate) fn has_letters_from_right(text: &str, reads_from_right: Option<bool>) -> bool {
    reads_from_right == Some(true) || has_rtl_text(text)
}

/// Whether the paragraph that `text` is a part of is read from the right.
pub(crate) fn is_from_right(text: &str, reads_from_right: Option<bool>) -> bool {
    reads_from_right.unwrap_or_else(|| first_strong_rtl(text.chars()) == Some(true))
}

/// The points in the window from which to which a drag selects `range` of a text that has letters from the right.
///
/// They are on its first and on its last letter. The carets around it would not do: where text of one direction ends
/// and text of the other begins, two places in the text have theirs at one point.
pub(crate) fn ends_in_window(
    text: &str,
    layout: &TextLayout,
    align: TextAlign,
    reads_from_right: Option<bool>,
    range: &Range<usize>,
) -> Option<(Point<Pixels>, Point<Pixels>)> {
    if !has_letters_from_right(text, reads_from_right) {
        return None;
    }
    let bounds = layout.bounds();
    let text = DraggedText {
        text,
        lines: &layout.line_layouts(),
        row_height: layout.line_height(),
        align,
        width: bounds.size.width,
        reads_from_right,
    };
    let (from, to) = text.ends(range)?;
    Some((bounds.origin + from, bounds.origin + to))
}

impl DraggedText<'_> {
    /// The text that a drag between two points selects, in either direction. The points are from the top left of the
    /// text on.
    pub fn range(&self, from: Point<Pixels>, to: Point<Pixels>) -> Option<Range<usize>> {
        let (from, to) = (self.index_at(from), self.index_at(to));
        (from != to).then(|| from.min(to)..from.max(to))
    }

    /// The points from which to which a drag selects `range`, at the top of their rows: the first one is on the half of
    /// a letter that is read first, and the other one on the half that is read last.
    pub fn ends(&self, range: &Range<usize>) -> Option<(Point<Pixels>, Point<Pixels>)> {
        let mut first: Option<(usize, Point<Pixels>)> = None;
        let mut last = first;
        let mut row_top = Pixels::ZERO;
        for row in (0..).map_while(|row_ix| self.row(row_ix)) {
            for letter in &row.letters {
                let start = row.line_start + letter.text.start;
                if start >= range.end || row.line_start + letter.text.end <= range.start {
                    continue;
                }
                let quarter = (letter.right - letter.left) / 4.;
                let (left, right) = (letter.left + quarter, letter.right - quarter);
                let (begin, end) = if letter.from_right { (right, left) } else { (left, right) };
                if first.is_none_or(|(first, _)| start < first) {
                    first = Some((start, point(begin, row_top)));
                }
                if last.is_none_or(|(last, _)| start > last) {
                    last = Some((start, point(end, row_top)));
                }
            }
            row_top += self.row_height;
        }
        Some((first?.1, last?.1))
    }

    /// The place in the text that is at `point`.
    fn index_at(&self, point: Point<Pixels>) -> usize {
        // The top of a row is in it.
        let y = point.y + EDGE;
        if y < Pixels::ZERO {
            return 0;
        }
        self.row((y / self.row_height) as usize)
            .map_or(self.text.len(), |row| row.line_start + row.index_at(point.x))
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
            let text = self.text.get(start..end).unwrap_or_default();
            let from_right = is_from_right(text, self.reads_from_right);
            return Some(Row {
                line_start: start,
                text: Range {
                    start: first.filter(|_| row_in_line > 0).unwrap_or(0),
                    end: last.filter(|_| row_in_line + 1 < rows).unwrap_or(line.len()),
                },
                letters: letters(text, &glyphs, from_right),
                from_right,
            });
        }
        None
    }
}

/// The letters of a row of `text` from left to right. `glyphs` are sorted by the text they draw.
fn letters(text: &str, glyphs: &[GlyphBox], row_from_right: bool) -> Vec<Letter> {
    let row_text = match (glyphs.first(), glyphs.last()) {
        (Some(first), Some(last)) => first.text.start..last.text.end,
        _ => return Vec::new(),
    };
    let row_start = row_text.start;
    // A mark can have a glyph of its own, which has the room of its letter or none.
    let mut starts = text
        .get(row_text)
        .unwrap_or_default()
        .grapheme_indices(true)
        .map(|(start, _)| row_start + start)
        .peekable();
    let mut letters: Vec<Letter> = Vec::with_capacity(glyphs.len());
    for glyph in glyphs {
        let mut is_new = letters.is_empty();
        while starts.next_if(|start| *start <= glyph.text.start).is_some() {
            is_new = true;
        }
        match letters.last_mut() {
            Some(last) if !is_new => {
                last.text.end = last.text.end.max(glyph.text.end);
                last.left = last.left.min(glyph.left);
                last.right = last.right.max(glyph.right);
            }
            _ => letters.push(Letter {
                text: glyph.text.clone(),
                left: glyph.left,
                right: glyph.right,
                from_right: row_from_right,
            }),
        }
    }
    // A space that the row was broken at has no room.
    letters.retain(|letter| letter.right > letter.left);

    // Each letter's place in the order they are read in.
    let mut seen: Vec<(usize, Letter)> = letters.into_iter().enumerate().collect();
    seen.sort_by_key(|(_, letter)| letter.left);
    // Which way a letter is read is seen by the one that is next to it in the text too.
    for at in 0..seen.len() {
        let order = seen[at].0;
        let left = at.checked_sub(1).map(|at| seen[at].0);
        let right = seen.get(at + 1).map(|(order, _)| *order);
        let (next, previous) = (Some(order + 1), order.checked_sub(1));
        seen[at].1.from_right = if left == next {
            true
        } else if right == next {
            false
        } else if previous.is_some() && right == previous {
            true
        } else if previous.is_some() && left == previous {
            false
        } else {
            row_from_right
        };
    }
    seen.into_iter().map(|(_, letter)| letter).collect()
}

impl Row {
    /// The place in the text at `x`: before or after the letter there, whichever is nearer.
    fn index_at(&self, x: Pixels) -> usize {
        let (Some(first), Some(last)) = (self.letters.first(), self.letters.last()) else {
            return self.text.start;
        };
        if x < first.left - EDGE || x > last.right + EDGE {
            let is_before = (x < first.left) != self.from_right;
            return if is_before { self.text.start } else { self.text.end };
        }
        let at = self
            .letters
            .partition_point(|letter| letter.left <= x)
            .saturating_sub(1);
        let letter = &self.letters[at];
        let is_in_left_half = x < letter.left + (letter.right - letter.left) / 2.;
        if is_in_left_half != letter.from_right {
            letter.text.start
        } else {
            letter.text.end
        }
    }
}
