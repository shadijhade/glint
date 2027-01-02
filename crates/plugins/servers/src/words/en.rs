//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "{n} files and folders so far",
        Counted(&[
            (One, "{n} file or folder so far"),
            (Other, "{n} files and folders so far"),
        ]),
    ),
    (
        "{n} files so far",
        Counted(&[(One, "{n} file so far"), (Other, "{n} files so far")]),
    ),
    (
        "{n} files are in “{folder}”",
        Counted(&[
            (One, "{n} file is in “{folder}”"),
            (Other, "{n} files are in “{folder}”"),
        ]),
    ),
    (
        "{n} files sent to “{server}”",
        Counted(&[
            (One, "{n} file sent to “{server}”"),
            (Other, "{n} files sent to “{server}”"),
        ]),
    ),
    (
        "{n} files were there already",
        Counted(&[
            (One, "{n} file was there already"),
            (Other, "{n} files were there already"),
        ]),
    ),
];
