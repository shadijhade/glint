//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "{n} files could not be read as fonts.",
        Counted(&[
            (One, "{n} file could not be read as a font."),
            (Other, "{n} files could not be read as fonts."),
        ]),
    ),
    ("{n} glyphs", Counted(&[(One, "{n} glyph"), (Other, "{n} glyphs")])),
    (
        "Apply {n} changes…",
        Counted(&[(One, "Apply {n} change…"), (Other, "Apply {n} changes…")]),
    ),
    (
        "Compare {n} fonts",
        Counted(&[(One, "Compare {n} font"), (Other, "Compare {n} fonts")]),
    ),
    (
        "Copy CSS for {n} fonts",
        Counted(&[(One, "Copy CSS for {n} font"), (Other, "Copy CSS for {n} fonts")]),
    ),
    (
        "Font Audit ({n} fonts)",
        Counted(&[(One, "Font Audit ({n} font)"), (Other, "Font Audit ({n} fonts)")]),
    ),
    (
        "Organize {n} fonts",
        Counted(&[(One, "Organize {n} font"), (Other, "Organize {n} fonts")]),
    ),
    (
        "Organized {n} fonts (press Ctrl+Z in Glint to undo)",
        Counted(&[
            (One, "Organized {n} font (press Ctrl+Z in Glint to undo)"),
            (Other, "Organized {n} fonts (press Ctrl+Z in Glint to undo)"),
        ]),
    ),
    (
        "Page {page} of {total} ({n} glyphs)",
        Counted(&[
            (One, "Page {page} of {total} ({n} glyph)"),
            (Other, "Page {page} of {total} ({n} glyphs)"),
        ]),
    ),
];
