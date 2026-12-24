//! Text on what is shown as a picture, a PDF's page or a photo: what was read there, where its signs are in the window,
//! and what is marked as selected.

use crate::theme;
use glint_model::num::{nearest_f32, nearest_f64};
use glint_model::page_text::{Glyph, PageText, Vector};
use glint_model::text::is_rtl_letter;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Bounds, Pixels, Point, VisualTestContext, point, px};

/// `text` on a letter page: each line 20 high and 40 under the one before, its characters 10 wide, from 100 on.
#[must_use]
pub fn on_letter(text: &str) -> PageText {
    let lines = text.lines().enumerate().map(|(n, line)| {
        let mut words: Vec<&str> = line.split(' ').collect();
        if line.contains(is_rtl_letter) {
            words.reverse();
        }
        let mut x = 100.;
        let word = |word: &str| {
            let (at, width) = (
                Vector::new(x, 100. + 40. * nearest_f64(n)),
                10. * nearest_f64(word.chars().count()),
            );
            x += width + 10.;
            Glyph::word(word.to_owned(), at, Vector::new(1., 0.), width, 20.)
        };
        words.into_iter().map(word).collect()
    });
    PageText::read(lines.collect::<Vec<Vec<_>>>(), Vector::new(816., 1056.))
}

/// The middle of sign `at` (0 is the first) of the line `line` in the window.
pub fn sign(visual: &mut VisualTestContext, line: &str, at: usize) -> Point<Pixels> {
    let bounds = visual.update(|window, _| window.find_by_label(line).bounds());
    let width = bounds.size.width / nearest_f32(line.chars().count());
    let before = width * (nearest_f32(at) + 0.5);
    let x = if line.contains(is_rtl_letter) {
        bounds.right() - before
    } else {
        bounds.left() + before
    };
    point(x, bounds.top() + bounds.size.height / 2.)
}

/// Just before sign `at`, where the text between it and the one before ends.
pub fn before(visual: &mut VisualTestContext, line: &str, at: usize) -> Point<Pixels> {
    let (here, next) = (sign(visual, line, at), sign(visual, line, at + 1));
    here - point((next.x - here.x) * 0.4, px(0.))
}

/// The marks of what is selected, from the top down.
pub fn marked(visual: &mut VisualTestContext) -> Vec<Bounds<Pixels>> {
    visual.update(|window, cx| {
        window.render_frame(cx);
        let scale = window.scale_factor();
        let tone = theme::tokens(cx).primary.opacity(0.3).into();
        let mut marks: Vec<_> = window
            .painted_quads()
            .into_iter()
            .filter(|quad| quad.background == tone)
            .map(|quad| quad.bounds.map(|length| px(length.0 / scale)))
            .collect();
        marks.sort_by(|a, b| f32::from(a.top()).total_cmp(&f32::from(b.top())));
        marks
    })
}
