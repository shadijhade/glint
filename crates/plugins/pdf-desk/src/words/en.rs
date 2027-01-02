//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "{name} (pages {list})",
        Counted(&[(One, "{name} (page {list})"), (Other, "{name} (pages {list})")]),
    ),
    (
        "There are only {n} pages, and no page {page}",
        Counted(&[
            (One, "There is only one page, and no page {page}"),
            (Other, "There are only {n} pages, and no page {page}"),
        ]),
    ),
    (
        "Make {n} files",
        Counted(&[(One, "Make {n} file"), (Other, "Make {n} files")]),
    ),
    (
        "{n} files are written",
        Counted(&[(One, "{n} file is written"), (Other, "{n} files are written")]),
    ),
    (
        "{n} copies are written",
        Counted(&[(One, "The copy is written"), (Other, "{n} copies are written")]),
    ),
    (
        "{n} files are changed",
        Counted(&[(One, "The file is changed"), (Other, "{n} files are changed")]),
    ),
];
