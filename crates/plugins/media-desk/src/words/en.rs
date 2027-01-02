//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "What is in {n} files",
        Counted(&[(One, "What is in {n} file"), (Other, "What is in {n} files")]),
    ),
    (
        "Save {n} copies without tags",
        Counted(&[
            (One, "Save a copy without tags"),
            (Other, "Save {n} copies without tags"),
        ]),
    ),
    (
        "Join {n} files",
        Counted(&[(One, "Join {n} file"), (Other, "Join {n} files")]),
    ),
    (
        "The sound of {n} files",
        Counted(&[(One, "The sound of {n} file"), (Other, "The sound of {n} files")]),
    ),
    (
        "There is no sound in them. To put one in, choose them together with a file of sound, and then this command",
        Counted(&[
            (
                One,
                "There is no sound in it. To put one in, choose it together with a file of sound, and then this command",
            ),
            (
                Other,
                "There is no sound in them. To put one in, choose them together with a file of sound, and then this command",
            ),
        ]),
    ),
    (
        "{n} channels",
        Counted(&[(One, "{n} channel"), (Other, "{n} channels")]),
    ),
    (
        "Convert {n} files",
        Counted(&[(One, "Convert {n} file"), (Other, "Convert {n} files")]),
    ),
    (
        "Make {n} videos smaller",
        Counted(&[(One, "Make {n} video smaller"), (Other, "Make {n} videos smaller")]),
    ),
    (
        "{n} files are made",
        Counted(&[(One, "The file is made"), (Other, "{n} files are made")]),
    ),
    (
        "{made} of {n} files are made",
        Counted(&[(One, "The file isn't made"), (Other, "{made} of {n} files are made")]),
    ),
];
