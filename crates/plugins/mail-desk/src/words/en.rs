//! English.

use glint_plugin::words::Form::{One, Other};
use glint_plugin::words::Text::{self, Counted};

pub(super) const WORDS: &[(&str, Text)] = &[
    (
        "{n} messages",
        Counted(&[(One, "{n} message"), (Other, "{n} messages")]),
    ),
    (
        "{n} problems",
        Counted(&[(One, "{n} problem"), (Other, "{n} problems")]),
    ),
    (
        "Save {n} files",
        Counted(&[(One, "Save {n} file"), (Other, "Save {n} files")]),
    ),
    (
        "Save {n} messages",
        Counted(&[(One, "Save {n} message"), (Other, "Save {n} messages")]),
    ),
    (
        "Rename {n} messages",
        Counted(&[(One, "Rename {n} message"), (Other, "Rename {n} messages")]),
    ),
    (
        "{n} files are saved beside “{name}”",
        Counted(&[
            (One, "{n} file is saved beside “{name}”"),
            (Other, "{n} files are saved beside “{name}”"),
        ]),
    ),
    (
        "{n} files are saved in “{folder}”",
        Counted(&[
            (One, "{n} file is saved in “{folder}”"),
            (Other, "{n} files are saved in “{folder}”"),
        ]),
    ),
    (
        "{n} messages are saved in “{folder}”",
        Counted(&[
            (One, "{n} message is saved in “{folder}”"),
            (Other, "{n} messages are saved in “{folder}”"),
        ]),
    ),
    (
        "{n} copies of the same files are left out",
        Counted(&[
            (One, "{n} copy of the same file is left out"),
            (Other, "{n} copies of the same files are left out"),
        ]),
    ),
    (
        "{n} messages are renamed",
        Counted(&[(One, "{n} message is renamed"), (Other, "{n} messages are renamed")]),
    ),
    (
        "{n} files are written",
        Counted(&[(One, "{n} file is written"), (Other, "{n} files are written")]),
    ),
    (
        "{n} files stay as they are",
        Counted(&[(One, "{n} file stays as it is"), (Other, "{n} files stay as they are")]),
    ),
    (
        "{n} pictures from the web are left out. Loading them tells the sender that you read the message",
        Counted(&[
            (
                One,
                "{n} picture from the web is left out. Loading it tells the sender that you read the message",
            ),
            (
                Other,
                "{n} pictures from the web are left out. Loading them tells the sender that you read the message",
            ),
        ]),
    ),
    (
        "{n} days before the end of the month",
        Counted(&[
            (One, "{n} day before the end of the month"),
            (Other, "{n} days before the end of the month"),
        ]),
    ),
];
