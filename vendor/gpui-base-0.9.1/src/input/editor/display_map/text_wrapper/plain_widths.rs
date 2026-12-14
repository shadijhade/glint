//! Glint: the widths of lines of plain letters in a font that gives every letter the same room, as code is drawn in.
//!
//! Such a line is as wide as it has letters, so where it wraps is found without shaping any of it. Shaping took about
//! 80 µs a line, which a text turned to wrapped lines pays for all its lines at once.

use gpui::{Font, Pixels, TextRun, WindowTextSystem, px};

/// The room each letter takes, and the letters between two tab stops.
#[derive(Clone, Copy, Debug)]
pub(super) struct PlainWidths {
    letter: Pixels,
    tab_size: usize,
}

impl PlainWidths {
    /// For `font`, when ASCII's letters and signs all take the same room in it.
    pub(super) fn of(
        text_system: &WindowTextSystem,
        font: &Font,
        font_size: Pixels,
        tab_size: usize,
    ) -> Option<Self> {
        // A blank after each keeps a font from drawing two signs as one ("->").
        let all: String = (b'!'..=b'~')
            .flat_map(|letter| [char::from(letter), ' '])
            .collect();
        let run = TextRun {
            len: all.len(),
            font: font.clone(),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let layout = text_system.layout_line(&all, font_size, &[run], None);
        let letter = layout.width / all.len() as f32;
        let is_in_step = |glyph: &gpui::ShapedGlyph| {
            (glyph.position.x - letter * glyph.index as f32).abs() < px(0.01)
        };
        let glyphs = || layout.runs.iter().flat_map(|run| &run.glyphs);
        (letter > px(0.) && glyphs().count() == all.len() && glyphs().all(is_in_step))
            .then_some(Self { letter, tab_size })
    }

    /// The width of `text`, when there are only plain letters, blanks and tabs in it.
    pub(super) fn width(self, text: &str) -> Option<Pixels> {
        let mut letters = 0;
        for byte in text.bytes() {
            letters = match byte {
                b' '..=b'~' => letters + 1,
                // Without stops a tab is as wide as the font has it.
                b'\t' if self.tab_size > 0 => (letters / self.tab_size + 1) * self.tab_size,
                _ => return None,
            };
        }
        Some(self.letter * letters as f32)
    }
}
