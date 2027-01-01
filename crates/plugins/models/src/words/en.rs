//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    ("{n} holes", Counted(&[(One, "{n} hole"), (Other, "{n} holes")])),
    (
        "{n} files are written",
        Counted(&[(One, "The file is written"), (Other, "{n} files are written")]),
    ),
    (
        "{done} of {n} files are written",
        Counted(&[
            (One, "The file isn't written"),
            (Other, "{done} of {n} files are written"),
        ]),
    ),
    (
        "Check {n} models for printing",
        Counted(&[
            (One, "Check a model for printing"),
            (Other, "Check {n} models for printing"),
        ]),
    ),
    (
        "Repair {n} models",
        Counted(&[(One, "Repair"), (Other, "Repair {n} models")]),
    ),
    (
        "Convert {n} models",
        Counted(&[(One, "Convert a model"), (Other, "Convert {n} models")]),
    ),
    (
        "Convert {n} files",
        Counted(&[(One, "Convert"), (Other, "Convert {n} files")]),
    ),
    (
        "Save pictures of {n} models",
        Counted(&[
            (One, "Save a picture of a model"),
            (Other, "Save pictures of {n} models"),
        ]),
    ),
    (
        "Save {n} pictures",
        Counted(&[(One, "Save the picture"), (Other, "Save {n} pictures")]),
    ),
    (
        "{n} pictures aren't there, such as “{name}”",
        Counted(&[
            (One, "The picture “{name}” isn't there"),
            (Other, "{n} pictures aren't there, such as “{name}”"),
        ]),
    ),
    (
        "{n} pictures on it can't be read",
        Counted(&[
            (One, "A picture on it can't be read"),
            (Other, "{n} pictures on it can't be read"),
        ]),
    ),
    (
        "{n} broken triangles are left out",
        Counted(&[
            (One, "{n} broken triangle is left out"),
            (Other, "{n} broken triangles are left out"),
        ]),
    ),
];
