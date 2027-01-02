//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "{n} files so far",
        Counted(&[(One, "{n} file so far"), (Other, "{n} files so far")]),
    ),
    (
        "{n} pictures so far",
        Counted(&[(One, "{n} picture so far"), (Other, "{n} pictures so far")]),
    ),
    (
        "{n} files are only online, such as “{name}”",
        Counted(&[
            (One, "“{name}” is only online. Keep it on this PC to have it compared"),
            (
                Other,
                "{n} files are only online, such as “{name}”. Keep them on this PC to have them compared",
            ),
        ]),
    ),
    (
        "{n} items can't be read, such as “{name}”",
        Counted(&[
            (One, "“{name}” can't be read"),
            (Other, "{n} items can't be read, such as “{name}”"),
        ]),
    ),
    (
        "In {n} groups all files are ticked, so nothing would be left of “{name}”",
        Counted(&[
            (One, "All copies of “{name}” are ticked, so nothing would be left of it"),
            (
                Other,
                "In {n} groups all files are ticked, so nothing would be left of “{name}” and others",
            ),
        ]),
    ),
    (
        "Recycle {n} files",
        Counted(&[(One, "Recycle {n} file"), (Other, "Recycle {n} files")]),
    ),
    (
        "Recycle {n} files and free {size}",
        Counted(&[
            (One, "Recycle {n} file and free {size}"),
            (Other, "Recycle {n} files and free {size}"),
        ]),
    ),
    (
        "{n} files have changed since they were compared, such as “{name}”. They stay",
        Counted(&[
            (One, "“{name}” has changed since it was compared, and stays"),
            (
                Other,
                "{n} files have changed since they were compared, such as “{name}”. They stay",
            ),
        ]),
    ),
    (
        "Copy {n} files ({size}) to “{name}”",
        Counted(&[
            (One, "Copy {n} file ({size}) to “{name}”"),
            (Other, "Copy {n} files ({size}) to “{name}”"),
        ]),
    ),
];
