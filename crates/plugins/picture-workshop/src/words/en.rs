//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "Resize and convert {n} pictures",
        Counted(&[
            (One, "Resize and convert a picture"),
            (Other, "Resize and convert {n} pictures"),
        ]),
    ),
    (
        "Make {n} pictures",
        Counted(&[(One, "Make the picture"), (Other, "Make {n} pictures")]),
    ),
    (
        "{n} pictures are made",
        Counted(&[(One, "The picture is made"), (Other, "{n} pictures are made")]),
    ),
    (
        "{made} of {n} pictures are made",
        Counted(&[
            (One, "The picture isn't made"),
            (Other, "{made} of {n} pictures are made"),
        ]),
    ),
    (
        "Make {n} pictures smaller",
        Counted(&[(One, "Make {n} picture smaller"), (Other, "Make {n} pictures smaller")]),
    ),
    (
        "It has only {n} pixels on its longest side, so the large icons are soft",
        Counted(&[
            (One, "It has only {n} pixel, so the icons are soft"),
            (
                Other,
                "It has only {n} pixels on its longest side, so the large icons are soft",
            ),
        ]),
    ),
    (
        "Make {n} sheets",
        Counted(&[(One, "Make the sheet"), (Other, "Make {n} sheets")]),
    ),
    (
        "{n} sheets are made",
        Counted(&[(One, "The sheet is made"), (Other, "{n} sheets are made")]),
    ),
    (
        "Mark {n} pictures",
        Counted(&[(One, "Mark the picture"), (Other, "Mark {n} pictures")]),
    ),
];
