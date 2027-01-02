//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "Change {n} files",
        Counted(&[(One, "Change {n} file"), (Other, "Change {n} files")]),
    ),
    (
        "Change {n} photos",
        Counted(&[(One, "Change {n} photo"), (Other, "Change {n} photos")]),
    ),
    (
        "Move {n} files",
        Counted(&[(One, "Move {n} file"), (Other, "Move {n} files")]),
    ),
    (
        "Name {n} files by date",
        Counted(&[(One, "Name {n} file by date"), (Other, "Name {n} files by date")]),
    ),
    (
        "Rename {n} files",
        Counted(&[(One, "Rename {n} file"), (Other, "Rename {n} files")]),
    ),
    (
        "Save {n} copies",
        Counted(&[(One, "Save {n} copy"), (Other, "Save {n} copies")]),
    ),
    (
        "Sort {n} files into folders",
        Counted(&[
            (One, "Sort {n} file into a folder"),
            (Other, "Sort {n} files into folders"),
        ]),
    ),
    (
        "{n} copies are written",
        Counted(&[(One, "{n} copy is written"), (Other, "{n} copies are written")]),
    ),
    (
        "{n} files are changed",
        Counted(&[(One, "{n} file is changed"), (Other, "{n} files are changed")]),
    ),
    (
        "{n} files are moved",
        Counted(&[(One, "{n} file is moved"), (Other, "{n} files are moved")]),
    ),
    (
        "{n} files are renamed",
        Counted(&[(One, "{n} file is renamed"), (Other, "{n} files are renamed")]),
    ),
    (
        "{n} files aren't photos that can be read here",
        Counted(&[
            (One, "{n} file isn't a photo that can be read here"),
            (Other, "{n} files aren't photos that can be read here"),
        ]),
    ),
    (
        "{n} files could not be done",
        Counted(&[
            (One, "{n} file could not be done"),
            (Other, "{n} files could not be done"),
        ]),
    ),
    (
        "{n} files don't say when they were taken, and stay as they are",
        Counted(&[
            (One, "{n} file doesn't say when it was taken, and stays as it is"),
            (Other, "{n} files don't say when they were taken, and stay as they are"),
        ]),
    ),
    ("{n} knots", Counted(&[(One, "{n} knot"), (Other, "{n} knots")])),
    (
        "{n} photos are changed",
        Counted(&[(One, "{n} photo is changed"), (Other, "{n} photos are changed")]),
    ),
    (
        "{n} photos have parts that can't be read here. They go with everything",
        Counted(&[
            (
                One,
                "{n} photo has parts that can't be read here. They go with everything",
            ),
            (
                Other,
                "{n} photos have parts that can't be read here. They go with everything",
            ),
        ]),
    ),
    (
        "{n} photos don't say when they were taken",
        Counted(&[
            (One, "{n} photo doesn't say when it was taken"),
            (Other, "{n} photos don't say when they were taken"),
        ]),
    ),
    (
        "{n} raw photos can only lose the place",
        Counted(&[
            (One, "{n} raw photo can only lose the place"),
            (Other, "{n} raw photos can only lose the place"),
        ]),
    ),
];
